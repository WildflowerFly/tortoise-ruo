import { expect, test } from '@playwright/test';

test('local branch screen shows worktree occupancy and confirms pinned deletion', async ({ page }, testInfo) => {
  await page.addInitScript(() => {
    const main = 'a'.repeat(40), topic = 'b'.repeat(40);
    const repo = { repoId: 'branches', worktree: '/repo', displayPath: '/repo', generation: 7, head: { kind: 'branch', reference: 'refs/heads/main', oid: main }, operation: { kind: 'idle', phase: null } };
    const empty = { files: [], additions: 0, deletions: 0, unknownCount: 0 };
    let branches = [
      { name: 'main', oid: main, current: true, checkedOut: true, upstream: 'refs/remotes/origin/main' },
      { name: 'linked', oid: main, current: false, checkedOut: true, upstream: null },
      { name: 'topic', oid: topic, current: false, checkedOut: false, upstream: null },
    ];
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args?: { request?: { name: string; generation: number; edit: { kind: string; oid?: string; start?: string } } }) => {
      switch (command) {
        case 'get_settings': return { gitPath: null, initialBranch: 'main' };
        case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
        case 'get_recent_repositories': return [];
        case 'shell_ready': return;
        case 'open_repository': return repo;
        case 'get_local_status': return { repository: repo, worktree: empty, staged: empty };
        case 'get_local_branches': return branches;
        case 'edit_local_branch': {
          const request = args?.request;
          if (request?.generation !== 7) throw new Error('unbound generation');
          if (request.edit.kind === 'delete' && request.name === 'topic' && request.edit.oid === topic) {
            branches = branches.filter(branch => branch.name !== 'topic'); return;
          }
          if (request.edit.kind === 'create' && request.name === 'new-branch' && request.edit.start === main) {
            branches = [...branches, { name: request.name, oid: main, current: false, checkedOut: false, upstream: null }]; return;
          }
          throw new Error('unexpected branch edit');
        }
        default: throw new Error(command);
      }
    } } });
  });
  await page.goto('/');
  await page.getByRole('button', { name: '打开仓库', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('目录', { exact: true }).fill('/repo');
  await dialog.getByLabel('我信任此目录').check();
  await dialog.getByRole('button', { name: '确认打开' }).click();
  await page.getByRole('button', { name: '分支', exact: true }).click();
  await expect(page.getByText(/已在其他工作树检出/)).toBeVisible();
  await expect(page.getByRole('button', { name: '切换到 linked' })).toBeDisabled();
  await expect(page.getByRole('button', { name: '删除 main' })).toBeDisabled();
  await page.getByRole('button', { name: '删除 topic' }).click();
  await expect(dialog.getByRole('button', { name: '取消' })).toBeFocused();
  await page.screenshot({ path: testInfo.outputPath('local-branch-delete.png') });
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: '删除 topic' })).toBeFocused();
  await page.getByRole('button', { name: '删除 topic' }).click();
  await dialog.getByRole('button', { name: '确认删除' }).click();
  await expect(page.getByText('已删除分支 topic。')).toBeVisible();
  await expect(page.getByRole('button', { name: '删除 topic' })).toHaveCount(0);
  await page.getByLabel('分支名').fill('new-branch');
  await page.getByRole('button', { name: '创建分支' }).click();
  await expect(page.getByRole('button', { name: '切换到 new-branch' })).toBeVisible();
});
