use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use super::{
    git::{strip_line, GitRunner},
    remotes::{contact_transport, decode, invalid, names},
    repository::Repository,
};
use crate::domain::dto::{
    AppError, BranchTracking, CachedRemoteBranches, ErrorCode, OnlineRemoteBranches, RefTip,
    RemoteBranch, SetRemoteUpstream,
};

fn observed_at() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

pub async fn online_branches(
    git: &GitRunner,
    repo: &Repository,
    remote: &str,
) -> Result<OnlineRemoteBranches, AppError> {
    let transport = contact_transport(git, repo, remote).await?;
    let output = git
        .advertise_branches(&repo.worktree, remote, transport)
        .await?;
    check_contact(&output, "remote.advertisementFailed")?;
    let observed_at = observed_at();
    parse_advertisement(remote, observed_at, &output.stdout)
}

fn check_contact(output: &super::git::GitOutput, key: &str) -> Result<(), AppError> {
    if !output.status.success() {
        let diagnostic = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        let code = if [
            "authentication failed",
            "could not read username",
            "permission denied (publickey",
            "terminal prompts disabled",
            "returned error: 401",
        ]
        .iter()
        .any(|marker| diagnostic.contains(marker))
        {
            ErrorCode::Authentication
        } else if [
            "could not resolve host",
            "failed to connect",
            "connection timed out",
            "connection refused",
            "connection reset",
        ]
        .iter()
        .any(|marker| diagnostic.contains(marker))
        {
            ErrorCode::Network
        } else {
            ErrorCode::GitFailed
        };
        return Err(AppError::new(code, key, true));
    }
    Ok(())
}

fn parse_advertisement(
    remote: &str,
    observed_at: String,
    stdout: &[u8],
) -> Result<OnlineRemoteBranches, AppError> {
    let mut branches = BTreeMap::new();
    for row in decode(stdout)?.lines() {
        let (oid, reference) = row
            .split_once('\t')
            .filter(|(oid, reference)| {
                super::history::is_oid(oid)
                    && reference
                        .strip_prefix("refs/heads/")
                        .is_some_and(|short| !short.is_empty())
                    && !reference
                        .chars()
                        .any(|c| c.is_control() || c.is_ascii_whitespace())
            })
            .ok_or_else(|| invalid("remote.advertisementInvalid"))?;
        let branch = RemoteBranch {
            remote: remote.into(),
            source: RefTip {
                reference: reference.into(),
                oid: Some(oid.into()),
            },
            tracking: None,
            online: true,
            observed_at: observed_at.clone(),
        };
        if branches.insert(reference, branch).is_some() {
            return Err(invalid("remote.advertisementInvalid"));
        }
    }
    Ok(OnlineRemoteBranches {
        branches: branches.into_values().collect(),
        observed_at,
    })
}

async fn tracking_prefix(
    git: &GitRunner,
    repo: &Repository,
    remote: &str,
) -> Result<String, AppError> {
    if !names(git, repo).await?.iter().any(|item| item == remote) {
        return Err(invalid("remote.notFound"));
    }
    let prefix = format!("refs/remotes/{remote}/");
    let expected = format!("refs/heads/*:{prefix}*");
    let mapping = git
        .read(
            &repo.worktree,
            [
                "config",
                "--null",
                "--get-all",
                &format!("remote.{remote}.fetch"),
            ],
        )
        .await?;
    let actual = mapping.stdout.strip_suffix(&[0]).unwrap_or(&mapping.stdout);
    if !mapping.status.success()
        || actual.strip_prefix(b"+").unwrap_or(actual) != expected.as_bytes()
    {
        return Err(invalid("remote.customFetchMapping"));
    }
    Ok(prefix)
}

