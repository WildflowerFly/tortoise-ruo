mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{ErrorCode, GitSettings, HeadState},
    infra::{git::GitRunner, preferences::Preferences, repository::RepoRegistry},
};
use std::{ffi::OsStr, fs};

#[tokio::test]
async fn settings_survive_restart_and_invalid_edits_keep_the_last_valid_values() {
    let f = Fixture::new().await;
    let json = f.root.join("app-data/preferences.json");
    let settings = GitSettings {
        git_path: Some(f.runner.executable().to_str().unwrap().to_owned()),
        initial_branch: "初始/main".to_owned(),
    };
    let store = Preferences::load(json.clone()).unwrap();
    store.update(settings.clone()).await.unwrap();
    let before = fs::read(&json).unwrap();
    let invalid = GitSettings {
        git_path: Some("relative/git".to_owned()),
        ..settings.clone()
    };
    assert!(matches!(
        store.update(invalid).await.unwrap_err().code,
        ErrorCode::GitPathInvalid
    ));
    assert!(matches!(
        store
            .update(GitSettings {
                initial_branch: "bad..branch".into(),
                ..settings.clone()
            })
            .await
            .unwrap_err()
            .code,
        ErrorCode::BranchNameInvalid
    ));
    assert_eq!(fs::read(&json).unwrap(), before);
    assert_eq!(
        Preferences::load(json.clone())
            .unwrap()
            .settings()
            .await
            .initial_branch,
        settings.initial_branch
    );

    fs::write(&json, b"not json").unwrap();
    let recovered = Preferences::load(json.clone()).unwrap();
    assert_eq!(recovered.settings().await.initial_branch, "main");
    let backups: Vec<_> = fs::read_dir(json.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read(&backups[0]).unwrap(), b"not json");
}

#[tokio::test]
async fn initialization_is_empty_only_and_recent_removal_keeps_repository_on_disk() {
    let f = Fixture::new().await;
    let root = f.root.join("新 档案 & name");
    fs::create_dir(&root).unwrap();
    let git = GitRunner::discover(Some(f.runner.executable()))
        .await
        .unwrap();
    let registry = RepoRegistry::default();
    assert!(matches!(
        registry.open(&git, &root, false).await.unwrap_err().code,
        ErrorCode::TrustRequired
    ));
    assert!(matches!(
        registry.open(&git, &root, true).await.unwrap_err().code,
        ErrorCode::RepositoryInvalid
    ));
    fs::write(root.join("keep.txt"), b"keep").unwrap();
    assert!(matches!(
        git.initialize(&root, "main").await.unwrap_err().code,
        ErrorCode::DirectoryNotEmpty
    ));
    assert!(!root.join(".git").exists());
    assert_eq!(fs::read(root.join("keep.txt")).unwrap(), b"keep");
    fs::remove_file(root.join("keep.txt")).unwrap();
    git.initialize(&root, "初始/main").await.unwrap();
    let snapshot = registry.open(&git, &root, true).await.unwrap();
    assert!(
        matches!(snapshot.head, HeadState::Unborn { reference } if reference == "refs/heads/初始/main")
    );
    let nested = root.join("nested");
    fs::create_dir(&nested).unwrap();
    assert!(matches!(
        git.initialize(&nested, "main").await.unwrap_err().code,
        ErrorCode::DirectoryNotEmpty
    ));
    assert!(!nested.join(".git").exists());

    let json = f.root.join("preferences.json");
    let store = Preferences::load(json.clone()).unwrap();
    store.remember(snapshot.worktree.clone()).await.unwrap();
    store.remember(snapshot.worktree.clone()).await.unwrap();
    assert_eq!(
        Preferences::load(json.clone())
            .unwrap()
            .recent()
            .await
            .len(),
        1
    );
    store.remove(&snapshot.worktree).await.unwrap();
    assert!(Preferences::load(json).unwrap().recent().await.is_empty());
    registry.close(&snapshot.repo_id).unwrap();
    assert!(root.join(".git/HEAD").is_file());
}

#[tokio::test]
async fn switching_between_ordinary_and_linked_worktrees_keeps_distinct_identity() {
    let f = Fixture::new().await;
    f.init(&f.root);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "initial"]);
    let child = f.root.join("linked 工作树");
    f.ok(
        &f.root,
        [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-b"),
            OsStr::new("linked"),
            child.as_os_str(),
        ],
    );
    let registry = RepoRegistry::default();
    let root = registry.open(&f.runner, &f.root, true).await.unwrap();
    let linked = registry.open(&f.runner, &child, true).await.unwrap();
    assert_ne!(root.repo_id, linked.repo_id);
    assert_ne!(root.git_dir, linked.git_dir);
    assert_eq!(root.common_dir, linked.common_dir);
    registry.close(&root.repo_id).unwrap();
    assert_eq!(
        registry
            .snapshot(&f.runner, &linked.repo_id)
            .await
            .unwrap()
            .repo_id,
        linked.repo_id
    );
}
