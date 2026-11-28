import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
import { installUiFixture } from './ui-fixtures.mjs';

const entries = [
  { path: 'Older Quest__2026-10-31_11-00-00.zip', size: 1024, modified: null, kind: 'save' },
  { path: 'Saves/Newer Quest__2026-11-01_09-00-00.zip', size: 2097152, modified: null, kind: 'save' },
  { path: `Trainers/Newer Quest__Patch v1.0__${'a'.repeat(64)}.zip`, size: 409600,
    modified: 'Sun, 01 Nov 2026 12:00:00 GMT', kind: 'trainer' },
];
const server = await createServer({ logLevel: 'silent', server: { host: '127.0.0.1', port: 0 } });
await server.listen();
let browser;
try {
  try { browser = await chromium.launch({ channel: 'msedge', headless: true }); }
  catch { browser = await chromium.launch({ channel: 'chrome', headless: true }); }
  const page = await browser.newPage({ viewport: { width: 1280, height: 850 } });
  await page.addInitScript(installUiFixture);
  await page.addInitScript((items) => {
    const previous = window.__TAURI_INTERNALS__.invoke;
    window.davCalls = [];
    window.listAvailable = false;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === 'get_settings') return { ...await previous(command, args), webdavEnabled: true };
      if (command === 'list_cloud_backups') {
        window.davCalls.push({ command });
        if (!window.listAvailable) throw new Error('HTTP 403');
        return items;
      }
      if (command === 'download_cloud_backup') {
        window.davCalls.push({ command, ...args });
        return { title: 'Newer Quest', restored: true };
      }
      if (command === 'upload_backups_to_webdav') {
        window.davCalls.push({ command });
        throw new Error('Unexpected upload');
      }
      return previous(command, args);
    };
  }, entries);
  await page.goto(server.resolvedUrls.local[0]);
  await page.getByRole('button', { name: '设置', exact: true }).click();
  await page.getByRole('button', { name: '扩展', exact: true }).click();
  assert.deepEqual(await page.evaluate(() => window.davCalls), []);
  await page.getByRole('button', { name: '云端备份列表', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: '云端备份' });
  await dialog.getByText('无法加载云端备份', { exact: true }).waitFor();
  await page.evaluate(() => { window.listAvailable = true; });
  await dialog.getByRole('button', { name: '刷新', exact: true }).click();
  await dialog.getByText('Newer Quest', { exact: true }).waitFor();
  assert.deepEqual(await dialog.getByText(/^(Newer|Older) Quest$/).allTextContents(), ['Newer Quest', 'Older Quest']);
  assert.equal(await dialog.getByText('Patch v1.0', { exact: true }).count(), 0);

  const search = dialog.getByPlaceholder('搜索游戏或备份名称');
  await search.fill('older');
  assert.deepEqual(await dialog.getByText(/^(Newer|Older) Quest$/).allTextContents(), ['Older Quest']);
  await search.fill('nonexistent');
  await dialog.getByText('没有匹配的备份', { exact: true }).waitFor();
  await search.fill('');
  await dialog.getByRole('listitem').filter({ hasText: 'Newer Quest' })
    .getByRole('button', { name: '下载备份', exact: true }).click();
  await dialog.getByRole('button', { name: /修改器\s*1/ }).click();
  await dialog.getByText('Patch v1.0', { exact: true }).waitFor();
  await dialog.getByRole('button', { name: '恢复修改器', exact: true }).click();
  assert.deepEqual(await page.evaluate(() => window.davCalls), [
    { command: 'list_cloud_backups' },
    { command: 'list_cloud_backups' },
    { command: 'download_cloud_backup', fileName: entries[1].path, kind: 'save' },
    { command: 'download_cloud_backup', fileName: entries[2].path, kind: 'trainer' },
  ]);
  console.log('PASS cloud settings separate, search, sort and restore the correct remote path without uploading');
} finally {
  await browser?.close();
  await server.close();
}
