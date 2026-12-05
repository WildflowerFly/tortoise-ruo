use std::{path::Path, sync::Arc};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::{broadcast::error::RecvError, Mutex};

use crate::{
    domain::dto::{
        AppError, CachedRemoteBranches, ChangeFiles, CommitChanges, CommitResult, DiffRequest,
        DiffResult, ErrorCode, GitInstallation, GitSettings, HunkChange, LocalStatus,
        OpenRepository, RecentRepository, RemoteEdit, RemoteRemovalImpact, RemoteSummary,
        RepoDomain, RepoId, RepoSnapshot, SetRemoteUpstream, TaskKey, TaskProgress,
    },
    infra::{
        commit::commit_changes as write_commit,
        diff::local_diff,
        file_actions::{change_files, locate_file},
        git::{GitRunner, MIN_GIT},
        hunks::update_hunks,
        preferences::Preferences,
        preview::PreviewStorage,
        remotes,
        repository::RepoRegistry,
        scheduler::{Outcome, Scheduler, WriteScope},
        status::read_status,
        tracking,
        watcher::RepoWatchers,
    },
};

#[derive(Clone)]
pub struct DesktopState {
    repos: Arc<RepoRegistry>,
    operations: Arc<Scheduler>,
    preferences: Arc<Preferences>,
    previews: Option<Arc<PreviewStorage>>,
    create_lock: Arc<Mutex<()>>,
    watchers: Arc<RepoWatchers>,
}

pub fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let preferences = Preferences::load(app.path().app_data_dir()?.join("preferences.json"))
        .map_err(|_| std::io::Error::other("preferences unavailable"))?;
    let previews = app
        .path()
        .app_cache_dir()
        .ok()
        .and_then(|cache| PreviewStorage::open(&cache).ok())
        .map(Arc::new);
    if let Some(storage) = &previews {
        let _ = storage.clean_abandoned();
    }
    let state = DesktopState {
        repos: Arc::default(),
        operations: Arc::default(),
        preferences: Arc::new(preferences),
        previews,
        create_lock: Arc::default(),
        watchers: Arc::default(),
    };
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
    Ok(())
}

async fn configured_git(preferences: &Preferences) -> Result<GitRunner, AppError> {
    let settings = preferences.settings().await;
    Ok(GitRunner::discover(settings.git_path.as_deref().map(Path::new)).await?)
}

#[tauri::command]
pub async fn get_settings(state: State<'_, DesktopState>) -> Result<GitSettings, AppError> {
    Ok(state.preferences.settings().await)
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, DesktopState>,
    settings: GitSettings,
) -> Result<GitSettings, AppError> {
    state.preferences.update(settings).await
}

#[tauri::command]
pub async fn get_recent_repositories(
    state: State<'_, DesktopState>,
) -> Result<Vec<RecentRepository>, AppError> {
    Ok(state.preferences.recent().await)
}

#[tauri::command]
pub async fn remove_recent_repository(
    state: State<'_, DesktopState>,
    path: String,
) -> Result<(), AppError> {
    state.preferences.remove(&path).await
}

#[tauri::command]
pub async fn pick_repository_directory(app: AppHandle) -> Result<Option<String>, AppError> {
    let (send, recv) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |selected| {
        let _ = send.send(selected);
    });
    let selected = recv
        .await
        .map_err(|_| AppError::new(ErrorCode::Internal, "repo.directoryPickerFailed", true))?;
    selected
        .map(|chosen| {
            chosen
                .into_path()
                .ok()
                .and_then(|path| path.into_os_string().into_string().ok())
                .ok_or_else(|| {
                    AppError::new(ErrorCode::PathUnsupported, "repo.pathUnsupported", false)
                })
        })
        .transpose()
}

