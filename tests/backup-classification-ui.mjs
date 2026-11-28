/** Real components with mock IPC: known saves, dismissed leftovers, and deep rescan. */
import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {createServer} from 'vite';
import {installUiFixture} from './ui-fixtures.mjs';
const names=['Lust Epidemic','The Genesis Order','Treasure of Nadia'];
const modifiedTimes=[Date.UTC(2026,9,1),null,Date.UTC(2026,10,1)];
const backupTimes=[
 ['2026-10-02_00-37-50','2026/10/02 00:37:50'],
 ['2026-10-02_00-37-51','2026/10/02 00:37:51'],
 ['2026-09-30_23-59','2026/09/30 23:59'],
];
const games=names.map((title,i)=>({catalogMatched:true,productType:'game',entry:{pcgwId:i+1,title,installFolder:title,steamId:null,gogId:null,zhCn:null,zhHant:null,platforms:[],paths:{win:[],reg:[],mac:[],linux:[]}},installPath:null,installedPlatforms:[],resolvedFiles:[{resolved:`C:/Saves/${i}/slot.sav`,kind:'file',contentKind:'saves'}],registryCandidates:[],backupSize:64,latestModifiedMs:modifiedTimes[i],lastPlayedMs:3-i}));
const backups=games.map((g,i)=>({pcgwId:g.entry.pcgwId,title:g.entry.title,zhCn:null,latestBackup:backupTimes[i][1],backupSize:64,backups:[{date:backupTimes[i][0],title:g.entry.title,zhCn:null,backupSize:64,backupPaths:[],isPermanent:false,customName:''}]}));
const server=await createServer({logLevel:'silent',server:{host:'127.0.0.1',port:0}});await server.listen();let browser;
try {
 try{browser=await chromium.launch({channel:'msedge',headless:true});}catch{browser=await chromium.launch({channel:'chrome',headless:true});}
 const page=await browser.newPage({viewport:{width:1280,height:850}});
 await page.addInitScript(installUiFixture,{scanGames:games});
 await page.addInitScript(({backups,games})=>{
  const previous=window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke=async(cmd,args)=>cmd==='list_all_backups'?backups:cmd==='scan_deep_games'?{games,scannedRoots:1,detectedFolders:3,deep:true}:previous(cmd,args);
 },{backups,games});
 await page.goto(server.resolvedUrls.local[0]);
 await page.getByRole('button',{name:'扫描本机',exact:true}).click();
 await page.getByRole('cell',{name:/^残留存档\s*3$/}).waitFor();
 const titles=page.getByText(/^(Lust Epidemic|The Genesis Order|Treasure of Nadia)$/);
 assert.deepEqual(await titles.allTextContents(),[names[2],names[0],names[1]],'leftovers use newest file modification time, with missing dates last');
 for(const name of names){
  const row=page.locator('tr').filter({has:page.getByText(name,{exact:true})});
  assert.equal(await row.count(),1);
  assert.equal(await row.getByRole('button',{name:'备份此游戏存档',exact:true}).isEnabled(),true);
 }
 await page.getByRole('button',{name:'清理未安装游戏 (3)',exact:true}).click();
 await page.getByRole('cell',{name:/^仅备份记录\s*3$/}).waitFor();
 assert.deepEqual(await titles.allTextContents(),[names[1],names[0],names[2]],'backup-only rows use latest backup time');
 await page.getByRole('button',{name:'扫描本机',exact:true}).click();
 await page.waitForFunction(()=>JSON.parse(localStorage.getItem('gm-scan-store')).state.scanOutput?.games.length===3);
 assert.equal(await page.getByRole('cell',{name:/^残留存档\s*3$/}).count(),0,'regular scans respect deliberate hiding');
 // The cleanup toast can overlap this floating control; keyboard activation
 // exercises the same button without hovering over and pausing that toast.
 await page.getByRole('button',{name:'深度扫描',exact:true}).focus();
 await page.getByRole('button',{name:'深度扫描',exact:true}).press('Enter');
 await page.getByRole('cell',{name:/^残留存档\s*3$/}).waitFor();
 assert.deepEqual(await titles.allTextContents(),[names[2],names[0],names[1]]);
 assert.deepEqual(await page.evaluate(()=>window.__gmcUnknownCalls),[]);
 console.log('PASS three saved backup games classify consistently; cleanup hides only; deep scan restores visibility');
}finally{await browser?.close();await server.close();}
