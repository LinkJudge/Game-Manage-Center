// incremental-sync.cjs — PCGamingWiki 增量同步（比全量采集轻 3 个数量级）
//
// 数据流：
//   recentchanges API（自上次同步时间起，1-N 次请求）
//   → 变动页面清单 → 批量取 wikitext（20 页/请求，4s 间隔）
//   → pcgw-extract 抽取 → batch_9xxxx.json（与全量缓存同格式）
//   → 之后跑 sync-pcgamingwiki.js 合并入库
//
// 用法：node scripts/incremental-sync.cjs [--since 2026-09-28T19:26:15Z] [--proxy http://127.0.0.1:7897]
// 限速：每请求间隔 4s；遇 Cloudflare 挑战（403/挑战页）立即终止，不重试轰炸。

const fs = require('fs');
const path = require('path');
const { execFile } = require('child_process');
const { extract } = require('./pcgw-extract');

const args = process.argv.slice(2);
const getArg = (name, def) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : def;
};
const SINCE = getArg('--since', '2026-09-28T19:26:15Z');
const UNTIL = getArg('--until', new Date().toISOString());
const PROXY = getArg('--proxy', process.env.https_proxy || process.env.HTTPS_PROXY || '');
const API = 'https://www.pcgamingwiki.com/w/api.php';
const CACHE = path.resolve(getArg('--cache', path.join(__dirname, '.cache')));
const UA = 'GameManageCenter-sync/0.2 (open-source; contact via github issues)';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// curl 子进程请求（走代理可选），返回 {status, body}
function httpGet(url) {
  return new Promise((resolve) => {
    const curlArgs = ['-s', '-A', UA, '--max-time', '30', '-w', '\n%{http_code}', url];
    if (PROXY) curlArgs.push('-x', PROXY);
    execFile('curl', curlArgs, { maxBuffer: 64 * 1024 * 1024 }, (err, stdout) => {
      if (err) return resolve({ status: 0, body: String(err.message) });
      const idx = stdout.lastIndexOf('\n');
      resolve({ status: Number(stdout.slice(idx + 1).trim()), body: stdout.slice(0, idx) });
    });
  });
}

// 区别对待两类失败：
//   403 / 非 JSON  → Cloudflare 挑战，立即退出（继续打只会更糟）
//   0 / 5xx / 超时 → 代理抖动，重试；实测一次 HTTP 0 就整轮退出、460 页白抓
async function getJson(url, label, attempt = 0) {
  const { status, body } = await httpGet(url);
  if (status === 403 || (status === 200 && !body.trim().startsWith('{'))) {
    console.error(`[${label}] HTTP ${status} —— 疑似 Cloudflare 挑战，立即终止`);
    process.exit(2);
  }
  if (status === 429) throw new Error(`[${label}] HTTP 429，等待来源恢复后续跑`);
  if (status !== 200) {
    if (attempt >= 3) {
      console.error(`[${label}] 连续 ${attempt + 1} 次失败（最后一次 HTTP ${status}），放弃`);
      process.exit(2);
    }
    const wait = 5 * (attempt + 1);
    console.error(`[${label}] HTTP ${status}，${wait}s 后重试 ${attempt + 1}/3`);
    await sleep(wait * 1000);
    return getJson(url, label, attempt + 1);
  }
  try {
    const result = JSON.parse(body);
    if (result.error) throw new Error(result.error.info || result.error.code || 'MediaWiki API error');
    return result;
  } catch (error) {
    throw new Error(`[${label}] ${error.message}`, { cause: error });
  }
}

function pendingPages(changed, cached) {
  return [...changed].filter(([id, revid]) => {
    const previous = cached.get(id);
    return typeof previous?.wikitext !== 'string' || (previous.revid ?? 0) < revid;
  }).map(([id]) => id);
}

function writeCache(file, records) {
  const temp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(temp, JSON.stringify([...records.values()]));
  fs.renameSync(temp, file);
}

