// Generated from src-tauri/src/domain/dto.rs. Do not edit by hand.

export type RepoId = string;

export type TaskId = string;

export type ErrorCode = "gitMissing" | "gitPathInvalid" | "gitVersionUnsupported" | "gitVersionUnrecognized" | "gitFailed" | "repositoryInvalid" | "trustRequired" | "directoryNotEmpty" | "branchNameInvalid" | "branchInUse" | "branchUnmerged" | "repositoryClosed" | "pathUnsupported" | "outputLimit" | "timeout" | "worktreeDirty" | "snapshotExpired" | "conflict" | "authentication" | "network" | "nonFastForward" | "hookFailed" | "commitIdentityMissing" | "commitMessageInvalid" | "nothingStaged" | "commitUnconfirmed" | "unknownResult" | "gitLocked" | "taskNotFound" | "cancellationUnsafe" | "cancelled" | "busy" | "internal";

export type AppError = { code: ErrorCode, messageKey: string, details: string | null, retryable: boolean, repoId: RepoId | null, taskId: TaskId | null, };

export type GitInstallation = { version: string, minimumVersion: string, };

export type OpenRepository = { path: string, trusted: boolean, };

export type GitSettings = { gitPath: string | null, initialBranch: string, };

export type RecentRepository = { path: string, lastOpenedAt: string, };

export type HeadState = { "kind": "unborn", reference: string, } | { "kind": "branch", reference: string, oid: string, } | { "kind": "detached", oid: string, };

export type OperationKind = "idle" | "merge" | "rebase" | "revert" | "unsupported";

export type OperationPhase = "inProgress" | "conflicts" | "readyToContinue";

export type OperationState = { kind: OperationKind, phase: OperationPhase | null, };

export type RepoSnapshot = { repoId: RepoId, displayPath: string, worktree: string, gitDir: string, commonDir: string, generation: number, head: HeadState, operation: OperationState, remotes: Array<RemoteSummary> | null, };

export type RemoteSummary = { name: string, fetchUrl: string | null, pushUrl: string | null, default: boolean, lastContactAt: string | null, connection: RemoteConnection, };

export type RemoteConnection = "unknown" | "reachable" | "unreachable" | "authenticationRequired";

export type RemoteEdit = { repoId: RepoId, name: string, action: RemoteEditAction, };

export type RemoteEditAction = { "kind": "add", url: string, } | { "kind": "fetchUrl", url: string, } | { "kind": "pushUrl", url: string, } | { "kind": "remove", impact: RemoteRemovalImpact, } | { "kind": "default" };

export type RemoteRemovalImpact = { branches: Array<string>, trackingRefs: Array<string>, token: string, };

export type LocalStatus = { repository: RepoSnapshot, worktree: StatusSection, staged: StatusSection, };

export type ChangeFiles = { repoId: RepoId, generation: number, action: FileAction, fileIds: Array<string>, confirmed: boolean, };

export type FileAction = "stage" | "unstage" | "discard";

export type StatusSection = { files: Array<FileEntry>, additions: number, deletions: number, unknownCount: number, };

export type FileEntry = { fileId: string, displayPath: string, oldPath: string | null, indexStatus: string, worktreeStatus: string, source: DiffSource, category: FileCategory, additions: number | null, deletions: number | null, };

export type FileCategory = "text" | "binary" | "submodule" | "symlink" | "tooLarge" | "unsupported";

export type ComparisonMode = "mergeBase" | "snapshots";

export type MergeStrategy = "fastForwardOnly" | "allowFastForward" | "mergeCommit";

export type MergeWrite = { repoId: RepoId, generation: number, base: string, baseOid: string, source: string, sourceOid: string, strategy: MergeStrategy, confirmed: boolean, };

export type BranchComparisonRequest = { repoId: RepoId, base: string, compare: string, mode: ComparisonMode, };

export type BranchComparison = { snapshotId: string, baseOid: string, compareOid: string, leftOid: string, mode: ComparisonMode, mergeBases: Array<string>, baseOnly: number, compareOnly: number, baseCommits: Array<string>, compareCommits: Array<string>, changes: StatusSection, };

export type DiffSource = { "kind": "worktree" } | { "kind": "staged" } | { "kind": "commits", base: string, compare: string, } | { "kind": "branches", base: string, compare: string, mode: ComparisonMode, } | { "kind": "preview", planId: string, };

export type DiffRequest = { repoId: RepoId, fileId: string, source: DiffSource, snapshotId: string, };