#[tauri::command]
pub async fn check_git_installation(
    state: State<'_, DesktopState>,
) -> Result<GitInstallation, AppError> {
    let git = configured_git(&state.preferences).await?;
    let (major, minor, patch) = MIN_GIT;
    Ok(GitInstallation {
        version: git.version().to_owned(),
        minimum_version: format!("{major}.{minor}.{patch}"),
    })
}

#[tauri::command]
pub async fn open_repository(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: OpenRepository,
) -> Result<RepoSnapshot, AppError> {
    state
        .operations
        .with_read(access_repository(&state, app, request, false))
        .await
}

#[tauri::command]
pub async fn create_repository(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: OpenRepository,
) -> Result<RepoSnapshot, AppError> {
    let _create = state.create_lock.lock().await;
    access_repository(&state, app, request, true).await
}

async fn access_repository(
    state: &DesktopState,
    app: AppHandle,
    request: OpenRepository,
    initialize: bool,
) -> Result<RepoSnapshot, AppError> {
    if !request.trusted {
        return Err(AppError::new(
            ErrorCode::TrustRequired,
            "repo.trustRequired",
            false,
        ));
    }
    let settings = state.preferences.settings().await;
    let git = GitRunner::discover(settings.git_path.as_deref().map(Path::new)).await?;
    let path = Path::new(&request.path);
    if initialize {
        git.initialize(path, &settings.initial_branch).await?;
    }
    let repo = state.repos.open(&git, path, true).await?;
    // Preferences are ancillary: failure to record recents must not turn a successful init into a failed write.
    let _ = state.preferences.remember(repo.worktree.clone()).await;
    let registered = state.repos.get(&repo.repo_id)?;
    let (watchers, registry) = (state.watchers.clone(), state.repos.clone());
    tokio::task::spawn_blocking(move || watchers.start(registered, registry, app));
    Ok(repo)
}

#[tauri::command]
pub fn close_repository(state: State<'_, DesktopState>, repo_id: RepoId) -> Result<(), AppError> {
    state.repos.close(&repo_id)?;
    state.watchers.stop(&repo_id);
    Ok(())
}

#[tauri::command]
pub async fn get_repository_status(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
) -> Result<RepoSnapshot, AppError> {
    state
        .operations
        .with_read(async {
            let git = configured_git(&state.preferences)
                .await
                .map_err(|error| error.for_repo(&repo_id))?;
            state.repos.snapshot(&git, &repo_id).await
        })
        .await
}

#[tauri::command]
pub async fn get_local_status(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
) -> Result<LocalStatus, AppError> {
    state
        .operations
        .with_read(async {
            let repo = state.repos.get(&repo_id)?;
            let git = configured_git(&state.preferences).await?;
            let (worktree, staged) = read_status(&git, &repo_id, &repo.worktree).await?;
            let repository = state.repos.snapshot(&git, &repo_id).await?;
            Ok(LocalStatus {
                worktree,
                staged,
                repository,
            })
        })
        .await
        .map_err(|error: AppError| error.for_repo(&repo_id))
}

#[tauri::command]
pub async fn get_comparison_refs(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
) -> Result<Vec<String>, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(crate::infra::compare::branch_refs(&git, &repo))
        .await
}

#[tauri::command]
pub async fn compare_branches(
    state: State<'_, DesktopState>,
    request: crate::domain::dto::BranchComparisonRequest,
) -> Result<crate::domain::dto::BranchComparison, AppError> {
    let repo = state.repos.get(&request.repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(crate::infra::compare::compare_branches(
            &git, &repo, &request,
        ))
        .await
}

#[tauri::command]
pub async fn preview_branch_merge(
    state: State<'_, DesktopState>,
    request: crate::domain::dto::BranchComparisonRequest,
    base_oid: String,
    compare_oid: String,
) -> Result<crate::domain::dto::PreviewSummary, AppError> {
    let repo = state.repos.get(&request.repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(crate::infra::preview::preview(
            state.previews.as_deref().ok_or_else(|| {
                AppError::new(ErrorCode::GitFailed, "merge.previewCacheUnavailable", false)
            })?,
            &git,
            &repo,
            &request,
            &base_oid,
            &compare_oid,
        ))
        .await
}

use crate::{
    domain::dto::{
        BranchWrite, CommitComparison, HistoryCursor, HistoryDetail, HistoryPage, HistoryWrite,
        LocalBranch,
    },
    infra::{branches, history},
};

#[tauri::command]
pub async fn get_commit_history(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    cursor: Option<HistoryCursor>,
) -> Result<HistoryPage, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(history::history(&git, &repo, cursor))
        .await
}

#[tauri::command]
pub async fn get_commit_detail(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    oid: String,
) -> Result<HistoryDetail, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(history::detail(&git, &repo, &oid))
        .await
}

