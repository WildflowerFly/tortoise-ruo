use crate::infra::git::GitError;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq, Hash)]
pub struct RepoId(pub String);

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq, Hash)]
pub struct TaskId(pub String);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ErrorCode {
    GitMissing,
    GitPathInvalid,
    GitVersionUnsupported,
    GitVersionUnrecognized,
    GitFailed,
    RepositoryInvalid,
    TrustRequired,
    DirectoryNotEmpty,
    BranchNameInvalid,
    BranchInUse,
    BranchUnmerged,
    RepositoryClosed,
    PathUnsupported,
    OutputLimit,
    Timeout,
    WorktreeDirty,
    SnapshotExpired,
    Conflict,
    Authentication,
    Network,
    NonFastForward,
    HookFailed,
    CommitIdentityMissing,
    CommitMessageInvalid,
    NothingStaged,
    CommitUnconfirmed,
    UnknownResult,
    GitLocked,
    TaskNotFound,
    CancellationUnsafe,
    Cancelled,
    Busy,
    Internal,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: ErrorCode,
    pub message_key: String,
    pub details: Option<String>,
    pub retryable: bool,
    pub repo_id: Option<RepoId>,
    pub task_id: Option<TaskId>,
}

impl AppError {
    pub fn new(code: ErrorCode, key: &str, retryable: bool) -> Self {
        Self {
            code,
            message_key: key.to_owned(),
            details: None,
            retryable,
            repo_id: None,
            task_id: None,
        }
    }
    pub fn for_repo(mut self, id: &RepoId) -> Self {
        self.repo_id = Some(id.clone());
        self
    }
    pub fn for_task(mut self, key: &TaskKey) -> Self {
        self.task_id = Some(key.task_id.clone());
        self.repo_id = Some(key.repo_id.clone());
        self
    }
}

