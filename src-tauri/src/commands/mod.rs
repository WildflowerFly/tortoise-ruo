use std::{path::Path, sync::Arc};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::broadcast::error::RecvError;

use crate::{
    domain::dto::{
        AppError, GitInstallation, OpenRepository, RepoDomain, RepoId, RepoSnapshot, TaskKey,
        TaskProgress,
    },
    infra::{
        git::{GitRunner, MIN_GIT},
        repository::RepoRegistry,
        scheduler::{Outcome, Scheduler},
    },
};

#[derive(Clone, Default)]
pub struct DesktopState {
    repos: Arc<RepoRegistry>,
    operations: Arc<Scheduler>,
}

pub fn setup(app: &AppHandle) {
    let state = DesktopState::default();
    let mut progress = state.operations.subscribe();
    app.manage(state);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match progress.recv().await {
                Ok(update) => {
                    let _ = app.emit_to("main", "task-progress", update);
                }
                Err(RecvError::Lagged(_)) => {
                    let _ = app.emit_to("main", "task-resync", ());
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

#[tauri::command]
pub async fn check_git_installation() -> Result<GitInstallation, AppError> {
    let git = GitRunner::discover(None).await?;
    let (major, minor, patch) = MIN_GIT;
    Ok(GitInstallation {
        version: git.version().to_owned(),
        minimum_version: format!("{major}.{minor}.{patch}"),
    })
}

#[tauri::command]
pub async fn open_repository(
    state: State<'_, DesktopState>,
    request: OpenRepository,
) -> Result<RepoSnapshot, AppError> {
    // The client must explicitly confirm trust before opening; no history/settings persistence at this stage.
    if !request.trusted {
        return Err(AppError::new(
            crate::domain::dto::ErrorCode::TrustRequired,
            "repo.trustRequired",
            false,
        ));
    }
    state
        .operations
        .with_read(async {
            let git = GitRunner::discover(None).await?;
            state.repos.open(&git, Path::new(&request.path), true).await
        })
        .await
}

#[tauri::command]
pub fn close_repository(state: State<'_, DesktopState>, repo_id: RepoId) -> Result<(), AppError> {
    state.repos.close(&repo_id)
}

#[tauri::command]
pub async fn get_repository_status(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
) -> Result<RepoSnapshot, AppError> {
    state
        .operations
        .with_read(async {
            let git = GitRunner::discover(None)
                .await
                .map_err(|error| AppError::from(error).for_repo(&repo_id))?;
            state.repos.snapshot(&git, &repo_id).await
        })
        .await
}

#[tauri::command]
pub fn start_repository_probe(
    state: State<'_, DesktopState>,
    app: AppHandle,
    repo_id: RepoId,
) -> Result<TaskKey, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let key = state.operations.enqueue(&repo)?;
    let worker_key = key.clone();
    let repos = state.repos.clone();
    let operations = state.operations.clone();
    tauri::async_runtime::spawn(async move {
        operations
            .run_probe(&worker_key, async {
                let verify = async {
                    let git = GitRunner::discover(None).await?;
                    repos.snapshot(&git, &repo_id).await?;
                    Ok::<_, AppError>(())
                };
                match verify.await {
                    Ok(()) => Outcome::Success,
                    Err(error) => Outcome::Failure(error),
                }
            })
            .await;
        if operations
            .get(&worker_key)
            .is_ok_and(|update| update.phase == crate::domain::dto::TaskPhase::Succeeded)
        {
            if let Ok(event) = repos.invalidate(&repo_id, vec![RepoDomain::Status]) {
                let _ = app.emit_to("main", "repo-invalidated", event);
            }
        }
    });
    Ok(key)
}

#[tauri::command]
pub fn get_task(state: State<'_, DesktopState>, key: TaskKey) -> Result<TaskProgress, AppError> {
    state.operations.get(&key)
}

#[tauri::command]
pub fn cancel_task(state: State<'_, DesktopState>, key: TaskKey) -> Result<TaskProgress, AppError> {
    state.operations.cancel(&key)
}
