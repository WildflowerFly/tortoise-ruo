use super::{
    git::{GitError, GitRunner},
    repository::{RepoRegistry, Repository},
    status::{status_bytes, status_paths},
};
use crate::domain::dto::{
    AppError, ChangeFiles, DiffSource, ErrorCode, FileAction, FileCategory, HeadState,
    OperationKind,
};
use cap_fs_ext::DirExt;
use cap_std::{ambient_authority, fs::Dir};
use std::{
    collections::{BTreeSet, HashSet},
    path::{Component, Path, PathBuf},
};

pub async fn locate_file(
    git: &GitRunner,
    repo: &Repository,
    file_id: &str,
    open: bool,
) -> Result<PathBuf, AppError> {
    let raw = status_bytes(git, &repo.worktree).await?;
    let mut target = None;
    status_paths(&repo.id, &raw, |entry, path, _| {
        if entry.file_id == file_id && !matches!(entry.category, FileCategory::Submodule) {
            target = Some(path);
        }
    })?;
    let relative = native_path(target.ok_or_else(expired)?)?;
    let path = repo.worktree.join(relative);
    let canonical = path.canonicalize().map_err(|_| unsupported())?;
    if !canonical.starts_with(&repo.worktree) || canonical != path || !canonical.is_file() {
        return Err(unsupported());
    }
    if open
        && !canonical
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                [
                    "txt", "md", "log", "rs", "json", "toml", "yaml", "yml", "css", "ts", "tsx",
                    "py", "go", "java", "c", "h", "cpp",
                ]
                .iter()
                .any(|candidate| ext.eq_ignore_ascii_case(candidate))
            })
    {
        return Err(unsupported());
    }
    Ok(canonical)
}

pub async fn change_files(
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    request: &ChangeFiles,
) -> Result<(), AppError> {
    let wanted: HashSet<&str> = request.file_ids.iter().map(String::as_str).collect();
    if request.repo_id != repo.id
        || wanted.is_empty()
        || wanted.len() != request.file_ids.len()
        || wanted.iter().any(|id| id.len() != 64)
        || (request.action == FileAction::Discard && (!request.confirmed || wanted.len() != 1))
    {
        return Err(unsupported());
    }
    let snapshot = registry.snapshot(git, &repo.id).await?;
    if snapshot.generation != request.generation {
        return Err(expired());
    }
    if !matches!(snapshot.operation.kind, OperationKind::Idle) {
        return Err(unsupported());
    }
    let raw = status_bytes(git, &repo.worktree).await?;
    let mut targets = Vec::new();
    status_paths(&repo.id, &raw, |entry, path, previous| {
        let expected = match request.action {
            FileAction::Unstage => matches!(entry.source, DiffSource::Staged),
            _ => matches!(entry.source, DiffSource::Worktree),
        };
        if expected && wanted.contains(entry.file_id.as_str()) {
            targets.push((entry.clone(), path, previous));
        }
    })?;
    if targets.len() != wanted.len() {
        return Err(expired());
    }
    if registry.snapshot(git, &repo.id).await?.generation != request.generation {
        return Err(expired());
    }

    let mut paths = BTreeSet::new();
    for (entry, path, previous) in targets {
        if matches!(entry.category, FileCategory::Submodule)
            || entry.index_status == "U"
            || entry.worktree_status == "U"
        {
            return Err(unsupported());
        }
        let native = native_path(path)?;
        if request.action == FileAction::Discard {
            if entry.worktree_status == "?" {
                return delete_untracked(&repo.worktree, &native).await;
            }
            if previous.is_some() {
                return Err(unsupported());
            }
        }
        if request.action == FileAction::Stage && directory(&repo.worktree, &native) {
            return Err(unsupported());
        }
        paths.insert(path);
        if let Some(old) =
            previous.filter(|_| entry.index_status == "R" || entry.worktree_status == "R")
        {
            let native = native_path(old)?;
            if request.action == FileAction::Stage && directory(&repo.worktree, &native) {
                return Err(unsupported());
            }
            paths.insert(old);
        }
    }
    let args: &[&str] = match request.action {
        FileAction::Stage => &["add", "-A"],
        FileAction::Unstage if matches!(snapshot.head, HeadState::Unborn { .. }) => {
            &["rm", "--cached", "-f"]
        }
        FileAction::Unstage => &["restore", "--staged", "--source=HEAD"],
        FileAction::Discard => &["restore", "--worktree"],
    };
    let args: Vec<_> = ["--literal-pathspecs"]
        .into_iter()
        .chain(args.iter().copied())
        .chain(["--pathspec-from-file=-", "--pathspec-file-nul"])
        .collect();
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path);
        input.push(0);
    }
    git.with_input(&repo.worktree, &args, &input)
        .await?
        .checked()?;
    Ok(())
}

fn directory(root: &Path, path: &Path) -> bool {
    root.join(path)
        .symlink_metadata()
        .is_ok_and(|meta| meta.is_dir())
}

pub(super) fn native_path(raw: &[u8]) -> Result<PathBuf, AppError> {
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(raw))
    };
    #[cfg(not(unix))]
    let path = PathBuf::from(std::str::from_utf8(raw).map_err(|_| GitError::InvalidPath)?);
    if raw.is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(GitError::InvalidPath.into());
    }
    Ok(path)
}

async fn delete_untracked(root: &Path, path: &Path) -> Result<(), AppError> {
    let (root, path) = (root.to_owned(), path.to_owned());
    tokio::task::spawn_blocking(move || {
        let mut dir = Dir::open_ambient_dir(root, ambient_authority()).map_err(|_| GitError::Io)?;
        let parent = path.parent().ok_or_else(unsupported)?;
        for component in parent.components() {
            dir = dir
                .open_dir_nofollow(component.as_os_str())
                .map_err(|_| unsupported())?;
        }
        let name = path.file_name().ok_or_else(unsupported)?;
        if !dir.symlink_metadata(name).is_ok_and(|meta| meta.is_file()) {
            return Err(unsupported());
        }
        dir.remove_file(name).map_err(|_| GitError::Io.into())
    })
    .await
    .map_err(|_| GitError::Io)?
}

fn expired() -> AppError {
    AppError::new(ErrorCode::SnapshotExpired, "repo.snapshotExpired", true)
}
fn unsupported() -> AppError {
    AppError::new(
        ErrorCode::PathUnsupported,
        "repo.fileActionUnsupported",
        false,
    )
}