impl From<GitError> for AppError {
    fn from(error: GitError) -> Self {
        use ErrorCode::*;
        let (code, message, retryable) = match error {
            GitError::Missing => (GitMissing, "git.missing", false),
            GitError::InvalidExecutable => (GitPathInvalid, "git.pathInvalid", false),
            GitError::VersionUnsupported => {
                (GitVersionUnsupported, "git.versionUnsupported", false)
            }
            GitError::VersionUnrecognized => {
                (GitVersionUnrecognized, "git.versionUnrecognized", false)
            }
            GitError::InvalidDirectory => (RepositoryInvalid, "repo.invalid", false),
            GitError::InvalidPath => (PathUnsupported, "repo.pathUnsupported", false),
            GitError::Timeout => (Timeout, "git.timeout", true),
            GitError::OutputLimit => (OutputLimit, "git.outputLimit", false),
            GitError::Io | GitError::Failed(_) => (GitFailed, "git.failed", true),
        };
        Self::new(code, message, retryable)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitInstallation {
    pub version: String,
    pub minimum_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OpenRepository {
    pub path: String,
    pub trusted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitSettings {
    pub git_path: Option<String>,
    pub initial_branch: String,
}

impl Default for GitSettings {
    fn default() -> Self {
        Self {
            git_path: None,
            initial_branch: "main".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecentRepository {
    pub path: String,
    pub last_opened_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HeadState {
    Unborn { reference: String },
    Branch { reference: String, oid: String },
    Detached { oid: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum OperationKind {
    Idle,
    Merge,
    Rebase,
    Revert,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum OperationPhase {
    InProgress,
    Conflicts,
    ReadyToContinue,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OperationState {
    pub kind: OperationKind,
    pub phase: Option<OperationPhase>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoSnapshot {
    pub repo_id: RepoId,
    pub display_path: String,
    pub worktree: String,
    pub git_dir: String,
    pub common_dir: String,
    pub generation: u32,
    pub head: HeadState,
    pub operation: OperationState,
    pub remotes: Option<Vec<RemoteSummary>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEdit {
    pub repo_id: RepoId,
    pub name: String,
    pub action: RemoteEditAction,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RemoteEditAction {
    Add { url: String },
    FetchUrl { url: String },
    PushUrl { url: String },
    Remove { impact: RemoteRemovalImpact },
    Default,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRemovalImpact {
    pub branches: Vec<String>,
    pub tracking_refs: Vec<String>,
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSummary {
    pub name: String,
    pub fetch_url: Option<String>,
    pub push_url: Option<String>,
    pub default: bool,
    pub last_contact_at: Option<String>,
    pub connection: RemoteConnection,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RemoteConnection {
    Unknown,
    Reachable,
    Unreachable,
    AuthenticationRequired,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LocalStatus {
    pub repository: RepoSnapshot,
    pub worktree: StatusSection,
    pub staged: StatusSection,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChangeFiles {
    pub repo_id: RepoId,
    pub generation: u32,
    pub action: FileAction,
    pub file_ids: Vec<String>,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FileAction {
    Stage,
    Unstage,
    Discard,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StatusSection {
    pub files: Vec<FileEntry>,
    pub additions: u32,
    pub deletions: u32,
    pub unknown_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub file_id: String,
    pub display_path: String,
    pub old_path: Option<String>,
    pub index_status: String,
    pub worktree_status: String,
    pub source: DiffSource,
    pub category: FileCategory,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FileCategory {
    Text,
    Binary,
    Submodule,
    Symlink,
    TooLarge,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ComparisonMode {
    MergeBase,
    Snapshots,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MergeWrite {
    pub repo_id: RepoId,
    pub generation: u32,
    pub base: String,
    pub base_oid: String,
    pub source: String,
    pub source_oid: String,
    pub strategy: MergeStrategy,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MergeStrategy {
    FastForwardOnly,
    AllowFastForward,
    MergeCommit,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BranchComparisonRequest {
    pub repo_id: RepoId,
    pub base: String,
    pub compare: String,
    pub mode: ComparisonMode,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BranchComparison {
    pub snapshot_id: String,
    pub base_oid: String,
    pub compare_oid: String,
    pub left_oid: String,
    pub mode: ComparisonMode,
    pub merge_bases: Vec<String>,
    pub base_only: u32,
    pub compare_only: u32,
    pub base_commits: Vec<String>,
    pub compare_commits: Vec<String>,
    pub changes: StatusSection,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DiffSource {
    Worktree,
    Staged,
    Commits {
        base: String,
        compare: String,
    },
    Branches {
        base: String,
        compare: String,
        mode: ComparisonMode,
    },
    Preview {
        #[serde(rename = "planId")]
        plan_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DiffRequest {
    pub repo_id: RepoId,
    pub file_id: String,
    pub source: DiffSource,
    pub snapshot_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CommitChanges {
    pub repo_id: RepoId,
    pub generation: u32,
    pub summary: String,
    pub body: String,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    pub oid: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub authored_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCursor {
    pub snapshot: String,
    pub offset: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub rows: Vec<HistoryRow>,
    pub next: Option<HistoryCursor>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDetail {
    pub commit: HistoryRow,
    pub author_email: String,
    pub committer: String,
    pub committer_email: String,
    pub committed_at: String,
    pub message: String,
    pub comparison: CommitComparison,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CommitComparison {
    pub snapshot_id: String,
    pub changes: StatusSection,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LocalBranch {
    pub name: String,
    pub oid: String,
    pub current: bool,
    pub checked_out: bool,
    pub upstream: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum BranchEdit {
    Create { start: String },
    Switch { oid: String },
    Delete { oid: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BranchWrite {
    pub repo_id: RepoId,
    pub expected_head: HeadState,
    pub generation: u32,
    pub name: String,
    pub edit: BranchEdit,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HistoryWrite {
    pub repo_id: RepoId,
    pub expected_head: HeadState,
    pub generation: u32,
    pub oid: String,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CommitResult {
    pub oid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HunkChange {
    pub request: DiffRequest,
    pub hunk_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DiffEndpoint {
    pub label: String,
    pub oid: Option<String>,
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub hunk_id: String,
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DiffResult {
    pub request: DiffRequest,
    pub old: DiffEndpoint,
    pub new: DiffEndpoint,
    pub category: FileCategory,
    pub summary: Option<String>,
    pub language: Option<String>,
    pub hunks: Vec<DiffHunk>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RefTip {
    pub reference: String,
    pub oid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BranchTracking {
    pub branch: Option<String>,
    pub can_set_upstream: bool,
    pub upstream: Option<String>,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OnlineRemoteBranches {
    pub branches: Vec<RemoteBranch>,
    pub observed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CachedRemoteBranches {
    pub branches: Vec<RemoteBranch>,
    pub tracking: BranchTracking,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SetRemoteUpstream {
    pub repo_id: RepoId,
    pub branch: String,
    pub remote: String,
    pub reference: String,
    pub expected_oid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBranch {
    pub remote: String,
    pub source: RefTip,
    pub tracking: Option<RefTip>,
    pub online: bool,
    pub observed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum IntegrationStrategy {
    Merge,
    Rebase,
    FastForwardOnly,
    NoFastForward,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SyncIntent {
    Fetch,
    Pull {
        strategy: IntegrationStrategy,
    },
    Push {
        #[serde(rename = "expectedRemoteOid")]
        expected_remote_oid: Option<String>,
        force: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlan {
    pub repo_id: RepoId,
    pub plan_id: String,
    pub remote: String,
    pub source: RefTip,
    pub target: RefTip,
    pub intent: SyncIntent,
    pub generation: u32,
    pub expires_at: String,
    pub worktree_clean: bool,
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSummary {
    pub changed_files: Option<u32>,
    pub changed_paths: Vec<String>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub conflict_paths: Vec<String>,
    pub limitation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MergePreview {
    pub repo_id: RepoId,
    pub plan_id: String,
    pub source: RefTip,
    pub target: RefTip,
    pub generation: u32,
    pub expires_at: String,
    pub worktree_clean: bool,
    pub strategy: IntegrationStrategy,
    pub merge_bases: Vec<String>,
    pub changed_files: Option<u32>,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
    pub conflict_paths: Vec<String>,
    pub limitation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConflictSide {
    pub oid: String,
    pub mode: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFile {
    pub repo_id: RepoId,
    pub file_id: String,
    pub display_path: String,
    pub category: String,
    pub conflict_version: String,
    pub base: Option<ConflictSide>,
    pub ours: Option<ConflictSide>,
    pub theirs: Option<ConflictSide>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConflictResolution {
    Text { text: String },
    Ours,
    Theirs,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ConflictDraft {
    pub repo_id: RepoId,
    pub file_id: String,
    pub conflict_version: String,
    pub resolution: ConflictResolution,
    pub confirmed_blocks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TaskKey {
    pub task_id: TaskId,
    pub repo_id: RepoId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TaskPhase {
    Queued,
    Preparing,
    Writing,
    Succeeded,
    Failed,
    Cancelled,
    Conflict,
    Partial,
    UnknownResult,
}

impl TaskPhase {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded
                | Self::Failed
                | Self::Cancelled
                | Self::Conflict
                | Self::Partial
                | Self::UnknownResult
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TaskProgress {
    pub task_id: TaskId,
    pub repo_id: RepoId,
    pub seq: u32,
    pub phase: TaskPhase,
    pub cancellable: bool,
    pub progress: Option<u8>,
    pub message_key: String,
    pub error: Option<AppError>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RepoDomain {
    Status,
    Changes,
    History,
    Refs,
    Remotes,
    Conflicts,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RepoInvalidated {
    pub repo_id: RepoId,
    pub generation: u32,
    pub domains: Vec<RepoDomain>,
}

pub fn typescript_contract() -> String {
    macro_rules! declaration_list {
        ($($ty:ty),+ $(,)?) => { [$(format!("export {}\n", <$ty as TS>::decl())),+] };
    }
    let declarations = declaration_list![
        RepoId,
        TaskId,
        ErrorCode,
        AppError,
        GitInstallation,
        OpenRepository,
        GitSettings,
        RecentRepository,
        HeadState,
        OperationKind,
        OperationPhase,
        OperationState,
        RepoSnapshot,
        RemoteSummary,
        RemoteConnection,
        RemoteEdit,
        RemoteEditAction,
        RemoteRemovalImpact,
        LocalStatus,
        ChangeFiles,
        FileAction,
        StatusSection,
        FileEntry,
        FileCategory,
        ComparisonMode,
        MergeStrategy,
        MergeWrite,
        BranchComparisonRequest,
        BranchComparison,
        DiffSource,
        DiffRequest,
        CommitChanges,
        CommitResult,
        HistoryRow,
        HistoryCursor,
        HistoryPage,
        HistoryDetail,
        CommitComparison,
        HistoryWrite,
        LocalBranch,
        BranchEdit,
        BranchWrite,
        HunkChange,
        DiffEndpoint,
        DiffHunk,
        DiffResult,
        RefTip,
        RemoteBranch,
        BranchTracking,
        CachedRemoteBranches,
        OnlineRemoteBranches,
        SetRemoteUpstream,
        IntegrationStrategy,
        SyncIntent,
        SyncPlan,
        MergePreview,
        PreviewSummary,
        ConflictSide,
        ConflictFile,
        ConflictResolution,
        ConflictDraft,
        TaskKey,
        TaskPhase,
        TaskProgress,
        RepoDomain,
        RepoInvalidated,
    ];
    "// Generated from src-tauri/src/domain/dto.rs. Do not edit by hand.\n\n".to_owned()
        + &declarations.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn git_errors_serialize_only_safe_data() {
        let result = serde_json::to_value(AppError::from(GitError::Failed(Some(128)))).unwrap();
        assert_eq!(
            result,
            serde_json::json!({"code":"gitFailed","messageKey":"git.failed","details":null,"retryable":true,"repoId":null,"taskId":null})
        );
    }
}