#[tauri::command]
pub async fn compare_commits(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    base: String,
    compare: String,
) -> Result<CommitComparison, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(history::compare_commits(&git, &repo, &base, &compare))
        .await
}

#[tauri::command]
pub async fn checkout_commit(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: HistoryWrite,
) -> Result<(), AppError> {
    reference_write(
        app,
        state.inner().clone(),
        ReferenceWrite::History(request, false),
    )
    .await
}

#[tauri::command]
pub async fn revert_commit(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: HistoryWrite,
) -> Result<(), AppError> {
    reference_write(
        app,
        state.inner().clone(),
        ReferenceWrite::History(request, true),
    )
    .await
}

#[tauri::command]
pub async fn get_local_branches(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
) -> Result<Vec<LocalBranch>, AppError> {
    state
        .operations
        .with_read(async {
            let repo = state.repos.get(&repo_id)?;
            let git = configured_git(&state.preferences).await?;
            branches::list(&git, &repo).await
        })
        .await
}

#[tauri::command]
pub async fn edit_local_branch(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: BranchWrite,
) -> Result<(), AppError> {
    reference_write(app, state.inner().clone(), ReferenceWrite::Branch(request)).await
}

#[tauri::command]
pub async fn execute_branch_merge(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: crate::domain::dto::MergeWrite,
) -> Result<(), AppError> {
    reference_write(app, state.inner().clone(), ReferenceWrite::Merge(request)).await
}

enum ReferenceWrite {
    Merge(crate::domain::dto::MergeWrite),
    History(HistoryWrite, bool),
    Branch(BranchWrite),
}

async fn reference_write(
    app: AppHandle,
    state: DesktopState,
    request: ReferenceWrite,
) -> Result<(), AppError> {
    let repo = state.repos.get(match &request {
        ReferenceWrite::History(request, _) => &request.repo_id,
        ReferenceWrite::Branch(request) => &request.repo_id,
        ReferenceWrite::Merge(request) => &request.repo_id,
    })?;
    let key = state.operations.enqueue(&repo)?;
    tauri::async_runtime::spawn(async move {
        state
            .operations
            .run_write(&key, &repo, WriteScope::SharedRefs, || async {
                let result = async {
                    let git = configured_git(&state.preferences).await?;
                    match request {
                        ReferenceWrite::History(request, revert) => {
                            history::mutate_history(&git, &state.repos, &repo, &request, revert)
                                .await
                        }
                        ReferenceWrite::Branch(request) => {
                            branches::edit(&git, &state.repos, &repo, &request).await
                        }
                        ReferenceWrite::Merge(request) => {
                            let storage = state.previews.as_deref().ok_or_else(|| {
                                AppError::new(
                                    ErrorCode::GitFailed,
                                    "merge.previewCacheUnavailable",
                                    false,
                                )
                            })?;
                            crate::infra::merge::execute(
                                storage,
                                &git,
                                &state.repos,
                                &repo,
                                &request,
                            )
                            .await
                        }
                    }
                }
                .await;
                if let Ok(event) = state.repos.invalidate(
                    &repo.id,
                    vec![
                        RepoDomain::Status,
                        RepoDomain::Refs,
                        RepoDomain::History,
                        RepoDomain::Conflicts,
                    ],
                ) {
                    let _ = app.emit_to("main", "repo-invalidated", event);
                }
                match result {
                    Ok(()) => Outcome::Success,
                    Err(error) if error.code == ErrorCode::Conflict => Outcome::Conflict(error),
                    Err(error) if error.code == ErrorCode::UnknownResult => Outcome::Unknown(error),
                    Err(error) => Outcome::Failure(error),
                }
            })
            .await;
        let result = state.operations.get(&key)?;
        if result.phase == crate::domain::dto::TaskPhase::Succeeded {
            Ok(())
        } else {
            Err(result.error.unwrap_or_else(|| {
                AppError::new(ErrorCode::UnknownResult, "refs.unknownResult", false)
            }))
        }
    })
    .await
    .map_err(|_| AppError::new(ErrorCode::UnknownResult, "refs.unknownResult", false))?
}

