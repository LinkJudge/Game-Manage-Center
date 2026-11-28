/** Installed games remain visible without saves; existing actions are unchanged. */
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
import { installUiFixture } from './ui-fixtures.mjs';
const game=(id,title,files=[])=>({productType:"game",catalogMatched:id>0,entry:{pcgwId:id,title,installFolder:title,steamId:null,gogId:null,zhCn:null,zhHant:null,platforms:['Epic'],paths:{win:id===74054?['%LOCALAPPDATA%/FortniteGame/Saved']:[],reg:[],mac:[],linux:[]}},installPath:'D:/Epic Games/'+title,installedPlatforms:['Epic'],resolvedFiles:files,registryCandidates:[],backupSize:files.length?25:0,latestModifiedMs:null});
const scanGames=[game(74054,'Fortnite'),game(4082,'BioShock Infinite'),game(-1125899906842625,'Unlisted Game'),game(143628,'Ghostrunner',[{resolved:'D:/Saves/Ghostrunner/slot.sav',contentKind:'saves',kind:'file'}])];
scanGames[0].installedAtMs=1000;
scanGames[1].installedAtMs=2000;
scanGames[2].lastPlayedMs=5000;
scanGames[3].installPaths=[scanGames[3].installPath,'D:/GOG Games/Ghostrunner'];
scanGames[3].installedPlatforms=['Epic','GOG'];
scanGames[3].entry.platforms=['Epic','GOG','Steam'];
const server=await createServer({logLevel:'silent',server:{host:'127.0.0.1',port:0}});await server.listen();
const out=path.resolve(process.env.UI_ARTIFACT_DIR||'.workbuddy/installed-games-ui');await fs.mkdir(out,{recursive:true});
let browser;
try {
 try{browser=await chromium.launch({channel:'msedge',headless:true});}catch{browser=await chromium.launch({channel:'chrome',headless:true});}
 const page=await browser.newPage({viewport:{width:1280,height:850}});await page.addInitScript(installUiFixture,{scanGames,gameStarts:{143628:3000}});
 await page.addInitScript(()=>{
  const invoke=window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke=(cmd,args)=>{
   if(cmd==='running_game_starts')window.__activityInstalls=args.installs;
   return invoke(cmd,args);
  };
 });
 await page.goto(server.resolvedUrls.local[0]);await page.getByRole('button',{name:'扫描本机',exact:true}).click();
 await page.getByText('Ghostrunner',{exact:true}).waitFor();
 const titles=['Ghostrunner','BioShock Infinite','Fortnite','Unlisted Game'];
 await page.waitForFunction(titles=>{
  const rows=[...document.querySelectorAll('tbody tr')];
  const indexes=titles.map(title=>rows.findIndex(row=>row.textContent.includes(title)));
  return indexes.every((index,i)=>index>=0&&(i===0||indexes[i-1]<index));
 },titles);
 assert.deepEqual(await page.evaluate(()=>window.__activityInstalls.filter(({id})=>id===143628).map(({path})=>path)),
  ['D:/Epic Games/Ghostrunner','D:/GOG Games/Ghostrunner']);
 for(const title of ['Fortnite','BioShock Infinite','Unlisted Game'])assert.equal(await page.getByText(title,{exact:true}).count(),1,'Installed game must remain visible: '+title);
 for(const locale of ['zh','zhHant','en']){
  await page.evaluate(async locale=>(await import('/src/i18n.tsx')).setLocaleSetting(locale),locale);
  const row=page.locator('tr').filter({has:page.getByText('Fortnite',{exact:true})});
  assert.equal(await row.count(),1);
  // User requested no extra disabled state; an installed row keeps its action.
  assert.equal(await row.locator('button[aria-label]').filter({hasText:locale==='en'?'Back up':locale==='zhHant'?'備份':'备份'}).isEnabled(),true);
 }
 await page.evaluate(async()=>(await import('/src/i18n.tsx')).setLocaleSetting('zh'));
 assert.equal(await page.getByText('未收录安装项',{exact:true}).count(),1);
 assert.equal(await page.getByText('尚未发现存档或设置',{exact:false}).count(),1);
 assert.equal(await page.getByText('尚未收录存档或设置路径',{exact:false}).count(),2);
 await page.evaluate(async games=>{
  const {useScanStore}=await import('/src/store.ts');
  useScanStore.setState({scanOutput:{games,scannedRoots:2,detectedFolders:games.length,deep:true}});
 },scanGames);
 await page.getByText('Fortnite',{exact:true}).waitFor();
 for(const title of ['Fortnite','BioShock Infinite','Unlisted Game'])assert.equal(await page.getByText(title,{exact:true}).count(),1,'Deep scan alone must also show installed game: '+title);
 const unknown=await page.evaluate(()=>window.__gmcUnknownCalls);assert.deepEqual(unknown,[]);
 const platformFilter=page.getByRole('group',{name:'按安装平台筛选'});
 assert.equal(await platformFilter.getByRole('button',{name:'Steam',exact:true}).count(),0,'catalog platforms must not become filter choices');
 await platformFilter.getByRole('button',{name:'GOG',exact:true}).click();
 await page.getByText('Fortnite',{exact:true}).waitFor({state:'hidden'});
 assert.equal(await page.getByText('Ghostrunner',{exact:true}).count(),1,'multiplatform game matches each installed platform');
 await platformFilter.getByRole('button',{name:'Epic',exact:true}).click();
 await page.getByText('Fortnite',{exact:true}).waitFor();
 await platformFilter.getByRole('button',{name:'全部平台',exact:true}).click();
 await page.evaluate(async()=>(await import('/src/i18n.tsx')).setLocaleSetting('en'));
 assert.equal((await page.locator('.gm-brand-mark').locator('..').textContent()).trim(),'Game Manage Center','English app name should appear once in the title bar');
 await page.evaluate(async()=>(await import('/src/i18n.tsx')).setLocaleSetting('zh'));
 await page.evaluate(async games=>{
  const {useScanStore}=await import('/src/store.ts');
  const allPlatforms=games.map((game,index)=>index===0?{...game,installedPlatforms:['Xbox','Ubisoft','EA','Steam','Epic']}:game);
  useScanStore.setState({scanOutput:{games:allPlatforms,scannedRoots:2,detectedFolders:allPlatforms.length,deep:false}});
 },scanGames);
 assert.deepEqual(await platformFilter.getByRole('button').allTextContents(),['全部平台','Steam','Epic','GOG','Ubisoft','EA','Xbox']);
 await page.screenshot({path:path.join(out,'installed-games-light.png')});
 await page.emulateMedia({colorScheme:'dark'});await page.waitForTimeout(250);await page.screenshot({path:path.join(out,'installed-games-dark.png')});
 await fs.writeFile(path.join(out,'screenshot-provenance.json'),JSON.stringify({source:'Playwright headless browser',frontend:'real application components',data:'mock IPC fixtures',nativeWindow:false,watermark:'界面回归测试 · 模拟数据'},null,2));
 console.log('PASS installed-game visibility, no-save status, existing actions and three locales');
} finally {await browser?.close();await server.close();}
