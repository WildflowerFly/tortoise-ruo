use super::repository::Repository;
use crate::domain::dto::{AppError, ErrorCode, TaskId, TaskKey, TaskPhase, TaskProgress};
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::{broadcast, watch, Mutex as AsyncMutex, Semaphore};
use uuid::Uuid;

const RETAINED: usize = 512;

pub struct Scheduler {
    records: Mutex<Records>,
    events: broadcast::Sender<TaskProgress>,
    reads: Semaphore,
    locks: Mutex<ScopeLocks>,
}

#[derive(Default)]
struct Records {
    order: VecDeque<TaskId>,
    entries: HashMap<TaskId, Operation>,
}

struct Operation {
    snapshot: TaskProgress,
    cancelled: watch::Sender<bool>,
}

#[derive(Default)]
struct ScopeLocks {
    worktrees: HashMap<PathBuf, Weak<AsyncMutex<()>>>,
    shared_refs: HashMap<PathBuf, Weak<AsyncMutex<()>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WriteScope {
    Worktree,
    SharedRefs,
}

pub enum Outcome {
    Success,
    Failure(AppError),
    Conflict(AppError),
    Partial(AppError),
    Unknown(AppError),
}

impl Default for Scheduler {
    fn default() -> Self {
        Self {
            records: Mutex::default(),
            events: broadcast::channel(128).0,
            reads: Semaphore::new(4),
            locks: Mutex::default(),
        }
    }
}

impl Scheduler {
    pub fn subscribe(&self) -> broadcast::Receiver<TaskProgress> {
        self.events.subscribe()
    }

    pub fn enqueue(&self, repo: &Repository) -> Result<TaskKey, AppError> {
        let key = TaskKey {
            repo_id: repo.id.clone(),
            task_id: TaskId(Uuid::new_v4().to_string()),
        };
        let snapshot = TaskProgress {
            task_id: key.task_id.clone(),
            repo_id: key.repo_id.clone(),
            seq: 1,
            phase: TaskPhase::Queued,
            cancellable: true,
            progress: None,
            message_key: phase_key(TaskPhase::Queued).to_owned(),
            error: None,
        };
        let mut records = self.records.lock().expect("scheduler records");
        if records.entries.len() >= RETAINED {
            let position = records
                .order
                .iter()
                .position(|id| records.entries[id].snapshot.phase.is_terminal())
                .ok_or_else(|| {
                    AppError::new(ErrorCode::Busy, "operation.busy", true).for_repo(&repo.id)
                })?;
            if let Some(id) = records.order.remove(position) {
                records.entries.remove(&id);
            }
        }
        records.order.push_back(key.task_id.clone());
        records.entries.insert(
            key.task_id.clone(),
            Operation {
                snapshot: snapshot.clone(),
                cancelled: watch::channel(false).0,
            },
        );
        let _ = self.events.send(snapshot);
        Ok(key)
    }

    fn change(
        &self,
        record: &mut Operation,
        phase: TaskPhase,
        error: Option<AppError>,
    ) -> TaskProgress {
        let state = &mut record.snapshot;
        state.seq += 1;
        state.phase = phase;
        state.cancellable = matches!(phase, TaskPhase::Queued | TaskPhase::Preparing);
        state.message_key = phase_key(phase).to_owned();
        state.error = error;
        let _ = self.events.send(state.clone());
        state.clone()
    }

    pub fn get(&self, key: &TaskKey) -> Result<TaskProgress, AppError> {
        Ok(
            entry(&mut self.records.lock().expect("scheduler records"), key)?
                .snapshot
                .clone(),
        )
    }

    pub fn cancel(&self, key: &TaskKey) -> Result<TaskProgress, AppError> {
        let mut records = self.records.lock().expect("scheduler records");
        let record = entry(&mut records, key)?;
        if record.snapshot.phase.is_terminal() {
            return Ok(record.snapshot.clone());
        }
        if !record.snapshot.cancellable {
            return Err(AppError::new(
                ErrorCode::CancellationUnsafe,
                "operation.cancellationUnsafe",
                false,
            )
            .for_task(key));
        }
        let result = self.change(record, TaskPhase::Cancelled, None);
        record.cancelled.send_replace(true);
        Ok(result)
    }

    fn cancellation(&self, key: &TaskKey) -> Option<watch::Receiver<bool>> {
        entry(&mut self.records.lock().expect("scheduler records"), key)
            .ok()
            .map(|r| r.cancelled.subscribe())
    }

