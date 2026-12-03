use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use super::{
    diff::{lines, load_local_diff},
    file_actions::native_path,
    git::{strip_line, GitRunner},
    repository::{RepoRegistry, Repository},
};
use crate::domain::dto::{AppError, DiffSource, ErrorCode, HunkChange, OperationKind};

/// Called under the scheduler worktree lock. Git's own index lock covers other Git clients.
pub async fn update_hunks(
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    change: &HunkChange,
) -> Result<(), AppError> {
    let reverse = matches!(change.request.source, DiffSource::Staged);
    if change.request.snapshot_id.len() != 64
        || change.hunk_ids.is_empty()
        || change.hunk_ids.len() > 12_000
        || !(reverse || matches!(change.request.source, DiffSource::Worktree))
    {
        return Err(unsupported());
    }
    let index = repo.git_dir.join("index");
    let mut lock = IndexLock::acquire(&repo.git_dir)?;
    if !matches!(
        registry.snapshot(git, &repo.id).await?.operation.kind,
        OperationKind::Idle
    ) {
        return Err(unsupported());
    }
    let diff = load_local_diff(git, registry, repo, change.request.clone()).await?;
    let requested: HashSet<_> = change.hunk_ids.iter().map(String::as_str).collect();
    if requested.len() != change.hunk_ids.len() {
        return Err(unsupported());
    }
    let selected: Vec<_> = diff
        .result
        .hunks
        .iter()
        .filter(|hunk| requested.contains(hunk.hunk_id.as_str()))
        .collect();
    if selected.len() != requested.len() {
        return Err(expired());
    }
    let old = lines(
        diff.result
            .old
            .content
            .as_deref()
            .ok_or_else(unsupported)?
            .as_bytes(),
    );
    let new = lines(
        diff.result
            .new
            .content
            .as_deref()
            .ok_or_else(unsupported)?
            .as_bytes(),
    );
    let (base, replacement, expected_oid) = if reverse {
        (new, old, diff.result.new.oid.as_deref())
    } else {
        (old, new, diff.result.old.oid.as_deref())
    };
    let expected_oid = expected_oid.ok_or_else(unsupported)?;
    let mut updated = Vec::new();
    let mut cursor = 0;
    for hunk in selected {
        let (from, len, to, inserted) = if reverse {
            (
                hunk.new_start,
                hunk.new_count,
                hunk.old_start,
                hunk.old_count,
            )
        } else {
            (
                hunk.old_start,
                hunk.old_count,
                hunk.new_start,
                hunk.new_count,
            )
        };
        let (from, to) = (from as usize - 1, to as usize - 1);
        for line in &base[cursor..from] {
            updated.extend_from_slice(line);
        }
        for line in &replacement[to..to + inserted as usize] {
            updated.extend_from_slice(line);
        }
        cursor = from + len as usize;
    }
    for line in &base[cursor..] {
        updated.extend_from_slice(line);
    }
    if !reverse {
        verify_clean_attributes(git, &repo.worktree, &diff.path, &updated).await?;
    }
    let sparse = git
        .read(
            &repo.worktree,
            ["config", "--type=bool", "--get", "core.sparseCheckout"],
        )
        .await
        .map_err(AppError::from)?;
    if strip_line(&sparse.stdout) == b"true" {
        return Err(unsupported());
    }
    let path = native_path(&diff.path)?;
    let args = ["--literal-pathspecs", "ls-files", "--stage", "-z", "--"]
        .into_iter()
        .map(OsString::from)
        .chain([path.into_os_string()]);
    let listing = git.read(&repo.worktree, args).await?.checked()?.stdout;
    let mode = ["100644", "100755"]
        .into_iter()
        .find(|mode| {
            listing
                == [
                    format!("{mode} {expected_oid} 0\t").as_bytes(),
                    &diff.path,
                    &[0],
                ]
                .concat()
        })
        .ok_or_else(expired)?;
    let metadata = index.symlink_metadata().map_err(|_| io_failure())?;
    if !metadata.is_file() || metadata.len() > 128 * 1024 * 1024 {
        return Err(unsupported());
    }
    let scratch = tempfile::Builder::new()
        .prefix("gitjun-index-")
        .tempdir_in(&repo.git_dir)
        .map_err(|_| io_failure())?;
    let scratch_index = scratch.path().join("index");
    fs::copy(&index, &scratch_index).map_err(|_| io_failure())?;
    let hash = git
        .with_input(
            &repo.worktree,
            &["hash-object", "-w", "--stdin", "--no-filters"],
            &updated,
        )
        .await?
        .checked()?
        .stdout;
    let hash = strip_line(&hash);
    if hash.len() != expected_oid.len() || !hash.iter().all(u8::is_ascii_hexdigit) {
        return Err(io_failure());
    }
    let record = [mode.as_bytes(), b" ", hash, b"\t", &diff.path, b"\0"].concat();
    git.update_scratch_index(&repo.worktree, &scratch_index, &record)
        .await?;
    // Re-read the exact endpoint content immediately before the index is replaced. Worktree
    // files don't have a Git lock, so an arbitrary editor can still race after this check.
    load_local_diff(git, registry, repo, change.request.clone()).await?;
    lock.install(&scratch_index, &index, metadata.permissions())?;
    Ok(())
}

