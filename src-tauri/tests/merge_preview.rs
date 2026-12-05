mod common;
use common::Fixture;
use git_jun::{
    domain::dto::{BranchComparisonRequest, ComparisonMode, ErrorCode},
    infra::{compare::compare_branches, preview::preview, repository::RepoRegistry},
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
        let clean = preview(&f.runner, &repo, &request, &cmp.base_oid, &cmp.compare_oid)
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
            preview(&f.runner, &repo, &request, &cmp.base_oid, &cmp.compare_oid)
                .await
                .unwrap_err()
                .code,
            ErrorCode::SnapshotExpired
        );
        let cmp = compare_branches(&f.runner, &repo, &request).await.unwrap();
        let before = files(&f.root);
        let conflict = preview(&f.runner, &repo, &request, &cmp.base_oid, &cmp.compare_oid)
            .await
            .unwrap();
        assert_eq!(conflict.conflict_paths, ["冲突.txt"]);
        assert_eq!(conflict.changed_files, None);
        assert_eq!(files(&f.root), before);
        f.ok(&f.root, ["config", "merge.example.driver", "never-run"]);
        let unsupported = preview(&f.runner, &repo, &request, &cmp.base_oid, &cmp.compare_oid)
            .await
            .unwrap();
        assert!(unsupported.limitation.is_some());
        assert_eq!(unsupported.changed_files, None);
    }
}
