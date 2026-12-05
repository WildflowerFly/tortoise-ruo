mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{BranchEdit, BranchWrite, ErrorCode, HeadState},
    infra::{branches, repository::RepoRegistry},
};

#[tokio::test]
async fn creates_switches_and_only_deletes_merged_unoccupied_branches() {
    let f = Fixture::new().await;
    f.init(&f.root);
    let file = f.root.join("file.txt");
    std::fs::write(&file, "root\n").unwrap();
    f.ok(&f.root, ["add", "file.txt"]);
    f.ok(&f.root, ["commit", "-m", "root"]);
    let head = || {
        String::from_utf8(f.ok(&f.root, ["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned()
    };
    let root = head();
    std::fs::write(&file, "second\n").unwrap();
    f.ok(&f.root, ["commit", "-am", "second"]);
    let second = head();
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let mut request = BranchWrite {
        repo_id: repo.id.clone(),
        name: "旧版本/修订".into(),
        expected_head: opened.head,
        generation: opened.generation,
        edit: BranchEdit::Create {
            start: root.clone(),
        },
    };
    branches::edit(&f.runner, &registry, &repo, &request)
        .await
        .unwrap();
    assert_eq!(head(), second);
    request.name = "from-head".into();
    request.edit = BranchEdit::Create {
        start: second.clone(),
    };
    branches::edit(&f.runner, &registry, &repo, &request)
        .await
        .unwrap();
    request.edit = BranchEdit::Delete { oid: root.clone() };
    assert_eq!(
        branches::edit(&f.runner, &registry, &repo, &request)
            .await
            .unwrap_err()
            .code,
        ErrorCode::SnapshotExpired
    );
    request.edit = BranchEdit::Delete { oid: second };
    branches::edit(&f.runner, &registry, &repo, &request)
        .await
        .unwrap();

    request.name = "旧版本/修订".into();
    request.edit = BranchEdit::Switch { oid: root.clone() };
    std::fs::write(&file, "dirty\n").unwrap();
    assert_eq!(
        branches::edit(&f.runner, &registry, &repo, &request)
            .await
            .unwrap_err()
            .code,
        ErrorCode::WorktreeDirty
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "dirty\n");
    std::fs::write(&file, "second\n").unwrap();
    let linked = tempfile::tempdir().unwrap();
    let path = linked.path().join("Worktree 空格");
    f.ok(
        &f.root,
        ["worktree", "add", path.to_str().unwrap(), &request.name],
    );
    for edit in [
        BranchEdit::Switch { oid: root.clone() },
        BranchEdit::Delete { oid: root.clone() },
    ] {
        request.edit = edit;
        assert_eq!(
            branches::edit(&f.runner, &registry, &repo, &request)
                .await
                .unwrap_err()
                .code,
            ErrorCode::BranchInUse
        );
    }
    f.ok(&f.root, ["worktree", "remove", path.to_str().unwrap()]);
    f.ok(&f.root, ["branch", "--set-upstream-to=main", &request.name]);
    let listed = branches::list(&f.runner, &repo).await.unwrap();
    assert_eq!(
        listed
            .iter()
            .find(|branch| branch.name == request.name)
            .unwrap()
            .upstream
            .as_deref(),
        Some("refs/heads/main")
    );
    request.edit = BranchEdit::Switch { oid: root.clone() };
    branches::edit(&f.runner, &registry, &repo, &request)
        .await
        .unwrap();
    let new_head = registry.snapshot(&f.runner, &repo.id).await.unwrap().head;
    assert_eq!(
        new_head,
        HeadState::Branch {
            reference: format!("refs/heads/{}", request.name),
            oid: root.clone()
        }
    );
    request.expected_head = new_head;
    request.edit = BranchEdit::Delete { oid: root };
    assert_eq!(
        branches::edit(&f.runner, &registry, &repo, &request)
            .await
            .unwrap_err()
            .code,
        ErrorCode::BranchInUse
    );
    request.name = "main".into();
    request.edit = BranchEdit::Delete {
        oid: branches::list(&f.runner, &repo)
            .await
            .unwrap()
            .into_iter()
            .find(|branch| branch.name == "main")
            .unwrap()
            .oid,
    };
    assert_eq!(
        branches::edit(&f.runner, &registry, &repo, &request)
            .await
            .unwrap_err()
            .code,
        ErrorCode::BranchUnmerged
    );
}
