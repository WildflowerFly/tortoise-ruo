use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    path::{Component, Path, PathBuf},
    process::{ExitStatus, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};

pub const MIN_GIT: (u32, u32, u32) = (2, 43, 0);
const OUTPUT_LIMIT: u64 = 8 * 1024 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitError {
    Missing,
    InvalidExecutable,
    InvalidDirectory,
    InvalidPath,
    VersionUnsupported,
    VersionUnrecognized,
    Io,
    Timeout,
    OutputLimit,
    Failed(Option<i32>),
}

// Bytes remain internal. Deliberately not Serialize or Debug, to avoid recording Git output.
pub struct GitOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl GitOutput {
    pub fn checked(self) -> Result<Self, GitError> {
        if self.status.success() {
            Ok(self)
        } else {
            Err(GitError::Failed(self.status.code()))
        }
    }
}

#[derive(Clone)]
pub struct GitRunner {
    executable: PathBuf,
    version: String,
}

#[derive(Clone, Copy)]
pub(super) enum Transport {
    Https,
    Ssh,
    LocalPath,
}

#[derive(Clone, Copy)]
enum Execution {
    Local,
    Isolated,
    Contact(Transport),
}

pub enum RepoPath {
    Worktree,
    GitDir,
    CommonDir,
}

impl GitRunner {
    pub async fn discover(configured: Option<&Path>) -> Result<Self, GitError> {
        let executable = match configured {
            Some(path) => validated_path(path)?,
            None => find_in_path(env::var_os("PATH").as_deref())?,
        };
        let output = execute(
            &executable,
            None,
            &["--version".into()],
            None,
            None,
            Execution::Local,
        )
        .await
        .map_err(|error| match error {
            GitError::Io => GitError::InvalidExecutable,
            other => other,
        })?
        .checked()?;
        let version = parse_version(&output.stdout)?;
        Ok(Self {
            executable,
            version,
        })
    }

    pub fn executable(&self) -> &Path {
        &self.executable
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub async fn validate_branch(&self, cwd: &Path, branch: &str) -> Result<bool, GitError> {
        if branch.is_empty() || branch.starts_with('-') || branch == "HEAD" {
            return Ok(false);
        }
        let reference = format!("refs/heads/{branch}");
        let output = self
            .read(cwd, ["check-ref-format", reference.as_str()])
            .await?;
        match output.status.code() {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            other => Err(GitError::Failed(other)),
        }
    }

    pub async fn initialize(
        &self,
        cwd: &Path,
        branch: &str,
    ) -> Result<(), crate::domain::dto::AppError> {
        use crate::domain::dto::{AppError, ErrorCode};
        if !self.validate_branch(cwd, branch).await? {
            return Err(AppError::new(
                ErrorCode::BranchNameInvalid,
                "repo.branchNameInvalid",
                false,
            ));
        }
        let invalid_dir = || AppError::new(ErrorCode::RepositoryInvalid, "repo.invalid", false);
        if cwd
            .read_dir()
            .map_err(|_| invalid_dir())?
            .next()
            .transpose()
            .map_err(|_| invalid_dir())?
            .is_some()
            || self
                .read(cwd, ["rev-parse", "--git-dir"])
                .await?
                .status
                .success()
        {
            return Err(AppError::new(
                ErrorCode::DirectoryNotEmpty,
                "repo.directoryNotEmpty",
                false,
            ));
        }
        // An explicitly empty template disables configured templates (including hooks).
        let branch = format!("--initial-branch={branch}");
        self.read(cwd, ["init", "--template=", &branch])
            .await?
            .checked()?;
        Ok(())
    }

    pub async fn repo_path(&self, cwd: &Path, kind: RepoPath) -> Result<PathBuf, GitError> {
        let flag = match kind {
            RepoPath::Worktree => "--show-toplevel",
            RepoPath::GitDir => "--absolute-git-dir",
            RepoPath::CommonDir => "--git-common-dir",
        };
        let result = self
            .read(cwd, ["rev-parse", "--path-format=absolute", flag])
            .await?
            .checked()?;
        decode_path(&result.stdout)
    }

    /// HEAD and operation metadata probes never invoke hooks or filters.
    pub async fn head_ref(&self, cwd: &Path) -> Result<Option<Vec<u8>>, GitError> {
        let result = self.read(cwd, ["symbolic-ref", "--quiet", "HEAD"]).await?;
        if result.status.code() == Some(1) {
            return Ok(None);
        }
        Ok(Some(result.checked()?.stdout))
    }

    pub async fn head_oid(&self, cwd: &Path) -> Result<Option<Vec<u8>>, GitError> {
        let result = self
            .read(
                cwd,
                [
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    "--end-of-options",
                    "HEAD^{commit}",
                ],
            )
            .await?;
        if result.status.code() == Some(1) {
            return Ok(None);
        }
        Ok(Some(result.checked()?.stdout))
    }

    pub(crate) async fn has_unmerged(&self, cwd: &Path) -> Result<bool, GitError> {
        let result = self
            .read(cwd, ["ls-files", "--unmerged", "-z"])
            .await?
            .checked()?;
        Ok(!result.stdout.is_empty())
    }

    pub async fn index_entries(&self, cwd: &Path, path: &Path) -> Result<GitOutput, GitError> {
        if path.as_os_str().is_empty()
            || !path
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(GitError::InvalidPath);
        }
        // Both switches matter: -- ends option parsing, --literal-pathspecs disables magic/globs.
        self.read(
            cwd,
            [
                OsStr::new("--literal-pathspecs"),
                OsStr::new("ls-files"),
                OsStr::new("--stage"),
                OsStr::new("-z"),
                OsStr::new("--"),
                path.as_os_str(),
            ],
        )
        .await
    }

