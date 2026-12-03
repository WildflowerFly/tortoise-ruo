use super::git::GitRunner;
use crate::domain::dto::{
    AppError, DiffSource, ErrorCode, FileCategory, FileEntry, RepoId, StatusSection,
};
use cap_fs_ext::{FollowSymlinks, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::Read,
    path::{Component, Path},
};

const UNTRACKED_FILE_BYTES: usize = 256 * 1024;
const UNTRACKED_READ_COUNT: usize = 32;

type Untracked = HashMap<Vec<u8>, (FileCategory, Option<(u32, u32)>)>;

#[derive(Clone, Copy)]
enum Area {
    Worktree,
    Staged,
}

type Stats<'a> = HashMap<&'a [u8], Option<(u32, u32)>>;

pub async fn read_status(
    git: &GitRunner,
    id: &RepoId,
    cwd: &Path,
) -> Result<(StatusSection, StatusSection), AppError> {
    let raw = status_bytes(git, cwd).await?;
    let work = git
        .read(
            cwd,
            [
                "diff",
                "--numstat",
                "-z",
                "--find-renames=50%",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=none",
                "--",
            ],
        )
        .await?
        .checked()?
        .stdout;
    let index = git
        .read(
            cwd,
            [
                "diff",
                "--cached",
                "--numstat",
                "-z",
                "--find-renames=50%",
                "--no-ext-diff",
                "--no-textconv",
                "--ignore-submodules=none",
                "--",
            ],
        )
        .await?
        .checked()?
        .stdout;
    let id = id.clone();
    let cwd = cwd.to_owned();
    tokio::task::spawn_blocking(move || {
        let untracked = measure_untracked(&cwd, &raw)?;
        parse(
            &id,
            &raw,
            &stats(&work)?,
            &stats(&index)?,
            &untracked,
            |_, _, _| {},
        )
    })
    .await
    .map_err(|_| invalid())?
}

pub(super) async fn status_bytes(git: &GitRunner, cwd: &Path) -> Result<Vec<u8>, AppError> {
    Ok(git
        .read(
            cwd,
            [
                "status",
                "--porcelain=v2",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=none",
                "--find-renames=50%",
            ],
        )
        .await?
        .checked()?
        .stdout)
}

pub(super) fn status_paths<'a>(
    id: &RepoId,
    raw: &'a [u8],
    capture: impl FnMut(&FileEntry, &'a [u8], Option<&'a [u8]>),
) -> Result<(), AppError> {
    parse(
        id,
        raw,
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        capture,
    )
    .map(|_| ())
}

fn records(data: &[u8]) -> Result<impl Iterator<Item = &[u8]>, AppError> {
    if !data.is_empty() && !data.ends_with(b"\0") {
        return Err(invalid());
    }
    Ok(data
        .strip_suffix(b"\0")
        .into_iter()
        .flat_map(|payload| payload.split(|byte| *byte == 0)))
}

fn measure_untracked(cwd: &Path, raw: &[u8]) -> Result<Untracked, AppError> {
    let mut result = HashMap::new();
    // Read through the scoped directory, not a path obtained from a lossy display string.
    let Ok(dir) = Dir::open_ambient_dir(cwd, ambient_authority()) else {
        return Ok(result);
    };
    let mut records = records(raw)?;
    while let Some(row) = records.next() {
        if row.starts_with(b"2 ") {
            records.next().ok_or_else(invalid)?;
            continue;
        }
        let Some(name) = row.strip_prefix(b"? ") else {
            continue;
        };
        if result.len() == UNTRACKED_READ_COUNT {
            break;
        }
        result.insert(name.to_vec(), inspect_untracked(&dir, name));
    }
    Ok(result)
}

fn inspect_untracked(dir: &Dir, name: &[u8]) -> (FileCategory, Option<(u32, u32)>) {
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStrExt;
        Path::new(std::ffi::OsStr::from_bytes(name))
    };
    #[cfg(not(unix))]
    let path = match std::str::from_utf8(name) {
        Ok(path) => Path::new(path),
        Err(_) => return (FileCategory::Unsupported, None),
    };
    let unsupported = (FileCategory::Unsupported, None);
    if name.is_empty()
        || !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return unsupported;
    }
    let Ok(metadata) = dir.symlink_metadata(path) else {
        return unsupported;
    };
    if metadata.is_symlink() {
        return (FileCategory::Symlink, None);
    }
    if !metadata.is_file() {
        return unsupported;
    }
    if metadata.len() > UNTRACKED_FILE_BYTES as u64 {
        return (FileCategory::TooLarge, None);
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let Ok(file) = dir.open_with(path, &options) else {
        return unsupported;
    };
    if !file.metadata().is_ok_and(|value| value.is_file()) {
        return unsupported;
    }
    let mut bytes = Vec::new();
    if file
        .take((UNTRACKED_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return unsupported;
    }
    if bytes.len() > UNTRACKED_FILE_BYTES {
        return (FileCategory::TooLarge, None);
    }
    if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
        return (FileCategory::Binary, None);
    }
    let lines = bytes.iter().filter(|byte| **byte == b'\n').count()
        + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"));
    (FileCategory::Text, Some((lines as u32, 0)))
}

