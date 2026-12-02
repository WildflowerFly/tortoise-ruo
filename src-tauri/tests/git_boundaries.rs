mod common;

use common::Fixture;
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

fn contents(path: &Path, exclude_git: bool) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, at: &Path, skip_git: bool, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(at).unwrap() {
            let entry = entry.unwrap();
            if skip_git && entry.file_name() == ".git" {
                continue;
            }
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(root, &path, false, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(path, path, exclude_git, &mut files);
    files
}

#[derive(Debug, PartialEq, Eq)]
struct SourceState {
    worktree: BTreeMap<PathBuf, Vec<u8>>,
    index: Vec<u8>,
    refs: Vec<u8>,
    head: Vec<u8>,
    reflogs: BTreeMap<PathBuf, Vec<u8>>,
    objects: BTreeMap<PathBuf, Vec<u8>>,
}
fn snapshot(f: &Fixture, repo: &Path) -> SourceState {
    let git = repo.join(".git");
    SourceState {
        worktree: contents(repo, true),
        index: fs::read(git.join("index")).unwrap(),
        refs: f.ok(repo, ["show-ref", "--head"]),
        head: fs::read(git.join("HEAD")).unwrap(),
        reflogs: contents(&git.join("logs"), false),
        objects: contents(&git.join("objects"), false),
    }
}
fn oid(f: &Fixture, repo: &Path, name: &str) -> String {
    String::from_utf8(f.ok(repo, ["rev-parse", "--verify", name]))
        .unwrap()
        .trim()
        .to_owned()
}
fn commit(f: &Fixture, repo: &Path, name: &str, text: &str) -> String {
    fs::write(repo.join(name), text).unwrap();
    f.ok(repo, ["add", "--", name]);
    f.ok(repo, ["commit", "-m", text]);
    oid(f, repo, "HEAD")
}
fn directory(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir(&dir).unwrap();
    dir
}

#[tokio::test]
async fn merge_tree_keeps_both_object_formats_and_user_state_isolated() {
    let f = Fixture::new().await;
    for format in ["sha1", "sha256"] {
        let repo = directory(&f.root, format);
        f.ok(
            &repo,
            ["init", "-b", "main", &format!("--object-format={format}")],
        );
        commit(&f, &repo, "shared.txt", "base\n");
        f.ok(&repo, ["branch", "clean"]);
        f.ok(&repo, ["branch", "collision"]);
        let ours = commit(&f, &repo, "shared.txt", "target\n");
        f.ok(&repo, ["switch", "clean"]);
        let clean = commit(&f, &repo, "new.txt", "new file\n");
        f.ok(&repo, ["switch", "collision"]);
        let collision = commit(&f, &repo, "shared.txt", "source\n");
        f.ok(&repo, ["switch", "main"]);
        fs::write(repo.join("staged.txt"), "staged").unwrap();
        f.ok(&repo, ["add", "--", "staged.txt"]);
        fs::write(repo.join("shared.txt"), "dirty").unwrap();
        fs::write(repo.join("untracked.txt"), "untracked").unwrap();
        let before = snapshot(&f, &repo);

        for (theirs, exit) in [(&clean, 0), (&collision, 1)] {
            let private = tempfile::tempdir_in(&f.root).unwrap();
            f.ok(
                private.path(),
                ["init", "--bare", &format!("--object-format={format}")],
            );
            let source_objects = repo.join(".git/objects");
            let alternate = source_objects.to_str().expect("fixture has UTF-8 path");
            #[cfg(windows)]
            let alternate = alternate.replace('\\', "/");
            fs::write(
                private.path().join("objects/info/alternates"),
                format!("{alternate}\n"),
            )
            .unwrap();
            let result = f.git(
                private.path(),
                [
                    "merge-tree",
                    "--write-tree",
                    "--messages",
                    "-z",
                    &ours,
                    theirs,
                ],
            );
            assert_eq!(
                result.status.code(),
                Some(exit),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let mut fields = result.stdout.split(|byte| *byte == 0);
            let tree = std::str::from_utf8(fields.next().unwrap()).unwrap();
            assert_eq!(tree.len(), if format == "sha1" { 40 } else { 64 });
            assert_eq!(f.ok(private.path(), ["cat-file", "-t", tree]), b"tree\n");
            assert!(private
                .path()
                .join("objects")
                .join(&tree[..2])
                .join(&tree[2..])
                .is_file());
            assert!(!f.git(&repo, ["cat-file", "-e", tree]).status.success());
            if exit == 1 {
                let records: Vec<_> = fields.collect();
                assert!(records
                    .iter()
                    .any(|record| record.starts_with(b"100644 ")
                        && record.ends_with(b"\tshared.txt")));
            }
            assert_eq!(before, snapshot(&f, &repo));
            let temp_path = private.path().to_owned();
            drop(private);
            assert!(!temp_path.exists());
        }
    }
}

#[tokio::test]
async fn explicit_remote_endpoints_do_not_follow_default_refspec_or_upstream() {
    let f = Fixture::new().await;
    let upstream = directory(&f.root, "远程 bare.git");
    let author = directory(&f.root, "author");
    let client = directory(&f.root, "client");
    f.ok(&upstream, ["init", "--bare", "-b", "main"]);
    f.init(&author);
    let base = commit(&f, &author, "base.txt", "base");
    f.ok(
        &author,
        [
            OsStr::new("remote"),
            OsStr::new("add"),
            OsStr::new("origin"),
            upstream.as_os_str(),
        ],
    );
    f.ok(&author, ["push", "origin", "HEAD:refs/heads/main"]);
    f.ok(&author, ["switch", "-c", "release"]);
    let release = commit(&f, &author, "release.txt", "release");
    f.ok(&author, ["tag", "fixture-release"]);
    f.ok(
        &author,
        [
            "push",
            "origin",
            "HEAD:refs/heads/release",
            "refs/tags/fixture-release:refs/tags/fixture-release",
        ],
    );
    f.ok(&author, ["switch", "-c", "ignored", &base]);
    commit(&f, &author, "ignored.txt", "ignored");
    f.ok(&author, ["push", "origin", "HEAD:refs/heads/ignored"]);

    f.init(&client);
    f.ok(
        &client,
        [
            OsStr::new("remote"),
            OsStr::new("add"),
            OsStr::new("origin"),
            upstream.as_os_str(),
        ],
    );
    f.ok(
        &client,
        [
            "fetch",
            "--no-tags",
            "origin",
            "refs/heads/main:refs/remotes/origin/main",
        ],
    );
    f.ok(&client, ["switch", "--track", "-c", "main", "origin/main"]);
    let before = snapshot(&f, &client);
    f.ok(
        &client,
        [
            "fetch",
            "--no-tags",
            "origin",
            "+refs/heads/release:refs/remotes/origin/release",
        ],
    );
    let after = snapshot(&f, &client);
    assert_eq!(before.worktree, after.worktree);
    assert_eq!(before.index, after.index);
    assert_eq!(before.head, after.head);
    assert_eq!(oid(&f, &client, "refs/heads/main"), base);
    assert_eq!(oid(&f, &client, "refs/remotes/origin/release"), release);
    assert!(!f
        .git(
            &client,
            ["show-ref", "--verify", "refs/remotes/origin/ignored"]
        )
        .status
        .success());

    assert!(!f
        .git(
            &client,
            ["show-ref", "--verify", "refs/tags/fixture-release"]
        )
        .status
        .success());

    let linked = f.root.join("linked 工作树");
    f.ok(
        &client,
        [
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("-b"),
            OsStr::new("integration"),
            linked.as_os_str(),
            OsStr::new("origin/main"),
        ],
    );
    assert!(!f.git(&client, ["switch", "integration"]).status.success());
    let original = snapshot(&f, &client);
    // Pull operates in the selected linked worktree; the source is not its configured origin/main.
    f.ok(
        &linked,
        [
            "pull",
            "--no-rebase",
            "--ff-only",
            "--no-tags",
            "origin",
            "refs/heads/release",
        ],
    );
    assert_eq!(oid(&f, &linked, "HEAD"), release);
    assert_eq!(oid(&f, &linked, "@{upstream}"), base);
    assert!(linked.join("release.txt").is_file());
    assert_eq!(oid(&f, &client, "HEAD"), base);
    let still = snapshot(&f, &client);
    assert_eq!(original.index, still.index);
    assert_eq!(original.worktree, still.worktree);
    assert_eq!(original.head, still.head);
    assert_eq!(oid(&f, &client, "refs/heads/integration"), release);

    // Advance the destination after confirmation; a configured tracking ref cannot replace the lease.
    f.ok(&author, ["switch", "release"]);
    let advanced = commit(&f, &author, "advance.txt", "advanced");
    f.ok(&author, ["push", "origin", "HEAD:refs/heads/release"]);
    let push = "refs/heads/main:refs/heads/release";
    assert!(!f.git(&client, ["push", "origin", push]).status.success());
    assert!(!f
        .git(
            &client,
            [
                "push",
                &format!("--force-with-lease=refs/heads/release:{release}"),
                "origin",
                push
            ]
        )
        .status
        .success());
    assert_eq!(oid(&f, &upstream, "refs/heads/release"), advanced);
    f.ok(
        &client,
        [
            "push",
            &format!("--force-with-lease=refs/heads/release:{advanced}"),
            "origin",
            push,
        ],
    );
    assert_eq!(oid(&f, &upstream, "refs/heads/release"), base);
    assert_eq!(oid(&f, &upstream, "refs/heads/main"), base);
}
