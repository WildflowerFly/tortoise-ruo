use crate::{
    domain::dto::{AppError, ErrorCode, GitSettings, RecentRepository},
    infra::git::GitRunner,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;

const SCHEMA_VERSION: u32 = 1;
const RECENT_LIMIT: usize = 20;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    schema_version: u32,
    settings: GitSettings,
    recent: Vec<RecentRepository>,
    #[serde(default)]
    default_remotes: HashMap<PathBuf, String>,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            settings: GitSettings::default(),
            recent: Vec::new(),
            default_remotes: HashMap::new(),
        }
    }
}

pub struct Preferences {
    path: PathBuf,
    document: Mutex<Document>,
}
impl Preferences {
    pub fn load(path: PathBuf) -> Result<Self, AppError> {
        let document = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Document>(&bytes) {
                Ok(doc) if doc.schema_version == SCHEMA_VERSION => doc,
                _ => {
                    let backup =
                        path.with_file_name(format!("preferences-{}.bak", uuid::Uuid::new_v4()));
                    fs::rename(&path, backup).map_err(|_| storage_error())?;
                    Document::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Document::default(),
            Err(_) => return Err(storage_error()),
        };
        Ok(Self {
            path,
            document: Mutex::new(document),
        })
    }

    pub async fn settings(&self) -> GitSettings {
        self.document.lock().await.settings.clone()
    }
    pub async fn recent(&self) -> Vec<RecentRepository> {
        self.document.lock().await.recent.clone()
    }

    pub async fn update(&self, settings: GitSettings) -> Result<GitSettings, AppError> {
        let mut current = self.document.lock().await;
        let runner = GitRunner::discover(settings.git_path.as_deref().map(Path::new)).await?;
        let cwd = std::env::current_dir().map_err(|_| storage_error())?;
        if !runner
            .validate_branch(&cwd, &settings.initial_branch)
            .await?
        {
            return Err(AppError::new(
                ErrorCode::BranchNameInvalid,
                "repo.branchNameInvalid",
                false,
            ));
        }
        let mut next = current.clone();
        next.settings = settings.clone();
        persist(&self.path, &next)?;
        *current = next;
        Ok(settings)
    }

    pub async fn default_remote(&self, common_dir: &Path) -> Option<String> {
        self.document
            .lock()
            .await
            .default_remotes
            .get(common_dir)
            .cloned()
    }

    pub async fn set_default_remote(
        &self,
        common_dir: &Path,
        remote: Option<String>,
    ) -> Result<(), AppError> {
        let mut current = self.document.lock().await;
        let mut next = current.clone();
        if let Some(remote) = remote {
            next.default_remotes.insert(common_dir.to_owned(), remote);
        } else {
            next.default_remotes.remove(common_dir);
        }
        persist(&self.path, &next)?;
        *current = next;
        Ok(())
    }

    pub async fn remember(&self, path: String) -> Result<(), AppError> {
        let mut current = self.document.lock().await;
        let mut next = current.clone();
        next.recent.retain(|item| item.path != path);
        let last_opened_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| storage_error())?
            .as_millis()
            .to_string();
        next.recent.insert(
            0,
            RecentRepository {
                path,
                last_opened_at,
            },
        );
        next.recent.truncate(RECENT_LIMIT);
        persist(&self.path, &next)?;
        *current = next;
        Ok(())
    }

    pub async fn remove(&self, path: &str) -> Result<(), AppError> {
        let mut current = self.document.lock().await;
        let mut next = current.clone();
        next.recent.retain(|item| item.path != path);
        if next.recent.len() != current.recent.len() {
            persist(&self.path, &next)?;
            *current = next;
        }
        Ok(())
    }
}

fn persist(path: &Path, doc: &Document) -> Result<(), AppError> {
    let parent = path.parent().ok_or_else(storage_error)?;
    fs::create_dir_all(parent).map_err(|_| storage_error())?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|_| storage_error())?;
    serde_json::to_writer_pretty(&mut temporary, doc).map_err(|_| storage_error())?;
    temporary.flush().map_err(|_| storage_error())?;
    temporary
        .as_file()
        .sync_all()
        .map_err(|_| storage_error())?;
    temporary.persist(path).map_err(|_| storage_error())?;
    Ok(())
}

fn storage_error() -> AppError {
    AppError::new(ErrorCode::Internal, "preferences.unavailable", true)
}
