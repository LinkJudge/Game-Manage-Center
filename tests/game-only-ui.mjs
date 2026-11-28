/** Defense against explicit non-games and unconfirmed installed candidates. */
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import {chromium} from 'playwright-core';
import {createServer} from 'vite';
import {installUiFixture} from './ui-fixtures.mjs';
const game=(id,title,kind,matched=true)=>({catalogMatched:matched,productType:kind,entry:{pcgwId:id,title,installFolder:title,steamId:id===431960?'431960':null,gogId:null,zhCn:null,zhHant:null,platforms:['Steam'],paths:{win:[],reg:[],mac:[],linux:[]}},installPath:'D:/Games/'+title,installedPlatforms:['Steam'],resolvedFiles:[],registryCandidates:[],backupSize:0,latestModifiedMs:null});
const scanGames=[game(74054,'Fortnite','game'),game(-100,'Confirmed New Game','game',false),game(431960,'Wallpaper Engine：壁纸引擎','application',false),game(3,'Example DLC','dlc'),game(4,'Example OST','music'),game(-5,'Unconfirmed App',null,false),game(6,'Legacy Delisted Game','advertising'),game(-7,'Unconfirmed Promo','advertising',false)];
const server=await createServer({logLevel:'silent',server:{host:'127.0.0.1',port:0}});await server.listen();let browser;
const out=path.resolve(process.env.UI_ARTIFACT_DIR||'.workbuddy/game-only-ui');await fs.mkdir(out,{recursive:true});
try{
 try{browser=await chromium.launch({channel:'msedge',headless:true});}catch{browser=await chromium.launch({channel:'chrome',headless:true});}
 const page=await browser.newPage({viewport:{width:1280,height:850}});
 await page.addInitScript(installUiFixture,{scanGames});
 await page.addInitScript(old=>localStorage.setItem('gm-scan-store',JSON.stringify({state:{scanOutput:{games:[old],scannedRoots:1,detectedFolders:1,deep:false},autoScanOnStartup:false,autoScanIntervalMin:0},version:0})),scanGames[2]);
 await page.goto(server.resolvedUrls.local[0]);await page.getByRole('button',{name:'扫描本机',exact:true}).waitFor();
 assert.equal(await page.getByText('Wallpaper Engine：壁纸引擎',{exact:true}).count(),0,'old inventory cache must be migrated');
 await page.getByRole('button',{name:'扫描本机',exact:true}).click();await page.getByText('Fortnite',{exact:true}).waitFor();
 assert.equal(await page.getByText('Legacy Delisted Game',{exact:true}).count(),1);
 assert.equal(await page.getByText('Confirmed New Game',{exact:true}).count(),1);
 for(const title of ['Wallpaper Engine：壁纸引擎','Example DLC','Example OST','Unconfirmed App','Unconfirmed Promo'])assert.equal(await page.getByText(title,{exact:true}).count(),0,title+' must not be managed as a game');
 assert.equal(await page.getByText('界面回归测试 · 模拟数据',{exact:true}).count(),1);
 await page.screenshot({path:path.join(out,'game-only-mock-ui.png')});
 await fs.writeFile(path.join(out,'screenshot-provenance.json'),JSON.stringify({source:'Playwright headless browser',data:'mock IPC',nativeWindow:false},null,2));
 console.log('PASS game-only visibility, known uncataloged games, legacy cache cleanup and screenshot labeling');
}finally{await browser?.close();await server.close();}
