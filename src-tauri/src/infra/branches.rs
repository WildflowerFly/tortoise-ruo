use super::{
    git::{GitError, GitRunner},
    history::commit_oid,
    repository::{RepoRegistry, Repository},
    status::read_status,
};
use crate::domain::dto::{
    AppError, BranchEdit, BranchWrite, ErrorCode, HeadState, LocalBranch, OperationKind,
};

fn invalid() -> AppError {
    AppError::new(ErrorCode::PathUnsupported, "branch.invalidReference", false)
}
fn stale() -> AppError {
    AppError::new(ErrorCode::SnapshotExpired, "branch.snapshotExpired", true)
}
fn in_use() -> AppError {
    AppError::new(ErrorCode::BranchInUse, "branch.inUse", false)
}

pub async fn list(git: &GitRunner, repo: &Repository) -> Result<Vec<LocalBranch>, AppError> {
    let output = git.read(&repo.worktree, ["for-each-ref", "--sort=refname", "--format=%(refname)%00%(objectname)%00%(HEAD)%00%(if)%(worktreepath)%(then)1%(else)0%(end)%00%(upstream)", "refs/heads/"]).await?.checked()?;
    // Worktree paths are never exposed to the renderer. Ref names cannot contain record separators.
    output
        .stdout
        .split(|byte| *byte == b'\n')
        .filter(|record| !record.is_empty())
        .map(|record| {
            let record = record.strip_suffix(b"\r").unwrap_or(record);
            let mut fields = record.split(|byte| *byte == 0);
            let name = fields
                .next()
                .and_then(|field| std::str::from_utf8(field).ok())
                .and_then(|field| field.strip_prefix("refs/heads/"))
                .ok_or_else(invalid)?;
            let oid = fields
                .next()
                .and_then(|field| std::str::from_utf8(field).ok())
                .filter(|oid| super::history::is_oid(oid))
                .ok_or_else(invalid)?;
            let current = fields.next().ok_or_else(invalid)? == b"*";
            let checked_out = fields.next().ok_or_else(invalid)? == b"1";
            let upstream = fields.next().ok_or_else(invalid)?;
            Ok(LocalBranch {
                name: name.into(),
                oid: oid.into(),
                current,
                checked_out,
                upstream: (!upstream.is_empty())
                    .then(|| String::from_utf8_lossy(upstream).into_owned()),
            })
        })
        .collect()
}

pub async fn edit(
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    request: &BranchWrite,
) -> Result<(), AppError> {
    if !git.validate_branch(&repo.worktree, &request.name).await? {
        return Err(AppError::new(
            ErrorCode::BranchNameInvalid,
            "branch.invalidName",
            false,
        ));
    }
    let current = registry.snapshot(git, &repo.id).await?;
    if current.head != request.expected_head || current.generation != request.generation {
        return Err(stale());
    }
    if !matches!(current.operation.kind, OperationKind::Idle) {
        return Err(invalid());
    }
    let branches = list(git, repo).await?;
    let name = &request.name;
    let existing = branches.iter().find(|branch| branch.name == *name);
    let unknown = || AppError::new(ErrorCode::UnknownResult, "branch.unknownResult", false);
    let start;
    let args: &[&str] = match &request.edit {
        BranchEdit::Create { start: requested } => {
            if existing.is_some()
                || matches!(&current.head, HeadState::Unborn { reference } if reference == &format!("refs/heads/{name}"))
            {
                return Err(stale());
            }
            start = commit_oid(git, repo, requested).await?;
            &["branch", "--no-track", "--", name, &start]
        }
        BranchEdit::Switch { oid } | BranchEdit::Delete { oid } => {
            let branch = existing
                .filter(|branch| branch.oid == *oid)
                .ok_or_else(stale)?;
            if matches!(request.edit, BranchEdit::Switch { .. }) {
                if branch.current {
                    return Ok(());
                }
                if branch.checked_out {
                    return Err(in_use());
                }
                let (worktree, staged) = read_status(git, &repo.id, &repo.worktree).await?;
                if !worktree.files.is_empty() || !staged.files.is_empty() {
                    return Err(AppError::new(
                        ErrorCode::WorktreeDirty,
                        "branch.dirty",
                        true,
                    ));
                }
                &[
                    "switch",
                    "--no-guess",
                    "--no-recurse-submodules",
                    "--",
                    name,
                ]
            } else {
                if branch.current || branch.checked_out {
                    return Err(in_use());
                }
                let head = match &current.head {
                    HeadState::Branch { oid, .. } | HeadState::Detached { oid } => oid,
                    _ => return Err(invalid()),
                };
                let ancestor = git
                    .read(&repo.worktree, ["merge-base", "--is-ancestor", oid, head])
                    .await?;
                if ancestor.status.code() == Some(1) {
                    return Err(AppError::new(
                        ErrorCode::BranchUnmerged,
                        "branch.unmerged",
                        false,
                    ));
                }
                ancestor.checked()?;
                // Native safe deletion also applies Git's own upstream and worktree protections.
                &["branch", "-d", "--", name]
            }
        }
    };
    let fresh = registry.snapshot(git, &repo.id).await?;
    if fresh.head != current.head
        || fresh.generation != current.generation
        || !matches!(fresh.operation.kind, OperationKind::Idle)
    {
        return Err(stale());
    }
    let result = match git.read(&repo.worktree, args).await {
        Ok(result) => result,
        Err(GitError::Timeout | GitError::OutputLimit) => return Err(unknown()),
        Err(error) => return Err(error.into()),
    };
    let after = list(git, repo).await.map_err(|_| unknown())?;
    let branch = after.iter().find(|branch| branch.name == *name);
    let success = match &request.edit {
        BranchEdit::Create { start } => {
            branch.is_some_and(|branch| branch.oid.eq_ignore_ascii_case(start))
        }
        BranchEdit::Switch { oid } => {
            branch.is_some_and(|branch| branch.current && branch.oid == *oid)
        }
        BranchEdit::Delete { .. } => branch.is_none(),
    };
    if success && result.status.success() {
        Ok(())
    } else if success
        || result.status.success()
        || (matches!(request.edit, BranchEdit::Switch { .. })
            && branch.is_some_and(|branch| branch.current))
    {
        Err(unknown())
    } else if branch.is_some_and(|branch| branch.checked_out && !branch.current) {
        Err(in_use())
    } else {
        Err(AppError::new(
            ErrorCode::GitFailed,
            "branch.writeFailed",
            false,
        ))
    }
}
