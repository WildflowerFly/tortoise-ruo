use std::{collections::BTreeSet, fs, path::Path};

use super::{
    compare::resolve,
    git::{strip_line, GitError, GitRunner},
    repository::Repository,
};
use crate::domain::dto::{AppError, BranchComparisonRequest, ErrorCode, PreviewSummary};

fn invalid() -> AppError {
    AppError::new(ErrorCode::GitFailed, "merge.previewInvalid", false)
}
fn limitation(message: &str) -> PreviewSummary {
    PreviewSummary {
        changed_files: None,
        changed_paths: Vec::new(),
        additions: None,
        deletions: None,
        conflict_paths: Vec::new(),
        limitation: Some(message.into()),
    }
}

pub async fn preview(
    git: &GitRunner,
    repo: &Repository,
    request: &BranchComparisonRequest,
    expected_base: &str,
    expected_compare: &str,
) -> Result<PreviewSummary, AppError> {
    if request.repo_id != repo.id {
        return Err(invalid());
    }
    let base = resolve(git, repo, &request.base).await?;
    let compare = resolve(git, repo, &request.compare).await?;
    if base != expected_base || compare != expected_compare {
        return Err(AppError::new(
            ErrorCode::SnapshotExpired,
            "repo.snapshotExpired",
            true,
        ));
    }
    let base_check = git
        .read(&repo.worktree, ["merge-base", "--all", &base, &compare])
        .await?;
    if base_check.status.code() == Some(1) && base_check.stdout.is_empty() {
        return Ok(limitation("两端没有共同祖先，不能预览合并。"));
    }
    let base_check = base_check.checked()?;
    let format = git
        .read(&repo.worktree, ["rev-parse", "--show-object-format"])
        .await?
        .checked()?;
    let format = match strip_line(&format.stdout) {
        b"sha1" => "sha1",
        b"sha256" => "sha256",
        _ => return Err(invalid()),
    };
    let shallow = git
        .read(&repo.worktree, ["rev-parse", "--is-shallow-repository"])
        .await?
        .checked()?;
    let config = git
        .read(
            &repo.worktree,
            ["config", "--null", "--name-only", "--list"],
        )
        .await?
        .checked()?;
    let unsupported = config.stdout.split(|byte| *byte == 0).any(|key| {
        key.starts_with(b"merge.")
            || key.starts_with(b"extensions.partialclone")
            || key.ends_with(b".promisor")
            || key.starts_with(b"core.attributesfile")
    });
    if unsupported
        || strip_line(&shallow.stdout) != b"false"
        || repo.common_dir.join("info/attributes").exists()
        || repo.common_dir.join("info/grafts").exists()
    {
        return Ok(limitation(
            "存在无法安全复现的 Git 配置、属性或不完整历史，未完成验证。",
        ));
    }
    let replacements = git
        .read(
            &repo.worktree,
            ["for-each-ref", "--format=%(refname)", "refs/replace/"],
        )
        .await?
        .checked()?;
    if !replacements.stdout.is_empty() {
        return Ok(limitation("仓库使用替换引用，未完成验证。"));
    }
    let ancestors = std::str::from_utf8(&base_check.stdout).map_err(|_| invalid())?;
    // A virtual merge base may use attributes not present at either tip.
    if ancestors.lines().count() != 1 {
        return Ok(limitation("存在多个共同祖先，未完成验证。"));
    }
    for tip in [&*base, &*compare].into_iter().chain(ancestors.lines()) {
        let tree = git
            .read(&repo.worktree, ["ls-tree", "-r", "-z", "--full-tree", tip])
            .await?
            .checked()?;
        if tree.stdout.split(|byte| *byte == 0).any(|entry| {
            let path = entry.splitn(2, |byte| *byte == b'\t').nth(1).unwrap_or(b"");
            entry.starts_with(b"160000 ")
                || path.rsplit(|byte| *byte == b'/').next() == Some(b".gitattributes")
        }) {
            return Ok(limitation("端点含 Git 属性文件或子模块，未完成验证。"));
        }
    }
    let root = std::env::temp_dir()
        .canonicalize()
        .map_err(|_| GitError::Io)?;
    if root.starts_with(&repo.worktree)
        || root.starts_with(&repo.common_dir)
        || root.starts_with(&repo.git_dir)
    {
        return Err(invalid());
    }
    let private = tempfile::Builder::new()
        .prefix("gitjun-preview-")
        .tempdir_in(root)
        .map_err(|_| GitError::Io)?;
    let object_flag = format!("--object-format={format}");
    git.isolated(
        private.path(),
        &["init", "--bare", "--template=", &object_flag],
    )
    .await?
    .checked()?;
    let objects = repo
        .common_dir
        .join("objects")
        .canonicalize()
        .map_err(|_| GitError::Io)?;
    let Some(objects) = alternate(&objects) else {
        return Ok(limitation("对象库路径不能安全用于临时预览。"));
    };
    fs::write(
        private.path().join("objects/info/alternates"),
        format!("{objects}\n"),
    )
    .map_err(|_| GitError::Io)?;
    let result = git
        .isolated(
            private.path(),
            &[
                "merge-tree",
                "--write-tree",
                "--messages",
                "-z",
                &base,
                &compare,
            ],
        )
        .await?;
    let (tree, rest) = result.stdout.split_once_byte().ok_or_else(invalid)?;
    let tree = std::str::from_utf8(tree).map_err(|_| invalid())?;
    if tree.len() != base.len() || !tree.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    if result.status.code() == Some(1) {
        let mut paths = BTreeSet::new();
        for record in rest
            .split(|byte| *byte == 0)
            .take_while(|record| !record.is_empty())
        {
            let offset = record
                .iter()
                .position(|byte| *byte == b'\t')
                .ok_or_else(invalid)?;
            let path = &record[offset + 1..];
            paths.insert(String::from_utf8_lossy(path).into_owned());
        }
        if paths.is_empty() {
            return Ok(limitation("Git 报告冲突但未返回可识别的路径，未完成验证。"));
        }
        return Ok(PreviewSummary {
            changed_files: None,
            changed_paths: Vec::new(),
            additions: None,
            deletions: None,
            conflict_paths: paths.into_iter().collect(),
            limitation: None,
        });
    }
    if !result.status.success() {
        return Err(invalid());
    }
    let stats = git
        .isolated(
            private.path(),
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--numstat",
                "-z",
                &base,
                tree,
                "--",
            ],
        )
        .await?
        .checked()?;
    let mut summary = PreviewSummary {
        changed_files: Some(0),
        changed_paths: Vec::new(),
        additions: Some(0),
        deletions: Some(0),
        conflict_paths: Vec::new(),
        limitation: None,
    };
    for row in stats
        .stdout
        .split(|byte| *byte == 0)
        .filter(|row| !row.is_empty())
    {
        let mut fields = row.splitn(3, |byte| *byte == b'\t');
        let mut count = || {
            fields
                .next()
                .and_then(|value| std::str::from_utf8(value).ok()?.parse::<u32>().ok())
        };
        summary.additions = summary
            .additions
            .zip(count())
            .map(|(a, b)| a.saturating_add(b));
        summary.deletions = summary
            .deletions
            .zip(count())
            .map(|(a, b)| a.saturating_add(b));
        let path = fields.next().ok_or_else(invalid)?;
        summary
            .changed_paths
            .push(String::from_utf8_lossy(path).into_owned());
        summary.changed_files = summary.changed_files.map(|count| count.saturating_add(1));
    }
    Ok(summary)
}

fn alternate(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    if text.contains(['\n', '\r']) {
        return None;
    }
    #[cfg(windows)]
    let unc;
    #[cfg(windows)]
    let text = if let Some(path) = text.strip_prefix(r"\\?\UNC\") {
        unc = format!(r"\\{path}");
        &unc
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(text)
    };
    #[cfg(windows)]
    return Some(text.replace('\\', "/"));
    #[cfg(not(windows))]
    Some(text.into())
}

trait NulRecord {
    fn split_once_byte(&self) -> Option<(&[u8], &[u8])>;
}
impl NulRecord for [u8] {
    fn split_once_byte(&self) -> Option<(&[u8], &[u8])> {
        let pos = self.iter().position(|byte| *byte == 0)?;
        Some((&self[..pos], &self[pos + 1..]))
    }
}