#[tauri::command]
pub async fn get_diff(
    state: State<'_, DesktopState>,
    request: DiffRequest,
) -> Result<DiffResult, AppError> {
    let repo_id = request.repo_id.clone();
    state
        .operations
        .with_read(async {
            let repo = state.repos.get(&repo_id)?;
            let git = configured_git(&state.preferences).await?;
            local_diff(&git, &state.repos, &repo, request).await
        })
        .await
        .map_err(|error| error.for_repo(&repo_id))
}

#[tauri::command]
pub async fn open_local_file(
    app: AppHandle,
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    file_id: String,
    reveal: bool,
) -> Result<(), AppError> {
    use tauri_plugin_opener::OpenerExt;
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    let path = state
        .operations
        .with_read(locate_file(&git, &repo, &file_id, !reveal))
        .await?;
    state.repos.get(&repo_id)?;
    let result = if reveal {
        app.opener().reveal_item_in_dir(path)
    } else {
        app.opener().open_path(
            path.to_str().ok_or_else(|| {
                AppError::new(
                    ErrorCode::PathUnsupported,
                    "repo.fileActionUnsupported",
                    false,
                )
            })?,
            None::<&str>,
        )
    };
    result.map_err(|_| {
        AppError::new(ErrorCode::PathUnsupported, "repo.openFileFailed", true).for_repo(&repo_id)
    })
}

#[tauri::command]
pub async fn change_local_files(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: ChangeFiles,
) -> Result<(), AppError> {
    local_write(app, state.inner().clone(), LocalWrite::Files(request)).await
}

#[tauri::command]
pub async fn change_local_hunks(
    app: AppHandle,
    state: State<'_, DesktopState>,
    change: HunkChange,
) -> Result<(), AppError> {
    local_write(app, state.inner().clone(), LocalWrite::Hunks(change)).await
}

#[tauri::command]
pub async fn commit_changes(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: CommitChanges,
) -> Result<CommitResult, AppError> {
    commit_operation(app, state.inner().clone(), request, false).await
}

#[tauri::command]
pub async fn amend_commit(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: CommitChanges,
) -> Result<CommitResult, AppError> {
    commit_operation(app, state.inner().clone(), request, true).await
}

