import { expect, test } from '@playwright/test';

test('comparison swaps pinned endpoints and invalidates the file selection', async ({ page }) => {
  await page.addInitScript(() => {
    const main = 'refs/heads/main', peer = 'refs/remotes/origin/peer';
    const a = 'a'.repeat(40), b = 'b'.repeat(40);
    const repository = { repoId: 'compare', worktree: '/local', displayPath: '/local', gitDir: '/local/.git', commonDir: '/local/.git', generation: 1,
      head: { kind: 'branch', reference: main, oid: a }, operation: { kind: 'idle', phase: null }, remotes: null };
    const section = { files: [], additions: 0, deletions: 0, unknownCount: 0 };
    Object.assign(window, { isTauri: true, __TAURI_INTERNALS__: { invoke: async (command: string, args?: { baseOid?: string; compareOid?: string; request: { base: string; compare: string; mode: string; snapshotId: string } }) => {
      switch (command) {
        case 'get_settings': return { gitPath: null, initialBranch: 'main' };
        case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
        case 'get_recent_repositories': return [];
        case 'shell_ready': return;
        case 'open_repository': return repository;
        case 'get_local_status': return { repository, worktree: section, staged: section };
        case 'get_comparison_refs': return [main, peer];
        case 'compare_branches': {
          const same = args?.request.base === main && args.request.compare === main;
          const swapped = args?.request.base === peer && args.request.compare === main;
          const left = swapped ? b : a, right = swapped || same ? a : b;
          return { snapshotId: left, baseOid: left, compareOid: right, leftOid: left, mode: 'snapshots', mergeBases: swapped || same ? [a] : [], baseOnly: swapped ? 2 : 1, compareOnly: swapped ? 1 : 2,
            baseCommits: [left], compareCommits: [right], changes: { ...section, files: [{ fileId: 'binary', displayPath: '文件.bin', source: { kind: 'commits', base: left, compare: right }, indexStatus: 'M', additions: null }], unknownCount: 1 } };
        }
        case 'preview_branch_merge': {
          if (args?.baseOid === a && args.compareOid === a) return { changedFiles: 0, changedPaths: [], additions: 0, deletions: 0, conflictPaths: [], limitation: null };
          if (args?.baseOid !== b || args.compareOid !== a) throw new Error('unexpected preview endpoints');
          return { changedFiles: null, changedPaths: [], additions: null, deletions: null, conflictPaths: ['冲突.txt'], limitation: null };
        }
        case 'execute_branch_merge': {
          const request = args?.request as unknown as { base: string; source: string; baseOid: string; sourceOid: string; strategy: string; generation: number; confirmed: boolean };
          if (request?.base !== main || request.source !== main || request.baseOid !== a || request.sourceOid !== a || request.strategy !== 'mergeCommit' || request.generation !== 1 || !request.confirmed) throw new Error('unexpected merge plan');
          return;
        }
        case 'get_diff': {
          if (args?.request.snapshotId !== a) throw new Error('unexpected snapshot');
          return { category: 'binary', summary: '二进制文件，只读摘要。' };
        }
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
  await page.getByRole('button', { name: '比较与合并' }).click();
  await page.getByRole('button', { name: '比较', exact: true }).click();
  await expect(page.getByText('无共同祖先，仅显示两端快照。')).toBeVisible();
  await expect(page.getByRole('button', { name: '预览合并' })).toBeDisabled();
  await expect(page.getByText('基准独有 1；对比独有 2')).toBeVisible();
  await page.getByRole('button', { name: '文件.bin' }).click();
  await expect(page.getByText('二进制文件，只读摘要。')).toBeVisible();
  await page.getByRole('button', { name: '交换并比较' }).click();
  await expect(page.getByText('基准独有 2；对比独有 1')).toBeVisible();
  await expect(page.getByText('二进制文件，只读摘要。')).toHaveCount(0);
  await page.getByRole('button', { name: '预览合并' }).click();
  await expect(page.getByRole('region', { name: '合并预览结果' }).getByText('冲突.txt')).toBeVisible();
  await page.getByRole('button', { name: '提交视角' }).click();
  await expect(page.getByRole('region', { name: '基准独有提交' }).getByText('b'.repeat(12))).toBeVisible();
  await expect(page.getByRole('button', { name: '执行合并' })).toBeDisabled();
  await page.getByLabel('基准分支').selectOption('refs/heads/main');
  await page.getByRole('button', { name: '比较', exact: true }).click();
  await page.getByRole('button', { name: '预览合并' }).click();
  await page.getByLabel('合并策略').selectOption('mergeCommit');
  page.once('dialog', dialog => dialog.dismiss());
  await page.getByRole('button', { name: '执行合并' }).click();
  await expect(page.getByRole('button', { name: '执行合并' })).toBeEnabled();
  page.once('dialog', dialog => dialog.accept());
  await page.getByRole('button', { name: '执行合并' }).click();
  await expect(page.getByText('已完成合并；请重新比较以查看结果。')).toBeVisible();
});
