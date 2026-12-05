use sha2::{Digest, Sha256};

use super::{
    compare::{comparison_id, StatusSectionBuilder},
    git::{strip_line, GitRunner},
    repository::{RepoRegistry, Repository},
    status::read_status,
};
use crate::domain::dto::{
    AppError, CommitComparison, ErrorCode, HeadState, HistoryCursor, HistoryDetail, HistoryPage,
    HistoryRow, HistoryWrite, OperationKind,
};

const PAGE_SIZE: u32 = 100;
const ROW_FORMAT: &str = "--format=%H%x00%P%x00%s%x00%an%x00%aI";
const DETAIL_FORMAT: &str =
    "--format=%H%x00%P%x00%s%x00%an%x00%aI%x00%ae%x00%cn%x00%ce%x00%cI%x00%B";

fn invalid() -> AppError {
    AppError::new(ErrorCode::PathUnsupported, "history.invalidCommit", false)
}
fn stale() -> AppError {
    AppError::new(ErrorCode::SnapshotExpired, "history.snapshotExpired", true)
}
pub(super) fn is_oid(oid: &str) -> bool {
    matches!(oid.len(), 40 | 64) && oid.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) async fn commit_oid(
    git: &GitRunner,
    repo: &Repository,
    value: &str,
) -> Result<String, AppError> {
    if !is_oid(value) {
        return Err(invalid());
    }
    let result = git.read(&repo.worktree, ["cat-file", "-t", value]).await?;
    if !result.status.success() || strip_line(&result.stdout) != b"commit" {
        return Err(invalid());
    }
    Ok(value.to_ascii_lowercase())
}

fn row(fields: &[&[u8]]) -> Result<HistoryRow, AppError> {
    let strict = |bytes| std::str::from_utf8(bytes).map_err(|_| invalid());
    let oid = strict(fields[0])?;
    let parents: Vec<_> = strict(fields[1])?
        .split_ascii_whitespace()
        .map(str::to_owned)
        .collect();
    if !is_oid(oid) || parents.iter().any(|parent| !is_oid(parent)) {
        return Err(invalid());
    }
    Ok(HistoryRow {
        oid: oid.into(),
        parents,
        subject: String::from_utf8_lossy(fields[2]).into(),
        author: String::from_utf8_lossy(fields[3]).into(),
        authored_at: strict(fields[4])?.into(),
    })
}

async fn roots(git: &GitRunner, repo: &Repository) -> Result<Vec<String>, AppError> {
    // Non-commit tag targets have an empty peeled commit or a non-commit type; omit them.
    let refs = git
        .read(
            &repo.worktree,
            [
                "for-each-ref",
                "--format=%(objecttype) %(objectname) %(*objecttype) %(*objectname)",
                "refs/heads/",
                "refs/remotes/",
                "refs/tags/",
            ],
        )
        .await?
        .checked()?;
    let mut tips = Vec::new();
    for entry in std::str::from_utf8(&refs.stdout)
        .map_err(|_| invalid())?
        .lines()
    {
        let fields: Vec<_> = entry.split_ascii_whitespace().collect();
        let oid = match fields.as_slice() {
            ["commit", oid] | ["tag", _, "commit", oid] => oid,
            _ => continue,
        };
        if !is_oid(oid) {
            return Err(invalid());
        }
        tips.push((*oid).to_owned());
    }
    if let Some(head) = git.head_oid(&repo.worktree).await? {
        let value = std::str::from_utf8(strip_line(&head)).map_err(|_| invalid())?;
        if !is_oid(value) {
            return Err(invalid());
        }
        tips.push(value.into());
    }
    tips.sort_unstable();
    tips.dedup();
    Ok(tips)
}

pub async fn history(
    git: &GitRunner,
    repo: &Repository,
    cursor: Option<HistoryCursor>,
) -> Result<HistoryPage, AppError> {
    let tips = roots(git, repo).await?;
    let mut input = tips.join("\n");
    input.push('\n');
    let mut hash = Sha256::new();
    hash.update(repo.id.0.as_bytes());
    hash.update([0]);
    hash.update(input.as_bytes());
    let snapshot = format!("{:x}", hash.finalize());
    let offset = match cursor {
        Some(cursor)
            if cursor.snapshot == snapshot
                && cursor.offset.is_multiple_of(PAGE_SIZE)
                && cursor.offset <= u32::MAX - PAGE_SIZE =>
        {
            cursor.offset
        }
        Some(_) => return Err(stale()),
        None => 0,
    };
    if tips.is_empty() {
        return Ok(HistoryPage {
            rows: Vec::new(),
            next: None,
        });
    }
    let skip = format!("--skip={offset}");
    let result = git
        .with_input(
            &repo.worktree,
            &[
                "--no-replace-objects",
                "log",
                "--stdin",
                "--topo-order",
                "--no-notes",
                "--no-show-signature",
                "--no-decorate",
                "--encoding=UTF-8",
                "--max-count=101",
                &skip,
                ROW_FORMAT,
                "-z",
                "--",
            ],
            input.as_bytes(),
        )
        .await?
        .checked()?;
    let data = result.stdout.strip_suffix(&[0]).unwrap_or(&result.stdout);
    let fields: Vec<_> = if result.stdout.is_empty() {
        Vec::new()
    } else {
        data.split(|byte| *byte == 0).collect()
    };
    let (records, tail) = fields.as_chunks::<5>();
    if !tail.is_empty() {
        return Err(invalid());
    }
    let mut rows: Vec<_> = records
        .iter()
        .map(|record| row(record))
        .collect::<Result<_, _>>()?;
    let next = if rows.len() > PAGE_SIZE as usize {
        rows.truncate(PAGE_SIZE as usize);
        Some(HistoryCursor {
            snapshot,
            offset: offset + PAGE_SIZE,
        })
    } else {
        None
    };
    Ok(HistoryPage { rows, next })
}

