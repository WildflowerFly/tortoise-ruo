mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{DiffRequest, ErrorCode},
    infra::{
        diff::local_diff,
        history::{compare_commits, detail, history},
        repository::RepoRegistry,
    },
};
use git_jun::{
    domain::dto::{HeadState, HistoryWrite, OperationKind},
    infra::history::mutate_history,
};
use std::fs;

#[tokio::test]
async fn checkout_and_revert_classify_real_writes_and_conflicts() {
    let f = Fixture::new().await;
    f.init(&f.root);
    let path = f.root.join("file.txt");
    fs::write(&path, "one\n").unwrap();
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "root"]);
    let oid = || {
        String::from_utf8(f.ok(&f.root, ["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned()
    };
    let root = oid();
    fs::write(&path, "two\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "change"]);
    let changed = oid();
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let mut request = HistoryWrite {
        repo_id: repo.id.clone(),
        generation: opened.generation,
        expected_head: opened.head,
        oid: changed.clone(),
        confirmed: true,
    };
    fs::write(&path, "dirty\n").unwrap();
    assert_eq!(
        mutate_history(&f.runner, &registry, &repo, &request, true)
            .await
            .unwrap_err()
            .code,
        ErrorCode::WorktreeDirty
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "dirty\n");
    fs::write(&path, "two\n").unwrap();
    mutate_history(&f.runner, &registry, &repo, &request, true)
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
    assert_ne!(oid(), changed);
    request.oid = root.clone();
    assert_eq!(
        mutate_history(&f.runner, &registry, &repo, &request, false)
            .await
            .unwrap_err()
            .code,
        ErrorCode::SnapshotExpired
    );
    let reverted = oid();
    request.expected_head = registry.snapshot(&f.runner, &repo.id).await.unwrap().head;
    mutate_history(&f.runner, &registry, &repo, &request, false)
        .await
        .unwrap();
    assert_eq!(
        registry.snapshot(&f.runner, &repo.id).await.unwrap().head,
        HeadState::Detached { oid: root }
    );
    f.ok(&f.root, ["switch", "main"]);
    assert_eq!(oid(), reverted);
    fs::write(&path, "conflicts\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "later edit"]);
    request.oid = changed;
    request.expected_head = registry.snapshot(&f.runner, &repo.id).await.unwrap().head;
    assert_eq!(
        mutate_history(&f.runner, &registry, &repo, &request, true)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    assert!(matches!(
        registry
            .snapshot(&f.runner, &repo.id)
            .await
            .unwrap()
            .operation
            .kind,
        OperationKind::Revert
    ));
}

#[tokio::test]
async fn history_paginates_topologically_and_pins_commit_diffs() {
    let f = Fixture::new().await;
    f.init(&f.root);
    fs::write(f.root.join("词.txt"), "one\n").unwrap();
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "root", "-m", "第二行"]);
    let root = String::from_utf8(f.ok(&f.root, ["rev-parse", "HEAD"]))
        .unwrap()
        .trim()
        .to_owned();
    f.ok(&f.root, ["branch", "peer"]);
    fs::write(f.root.join("词.txt"), "two\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "modify"]);
    for i in 0..100 {
        f.ok(
            &f.root,
            ["commit", "--allow-empty", "-m", &format!("extra {i}")],
        );
    }
    f.ok(&f.root, ["switch", "peer"]);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "side"]);
    f.ok(&f.root, ["switch", "main"]);
    f.ok(&f.root, ["merge", "--no-edit", "peer"]);
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let first = history(&f.runner, &repo, None).await.unwrap();
    assert_eq!(first.rows.len(), 100);
    assert_eq!(first.rows[0].parents.len(), 2);
    let second = history(&f.runner, &repo, first.next.clone()).await.unwrap();
    assert!(second.next.is_none());
    let positions: std::collections::HashMap<_, _> = first
        .rows
        .iter()
        .chain(&second.rows)
        .enumerate()
        .map(|(i, row)| (row.oid.as_str(), i))
        .collect();
    assert_eq!(positions.len(), 104);
    for row in first.rows.iter().chain(&second.rows) {
        for parent in &row.parents {
            assert!(positions[row.oid.as_str()] < positions[parent.as_str()]);
        }
    }
    let view = detail(&f.runner, &repo, &root).await.unwrap();
    assert_eq!(view.commit.subject, "root");
    assert!(view.message.contains("第二行"));
    let file = &view.comparison.changes.files[0];
    let diff = local_diff(
        &f.runner,
        &registry,
        &repo,
        DiffRequest {
            repo_id: repo.id.clone(),
            file_id: file.file_id.clone(),
            source: file.source.clone(),
            snapshot_id: view.comparison.snapshot_id,
        },
    )
    .await
    .unwrap();
    assert_eq!(diff.old.content, None);
    assert_eq!(diff.new.content.as_deref(), Some("one\n"));
    let comparison = compare_commits(&f.runner, &repo, &root, &first.rows[0].oid)
        .await
        .unwrap();
    assert_eq!(
        (comparison.changes.additions, comparison.changes.deletions),
        (1, 1)
    );
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "moves tip"]);
    assert_eq!(
        history(&f.runner, &repo, first.next)
            .await
            .unwrap_err()
            .code,
        ErrorCode::SnapshotExpired
    );
    assert!(detail(&f.runner, &repo, "HEAD~1").await.is_err());
}
