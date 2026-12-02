import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { GitInstallation, OpenRepository, RepoId, RepoInvalidated, RepoSnapshot, TaskKey, TaskProgress } from './dto';

export const ipc = {
  checkGit: () => invoke<GitInstallation>('check_git_installation'),
  openRepository: (request: OpenRepository) => invoke<RepoSnapshot>('open_repository', { request }),
  closeRepository: (repoId: RepoId) => invoke<void>('close_repository', { repoId }),
  repositoryStatus: (repoId: RepoId) => invoke<RepoSnapshot>('get_repository_status', { repoId }),
  startProbe: (repoId: RepoId) => invoke<TaskKey>('start_repository_probe', { repoId }),
  getOperation: (key: TaskKey) => invoke<TaskProgress>('get_task', { key }),
  cancelOperation: (key: TaskKey) => invoke<TaskProgress>('cancel_task', { key }),
  onProgress: (receive: (update: TaskProgress) => void) => listen<TaskProgress>('task-progress', ({ payload }) => receive(payload)),
  onInvalidated: (receive: (update: RepoInvalidated) => void) => listen<RepoInvalidated>('repo-invalidated', ({ payload }) => receive(payload)),
  onResync: (recover: () => void) => listen('task-resync', recover),
};
