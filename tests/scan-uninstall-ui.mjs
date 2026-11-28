import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
import { installUiFixture } from './ui-fixtures.mjs';

const platforms = ['EA', 'Xbox', 'Epic', 'GOG'];
const installed = platforms.map((platform, index) => ({
  catalogMatched: true,
  productType: 'game',
  entry: { pcgwId: index + 1, title: `${platform} test game`, platforms: [platform], paths: { win: [], reg: [], mac: [], linux: [] } },
  installPath: `C:/Games/${platform}`, installedPlatforms: [platform],
  resolvedFiles: [], backupSize: 0,
}));
const leftover = {
  ...installed[1], installPath: null, installedPlatforms: [],
  resolvedFiles: [{ resolved: 'C:/Saves/Xbox/slot.sav', kind: 'file', contentKind: 'saves' }], backupSize: 10,
};
const server = await createServer({ logLevel: 'silent', server: { host: '127.0.0.1', port: 0 } });
await server.listen();
let browser;
try {
  try { browser = await chromium.launch({ channel: 'msedge', headless: true }); }
  catch { browser = await chromium.launch({ channel: 'chrome', headless: true }); }
  const page = await browser.newPage({ viewport: { width: 1280, height: 850 } });
  await page.addInitScript(installUiFixture);
  await page.addInitScript(({ installed, leftover }) => {
    window.uninstalled = false;
    window.scanCalls = [];
    const invoke = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = (command, args) => {
      if (command === 'scan_installed_games' || command === 'scan_deep_games') {
        window.scanCalls.push(command);
        const games = window.uninstalled
          ? (command === 'scan_deep_games' || args?.previousGameIds?.includes(leftover.entry.pcgwId) ? [leftover] : [])
          : installed;
        const result = { games, deep: command === 'scan_deep_games', scannedRoots: 1, detectedFolders: games.length };
        if (command === 'scan_deep_games' && !window.finishDeepScan) {
          return new Promise((resolve) => { window.finishDeepScan = () => resolve(result); });
        }
        return Promise.resolve(result);
      }
      return invoke(command, args);
    };
  }, { installed, leftover });
  await page.goto(server.resolvedUrls.local[0]);
  const quick = page.getByRole('button', { name: '扫描本机', exact: true });
  const deep = page.getByRole('button', { name: '深度扫描', exact: true });
  await deep.click();
  await page.waitForFunction(() => typeof window.finishDeepScan === 'function');
  assert.equal(await page.getByRole('button', { name: '扫描中…', exact: true }).count(), 1,
    'only the active scan may display the running label');
  assert.equal(await quick.isDisabled(), true, 'quick scan cannot start while deep scan runs');
  await page.evaluate(async () => {
    const { useScanStore } = await import('/src/store.ts');
    const calls = window.scanCalls.length;
    await useScanStore.getState().runScan();
    if (window.scanCalls.length !== calls) throw new Error('scheduled quick scan overlapped deep scan');
    window.finishDeepScan();
  });
  await page.getByRole('cell', { name: /^已安装游戏\s*4$/ }).waitFor();
  await page.evaluate(() => { window.uninstalled = true; });
  await quick.click();
  await page.waitForFunction(() => JSON.parse(localStorage.getItem('gm-scan-store')).state.scanOutput?.games.length < 4);
  assert.equal(await page.getByRole('cell', { name: /^已安装游戏\s*4$/ }).count(), 0,
    'a successful quick scan must not resurrect installations from deep cache');
  await page.getByRole('cell', { name: /^残留存档\s*1$/ }).waitFor();
  await page.getByText('Xbox test game', { exact: true }).waitFor();
  for (const platform of ['EA', 'Epic', 'GOG']) {
    assert.equal(await page.getByText(`${platform} test game`, { exact: true }).count(), 0);
  }
  // A deep scan after a quick scan also replaces the installed inventory.
  await page.evaluate(() => { window.uninstalled = false; });
  await quick.focus();
  await quick.press('Enter');
  await page.getByRole('cell', { name: /^已安装游戏\s*4$/ }).waitFor();
  await page.evaluate(() => { window.uninstalled = true; });
  await deep.focus();
  await deep.press('Enter');
  await page.getByRole('cell', { name: /^残留存档\s*1$/ }).waitFor();
  assert.equal(await page.getByRole('cell', { name: /^已安装游戏\s*4$/ }).count(), 0);
  console.log('PASS quick and deep scans replace stale installations and keep the live Xbox save');
} finally {
  await browser?.close();
  await server.close();
}