async fn commit_operation(
    app: AppHandle,
    state: DesktopState,
    request: CommitChanges,
    amend: bool,
) -> Result<CommitResult, AppError> {
    let repo = state.repos.get(&request.repo_id)?;
    let key = state.operations.enqueue(&repo)?;
    tauri::async_runtime::spawn(async move {
        let mut value = None;
        state
            .operations
            .run_write(&key, &repo, WriteScope::SharedRefs, || async {
                let result = async {
                    let git = configured_git(&state.preferences).await?;
                    write_commit(&git, &state.repos, &repo, &request, amend).await
                }
                .await;
                if let Ok(event) = state.repos.invalidate(
                    &repo.id,
                    vec![RepoDomain::Status, RepoDomain::History, RepoDomain::Refs],
                ) {
                    let _ = app.emit_to("main", "repo-invalidated", event);
                }
                match result {
                    Ok(commit) => {
                        value = Some(commit);
                        Outcome::Success
                    }
                    Err(error) if error.code == ErrorCode::UnknownResult => Outcome::Unknown(error),
                    Err(error) => Outcome::Failure(error),
                }
            })
            .await;
        value.ok_or_else(|| {
            state
                .operations
                .get(&key)
                .ok()
                .and_then(|progress| progress.error)
                .unwrap_or_else(|| {
                    AppError::new(ErrorCode::UnknownResult, "commit.unknownResult", false)
                })
        })
    })
    .await
    .map_err(|_| AppError::new(ErrorCode::UnknownResult, "commit.unknownResult", false))?
}

#[tauri::command]
pub async fn get_remotes(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
) -> Result<Vec<RemoteSummary>, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(remotes::list(&git, &repo, &state.preferences))
        .await
}

#[tauri::command]
pub async fn preview_remote_removal(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    name: String,
) -> Result<RemoteRemovalImpact, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(remotes::removal_impact(&git, &repo, &name))
        .await
}

#[tauri::command]
pub async fn edit_remote(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: RemoteEdit,
) -> Result<(), AppError> {
    remote_write(app, state.inner().clone(), RemoteWrite::Edit(request)).await
}

#[tauri::command]
pub fn start_remote_fetch(
    app: AppHandle,
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    remote: String,
    source: Option<String>,
) -> Result<TaskKey, AppError> {
    let state = state.inner().clone();
    let repo = state.repos.get(&repo_id)?;
    let key = state.operations.enqueue(&repo)?;
    let running = key.clone();
    tauri::async_runtime::spawn(async move {
        state
            .operations
            .run_write(&running, &repo, WriteScope::SharedRefs, || async {
                let result = async {
                    state.repos.get(&repo.id)?;
                    let git = configured_git(&state.preferences).await?;
                    tracking::fetch(&git, &repo, &remote, source.as_deref()).await
                }
                .await;
                if let Ok(event) = state
                    .repos
                    .invalidate(&repo.id, vec![RepoDomain::Remotes, RepoDomain::Refs])
                {
                    let _ = app.emit_to("main", "repo-invalidated", event);
                }
                match result {
                    Ok(()) => Outcome::Success,
                    Err(error) if error.code == ErrorCode::UnknownResult => Outcome::Unknown(error),
                    Err(error) => Outcome::Failure(error),
                }
            })
            .await;
    });
    Ok(key)
}

#[tauri::command]
pub async fn query_remote_branches(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    remote: String,
) -> Result<crate::domain::dto::OnlineRemoteBranches, AppError> {
    state
        .operations
        .with_read(async {
            let repo = state.repos.get(&repo_id)?;
            let git = configured_git(&state.preferences).await?;
            tracking::online_branches(&git, &repo, &remote).await
        })
        .await
        .map_err(|error| error.for_repo(&repo_id))
}

#[tauri::command]
pub async fn get_remote_branches(
    state: State<'_, DesktopState>,
    repo_id: RepoId,
    remote: String,
) -> Result<CachedRemoteBranches, AppError> {
    let repo = state.repos.get(&repo_id)?;
    let git = configured_git(&state.preferences).await?;
    state
        .operations
        .with_read(tracking::cached_branches(&git, &repo, &remote))
        .await
}

#[tauri::command]
pub async fn set_remote_upstream(
    app: AppHandle,
    state: State<'_, DesktopState>,
    request: SetRemoteUpstream,
) -> Result<(), AppError> {
    remote_write(app, state.inner().clone(), RemoteWrite::Upstream(request)).await
}

enum RemoteWrite {
    Edit(RemoteEdit),
    Upstream(SetRemoteUpstream),
}

