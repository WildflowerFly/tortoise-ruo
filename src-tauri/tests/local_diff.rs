mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{DiffRequest, ErrorCode, FileCategory},
    infra::{diff::local_diff, repository::RepoRegistry, status::read_status},
};
use std::fs;

#[tokio::test]
async fn compares_exact_endpoints_and_rejects_expired_content() {
    let f = Fixture::new().await;
    f.init(&f.root);
    fs::write(f.root.join("old name.txt"), b"old\n").unwrap();
    fs::write(f.root.join("gone.txt"), b"delete me\n").unwrap();
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "base"]);
    f.ok(&f.root, ["mv", "old name.txt", "新 名.txt"]);
    fs::write(f.root.join("新 名.txt"), b"crlf\r\nno final line").unwrap();
    fs::write(f.root.join("binary.txt"), b"not\0text").unwrap();
    fs::write(f.root.join("large.txt"), vec![b'a'; 512 * 1024 + 1]).unwrap();
    fs::write(f.root.join("added.txt"), b"").unwrap();
    fs::remove_file(f.root.join("gone.txt")).unwrap();
    let registry = RepoRegistry::default();
    let snapshot = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&snapshot.repo_id).unwrap();
    let (worktree, staged) = read_status(&f.runner, &repo.id, &repo.worktree)
        .await
        .unwrap();
    let request = |files: &[_], path: &str| {
        let entry = files
            .iter()
            .find(|entry: &&git_jun::domain::dto::FileEntry| entry.display_path == path)
            .unwrap();
        DiffRequest {
            repo_id: repo.id.clone(),
            file_id: entry.file_id.clone(),
            source: entry.source.clone(),
            snapshot_id: String::new(),
        }
    };
    let renamed = local_diff(
        &f.runner,
        &registry,
        &repo,
        request(&staged.files, "新 名.txt"),
    )
    .await
    .unwrap();
    assert_eq!(renamed.old.content.as_deref(), Some("old\n"));
    assert_eq!(renamed.old.oid, renamed.new.oid);
    let modified = local_diff(
        &f.runner,
        &registry,
        &repo,
        request(&worktree.files, "新 名.txt"),
    )
    .await
    .unwrap();
    assert_eq!(modified.old.content.as_deref(), Some("old\n"));
    assert_eq!(
        modified.new.content.as_deref(),
        Some("crlf\r\nno final line")
    );
    let summary = modified.summary.unwrap();
    assert!(summary.contains("工作区：含 CRLF，末尾无换行"));
    fs::write(f.root.join("新 名.txt"), b"same status\r\nother content").unwrap();
    assert_eq!(
        local_diff(&f.runner, &registry, &repo, modified.request)
            .await
            .unwrap_err()
            .code,
        ErrorCode::SnapshotExpired
    );
    let gone = local_diff(
        &f.runner,
        &registry,
        &repo,
        request(&worktree.files, "gone.txt"),
    )
    .await
    .unwrap();
    assert_eq!(gone.old.content.as_deref(), Some("delete me\n"));
    assert_eq!(gone.new.content, None);
    let added = local_diff(
        &f.runner,
        &registry,
        &repo,
        request(&worktree.files, "added.txt"),
    )
    .await
    .unwrap();
    assert_eq!(added.old.content, None);
    assert_eq!(added.new.content.as_deref(), Some(""));
    for (path, category) in [
        ("binary.txt", FileCategory::Binary),
        ("large.txt", FileCategory::TooLarge),
    ] {
        let result = local_diff(&f.runner, &registry, &repo, request(&worktree.files, path))
            .await
            .unwrap();
        assert_eq!(
            std::mem::discriminant(&result.category),
            std::mem::discriminant(&category)
        );
        assert_eq!(result.new.content, None);
    }
}
