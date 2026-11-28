/** Real Radix controls: state, pointer/keyboard navigation, overlays and themes. */
import { chromium } from 'playwright-core';
import { createServer } from 'vite';
import fs from 'node:fs/promises';
import path from 'node:path';
import { installUiFixture } from './ui-fixtures.mjs';

const output=path.resolve(process.env.UI_ARTIFACT_DIR||'.workbuddy/ui-appearance');await fs.mkdir(output,{recursive:true});
const server=await createServer({logLevel:'silent',server:{host:'127.0.0.1',port:0}});await server.listen();
const checks=[];const errors=[];
function check(label,pass,detail){checks.push({label,pass,detail});if(!pass)throw Error(label+' '+JSON.stringify(detail));}
let browser,page;
try{
 try{browser=await chromium.launch({channel:process.env.BROWSER||'msedge',headless:true});}catch(e){if(process.env.BROWSER)throw e;browser=await chromium.launch({channel:'chrome',headless:true});}
 page=await browser.newPage({viewport:{width:1280,height:850}});page.setDefaultTimeout(10000);
 page.on('pageerror',e=>errors.push(e.message));await page.addInitScript(installUiFixture,{});
 await page.goto(server.resolvedUrls.local[0]);await page.locator('.gm-main-tab').first().waitFor();
 const gap=await page.evaluate(()=>{const bar=document.querySelector('.gm-module-toolbar');return parseFloat(getComputedStyle(bar).paddingTop);});
 check('toolbar has extra top space',gap>=8);
 check('top remains continuous',await page.locator('.gm-titlebar').evaluate(x=>{const s=getComputedStyle(x);return s.borderBottomWidth==='0px'&&s.backgroundColor==='rgba(0, 0, 0, 0)';}));
 check('brand has no added white plate',await page.locator('.gm-brand-mark').evaluate(x=>{const s=getComputedStyle(x);return s.backgroundColor==='rgba(0, 0, 0, 0)'&&s.backgroundImage==='none'&&s.boxShadow==='none';}));
 check('favicon uses current brand source',await page.locator('link[rel=icon]').getAttribute('href')===await page.locator('.gm-brand-mark img').getAttribute('src'));
 check('top settings button uses shared small gear',await page.locator('.gm-settings-button [data-icon-name=settings]').evaluate(x=>{
  const visible=[...x.querySelectorAll('svg')].filter(svg=>svg.getBoundingClientRect().width>0);
  return visible.length===1&&visible[0].parentElement.classList.contains('gm-line-small')&&Math.abs(x.getBoundingClientRect().width-16.8)<.1;
 }));
 const tabs=page.locator('.gm-main-tab');
 async function aligned(){return page.locator('.gm-segment-indicator').evaluate(x=>{const selected=x.parentElement.querySelector('[role=tab][aria-selected=true]');const a=x.getBoundingClientRect(),b=selected.getBoundingClientRect();return Math.abs(a.left-b.left)<1.5&&Math.abs(a.width-b.width)<1.5;});}
 for(let n=0;n<3;n++){await tabs.nth(n).click();await page.waitForTimeout(260);check('selected segment '+n,await aligned());
  check('page title sits nearer navigation '+n,await page.locator('[data-slot=tabs-content]:visible h1').evaluate(x=>x.getBoundingClientRect().top-document.querySelector('.gm-main-tabs').getBoundingClientRect().bottom<40));}
 await tabs.nth(0).click();await tabs.nth(2).click();await tabs.nth(1).click();await page.waitForTimeout(260);check('rapid retarget ends at current tab',await aligned());
 await tabs.nth(1).focus();await page.keyboard.press('ArrowRight');
 await page.waitForFunction(()=>document.querySelectorAll('.gm-main-tab')[2]?.getAttribute('aria-selected')==='true',null,{timeout:3000});
 check('keyboard selection follows focus',await tabs.nth(2).getAttribute('aria-selected')==='true');
 check('keyboard selection moves immediately',await aligned()&&await page.locator('.gm-segment-indicator').evaluate(x=>getComputedStyle(x).transitionDuration==='0s'));
 await page.keyboard.press('Home');await page.waitForFunction(()=>document.querySelectorAll('.gm-main-tab')[0]?.getAttribute('aria-selected')==='true',null,{timeout:3000});check('Home returns first tab',await tabs.nth(0).getAttribute('aria-selected')==='true');
 for(const locale of ['zh','zhHant','en']){
  await page.evaluate(async locale=>(await import('/src/i18n.tsx')).setLocaleSetting(locale),locale);
  check('segment labels fit '+locale,await tabs.evaluateAll(xs=>xs.every(x=>x.scrollWidth<=x.clientWidth+1)));
 }
 await page.evaluate(async()=>(await import('/src/i18n.tsx')).setLocaleSetting('zh'));
 for(const scheme of ['light','dark']){
  await page.emulateMedia({colorScheme:scheme});await page.waitForTimeout(300);
  for(const width of [900,1280,1600]){
   await page.setViewportSize({width,height:850});
   check(scheme+' '+width+' layout fits',await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
   check(scheme+' '+width+' segment aligned',await aligned());
   await page.screenshot({path:path.join(output,`workspace-${scheme}-${width}.png`)});
  }
  await page.setViewportSize({width:1280,height:850});
  await page.getByRole('button',{name:'设置',exact:true}).click();await page.getByRole('dialog').waitFor();
  check(scheme+' preference selection visible',await page.locator('.gm-settings-section[aria-current=page]').count()===1);
  await page.screenshot({path:path.join(output,`settings-${scheme}.png`)});
  for(const [name,label] of [['settings','通用'],['save','存档'],['trainer','修改器'],['mod','MOD'],['extensions','扩展'],['about','关于']]){
   await page.locator('.gm-settings-nav').getByRole('button',{name:label,exact:true}).click();await page.waitForTimeout(180);
   check(scheme+' shared '+name+' icon across locations',await page.locator(`[data-icon-name="${name}"]`).evaluateAll(xs=>xs.length>=2&&new Set(xs.map(x=>x.innerHTML)).size===1));
  }
  await page.locator('.gm-settings-nav').getByRole('button',{name:'MOD',exact:true}).click();
  await page.waitForTimeout(180);
  check(scheme+' all MOD contexts use equal blocks',await page.locator('.gm-settings-dialog [data-icon-name=mod]').evaluateAll(xs=>xs.length===3&&xs.every(x=>[...x.querySelectorAll('svg')].every(svg=>{const rects=[...svg.querySelectorAll('rect')];return rects.length===4&&new Set(rects.map(r=>['width','height','rx'].map(k=>r.getAttribute(k)).join('/')+'/'+(r.getAttribute('stroke-width')||svg.getAttribute('stroke-width')))).size===1;}))));
  await page.screenshot({path:path.join(output,`settings-mod-${scheme}.png`)});
  await page.locator('.gm-settings-nav').getByRole('button',{name:'关于',exact:true}).click();
  await page.waitForTimeout(180);
  check(scheme+' About uses current brand source',await page.locator('.gm-settings-dialog img[src="/icons/app.svg"]').count()===1);
  await page.screenshot({path:path.join(output,`settings-about-${scheme}.png`)});await page.keyboard.press('Escape');
 }
 check('PNG fallback has complete controller details',await page.evaluate(async()=>{const img=new Image();img.src='/app-icon.png';await img.decode();const c=document.createElement('canvas');c.width=c.height=512;const ctx=c.getContext('2d');ctx.drawImage(img,0,0,512,512);const targets=[[164,288,[30,27,75]],[348,260,[2,132,199]],[376,288,[255,128,8]],[320,288,[124,58,237]],[348,316,[5,150,105]]];return targets.every(([x,y,rgb])=>{const p=ctx.getImageData(x,y,1,1).data;return rgb.every((v,i)=>Math.abs(p[i]-v)<8);});}));
 await page.evaluate(async()=>(await import('/tests/ui-line-icons-fixture.tsx')).mount());
 await page.locator('#line-icons-fixture .gm-line-icon').first().waitFor();
 for(const scheme of ['light','dark']){
  await page.emulateMedia({colorScheme:scheme});await page.waitForTimeout(300);
  for(const size of [16,18.4,20,24,25,32]){
   check(scheme+' icons select exactly one size variant at '+size,await page.locator(`[data-icon-size="${size}"] .gm-line-icon`).evaluateAll((xs,size)=>xs.length===6&&xs.every(x=>{
    const visible=[...x.querySelectorAll('svg')].filter(svg=>svg.getBoundingClientRect().width>0);const box=x.getBoundingClientRect();
    return visible.length===1&&Math.abs(box.width-size)<.1&&Math.abs(box.height-size)<.1&&visible[0].parentElement.classList.contains(size<=24?'gm-line-small':'gm-line-full')&&getComputedStyle(visible[0]).stroke===getComputedStyle(x).color;
   }),size));
  }
  await page.screenshot({path:path.join(output,`line-icons-${scheme}.png`)});
 }
 await page.evaluate(async()=>(await import('/tests/ui-line-icons-fixture.tsx')).unmount());
 await page.evaluate(async()=>(await import('/tests/ui-appearance-fixture.tsx')).mount());
 const toggle=page.getByRole('switch',{name:'启用自动备份',exact:true});await toggle.waitFor();
 for(const scheme of ['light','dark']){
  await page.emulateMedia({colorScheme:scheme});await page.waitForTimeout(300);
  if(await toggle.getAttribute('aria-checked')==='true')await toggle.click();
  await page.waitForTimeout(220);
  const off=await toggle.evaluate(x=>getComputedStyle(x).backgroundColor);
  await toggle.click();await page.waitForTimeout(220);
  check(scheme+' switch toggles',await toggle.getAttribute('aria-checked')==='true');
  check(scheme+' checked is visually distinct',await toggle.evaluate(x=>getComputedStyle(x).backgroundColor)!==off);
  check(scheme+' checked switch matches action blue',await toggle.evaluate(x=>getComputedStyle(x).backgroundColor)===await page.locator('#appearance-fixture [data-slot=button][data-variant=default]').first().evaluate(x=>getComputedStyle(x).backgroundColor));
  check(scheme+' white thumb travels inside track',await toggle.evaluate(x=>{const t=x.querySelector('[data-slot=switch-thumb]'),a=x.getBoundingClientRect(),b=t.getBoundingClientRect();const c=getComputedStyle(t).backgroundColor;return c==='rgb(255, 255, 255)'&&b.right<=a.right-1&&b.left>a.left+8;}));
  await toggle.focus();await page.keyboard.press('Space');check(scheme+' Space toggles back',await toggle.getAttribute('aria-checked')==='false');
  check(scheme+' keyboard switch is immediate',await toggle.evaluate(x=>getComputedStyle(x).transitionDuration==='0s'&&getComputedStyle(x.querySelector('[data-slot=switch-thumb]')).transitionDuration==='0s'));
  check(scheme+' off track actually settled',await toggle.evaluate(x=>getComputedStyle(x).backgroundColor)===off);
  check(scheme+' disabled control preserved',await page.getByRole('switch',{name:'不可用开关'}).isDisabled());
  const cb=page.getByRole('checkbox',{name:'选择样本'});if(await cb.isChecked())await cb.click();await cb.focus();await page.keyboard.press('Space');
  check(scheme+' checkbox keyboard state',await cb.isChecked());
  check(scheme+' mixed indicator uses dash',await page.getByRole('checkbox',{name:'部分选择'}).locator('.gm-checkbox-mixed').isVisible()&&!await page.getByRole('checkbox',{name:'部分选择'}).locator('.gm-checkbox-check').isVisible());
  check(scheme+' progress keeps determinate semantics',await page.getByRole('progressbar',{name:'已知进度'}).getAttribute('aria-valuenow')==='64');
  check(scheme+' unknown progress stays indeterminate',await page.getByRole('progressbar',{name:'未知进度'}).getAttribute('aria-valuenow')===null);
  await page.screenshot({path:path.join(output,`controls-${scheme}.png`)});
 }
 const select=page.getByRole('combobox',{name:'策略样本'});await select.click();
 check('select kept item aligned positioning',await page.locator('[data-slot=select-content]').getAttribute('data-align-trigger')==='true');
 await page.getByRole('option',{name:'手动选择',exact:true}).click();check('select choice applied',await page.getByLabel('当前策略').textContent()==='manual');
 await page.getByRole('button',{name:'打开样本弹窗'}).click();await page.getByRole('dialog').waitFor();
 await page.getByRole('textbox',{name:'弹窗输入'}).fill('示例');await page.keyboard.press('Escape');
 check('dialog Escape restores trigger focus',await page.getByRole('button',{name:'打开样本弹窗'}).evaluate(x=>x===document.activeElement));
 await page.getByRole('button',{name:'打开样本菜单'}).click();await page.locator('.gm-menu-surface').waitFor();await page.getByRole('button',{name:'打开目录样本'}).click();
 check('context action fires and closes',await page.getByText('已选择目录样本',{exact:true}).isVisible()&&await page.locator('.gm-menu-surface').count()===0);
 await page.emulateMedia({reducedMotion:'reduce'});
 check('reduced motion switch is immediate',await page.locator('[data-slot=switch-thumb]').first().evaluate(x=>getComputedStyle(x).transitionDuration==='0s'));
 check('reduced motion avoids looping unknown progress',await page.locator('.gm-progress-indeterminate').evaluate(x=>getComputedStyle(x).animationName==='none'));
 await page.evaluate(async()=>(await import('/tests/ui-appearance-fixture.tsx')).unmount());
 check('no missing IPC fixtures',(await page.evaluate(()=>window.__gmcUnknownCalls)).length===0);
 check('no browser script errors',errors.length===0,errors);
}catch(error){
 if(page){await fs.writeFile(path.join(output,'failure.json'),JSON.stringify(await page.evaluate(()=>({active:document.activeElement?.outerHTML,tabs:[...document.querySelectorAll('.gm-main-tab')].map(x=>({label:x.textContent,selected:x.getAttribute('aria-selected')}))})),null,2));await page.screenshot({path:path.join(output,'failure.png')});}
 throw error;
}finally{
 await fs.writeFile(path.join(output,'verification.json'),JSON.stringify({checks:checks.length,passed:checks.filter(x=>x.pass).length,results:checks},null,2));
 await browser?.close();await server.close();
}
console.log('PASS '+checks.length+' appearance and interaction checks; '+output);
