mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{ErrorCode, SetRemoteUpstream},
    infra::{
        repository::RepoRegistry,
        tracking::{cached_branches, set_upstream},
    },
};

#[tokio::test]
async fn cached_branch_selection_and_divergence_are_bound_to_the_target_tip() {
    let f = Fixture::new().await;
    f.init(&f.root);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "base"]);
    f.ok(&f.root, ["branch", "peer"]);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "local change"]);
    f.ok(&f.root, ["switch", "peer"]);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "remote change"]);
    f.ok(&f.root, ["switch", "main"]);
    f.ok(
        &f.root,
        ["remote", "add", "origin", "https://example.invalid/repo"],
    );
    f.ok(
        &f.root,
        [
            "update-ref",
            "refs/remotes/origin/topic/more",
            "refs/heads/peer",
        ],
    );
    f.ok(
        &f.root,
        [
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/topic/more",
        ],
    );
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let view = cached_branches(&f.runner, &repo, "origin").await.unwrap();
    let state = &view.tracking;
    assert_eq!(
        (&state.ahead, &state.behind, &state.upstream),
        (&None, &None, &None)
    );
    assert_eq!(view.branches.len(), 1);
    let branch = &view.branches[0];
    assert!(!branch.online);
    assert_eq!(branch.source.reference, "refs/heads/topic/more");
    let mut request = SetRemoteUpstream {
        repo_id: repo.id.clone(),
        branch: "main".into(),
        remote: "origin".into(),
        reference: branch.source.reference.clone(),
        expected_oid: "stale".into(),
    };
    assert_eq!(
        set_upstream(&f.runner, &repo, &request)
            .await
            .unwrap_err()
            .code,
        ErrorCode::SnapshotExpired
    );
    request.expected_oid = branch.source.oid.clone().unwrap();
    let head = f.ok(&f.root, ["rev-parse", "HEAD"]);
    set_upstream(&f.runner, &repo, &request).await.unwrap();
    let state = |reference: &str| {
        f.ok(
            &f.root,
            ["update-ref", "refs/remotes/origin/topic/more", reference],
        );
    };
    let compare = || cached_branches(&f.runner, &repo, "origin");
    let tracking = compare().await.unwrap().tracking;
    assert_eq!((tracking.ahead, tracking.behind), (Some(1), Some(1)));
    state("HEAD~1");
    let tracking = compare().await.unwrap().tracking;
    assert_eq!((tracking.ahead, tracking.behind), (Some(1), Some(0)));
    f.ok(&f.root, ["switch", "--create", "descendant"]);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "after local"]);
    f.ok(&f.root, ["switch", "main"]);
    state("descendant");
    let tracking = compare().await.unwrap().tracking;
    assert_eq!((tracking.ahead, tracking.behind), (Some(0), Some(1)));
    f.ok(
        &f.root,
        ["update-ref", "-d", "refs/remotes/origin/topic/more"],
    );
    let tracking = compare().await.unwrap().tracking;
    assert_eq!((tracking.ahead, tracking.behind), (None, None));
    assert_eq!(f.ok(&f.root, ["rev-parse", "HEAD"]), head);
}
