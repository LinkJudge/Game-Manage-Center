/** Browser-only IPC fixtures; never imported by the application. */
export function installUiFixture({injectFailure=false,scanGames=[],gameStarts={}}={}) {
    document.addEventListener('DOMContentLoaded',()=>{
      const badge=document.createElement('div');badge.dataset.testProvenance='mock-ui';
      badge.textContent='界面回归测试 · 模拟数据';
      Object.assign(badge.style,{position:'fixed',left:'12px',bottom:'10px',zIndex:'2147483646',pointerEvents:'none',padding:'5px 9px',borderRadius:'6px',background:'#172033',color:'#fff',font:'11px system-ui',opacity:'.85'});
      document.body.appendChild(badge);
    });
    localStorage.setItem('gm-locale','zh');
    localStorage.setItem('gm-scan-store',JSON.stringify({state:{autoScanOnStartup:false,autoScanIntervalMin:0},version:0}));
    localStorage.setItem('gm-update-store',JSON.stringify({state:{updateCheckMode:'never'},version:0}));
    let next=0;const callbacks=new Map();window.__gmcUnknownCalls=[];
    const settings={backupPath:null,trainersPath:null,maxBackups:5,compressBackups:false,autoBackupEnabled:false,closeToTray:true,locale:'zh',webdavEnabled:false,webdavUrl:'',webdavUsername:'',webdavPassword:''};
    const values={get_settings:settings,get_autostart:false,steamgriddb_status:false,
      required_update_status:{checked:false,required:false},check_required_update:{checked:true,required:false},
      app_info:{name:'Game Manage Center',version:'0.6.0',coreVersion:'0.6.0'},save_database_info:{count:52202,source:'bundled',updatedAt:null},
      list_installed_trainers:[],check_trainer_updates:[],list_trainer_sources:injectFailure?null:[],match_trainers:[],search_trainers:[],
      list_backups:[],list_all_backups:[],list_custom_games:[],backup_counts:{},get_game_cover:null,scan_installed_games:{games:scanGames,scannedRoots:2,detectedFolders:scanGames.length,deep:false},
      running_game_starts:gameStarts,check_app_update:{hasUpdate:false,latestVersion:null,releaseUrl:''},'plugin:window|is_maximized':false,'plugin:event|listen':1,'plugin:event|unlisten':null};
    window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
      transformCallback(cb){callbacks.set(++next,cb);return next;},unregisterCallback(id){callbacks.delete(id);},unregisterListener(){},
      invoke:async(cmd,args)=>{if(cmd==='save_settings')return {...settings,...args};if(Object.hasOwn(values,cmd))return values[cmd];window.__gmcUnknownCalls.push(cmd);throw Error('Missing IPC fixture: '+cmd);}};
    window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
}
