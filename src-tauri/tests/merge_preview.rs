mod common;
use common::Fixture;
use git_jun::{
    domain::dto::{BranchComparisonRequest, ComparisonMode, ErrorCode},
    infra::{
        compare::compare_branches,
        preview::{preview, PreviewStorage},
        repository::RepoRegistry,
    },
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn files(path: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, dir: &Path, result: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                visit(root, &path, result);
            } else {
                result.insert(
                    path.strip_prefix(root).unwrap().into(),
                    fs::read(path).unwrap(),
                );
            }
        }
    }
    let mut result = BTreeMap::new();
    visit(path, path, &mut result);
    result
}

#[tokio::test]
async fn preview_clean_and_conflicting_trees_leave_user_repository_unchanged() {
    for format in ["sha1", "sha256"] {
        let f = Fixture::new().await;
        let cache = tempfile::tempdir().unwrap();
        let storage = PreviewStorage::open(cache.path()).unwrap();
        if format == "sha1" {
            f.init(&f.root);
        } else {
            f.ok(
                &f.root,
                ["init", "--initial-branch=main", "--object-format=sha256"],
            );
        }
        fs::write(f.root.join("冲突.txt"), "base\n").unwrap();
        f.ok(&f.root, ["add", "."]);
        f.ok(&f.root, ["commit", "-m", "base"]);
        f.ok(&f.root, ["branch", "peer"]);
        fs::write(f.root.join("冲突.txt"), "main\n").unwrap();
        f.ok(&f.root, ["commit", "-am", "main"]);
        f.ok(&f.root, ["switch", "peer"]);
        fs::write(f.root.join("peer.txt"), "peer\n").unwrap();
        f.ok(&f.root, ["add", "."]);
        f.ok(&f.root, ["commit", "-m", "peer"]);
        let registry = RepoRegistry::default();
        let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
        let repo = registry.get(&opened.repo_id).unwrap();
        let request = BranchComparisonRequest {
            repo_id: repo.id.clone(),
            base: "refs/heads/main".into(),
            compare: "refs/heads/peer".into(),
            mode: ComparisonMode::MergeBase,
        };
        let cmp = compare_branches(&f.runner, &repo, &request).await.unwrap();
        let before = files(&f.root);
        let clean = preview(
            &storage,
            &f.runner,
            &repo,
            &request,
            &cmp.base_oid,
            &cmp.compare_oid,
        )
        .await
        .unwrap();
        assert!(clean.conflict_paths.is_empty() && clean.limitation.is_none());
        assert_eq!(
            (clean.changed_files, clean.additions, clean.deletions),
            (Some(1), Some(1), Some(0))
        );
        assert_eq!(clean.changed_paths, ["peer.txt"]);
        assert_eq!(files(&f.root), before);
        fs::write(f.root.join("冲突.txt"), "other\n").unwrap();
        f.ok(&f.root, ["commit", "-am", "conflict"]);
        assert_eq!(
            preview(
                &storage,
                &f.runner,
                &repo,
                &request,
                &cmp.base_oid,
                &cmp.compare_oid
            )
            .await
            .unwrap_err()
            .code,
            ErrorCode::SnapshotExpired
        );
        let cmp = compare_branches(&f.runner, &repo, &request).await.unwrap();
        let before = files(&f.root);
        let conflict = preview(
            &storage,
            &f.runner,
            &repo,
            &request,
            &cmp.base_oid,
            &cmp.compare_oid,
        )
        .await
        .unwrap();
        assert_eq!(conflict.conflict_paths, ["冲突.txt"]);
        assert_eq!(conflict.changed_files, None);
        assert_eq!(files(&f.root), before);
        f.ok(&f.root, ["config", "merge.example.driver", "never-run"]);
        let unsupported = preview(
            &storage,
            &f.runner,
            &repo,
            &request,
            &cmp.base_oid,
            &cmp.compare_oid,
        )
        .await
        .unwrap();
        assert!(unsupported.limitation.is_some());
        assert_eq!(unsupported.changed_files, None);
        assert_eq!(
            files(cache.path()).keys().collect::<Vec<_>>(),
            [&PathBuf::from("git-merge-preview-v1/owner.lock")]
        );
    }
}

#[test]
fn restart_cleans_only_unlocked_managed_preview_directories() {
    let cache = tempfile::tempdir().unwrap();
    let launch = || PreviewStorage::open(cache.path()).unwrap();
    let _first = launch();
    let root = cache.path().join("git-merge-preview-v1");
    let abandoned = root.join("gitjun-preview-Ab12cd");
    let unrelated = root.join("gitjun-preview-unrelated");
    fs::create_dir(&abandoned).unwrap();
    fs::create_dir(&unrelated).unwrap();
    fs::write(abandoned.join("objects"), "left behind").unwrap();
    let outside = cache.path().join("outside");
    fs::create_dir(&outside).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("gitjun-preview-Li12nk")).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(root.join("owner.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert_eq!(
        launch().clean_abandoned().unwrap_err().code,
        ErrorCode::Busy
    );
    assert!(abandoned.is_dir());
    drop(lock);
    launch().clean_abandoned().unwrap();
    assert!(!abandoned.exists());
    assert!(unrelated.is_dir());
    assert!(outside.is_dir());
    #[cfg(unix)]
    assert!(fs::symlink_metadata(root.join("gitjun-preview-Li12nk"))
        .unwrap()
        .is_symlink());
}
