mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{BranchComparisonRequest, ComparisonMode, DiffRequest, ErrorCode},
    infra::{
        compare::{branch_refs, compare_branches},
        diff::local_diff,
        repository::RepoRegistry,
    },
};
use std::fs;

#[tokio::test]
async fn fixed_snapshots_and_counts_agree_when_refs_move_or_swap() {
    let f = Fixture::new().await;
    f.init(&f.root);
    let filename = "词 空格.txt";
    fs::write(f.root.join(filename), "original\n").unwrap();
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "common root"]);
    f.ok(&f.root, ["branch", "peer"]);
    fs::write(f.root.join(filename), "base edit\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "base only"]);
    f.ok(&f.root, ["switch", "peer"]);
    fs::write(f.root.join(filename), "remote edit\nnew line\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "peer one"]);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "peer two"]);
    f.ok(&f.root, ["update-ref", "refs/remotes/origin/peer", "HEAD"]);
    f.ok(
        &f.root,
        [
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/peer",
        ],
    );
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let mut request = BranchComparisonRequest {
        repo_id: repo.id.clone(),
        base: "refs/heads/main".into(),
        compare: "refs/remotes/origin/peer".into(),
        mode: ComparisonMode::MergeBase,
    };
    let refs = branch_refs(&f.runner, &repo).await.unwrap();
    assert!(refs.contains(&request.compare));
    assert!(!refs.iter().any(|name| name.ends_with("/HEAD")));
    let view = compare_branches(&f.runner, &repo, &request).await.unwrap();
    assert_eq!(view.left_oid, view.merge_bases[0]);
    assert_eq!((view.base_only, view.compare_only), (1, 2));
    assert_eq!(
        (view.base_commits.len(), view.compare_commits.len()),
        (1, 2)
    );
    assert_eq!((view.changes.additions, view.changes.deletions), (2, 1));
    assert_eq!(view.changes.files[0].display_path, filename);
    let entry = &view.changes.files[0];
    let diff = DiffRequest {
        repo_id: repo.id.clone(),
        file_id: entry.file_id.clone(),
        source: entry.source.clone(),
        snapshot_id: view.snapshot_id,
    };
    request.mode = ComparisonMode::Snapshots;
    let snapshots = compare_branches(&f.runner, &repo, &request).await.unwrap();
    assert_eq!(snapshots.left_oid, view.base_oid);
    std::mem::swap(&mut request.base, &mut request.compare);
    let swapped = compare_branches(&f.runner, &repo, &request).await.unwrap();
    assert_eq!((swapped.base_only, swapped.compare_only), (2, 1));
    assert_eq!(
        (swapped.changes.additions, swapped.changes.deletions),
        (1, 2)
    );
    request.compare = request.base.clone();
    let same = compare_branches(&f.runner, &repo, &request).await.unwrap();
    assert!(same.changes.files.is_empty());
    assert_eq!((same.base_only, same.compare_only), (0, 0));
    request.compare.push_str("~1");
    assert_eq!(
        compare_branches(&f.runner, &repo, &request)
            .await
            .unwrap_err()
            .code,
        ErrorCode::PathUnsupported
    );
    f.ok(
        &f.root,
        ["update-ref", "refs/remotes/origin/peer", "refs/heads/main"],
    );
    let result = local_diff(&f.runner, &registry, &repo, diff.clone())
        .await
        .unwrap();
    assert_eq!(result.old.content.as_deref(), Some("original\n"));
    assert_eq!(
        result.new.content.as_deref(),
        Some("remote edit\nnew line\n")
    );
    assert_eq!((result.additions, result.deletions), (Some(2), Some(1)));
    assert!(result.hunks.is_empty());
    assert_eq!(
        local_diff(
            &f.runner,
            &registry,
            &repo,
            DiffRequest {
                snapshot_id: "invalid".into(),
                ..diff
            }
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::SnapshotExpired
    );
}

#[tokio::test]
async fn criss_cross_and_unrelated_branches_use_snapshot_fallback() {
    let f = Fixture::new().await;
    f.init(&f.root);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "root"]);
    let value = |args: &[&str]| {
        String::from_utf8(f.ok(&f.root, args))
            .unwrap()
            .trim()
            .to_owned()
    };
    let tree = value(&["rev-parse", "HEAD^{tree}"]);
    let a = value(&["commit-tree", &tree, "-p", "HEAD", "-m", "A"]);
    let b = value(&["commit-tree", &tree, "-p", "HEAD", "-m", "B"]);
    let left = value(&["commit-tree", &tree, "-p", &a, "-p", &b, "-m", "left merge"]);
    let right = value(&[
        "commit-tree",
        &tree,
        "-p",
        &b,
        "-p",
        &a,
        "-m",
        "right merge",
    ]);
    let unrelated = value(&["commit-tree", &tree, "-m", "unrelated"]);
    for (reference, tip) in [
        ("refs/heads/left", &left),
        ("refs/heads/right", &right),
        ("refs/heads/unrelated", &unrelated),
    ] {
        f.ok(&f.root, ["update-ref", reference, tip]);
    }
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let mut request = BranchComparisonRequest {
        repo_id: repo.id.clone(),
        base: "refs/heads/left".into(),
        compare: "refs/heads/right".into(),
        mode: ComparisonMode::MergeBase,
    };
    let view = compare_branches(&f.runner, &repo, &request).await.unwrap();
    assert_eq!(view.merge_bases.len(), 2);
    assert!(view.merge_bases.contains(&a) && view.merge_bases.contains(&b));
    assert!(matches!(view.mode, ComparisonMode::Snapshots));
    assert_eq!(view.left_oid, left);
    request.compare = "refs/heads/unrelated".into();
    let view = compare_branches(&f.runner, &repo, &request).await.unwrap();
    assert!(view.merge_bases.is_empty());
    assert!(matches!(view.mode, ComparisonMode::Snapshots));
}
