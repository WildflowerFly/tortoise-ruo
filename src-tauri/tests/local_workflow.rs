mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{BranchEdit, BranchWrite, CommitChanges, DiffRequest, HeadState, HunkChange},
    infra::{
        branches, commit::commit_changes, diff::local_diff, history, hunks::update_hunks,
        repository::RepoRegistry, status::read_status,
    },
};
use std::fs;

#[tokio::test]
async fn local_workflow_preserves_all_three_versions_in_main_and_linked_worktrees() {
    for linked in [false, true] {
        let f = Fixture::new().await;
        f.init(&f.root);
        for (key, value) in [
            ("user.name", "Workflow"),
            ("user.email", "fixture@example.invalid"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", "disabled-hooks"),
            ("core.autocrlf", "false"),
        ] {
            f.ok(&f.root, ["config", key, value]);
        }
        let file = "文件 changes.txt";
        let base: String = (0..48).map(|i| format!("line {i:02}\n")).collect();
        fs::write(f.root.join(file), &base).unwrap();
        f.ok(&f.root, ["add", "--", file]);
        f.ok(&f.root, ["commit", "-m", "base"]);
        let base_oid = String::from_utf8(f.ok(&f.root, ["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned();
        let linked_dir = tempfile::tempdir().unwrap();
        let working = if linked {
            let path = linked_dir.path().join("linked 工作树");
            f.ok(
                &f.root,
                ["worktree", "add", "-b", "linked", path.to_str().unwrap()],
            );
            path
        } else {
            f.root.clone()
        };
        let registry = RepoRegistry::default();
        let opened = registry.open(&f.runner, &working, true).await.unwrap();
        let repo = registry.get(&opened.repo_id).unwrap();
        let staged = base.replace("line 05", "index change");
        let unstaged = staged.replace("line 40", "worktree change");
        fs::write(working.join(file), &unstaged).unwrap();
        let diff = async |staged: bool| {
            let (worktree, index) = read_status(&f.runner, &repo.id, &repo.worktree)
                .await
                .unwrap();
            let file = if staged { index } else { worktree }
                .files
                .into_iter()
                .next()
                .unwrap();
            local_diff(
                &f.runner,
                &registry,
                &repo,
                DiffRequest {
                    repo_id: repo.id.clone(),
                    file_id: file.file_id,
                    source: file.source,
                    snapshot_id: String::new(),
                },
            )
            .await
            .unwrap()
        };
        let patch = diff(false).await;
        assert_eq!(patch.hunks.len(), 2);
        update_hunks(
            &f.runner,
            &registry,
            &repo,
            &HunkChange {
                request: patch.request,
                hunk_ids: vec![patch.hunks[0].hunk_id.clone()],
            },
        )
        .await
        .unwrap();
        assert_eq!(diff(true).await.hunks.len(), 1);
        assert_eq!(diff(false).await.hunks.len(), 1);
        assert_eq!(
            f.ok(&working, ["show", &format!("HEAD:{file}")]),
            base.as_bytes()
        );
        assert_eq!(
            f.ok(&working, ["show", &format!(":{file}")]),
            staged.as_bytes()
        );
        assert_eq!(fs::read_to_string(working.join(file)).unwrap(), unstaged);
        let mut request = CommitChanges {
            repo_id: repo.id.clone(),
            generation: opened.generation,
            summary: "commit from index".into(),
            body: "留下未暂存的修改".into(),
            confirmed: false,
        };
        let initial = commit_changes(&f.runner, &registry, &repo, &request, false)
            .await
            .unwrap();
        request.summary = "amended commit".into();
        request.confirmed = true;
        let amended = commit_changes(&f.runner, &registry, &repo, &request, true)
            .await
            .unwrap();
        assert_ne!(amended.oid, initial.oid);
        assert_eq!(
            f.ok(&working, ["show", &format!("HEAD:{file}")]),
            staged.as_bytes()
        );
        assert_eq!(fs::read_to_string(working.join(file)).unwrap(), unstaged);
        let page = history::history(&f.runner, &repo, None).await.unwrap();
        assert_eq!(
            page.rows
                .iter()
                .map(|row| row.oid.as_str())
                .collect::<Vec<_>>(),
            [amended.oid.as_str(), base_oid.as_str()]
        );
        if linked {
            assert_eq!(
                f.ok(&f.root, ["rev-parse", "HEAD"]),
                format!("{base_oid}\n").as_bytes()
            );
            assert_eq!(fs::read_to_string(f.root.join(file)).unwrap(), base);
        }
        let before = registry.snapshot(&f.runner, &repo.id).await.unwrap();
        let mut branch = BranchWrite {
            repo_id: repo.id.clone(),
            expected_head: before.head,
            generation: before.generation,
            name: "previous".into(),
            edit: BranchEdit::Create {
                start: base_oid.clone(),
            },
        };
        branches::edit(&f.runner, &registry, &repo, &branch)
            .await
            .unwrap();
        fs::write(working.join(file), &staged).unwrap();
        branch.edit = BranchEdit::Switch {
            oid: base_oid.clone(),
        };
        branches::edit(&f.runner, &registry, &repo, &branch)
            .await
            .unwrap();
        let after = registry.snapshot(&f.runner, &repo.id).await.unwrap();
        assert_eq!(
            after.head,
            HeadState::Branch {
                reference: "refs/heads/previous".into(),
                oid: base_oid
            }
        );
        assert_eq!(fs::read_to_string(working.join(file)).unwrap(), base);
        assert!(f.ok(&working, ["status", "--porcelain"]).is_empty());
    }
}
