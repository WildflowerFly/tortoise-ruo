import { expect, test } from '@playwright/test';

test('remote configuration is local-only and removal requires displaying the impact', async ({ page }) => {
  await page.addInitScript(() => {
    const repo = { repoId: 'repo', worktree: '/local', displayPath: '/local', gitDir: '/local/.git', commonDir: '/local/.git', generation: 1,
      head: { kind: 'unborn', reference: 'refs/heads/main' }, operation: { kind: 'idle', phase: null }, remotes: null };
    let exists = false;
    let preferred = false;
    let upstream = false;
    const impact = { branches: ['main'], trackingRefs: ['refs/remotes/origin/main'], token: 'preview' };
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args?: { request?: { name?: string; action?: { kind?: string; url?: string; impact?: { token?: string } }; branch?: string; reference?: string; expectedOid?: string } }) => {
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
  await expect(online.getByText('refs/heads/server-only')).toHaveCount(0);
  await online.getByRole('button', { name: '查询在线分支' }).click();
  await expect(online.getByText('refs/heads/server-only')).toBeVisible();
  await branches.getByLabel('筛选远程分支').fill('server-only');
  await expect(online.getByText('refs/heads/server-only')).toBeVisible();
  await expect(branches.getByText('没有匹配的本地跟踪分支。')).toBeVisible();
  await expect(branches.getByText('1 / 2')).toBeVisible();
  await page.getByRole('button', { name: '移除远程' }).click();
  await expect(dialog.getByText('refs/remotes/origin/main')).toBeVisible();
  await expect(dialog.getByRole('button', { name: '取消' })).toBeFocused();
  await dialog.getByRole('button', { name: '取消' }).click();
  await expect(page.getByRole('heading', { name: 'origin（默认）' })).toBeVisible();
  await page.getByRole('button', { name: '移除远程' }).click();
  await dialog.getByRole('button', { name: '确认移除' }).click();
  await expect(page.getByText('未配置远程仓库，不能同步。')).toBeVisible();
});
