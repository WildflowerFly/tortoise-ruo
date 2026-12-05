mod common;
use common::Fixture;
use git_jun::{
    domain::dto::{ErrorCode, HeadState, MergeStrategy, MergeWrite, OperationKind},
    infra::{merge::execute, preview::PreviewStorage, repository::RepoRegistry},
};
use std::fs;

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap().trim().to_owned()
}

#[tokio::test]
async fn fixed_merge_can_fast_forward_or_make_a_two_parent_commit() {
    for strategy in [
        MergeStrategy::FastForwardOnly,
        MergeStrategy::AllowFastForward,
        MergeStrategy::MergeCommit,
    ] {
        let f = Fixture::new().await;
        f.init(&f.root);
        fs::write(f.root.join("base"), "base\n").unwrap();
        f.ok(&f.root, ["add", "."]);
        f.ok(&f.root, ["commit", "-m", "base"]);
        f.ok(&f.root, ["switch", "-c", "peer"]);
        fs::write(f.root.join("peer"), "peer\n").unwrap();
        f.ok(&f.root, ["add", "."]);
        f.ok(&f.root, ["commit", "-m", "peer"]);
        let peer = f.ok(&f.root, ["rev-parse", "HEAD"]);
        f.ok(&f.root, ["switch", "main"]);
        if matches!(strategy, MergeStrategy::AllowFastForward) {
            fs::write(f.root.join("main"), "main\n").unwrap();
            f.ok(&f.root, ["add", "."]);
            f.ok(&f.root, ["commit", "-m", "main"]);
        }
        let registry = RepoRegistry::default();
        let snapshot = registry.open(&f.runner, &f.root, true).await.unwrap();
        let repo = registry.get(&snapshot.repo_id).unwrap();
        let HeadState::Branch { reference, oid } = snapshot.head else {
            panic!("expected main")
        };
        let mut plan = MergeWrite {
            repo_id: repo.id.clone(),
            generation: snapshot.generation,
            base: reference,
            base_oid: oid,
            source: "refs/heads/peer".into(),
            source_oid: text(peer),
            strategy,
            confirmed: true,
        };
        let cache = tempfile::tempdir().unwrap();
        let storage = PreviewStorage::open(cache.path()).unwrap();
        fs::write(f.root.join("dirty"), "dirty").unwrap();
        assert_eq!(
            execute(&storage, &f.runner, &registry, &repo, &plan)
                .await
                .unwrap_err()
                .code,
            ErrorCode::WorktreeDirty
        );
        fs::remove_file(f.root.join("dirty")).unwrap();
        let source = std::mem::replace(&mut plan.source_oid, plan.base_oid.clone());
        assert_eq!(
            execute(&storage, &f.runner, &registry, &repo, &plan)
                .await
                .unwrap_err()
                .code,
            ErrorCode::SnapshotExpired
        );
        plan.source_oid = source;
        execute(&storage, &f.runner, &registry, &repo, &plan)
            .await
            .unwrap();
        assert!(f.root.join("peer").is_file());
        if matches!(strategy, MergeStrategy::FastForwardOnly) {
            assert_eq!(text(f.ok(&f.root, ["rev-parse", "HEAD"])), plan.source_oid);
        } else {
            assert_eq!(
                text(f.ok(&f.root, ["show", "-s", "--format=%P"])),
                format!("{} {}", plan.base_oid, plan.source_oid)
            );
        }
    }
}

#[tokio::test]
async fn non_fast_forward_and_unrelated_history_are_rejected_and_actual_conflict_is_preserved() {
    let f = Fixture::new().await;
    f.init(&f.root);
    fs::write(f.root.join("file"), "base\n").unwrap();
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "base"]);
    f.ok(&f.root, ["switch", "--orphan", "unrelated"]);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "unrelated"]);
    let unrelated = f.ok(&f.root, ["rev-parse", "HEAD"]);
    f.ok(&f.root, ["switch", "main"]);
    f.ok(&f.root, ["switch", "-c", "peer"]);
    fs::write(f.root.join("file"), "peer\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "peer"]);
    let peer = f.ok(&f.root, ["rev-parse", "HEAD"]);
    f.ok(&f.root, ["switch", "main"]);
    fs::write(f.root.join("file"), "main\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "main"]);
    let registry = RepoRegistry::default();
    let snapshot = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&snapshot.repo_id).unwrap();
    let HeadState::Branch { reference, oid } = snapshot.head else {
        panic!("expected main")
    };
    let mut plan = MergeWrite {
        repo_id: repo.id.clone(),
        generation: snapshot.generation,
        base: reference,
        base_oid: oid,
        source: "refs/heads/unrelated".into(),
        source_oid: text(unrelated),
        strategy: MergeStrategy::FastForwardOnly,
        confirmed: true,
    };
    let cache = tempfile::tempdir().unwrap();
    let storage = PreviewStorage::open(cache.path()).unwrap();
    assert_eq!(
        execute(&storage, &f.runner, &registry, &repo, &plan)
            .await
            .unwrap_err()
            .code,
        ErrorCode::PathUnsupported
    );
    assert_eq!(text(f.ok(&f.root, ["rev-parse", "HEAD"])), plan.base_oid);
    plan.source = "refs/heads/peer".into();
    plan.source_oid = text(peer);
    assert_eq!(
        execute(&storage, &f.runner, &registry, &repo, &plan)
            .await
            .unwrap_err()
            .code,
        ErrorCode::PathUnsupported
    );
    plan.strategy = MergeStrategy::AllowFastForward;
    assert_eq!(
        execute(&storage, &f.runner, &registry, &repo, &plan)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    assert_eq!(
        text(f.ok(&f.root, ["rev-parse", "MERGE_HEAD"])),
        plan.source_oid
    );
    assert!(!f.ok(&f.root, ["ls-files", "-u"]).is_empty());
    assert_eq!(
        registry
            .snapshot(&f.runner, &repo.id)
            .await
            .unwrap()
            .operation
            .kind,
        OperationKind::Merge
    );
    assert_eq!(
        execute(&storage, &f.runner, &registry, &repo, &plan)
            .await
            .unwrap_err()
            .code,
        ErrorCode::PathUnsupported
    );
}