async fn remote_write(
    app: AppHandle,
    state: DesktopState,
    request: RemoteWrite,
) -> Result<(), AppError> {
    let repo_id = match &request {
        RemoteWrite::Edit(edit) => &edit.repo_id,
        RemoteWrite::Upstream(upstream) => &upstream.repo_id,
    };
    let repo = state.repos.get(repo_id)?;
    let key = state.operations.enqueue(&repo)?;
    tauri::async_runtime::spawn(async move {
        state
            .operations
            .run_write(&key, &repo, WriteScope::SharedRefs, || async {
                let result = async {
                    state.repos.get(&repo.id)?;
                    let git = configured_git(&state.preferences).await?;
                    match &request {
                        RemoteWrite::Edit(request) => {
                            remotes::edit(&git, &repo, &state.preferences, request).await
                        }
                        RemoteWrite::Upstream(request) => {
                            tracking::set_upstream(&git, &repo, request).await
                        }
                    }
                }
                .await;
                if let Ok(event) = state
                    .repos
                    .invalidate(&repo.id, vec![RepoDomain::Remotes, RepoDomain::Refs])
                {
                    let _ = app.emit_to("main", "repo-invalidated", event);
                }
                match result {
                    Ok(()) => Outcome::Success,
                    Err(error) => Outcome::Failure(error),
                }
            })
            .await;
        let progress = state.operations.get(&key)?;
        if matches!(progress.phase, crate::domain::dto::TaskPhase::Succeeded) {
            Ok(())
        } else {
            Err(progress.error.unwrap_or_else(|| {
                AppError::new(ErrorCode::UnknownResult, "remote.unknownResult", false)
            }))
        }
    })
    .await
    .map_err(|_| AppError::new(ErrorCode::UnknownResult, "remote.unknownResult", false))?
}

enum LocalWrite {
    Files(ChangeFiles),
    Hunks(HunkChange),
}

async fn local_write(
    app: AppHandle,
    state: DesktopState,
    request: LocalWrite,
) -> Result<(), AppError> {
    let repo_id = match &request {
        LocalWrite::Files(change) => &change.repo_id,
        LocalWrite::Hunks(change) => &change.request.repo_id,
    };
    let repo = state.repos.get(repo_id)?;
    let key = state.operations.enqueue(&repo)?;
    tauri::async_runtime::spawn(async move {
        let scheduler = state.operations.clone();
        scheduler
            .run_write(&key, &repo, WriteScope::Worktree, || async {
                let result = async {
                    let git = configured_git(&state.preferences).await?;
                    match &request {
                        LocalWrite::Files(change) => {
                            change_files(&git, &state.repos, &repo, change).await
                        }
                        LocalWrite::Hunks(change) => {
                            update_hunks(&git, &state.repos, &repo, change).await
                        }
                    }
                }
                .await;
                let event = (result.is_ok() || matches!(request, LocalWrite::Files(_)))
                    .then(|| state.repos.invalidate(&repo.id, vec![RepoDomain::Status]));
                if let Some(Ok(event)) = event {
                    let _ = app.emit_to("main", "repo-invalidated", event);
                }
                match result {
                    Ok(()) => Outcome::Success,
                    Err(error) => Outcome::Failure(error),
                }
            })
            .await;
        let result = scheduler.get(&key)?;
        if result.phase == crate::domain::dto::TaskPhase::Succeeded {
            Ok(())
        } else {
            Err(result.error.unwrap_or_else(|| {
                AppError::new(ErrorCode::Internal, "repo.fileActionFailed", true).for_repo(&repo.id)
            }))
        }
    })
    .await
    .map_err(|_| AppError::new(ErrorCode::Internal, "repo.fileActionFailed", true))?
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
    let preferences = state.preferences.clone();
    tauri::async_runtime::spawn(async move {
        operations
            .run_probe(&worker_key, async {
                let verify = async {
                    let git = configured_git(&preferences).await?;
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
