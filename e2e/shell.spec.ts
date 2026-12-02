import { expect, test } from '@playwright/test';

for (const [width, height, layout] of [[1440, 900, 'wide'], [1200, 760, 'wide'], [1060, 760, 'split'], [820, 600, 'compact']] as const) {
  test(`${width}×${height}: layout and keyboard navigation`, async ({ page }, info) => {
    await page.setViewportSize({ width, height });
    await page.goto('/');
    await expect(page.locator('.workspace')).toHaveAttribute('data-layout', layout);
    await expect(page.locator('header')).toHaveCSS('height', '48px');
    await expect(page.locator('footer')).toHaveCSS('height', '28px');
    await expect(page.getByRole('navigation')).toHaveCSS('width', layout === 'wide' ? '208px' : '56px');
    if (layout === 'compact') {
      const link = page.getByRole('button', { name: '查看详情' });
      await link.focus(); await page.keyboard.press('Enter');
      await expect(page.getByRole('heading', { name: '仓库详情' })).toBeFocused();
      await page.getByRole('button', { name: '返回列表' }).click();
      await expect(link).toBeFocused();
    } else {
      const divider = page.getByRole('separator', { name: '中栏宽度' });
      await divider.focus(); await page.keyboard.press('ArrowRight');
      await expect(divider).toHaveAttribute('aria-valuenow', '308');
      await page.getByRole('navigation').getByRole('button', { name: '历史' }).click();
      await expect(divider).toHaveAttribute('aria-valuenow', '300');
      await page.getByRole('navigation').getByRole('button', { name: '仓库' }).click();
      await expect(divider).toHaveAttribute('aria-valuenow', '308');
      const box = (await divider.boundingBox())!;
      await page.mouse.move(box.x + 3, box.y + 25); await page.mouse.down(); await page.mouse.move(box.x + 23, box.y + 25); await page.mouse.up();
      await expect(divider).toHaveAttribute('aria-valuenow', '328');
      await divider.press('End');
      expect((await page.locator('.detail-panel').boundingBox())!.width).toBeGreaterThanOrEqual(440);
      await divider.dblclick();
      await expect(divider).toHaveAttribute('aria-valuenow', '300');
    }
    await page.screenshot({ path: info.outputPath(`light-${width}.png`) });
  });
}

test('theme changes, shortcut, modal focus and local editor worker', async ({ page }, info) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  const workers: string[] = [];
  page.on('worker', worker => workers.push(worker.url()));
  await page.goto('/');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.getByRole('navigation').getByRole('button', { name: '设置' }).click();
  await page.getByRole('radio', { name: '浅色' }).check();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.getByRole('radio', { name: '深色' }).check();
  await page.emulateMedia({ colorScheme: 'light' });
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.getByRole('radio', { name: '跟随系统' }).check();
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
  await page.emulateMedia({ colorScheme: 'dark' });
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.reload();
  const open = page.getByRole('button', { name: '打开仓库', exact: true });
  await open.focus(); await page.keyboard.press('Control+o');
  await expect(page.getByRole('dialog')).toBeVisible();
  await expect(page.getByRole('button', { name: '关闭' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(open).toBeFocused();
  await page.getByText('菜单', { exact: true }).click();
  await page.getByRole('button', { name: '刷新', exact: true }).first().click();
  await expect(page.locator('[aria-live]')).toHaveText('当前没有已打开的仓库');
  await page.getByRole('button', { name: '加载编辑器' }).click();
  await expect(page.locator('[aria-live]')).toHaveText('编辑器已加载', { timeout: 15_000 });
  expect(workers.some(url => url.startsWith('http://127.0.0.1:4173/') && url.includes('editor.worker'))).toBe(true);
  await page.screenshot({ path: info.outputPath('dark.png') });
});
