mod common;

use common::Fixture;
use git_jun::infra::git::{GitError, GitRunner, RepoPath};
use std::{fs, path::Path};

#[tokio::test]
async fn reads_raw_nul_terminated_output_with_literal_argument_boundaries() {
    let fixture = Fixture::new().await;
    let cwd = &fixture.root;
    fixture.init(cwd);
    let names = if cfg!(windows) {
        ["--stage", "中文 & 空格.txt", "[abc].txt"]
    } else {
        ["--stage", "中文 & 空格.txt", ":(glob)*"]
    };
    for name in names {
        fs::write(cwd.join(name), name).unwrap();
    }
    fixture.ok(cwd, ["add", "--all"]);
    for name in names {
        let output = fixture
            .runner
            .index_entries(cwd, Path::new(name))
            .await
            .unwrap()
            .checked()
            .unwrap();
        assert!(output.stdout.ends_with(&[name.as_bytes(), b"\0"].concat()));
        assert_eq!(output.stdout.iter().filter(|byte| **byte == 0).count(), 1);
        assert!(output.stderr.is_empty());
    }
    assert!(matches!(
        fixture
            .runner
            .index_entries(cwd, Path::new("../逃逸.txt"))
            .await,
        Err(GitError::InvalidPath)
    ));
    assert_eq!(
        fixture
            .runner
            .repo_path(cwd, RepoPath::Worktree)
            .await
            .unwrap()
            .canonicalize()
            .unwrap(),
        cwd.canonicalize().unwrap()
    );
}

#[tokio::test]
async fn distinguishes_invalid_binary_and_git_exit_without_exposing_stderr() {
    let fixture = Fixture::new().await;
    assert!(matches!(
        GitRunner::discover(Some(Path::new("git"))).await,
        Err(GitError::InvalidExecutable)
    ));
    assert!(matches!(
        GitRunner::discover(Some(&fixture.root.join("missing.exe"))).await,
        Err(GitError::InvalidExecutable)
    ));
    let output = fixture
        .runner
        .index_entries(&fixture.root, Path::new("--stage"))
        .await
        .unwrap();
    assert!(!output.stderr.is_empty());
    assert!(matches!(output.checked(), Err(GitError::Failed(Some(_)))));
    assert_eq!(
        GitRunner::discover(Some(fixture.runner.executable()))
            .await
            .unwrap()
            .version(),
        fixture.runner.version()
    );
}
