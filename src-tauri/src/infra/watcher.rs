use super::repository::{RepoRegistry, Repository};
use crate::domain::dto::{RepoDomain, RepoId};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Emitter};
use tokio::{
    sync::mpsc,
    time::{timeout_at, Instant},
};

#[derive(Default)]
pub struct RepoWatchers(Mutex<HashMap<RepoId, RecommendedWatcher>>);

impl RepoWatchers {
    pub fn start(&self, repo: Arc<Repository>, registry: Arc<RepoRegistry>, app: AppHandle) {
        let mut watchers = self.0.lock().expect("repository watchers lock");
        if watchers.contains_key(&repo.id) || registry.get(&repo.id).is_err() {
            return;
        }
        let Ok((watcher, mut recv)) = watch_changes(repo.clone()) else {
            return;
        };
        watchers.insert(repo.id.clone(), watcher);
        tauri::async_runtime::spawn(async move {
            while next_change(&mut recv).await {
                let Ok(event) = registry.invalidate(&repo.id, vec![RepoDomain::Status]) else {
                    break;
                };
                let _ = app.emit_to("main", "repo-invalidated", event);
            }
        });
    }

    pub fn stop(&self, id: &RepoId) {
        self.0.lock().expect("repository watchers lock").remove(id);
    }
}

pub fn watch_changes(
    repo: Arc<Repository>,
) -> notify::Result<(RecommendedWatcher, mpsc::Receiver<()>)> {
    let (send, recv) = mpsc::channel(1);
    let watched = repo.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if event.is_err()
            || event.is_ok_and(|event| {
                !matches!(event.kind, EventKind::Access(_))
                    && (event.need_rescan()
                        || event.paths.iter().any(|path| relevant(&watched, path)))
            })
        {
            let _ = send.try_send(());
        }
    })?;
    watcher.watch(&repo.worktree, RecursiveMode::Recursive)?;
    if !repo.git_dir.starts_with(&repo.worktree) {
        let _ = watcher.watch(&repo.git_dir, RecursiveMode::NonRecursive);
    }
    if repo.common_dir != repo.git_dir && !repo.common_dir.starts_with(&repo.worktree) {
        let _ = watcher.watch(&repo.common_dir, RecursiveMode::NonRecursive);
    }
    let refs = repo.common_dir.join("refs");
    if !refs.starts_with(&repo.worktree) && refs.is_dir() {
        let _ = watcher.watch(&refs, RecursiveMode::Recursive);
    }
    Ok((watcher, recv))
}

pub async fn next_change(recv: &mut mpsc::Receiver<()>) -> bool {
    const DEBOUNCE: Duration = Duration::from_millis(250);
    if recv.recv().await.is_none() {
        return false;
    }
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match timeout_at(deadline.min(Instant::now() + DEBOUNCE), recv.recv()).await {
            Ok(Some(())) if Instant::now() < deadline => {}
            Ok(None) => return false,
            _ => return true,
        }
    }
}

fn relevant(repo: &Repository, path: &Path) -> bool {
    if let Ok(relative) = path
        .strip_prefix(&repo.git_dir)
        .or_else(|_| path.strip_prefix(&repo.common_dir))
    {
        let git_name = relative
            .components()
            .next()
            .and_then(|component| component.as_os_str().to_str());
        return matches!(
            git_name,
            Some(
                "HEAD"
                    | "index"
                    | "refs"
                    | "packed-refs"
                    | "MERGE_HEAD"
                    | "REVERT_HEAD"
                    | "CHERRY_PICK_HEAD"
                    | "rebase-apply"
                    | "rebase-merge"
                    | "sequencer"
                    | "config"
                    | "config.worktree"
            )
        ) && path.extension().is_none_or(|ext| ext != "lock");
    }
    path.starts_with(&repo.worktree)
}
