mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{CommitChanges, ErrorCode},
    infra::{commit::commit_changes, repository::RepoRegistry},
};
use std::fs;

#[tokio::test]
async fn commits_only_index_and_amends_without_requiring_more_staged_changes() {
    let f = Fixture::new().await;
    f.init(&f.root);
    f.ok(&f.root, ["config", "user.useConfigOnly", "true"]);
    // Explicitly empty local identity prevents inheriting a developer's global identity.
    f.ok(&f.root, ["config", "user.name", ""]);
    f.ok(&f.root, ["config", "user.email", ""]);
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let mut request = CommitChanges {
        repo_id: repo.id.clone(),
        generation: opened.generation,
        summary: " ".into(),
        body: "第一行\n第二行\n\n最后一行".into(),
        confirmed: false,
    };
    assert_eq!(
        commit_changes(&f.runner, &registry, &repo, &request, false)
            .await
            .unwrap_err()
            .code,
        ErrorCode::CommitMessageInvalid
    );
    request.summary = "提交摘要".into();
    assert_eq!(
        commit_changes(&f.runner, &registry, &repo, &request, false)
            .await
            .unwrap_err()
            .code,
        ErrorCode::NothingStaged
    );
    fs::write(f.root.join("file.txt"), "staged\n").unwrap();
    f.ok(&f.root, ["add", "--", "file.txt"]);
    fs::write(f.root.join("file.txt"), "unstaged\n").unwrap();
    assert_eq!(
        commit_changes(&f.runner, &registry, &repo, &request, false)
            .await
            .unwrap_err()
            .code,
        ErrorCode::CommitIdentityMissing
    );
    f.ok(&f.root, ["config", "user.name", "Test User"]);
    f.ok(&f.root, ["config", "user.email", "author@example.invalid"]);
    f.ok(&f.root, ["config", "commit.gpgsign", "false"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.ok(&f.root, ["config", "core.hooksPath", ".git/hooks"]);
        let dir = repo.git_dir.join("hooks");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pre-commit");
        fs::write(&path, "#!/bin/sh\necho sensitive-diagnostic >&2\nexit 1\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let error = commit_changes(&f.runner, &registry, &repo, &request, false)
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::GitFailed);
        assert!(!serde_json::to_string(&error)
            .unwrap()
            .contains("sensitive-diagnostic"));
        assert!(f.runner.head_oid(&f.root).await.unwrap().is_none());
        fs::remove_file(path).unwrap();
    }
    let result = commit_changes(&f.runner, &registry, &repo, &request, false)
        .await
        .unwrap();
    assert_eq!(f.ok(&f.root, ["show", "HEAD:file.txt"]), b"staged\n");
    assert_eq!(fs::read(f.root.join("file.txt")).unwrap(), b"unstaged\n");
    assert_eq!(
        String::from_utf8_lossy(&f.ok(&f.root, ["log", "-1", "--format=%B"])).trim_end(),
        format!("{}\n\n{}", request.summary, request.body)
    );
    assert_eq!(
        commit_changes(&f.runner, &registry, &repo, &request, true)
            .await
            .unwrap_err()
            .code,
        ErrorCode::CommitUnconfirmed
    );
    request.summary = "修订后的摘要".into();
    request.confirmed = true;
    let amended = commit_changes(&f.runner, &registry, &repo, &request, true)
        .await
        .unwrap();
    assert_ne!(amended.oid, result.oid);
    assert_eq!(f.ok(&f.root, ["rev-list", "--count", "HEAD"]), b"1\n");
    assert_eq!(f.ok(&f.root, ["show", "HEAD:file.txt"]), b"staged\n");
}
