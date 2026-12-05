use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use url::Url;

use super::{
    git::{strip_line, GitRunner, Transport},
    preferences::Preferences,
    repository::Repository,
};
use crate::domain::dto::{
    AppError, ErrorCode, RemoteConnection, RemoteEdit, RemoteEditAction, RemoteRemovalImpact,
    RemoteSummary,
};

pub(super) fn invalid(key: &str) -> AppError {
    AppError::new(ErrorCode::PathUnsupported, key, false)
}
pub(super) fn decode(bytes: &[u8]) -> Result<&str, AppError> {
    std::str::from_utf8(bytes).map_err(|_| invalid("remote.encoding"))
}

fn valid_name(name: &str) -> bool {
    name.len() <= 100
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        && !name.contains("..")
        && !name.ends_with('.')
        && !name.ends_with(".lock")
}

fn ssh_parts(value: &str) -> Option<(&str, &str)> {
    let (authority, path) = value.split_once(':')?;
    let (user, host) = authority.split_once('@')?;
    if user.is_empty()
        || host.is_empty()
        || path.is_empty()
        || !user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        || !host.as_bytes()[0].is_ascii_alphanumeric()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
    {
        return None;
    }
    Some((host, path))
}

fn valid_url(value: &str) -> bool {
    if value.len() > 2048
        || value.is_empty()
        || value.contains(['\\', '?', '#'])
        || value.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    if value.starts_with("https://") || value.starts_with("ssh://") {
        return Url::parse(value).is_ok_and(|url| {
            url.host_str().is_some()
                && url.password().is_none()
                && (url.scheme() == "ssh" || url.username().is_empty())
                && !url.path().trim_matches('/').is_empty()
        });
    }
    ssh_parts(value).is_some_and(|(_, path)| !path.starts_with(':'))
}

fn preview(value: &[u8]) -> String {
    let Ok(value) = std::str::from_utf8(value) else {
        return "[地址已隐藏]".into();
    };
    if let Ok(url) = Url::parse(value) {
        if matches!(url.scheme(), "http" | "https" | "ssh" | "git") {
            if let Some(host) = url.host_str() {
                let port = url
                    .port()
                    .map(|port| format!(":{port}"))
                    .unwrap_or_default();
                return format!("{}://{host}{port}/…", url.scheme());
            }
        }
    }
    if let Some((host, _)) = ssh_parts(value) {
        return format!("ssh://{host}/…");
    }
    "[地址已隐藏]".into()
}

pub(super) async fn names(git: &GitRunner, repo: &Repository) -> Result<Vec<String>, AppError> {
    let raw = git
        .read(&repo.worktree, ["remote"])
        .await?
        .checked()?
        .stdout;
    Ok(decode(&raw)?.lines().map(str::to_owned).collect())
}

pub(super) async fn contact_transport(
    git: &GitRunner,
    repo: &Repository,
    name: &str,
) -> Result<Transport, AppError> {
    if !valid_name(name) || !names(git, repo).await?.iter().any(|item| item == name) {
        return Err(invalid("remote.notFound"));
    }
    let output = git
        .read(&repo.worktree, ["remote", "get-url", "--", name])
        .await?
        .checked()?;
    let url = decode(strip_line(&output.stdout))?;
    if valid_url(url) {
        Ok(if url.starts_with("https://") {
            Transport::Https
        } else {
            Transport::Ssh
        })
    } else if !url.chars().any(char::is_control)
        && std::path::Path::new(url).is_absolute()
        && (!cfg!(windows) || url.as_bytes().get(1) == Some(&b':'))
        && !url.starts_with("//")
    {
        Ok(Transport::LocalPath)
    } else {
        Err(invalid("remote.transportUnsupported"))
    }
}

async fn displayed_url(
    git: &GitRunner,
    repo: &Repository,
    name: &str,
    push: bool,
) -> Result<Option<String>, AppError> {
    let mut args = vec!["remote", "get-url"];
    if push {
        args.push("--push");
    }
    args.extend(["--", name]);
    let output = git.read(&repo.worktree, args).await?;
    Ok(output
        .status
        .success()
        .then(|| preview(strip_line(&output.stdout))))
}

pub async fn list(
    git: &GitRunner,
    repo: &Repository,
    preferences: &Preferences,
) -> Result<Vec<RemoteSummary>, AppError> {
    let active = preferences.default_remote(&repo.common_dir).await;
    let mut result = Vec::new();
    for name in names(git, repo).await? {
        result.push(RemoteSummary {
            fetch_url: displayed_url(git, repo, &name, false).await?,
            push_url: displayed_url(git, repo, &name, true).await?,
            default: active.as_ref() == Some(&name),
            name,
            last_contact_at: None,
            connection: RemoteConnection::Unknown,
        });
    }
    Ok(result)
}

