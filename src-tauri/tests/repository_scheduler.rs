mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{ErrorCode, HeadState, RepoDomain, TaskKey, TaskPhase},
    infra::{
        repository::RepoRegistry,
        scheduler::{Outcome, Scheduler, WriteScope},
    },
};
use std::{
    future::{pending, poll_fn, Future},
    task::Poll,
};
use tokio::sync::oneshot;

#[tokio::test]
async fn reopens_by_canonical_worktree_and_tracks_generation_and_head() {
    let fixture = Fixture::new().await;
    let registry = RepoRegistry::default();
    let root = &fixture.root;
    let git = &fixture.runner;
    assert_eq!(
        registry.open(git, root, false).await.unwrap_err().code,
        ErrorCode::TrustRequired
    );
    assert_eq!(
        registry.open(git, root, true).await.unwrap_err().code,
        ErrorCode::RepositoryInvalid
    );
    fixture.init(root);
    let first = registry.open(git, root, true).await.unwrap();
    assert!(matches!(first.head, HeadState::Unborn { .. }));
    let child = root.join("child");
    std::fs::create_dir(&child).unwrap();
    let alias = registry.open(git, &child, true).await.unwrap();
    assert_eq!(alias.repo_id, first.repo_id);
    fixture.ok(root, ["commit", "--allow-empty", "-m", "initial"]);
    let event = registry
        .invalidate(&first.repo_id, vec![RepoDomain::Status])
        .unwrap();
    let latest = registry.snapshot(git, &first.repo_id).await.unwrap();
    assert_eq!(latest.generation, event.generation);
    assert_eq!(latest.generation, first.generation + 1);
    assert!(matches!(latest.head, HeadState::Branch { .. }));
    fixture.ok(root, ["switch", "--detach", "HEAD"]);
    assert!(matches!(
        registry.snapshot(git, &first.repo_id).await.unwrap().head,
        HeadState::Detached { .. }
    ));
    registry.close(&first.repo_id).unwrap();
    assert_eq!(
        registry
            .snapshot(git, &first.repo_id)
            .await
            .unwrap_err()
            .code,
        ErrorCode::RepositoryClosed
    );
}

#[tokio::test]
async fn recoverable_phases_distinguish_queued_preparing_and_non_cancellable_write() {
    let fixture = Fixture::new().await;
    fixture.init(&fixture.root);
    let registry = RepoRegistry::default();
    let snapshot = registry
        .open(&fixture.runner, &fixture.root, true)
        .await
        .unwrap();
    let repo = registry.get(&snapshot.repo_id).unwrap();
    let scheduler = Scheduler::default();
    let queued = scheduler.enqueue(&repo).unwrap();
    assert_eq!(
        scheduler.cancel(&queued).unwrap().phase,
        TaskPhase::Cancelled
    );
    scheduler
        .run_probe(&queued, async { panic!("cancelled queue item started") })
        .await;
    let active = scheduler.enqueue(&repo).unwrap();
    let mut probe = Box::pin(scheduler.run_probe(&active, pending()));
    poll_fn(|cx| {
        assert!(probe.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    let preparing = scheduler.get(&active).unwrap();
    assert_eq!(preparing.phase, TaskPhase::Preparing);
    assert!(preparing.cancellable);
    scheduler.cancel(&active).unwrap();
    probe.await;
    assert_eq!(scheduler.get(&active).unwrap().seq, preparing.seq + 1);
    let writing = scheduler.enqueue(&repo).unwrap();
    let (release, hold) = oneshot::channel::<()>();
    let mut writer =
        Box::pin(
            scheduler.run_write(&writing, &repo, WriteScope::Worktree, || async {
                hold.await.unwrap();
                Outcome::Success
            }),
        );
    poll_fn(|cx| {
        assert!(writer.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    let progress = scheduler.get(&writing).unwrap();
    assert_eq!(progress.phase, TaskPhase::Writing);
    assert!(!progress.cancellable);
    assert_eq!(
        scheduler.cancel(&writing).unwrap_err().code,
        ErrorCode::CancellationUnsafe
    );
    release.send(()).unwrap();
    writer.await;
    assert_eq!(scheduler.get(&writing).unwrap().phase, TaskPhase::Succeeded);
    assert_eq!(
        scheduler
            .get(&TaskKey {
                repo_id: git_jun::domain::dto::RepoId("wrong".into()),
                ..writing
            })
            .unwrap_err()
            .code,
        ErrorCode::TaskNotFound
    );
}

#[tokio::test]
async fn worktree_writes_serialize_and_linked_worktrees_share_ref_lock_only() {
    let fixture = Fixture::new().await;
    let left = fixture.root.join("left");
    let right = fixture.root.join("right worktree");
    std::fs::create_dir(&left).unwrap();
    fixture.init(&left);
    fixture.ok(&left, ["commit", "--allow-empty", "-m", "initial"]);
    // Relative fixture path keeps Windows Git from receiving a verbatim NT path.
    fixture.ok(
        &left,
        ["worktree", "add", "-b", "other", "../right worktree"],
    );
    let registry = RepoRegistry::default();
    let a = registry.open(&fixture.runner, &left, true).await.unwrap();
    let b = registry.open(&fixture.runner, &right, true).await.unwrap();
    assert_ne!(a.repo_id, b.repo_id);
    assert_ne!(a.git_dir, b.git_dir);
    assert_eq!(a.common_dir, b.common_dir);
    let left_repo = registry.get(&a.repo_id).unwrap();
    let right_repo = registry.get(&b.repo_id).unwrap();
    let scheduler = Scheduler::default();
    let blocker = scheduler.enqueue(&left_repo).unwrap();
    let (release, hold) = oneshot::channel();
    let mut writer =
        Box::pin(
            scheduler.run_write(&blocker, &left_repo, WriteScope::SharedRefs, || async {
                hold.await.unwrap();
                Outcome::Success
            }),
        );
    poll_fn(|cx| {
        assert!(writer.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    let blocked_local = scheduler.enqueue(&left_repo).unwrap();
    let mut local = Box::pin(scheduler.run_write(
        &blocked_local,
        &left_repo,
        WriteScope::Worktree,
        || async { Outcome::Success },
    ));
    poll_fn(|cx| {
        assert!(local.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    assert_eq!(
        scheduler.get(&blocked_local).unwrap().phase,
        TaskPhase::Queued
    );
    let independent = scheduler.enqueue(&right_repo).unwrap();
    scheduler
        .run_write(&independent, &right_repo, WriteScope::Worktree, || async {
            Outcome::Success
        })
        .await;
    let blocked_shared = scheduler.enqueue(&right_repo).unwrap();
    let mut shared = Box::pin(scheduler.run_write(
        &blocked_shared,
        &right_repo,
        WriteScope::SharedRefs,
        || async {
            panic!("cancelled waiting writer ran");
        },
    ));
    poll_fn(|cx| {
        assert!(shared.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    assert_eq!(
        scheduler.get(&blocked_shared).unwrap().phase,
        TaskPhase::Queued
    );
    scheduler.cancel(&blocked_shared).unwrap();
    shared.await;
    release.send(()).unwrap();
    writer.await;
    local.await;
    assert_eq!(
        scheduler.get(&blocked_local).unwrap().phase,
        TaskPhase::Succeeded
    );
    assert_eq!(
        scheduler.get(&independent).unwrap().phase,
        TaskPhase::Succeeded
    );
}
