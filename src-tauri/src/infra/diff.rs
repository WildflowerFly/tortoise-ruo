use similar::{capture_diff_slices_deadline, group_diff_ops, Algorithm, DiffOp, DiffTag};
use std::{
    ffi::OsString,
    io::Read,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use cap_fs_ext::{DirExt, FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use sha2::{Digest, Sha256};

use super::{
    file_actions::native_path,
    git::{strip_line, GitError, GitRunner},
    repository::{RepoRegistry, Repository},
    status::{status_bytes, status_paths},
};
use crate::domain::dto::{
    AppError, DiffEndpoint, DiffRequest, DiffResult, DiffSource, ErrorCode, FileCategory, HeadState,
};

const MAX_BYTES: usize = 512 * 1024;
const MAX_LINES: usize = 12_000;

#[derive(Default)]
struct Side {
    oid: Option<String>,
    bytes: Option<Vec<u8>>,
    unavailable: Option<FileCategory>,
}

pub async fn local_diff(
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    request: DiffRequest,
) -> Result<DiffResult, AppError> {
    if let DiffSource::Commits { base, compare } = &request.source {
        if request.repo_id != repo.id {
            return Err(unsupported());
        }
        let snapshot = super::compare::comparison_id(repo, base, compare);
        if request.snapshot_id != snapshot {
            return Err(expired());
        }
        let super::compare::StatusSectionBuilder(section, paths) =
            super::compare::StatusSectionBuilder::build(git, repo, base, compare).await?;
        let (entry, path) = section
            .files
            .into_iter()
            .zip(paths)
            .find(|(entry, _)| entry.file_id == request.file_id)
            .ok_or_else(expired)?;
        let left = read_blob_at(git, &repo.worktree, &path, Location::Head(Some(base))).await?;
        let right = read_blob_at(git, &repo.worktree, &path, Location::Head(Some(compare))).await?;
        let mut result = render_diff(
            request,
            &entry,
            &path,
            (left, right),
            ("左侧快照", "右侧快照"),
            false,
        );
        result.additions = entry.additions;
        result.deletions = entry.deletions;
        return Ok(result);
    }
    Ok(load_local_diff(git, registry, repo, request).await?.result)
}

pub(super) struct LocalDiffData {
    pub result: DiffResult,
    pub path: Vec<u8>,
}

pub(super) async fn load_local_diff(
    git: &GitRunner,
    registry: &RepoRegistry,
    repo: &Repository,
    mut request: DiffRequest,
) -> Result<LocalDiffData, AppError> {
    let staged = match request.source {
        DiffSource::Staged => true,
        DiffSource::Worktree => false,
        _ => return Err(unsupported()),
    };
    if request.repo_id != repo.id || request.file_id.len() != 64 {
        return Err(unsupported());
    }
    let before = registry.snapshot(git, &repo.id).await?;
    let raw = status_bytes(git, &repo.worktree).await?;
    let mut selected = None;
    status_paths(&repo.id, &raw, |entry, path, previous| {
        if entry.file_id == request.file_id && matches!(entry.source, DiffSource::Staged) == staged
        {
            selected = Some((entry.clone(), path, previous));
        }
    })?;
    let (entry, path, previous) = selected.ok_or_else(expired)?;
    let old_path = previous.unwrap_or(path);
    let head = match &before.head {
        HeadState::Unborn { .. } => None,
        HeadState::Branch { oid, .. } | HeadState::Detached { oid } => Some(oid.as_str()),
    };
    let (left, right, lhs, rhs) = if staged {
        (
            read_blob_at(git, &repo.worktree, old_path, Location::Head(head)).await?,
            read_blob_at(git, &repo.worktree, path, Location::Index).await?,
            "HEAD",
            "暂存区",
        )
    } else {
        (
            read_blob_at(git, &repo.worktree, old_path, Location::Index).await?,
            read_worktree(&repo.worktree, path).await?,
            "暂存区",
            "工作区",
        )
    };
    let after = registry.snapshot(git, &repo.id).await?;
    if after.generation != before.generation || status_bytes(git, &repo.worktree).await? != raw {
        return Err(expired());
    }
    let mut hash = Sha256::new();
    for field in [
        repo.id.0.as_bytes(),
        request.file_id.as_bytes(),
        &before.generation.to_be_bytes(),
    ] {
        hash.update(field);
    }
    for side in [&left, &right] {
        hash.update([u8::from(side.bytes.is_some())]);
        if let Some(content) = &side.bytes {
            hash.update(content.len().to_be_bytes());
            hash.update(content);
        }
        if let Some(oid) = &side.oid {
            hash.update(oid.as_bytes());
        }
    }
    let snapshot = format!("{:x}", hash.finalize());
    if !request.snapshot_id.is_empty() && request.snapshot_id != snapshot {
        return Err(expired());
    }
    request.snapshot_id = snapshot;
    Ok(LocalDiffData {
        path: path.to_vec(),
        result: render_diff(
            request,
            &entry,
            path,
            (left, right),
            (lhs, rhs),
            previous.is_none()
                && (if staged {
                    &entry.index_status
                } else {
                    &entry.worktree_status
                }) == "M",
        ),
    })
}

fn render_diff(
    request: DiffRequest,
    entry: &crate::domain::dto::FileEntry,
    path: &[u8],
    (left, right): (Side, Side),
    (lhs, rhs): (&str, &str),
    can_edit: bool,
) -> DiffResult {
    let category = if entry.index_status == "U" || entry.worktree_status == "U" {
        FileCategory::Unsupported
    } else if matches!(entry.category, FileCategory::Submodule) {
        FileCategory::Submodule
    } else {
        left.unavailable
            .clone()
            .or_else(|| right.unavailable.clone())
            .unwrap_or_else(|| {
                if [&left, &right]
                    .into_iter()
                    .filter_map(|side| side.bytes.as_deref())
                    .any(|bytes| bytes.contains(&0) || std::str::from_utf8(bytes).is_err())
                {
                    FileCategory::Binary
                } else if [&left, &right]
                    .into_iter()
                    .filter_map(|side| side.bytes.as_deref())
                    .any(|bytes| {
                        bytes
                            .iter()
                            .filter(|byte| **byte == b'\n')
                            .take(MAX_LINES + 1)
                            .count()
                            > MAX_LINES
                    })
                {
                    FileCategory::TooLarge
                } else {
                    FileCategory::Text
                }
            })
    };
    let summary = match category {
        FileCategory::Text => {
            let describe = |label, bytes: Option<&[u8]>| match bytes {
                None => format!("{label}：文件不存在"),
                Some([]) => format!("{label}：空文件"),
                Some(b) => format!(
                    "{label}：{}{}",
                    if b.windows(2).any(|pair| pair == b"\r\n") {
                        "含 CRLF"
                    } else {
                        "不含 CRLF"
                    },
                    if b.ends_with(b"\n") {
                        ""
                    } else {
                        "，末尾无换行"
                    }
                ),
            };
            format!(
                "{}；{}",
                describe(lhs, left.bytes.as_deref()),
                describe(rhs, right.bytes.as_deref())
            )
        }
        FileCategory::Binary => "二进制或非 UTF-8 内容不进行文本对比。".into(),
        FileCategory::TooLarge => "文件超过 512 KiB 或 12,000 行，不加载文本对比。".into(),
        FileCategory::Submodule => "子模块只展示状态，不加载文本。".into(),
        FileCategory::Symlink => "符号链接不加载目标文件内容。".into(),
        FileCategory::Unsupported => "冲突或不支持的文件类型不加载普通 Diff。".into(),
    };
    let text = matches!(category, FileCategory::Text);
    let groups = if text && can_edit {
        match (left.bytes.as_deref(), right.bytes.as_deref()) {
            (Some(old), Some(new)) => group_diff_ops(
                capture_diff_slices_deadline(
                    Algorithm::Patience,
                    &lines(old),
                    &lines(new),
                    Some(Instant::now() + Duration::from_millis(120)),
                ),
                3,
            ),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let hunks = groups
        .iter()
        .map(|group| {
            let old = span(group, DiffOp::old_range);
            let new = span(group, DiffOp::new_range);
            crate::domain::dto::DiffHunk {
                hunk_id: format!(
                    "{}:{}:{}:{}:{}",
                    request.snapshot_id, old.start, old.end, new.start, new.end
                ),
                old_start: (old.start + 1) as u32,
                old_count: old.len() as u32,
                new_start: (new.start + 1) as u32,
                new_count: new.len() as u32,
            }
        })
        .collect();
    let (additions, deletions) = groups
        .iter()
        .flatten()
        .filter(|op| op.tag() != DiffTag::Equal)
        .fold((0, 0), |(add, del), op| {
            (
                add + op.new_range().len() as u32,
                del + op.old_range().len() as u32,
            )
        });
    let endpoint = |label: &str, side: Side| DiffEndpoint {
        label: label.into(),
        oid: side.oid,
        content: if text {
            side.bytes.and_then(|bytes| String::from_utf8(bytes).ok())
        } else {
            None
        },
    };
    let name = std::str::from_utf8(path).unwrap_or("");
    let language = Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|extension| {
            match extension {
                "rs" => "rust",
                "js" | "jsx" => "javascript",
                "ts" | "tsx" => "typescript",
                "py" => "python",
                "go" => "go",
                "json" => "json",
                "md" => "markdown",
                "yaml" | "yml" => "yaml",
                "css" => "css",
                "html" => "html",
                "java" => "java",
                _ => "plaintext",
            }
            .to_owned()
        });
    DiffResult {
        request,
        old: endpoint(lhs, left),
        new: endpoint(rhs, right),
        category,
        summary: Some(summary),
        language,
        hunks,
        additions: text
            .then_some(additions)
            .filter(|_| additions + deletions > 0),
        deletions: text
            .then_some(deletions)
            .filter(|_| additions + deletions > 0),
    }
}

pub(super) fn lines(content: &[u8]) -> Vec<&[u8]> {
    content.split_inclusive(|byte| *byte == b'\n').collect()
}
fn span(group: &[DiffOp], range: impl Fn(&DiffOp) -> Range<usize>) -> Range<usize> {
    range(group.first().expect("nonempty group")).start
        ..range(group.last().expect("nonempty group")).end
}

enum Location<'a> {
    Head(Option<&'a str>),
    Index,
}

async fn read_blob_at(
    git: &GitRunner,
    cwd: &Path,
    raw_path: &[u8],
    at: Location<'_>,
) -> Result<Side, AppError> {
    let path = native_path(raw_path)?.into_os_string();
    let (args, head) = match at {
        Location::Head(None) => return Ok(Side::default()),
        Location::Head(Some(oid)) => (vec!["ls-tree", "-z", oid], true),
        Location::Index => (vec!["ls-files", "--stage", "-z"], false),
    };
    let args = ["--literal-pathspecs"]
        .into_iter()
        .chain(args)
        .chain(["--"])
        .map(OsString::from)
        .chain([path]);
    let rows = git.read(cwd, args).await?.checked()?.stdout;
    for row in rows.split(|byte| *byte == 0) {
        let Some(tab) = row.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        if &row[tab + 1..] != raw_path {
            continue;
        }
        let header = std::str::from_utf8(&row[..tab]).map_err(|_| unsupported())?;
        let fields: Vec<_> = header.split(' ').collect();
        let [mode, first, second] = fields.as_slice() else {
            return Err(unsupported());
        };
        if !head && *second != "0" {
            return Ok(unavailable(FileCategory::Unsupported));
        }
        let oid = if head { *second } else { *first };
        if !matches!(oid.len(), 40 | 64) || !oid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(unsupported());
        }
        match *mode {
            "120000" => return Ok(unavailable(FileCategory::Symlink)),
            "160000" => return Ok(unavailable(FileCategory::Submodule)),
            "100644" | "100755" => {}
            _ => return Ok(unavailable(FileCategory::Unsupported)),
        }
        let size = git
            .read(cwd, ["cat-file", "-s", oid])
            .await?
            .checked()?
            .stdout;
        let size = std::str::from_utf8(strip_line(&size))
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .ok_or_else(unsupported)?;
        let mut side = if size > MAX_BYTES {
            unavailable(FileCategory::TooLarge)
        } else {
            Side {
                bytes: Some(
                    git.read(cwd, ["cat-file", "blob", oid])
                        .await?
                        .checked()?
                        .stdout,
                ),
                ..Side::default()
            }
        };
        side.oid = Some(oid.to_owned());
        return Ok(side);
    }
    Ok(Side::default())
}

async fn read_worktree(cwd: &Path, path: &[u8]) -> Result<Side, AppError> {
    let (root, relative) = (cwd.to_owned(), native_path(path)?);
    tokio::task::spawn_blocking(move || read_regular(root, relative))
        .await
        .map_err(|_| GitError::Io)?
}

fn read_regular(root: PathBuf, relative: PathBuf) -> Result<Side, AppError> {
    let mut dir = Dir::open_ambient_dir(root, ambient_authority()).map_err(|_| GitError::Io)?;
    for component in relative.parent().ok_or_else(unsupported)?.components() {
        match dir.open_dir_nofollow(component.as_os_str()) {
            Ok(next) => dir = next,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Side::default())
            }
            Err(_) => return Ok(unavailable(FileCategory::Unsupported)),
        }
    }
    let name = relative.file_name().ok_or_else(unsupported)?;
    let metadata = match dir.symlink_metadata(name) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Side::default()),
        Err(_) => return Ok(unavailable(FileCategory::Unsupported)),
    };
    if metadata.is_symlink() {
        return Ok(unavailable(FileCategory::Symlink));
    }
    if !metadata.is_file() {
        return Ok(unavailable(FileCategory::Unsupported));
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Ok(unavailable(FileCategory::TooLarge));
    }
    let mut opts = OpenOptions::new();
    opts.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NONBLOCK);
    }
    let file = dir.open_with(name, &opts).map_err(|_| GitError::Io)?;
    if !file.metadata().is_ok_and(|meta| meta.is_file()) {
        return Ok(unavailable(FileCategory::Unsupported));
    }
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| GitError::Io)?;
    if bytes.len() > MAX_BYTES {
        return Ok(unavailable(FileCategory::TooLarge));
    }
    Ok(Side {
        bytes: Some(bytes),
        ..Side::default()
    })
}

fn unavailable(category: FileCategory) -> Side {
    Side {
        unavailable: Some(category),
        ..Side::default()
    }
}
fn expired() -> AppError {
    AppError::new(ErrorCode::SnapshotExpired, "repo.snapshotExpired", true)
}
fn unsupported() -> AppError {
    AppError::new(ErrorCode::PathUnsupported, "repo.diffUnsupported", false)
}