pub async fn removal_impact(
    git: &GitRunner,
    repo: &Repository,
    name: &str,
) -> Result<RemoteRemovalImpact, AppError> {
    if !valid_name(name) || !names(git, repo).await?.iter().any(|item| item == name) {
        return Err(invalid("remote.nameInvalid"));
    }
    let prefix = format!("refs/remotes/{name}/");
    let field = format!("remote.{name}.fetch");
    let refspec = git
        .read(&repo.worktree, ["config", "--null", "--get-all", &field])
        .await?;
    let expected = format!("refs/heads/*:{prefix}*");
    let mut targets = BTreeSet::new();
    if refspec.status.success() {
        for entry in refspec
            .stdout
            .strip_suffix(&[0])
            .unwrap_or(&refspec.stdout)
            .split(|byte| *byte == 0)
        {
            let entry = decode(entry)?;
            let entry = entry.strip_prefix('+').unwrap_or(entry);
            if entry != expected {
                return Err(invalid("remote.customFetchMapping"));
            }
            targets.insert(entry);
        }
    } else if refspec.status.code() != Some(1) {
        return Err(invalid("remote.configInvalid"));
    }
    let refs = git
        .read(
            &repo.worktree,
            [
                "for-each-ref",
                "--format=%(refname)%00%(objectname)",
                &prefix,
            ],
        )
        .await?
        .checked()?
        .stdout;
    let mut tracking_refs = Vec::new();
    if !targets.is_empty() {
        for line in decode(&refs)?.lines() {
            let (reference, _) = line
                .split_once('\0')
                .ok_or_else(|| invalid("remote.configInvalid"))?;
            tracking_refs.push(reference.to_owned());
        }
    }
    let configured = git
        .read(
            &repo.worktree,
            ["config", "--null", "--get-regexp", r"^branch\..*\.remote$"],
        )
        .await?;
    let mut branches = BTreeSet::new();
    if configured.status.success() {
        for entry in configured
            .stdout
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
        {
            let (key, value) = decode(entry)?
                .split_once('\n')
                .ok_or_else(|| invalid("remote.configInvalid"))?;
            if value == name {
                let branch = key
                    .strip_prefix("branch.")
                    .and_then(|key| key.strip_suffix(".remote"))
                    .ok_or_else(|| invalid("remote.configInvalid"))?;
                branches.insert(branch.to_owned());
            }
        }
    } else if configured.status.code() != Some(1) {
        return Err(invalid("remote.configInvalid"));
    }
    let branches: Vec<_> = branches.into_iter().collect();
    // Bind the mapping, ref tips and affected branches; do not hash configured URLs.
    let mut hash = Sha256::new();
    hash.update(name.as_bytes());
    hash.update([0]);
    hash.update(&refspec.stdout);
    hash.update([0]);
    hash.update(&refs);
    for branch in &branches {
        hash.update(branch.as_bytes());
        hash.update([0]);
    }
    Ok(RemoteRemovalImpact {
        branches,
        tracking_refs,
        token: format!("{:x}", hash.finalize()),
    })
}

pub async fn edit(
    git: &GitRunner,
    repo: &Repository,
    preferences: &Preferences,
    request: &RemoteEdit,
) -> Result<(), AppError> {
    let name = &request.name;
    if request.repo_id != repo.id || !valid_name(name) {
        return Err(invalid("remote.nameInvalid"));
    }
    let exists = names(git, repo).await?.iter().any(|item| item == name);
    if exists == matches!(request.action, RemoteEditAction::Add { .. }) {
        return Err(invalid(if exists {
            "remote.alreadyExists"
        } else {
            "remote.notFound"
        }));
    }
    let config = |suffix| format!("remote.{name}.{suffix}");
    match &request.action {
        RemoteEditAction::Add { url } => {
            if !valid_url(url) {
                return Err(invalid("remote.urlInvalid"));
            }
            git.read(&repo.worktree, ["remote", "add", "--", name, url])
                .await?
                .checked()?;
        }
        RemoteEditAction::FetchUrl { url } | RemoteEditAction::PushUrl { url } => {
            if !valid_url(url) {
                return Err(invalid("remote.urlInvalid"));
            }
            let field = if matches!(request.action, RemoteEditAction::PushUrl { .. }) {
                config("pushurl")
            } else {
                config("url")
            };
            // Only update a single local entry; do not collapse a configured multi-URL remote.
            let values = git
                .read(&repo.worktree, ["config", "--null", "--get-all", &field])
                .await?;
            let local = git
                .read(
                    &repo.worktree,
                    ["config", "--local", "--null", "--get-all", &field],
                )
                .await?;
            if values.stdout != local.stdout
                || values.stdout.iter().filter(|b| **b == 0).count() > 1
            {
                return Err(invalid("remote.multiUrl"));
            }
            git.read(&repo.worktree, ["config", "--local", &field, url])
                .await?
                .checked()?;
        }
        RemoteEditAction::Remove { impact } => {
            if *impact != removal_impact(git, repo, name).await? {
                return Err(AppError::new(
                    ErrorCode::SnapshotExpired,
                    "remote.removalExpired",
                    true,
                ));
            }
            git.read(&repo.worktree, ["remote", "remove", "--", name])
                .await?
                .checked()?;
            if preferences.default_remote(&repo.common_dir).await.as_ref() == Some(name) {
                preferences
                    .set_default_remote(&repo.common_dir, None)
                    .await
                    .map_err(|_| {
                        AppError::new(
                            ErrorCode::UnknownResult,
                            "remote.defaultCleanupFailed",
                            false,
                        )
                    })?;
            }
        }
        RemoteEditAction::Default => {
            preferences
                .set_default_remote(&repo.common_dir, Some(name.clone()))
                .await?
        }
    }
    Ok(())
}
