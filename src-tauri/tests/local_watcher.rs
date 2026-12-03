#![cfg(feature = "desktop")]
mod common;

use common::Fixture;
use git_jun::infra::{
    repository::RepoRegistry,
    watcher::{next_change, watch_changes},
};
use std::{ffi::OsStr, fs, time::Duration};
use tokio::time::timeout;

#[tokio::test]
async fn coalesces_worktree_changes_and_watches_linked_head_index_and_shared_refs() {
    let f = Fixture::new().await;
    let base = f.root.join("base");
    fs::create_dir(&base).unwrap();
    f.init(&base);
    f.ok(&base, ["commit", "--allow-empty", "-m", "root"]);
    let linked = f.root.join("linked");
    f.ok(
        &base,
        [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-b"),
            OsStr::new("side"),
            linked.as_os_str(),
        ],
    );
    let registry = RepoRegistry::default();
    let id = registry
        .open(&f.runner, &linked, true)
        .await
        .unwrap()
        .repo_id;
    let (_watcher, mut events) = watch_changes(registry.get(&id).unwrap()).unwrap();
    for n in 0..12 {
        fs::write(linked.join("changes.txt"), n.to_string()).unwrap();
    }
    assert!(timeout(Duration::from_secs(5), next_change(&mut events))
        .await
        .unwrap());
    assert!(
        timeout(Duration::from_millis(300), next_change(&mut events))
            .await
            .is_err()
    );
    f.ok(&linked, ["add", "changes.txt"]);
    assert!(timeout(Duration::from_secs(5), next_change(&mut events))
        .await
        .unwrap());
    f.ok(
        &base,
        ["commit", "--allow-empty", "-m", "external ref update"],
    );
    assert!(timeout(Duration::from_secs(5), next_change(&mut events))
        .await
        .unwrap());
    f.ok(&linked, ["switch", "--detach"]);
    assert!(timeout(Duration::from_secs(5), next_change(&mut events))
        .await
        .unwrap());
}