async function main() {
  if (!(Date.parse(SINCE) < Date.parse(UNTIL))) throw new Error('--since must precede --until');
  // ① 变动页面清单（namespace 0，自 SINCE 起，分页取全）
  const changed = new Map(); // pageid → latest observed revision ID
  const continuations = new Set();
  let continuation;
  let pages = 0;
  do {
    const url =
      `${API}?action=query&list=recentchanges&rcdir=newer&rcstart=${encodeURIComponent(SINCE)}` +
      `&rcend=${encodeURIComponent(UNTIL)}&rcnamespace=0&rctype=edit%7Cnew&rcprop=ids&rclimit=500&format=json` +
      (continuation ? `&${new URLSearchParams(continuation)}` : '');
    const data = await getJson(url, 'recentchanges');
    const list = data.query?.recentchanges;
    if (!Array.isArray(list)) throw new Error('MediaWiki response is missing recentchanges');
    for (const rc of list) {
      if (!Number.isSafeInteger(rc.pageid) || rc.pageid <= 0 || !Number.isSafeInteger(rc.revid) || rc.revid <= 0) {
        throw new Error('MediaWiki change is missing its page or revision ID');
      }
      changed.set(rc.pageid, Math.max(rc.revid, changed.get(rc.pageid) ?? 0));
    }
    pages += list.length;
    continuation = data.continue;
    const token = continuation?.rccontinue;
    if (continuation && (!token || continuations.has(token))) throw new Error('MediaWiki returned an invalid continuation token');
    if (token) continuations.add(token);
    if (list.length) await sleep(4000);
  } while (continuation);
  console.log(`最近变更请求完成：${pages} 次修订，涉及 ${changed.size} 个页面`);

  // ② 批量取 wikitext（20 页/请求）
  // 缓存中的页面内容和修订号一起落盘。旧缓存没有修订号时会重新抓取。
  const OUT_JSON = path.join(CACHE, 'batch_90000.json');
  const allById = new Map();
  if (fs.existsSync(OUT_JSON)) {
    try {
      for (const r of JSON.parse(fs.readFileSync(OUT_JSON, 'utf8'))) allById.set(r.pageid, r);
      console.log(`已有缓存记录 ${allById.size} 条`);
    } catch (error) {
      throw new Error(`无法读取增量缓存 ${OUT_JSON}`, { cause: error });
    }
  }
  const ids = pendingPages(changed, allById);
  if (ids.length) fs.mkdirSync(CACHE, { recursive: true });
  console.log(`本次需抓 ${ids.length} 个页面，窗口截至 ${UNTIL}`);
  const records = [];
  let missing = 0;
  for (let i = 0; i < ids.length; i += 20) {
    const slice = ids.slice(i, i + 20);
    const url =
      `${API}?action=query&prop=revisions&rvprop=ids%7Ccontent&rvslots=main` +
      `&pageids=${slice.join('|')}&format=json&formatversion=2`;
    const data = await getJson(url, `batch ${i / 20 + 1}/${Math.ceil(ids.length / 20)}`);
    const pagesById = new Map((data.query?.pages ?? []).map(page => [page.pageid, page]));
    for (const id of slice) {
      const pg = pagesById.get(id);
      if (!pg) throw new Error(`MediaWiki 未返回页面 ${id}`);
      if (pg.missing) { missing++; continue; }
      const revision = pg.revisions?.[0];
      const wt = revision?.slots?.main?.content;
      if (typeof wt !== 'string' || !Number.isSafeInteger(revision.revid) || revision.revid < changed.get(id)) {
        throw new Error(`MediaWiki 页面 ${id} 缺少所需修订或原文`);
      }
      const rec = extract(pg.pageid, pg.title, wt);
      rec.revid = revision.revid;
      rec.wikitext = wt;
      records.push(rec);
      allById.set(rec.pageid, rec);
    }
    writeCache(OUT_JSON, allById);
    console.log(`  已取 ${Math.min(i + 20, ids.length)}/${ids.length}（累计 ${allById.size} 条）`);
    if (i + 20 < ids.length) await sleep(4000);
  }
  console.log(`抽取完成：${records.length} 条记录（缺失页 ${missing}）`);
  const withRows = records.filter((r) => r.rows.length > 0);
  console.log(`其中有存档/设置数据：${withRows.length} 条`);

  if (missing) console.log(`有 ${missing} 页已不可用，原有缓存保留，请核查重定向或删除记录。`);
  console.log('下一步：node scripts/sync-pcgamingwiki.js  （合并 → 生成新库 → 对比报告）');
}

module.exports = { pendingPages };
if (require.main === module) main().catch(error => { console.error(error.message); process.exitCode = 2; });