    pub(super) async fn read<I, S>(&self, cwd: &Path, args: I) -> Result<GitOutput, GitError>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        if !cwd.is_absolute() || !cwd.is_dir() {
            return Err(GitError::InvalidDirectory);
        }
        let mut fixed = vec![OsString::from("-c"), OsString::from("core.fsmonitor=false")];
        fixed.extend(args.into_iter().map(Into::into));
        execute(
            &self.executable,
            Some(cwd),
            &fixed,
            None,
            None,
            Execution::Local,
        )
        .await
    }

    pub(super) async fn advertise_branches(
        &self,
        cwd: &Path,
        name: &str,
        transport: Transport,
    ) -> Result<GitOutput, GitError> {
        let force_upload_pack = format!("remote.{name}.uploadpack=git-upload-pack");
        let args = [
            "-c",
            "core.fsmonitor=false",
            "-c",
            "http.followRedirects=false",
            "-c",
            &force_upload_pack,
            "ls-remote",
            "--heads",
            "--refs",
            "--",
            name,
        ]
        .map(OsString::from);
        execute(
            &self.executable,
            Some(cwd),
            &args,
            None,
            None,
            Execution::Contact(transport),
        )
        .await
    }

    pub(super) async fn fetch_objects(
        &self,
        cwd: &Path,
        name: &str,
        transport: Transport,
        tips: &[&str],
    ) -> Result<GitOutput, GitError> {
        let upload_pack = format!("remote.{name}.uploadpack=git-upload-pack");
        let mut args = vec![
            "-c",
            "core.fsmonitor=false",
            "-c",
            "http.followRedirects=false",
            "-c",
            &upload_pack,
            "fetch",
            "--atomic",
            "--no-tags",
            "--no-prune",
            "--no-prune-tags",
            "--no-recurse-submodules",
            "--no-write-fetch-head",
            "--no-auto-maintenance",
            "--no-write-commit-graph",
            "--refmap=",
            "--",
            name,
        ];
        args.extend_from_slice(tips);
        let args = args.into_iter().map(OsString::from).collect::<Vec<_>>();
        execute(
            &self.executable,
            Some(cwd),
            &args,
            None,
            None,
            Execution::Contact(transport),
        )
        .await
    }

    pub(super) async fn with_input(
        &self,
        cwd: &Path,
        args: &[&str],
        input: &[u8],
    ) -> Result<GitOutput, GitError> {
        let args: Vec<OsString> = ["-c", "core.fsmonitor=false"]
            .into_iter()
            .chain(args.iter().copied())
            .map(OsString::from)
            .collect();
        execute(
            &self.executable,
            Some(cwd),
            &args,
            Some(input),
            None,
            Execution::Local,
        )
        .await
    }

    pub(super) async fn isolated(
        &self,
        private: &Path,
        args: &[&str],
    ) -> Result<GitOutput, GitError> {
        let mut attributes = OsString::from("core.attributesFile=");
        attributes.push(private.join("empty-attributes"));
        let args: Vec<_> = [OsString::from("-c"), attributes]
            .into_iter()
            .chain(args.iter().map(OsString::from))
            .collect();
        execute(
            &self.executable,
            Some(private),
            &args,
            None,
            None,
            Execution::Isolated,
        )
        .await
    }

    pub(super) async fn update_scratch_index(
        &self,
        cwd: &Path,
        index: &Path,
        record: &[u8],
    ) -> Result<(), GitError> {
        let args = [
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.splitIndex=false",
            "update-index",
            "--no-split-index",
            "-z",
            "--index-info",
        ]
        .map(OsString::from);
        execute(
            &self.executable,
            Some(cwd),
            &args,
            Some(record),
            Some(index),
            Execution::Local,
        )
        .await?
        .checked()?;
        Ok(())
    }
}

fn validated_path(path: &Path) -> Result<PathBuf, GitError> {
    if !path.is_absolute() || !path.is_file() {
        return Err(GitError::InvalidExecutable);
    }
    // Windows Command may dispatch batch files via cmd.exe; only allow native .exe here.
    if cfg!(windows)
        && !path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(GitError::InvalidExecutable);
    }
    let resolved = path
        .canonicalize()
        .map_err(|_| GitError::InvalidExecutable)?;
    if cfg!(windows)
        && !resolved
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(GitError::InvalidExecutable);
    }
    Ok(resolved)
}

