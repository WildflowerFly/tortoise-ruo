use super::{
    git::{strip_line, GitError, GitRunner},
    repository::{RepoRegistry, Repository},
    status::read_status,
};
use crate::domain::dto::{
    AppError, CommitChanges, CommitResult, ErrorCode, HeadState, OperationKind,
};

pub async fn commit_changes(
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    request: &CommitChanges,
    amend: bool,
) -> Result<CommitResult, AppError> {
    let error = |code, key, retryable| AppError::new(code, key, retryable).for_repo(&repo.id);
    if request.summary.trim().is_empty()
        || request.summary.contains(['\r', '\n', '\0'])
        || request.body.contains('\0')
        || request.summary.len().saturating_add(request.body.len()) > 64 * 1024
    {
        return Err(error(
            ErrorCode::CommitMessageInvalid,
            "commit.messageInvalid",
            false,
        ));
    }
    if amend && !request.confirmed {
        return Err(error(
            ErrorCode::CommitUnconfirmed,
            "commit.confirmAmend",
            false,
        ));
    }
    let snapshot = registry.snapshot(git, &request.repo_id).await?;
    if request.repo_id != repo.id || snapshot.generation != request.generation {
        return Err(error(
            ErrorCode::SnapshotExpired,
            "repo.snapshotExpired",
            true,
        ));
    }
    if !matches!(snapshot.operation.kind, OperationKind::Idle)
        || (amend && matches!(snapshot.head, HeadState::Unborn { .. }))
    {
        return Err(error(
            ErrorCode::PathUnsupported,
            "commit.invalidState",
            false,
        ));
    }
    if !amend
        && read_status(git, &repo.id, &repo.worktree)
            .await?
            .1
            .files
            .is_empty()
    {
        return Err(error(
            ErrorCode::NothingStaged,
            "commit.nothingStaged",
            false,
        ));
    }
    for ident in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        if !git
            .read(&repo.worktree, ["var", ident])
            .await?
            .status
            .success()
        {
            return Err(error(
                ErrorCode::CommitIdentityMissing,
                "commit.identityMissing",
                false,
            ));
        }
    }
    let before = git.head_oid(&repo.worktree).await?;
    let expected = match &snapshot.head {
        HeadState::Branch { oid, .. } | HeadState::Detached { oid } => Some(oid.as_bytes()),
        HeadState::Unborn { .. } => None,
    };
    if before.as_deref().map(strip_line) != expected {
        return Err(error(
            ErrorCode::SnapshotExpired,
            "repo.snapshotExpired",
            true,
        ));
    }
    let mut message = request.summary.trim().to_owned();
    if !request.body.is_empty() {
        message.push_str("\n\n");
        message.push_str(&request.body);
    }
    if !message.ends_with('\n') {
        message.push('\n');
    }
    let mut args = vec![
        "-c",
        "core.editor=false",
        "commit",
        "--cleanup=verbatim",
        "--file=-",
    ];
    if amend {
        args.push("--amend");
        args.push("--no-edit");
    }
    let unknown = || error(ErrorCode::UnknownResult, "commit.unknownResult", false);
    let outcome = match git
        .with_input(&repo.worktree, &args, message.as_bytes())
        .await
    {
        Ok(outcome) => outcome,
        Err(GitError::Timeout | GitError::OutputLimit) => return Err(unknown()),
        Err(error) => return Err(error.into()),
    };
    let after = git.head_oid(&repo.worktree).await.map_err(|_| unknown())?;
    if !outcome.status.success() {
        if before != after {
            return Err(unknown());
        }
        // Hook and Git stderr are not a stable or safe IPC payload.
        return Err(error(ErrorCode::GitFailed, "commit.failed", true));
    }
    let oid = after.as_deref().map(strip_line).ok_or_else(unknown)?;
    if !matches!(oid.len(), 40 | 64) || !oid.iter().all(u8::is_ascii_hexdigit) {
        return Err(unknown());
    }
    Ok(CommitResult {
        oid: String::from_utf8_lossy(oid).into_owned(),
    })
}
