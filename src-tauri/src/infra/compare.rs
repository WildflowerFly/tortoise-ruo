use super::{
    git::{strip_line, GitRunner},
    repository::Repository,
};
use crate::domain::dto::{
    AppError, BranchComparison, BranchComparisonRequest, ComparisonMode, DiffSource, ErrorCode,
    FileCategory, FileEntry, StatusSection,
};
use sha2::{Digest, Sha256};

fn invalid() -> AppError {
    AppError::new(ErrorCode::PathUnsupported, "compare.invalidEndpoint", false)
}
fn text(bytes: &[u8]) -> Result<&str, AppError> {
    std::str::from_utf8(bytes).map_err(|_| invalid())
}
fn oid(value: &str) -> Result<&str, AppError> {
    if matches!(value.len(), 40 | 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(value)
    } else {
        Err(invalid())
    }
}

pub async fn branch_refs(git: &GitRunner, repo: &Repository) -> Result<Vec<String>, AppError> {
    let output = git
        .read(
            &repo.worktree,
            [
                "for-each-ref",
                "--format=%(refname)%00%(symref)",
                "refs/heads/",
                "refs/remotes/",
            ],
        )
        .await?
        .checked()?;
    Ok(output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|row| {
            let (name, _) = std::str::from_utf8(row)
                .ok()?
                .split_once('\0')
                .filter(|(_, target)| target.is_empty())?;
            Some(name.to_owned())
        })
        .collect())
}

pub(super) async fn resolve(
    git: &GitRunner,
    repo: &Repository,
    reference: &str,
) -> Result<String, AppError> {
    if !(reference.starts_with("refs/heads/") || reference.starts_with("refs/remotes/")) {
        return Err(invalid());
    }
    let checked = git
        .read(&repo.worktree, ["check-ref-format", reference])
        .await?;
    if !checked.status.success() {
        return Err(invalid());
    }
    let spec = format!("{reference}^{{commit}}");
    let result = git
        .read(
            &repo.worktree,
            ["rev-parse", "--verify", "--end-of-options", &spec],
        )
        .await?
        .checked()?;
    Ok(oid(text(strip_line(&result.stdout))?)?.into())
}