fn find_in_path(path: Option<&OsStr>) -> Result<PathBuf, GitError> {
    let Some(path) = path else {
        return Err(GitError::Missing);
    };
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    env::split_paths(path)
        .filter(|directory| directory.is_absolute())
        .find_map(|directory| validated_path(&directory.join(name)).ok())
        .ok_or(GitError::Missing)
}

fn parse_version(bytes: &[u8]) -> Result<String, GitError> {
    let version = std::str::from_utf8(bytes)
        .ok()
        .and_then(|value| value.strip_prefix("git version "))
        .and_then(|value| value.split_ascii_whitespace().next())
        .filter(|value| {
            value.len() < 64
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
        })
        .ok_or(GitError::VersionUnrecognized)?;
    let mut pieces = version.split('.');
    let mut next = || pieces.next().and_then(|piece| piece.parse::<u32>().ok());
    let numbers = (next(), next(), next());
    let (Some(major), Some(minor), Some(patch)) = numbers else {
        return Err(GitError::VersionUnrecognized);
    };
    if (major, minor, patch) < MIN_GIT {
        return Err(GitError::VersionUnsupported);
    }
    Ok(version.to_owned())
}

pub(crate) fn strip_line(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(b"\n").unwrap_or(bytes)
}

fn decode_path(bytes: &[u8]) -> Result<PathBuf, GitError> {
    let line = strip_line(bytes);
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(OsStr::from_bytes(line))
    };
    #[cfg(not(unix))]
    let path = PathBuf::from(std::str::from_utf8(line).map_err(|_| GitError::InvalidPath)?);
    if !path.is_absolute() {
        return Err(GitError::InvalidPath);
    }
    Ok(path)
}

async fn execute(
    executable: &Path,
    cwd: Option<&Path>,
    args: &[OsString],
    input: Option<&[u8]>,
    index: Option<&Path>,
    execution: Execution,
) -> Result<GitOutput, GitError> {
    let mut command = Command::new(executable);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            command.env_remove(key);
        }
    }
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    if matches!(execution, Execution::Isolated) {
        let cwd = cwd.expect("isolated repository path");
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ATTR_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", cwd.join("empty-global-config"));
    }
    command
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env(
            "GIT_ALLOW_PROTOCOL",
            match execution {
                Execution::Contact(Transport::Https) => "https",
                Execution::Contact(Transport::Ssh) => "ssh",
                Execution::Contact(Transport::LocalPath) => "file",
                _ => "",
            },
        )
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let output = timeout(PROBE_TIMEOUT, async move {
        let mut child = command.spawn().map_err(|_| GitError::Io)?;
        let mut stdout = child.stdout.take().expect("piped").take(OUTPUT_LIMIT + 1);
        let mut stderr = child.stderr.take().expect("piped").take(OUTPUT_LIMIT + 1);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let stdin = child.stdin.take();
        let send = async {
            if let (Some(mut stdin), Some(input)) = (stdin, input) {
                if let Err(error) = stdin.write_all(input).await {
                    // Git can reject a request (e.g. a locked Index) before reading stdin.
                    if error.kind() != io::ErrorKind::BrokenPipe {
                        return Err(GitError::Io);
                    }
                }
            }
            Ok(())
        };
        tokio::try_join!(
            read_bounded(&mut stdout, &mut out),
            read_bounded(&mut stderr, &mut err),
            send
        )?;
        Ok(GitOutput {
            status: child.wait().await.map_err(|_| GitError::Io)?,
            stdout: out,
            stderr: err,
        })
    })
    .await
    .map_err(|_| GitError::Timeout)??;
    Ok(output)
}

async fn read_bounded<R: AsyncReadExt + Unpin>(
    stream: &mut R,
    data: &mut Vec<u8>,
) -> Result<(), GitError> {
    stream
        .read_to_end(data)
        .await
        .map_err(|_: io::Error| GitError::Io)?;
    if data.len() as u64 > OUTPUT_LIMIT {
        return Err(GitError::OutputLimit);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recognizes_floor_and_vendor_suffixes() {
        for text in [
            "git version 2.43.0\n",
            "git version 2.43.0.windows.1\n",
            "git version 2.49.0 (Apple Git-154)\n",
        ] {
            assert!(parse_version(text.as_bytes()).is_ok());
        }
        assert_eq!(
            parse_version(b"git version 2.42.9"),
            Err(GitError::VersionUnsupported)
        );
        assert_eq!(
            parse_version(b"arbitrary output with password"),
            Err(GitError::VersionUnrecognized)
        );
    }
    #[test]
    fn ignores_missing_and_relative_git_entries() {
        assert_eq!(find_in_path(None), Err(GitError::Missing));
        assert_eq!(find_in_path(Some(OsStr::new("."))), Err(GitError::Missing));
    }
}
