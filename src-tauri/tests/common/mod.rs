use git_jun::infra::git::GitRunner;
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub struct Fixture {
    _temp: tempfile::TempDir,
    pub root: PathBuf,
    pub runner: GitRunner,
}
impl Fixture {
    pub async fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Git 夹具 & 数据");
        fs::create_dir(&root).unwrap();
        let runner = GitRunner::discover(None)
            .await
            .expect("fixture requires Git 2.43+");
        Self {
            _temp: temp,
            root,
            runner,
        }
    }
    pub fn git<I, S>(&self, path: &Path, args: I) -> Output
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = Command::new(self.runner.executable());
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                command.env_remove(key);
            }
        }
        command
            .current_dir(path)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_AUTHOR_NAME", "GitJun Fixture")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "GitJun Fixture")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .args([
                "-c",
                "core.hooksPath=disabled-hooks",
                "-c",
                "init.templateDir=",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap()
    }
    pub fn ok<I, S>(&self, path: &Path, args: I) -> Vec<u8>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let output = self.git(path, args);
        assert!(
            output.status.success(),
            "fixture command failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }
    pub fn init(&self, path: &Path) {
        self.ok(path, ["init", "-b", "main"]);
    }
}