async fn verify_clean_attributes(
    git: &GitRunner,
    cwd: &Path,
    path: &[u8],
    bytes: &[u8],
) -> Result<(), AppError> {
    let input = [path, b"\0"].concat();
    let attrs = git
        .with_input(
            cwd,
            &[
                "check-attr",
                "--stdin",
                "-z",
                "filter",
                "working-tree-encoding",
                "ident",
                "text",
                "eol",
            ],
            &input,
        )
        .await?
        .checked()?
        .stdout;
    let parts: Vec<_> = attrs
        .strip_suffix(b"\0")
        .ok_or_else(unsupported)?
        .split(|byte| *byte == 0)
        .collect();
    if parts.len() != 15
        || parts
            .as_chunks::<3>()
            .0
            .iter()
            .any(|entry| entry[0] != path || !matches!(entry[2], b"unspecified" | b"unset"))
    {
        return Err(unsupported());
    }
    if bytes.windows(2).any(|pair| pair == b"\r\n") {
        let autocrlf = git.read(cwd, ["config", "--get", "core.autocrlf"]).await?;
        if autocrlf.status.success()
            && !matches!(
                strip_line(&autocrlf.stdout),
                b"false" | b"0" | b"no" | b"off"
            )
        {
            return Err(unsupported());
        }
    }
    Ok(())
}

struct IndexLock {
    file: Option<File>,
    path: PathBuf,
    installed: bool,
}
impl IndexLock {
    fn acquire(git_dir: &Path) -> Result<Self, AppError> {
        let path = git_dir.join("index.lock");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    AppError::new(ErrorCode::GitLocked, "repo.indexLocked", true)
                } else {
                    io_failure()
                }
            })?;
        Ok(Self {
            file: Some(file),
            path,
            installed: false,
        })
    }
    fn install(
        &mut self,
        scratch: &Path,
        index: &Path,
        permissions: fs::Permissions,
    ) -> Result<(), AppError> {
        let mut source = File::open(scratch).map_err(|_| io_failure())?;
        let mut lock = self.file.take().expect("owned index lock");
        io::copy(&mut source, &mut lock)
            .and_then(|_| lock.flush())
            .and_then(|_| lock.set_permissions(permissions))
            .and_then(|_| lock.sync_all())
            .map_err(|_| io_failure())?;
        drop(lock);
        fs::rename(&self.path, index).map_err(|_| io_failure())?;
        self.installed = true;
        Ok(())
    }
}
impl Drop for IndexLock {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.installed {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn unsupported() -> AppError {
    AppError::new(ErrorCode::PathUnsupported, "repo.hunkUnsupported", false)
}
fn expired() -> AppError {
    AppError::new(ErrorCode::SnapshotExpired, "repo.snapshotExpired", true)
}
fn io_failure() -> AppError {
    AppError::new(ErrorCode::GitFailed, "repo.indexUpdateFailed", true)
}
