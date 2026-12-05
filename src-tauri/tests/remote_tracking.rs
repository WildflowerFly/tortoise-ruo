mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{ErrorCode, SetRemoteUpstream},
    infra::{
        repository::RepoRegistry,
        tracking::{cached_branches, fetch, online_branches, set_upstream},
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

#[tokio::test]
async fn online_advertisement_does_not_fetch_or_set_tracking() {
    let f = Fixture::new().await;
    let bare = f.root.join("remote with spaces.git");
    let work = f.root.join("work");
    std::fs::create_dir(&work).unwrap();
    f.init(&work);
    f.ok(&work, ["commit", "--allow-empty", "-m", "base"]);
    f.ok(&f.root, ["init", "--bare", bare.to_str().unwrap()]);
    f.ok(
        &work,
        [
            "push",
            bare.to_str().unwrap(),
            "HEAD:refs/heads/server-only",
            "HEAD:refs/tags/not-a-branch",
        ],
    );
    f.ok(&work, ["remote", "add", "origin", bare.to_str().unwrap()]);
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &work, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let before_refs = f.ok(&work, ["show-ref"]);
    let before_config = std::fs::read(repo.common_dir.join("config")).unwrap();
    assert!(cached_branches(&f.runner, &repo, "origin")
        .await
        .unwrap()
        .branches
        .is_empty());
    let fresh = online_branches(&f.runner, &repo, "origin").await.unwrap();
    assert_eq!(fresh.branches.len(), 1);
    let only = &fresh.branches[0];
    assert!(only.online);
    assert!(only.tracking.is_none());
    assert_eq!(only.observed_at, fresh.observed_at);
    assert_eq!(only.source.reference, "refs/heads/server-only");
    assert_eq!(
        only.source.oid.as_deref(),
        Some(
            String::from_utf8(f.ok(&work, ["rev-parse", "HEAD"]))
                .unwrap()
                .trim()
        )
    );
    assert_eq!(f.ok(&work, ["show-ref"]), before_refs);
    assert_eq!(
        std::fs::read(repo.common_dir.join("config")).unwrap(),
        before_config
    );
    assert!(!repo.git_dir.join("FETCH_HEAD").exists());
    let peer = f.root.join("peer");
    f.ok(
        &f.root,
        [
            "clone",
            "--no-checkout",
            bare.to_str().unwrap(),
            peer.to_str().unwrap(),
        ],
    );
    f.ok(&peer, ["switch", "--create", "peer", "origin/server-only"]);
    f.ok(
        &peer,
        [
            "-c",
            "user.name=Peer",
            "-c",
            "user.email=peer@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "server update",
        ],
    );
    f.ok(
        &peer,
        [
            "push",
            "origin",
            "HEAD:refs/heads/server-only",
            "HEAD:refs/heads/other",
        ],
    );
    std::fs::write(work.join("untracked"), b"keep").unwrap();
    let index_path = repo.git_dir.join("index");
    let old_index = std::fs::read(&index_path).ok();
    fetch(&f.runner, &repo, "origin", Some("refs/heads/server-only"))
        .await
        .unwrap();
    let tracking = cached_branches(&f.runner, &repo, "origin").await.unwrap();
    assert_eq!(tracking.branches.len(), 1);
    assert_eq!(
        tracking.branches[0].source.oid.as_deref(),
        Some(
            String::from_utf8(f.ok(&peer, ["rev-parse", "HEAD"]))
                .unwrap()
                .trim()
        )
    );
    assert_eq!(
        f.ok(&work, ["rev-parse", "HEAD"]),
        f.ok(&peer, ["rev-parse", "HEAD^1"])
    );
    assert_eq!(std::fs::read(&index_path).ok(), old_index);
    assert_eq!(std::fs::read(work.join("untracked")).unwrap(), b"keep");
    assert!(!repo.git_dir.join("FETCH_HEAD").exists());
    assert!(f.ok(&work, ["tag", "--list"]).is_empty());
    f.ok(
        &work,
        [
            "symbolic-ref",
            "refs/remotes/origin/other",
            "refs/heads/main",
        ],
    );
    assert_eq!(
        fetch(&f.runner, &repo, "origin", None)
            .await
            .unwrap_err()
            .message_key,
        "remote.symbolicTrackingRef"
    );
    assert_eq!(
        f.ok(&work, ["rev-parse", "HEAD"]),
        f.ok(&peer, ["rev-parse", "HEAD^1"])
    );
    f.ok(
        &work,
        ["symbolic-ref", "--delete", "refs/remotes/origin/other"],
    );
    fetch(&f.runner, &repo, "origin", None).await.unwrap();
    assert_eq!(
        cached_branches(&f.runner, &repo, "origin")
            .await
            .unwrap()
            .branches
            .len(),
        2
    );
    assert!(!repo.git_dir.join("FETCH_HEAD").exists());
    f.ok(
        &work,
        ["remote", "set-url", "origin", "http://example.invalid/repo"],
    );
    assert_eq!(
        online_branches(&f.runner, &repo, "origin")
            .await
            .unwrap_err()
            .message_key,
        "remote.transportUnsupported"
    );
}
