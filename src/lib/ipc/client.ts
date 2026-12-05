import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { PreviewSummary } from './dto';
import type { BranchComparison, BranchComparisonRequest, CachedRemoteBranches, SetRemoteUpstream, ChangeFiles, CommitChanges, CommitResult, DiffRequest, DiffResult, GitInstallation, GitSettings, HunkChange, LocalStatus, OpenRepository, RecentRepository, RemoteEdit, RemoteRemovalImpact, RemoteSummary, RepoId, RepoInvalidated, RepoSnapshot, TaskKey, TaskProgress } from './dto';

export const ipc = {
  remoteBranches: (repoId: RepoId, remote: string) => invoke<CachedRemoteBranches>('get_remote_branches', { repoId, remote }),
  setRemoteUpstream: (request: SetRemoteUpstream) => invoke<void>('set_remote_upstream', { request }),
  remotes: (repoId: RepoId) => invoke<RemoteSummary[]>('get_remotes', { repoId }),
  previewRemoteRemoval: (repoId: RepoId, name: string) => invoke<RemoteRemovalImpact>('preview_remote_removal', { repoId, name }),
  editRemote: (request: RemoteEdit) => invoke<void>('edit_remote', { request }),
  checkGit: () => invoke<GitInstallation>('check_git_installation'),
  getSettings: () => invoke<GitSettings>('get_settings'),
  updateSettings: (settings: GitSettings) => invoke<GitSettings>('update_settings', { settings }),
  recentRepositories: () => invoke<RecentRepository[]>('get_recent_repositories'),
  removeRecent: (path: string) => invoke<void>('remove_recent_repository', { path }),
  pickDirectory: () => invoke<string | null>('pick_repository_directory'),
  createRepository: (request: OpenRepository) => invoke<RepoSnapshot>('create_repository', { request }),
  openRepository: (request: OpenRepository) => invoke<RepoSnapshot>('open_repository', { request }),
  closeRepository: (repoId: RepoId) => invoke<void>('close_repository', { repoId }),
  repositoryStatus: (repoId: RepoId) => invoke<RepoSnapshot>('get_repository_status', { repoId }),
  localStatus: (repoId: RepoId) => invoke<LocalStatus>('get_local_status', { repoId }),
  previewBranchMerge: (request: BranchComparisonRequest, baseOid: string, compareOid: string) => invoke<PreviewSummary>('preview_branch_merge', { request, baseOid, compareOid }),
  comparisonRefs: (repoId: RepoId) => invoke<string[]>('get_comparison_refs', { repoId }),
  compareBranches: (request: BranchComparisonRequest) => invoke<BranchComparison>('compare_branches', { request }),
  diff: (request: DiffRequest) => invoke<DiffResult>('get_diff', { request }),
  commit: (request: CommitChanges, amend: boolean) => invoke<CommitResult>(amend ? 'amend_commit' : 'commit_changes', { request }),
  changeHunks: (change: HunkChange) => invoke<void>('change_local_hunks', { change }),
  changeFiles: (request: ChangeFiles) => invoke<void>('change_local_files', { request }),
  openFile: (repoId: RepoId, fileId: string, reveal: boolean) => invoke<void>('open_local_file', { repoId, fileId, reveal }),
  startProbe: (repoId: RepoId) => invoke<TaskKey>('start_repository_probe', { repoId }),
  getOperation: (key: TaskKey) => invoke<TaskProgress>('get_task', { key }),
  cancelOperation: (key: TaskKey) => invoke<TaskProgress>('cancel_task', { key }),
  onProgress: (receive: (update: TaskProgress) => void) => listen<TaskProgress>('task-progress', ({ payload }) => receive(payload)),
  onInvalidated: (receive: (update: RepoInvalidated) => void) => listen<RepoInvalidated>('repo-invalidated', ({ payload }) => receive(payload)),
  onResync: (recover: () => void) => listen('task-resync', recover),
};
