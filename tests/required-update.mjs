import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { createServer } from 'vite';

const server = await createServer({logLevel:'silent',server:{host:'127.0.0.1',port:0}});
await server.listen();
let browser;
let passed=0;
function check(name, value){ assert.ok(value,name);console.log('PASS '+name);passed++; }
const normal={revision:0,checked:true,required:false,latestVersion:null,minimumVersion:null,message:'',releaseUrl:null};
const required={revision:1,checked:true,required:true,latestVersion:'0.7.0',minimumVersion:'0.7.0',message:'此版本需要更新',releaseUrl:'https://github.com/LinkJudge/Game-Manage-Center/releases/tag/v0.7.0'};

async function pageFor(options={}) {
  const page=await browser.newPage();
  page.setDefaultTimeout(10000);
  await page.addInitScript(({normal,options})=>{
    localStorage.setItem('gm-locale',options.locale??'zh');
    localStorage.setItem('gm-update-store',JSON.stringify({state:{updateCheckMode:'never'},version:0}));
    localStorage.setItem('gm-scan-store',JSON.stringify({state:{autoScanOnStartup:!!options.forced,autoScanIntervalMin:0},version:0}));
    let next=0;const callbacks=new Map();const events=new Map();window.calls=[];window.unknown=[];
    window.openFails=false;
    const settings={backupPath:null,trainersPath:null,maxBackups:5,compressBackups:false,autoBackupEnabled:false,closeToTray:true,locale:'zh',webdavEnabled:false,webdavUrl:'',webdavUsername:'',webdavPassword:''};
    const values={get_settings:settings,get_autostart:false,steamgriddb_status:false,
      app_info:{name:'Game Manage Center',version:'0.6.0',coreVersion:'0.6.0'},save_database_info:{count:52202,source:'bundled',updatedAt:null},
      list_installed_trainers:[],check_trainer_updates:[],list_trainer_sources:[],match_trainers:[],search_trainers:[],list_backups:[],list_all_backups:[],list_custom_games:[],backup_counts:{}};
    window.emitPolicy=(payload)=>{const handler=events.get('required-update-status');if(handler)callbacks.get(handler)?.({event:'required-update-status',id:1,payload});};
    window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
      transformCallback(cb){callbacks.set(++next,cb);return next;},unregisterCallback(id){callbacks.delete(id);},unregisterListener(){},
      invoke:async(cmd,args)=>{
        window.calls.push(cmd);
        if(cmd==='required_update_status')return options.cached??{...normal,checked:false};
        if(cmd==='check_required_update'){
          if(options.offline)throw Error('offline');
          if(options.pending)return await new Promise(resolve=>{window.finishCheck=resolve;});
          return options.result??normal;
        }
        if(cmd==='open_required_update'){if(window.openFails)throw Error('browser unavailable');return null;}
        if(cmd==='exit_app')return null;
        if(cmd==='plugin:event|listen'){events.set(args.event,args.handler);return ++next;}
        if(cmd==='plugin:event|unlisten')return null;
        if(cmd==='plugin:window|is_maximized')return false;
        if(Object.hasOwn(values,cmd))return values[cmd];
        window.unknown.push(cmd);throw Error('Unexpected IPC: '+cmd);
      }};
    window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
  },{normal,options});
  await page.goto(server.resolvedUrls.local[0], { waitUntil: 'domcontentloaded', timeout: 45000 });
  return page;
}

try{
  try{browser=await chromium.launch({channel:'msedge',headless:true});}
  catch{browser=await chromium.launch({channel:'chrome',headless:true});}
  const pending=await pageFor({pending:true});
  await pending.getByRole('heading',{name:'正在检查更新'}).waitFor();
  check('检查结束前不挂载业务页面',await pending.getByRole('tab').count()===0);
  await pending.waitForFunction(()=>typeof window.finishCheck==='function');
  check('关闭普通更新检查仍执行强制规则检查',await pending.evaluate(()=>window.calls.includes('check_required_update')));
  await pending.evaluate(normal=>window.finishCheck(normal),normal);
  await pending.getByRole('tab',{name:'存档',exact:true}).waitFor();
  check('无强制规则正常使用',await pending.getByRole('button',{name:'设置',exact:true}).isVisible());
  await pending.waitForFunction(()=>window.__TAURI_INTERNALS__&&window.calls.filter(x=>x==='plugin:event|listen').length>0);
  await pending.evaluate(required=>window.emitPolicy(required),required);
  await pending.getByRole('alertdialog').waitFor();
  check('运行时收到规则立即卸载业务页面',await pending.getByRole('tab').count()===0);
  check('强制页只有退出和更新两个按钮',await pending.getByRole('button').allTextContents().then(x=>x.length===2&&x.includes('退出')&&x.includes('更新软件')));
  await pending.keyboard.press('Escape');await pending.mouse.click(10,10);
  check('Escape和点击外部无法绕过',await pending.getByRole('alertdialog').isVisible());
  await pending.getByRole('button',{name:'更新软件',exact:true}).click();
  check('更新调用原生官方发布页入口',await pending.evaluate(()=>window.calls.includes('open_required_update')));
  check('点击更新不会解锁旧版',await pending.getByRole('tab').count()===0);
  await pending.evaluate(()=>{window.openFails=true;});
  await pending.getByRole('button',{name:'更新软件',exact:true}).click();
  await pending.getByRole('alert').waitFor();
  check('浏览器打开失败仍保持强制限制',await pending.getByRole('button').count()===2&&await pending.getByRole('tab').count()===0);
  await pending.getByRole('button',{name:'退出',exact:true}).click();
  check('退出调用真正退出命令',await pending.evaluate(()=>window.calls.includes('exit_app')));
  await pending.evaluate(normal=>window.emitPolicy(normal),normal);
  check('迟到的旧状态不能解除限制',await pending.getByRole('alertdialog').isVisible());
  await pending.evaluate(normal=>window.emitPolicy({...normal,revision:2}),normal);
  await pending.getByRole('tab',{name:'存档',exact:true}).waitFor();
  check('更高修订明确撤销后才解锁',await pending.getByRole('tab').count()===3);
  await pending.close();

  for(const [locale,title,buttons] of [['zh','需要更新软件',['退出','更新软件']],['zhHant','需要更新軟體',['退出','更新軟體']],['en','Update required',['Exit','Update software']]]){
    const page=await pageFor({forced:true,cached:{...required,checked:false},offline:true,locale});
    await page.getByRole('heading',{name:title,exact:true}).waitFor();
    await page.waitForFunction(()=>window.calls.includes('check_required_update'));
    check(`${locale}离线重启保留限制及文案`,await page.getByRole('tab').count()===0&&await page.getByRole('button').allTextContents().then(x=>JSON.stringify(x)===JSON.stringify(buttons)));
    check(`${locale}强制页不触发扫描或业务IPC`,await page.evaluate(()=>!window.calls.includes('scan_installed_games')&&window.unknown.length===0));
    await page.close();
  }
  console.log(`${passed} mandatory-update checks passed`);
}finally{await browser?.close();await server.close();}
