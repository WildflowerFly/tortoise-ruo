use super::{
    compare::resolve,
    git::{strip_line, GitError, GitRunner},
    preview::{preview, PreviewStorage},
    repository::{RepoRegistry, Repository},
    status::read_status,
};
use crate::domain::dto::{
    AppError, BranchComparisonRequest, ComparisonMode, ErrorCode, HeadState, MergeStrategy,
    MergeWrite, OperationKind,
};

pub async fn execute(
    storage: &PreviewStorage,
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    request: &MergeWrite,
) -> Result<(), AppError> {
    let invalid = || AppError::new(ErrorCode::PathUnsupported, "merge.invalidPlan", false);
    let stale = || AppError::new(ErrorCode::SnapshotExpired, "repo.snapshotExpired", true);
    let unknown = || AppError::new(ErrorCode::UnknownResult, "merge.unknownResult", false);
    let expected_head = HeadState::Branch {
        reference: request.base.clone(),
        oid: request.base_oid.clone(),
    };
    let validate = async || {
        let snapshot = registry.snapshot(git, &repo.id).await?;
        if request.generation != snapshot.generation || snapshot.head != expected_head {
            return Err(stale());
        }
        if snapshot.operation.kind != OperationKind::Idle {
            return Err(invalid());
        }
        if resolve(git, repo, &request.source).await? != request.source_oid {
            return Err(stale());
        }
        Ok(())
    };
    let dirty_check = async || {
        let (worktree, staged) = read_status(git, &repo.id, &repo.worktree).await?;
        if !worktree.files.is_empty() || !staged.files.is_empty() {
            return Err(AppError::new(ErrorCode::WorktreeDirty, "merge.dirty", true));
        }
        Ok(())
    };
    if request.repo_id != repo.id || !request.confirmed {
        return Err(invalid());
    }
    let branch = request
        .base
        .strip_prefix("refs/heads/")
        .ok_or_else(invalid)?;
    validate().await?;
    dirty_check().await?;
    let branch_options = git
        .read(
            &repo.worktree,
            [
                "config",
                "--get-all",
                &format!("branch.{branch}.mergeoptions"),
            ],
        )
        .await?;
    if branch_options.status.code() != Some(1) || !branch_options.stdout.is_empty() {
        return Err(AppError::new(
            ErrorCode::PathUnsupported,
            "merge.customOptions",
            false,
        ));
    }
    let simulation = preview(
        storage,
        git,
        repo,
        &BranchComparisonRequest {
            repo_id: repo.id.clone(),
            base: request.base.clone(),
            compare: request.source.clone(),
            mode: ComparisonMode::Snapshots,
        },
        &request.base_oid,
        &request.source_oid,
    )
    .await?;
    if simulation.limitation.is_some() {
        return Err(invalid());
    }
    let ancestor = async |left: &str, right: &str| {
        let result = git
            .read(&repo.worktree, ["merge-base", "--is-ancestor", left, right])
            .await?;
        match result.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(invalid()),
        }
    };
    let up_to_date = ancestor(&request.source_oid, &request.base_oid).await?;
    let can_ff = ancestor(&request.base_oid, &request.source_oid).await?;
    if !up_to_date && matches!(request.strategy, MergeStrategy::FastForwardOnly) && !can_ff {
        return Err(AppError::new(
            ErrorCode::PathUnsupported,
            "merge.notFastForward",
            false,
        ));
    }
    dirty_check().await?;
    validate().await?;
    if up_to_date {
        return Ok(());
    }
    let strategy = match request.strategy {
        MergeStrategy::FastForwardOnly => "--ff-only",
        MergeStrategy::AllowFastForward => "--ff",
        MergeStrategy::MergeCommit => "--no-ff",
    };
    let output = match git
        .read(
            &repo.worktree,
            [
                "-c",
                "rerere.enabled=false",
                "-c",
                "submodule.recurse=false",
                "merge",
                "--strategy=ort",
                strategy,
                "--no-squash",
                "--commit",
                "--no-edit",
                "--no-autostash",
                "--no-overwrite-ignore",
                "--",
                &request.source_oid,
            ],
        )
        .await
    {
        Ok(output) => output,
        Err(GitError::Timeout | GitError::OutputLimit) => return Err(unknown()),
        Err(error) => return Err(error.into()),
    };
    let after = registry
        .snapshot(git, &repo.id)
        .await
        .map_err(|_| unknown())?;
    let HeadState::Branch { reference, oid } = after.head else {
        return Err(unknown());
    };
    if reference != request.base {
        return Err(unknown());
    }
    if after.operation.kind == OperationKind::Merge
        && git
            .has_unmerged(&repo.worktree)
            .await
            .map_err(|_| unknown())?
    {
        return Err(AppError::new(ErrorCode::Conflict, "merge.conflict", false));
    }
    if !output.status.success()
        && oid == request.base_oid
        && after.operation.kind == OperationKind::Idle
    {
        return Err(AppError::new(ErrorCode::GitFailed, "merge.failed", false));
    }
    if !output.status.success() || after.operation.kind != OperationKind::Idle {
        return Err(unknown());
    }
    if can_ff && !matches!(request.strategy, MergeStrategy::MergeCommit) {
        if oid != request.source_oid {
            return Err(unknown());
        }
    } else {
        let parents = git
            .read(&repo.worktree, ["show", "-s", "--format=%P", &oid, "--"])
            .await
            .map_err(|_| unknown())?
            .checked()
            .map_err(|_| unknown())?;
        if !strip_line(&parents.stdout)
            .split(|byte| *byte == b' ')
            .eq([request.base_oid.as_bytes(), request.source_oid.as_bytes()])
        {
            return Err(unknown());
        }
    }
    Ok(())
}
