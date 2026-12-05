import { expect, test } from '@playwright/test';

test('repository form confirms trust, keeps the active repository on failed switch, and removes only recents', async ({ page }, testInfo) => {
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
      __TAURI_INTERNALS__: { invoke: async (command: string, args?: { request?: { path?: string; trusted?: boolean; action?: string; confirmed?: boolean; fileIds?: string[]; summary?: string; body?: string; source?: { kind: string } } }) => {
        switch (command) {
          case 'get_settings': return { gitPath: null, initialBranch: 'main' };
          case 'check_git_installation': return { version: '2.43.0', minimumVersion: '2.43.0' };
          case 'get_recent_repositories': return recent;
          case 'remove_recent_repository': recent = []; return;
          case 'pick_repository_directory': return path;
          case 'shell_ready': case 'close_repository': return;
          case 'get_local_status': {
            const files = committed ? [] : [{ fileId: 'file', displayPath: 'example.txt', indexStatus: 'M', worktreeStatus: 'M', oldPath: null, additions: 1, deletions: 0 }];
            const section = (kind: string) => ({ files: files.map(file => ({ ...file, fileId: kind === 'worktree' ? 'file' : 'staged-file', source: { kind } })), additions: files.length, deletions: 0, unknownCount: 0 });
            return { repository: repository(), worktree: discarded ? { ...section('worktree'), files: [] } : section('worktree'), staged: section('staged') };
          }
          case 'get_diff': {
            if (args?.request?.source?.kind !== 'worktree') throw new Error('Wrong Diff source');
            const context = Array.from({ length: 48 }, (_, n) => `common ${n}`).join('\n');
            return { request: { ...args.request, snapshotId: 's1' }, old: { label: '暂存区', content: `${context}\nold` },
              new: { label: '工作区', content: `${context}\nnew` }, category: 'text', summary: '工作区：末尾无换行', language: 'plaintext', hunks: [{ hunkId: 'h1', oldStart: 49, oldCount: 1, newStart: 49, newCount: 1 }] };
          }
          case 'commit_changes': throw { code: 'commitIdentityMissing' };
          case 'amend_commit': {
            if (!args?.request?.confirmed || args.request.summary !== '修订摘要' || args.request.body !== '第一行\n第二行') throw new Error('Invalid amend');
            return { oid: 'b'.repeat(40) };
          }
          case 'change_local_hunks': throw { code: 'snapshotExpired' };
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
  await page.getByRole('button', { name: '工作区差异 example.txt' }).click();
  await expect(page.getByRole('heading', { name: '比较端点：暂存区 → 工作区' })).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath('local-file-diff.png') });
  const viewer = page.locator('.diff-editor');
  await expect(viewer.locator('.monaco-diff-editor')).toBeVisible();
  await page.getByRole('button', { name: '下一处差异' }).click();
  await expect(page.getByText('1 / 1 处')).toBeVisible();
  await page.getByRole('button', { name: '统一', exact: true }).click();
  await expect(page.getByRole('button', { name: '统一', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: '折叠未变化行' }).click();
  await expect(page.getByRole('button', { name: '折叠未变化行' })).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: '查找', exact: true }).click();
  await expect(viewer.locator('.find-widget.visible')).toBeVisible();
  await expect(page.getByRole('button', { name: '暂存所选块' })).toBeDisabled();
  await page.getByRole('checkbox', { name: /块 1/ }).check();
  await page.getByRole('button', { name: '暂存所选块' }).click();
  await expect(page.getByRole('alert').filter({ hasText: '已经过期' })).toBeVisible();
  await expect(page.getByRole('button', { name: '暂存所选块' })).toBeDisabled();
  const summary = page.getByLabel('提交摘要');
  const body = page.getByLabel('提交正文');
  await expect(page.getByRole('button', { name: '提交暂存变更' })).toBeDisabled();
  await expect(page.getByRole('button', { name: '修订上次提交' })).toBeDisabled();
  await summary.fill('修订摘要');
  await body.fill('第一行\n第二行');
  await page.getByRole('button', { name: '提交暂存变更' }).click();
  await expect(page.getByText(/Git 提交身份未设置/)).toBeVisible();
  await expect(summary).toHaveValue('修订摘要');
  await expect(body).toHaveValue('第一行\n第二行');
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
  await expect(page.getByRole('button', { name: '提交暂存变更' })).toBeDisabled();
  await page.getByRole('button', { name: '修订上次提交' }).click();
  await expect(dialog.getByRole('button', { name: '取消' })).toBeFocused();
  await dialog.getByRole('button', { name: '确认修订' }).click();
  await expect(page.getByText('b'.repeat(40))).toBeVisible();
  await expect(summary).toBeEmpty();
  await expect(body).toBeEmpty();
  await page.getByRole('button', { name: '仓库', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'updated', exact: true })).toBeVisible();
  await page.getByRole('button', { name: '关闭仓库' }).click();
  await expect(page.getByText('尚未打开仓库')).toBeVisible();
});