pub async fn detail(
    git: &GitRunner,
    repo: &Repository,
    value: &str,
) -> Result<HistoryDetail, AppError> {
    let oid = commit_oid(git, repo, value).await?;
    let result = git
        .read(
            &repo.worktree,
            [
                "--no-replace-objects",
                "show",
                "-s",
                "--no-notes",
                "--no-show-signature",
                "--no-decorate",
                "--encoding=UTF-8",
                DETAIL_FORMAT,
                "-z",
                &oid,
                "--",
            ],
        )
        .await?
        .checked()?;
    let raw = result.stdout.strip_suffix(&[0]).unwrap_or(&result.stdout);
    let fields: Vec<_> = raw.splitn(10, |byte| *byte == 0).collect();
    if fields.len() != 10 {
        return Err(invalid());
    }
    let commit = row(&fields)?;
    let base = if let Some(parent) = commit.parents.first() {
        parent.clone()
    } else {
        let output = git
            .with_input(
                &repo.worktree,
                &["hash-object", "-t", "tree", "--stdin"],
                b"",
            )
            .await?
            .checked()?;
        let empty = std::str::from_utf8(strip_line(&output.stdout)).map_err(|_| invalid())?;
        if !is_oid(empty) {
            return Err(invalid());
        }
        empty.into()
    };
    let text = |index: usize| String::from_utf8_lossy(fields[index]).into_owned();
    Ok(HistoryDetail {
        commit,
        author_email: text(5),
        committer: text(6),
        committer_email: text(7),
        committed_at: text(8),
        message: text(9),
        comparison: compare_trees(git, repo, &base, &oid).await?,
    })
}

pub async fn compare_commits(
    git: &GitRunner,
    repo: &Repository,
    left: &str,
    right: &str,
) -> Result<CommitComparison, AppError> {
    let left = commit_oid(git, repo, left).await?;
    let right = commit_oid(git, repo, right).await?;
    compare_trees(git, repo, &left, &right).await
}

async fn compare_trees(
    git: &GitRunner,
    repo: &Repository,
    left: &str,
    right: &str,
) -> Result<CommitComparison, AppError> {
    Ok(CommitComparison {
        snapshot_id: comparison_id(repo, left, right),
        changes: StatusSectionBuilder::build(git, repo, left, right).await?.0,
    })
}

pub async fn mutate_history(
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    request: &HistoryWrite,
    revert: bool,
) -> Result<(), AppError> {
    if !request.confirmed || request.repo_id != repo.id {
        return Err(invalid());
    }
    let oid = commit_oid(git, repo, &request.oid).await?;
    if revert {
        let parents = git
            .read(&repo.worktree, ["rev-list", "--parents", "-n1", &oid, "--"])
            .await?
            .checked()?;
        if parents
            .stdout
            .split(|byte| byte.is_ascii_whitespace())
            .filter(|field| !field.is_empty())
            .count()
            > 2
        {
            return Err(AppError::new(
                ErrorCode::PathUnsupported,
                "history.revertMergeRequiresMainline",
                false,
            ));
        }
    }
    let (worktree, staged) = read_status(git, &repo.id, &repo.worktree).await?;
    if !worktree.files.is_empty() || !staged.files.is_empty() {
        return Err(AppError::new(
            ErrorCode::WorktreeDirty,
            "history.dirty",
            true,
        ));
    }
    let current = registry.snapshot(git, &repo.id).await?;
    if current.head != request.expected_head || current.generation != request.generation {
        return Err(stale());
    }
    if !matches!(current.operation.kind, OperationKind::Idle)
        || (revert && matches!(current.head, HeadState::Unborn { .. }))
    {
        return Err(invalid());
    }
    let args: &[&str] = if revert {
        &["-c", "rerere.enabled=false", "revert", "--no-edit", &oid]
    } else {
        &[
            "switch",
            "--detach",
            "--no-guess",
            "--no-recurse-submodules",
            "--",
            &oid,
        ]
    };
    let unknown = || AppError::new(ErrorCode::UnknownResult, "history.unknownResult", false);
    let result = match git.read(&repo.worktree, args).await {
        Ok(result) => result,
        Err(super::git::GitError::Timeout | super::git::GitError::OutputLimit) => {
            return Err(unknown())
        }
        Err(error) => return Err(error.into()),
    };
    // Watchers may advance the generation during this operation; read Git directly to classify actual state.
    let after = git.head_oid(&repo.worktree).await.map_err(|_| unknown())?;
    if revert
        && git
            .has_unmerged(&repo.worktree)
            .await
            .map_err(|_| unknown())?
    {
        return Err(AppError::new(
            ErrorCode::Conflict,
            "history.revertConflict",
            false,
        ));
    }
    let after = after.as_deref().map(strip_line);
    if revert {
        let prior = match &current.head {
            HeadState::Branch { oid, .. } | HeadState::Detached { oid } => oid.as_bytes(),
            _ => unreachable!(),
        };
        if !result.status.success() && after == Some(prior) {
            return Err(AppError::new(
                ErrorCode::GitFailed,
                "history.writeFailed",
                false,
            ));
        }
        if !result.status.success() || after.is_none() || after == Some(prior) {
            return Err(unknown());
        }
    } else {
        let detached = git
            .head_ref(&repo.worktree)
            .await
            .map_err(|_| unknown())?
            .is_none();
        if !result.status.success() || !detached || after != Some(oid.as_bytes()) {
            return Err(unknown());
        }
    }
    Ok(())
}
