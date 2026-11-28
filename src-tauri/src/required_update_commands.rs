use crate::{required_update::{RequiredUpdateState, UpdateStatus}, AppState};
use tauri::{Emitter, Manager};

pub struct BackupMenuItem(pub tauri::menu::MenuItem<tauri::Wry>);

#[tauri::command]
pub fn required_update_status(state: tauri::State<'_, RequiredUpdateState>) -> UpdateStatus {
    state.status(env!("CARGO_PKG_VERSION"))
}

#[tauri::command]
pub async fn check_required_update(app: tauri::AppHandle) -> Result<UpdateStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RequiredUpdateState>();
        let was_allowed = state.can_use();
        let status = state.refresh();
        let allowed = status.checked && !status.required;
        crate::required_update::set_background_allowed(allowed);
        if let Some(item) = app.try_state::<BackupMenuItem>() { let _ = item.0.set_enabled(allowed); }
        if !allowed {
            crate::lock_or_recover(crate::auto_backup::manager()).stop_all();
            for flag in crate::lock_or_recover(&app.state::<AppState>().trainer_downloads).values() {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
            }
        } else if !was_allowed {
            let root = app.state::<AppState>().backups_root();
            let moved = gm_core::backup::migrate_numeric_game_dirs(&root);
            if moved > 0 { eprintln!("[backup-migrate] 已迁移 {moved} 个游戏的备份目录到游戏名布局"); }
            if let Err(e) = crate::refresh_auto_backup_blocking(&app) { eprintln!("[auto-backup] {e}"); }
        }
        let _ = app.emit("required-update-status", &status);
        status
    }).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_required_update(app: tauri::AppHandle, state: tauri::State<'_, RequiredUpdateState>) -> Result<(), String> {
    let status = state.status(env!("CARGO_PKG_VERSION"));
    if !status.required { return Err("没有待执行的强制更新".into()); }
    let url = status.release_url.ok_or("缺少更新地址")?;
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn exit_app(app: tauri::AppHandle) { app.exit(0); }