pub async fn compare_branches(
    git: &GitRunner,
    repo: &Repository,
    request: &BranchComparisonRequest,
) -> Result<BranchComparison, AppError> {
    if request.repo_id != repo.id {
        return Err(invalid());
    }
    let base_oid = resolve(git, repo, &request.base).await?;
    let compare_oid = if request.base == request.compare {
        base_oid.clone()
    } else {
        resolve(git, repo, &request.compare).await?
    };
    let bases = git
        .read(
            &repo.worktree,
            ["merge-base", "--all", &base_oid, &compare_oid],
        )
        .await?;
    let merge_bases = if bases.status.code() == Some(1) && bases.stdout.is_empty() {
        Vec::new()
    } else {
        text(&bases.checked()?.stdout)?
            .lines()
            .map(|line| oid(line).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()?
    };
    let (mode, left_oid) = match (&request.mode, merge_bases.as_slice()) {
        (ComparisonMode::MergeBase, [only]) => (ComparisonMode::MergeBase, only.clone()),
        _ => (ComparisonMode::Snapshots, base_oid.clone()),
    };
    let symmetric = format!("{base_oid}...{compare_oid}");
    let counts = git
        .read(
            &repo.worktree,
            ["rev-list", "--left-right", "--count", &symmetric, "--"],
        )
        .await?
        .checked()?;
    let (base_only, compare_only) = text(strip_line(&counts.stdout))?
        .split_once('\t')
        .ok_or_else(invalid)?;
    let forward = format!("{base_oid}..{compare_oid}");
    let backward = format!("{compare_oid}..{base_oid}");
    let changes = StatusSectionBuilder::build(git, repo, &left_oid, &compare_oid)
        .await?
        .0;
    Ok(BranchComparison {
        snapshot_id: comparison_id(repo, &left_oid, &compare_oid),
        base_only: base_only.parse().map_err(|_| invalid())?,
        compare_only: compare_only.parse().map_err(|_| invalid())?,
        base_commits: commit_list(git, repo, &backward).await?,
        compare_commits: commit_list(git, repo, &forward).await?,
        base_oid,
        compare_oid,
        left_oid,
        mode,
        merge_bases,
        changes,
    })
}

async fn commit_list(
    git: &GitRunner,
    repo: &Repository,
    range: &str,
) -> Result<Vec<String>, AppError> {
    let result = git
        .read(&repo.worktree, ["rev-list", "--max-count=50", range, "--"])
        .await?
        .checked()?;
    text(&result.stdout)?
        .lines()
        .map(|line| oid(line).map(str::to_owned))
        .collect()
}

pub(super) fn comparison_id(repo: &Repository, left: &str, right: &str) -> String {
    let mut hash = Sha256::new();
    for value in [repo.id.0.as_str(), left, right] {
        hash.update(value.as_bytes());
        hash.update([0]);
    }
    format!("{:x}", hash.finalize())
}

pub(super) struct StatusSectionBuilder(pub StatusSection, pub Vec<Vec<u8>>);
impl StatusSectionBuilder {
    pub(super) async fn build(
        git: &GitRunner,
        repo: &Repository,
        left: &str,
        right: &str,
    ) -> Result<Self, AppError> {
        let (left, right) = (oid(left)?, oid(right)?);
        let base = [
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--ignore-submodules=none",
            "-z",
        ];
        let names = git
            .read(
                &repo.worktree,
                base.into_iter().chain(["--name-status", left, right, "--"]),
            )
            .await?
            .checked()?;
        let stats = git
            .read(
                &repo.worktree,
                base.into_iter().chain(["--numstat", left, right, "--"]),
            )
            .await?
            .checked()?;
        let names: Vec<_> = names.stdout.split_terminator_nul().collect();
        let stats: Vec<_> = stats.stdout.split_terminator_nul().collect();
        if names.len() != stats.len() * 2 {
            return Err(invalid());
        }
        let snapshot = comparison_id(repo, left, right);
        let mut section = StatusSection {
            files: Vec::new(),
            additions: 0,
            deletions: 0,
            unknown_count: 0,
        };
        let mut paths = Vec::new();
        for (pair, stat) in names.as_chunks::<2>().0.iter().zip(stats) {
            let status = text(pair[0])?;
            let path = pair[1];
            let mut fields = stat.splitn(3, |byte| *byte == b'\t');
            let add = fields
                .next()
                .and_then(|val| text(val).ok()?.parse::<u32>().ok());
            let del = fields
                .next()
                .and_then(|val| text(val).ok()?.parse::<u32>().ok());
            if fields.next() != Some(path) {
                return Err(invalid());
            }
            section.additions = section.additions.saturating_add(add.unwrap_or(0));
            section.deletions = section.deletions.saturating_add(del.unwrap_or(0));
            section.unknown_count += u32::from(add.is_none() || del.is_none());
            let mut hash = Sha256::new();
            hash.update(snapshot.as_bytes());
            hash.update(path);
            section.files.push(FileEntry {
                file_id: format!("{:x}", hash.finalize()),
                display_path: String::from_utf8_lossy(path).into(),
                old_path: None,
                index_status: status.into(),
                worktree_status: status.into(),
                source: DiffSource::Commits {
                    base: left.into(),
                    compare: right.into(),
                },
                category: if add.is_none() {
                    FileCategory::Binary
                } else {
                    FileCategory::Text
                },
                additions: add,
                deletions: del,
            });
            paths.push(path.to_vec());
        }
        Ok(Self(section, paths))
    }
}

trait SplitNul {
    fn split_terminator_nul(&self) -> impl Iterator<Item = &[u8]>;
}
impl SplitNul for [u8] {
    fn split_terminator_nul(&self) -> impl Iterator<Item = &[u8]> {
        self.strip_suffix(&[0])
            .unwrap_or(self)
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
    }
}