pub async fn cached_branches(
    git: &GitRunner,
    repo: &Repository,
    remote: &str,
) -> Result<CachedRemoteBranches, AppError> {
    let prefix = tracking_prefix(git, repo, remote).await?;
    let rows = git
        .read(
            &repo.worktree,
            [
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(symref)",
                &prefix,
            ],
        )
        .await?
        .checked()?
        .stdout;
    let now = observed_at();
    let mut branches = Vec::new();
    for line in decode(&rows)?.lines() {
        let parts: Vec<_> = line.split('\0').collect();
        let [reference, oid, symbolic] = parts.as_slice() else {
            return Err(invalid("remote.configInvalid"));
        };
        if !symbolic.is_empty() {
            continue;
        }
        let short = reference
            .strip_prefix(&prefix)
            .ok_or_else(|| invalid("remote.configInvalid"))?;
        branches.push(RemoteBranch {
            remote: remote.into(),
            source: RefTip {
                reference: format!("refs/heads/{short}"),
                oid: Some((*oid).into()),
            },
            tracking: Some(RefTip {
                reference: (*reference).into(),
                oid: Some((*oid).into()),
            }),
            online: false,
            observed_at: now.clone(),
        });
    }
    Ok(CachedRemoteBranches {
        branches,
        tracking: current_tracking(git, repo).await?,
    })
}

/// Fetches pinned objects first, then applies a compare-and-swap transaction strictly under refs/remotes.
pub async fn fetch(
    git: &GitRunner,
    repo: &Repository,
    remote: &str,
    source: Option<&str>,
) -> Result<(), AppError> {
    let prefix = tracking_prefix(git, repo, remote).await?;
    let transport = contact_transport(git, repo, remote).await?;
    let advertised = git
        .advertise_branches(&repo.worktree, remote, transport)
        .await?;
    check_contact(&advertised, "remote.advertisementFailed")?;
    let advertised = parse_advertisement(remote, observed_at(), &advertised.stdout)?;
    let selected: Vec<_> = advertised
        .branches
        .into_iter()
        .filter(|branch| {
            source.map_or(branch.source.reference != "refs/heads/HEAD", |source| {
                source == branch.source.reference
            })
        })
        .collect();
    if source.is_some() && selected.is_empty() {
        return Err(invalid("remote.branchNotFound"));
    }
    if selected.is_empty() {
        return Ok(());
    }
    if selected.len() > 1024 {
        return Err(invalid("remote.tooManyBranches"));
    }
    let refs = git
        .read(
            &repo.worktree,
            [
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(symref)",
                &prefix,
            ],
        )
        .await?
        .checked()?;
    let mut existing = BTreeMap::new();
    for row in decode(&refs.stdout)?.lines() {
        let mut fields = row.split('\0');
        let (Some(reference), Some(oid), Some(symbolic), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(invalid("remote.configInvalid"));
        };
        existing.insert(reference, (oid, symbolic));
    }
    let mut tips = std::collections::BTreeSet::new();
    let mut update = String::new();
    for branch in &selected {
        let short = branch
            .source
            .reference
            .strip_prefix("refs/heads/")
            .ok_or_else(|| invalid("remote.configInvalid"))?;
        if short == "HEAD" || short.starts_with("HEAD/") {
            return Err(invalid("remote.reservedTrackingRef"));
        }
        let target = format!("{prefix}{short}");
        let oid = branch
            .source
            .oid
            .as_deref()
            .ok_or_else(|| invalid("remote.advertisementInvalid"))?;
        tips.insert(oid);
        update.push_str("option no-deref\n");
        match existing.get(target.as_str()) {
            Some((old, "")) if super::history::is_oid(old) => {
                update.push_str(&format!("update {target} {oid} {old}\n"))
            }
            Some(_) => return Err(invalid("remote.symbolicTrackingRef")),
            None => update.push_str(&format!("create {target} {oid}\n")),
        }
    }
    // Keep Windows argv within a practical bound without splitting the atomic reference batch.
    let tips = tips.into_iter().collect::<Vec<_>>();
    for batch in tips.chunks(200) {
        let fetched = git
            .fetch_objects(&repo.worktree, remote, transport, batch)
            .await?;
        check_contact(&fetched, "remote.fetchFailed")?;
    }
    let object_types = git
        .with_input(
            &repo.worktree,
            &["cat-file", "--batch-check=%(objectname) %(objecttype)"],
            format!("{}\n", tips.join("\n")).as_bytes(),
        )
        .await?
        .checked()?;
    if !decode(&object_types.stdout)?
        .lines()
        .eq(tips.iter().map(|tip| format!("{tip} commit")))
    {
        return Err(invalid("remote.invalidBranchObjects"));
    }
    if tracking_prefix(git, repo, remote).await? != prefix {
        return Err(invalid("remote.customFetchMapping"));
    }
    let result = git
        .with_input(
            &repo.worktree,
            &["update-ref", "--stdin"],
            update.as_bytes(),
        )
        .await
        .map_err(|_| AppError::new(ErrorCode::UnknownResult, "remote.fetchUnknown", false))?;
    if !result.status.success() {
        return Err(AppError::new(
            ErrorCode::SnapshotExpired,
            "remote.fetchRefsChanged",
            true,
        ));
    }
    Ok(())
}

