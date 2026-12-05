import { expect, test } from '@playwright/test';

test('remote configuration is local-only and removal requires displaying the impact', async ({ page }) => {
  await page.addInitScript(() => {
    const repo = { repoId: 'repo', worktree: '/local', displayPath: '/local', gitDir: '/local/.git', commonDir: '/local/.git', generation: 1,
      head: { kind: 'unborn', reference: 'refs/heads/main' }, operation: { kind: 'idle', phase: null }, remotes: null };
    let exists = false;
    let preferred = false;
    let upstream = false;
    const impact = { branches: ['main'], trackingRefs: ['refs/remotes/origin/main'], token: 'preview' };
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args?: { remote?: string; source?: string | null; key?: { taskId: string }; request?: { name?: string; action?: { kind?: string; url?: string; impact?: { token?: string } }; branch?: string; reference?: string; expectedOid?: string } }) => {
      switch (command) {
        case 'get_settings': return { gitPath: null, initialBranch: 'main' };
        case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
        case 'get_recent_repositories': return [];
        case 'shell_ready': return;
        case 'open_repository': return repo;
        case 'get_local_status': {
          const section = { files: [], additions: 0, deletions: 0, unknownCount: 0 };
          return { repository: repo, worktree: section, staged: section };
        }
        case 'get_remotes': return exists ? [{ name: 'origin', fetchUrl: 'https://example.invalid/…', pushUrl: 'ssh://example.invalid/…', default: preferred, connection: 'unknown', lastContactAt: null }] : [];
        case 'get_remote_branches': return {
          branches: [{ remote: 'origin', source: { reference: 'refs/heads/topic', oid: 'abc' }, tracking: { reference: 'refs/remotes/origin/topic', oid: 'abc' }, online: false, observedAt: '1760000000000' }],
          tracking: { branch: 'main', canSetUpstream: true, upstream: upstream ? 'refs/remotes/origin/topic' : null, ahead: upstream ? 1 : null, behind: upstream ? 2 : null },
        };
        case 'query_remote_branches': return { observedAt: '1760000000000', branches: [{ remote: 'origin', source: { reference: 'refs/heads/server-only', oid: 'a'.repeat(40) }, tracking: null, online: true, observedAt: '1760000000000' }] };
        case 'start_remote_fetch': {
          if (args?.remote !== 'origin' || args.source !== 'refs/heads/server-only') throw new Error('Unexpected fetch');
          return { taskId: 'fetch', repoId: 'repo' };
        }
        case 'get_task': {
          if (args?.key?.taskId !== 'fetch') throw new Error('Unexpected operation');
          return { taskId: 'fetch', repoId: 'repo', phase: 'succeeded', cancellable: false };
        }
        case 'set_remote_upstream': {
          if (args?.request?.branch !== 'main' || args.request.reference !== 'refs/heads/topic' || args.request.expectedOid !== 'abc') throw new Error('Unexpected upstream');
          upstream = true; return;
        }
        case 'preview_remote_removal': return impact;
        case 'edit_remote': {
          const action = args?.request?.action;
          if (args?.request?.name !== 'origin') throw new Error('Unexpected remote');
          if (action?.kind === 'add' && action.url === 'https://example.invalid/repo') { exists = true; return; }
          if (action?.kind === 'default') { preferred = true; return; }
          if (action?.kind === 'remove' && action.impact?.token === impact.token) { exists = false; return; }
          throw new Error('Unexpected edit');
        }
        default: throw new Error('Unexpected IPC: ' + command);
      }
    } } });
  });
  await page.goto('/');
  await page.getByRole('button', { name: '打开仓库', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('目录', { exact: true }).fill('/local');
  await dialog.getByLabel('我信任此目录').check();
  await dialog.getByRole('button', { name: '确认打开' }).click();
  await page.getByRole('button', { name: '远程', exact: true }).click();
  await expect(page.getByText('未配置远程仓库，不能同步。')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Fetch', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: '新增远程' }).click();
  await page.getByLabel('远程名称').fill('origin');
  await page.getByLabel('新地址').fill('https://example.invalid/repo');
  await page.getByRole('button', { name: '保存远程配置' }).click();
  await expect(page.getByText('https://example.invalid/…')).toBeVisible();
  await expect(page.getByText('ssh://example.invalid/…')).toBeVisible();
  await page.getByRole('button', { name: '设为默认' }).click();
  await expect(page.getByRole('heading', { name: 'origin（默认）' })).toBeVisible();
  const branches = page.getByRole('region', { name: '远程跟踪分支 origin' });
  await expect(branches.getByText('未知 / 未知')).toBeVisible();
  await branches.getByLabel('筛选远程分支').fill('missing');
  await expect(branches.getByText('没有匹配的本地跟踪分支。')).toBeVisible();
  await branches.getByLabel('筛选远程分支').clear();
  await branches.getByRole('button', { name: '将当前分支的上游设为 refs/heads/topic' }).click();
  await expect(branches.getByText('1 / 2')).toBeVisible();
  const online = branches.getByRole('region', { name: '在线分支' });
  const onlineBranch = online.getByText('refs/heads/server-only', { exact: true });
  await expect(onlineBranch).toHaveCount(0);
  await online.getByRole('button', { name: '查询在线分支' }).click();
  await expect(onlineBranch).toBeVisible();
  await branches.getByLabel('筛选远程分支').fill('server-only');
  await expect(onlineBranch).toBeVisible();
  await expect(branches.getByText('没有匹配的本地跟踪分支。')).toBeVisible();
  await expect(branches.getByText('1 / 2')).toBeVisible();
  await online.getByRole('button', { name: 'Fetch refs/heads/server-only' }).click();
  await expect(page.getByText('origin：已完成')).toBeVisible();
  await page.getByRole('button', { name: '移除远程' }).click();
  await expect(dialog.getByText('refs/remotes/origin/main')).toBeVisible();
  await expect(dialog.getByRole('button', { name: '取消' })).toBeFocused();
  await dialog.getByRole('button', { name: '取消' }).click();
  await expect(page.getByRole('heading', { name: 'origin（默认）' })).toBeVisible();
  await page.getByRole('button', { name: '移除远程' }).click();
  await dialog.getByRole('button', { name: '确认移除' }).click();
  await expect(page.getByText('未配置远程仓库，不能同步。')).toBeVisible();
});


test('Refresh stays local; Fetch all reports partial completion and can cancel queued work', async ({ page }) => {
  await page.addInitScript(() => {
    const repo = { repoId: 'repo', worktree: '/local', displayPath: '/local', generation: 1,
      head: { kind: 'unborn', reference: 'refs/heads/main' }, operation: { kind: 'idle', phase: null } };
    const section = { files: [], additions: 0, deletions: 0, unknownCount: 0 };
    let starts = 0;
    let cancelled = false;
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args?: { remote?: string; source?: string | null; key?: { taskId: string }; }) => {
      switch (command) {
        case 'get_settings': return { gitPath: null, initialBranch: 'main' };
        case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
        case 'get_recent_repositories': return [];
        case 'shell_ready': return;
        case 'open_repository': return repo;
        case 'get_local_status': return { repository: repo, worktree: section, staged: section };
        case 'get_remotes': return ['alpha', 'beta'].map(name => ({ name, fetchUrl: 'https://example.invalid/…', default: false, connection: 'unknown' }));
        case 'get_remote_branches': return { branches: [], tracking: {} };
        case 'start_remote_fetch': {
          if (args?.source !== null) throw new Error('Expected all branches');
          starts++;
          return { taskId: starts + ':' + args.remote, repoId: 'repo' };
        }
        case 'get_task': {
          const id = args?.key?.taskId;
          if (id === '1:alpha') return { phase: 'succeeded', cancellable: false };
          if (id === '2:beta') return { phase: 'failed', cancellable: false, error: { code: 'network' } };
          if (id === '3:alpha') return { phase: cancelled ? 'cancelled' : 'queued', cancellable: !cancelled };
          throw new Error('Unexpected operation');
        }
        case 'cancel_task': { cancelled = args?.key?.taskId === '3:alpha'; return; }
        default: throw new Error(command);
      }
    } } });
  });
  await page.goto('/');
  await page.getByRole('button', { name: '打开仓库', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('目录', { exact: true }).fill('/local');
  await dialog.getByLabel('我信任此目录').check();
  await dialog.getByRole('button', { name: '确认打开' }).click();
  await page.getByRole('button', { name: '远程', exact: true }).click();
  await page.getByRole('button', { name: '刷新本地配置' }).click();
  const fetchAll = page.getByRole('button', { name: 'Fetch 全部远程' });
  await fetchAll.click();
  await expect(page.getByText('alpha：已完成')).toBeVisible();
  await expect(page.getByText('beta：网络连接失败')).toBeVisible();
  await fetchAll.click();
  await expect(page.getByText('alpha：排队中')).toBeVisible();
  await page.getByRole('button', { name: '取消安全阶段' }).click();
  await expect(page.getByText('alpha：已取消')).toBeVisible();
  await expect(page.getByText('beta：未开始（已取消）')).toBeVisible();
});
