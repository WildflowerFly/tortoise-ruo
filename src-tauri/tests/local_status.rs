mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{FileCategory, RepoId},
    infra::status::read_status,
};
use std::fs;

#[tokio::test]
async fn counts_two_areas_and_reads_nul_rename_paths_without_losing_spaces() {
    let f = Fixture::new().await;
    f.init(&f.root);
    fs::write(f.root.join("old 名.txt"), b"rename me\n").unwrap();
    fs::write(f.root.join("both.txt"), b"original\n").unwrap();
    fs::write(f.root.join("deleted.txt"), b"deleted\n").unwrap();
    fs::write(f.root.join("binary.dat"), b"\0original\n").unwrap();
    f.ok(&f.root, ["add", "."]);
    f.ok(&f.root, ["commit", "-m", "initial"]);
    f.ok(&f.root, ["mv", "old 名.txt", "new 名.txt"]);
    fs::write(f.root.join("both.txt"), b"original\nstaged\n").unwrap();
    fs::write(f.root.join("added.txt"), b"new\n").unwrap();
    f.ok(&f.root, ["add", "both.txt", "added.txt"]);
    fs::write(f.root.join("both.txt"), b"original\nstaged\nworktree\n").unwrap();
    fs::write(f.root.join("binary.dat"), b"\0edited\n").unwrap();
    fs::write(f.root.join("untracked.txt"), b"untracked\r\nlast line").unwrap();
    fs::remove_file(f.root.join("deleted.txt")).unwrap();

    let (work, index) = read_status(&f.runner, &RepoId("fixture".into()), &f.root)
        .await
        .unwrap();
    assert_eq!(
        (
            work.files.len(),
            work.additions,
            work.deletions,
            work.unknown_count
        ),
        (4, 3, 1, 1)
    );
    assert_eq!(
        (
            index.files.len(),
            index.additions,
            index.deletions,
            index.unknown_count
        ),
        (3, 2, 0, 0)
    );
    let at_work = work
        .files
        .iter()
        .find(|f| f.display_path == "both.txt")
        .unwrap();
    let at_index = index
        .files
        .iter()
        .find(|f| f.display_path == "both.txt")
        .unwrap();
    assert_ne!(at_work.file_id, at_index.file_id);
    assert_eq!(
        (
            &*at_work.index_status,
            &*at_work.worktree_status,
            at_work.additions
        ),
        ("M", "M", Some(1))
    );
    assert!(work.files.iter().any(|f| f.worktree_status == "D"));
    assert!(work
        .files
        .iter()
        .any(|f| f.worktree_status == "?" && f.additions == Some(2)));
    assert!(work
        .files
        .iter()
        .any(|f| matches!(f.category, FileCategory::Binary)));
    assert!(index.files.iter().any(|f| f.index_status == "A"));
    let rename = index.files.iter().find(|f| f.index_status == "R").unwrap();
    assert_eq!(
        (&*rename.display_path, rename.old_path.as_deref()),
        ("new 名.txt", Some("old 名.txt"))
    );
}

#[tokio::test]
async fn refresh_reads_external_commits_and_reports_conflicts_without_line_counts() {
    let f = Fixture::new().await;
    f.init(&f.root);
    let id = RepoId("fixture".into());
    fs::write(f.root.join("conflict.txt"), b"base\n").unwrap();
    f.ok(&f.root, ["add", "."]);
    assert_eq!(
        read_status(&f.runner, &id, &f.root)
            .await
            .unwrap()
            .1
            .files
            .len(),
        1
    );
    f.ok(&f.root, ["commit", "-m", "base"]);
    assert!(read_status(&f.runner, &id, &f.root)
        .await
        .unwrap()
        .1
        .files
        .is_empty());
    f.ok(&f.root, ["switch", "-c", "side"]);
    fs::write(f.root.join("conflict.txt"), b"side\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "side"]);
    f.ok(&f.root, ["switch", "main"]);
    fs::write(f.root.join("conflict.txt"), b"main\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "main"]);
    assert!(!f.git(&f.root, ["merge", "side"]).status.success());
    let (work, index) = read_status(&f.runner, &id, &f.root).await.unwrap();
    assert_eq!(work.files[0].worktree_status, "U");
    assert_eq!(index.files[0].index_status, "U");
    assert_eq!((work.unknown_count, index.unknown_count), (1, 1));
}
