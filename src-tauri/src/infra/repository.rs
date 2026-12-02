use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    },
};
use uuid::Uuid;

use super::git::{strip_line, GitError, GitRunner, RepoPath};
use crate::domain::dto::{
    AppError, ErrorCode, HeadState, OperationKind, OperationPhase, OperationState, RepoDomain,
    RepoId, RepoInvalidated, RepoSnapshot,
};

#[derive(Default)]
pub struct RepoRegistry(Mutex<HashMap<RepoId, Arc<Repository>>>);

pub struct Repository {
    pub id: RepoId,
    pub worktree: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    generation: AtomicU32,
}

impl RepoRegistry {
    pub async fn open(
        &self,
        git: &GitRunner,
        path: &Path,
        trusted: bool,
    ) -> Result<RepoSnapshot, AppError> {
        if !trusted {
            return Err(AppError::new(
                ErrorCode::TrustRequired,
                "repo.trustRequired",
                false,
            ));
        }
        let root = canonical(
            &git.repo_path(path, RepoPath::Worktree)
                .await
                .map_err(discovery_error)?,
        )?;
        let git_dir = canonical(
            &git.repo_path(&root, RepoPath::GitDir)
                .await
                .map_err(discovery_error)?,
        )?;
        let common_dir = canonical(
            &git.repo_path(&root, RepoPath::CommonDir)
                .await
                .map_err(discovery_error)?,
        )?;
        let candidate = Repository {
            id: RepoId(Uuid::new_v4().to_string()),
            worktree: root,
            git_dir,
            common_dir,
            generation: AtomicU32::new(1),
        };
        let repo = {
            let entries = self.0.lock().expect("registry lock");
            entries
                .values()
                .find(|repo| repo.worktree == candidate.worktree)
                .cloned()
        };
        if let Some(repo) = repo {
            return self.snapshot(git, &repo.id).await;
        }
        let snap = candidate.snapshot(git).await?;
        let repo = {
            let mut entries = self.0.lock().expect("registry lock");
            if let Some(repo) = entries
                .values()
                .find(|repo| repo.worktree == candidate.worktree)
            {
                Some(repo.clone())
            } else {
                entries.insert(candidate.id.clone(), Arc::new(candidate));
                None
            }
        };
        match repo {
            Some(repo) => self.snapshot(git, &repo.id).await,
            None => Ok(snap),
        }
    }

    pub fn get(&self, id: &RepoId) -> Result<Arc<Repository>, AppError> {
        self.0
            .lock()
            .expect("registry lock")
            .get(id)
            .cloned()
            .ok_or_else(|| {
                AppError::new(ErrorCode::RepositoryClosed, "repo.closed", false).for_repo(id)
            })
    }

    pub fn close(&self, id: &RepoId) -> Result<(), AppError> {
        if self.0.lock().expect("registry lock").remove(id).is_none() {
            return Err(
                AppError::new(ErrorCode::RepositoryClosed, "repo.closed", false).for_repo(id),
            );
        }
        Ok(())
    }

    pub async fn snapshot(&self, git: &GitRunner, id: &RepoId) -> Result<RepoSnapshot, AppError> {
        let repo = self.get(id)?;
        let snapshot = repo.snapshot(git).await?;
        if self.get(id)?.generation.load(Ordering::Acquire) != snapshot.generation {
            return Err(
                AppError::new(ErrorCode::SnapshotExpired, "repo.snapshotExpired", true)
                    .for_repo(id),
            );
        }
        Ok(snapshot)
    }

    pub fn invalidate(
        &self,
        id: &RepoId,
        domains: Vec<RepoDomain>,
    ) -> Result<RepoInvalidated, AppError> {
        let repo = self.get(id)?;
        let generation = repo.generation.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(RepoInvalidated {
            repo_id: id.clone(),
            generation,
            domains,
        })
    }
}

impl Repository {
    async fn snapshot(&self, git: &GitRunner) -> Result<RepoSnapshot, AppError> {
        let generation = self.generation.load(Ordering::Acquire);
        self.read_snapshot(git, generation)
            .await
            .map_err(|error| error.for_repo(&self.id))
    }

    async fn read_snapshot(
        &self,
        git: &GitRunner,
        generation: u32,
    ) -> Result<RepoSnapshot, AppError> {
        let reference = git.head_ref(&self.worktree).await?.map(text).transpose()?;
        let oid = git.head_oid(&self.worktree).await?.map(text).transpose()?;
        let head = match (reference, oid) {
            (Some(reference), Some(oid)) => HeadState::Branch { reference, oid },
            (Some(reference), None) => HeadState::Unborn { reference },
            (None, Some(oid)) => HeadState::Detached { oid },
            (None, None) => {
                return Err(AppError::new(
                    ErrorCode::RepositoryInvalid,
                    "repo.invalidHead",
                    false,
                ))
            }
        };
        let (kind, applying) = operation_at(&self.git_dir);
        let phase = match kind {
            OperationKind::Idle => None,
            OperationKind::Unsupported => Some(OperationPhase::InProgress),
            _ if git.has_unmerged(&self.worktree).await? => Some(OperationPhase::Conflicts),
            _ if applying => Some(OperationPhase::InProgress),
            _ => Some(OperationPhase::ReadyToContinue),
        };
        let worktree = display(&self.worktree);
        Ok(RepoSnapshot {
            repo_id: self.id.clone(),
            display_path: worktree.clone(),
            worktree,
            git_dir: display(&self.git_dir),
            common_dir: display(&self.common_dir),
            generation,
            head,
            operation: OperationState { kind, phase },
            remotes: None,
        })
    }
}

fn operation_at(dir: &Path) -> (OperationKind, bool) {
    if dir.join("rebase-merge").exists() || dir.join("rebase-apply/rebasing").exists() {
        (OperationKind::Rebase, true)
    } else if dir.join("MERGE_HEAD").exists() {
        (OperationKind::Merge, false)
    } else if dir.join("REVERT_HEAD").exists() {
        (OperationKind::Revert, false)
    } else if dir.join("CHERRY_PICK_HEAD").exists()
        || dir.join("sequencer").exists()
        || dir.join("rebase-apply").exists()
    {
        (OperationKind::Unsupported, true)
    } else {
        (OperationKind::Idle, false)
    }
}

fn canonical(path: &Path) -> Result<PathBuf, AppError> {
    path.canonicalize()
        .map_err(|_| AppError::new(ErrorCode::RepositoryInvalid, "repo.invalid", false))
}
fn display(path: &Path) -> String {
    // Display is not an execution path. Trim verbatim Windows prefix only for user-facing values.
    let text = path.to_string_lossy();
    if cfg!(windows) {
        if let Some(unc) = text.strip_prefix(r"\?\UNC\") {
            return format!(r"\{}", unc);
        }
        if let Some(path) = text.strip_prefix(r"\?\") {
            return path.to_owned();
        }
    }
    text.into_owned()
}
fn text(value: Vec<u8>) -> Result<String, AppError> {
    std::str::from_utf8(strip_line(&value))
        .map(str::to_owned)
        .map_err(|_| GitError::InvalidPath.into())
}
fn discovery_error(error: GitError) -> AppError {
    match error {
        GitError::Failed(_) => AppError::new(ErrorCode::RepositoryInvalid, "repo.invalid", false),
        other => other.into(),
    }
}
