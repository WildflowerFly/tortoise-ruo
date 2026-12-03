mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{ChangeFiles, ErrorCode, FileAction, RepoDomain, StatusSection},
    infra::{
        file_actions::{change_files, locate_file},
        repository::RepoRegistry,
        status::read_status,
    },
};
use std::fs;

fn id(section: &StatusSection, path: &str) -> String {
    section
        .files
        .iter()
        .find(|file| file.display_path == path)
        .unwrap()
        .file_id
        .clone()
}

#[tokio::test]
async fn unborn_batch_and_confirmed_delete_only_touch_selected_files() {
    let f = Fixture::new().await;
    f.init(&f.root);
    for path in ["-option.txt", "词 空格.txt", "keep.txt"] {
        fs::write(f.root.join(path), path).unwrap();
    }
    let registry = RepoRegistry::default();
    let snapshot = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&snapshot.repo_id).unwrap();
    let request = |action, file_ids, confirmed| ChangeFiles {
        repo_id: repo.id.clone(),
        generation: snapshot.generation,
        action,
        file_ids,
        confirmed,
    };
    let (worktree, _) = read_status(&f.runner, &repo.id, &repo.worktree)
        .await
        .unwrap();
    let paths = ["-option.txt", "词 空格.txt"];
    let ids = paths.iter().map(|path| id(&worktree, path)).collect();
    change_files(
        &f.runner,
        &registry,
        &repo,
        &request(FileAction::Stage, ids, false),
    )
    .await
    .unwrap();
    let (_, staged) = read_status(&f.runner, &repo.id, &repo.worktree)
        .await
        .unwrap();
    assert_eq!(staged.files.len(), 2);
    let ids = paths.iter().map(|path| id(&staged, path)).collect();
    change_files(
        &f.runner,
        &registry,
        &repo,
        &request(FileAction::Unstage, ids, false),
    )
    .await
    .unwrap();
    assert!(f.ok(&f.root, ["ls-files", "-z"]).is_empty());
    let (worktree, _) = read_status(&f.runner, &repo.id, &repo.worktree)
        .await
        .unwrap();
    let file_id = id(&worktree, "-option.txt");
    assert_eq!(
        locate_file(&f.runner, &repo, &file_id, true).await.unwrap(),
        repo.worktree.join("-option.txt")
    );
    assert_eq!(
        change_files(
            &f.runner,
            &registry,
            &repo,
            &request(FileAction::Discard, vec![file_id.clone()], false)
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::PathUnsupported
    );
    change_files(
        &f.runner,
        &registry,
        &repo,
        &request(FileAction::Discard, vec![file_id], true),
    )
    .await
    .unwrap();
    assert!(!f.root.join("-option.txt").exists());
    assert!(f.root.join("keep.txt").exists());
    assert!(f.root.join("词 空格.txt").exists());
}

#[tokio::test]
async fn discard_preserves_index_and_unstage_preserves_renamed_worktree() {
    let f = Fixture::new().await;
    f.init(&f.root);
    for path in ["change.txt", "old.txt", "deleted.txt"] {
        fs::write(f.root.join(path), format!("initial {path}\n")).unwrap();
    }
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "base"]);
    fs::write(f.root.join("change.txt"), "index\n").unwrap();
    f.ok(&f.root, ["add", "change.txt"]);
    fs::write(f.root.join("change.txt"), "worktree\n").unwrap();
    f.ok(&f.root, ["mv", "old.txt", "new.txt"]);
    fs::remove_file(f.root.join("deleted.txt")).unwrap();
    let registry = RepoRegistry::default();
    let snapshot = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&snapshot.repo_id).unwrap();
    let (worktree, staged) = read_status(&f.runner, &repo.id, &repo.worktree)
        .await
        .unwrap();
    let request = |action, file_id| ChangeFiles {
        repo_id: repo.id.clone(),
        generation: snapshot.generation,
        action,
        file_ids: vec![file_id],
        confirmed: true,
    };
    change_files(
        &f.runner,
        &registry,
        &repo,
        &request(FileAction::Discard, id(&worktree, "change.txt")),
    )
    .await
    .unwrap();
    assert_eq!(fs::read(f.root.join("change.txt")).unwrap(), b"index\n");
    assert_eq!(f.ok(&f.root, ["show", ":change.txt"]), b"index\n");
    change_files(
        &f.runner,
        &registry,
        &repo,
        &request(FileAction::Unstage, id(&staged, "new.txt")),
    )
    .await
    .unwrap();
    assert_eq!(f.ok(&f.root, ["show", ":old.txt"]), b"initial old.txt\n");
    assert!(!f.root.join("old.txt").exists());
    assert!(f.root.join("new.txt").exists());
    change_files(
        &f.runner,
        &registry,
        &repo,
        &request(FileAction::Stage, id(&worktree, "deleted.txt")),
    )
    .await
    .unwrap();
    assert_eq!(
        f.ok(
            &f.root,
            ["diff", "--cached", "--name-status", "--", "deleted.txt"]
        ),
        b"D\tdeleted.txt\n"
    );
    registry
        .invalidate(&repo.id, vec![RepoDomain::Status])
        .unwrap();
    assert_eq!(
        change_files(
            &f.runner,
            &registry,
            &repo,
            &request(FileAction::Unstage, id(&staged, "change.txt"))
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::SnapshotExpired
    );
}
