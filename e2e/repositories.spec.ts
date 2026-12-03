import { expect, test } from '@playwright/test';

test('repository form confirms trust, keeps the active repository on failed switch, and removes only recents', async ({ page }) => {
  await page.addInitScript(() => {
    const path = '/dev/仓库 有空格';
    let recent: { path: string; lastOpenedAt: string }[] = [];
    let committed = false;
    let discarded = false;
    function repository() {
      return { worktree: path, displayPath: path, repoId: 'r1', gitDir: path + '/.git', commonDir: path + '/.git', generation: 1,
        head: committed ? { kind: 'branch', reference: 'refs/heads/updated', oid: 'a'.repeat(40) } : { kind: 'unborn', reference: 'refs/heads/main' },
        remotes: null, operation: { kind: 'idle', phase: null } };
    }
    Object.assign(window, {
      mockExternalCommit: () => { committed = true; },
      isTauri: true,
      __TAURI_INTERNALS__: { invoke: async (command: string, args?: { request?: { path?: string; trusted?: boolean; action?: string; confirmed?: boolean; fileIds?: string[] } }) => {
        switch (command) {
          case 'get_settings': return { gitPath: null, initialBranch: 'main' };
          case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
          case 'get_recent_repositories': return recent;
          case 'remove_recent_repository': recent = []; return;
          case 'pick_repository_directory': return path;
          case 'shell_ready': case 'close_repository': return;
          case 'get_local_status': {
            const files = committed ? [] : [{ fileId: 'file', displayPath: 'example.txt', indexStatus: 'M', worktreeStatus: 'M', oldPath: null, additions: 1, deletions: 0 }];
            const section = { files, additions: files.length, deletions: 0, unknownCount: 0 };
            return { repository: repository(), worktree: discarded ? { ...section, files: [] } : section, staged: section };
          }
          case 'change_local_files': {
            if (args?.request?.action !== 'discard' || !args.request.confirmed || args.request.fileIds?.join(',') !== 'file') throw new Error('Invalid discard');
            discarded = true;
            return;
          }
          case 'open_repository':
            if (args?.request?.path !== path || !args.request.trusted) throw { messageKey: 'repo.invalid' };
            recent = [{ path, lastOpenedAt: '1' }];
            return repository();
          default: throw new Error('Unexpected IPC: ' + command);
        }
      } },
    });
  });
  await page.goto('/');
  await page.getByRole('button', { name: '打开仓库', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: '选择目录' }).click();
  await expect(dialog.getByLabel('目录', { exact: true })).toHaveValue('/dev/仓库 有空格');
  await expect(dialog.getByRole('button', { name: '确认打开' })).toBeDisabled();
  await dialog.getByLabel('我信任此目录').check();
  await dialog.getByRole('button', { name: '确认打开' }).click();
  await expect(page.getByText('空仓库，尚无提交')).toBeVisible();
  await page.getByRole('button', { name: '切换仓库' }).click();
  await dialog.getByLabel('目录', { exact: true }).fill('/dev/missing');
  await dialog.getByLabel('我信任此目录').check();
  await dialog.getByRole('button', { name: '确认打开' }).click();
  await expect(dialog.getByRole('alert')).toContainText('不是有效');
  await dialog.getByRole('button', { name: '取消' }).click();
  await expect(page.getByText('空仓库，尚无提交')).toBeVisible();
  await page.getByRole('button', { name: /移除最近记录/ }).click();
  await expect(page.getByText('没有最近记录')).toBeVisible();
  await expect(page.getByText('空仓库，尚无提交')).toBeVisible();
  await page.getByRole('button', { name: '文件变更', exact: true }).click();
  for (const area of ['工作区', '暂存区']) {
    await expect(page.getByRole('region', { name: area }).getByText('example.txt')).toBeVisible();
  }
  await page.getByRole('searchbox', { name: '搜索文件' }).fill('does-not-match');
  await expect(page.getByText('没有符合筛选的文件')).toHaveCount(2);
  await page.getByRole('searchbox', { name: '搜索文件' }).clear();
  await page.getByLabel('状态', { exact: true }).selectOption('D');
  await expect(page.getByText('没有符合筛选的文件')).toHaveCount(2);
  await page.getByLabel('状态', { exact: true }).selectOption('');
  const discard = page.getByRole('button', { name: '丢弃 example.txt' });
  await discard.click();
  await expect(dialog.getByRole('button', { name: '取消' })).toBeFocused();
  await dialog.getByRole('button', { name: '取消' }).click();
  await expect(discard).toBeFocused();
  await discard.click();
  await dialog.getByRole('button', { name: '确认丢弃' }).click();
  await expect(page.getByRole('region', { name: '工作区' }).getByText('没有变更')).toBeVisible();
  await expect(page.getByRole('region', { name: '暂存区' }).getByText('example.txt')).toBeVisible();
  await page.evaluate(() => Reflect.get(window, 'mockExternalCommit')());
  await page.getByRole('button', { name: '刷新', exact: true }).click();
  await expect(page.getByText('没有变更', { exact: true })).toHaveCount(2);
  await page.getByRole('button', { name: '仓库', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'updated', exact: true })).toBeVisible();
  await page.getByRole('button', { name: '关闭仓库' }).click();
  await expect(page.getByText('尚未打开仓库')).toBeVisible();
});
