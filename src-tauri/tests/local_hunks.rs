mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{DiffRequest, ErrorCode, HunkChange},
    infra::{diff::local_diff, hunks::update_hunks, repository::RepoRegistry, status::read_status},
};
use std::fs;

#[tokio::test]
async fn only_changes_selected_index_hunks_and_rejects_stale_or_locked_updates() {
    let f = Fixture::new().await;
    f.init(&f.root);
    f.ok(&f.root, ["config", "core.autocrlf", "false"]);
    let original: String = (0..48).map(|i| format!("line {i:02}\r\n")).collect();
    let original = original.trim_end_matches("\r\n");
    let file = "file names.txt";
    fs::write(f.root.join(file), original).unwrap();
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "base"]);
    let modified = original
        .replace("line 04", "four")
        .replace("line 06", "six")
        .replace("line 37", "thirty-seven");
    fs::write(f.root.join(file), &modified).unwrap();
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let read_diff = async |staged| {
        let (worktree, index) = read_status(&f.runner, &repo.id, &repo.worktree)
            .await
            .unwrap();
        let list = if staged { index } else { worktree };
        let entry = list
            .files
            .iter()
            .find(|entry| entry.display_path == file)
            .unwrap();
        local_diff(
            &f.runner,
            &registry,
            &repo,
            DiffRequest {
                repo_id: repo.id.clone(),
                file_id: entry.file_id.clone(),
                source: entry.source.clone(),
                snapshot_id: String::new(),
            },
        )
        .await
        .unwrap()
    };
    let diff = read_diff(false).await;
    assert_eq!(
        diff.hunks.len(),
        2,
        "adjacent edits should form one selectable hunk"
    );
    let change = HunkChange {
        request: diff.request,
        hunk_ids: vec![diff.hunks[0].hunk_id.clone()],
    };
    let lock = repo.git_dir.join("index.lock");
    fs::write(&lock, "external lock").unwrap();
    assert_eq!(
        update_hunks(&f.runner, &registry, &repo, &change)
            .await
            .unwrap_err()
            .code,
        ErrorCode::GitLocked
    );
    assert_eq!(fs::read(&lock).unwrap(), b"external lock");
    fs::remove_file(&lock).unwrap();
    update_hunks(&f.runner, &registry, &repo, &change)
        .await
        .unwrap();
    assert_eq!(
        f.ok(&f.root, ["show", ":file names.txt"]),
        original
            .replace("line 04", "four")
            .replace("line 06", "six")
            .as_bytes()
    );
    assert_eq!(fs::read(f.root.join(file)).unwrap(), modified.as_bytes());
    let worktree = read_diff(false).await;
    assert_eq!(worktree.hunks.len(), 1);
    let remaining = HunkChange {
        request: worktree.request,
        hunk_ids: vec![worktree.hunks[0].hunk_id.clone()],
    };
    fs::write(
        f.root.join(file),
        modified.replace("thirty-seven", "external"),
    )
    .unwrap();
    let before = fs::read(repo.git_dir.join("index")).unwrap();
    assert_eq!(
        update_hunks(&f.runner, &registry, &repo, &remaining)
            .await
            .unwrap_err()
            .code,
        ErrorCode::SnapshotExpired
    );
    assert_eq!(fs::read(repo.git_dir.join("index")).unwrap(), before);
    assert!(!lock.exists());
    fs::write(f.root.join(file), &modified).unwrap();
    update_hunks(&f.runner, &registry, &repo, &remaining)
        .await
        .unwrap();
    let staged = read_diff(true).await;
    let remove_first = HunkChange {
        request: staged.request,
        hunk_ids: vec![staged.hunks[0].hunk_id.clone()],
    };
    update_hunks(&f.runner, &registry, &repo, &remove_first)
        .await
        .unwrap();
    assert_eq!(
        f.ok(&f.root, ["show", ":file names.txt"]),
        original.replace("line 37", "thirty-seven").as_bytes()
    );
    assert_eq!(fs::read(f.root.join(file)).unwrap(), modified.as_bytes());
    assert!(!lock.exists());
}