pub async fn current_tracking(
    git: &GitRunner,
    repo: &Repository,
) -> Result<BranchTracking, AppError> {
    let mut status = BranchTracking {
        branch: None,
        can_set_upstream: false,
        upstream: None,
        ahead: None,
        behind: None,
    };
    let Some(reference) = git.head_ref(&repo.worktree).await? else {
        return Ok(status);
    };
    let reference = decode(strip_line(&reference))?;
    let Some(short) = reference.strip_prefix("refs/heads/") else {
        return Ok(status);
    };
    status.branch = Some(short.into());
    let data = git
        .read(
            &repo.worktree,
            [
                "for-each-ref",
                "--format=%(refname)%00%(upstream)",
                reference,
            ],
        )
        .await?
        .checked()?
        .stdout;
    let data = decode(&data)?;
    status.can_set_upstream = data.lines().any(|row| {
        row.split_once('\0')
            .is_some_and(|(name, _)| name == reference)
    });
    let upstream = data.lines().find_map(|row| {
        let (name, upstream) = row.split_once('\0')?;
        (name == reference && !upstream.is_empty()).then_some(upstream)
    });
    if let Some(upstream) = upstream {
        status.upstream = Some(upstream.into());
        let shallow = git
            .read(&repo.worktree, ["rev-parse", "--is-shallow-repository"])
            .await?
            .checked()?;
        if strip_line(&shallow.stdout) != b"false" {
            return Ok(status);
        }
        let spec = format!("{reference}...{upstream}");
        let result = git
            .read(
                &repo.worktree,
                ["rev-list", "--left-right", "--count", &spec, "--"],
            )
            .await?;
        if result.status.success() {
            let counts: Vec<_> = decode(&result.stdout)?.split_ascii_whitespace().collect();
            if let [left, right] = counts.as_slice() {
                status.ahead = left.parse().ok();
                status.behind = right.parse().ok();
            }
        }
    }
    Ok(status)
}

pub async fn set_upstream(
    git: &GitRunner,
    repo: &Repository,
    request: &SetRemoteUpstream,
) -> Result<(), AppError> {
    let snapshot = cached_branches(git, repo, &request.remote).await?;
    let stale = || AppError::new(ErrorCode::SnapshotExpired, "remote.trackingExpired", true);
    if request.repo_id != repo.id
        || snapshot.tracking.branch.as_deref() != Some(request.branch.as_str())
        || !snapshot.tracking.can_set_upstream
    {
        return Err(stale());
    }
    let target = snapshot
        .branches
        .iter()
        .find(|branch| {
            branch.source.reference == request.reference
                && branch.source.oid.as_deref() == Some(request.expected_oid.as_str())
        })
        .and_then(|branch| branch.tracking.as_ref())
        .ok_or_else(stale)?;
    let option = format!("--set-upstream-to={}", target.reference);
    git.read(&repo.worktree, ["branch", &option, "--", &request.branch])
        .await?
        .checked()?;
    Ok(())
}
