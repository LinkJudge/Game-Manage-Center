/** Real React lifecycle with mocked IPC; no native/user data is touched. */
import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {createServer} from 'vite';
import {installUiFixture} from './ui-fixtures.mjs';
const game=(id,title)=>({entry:{pcgwId:id,title,installFolder:title,steamId:null,gogId:null,zhCn:null,zhHant:null,platforms:['Epic'],paths:{win:[],reg:[],mac:[],linux:[]}},installPath:'D:/Games/'+title,installedPlatforms:['Epic'],resolvedFiles:[],registryCandidates:[],backupSize:0,latestModifiedMs:null});
const games=[game(1,'Alpha Game'),game(2,'Beta Game')];
const server=await createServer({logLevel:'silent',server:{host:'127.0.0.1',port:0}});await server.listen();let browser;
try {
 try{browser=await chromium.launch({channel:'msedge',headless:true});}catch{browser=await chromium.launch({channel:'chrome',headless:true});}
 const page=await browser.newPage({viewport:{width:1280,height:850}});
 page.setDefaultTimeout(8000);
 await page.addInitScript(installUiFixture,{scanGames:games});
 await page.addInitScript(games=>{
  localStorage.setItem('gm-trainer-store',JSON.stringify({state:{trainerQuery:'old persisted query'},version:0}));
  const previous=window.__TAURI_INTERNALS__.invoke;window.__searchCalls=[];
  window.__TAURI_INTERNALS__.invoke=(cmd,args)=>{
   if(cmd==='scan_deep_games')return Promise.resolve({games,scannedRoots:1,detectedFolders:2,deep:true});
   if(cmd==='search_trainers'){
    window.__searchCalls.push(args.query);
    if(args.query==='slow')return new Promise(resolve=>{window.__finishSlowSearch=resolve;});
    return Promise.resolve([]);
   }
   return previous(cmd,args);
  };
 },games);
 await page.goto(server.resolvedUrls.local[0]);
 const saves=page.locator('[id$="-content-saves"]');
 const trainers=page.locator('[id$="-content-trainers"]');
 const saveInput=saves.locator('input');const trainerInput=trainers.locator('input');
 await page.getByRole('button',{name:'扫描本机',exact:true}).click();
 await page.getByText('Alpha Game',{exact:true}).waitFor();
 await saveInput.fill('Alpha');await saves.getByRole('heading',{name:'存档',exact:true}).click();
 assert.equal(await saveInput.inputValue(),'Alpha','moving focus must preserve useful filtering');
 await page.evaluate(async()=>(await import('/src/store.ts')).useScanStore.getState().runScan());
 assert.equal(await saveInput.inputValue(),'Alpha','background scans must preserve filtering');
 await page.getByRole('button',{name:'扫描本机',exact:true}).click();
 assert.equal(await saveInput.inputValue(),'','manual scan starts with the full list');
 await saveInput.fill('Alpha');
 await page.getByRole('tab',{name:'修改器',exact:true}).click();
 assert.equal(await saveInput.inputValue(),'','leaving the saves module exits filtering');
 assert.equal(await trainerInput.inputValue(),'','old persisted trainer queries must not be restored');
 assert.deepEqual(await page.evaluate(()=>window.__searchCalls),[]);
 await trainerInput.fill('Alpha');await trainers.getByRole('heading',{name:'修改器',exact:true}).click();
 assert.equal(await trainerInput.inputValue(),'Alpha');
 await trainers.getByRole('button',{name:'清除搜索（Esc）',exact:true}).click();
 assert.equal(await trainerInput.inputValue(),'');assert.equal(await trainerInput.evaluate(el=>el===document.activeElement),true);
 await trainerInput.fill('中文');
 await trainerInput.dispatchEvent('keydown',{key:'Escape',isComposing:true});
 assert.equal(await trainerInput.inputValue(),'中文','IME Escape must not erase a composing query');
 await trainerInput.press('Escape');assert.equal(await trainerInput.inputValue(),'');
 assert.equal(await trainerInput.evaluate(el=>el===document.activeElement),false);
 await trainerInput.fill('slow');await page.waitForFunction(()=>typeof window.__finishSlowSearch==='function');
 await page.getByRole('tab',{name:'存档',exact:true}).click();
 await page.evaluate(()=>window.__finishSlowSearch([{sourceId:'fling',id:'late',gameName:'Late Search Result',zhName:null,officialName:null,zhHant:null,pageUrl:'',updatedAt:null,optionsCount:null,gameVersion:null,downloadUrl:null,externalUrl:null,sizeBytes:null,downloadCount:null,totalDownloads:0}]));
 await page.getByRole('tab',{name:'修改器',exact:true}).click();
 assert.equal(await trainerInput.inputValue(),'');assert.equal(await page.getByText('Late Search Result',{exact:true}).count(),0,'late results must not revive an exited search');
 await trainerInput.fill('session only');await page.reload();
 await page.getByRole('tab',{name:'修改器',exact:true}).click();
 assert.equal(await trainerInput.inputValue(),'','restarting the page must exit search');
 await page.getByRole('tab',{name:'存档',exact:true}).click();
 for(const [locale,label] of [['zh','清除搜索（Esc）'],['zhHant','清除搜尋（Esc）'],['en','Clear search (Esc)']]){
  await page.evaluate(async locale=>(await import('/src/i18n.tsx')).setLocaleSetting(locale),locale);
  await saveInput.fill('Alpha');await saves.getByRole('button',{name:label,exact:true}).click();assert.equal(await saveInput.inputValue(),'');
 }
 assert.deepEqual(await page.evaluate(()=>window.__gmcUnknownCalls),[]);
 console.log('PASS module exit, restart, manual/background scan policy, blur, clear, Escape, IME, late responses, and three locales');
}finally{await browser?.close();await server.close();}
