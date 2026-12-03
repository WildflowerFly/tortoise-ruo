import { expect, test } from '@playwright/test';

test('repository form confirms trust, keeps the active repository on failed switch, and removes only recents', async ({ page }) => {
  await page.addInitScript(() => {
    const path = '/dev/仓库 有空格';
    let recent: { path: string; lastOpenedAt: string }[] = [];
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: { invoke: async (command: string, args?: { request?: { path: string; trusted: boolean } }) => {
        switch (command) {
          case 'get_settings': return { gitPath: null, initialBranch: 'main' };
          case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
          case 'get_recent_repositories': return recent;
          case 'remove_recent_repository': recent = []; return;
          case 'pick_repository_directory': return path;
          case 'shell_ready': case 'close_repository': return;
          case 'open_repository':
            if (args?.request?.path !== path || !args.request.trusted) throw { messageKey: 'repo.invalid' };
            recent = [{ path, lastOpenedAt: '1' }];
            return { worktree: path, displayPath: path, repoId: 'r1', gitDir: path + '/.git', commonDir: path + '/.git', generation: 1, head: { kind: 'unborn', reference: 'refs/heads/main' }, remotes: null, operation: { kind: 'idle', phase: null } };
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
  await page.getByRole('button', { name: '关闭仓库' }).click();
  await expect(page.getByText('尚未打开仓库')).toBeVisible();
});