fn stats(data: &[u8]) -> Result<Stats<'_>, AppError> {
    let mut records = records(data)?;
    let mut result = HashMap::new();
    while let Some(row) = records.next() {
        let mut fields = row.splitn(3, |byte| *byte == b'\t');
        let add = fields.next().ok_or_else(invalid)?;
        let del = fields.next().ok_or_else(invalid)?;
        let mut path = fields.next().ok_or_else(invalid)?;
        if path.is_empty() {
            records
                .next()
                .filter(|p| !p.is_empty())
                .ok_or_else(invalid)?;
            path = records
                .next()
                .filter(|p| !p.is_empty())
                .ok_or_else(invalid)?;
        }
        let counts = if add == b"-" && del == b"-" {
            None
        } else {
            Some((count(add)?, count(del)?))
        };
        result.insert(path, counts);
    }
    Ok(result)
}

fn count(bytes: &[u8]) -> Result<u32, AppError> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)
}

fn invalid() -> AppError {
    AppError::new(ErrorCode::Internal, "repo.statusInvalid", true)
}

fn section() -> StatusSection {
    StatusSection {
        files: Vec::new(),
        additions: 0,
        deletions: 0,
        unknown_count: 0,
    }
}

fn parse<'a>(
    id: &RepoId,
    raw: &'a [u8],
    work: &Stats<'_>,
    index: &Stats<'_>,
    untracked: &Untracked,
    mut capture: impl FnMut(&FileEntry, &'a [u8], Option<&'a [u8]>),
) -> Result<(StatusSection, StatusSection), AppError> {
    let (mut worktree, mut staged) = (section(), section());
    let mut records = records(raw)?;
    while let Some(row) = records.next() {
        let kind = *row.first().ok_or_else(invalid)?;
        let (path, old, x, y, category) = match kind {
            b'?' => (
                row.strip_prefix(b"? ").ok_or_else(invalid)?,
                None,
                b'.',
                b'?',
                FileCategory::Unsupported,
            ),
            b'1' | b'2' | b'u' => {
                let n = match kind {
                    b'1' => 8,
                    b'2' => 9,
                    _ => 10,
                };
                let fields: Vec<_> = row.splitn(n + 1, |byte| *byte == b' ').collect();
                if fields.len() != n + 1 || fields[0].len() != 1 || fields[1].len() != 2 {
                    return Err(invalid());
                }
                let old = if kind == b'2' {
                    Some(
                        records
                            .next()
                            .filter(|p| !p.is_empty())
                            .ok_or_else(invalid)?,
                    )
                } else {
                    None
                };
                let modes = &fields[3..if kind == b'u' { 7 } else { 6 }];
                let category =
                    if fields[2].starts_with(b"S") || modes.contains(&b"160000".as_slice()) {
                        FileCategory::Submodule
                    } else if modes.contains(&b"120000".as_slice()) {
                        FileCategory::Symlink
                    } else {
                        FileCategory::Text
                    };
                let (x, y) = if kind == b'u' {
                    (b'U', b'U')
                } else {
                    (fields[1][0], fields[1][1])
                };
                (fields[n], old, x, y, category)
            }
            b'!' | b'#' => continue,
            _ => return Err(invalid()),
        };
        if path.is_empty() {
            return Err(invalid());
        }
        for (area, status, target, stats) in [
            (Area::Worktree, y, &mut worktree, work),
            (Area::Staged, x, &mut staged, index),
        ] {
            if status == b'.' {
                continue;
            }
            let stat = stats.get(path);
            let (category, counts) = match (&category, status, stat) {
                (_, b'?', _) => untracked
                    .get(path)
                    .cloned()
                    .unwrap_or((FileCategory::Unsupported, None)),
                (FileCategory::Text, b'U', _) => (FileCategory::Text, None),
                (FileCategory::Text, _, Some(None)) => (FileCategory::Binary, None),
                (FileCategory::Text, _, Some(Some(counts))) => (FileCategory::Text, Some(*counts)),
                _ => (category.clone(), None),
            };
            let mut digest = Sha256::new();
            digest.update(id.0.as_bytes());
            digest.update([0, area as u8]);
            digest.update(path);
            let entry = FileEntry {
                file_id: format!("{:x}", digest.finalize()),
                display_path: String::from_utf8_lossy(path).into_owned(),
                old_path: if matches!(status, b'R' | b'C') {
                    old.map(|p| String::from_utf8_lossy(p).into_owned())
                } else {
                    None
                },
                index_status: char::from(x).to_string(),
                worktree_status: char::from(y).to_string(),
                source: match area {
                    Area::Worktree => DiffSource::Worktree,
                    Area::Staged => DiffSource::Staged,
                },
                category,
                additions: counts.map(|c| c.0),
                deletions: counts.map(|c| c.1),
            };
            capture(
                &entry,
                path,
                if matches!(status, b'R' | b'C') {
                    old
                } else {
                    None
                },
            );
            if let Some((a, d)) = counts {
                target.additions = target.additions.saturating_add(a);
                target.deletions = target.deletions.saturating_add(d);
            } else {
                target.unknown_count = target.unknown_count.saturating_add(1);
            }
            target.files.push(entry);
        }
    }
    Ok((worktree, staged))
}