export type CommitChanges = { repoId: RepoId, generation: number, summary: string, body: string, confirmed: boolean, };

export type CommitResult = { oid: string, };

export type HistoryRow = { oid: string, parents: Array<string>, subject: string, author: string, authoredAt: string, };

export type HistoryCursor = { snapshot: string, offset: number, };

export type HistoryPage = { rows: Array<HistoryRow>, next: HistoryCursor | null, };

export type HistoryDetail = { commit: HistoryRow, authorEmail: string, committer: string, committerEmail: string, committedAt: string, message: string, comparison: CommitComparison, };

export type CommitComparison = { snapshotId: string, changes: StatusSection, };

export type HistoryWrite = { repoId: RepoId, expectedHead: HeadState, generation: number, oid: string, confirmed: boolean, };

export type LocalBranch = { name: string, oid: string, current: boolean, checkedOut: boolean, upstream: string | null, };

export type BranchEdit = { "kind": "create", start: string, } | { "kind": "switch", oid: string, } | { "kind": "delete", oid: string, };

export type BranchWrite = { repoId: RepoId, expectedHead: HeadState, generation: number, name: string, edit: BranchEdit, };

export type HunkChange = { request: DiffRequest, hunkIds: Array<string>, };

export type DiffEndpoint = { label: string, oid: string | null, content: string | null, };

export type DiffHunk = { hunkId: string, oldStart: number, oldCount: number, newStart: number, newCount: number, };

export type DiffResult = { request: DiffRequest, old: DiffEndpoint, new: DiffEndpoint, category: FileCategory, summary: string | null, language: string | null, hunks: Array<DiffHunk>, additions: number | null, deletions: number | null, };

export type RefTip = { reference: string, oid: string | null, };

export type RemoteBranch = { remote: string, source: RefTip, tracking: RefTip | null, online: boolean, observedAt: string, };

export type BranchTracking = { branch: string | null, canSetUpstream: boolean, upstream: string | null, ahead: number | null, behind: number | null, };

export type CachedRemoteBranches = { branches: Array<RemoteBranch>, tracking: BranchTracking, };

export type OnlineRemoteBranches = { branches: Array<RemoteBranch>, observedAt: string, };

export type SetRemoteUpstream = { repoId: RepoId, branch: string, remote: string, reference: string, expectedOid: string, };

export type IntegrationStrategy = "merge" | "rebase" | "fastForwardOnly" | "noFastForward";

export type SyncIntent = { "kind": "fetch" } | { "kind": "pull", strategy: IntegrationStrategy, } | { "kind": "push", expectedRemoteOid: string | null, force: boolean, };

export type SyncPlan = { repoId: RepoId, planId: string, remote: string, source: RefTip, target: RefTip, intent: SyncIntent, generation: number, expiresAt: string, worktreeClean: boolean, ahead: number | null, behind: number | null, };

export type MergePreview = { repoId: RepoId, planId: string, source: RefTip, target: RefTip, generation: number, expiresAt: string, worktreeClean: boolean, strategy: IntegrationStrategy, mergeBases: Array<string>, changedFiles: number | null, additions: number | null, deletions: number | null, conflictPaths: Array<string>, limitation: string | null, };

export type PreviewSummary = { changedFiles: number | null, changedPaths: Array<string>, additions: number | null, deletions: number | null, conflictPaths: Array<string>, limitation: string | null, };

export type ConflictSide = { oid: string, mode: string, label: string, };

export type ConflictFile = { repoId: RepoId, fileId: string, displayPath: string, category: string, conflictVersion: string, base: ConflictSide | null, ours: ConflictSide | null, theirs: ConflictSide | null, };

export type ConflictResolution = { "kind": "text", text: string, } | { "kind": "ours" } | { "kind": "theirs" } | { "kind": "delete" };

export type ConflictDraft = { repoId: RepoId, fileId: string, conflictVersion: string, resolution: ConflictResolution, confirmedBlocks: Array<string>, };

export type TaskKey = { taskId: TaskId, repoId: RepoId, };

export type TaskPhase = "queued" | "preparing" | "writing" | "succeeded" | "failed" | "cancelled" | "conflict" | "partial" | "unknownResult";

export type TaskProgress = { taskId: TaskId, repoId: RepoId, seq: number, phase: TaskPhase, cancellable: boolean, progress: number | null, messageKey: string, error: AppError | null, };

export type RepoDomain = "status" | "changes" | "history" | "refs" | "remotes" | "conflicts";

export type RepoInvalidated = { repoId: RepoId, generation: number, domains: Array<RepoDomain>, };
