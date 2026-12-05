mod common;

use common::Fixture;
use git_jun::{
    domain::dto::{ErrorCode, RemoteEdit, RemoteEditAction},
    infra::{preferences::Preferences, remotes, repository::RepoRegistry},
};

#[tokio::test]
async fn edits_only_config_and_binds_removal_to_preview() {
    let f = Fixture::new().await;
    f.init(&f.root);
    f.ok(&f.root, ["commit", "--allow-empty", "-m", "base"]);
    let registry = RepoRegistry::default();
    let opened = registry.open(&f.runner, &f.root, true).await.unwrap();
    let repo = registry.get(&opened.repo_id).unwrap();
    let preferences_path = repo.git_dir.join("gitjun-test-preferences.json");
    let prefs = Preferences::load(preferences_path.clone()).unwrap();
    let edit = |action| RemoteEdit {
        repo_id: repo.id.clone(),
        name: "origin".into(),
        action,
    };
    let add = |url: &str| edit(RemoteEditAction::Add { url: url.into() });
    for url in [
        "https://secret@example.invalid/repo",
        "https://a:b@example.invalid/repo",
        "https://example.invalid/repo?token=sensitive",
        "ext::test",
        "file:///tmp/repo",
    ] {
        assert_eq!(
            remotes::edit(&f.runner, &repo, &prefs, &add(url))
                .await
                .unwrap_err()
                .message_key,
            "remote.urlInvalid"
        );
    }
    remotes::edit(
        &f.runner,
        &repo,
        &prefs,
        &add("https://fetch.example.invalid/repo"),
    )
    .await
    .unwrap();
    remotes::edit(
        &f.runner,
        &repo,
        &prefs,
        &edit(RemoteEditAction::PushUrl {
            url: "git@push.example.invalid:repo.git".into(),
        }),
    )
    .await
    .unwrap();
    f.ok(&f.root, ["config", "branch.main.remote", "origin"]);
    f.ok(&f.root, ["config", "branch.main.merge", "refs/heads/main"]);
    let config_before = std::fs::read(repo.common_dir.join("config")).unwrap();
    remotes::edit(&f.runner, &repo, &prefs, &edit(RemoteEditAction::Default))
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(repo.common_dir.join("config")).unwrap(),
        config_before
    );
    let reloaded = Preferences::load(preferences_path).unwrap();
    let list = remotes::list(&f.runner, &repo, &reloaded).await.unwrap();
    assert!(list[0].default);
    assert_eq!(
        list[0].fetch_url.as_deref(),
        Some("https://fetch.example.invalid/…")
    );
    assert_eq!(
        list[0].push_url.as_deref(),
        Some("ssh://push.example.invalid/…")
    );
    assert!(list[0].last_contact_at.is_none());
    f.ok(
        &f.root,
        [
            "remote",
            "set-url",
            "origin",
            "https://my-user:my-password@host.example.invalid/sensitive-path?token=abc",
        ],
    );
    let json =
        serde_json::to_string(&remotes::list(&f.runner, &repo, &prefs).await.unwrap()).unwrap();
    assert!(json.contains("host.example.invalid"));
    for secret in ["my-user", "my-password", "sensitive-path", "token", "abc"] {
        assert!(!json.contains(secret));
    }
    let impact = remotes::removal_impact(&f.runner, &repo, "origin")
        .await
        .unwrap();
    assert_eq!(impact.branches, vec!["main"]);
    f.ok(&f.root, ["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert_eq!(
        remotes::edit(
            &f.runner,
            &repo,
            &prefs,
            &edit(RemoteEditAction::Remove { impact })
        )
        .await
        .unwrap_err()
        .code,
        ErrorCode::SnapshotExpired
    );
    let impact = remotes::removal_impact(&f.runner, &repo, "origin")
        .await
        .unwrap();
    assert_eq!(impact.tracking_refs, vec!["refs/remotes/origin/main"]);
    let head = f.ok(&f.root, ["rev-parse", "HEAD"]);
    remotes::edit(
        &f.runner,
        &repo,
        &prefs,
        &edit(RemoteEditAction::Remove { impact }),
    )
    .await
    .unwrap();
    assert_eq!(f.ok(&f.root, ["rev-parse", "HEAD"]), head);
    assert!(f.ok(&f.root, ["for-each-ref", "refs/remotes"]).is_empty());
    assert!(remotes::list(&f.runner, &repo, &prefs)
        .await
        .unwrap()
        .is_empty());
    assert!(prefs.default_remote(&repo.common_dir).await.is_none());
}
