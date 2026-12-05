import { expect, test } from '@playwright/test';

test('history loads another page, compares two commits and warns before detaching HEAD', async ({ page }, testInfo) => {
  await page.addInitScript(() => {
    const a = 'a'.repeat(40), b = 'b'.repeat(40);
    const head = { kind: 'branch', reference: 'refs/heads/main', oid: a };
    const repo = { repoId: 'history', worktree: '/repo', displayPath: '/repo', head, generation: 5, operation: { kind: 'idle', phase: null } };
    const changes = { files: [], additions: 0, deletions: 0, unknownCount: 0 };
    const row = { oid: a, parents: [b], subject: '当前提交', author: 'Lin', authoredAt: '2026-10-03T00:00:00Z' };
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args?: { cursor?: { offset: number }; base?: string; compare?: string; request?: { confirmed: boolean; oid: string; generation: number } }) => {
      switch (command) {
        case 'get_settings': return { gitPath: null, initialBranch: 'main' };
        case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
        case 'get_recent_repositories': return [];
        case 'shell_ready': return;
        case 'open_repository': return repo;
        case 'get_local_status': return { repository: repo, worktree: changes, staged: changes };
        case 'get_commit_history': return args?.cursor?.offset === 100 ? { rows: [{ ...row, oid: b, parents: [], subject: '根提交' }], next: null } : { rows: [row], next: { snapshot: 'pinned', offset: 100 } };
        case 'get_commit_detail': return { commit: row, authorEmail: 'author@example.invalid', committer: 'Lin', committerEmail: 'committer@example.invalid', committedAt: row.authoredAt, message: '完整消息\n第二行', comparison: { snapshotId: 'detail', changes } };
        case 'compare_commits': {
          if (args?.base !== a || args.compare !== b) throw new Error('unexpected endpoints');
          return { snapshotId: 'compare', changes };
        }
        case 'checkout_commit': {
          if (!args?.request?.confirmed || args.request.oid !== a || args.request.generation !== 5) throw new Error('unexpected checkout');
          return;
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
  await page.getByRole('button', { name: '历史', exact: true }).click();
  await page.getByRole('button', { name: '加载下一页' }).click();
  await page.getByRole('checkbox', { name: '选择 ' + 'a'.repeat(12) }).check();
  await page.getByRole('checkbox', { name: '选择 ' + 'b'.repeat(12) }).check();
  await page.getByRole('button', { name: '比较所选提交' }).click();
  await expect(page.getByText(`两端快照：${'a'.repeat(12)} → ${'b'.repeat(12)}`)).toBeVisible();
  await page.getByRole('button', { name: /^当前提交/ }).click();
  await expect(page.getByText('第二行', { exact: false })).toBeVisible();
  await page.getByRole('button', { name: '检出提交' }).click();
  await expect(dialog.getByText(/detached HEAD/)).toBeVisible();
  await expect(dialog.getByRole('button', { name: '取消' })).toBeFocused();
  await page.screenshot({ path: testInfo.outputPath('local-history-detach.png') });
  await dialog.getByRole('button', { name: '确认', exact: true }).click();
  await expect(page.getByText('已检出提交，HEAD 已分离。')).toBeVisible();
});