    fn advance(
        &self,
        key: &TaskKey,
        from: TaskPhase,
        to: TaskPhase,
        error: Option<AppError>,
    ) -> bool {
        let mut records = self.records.lock().expect("scheduler records");
        let Ok(record) = entry(&mut records, key) else {
            return false;
        };
        if record.snapshot.phase != from {
            return false;
        }
        self.change(record, to, error.map(|e| e.for_task(key)));
        true
    }

    fn finish(&self, key: &TaskKey, from: TaskPhase, outcome: Outcome) {
        let (phase, error) = match outcome {
            Outcome::Success => (TaskPhase::Succeeded, None),
            Outcome::Failure(error) => (TaskPhase::Failed, Some(error)),
            Outcome::Conflict(error) => (TaskPhase::Conflict, Some(error)),
            Outcome::Partial(error) => (TaskPhase::Partial, Some(error)),
            Outcome::Unknown(error) => (TaskPhase::UnknownResult, Some(error)),
        };
        self.advance(key, from, phase, error);
    }

    pub async fn with_read<T>(&self, operation: impl Future<Output = T>) -> T {
        let _permit = self
            .reads
            .acquire()
            .await
            .expect("read semaphore stays open");
        operation.await
    }

    // Reserve this for side-effect-free work. Dropping the probe only cancels built-in, helper-free Git subprocesses.
    pub async fn run_probe(&self, key: &TaskKey, operation: impl Future<Output = Outcome>) {
        let Some(mut signal) = self.cancellation(key) else {
            return;
        };
        tokio::select! {
            biased;
            _ = signal.wait_for(|cancelled| *cancelled) => {},
            _ = self.with_read(async {
                if self.advance(key, TaskPhase::Queued, TaskPhase::Preparing, None) {
                    self.finish(key, TaskPhase::Preparing, operation.await);
                }
            }) => {},
        }
    }

    /// Start in an application-owned worker, not in a cancel-on-disconnect request.
    /// The closure may mutate Git state only in this phase; it must run to a classified outcome.
    pub async fn run_write<F, Fut>(
        &self,
        key: &TaskKey,
        repo: &Repository,
        scope: WriteScope,
        operation: F,
    ) where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Outcome>,
    {
        if key.repo_id != repo.id {
            return;
        }
        let Some(mut signal) = self.cancellation(key) else {
            return;
        };
        let (worktree, shared) = {
            let mut locks = self.locks.lock().expect("scope locks");
            let worktree = lock_for(&mut locks.worktrees, &repo.worktree);
            let shared = (scope == WriteScope::SharedRefs)
                .then(|| lock_for(&mut locks.shared_refs, &repo.common_dir));
            (worktree, shared)
        };
        let acquire = async {
            let worktree = worktree.lock_owned().await;
            let shared = match shared {
                Some(lock) => Some(lock.lock_owned().await),
                None => None,
            };
            (worktree, shared)
        };
        let _guards = tokio::select! {
            biased;
            _ = signal.wait_for(|cancelled| *cancelled) => return,
            guards = acquire => guards,
        };
        // Acquire both locks before admitting the write, in fixed worktree → shared-ref order.
        if self.advance(key, TaskPhase::Queued, TaskPhase::Writing, None) {
            self.finish(key, TaskPhase::Writing, operation().await);
        }
    }
}

fn entry<'a>(records: &'a mut Records, key: &TaskKey) -> Result<&'a mut Operation, AppError> {
    records
        .entries
        .get_mut(&key.task_id)
        .filter(|record| record.snapshot.repo_id == key.repo_id)
        .ok_or_else(|| {
            AppError::new(ErrorCode::TaskNotFound, "operation.notFound", false).for_task(key)
        })
}
fn lock_for(
    map: &mut HashMap<PathBuf, Weak<AsyncMutex<()>>>,
    path: &PathBuf,
) -> Arc<AsyncMutex<()>> {
    map.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = map.get(path).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(AsyncMutex::new(()));
    map.insert(path.clone(), Arc::downgrade(&lock));
    lock
}
fn phase_key(phase: TaskPhase) -> &'static str {
    match phase {
        TaskPhase::Queued => "operation.queued",
        TaskPhase::Preparing => "operation.preparing",
        TaskPhase::Writing => "operation.writing",
        TaskPhase::Succeeded => "operation.succeeded",
        TaskPhase::Failed => "operation.failed",
        TaskPhase::Cancelled => "operation.cancelled",
        TaskPhase::Conflict => "operation.conflict",
        TaskPhase::Partial => "operation.partial",
        TaskPhase::UnknownResult => "operation.unknownResult",
    }
}
