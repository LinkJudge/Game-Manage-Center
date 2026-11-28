/** Old registry scan caches must not imply live files or suppress backup rows. */
import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {createServer} from 'vite';
import {installUiFixture} from './ui-fixtures.mjs';
const registryGame=(id,title,installed)=>({catalogMatched:true,entry:{pcgwId:id,title,installFolder:title,steamId:null,gogId:null,zhCn:null,zhHant:null,platforms:[],paths:{win:[],reg:['{{p|hkcu}}/Software/Test'],mac:[],linux:[]}},installPath:installed?'D:/Games/'+title:null,installedPlatforms:installed?['Steam']:[],resolvedFiles:[],registryCandidates:[{resolved:'HKEY_CURRENT_USER/Software/Test',kind:'registry',contentKind:'reg'}],backupSize:0,latestModifiedMs:null});
const games=[registryGame(139641,'Fall Guys',true),registryGame(2,'Old Registry Leftover',false),registryGame(3,'Registry With Backup',false)];
const backups=[{pcgwId:3,title:'Registry With Backup',zhCn:null,latestBackup:'2026-10-02_00-37-50',backupSize:64,backups:[{date:'2026-10-02_00-37-50',title:'Registry With Backup',zhCn:null,backupSize:64,backupPaths:[],isPermanent:false,customName:''}]}];
const server=await createServer({logLevel:'silent',server:{host:'127.0.0.1',port:0}});await server.listen();let browser;
try {
 try{browser=await chromium.launch({channel:'msedge',headless:true});}catch{browser=await chromium.launch({channel:'chrome',headless:true});}
 const page=await browser.newPage();
 await page.addInitScript(installUiFixture,{scanGames:games});
 await page.addInitScript(backups=>{const previous=window.__TAURI_INTERNALS__.invoke;window.__TAURI_INTERNALS__.invoke=(cmd,args)=>cmd==='list_all_backups'?Promise.resolve(backups):previous(cmd,args);},backups);
 await page.goto(server.resolvedUrls.local[0]);await page.getByRole('button',{name:'扫描本机',exact:true}).click();
 await page.getByText('Fall Guys',{exact:true}).waitFor();
 for(const [locale,message] of [['zh','尚未发现存档或设置'],['zhHant','尚未發現存檔或設定'],['en','No local saves or settings found']]) {
  await page.evaluate(async locale=>(await import('/src/i18n.tsx')).setLocaleSetting(locale),locale);
  const row=page.locator('tr').filter({has:page.getByText('Fall Guys',{exact:true})});
  assert.ok((await row.innerText()).includes(message),'installed game without files needs an explicit status in '+locale);
 }
 assert.equal(await page.getByText('Old Registry Leftover',{exact:true}).count(),0,'registry-only cache must not create leftover saves');
 const backupRow=page.locator('tr').filter({has:page.getByText('Registry With Backup',{exact:true})});
 assert.equal(await backupRow.count(),1,'ignored registry cache must not hide the independent backup record');
 await page.evaluate(async()=>(await import('/src/i18n.tsx')).setLocaleSetting('zh'));
 assert.equal(await backupRow.getByRole('button',{name:'备份此游戏存档',exact:true}).isEnabled(),false);
 assert.deepEqual(await page.evaluate(()=>window.__gmcUnknownCalls),[]);
 console.log('PASS file-only status in three locales, registry cache ignored, independent backup retained');
}finally{await browser?.close();await server.close();}
