mod auto_backup;
mod game_cover;
mod steamgriddb;
mod webdav;
mod download;
mod required_update;
mod required_update_commands;
use required_update_commands::{required_update_status, check_required_update, open_required_update, exit_app};

use gm_core::settings::AppSettings;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// 应用全局状态：设置 + 数据库位置（tauri State 管理）
pub struct AppState {
    pub settings: Mutex<AppSettings>,
    /// 当前生效的存档数据库路径：内置资源，或用户更新版（app_data/database.db）
    pub db_path: Mutex<PathBuf>,
    /// 内置目录保留为路径补全来源，不被旧用户更新库遮蔽。
    pub bundled_db_path: PathBuf,
    pub settings_path: PathBuf,
    pub app_data_dir: PathBuf,
    pub custom_games_path: PathBuf,
    /// 修改器目录注册表（启动装载；目录在线更新后整体替换）
    pub trainers: std::sync::RwLock<gm_core::trainers::TrainerRegistry>,
    /// 修改器中文名索引（来自游戏库 title→zh_CN，启动构建；数据库更新后重建）
    pub trainer_zh: std::sync::RwLock<gm_core::trainers::ZhNameIndex>,
    /// 正在运行的修改器下载取消标记（trainerId → flag）
    pub trainer_downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

/// 取锁，中毒时也照常拿到内部数据。
///
/// 只要有一个命令在持锁期间 panic，这把锁就被标记为中毒，之后每次
/// `lock().unwrap()` 都会再 panic —— 表现是"点什么都没反应"，只能重启。
/// 这里直接取回内部值，让一次意外只影响那一次操作。
fn lock_or_recover<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn read_or_recover<T>(l: &std::sync::RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    l.read().unwrap_or_else(|e| e.into_inner())
}

fn write_or_recover<T>(l: &std::sync::RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    l.write().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    fn backups_root(&self) -> PathBuf {
        let root = lock_or_recover(&self.settings)
            .backup_path
            .as_ref()
            .map(PathBuf::from)
            .unwrap_or_else(|| self.app_data_dir.join("Backups"));
        let _ = std::fs::create_dir_all(&root);
        root
    }

    fn max_backups(&self) -> u32 {
        lock_or_recover(&self.settings).max_backups
    }

    fn compress(&self) -> bool {
        lock_or_recover(&self.settings).compress_backups
    }

    fn persist(&self, settings: &AppSettings) -> Result<(), String> {
        settings.save(&self.settings_path)?;
        *lock_or_recover(&self.settings) = settings.clone();
        Ok(())
    }
}

/// 应用信息
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub core_version: String,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        name: env!("CARGO_PKG_NAME").to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        core_version: gm_core::version().to_string(),
    }
}

/// 应用更新检查结果（匿名查 GitHub Release，无需令牌）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub has_update: bool,
    pub release_url: String,
}

/// major.minor.patch 数值比较（tag 形如 v0.3.0）
fn version_newer(tag: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v')
            .split('.')
            .map(|p| p.trim().parse::<u64>().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(tag), parse(current));
    for i in 0..3 {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

#[tauri::command]
async fn check_app_update(app: tauri::AppHandle) -> Result<AppUpdateInfo, String> {
    if check_required_update(app).await?.required { return Err("UPDATE_REQUIRED".into()); }
    const RELEASES_API: &str =
        "https://api.github.com/repos/LinkJudge/Game-Manage-Center/releases/latest";
    const RELEASE_PAGE: &str =
        "https://github.com/LinkJudge/Game-Manage-Center/releases/latest";
    let current = env!("CARGO_PKG_VERSION").to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let client = download_client()?;
        let json: serde_json::Value = client
            .get(RELEASES_API)
            .header("Accept", "application/vnd.github+json")
            .send()
            .map_err(|e| format!("无法连接 GitHub: {e}"))?
            .error_for_status()
            .map_err(|e| format!("查询发布信息被拒绝（{}）", e.status().unwrap_or_default()))?
            .text()
            .map_err(|e| format!("读取发布信息失败: {e}"))
            .and_then(|text| serde_json::from_str(&text).map_err(|e| format!("解析发布信息失败: {e}")))?;
        let tag = json
            .get("tag_name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim_start_matches('v').to_string());
        let has_update = tag.as_deref().map(|t| version_newer(t, &current)).unwrap_or(false);
        Ok(AppUpdateInfo {
            current_version: current,
            latest_version: tag,
            has_update,
            release_url: RELEASE_PAGE.to_string(),
        })
    })
    .await
    .map_err(|e| format!("更新检查任务失败: {e}"))?
}

// ======================================================================
// 定位与工具
// ======================================================================

/// 定位数据库文件：打包环境用资源目录，开发环境回退到 src-tauri/resources
fn database_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    if let Ok(dir) = app.path().resource_dir() {
        for candidate in [dir.join("resources/database.db"), dir.join("database.db")] {
            if candidate.exists() {
                return Ok(candidate);
            }
        }
    }
    let dev_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/database.db");
    if dev_path.exists() {
        return Ok(dev_path);
    }
    Err("找不到数据库文件（resources/database.db）".to_string())
}

/// 定位修改器目录资源（resources/trainers，每来源一份 catalog JSON）
fn trainers_dir(app: &tauri::AppHandle) -> PathBuf {
    use tauri::Manager;
    if let Ok(dir) = app.path().resource_dir() {
        for candidate in [dir.join("resources/trainers"), dir.join("trainers")] {
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/trainers")
}

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

// ======================================================================
// 设置命令
// ======================================================================

#[tauri::command]
fn list_modules() -> Vec<gm_core::module::ModuleInfo> {
    gm_core::module::modules()
}

// ======================================================================
// 修改器命令（目录检索与游戏匹配；下载/安装后续接入）
// ======================================================================

/// 来源元信息摘要（list_trainer_sources 返回）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainerSourceSummary {
    pub id: String,
    pub title: String,
    pub homepage: String,
    pub count: usize,
}

#[tauri::command]
fn list_trainer_sources(state: tauri::State<AppState>) -> Vec<TrainerSourceSummary> {
    state
        .trainers
        .read()
        .unwrap()
        .source_infos()
        .into_iter()
        .map(|(info, count)| TrainerSourceSummary {
            id: info.id,
            title: info.title,
            homepage: info.homepage,
            count,
        })
        .collect()
}

#[tauri::command]
fn search_trainers(
    state: tauri::State<AppState>,
    query: String,
    limit: Option<u32>,
) -> Vec<gm_core::trainers::TrainerHit> {
    state
        .trainers
        .read()
        .unwrap()
        .search(
            &query,
            &read_or_recover(&state.trainer_zh),
            limit.unwrap_or(50).clamp(1, 200) as usize,
        )
}

/// 游戏匹配查询输入：前端把扫描到的游戏（标题 + 可选中文名）传回来
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainerGameQuery {
    pub title: String,
    #[serde(default)]
    pub zh_name: Option<String>,
}

#[tauri::command]
fn match_trainers(
    state: tauri::State<AppState>,
    games: Vec<TrainerGameQuery>,
) -> Vec<gm_core::trainers::GameTrainerMatch> {
    let pairs: Vec<(String, Option<String>)> =
        games.into_iter().map(|g| (g.title, g.zh_name)).collect();
    state
        .trainers
        .read()
        .unwrap()
        .match_games(&read_or_recover(&state.trainer_zh), &pairs)
}

// ======================================================================
// 修改器下载与安装
// ======================================================================

/// 修改器安装根目录：设置 trainerPath 优先，默认应用数据目录/Trainers
fn trainers_root(state: &AppState) -> PathBuf {
    let root = state
        .settings
        .lock()
        .unwrap()
        .trainer_path
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| state.app_data_dir.join("Trainers"));
    let _ = std::fs::create_dir_all(&root);
    root
}

/// 7z.exe 位置（随应用资源分发；开发环境回退 src-tauri/resources/bin）
fn sevenz_path(app: &tauri::AppHandle) -> PathBuf {
    use tauri::Manager;
    if let Ok(dir) = app.path().resource_dir() {
        for candidate in [dir.join("resources/bin/7z.exe"), dir.join("bin/7z.exe")] {
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/bin/7z.exe")
}

/// 下载进度事件载荷（stage: download / extract / done）
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TrainerProgress {
    trainer_id: String,
    stage: String,
    downloaded: u64,
    total: u64,
}

const DOWNLOAD_CANCELLED: &str = "__TRAINER_DOWNLOAD_CANCELLED__";

fn cancelled_error() -> String {
    DOWNLOAD_CANCELLED.to_string()
}

fn ensure_not_cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err(cancelled_error())
    } else {
        Ok(())
    }
}

#[tauri::command]
fn list_installed_trainers(
    state: tauri::State<AppState>,
) -> Vec<gm_core::trainers::install::InstalledTrainer> {
    let mut list = gm_core::trainers::install::scan_installed(&trainers_root(&state));
    // manifest 是安装那一刻的名字快照，不含繁体名；这里按游戏库现查补上，
    // 让"已安装"列表与检索/匹配列表走同一套命名规则（旧 manifest 无需重装）。
    let zh = state.trainer_zh.read().expect("trainer_zh 锁");
    for t in &mut list {
        t.zh_name_resolved = zh.get(&t.manifest.meta.game_name).map(String::from);
        t.zh_hant_resolved = zh.get_hant(&t.manifest.meta.game_name).map(String::from);
    }
    drop(zh);
    list
}

/// 读取 Windows「设置 → 网络和 Internet → 代理」里的系统代理。
///
/// reqwest **只认 HTTPS_PROXY / HTTP_PROXY 环境变量，从不读 Windows 的系统代理设置**。
/// 从资源管理器/开始菜单启动的应用拿不到这两个变量，于是所有请求走直连——
/// 实测 flingtrainer 的包直连 16–46 KB/s，走 Clash（127.0.0.1:7897）能到 150 KB/s 以上。
/// 这里把系统代理补上，环境变量仍然优先（方便临时指定别的节点）。
#[cfg(windows)]
fn system_proxy() -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;

    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            KEY_READ,
        )
        .ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").unwrap_or(0);
    if enabled == 0 {
        return None;
    }
    let server: String = key.get_value("ProxyServer").ok()?;
    parse_proxy_server(&server)
}

/// 解析注册表 `ProxyServer` 的两种写法："host:port" 或 "http=h:p;https=h:p;ftp=h:p"。
///
/// 只保留 http/https 两项，返回带 scheme 的地址；全是空值返回 None。
fn parse_proxy_server(server: &str) -> Option<String> {
    let (mut http, mut https) = (None, None);
    for part in server.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match part.split_once('=') {
            Some((scheme, addr)) => match scheme.trim().to_ascii_lowercase().as_str() {
                "https" => https = Some(addr.trim().to_string()),
                "http" => http = Some(addr.trim().to_string()),
                _ => {}
            },
            None => {
                http = Some(part.to_string());
                https = Some(part.to_string());
            }
        }
    }
    // 我们的请求全是 https，优先取 https 那一项
    let addr = https.or(http)?;
    if addr.is_empty() {
        return None;
    }
    Some(if addr.contains("://") {
        addr
    } else {
        format!("http://{addr}")
    })
}

#[cfg(not(windows))]
fn system_proxy() -> Option<String> {
    None
}

/// 代理地址的端口是否真的在监听。
///
/// 环境变量经常是被父进程顺手带进来的（早年的 shell、别的工具留下的），
/// 端口早就没了。不探测就会一直走死代理——表现为下载慢到几 KB/s 或直接超时。
/// 本机地址连不上会立刻 ECONNREFUSED，几乎不耗时；只有远端地址才会等满超时。
fn proxy_reachable(addr: &str) -> bool {
    use std::net::ToSocketAddrs;

    let hostport = addr
        .split("://")
        .nth(1)
        .unwrap_or(addr)
        .split('/')
        .next()
        .unwrap_or("")
        .trim();
    if hostport.is_empty() {
        return false;
    }
    let target = if hostport.contains(':') {
        hostport.to_string()
    } else {
        format!("{hostport}:1080")
    };
    let Ok(addrs) = target.to_socket_addrs() else {
        return false;
    };
    addrs
        .take(2)
        .any(|sa| std::net::TcpStream::connect_timeout(&sa, std::time::Duration::from_millis(1200)).is_ok())
}

/// 生效的代理地址：环境变量 > Windows 系统代理 > 直连（候选都先探活）
fn effective_proxy() -> Option<String> {
    let from_env = std::env::var("HTTPS_PROXY")
        .or_else(|_| std::env::var("https_proxy"))
        .or_else(|_| std::env::var("HTTP_PROXY"))
        .or_else(|_| std::env::var("http_proxy"))
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    if let Some(p) = from_env {
        if proxy_reachable(&p) {
            return Some(p);
        }
        eprintln!("[net] 环境变量里的代理 {p} 连不通，改用系统代理");
    }
    match system_proxy() {
        Some(p) if proxy_reachable(&p) => Some(p),
        _ => None,
    }
}

/// 下载客户端：站点要求 UA + Referer；代理走环境变量或 Windows 系统代理
fn download_client() -> Result<reqwest::blocking::Client, String> {
    let mut builder = reqwest::blocking::Client::builder()
        .no_proxy()
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
        )
        .connect_timeout(std::time::Duration::from_secs(15))
        // blocking 版 reqwest 没有 read_timeout，只能用总超时兜底：
        // 连接被挂起时不至于永久卡住（正常 648KB@23KB/s 约 28 秒，20MB 也够用）。
        .timeout(std::time::Duration::from_secs(300));
    if let Some(proxy) = effective_proxy() {
        builder = builder.proxy(reqwest::Proxy::all(&proxy).map_err(|e| format!("代理配置失败: {e}"))?);
    }
    builder.build().map_err(|e| e.to_string())
}

/// 由条目 id + 下载地址组装安装元数据（条目与附件都在目录里，前端只传这两个）
fn resolve_install_meta(
    state: &AppState,
    trainer_id: &str,
    download_url: &str,
) -> Result<gm_core::trainers::install::TrainerInstallMeta, String> {
    let registry = read_or_recover(&state.trainers);
    let Some((_source_id, entry)) = registry.find_entry(trainer_id) else {
        return Err(format!("目录里找不到修改器：{trainer_id}"));
    };
    let Some(dl) = entry.downloads.iter().find(|d| d.url == download_url) else {
        return Err("目录里找不到该下载地址（请刷新搜索）".to_string());
    };
    if dl.external {
        return Err("该来源只提供官网/网盘下载页，请使用「官网获取」手动下载".to_string());
    }
    Ok(gm_core::trainers::install::TrainerInstallMeta {
        trainer_id: entry.id.clone(),
        source_id: _source_id.to_string(),
        game_name: entry.game_name.clone(),
        zh_name: entry.zh_name.clone(),
        file: dl.file.clone(),
        download_url: dl.url.clone(),
        page_url: entry.page_url.clone(),
        date_added: dl.date_added.clone(),
        game_version: dl.game_version.clone(),
        options_count: dl.options_count,
        size_bytes: dl.size_bytes,
    })
}

/// 上报给前端的"分母"。
///
/// - `total == 0`：真的不知道总量，必须原样传 0，让前端画往返滑动条。
///   ⚠️ 这里绝不能回退成 `done`——那会让百分比恒等于 100%，进度条一直满格
///   （踩过：拿 `total.max(done)` 当分母，总量未知时每次都是 done/done = 100%）。
/// - `done` 超过分母 5% 以上：说明这个分母是错的（flingtrainer 页面标的 zip 体积
///   和实际下发的 exe 能差 80%）。与其让它卡在 100% 不动，不如承认"总量未知"，
///   交回滑动条——至少还在动。留 5% 容差，避免最后几个字节的抖动误判。
fn shown_total(total: u64, done: u64) -> u64 {
    if total == 0 || done > total + total / 20 {
        0
    } else {
        total
    }
}

/// 阻塞式下载 + 安装（进度事件照发）；调用方负责放在 spawn_blocking 里。
/// 7z 路径由命令层解析后显式传入（打包环境位于资源目录）。
fn download_and_install_blocking(
    app: &tauri::AppHandle,
    root: &std::path::Path,
    meta: &gm_core::trainers::install::TrainerInstallMeta,
    sevenz: &std::path::Path,
    cancel: &AtomicBool,
) -> Result<gm_core::trainers::install::InstalledTrainer, String> {
    use tauri::Emitter;

    let emit = |stage: &str, done: u64, total: u64| {
        let _ = app.emit(
            "trainer-download-progress",
            TrainerProgress {
                trainer_id: meta.trainer_id.clone(),
                stage: stage.to_string(),
                downloaded: done,
                total,
            },
        );
    };

    // 防重复（同一下载地址只装一次）
    if gm_core::trainers::install::installed_url_index(root).contains(&meta.download_url) {
        return Err("该修改器已安装".to_string());
    }
    ensure_not_cancelled(cancel)?;

    // 立即发一帧"连接中"进度：前端收到事件就把按钮换成进度条，
    // 否则要等重定向链走完（站点慢时数秒）界面才有反应
    emit("download", 0, 0);

    // 下载到临时目录（staging，失败整体清理）
    let tmp_dir = root.join(format!(".download-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
    let result = (|| -> Result<gm_core::trainers::install::InstalledTrainer, String> {
        let tmp_file = tmp_dir.join("package.bin");
        ensure_not_cancelled(cancel)?;

        // ⚠️ 下载方式的历史包袱，别踩第三次：
        //
        // ① 并行分段必须废掉：flingtrainer 的 CDN 元数据不一致
        //    （探测回 content-range 0-0/948445，实际单流拿到 1,635,328，
        //    且对 Range 的 end 位置处理不可靠），按探测值切段必然拼出损坏文件。
        // ② 用 Range 探测总长也不划算：实测探测要 7.9 秒，整套包下载只要 1.8 秒，
        //    探测比下载还慢，还没回来文件就下完了。
        // ③ 所以分母直接用目录里的 sizeBytes（`≈` 那个值，多数包误差 <0.1%），
        //    立刻就有百分比；万一它偏小（zip→exe 那种能差 80%），
        //    shown_total 会在超出 5% 后交回滑动条，不会卡在 100%。
        let url = reqwest::Url::parse(&meta.download_url)
            .map_err(|e| format!("下载地址无效: {e}"))?;
        let fallback_total = meta.size_bytes.unwrap_or(0);
        ensure_not_cancelled(cancel)?;
        let total = download::transfer(
            &url,
            &meta.page_url,
            &tmp_file,
            cancel,
            &emit,
            fallback_total,
        )?;

        ensure_not_cancelled(cancel)?;
        // 安装（解压/落位/写 manifest）。用实测字节数覆盖目录里声称的大小：
        // 目录值来自 flingtrainer 页面标的 zip 体积，实际下发的是 zip 里的 exe，
        // 两者能差 80%，装完还显示旧值用户会以为下错了包。
        let mut meta = meta.clone();
        if total > 0 {
            meta.size_bytes = Some(total);
        }
        emit("extract", 0, total);
        let outcome =
            gm_core::trainers::install::install_package(&tmp_file, &meta, root, sevenz)?;
        if cancel.load(Ordering::SeqCst) {
            gm_core::trainers::install::delete_installed(root, &outcome.folder)
                .map_err(|e| format!("已取消，但清理新安装文件失败: {e}"))?;
            return Err(cancelled_error());
        }
        emit("done", total, total);

        Ok(gm_core::trainers::install::InstalledTrainer {
            manifest: outcome.manifest,
            folder: outcome.folder.to_string_lossy().to_string(),
            // 新装的直接用安装时的名字；两语言回填由 list 命令统一做
            zh_name_resolved: None,
            zh_hant_resolved: None,
        })
    })();

    let _ = std::fs::remove_dir_all(&tmp_dir);
    result
}

/// 下载并安装一个修改器包（流式下载 + 进度事件 + 魔数嗅探安装）。
/// 防重复：已安装列表里有同一下载地址直接报错。
#[tauri::command]
async fn download_trainer(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    trainer_id: String,
    download_url: String,
) -> Result<gm_core::trainers::install::InstalledTrainer, String> {
    let meta = resolve_install_meta(&state, &trainer_id, &download_url)?;
    let root = trainers_root(&state);
    let sevenz = sevenz_path(&app);
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = lock_or_recover(&state.trainer_downloads);
        if downloads.contains_key(&trainer_id) {
            return Err("该修改器正在下载，请先取消或等待完成".to_string());
        }
        downloads.insert(trainer_id.clone(), Arc::clone(&cancel));
    }
    let join = tauri::async_runtime::spawn_blocking(move || {
        download_and_install_blocking(&app, &root, &meta, &sevenz, &cancel)
    })
    .await;
    lock_or_recover(&state.trainer_downloads).remove(&trainer_id);
    join.map_err(|e| format!("下载任务失败: {e}"))?
}

/// 就地更新：下载安装最新包，成功后删除旧包（旧包删除失败不影响新版可用）。
#[tauri::command]
async fn update_trainer(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    trainer_id: String,
    download_url: String,
    old_folder: String,
) -> Result<gm_core::trainers::install::InstalledTrainer, String> {
    let meta = resolve_install_meta(&state, &trainer_id, &download_url)?;
    let root = trainers_root(&state);
    let sevenz = sevenz_path(&app);
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = lock_or_recover(&state.trainer_downloads);
        if downloads.contains_key(&trainer_id) {
            return Err("该修改器正在下载，请先取消或等待完成".to_string());
        }
        downloads.insert(trainer_id.clone(), Arc::clone(&cancel));
    }
    let join = tauri::async_runtime::spawn_blocking(move || {
        let installed = download_and_install_blocking(&app, &root, &meta, &sevenz, &cancel)?;
        // 新包已就位，旧包尽力清理（失败仅记录，用户可手动删）
        if let Err(e) =
            gm_core::trainers::install::delete_installed(&root, std::path::Path::new(&old_folder))
        {
            eprintln!("[trainers] 旧包清理失败（不影响使用）: {e}");
        }
        Ok(installed)
    })
    .await;
    lock_or_recover(&state.trainer_downloads).remove(&trainer_id);
    join.map_err(|e| format!("更新任务失败: {e}"))?
}

/// 取消正在连接/下载的修改器任务；返回是否找到了在途任务。
#[tauri::command]
fn cancel_trainer_download(state: tauri::State<AppState>, trainer_id: String) -> bool {
    let downloads = lock_or_recover(&state.trainer_downloads);
    if let Some(flag) = downloads.get(&trainer_id) {
        flag.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

/// 启动已安装的修改器（ShellExecute，UAC 由 Windows 按 exe 声明处理）
#[tauri::command]
fn launch_installed_trainer(folder: String) -> Result<(), String> {
    gm_core::trainers::install::launch(std::path::Path::new(&folder))
}

/// 删除已安装的修改器包（引擎侧校验目录必须含有效 manifest 且位于根目录内）
#[tauri::command]
fn delete_installed_trainer(
    state: tauri::State<AppState>,
    folder: String,
) -> Result<(), String> {
    gm_core::trainers::install::delete_installed(&trainers_root(&state), std::path::Path::new(&folder))
}

/// 更新检查：已安装包 vs 目录最新包（判定键 = 下载地址）
#[tauri::command]
fn check_trainer_updates(state: tauri::State<AppState>) -> Vec<gm_core::trainers::TrainerUpdateInfo> {
    read_or_recover(&state.trainers).check_updates(&trainers_root(&state))
}

// ======================================================================
// 目录在线更新与 Defender 白名单
// ======================================================================

/// 修改器目录的在线更新地址（GitHub Release 资产；发布流程见 scripts/trainers/README.md）
const CATALOG_UPDATE_URL: &str =
    "https://github.com/LinkJudge/Game-Manage-Center/releases/latest/download/gm-trainers-fling.json";

/// 目录在线更新结果
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogUpdateResult {
    count: usize,
    generated_at: Option<String>,
}

/// 在线更新修改器目录：下载 → 完整校验通过才落盘到应用数据目录 → 整体重载注册表。
/// 校验失败的下载不会影响当前正在使用的目录。
#[tauri::command]
async fn update_trainer_catalog(app: tauri::AppHandle) -> Result<CatalogUpdateResult, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let client = download_client()?;
        let json = client
            .get(CATALOG_UPDATE_URL)
            .send()
            .map_err(|e| format!("下载目录失败: {e}"))?
            .error_for_status()
            .map_err(|e| {
                let status = e.status().unwrap_or_default();
                if status == reqwest::StatusCode::NOT_FOUND {
                    "发布页上还没有目录资产（gm-trainers-fling.json），需要先按 scripts/trainers/README.md 的流程发布一次".to_string()
                } else {
                    format!("目录下载被拒绝（{status}）")
                }
            })?
            .text()
            .map_err(|e| format!("读取目录数据失败: {e}"))?;

        // 完整校验（能解析出合法的 fling 来源才落盘）
        let source = gm_core::trainers::fling::FlingSource::from_json(&json)?;
        use gm_core::trainers::TrainerSource as _;
        let generated_at = source.generated_at().map(String::from);
        let count = source.entries().len();

        let dir = state.app_data_dir.join("trainers");
        std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {e}"))?;
        let tmp = dir.join("fling.json.tmp");
        std::fs::write(&tmp, &json).map_err(|e| format!("写入失败: {e}"))?;
        std::fs::rename(&tmp, dir.join("fling.json")).map_err(|e| format!("替换失败: {e}"))?;

        // 重载：内置目录在前，应用数据目录在后（后者胜出）
        let (reg, errs) =
            gm_core::trainers::TrainerRegistry::load_dirs(&[trainers_dir(&app), dir]);
        for e in &errs {
            eprintln!("[trainers] {e}");
        }
        *write_or_recover(&state.trainers) = reg;
        Ok(CatalogUpdateResult { count, generated_at })
    })
    .await
    .map_err(|e| format!("目录更新任务失败: {e}"))?
}

/// 把修改器根目录加入 Windows Defender 排除项（UAC 提权执行 Add-MpPreference）。
/// 修改器会改游戏内存，常被杀软误删；用户可自行选择是否添加。
#[tauri::command]
fn add_defender_exclusion(state: tauri::State<AppState>) -> Result<(), String> {
    let root = trainers_root(&state);
    // 内层脚本写临时 ps1（路径含空格也安全），外层 powershell 提权运行它并回传退出码
    let ps1 = std::env::temp_dir().join(format!("gm-defender-{}.ps1", std::process::id()));
    std::fs::write(&ps1, format!("Add-MpPreference -ExclusionPath '{}'", root.display()))
        .map_err(|e| format!("写入临时脚本失败: {e}"))?;
    let script = format!(
        "$p = Start-Process powershell -Verb RunAs -Wait -PassThru -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File','{}'; exit $p.ExitCode",
        ps1.display()
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| format!("无法运行 PowerShell: {e}"));
    let _ = std::fs::remove_file(&ps1);
    let out = out?;
    if !out.status.success() {
        let code = out.status.code().unwrap_or(-1);
        return Err(if code == 1223 {
            "已取消（未确认 UAC 弹窗）".to_string()
        } else {
            format!("未能添加 Defender 排除项（退出码 {code}），可能受安全策略限制")
        });
    }
    Ok(())
}

#[tauri::command]
fn get_settings(state: tauri::State<AppState>) -> AppSettings {
    lock_or_recover(&state.settings).clone()
}

// 命令层刻意用扁平的 Option 参数做补丁式更新（只改传入项），参数数随设置增长属预期
#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn save_settings(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    backup_path: Option<String>,
    max_backups: Option<u32>,
    compress_backups: Option<bool>,
    auto_backup_enabled: Option<bool>,
    close_to_tray: Option<bool>,
    trainer_path: Option<String>,
    steamgriddb_api_key: Option<String>,
    locale: Option<String>,
    webdav_url: Option<String>,
    webdav_username: Option<String>,
    webdav_password: Option<String>,
    webdav_enabled: Option<bool>,
) -> Result<AppSettings, String> {
    let was_enabled = lock_or_recover(&state.settings).auto_backup_enabled;
    let mut settings = lock_or_recover(&state.settings).clone();
    if let Some(path) = backup_path {
        settings.backup_path = if path.trim().is_empty() { None } else { Some(path) };
    }
    if let Some(max) = max_backups {
        settings.max_backups = max.clamp(1, 100);
    }
    if let Some(compress) = compress_backups {
        settings.compress_backups = compress;
    }
    if let Some(enabled) = auto_backup_enabled {
        settings.auto_backup_enabled = enabled;
    }
    if let Some(tray) = close_to_tray {
        settings.close_to_tray = tray;
    }
    if let Some(path) = trainer_path {
        settings.trainer_path = if path.trim().is_empty() { None } else { Some(path) };
    }
    if let Some(key) = steamgriddb_api_key {
        settings.steamgriddb_api_key = if key.trim().is_empty() {
            None
        } else {
            Some(key.trim().to_string())
        };
    }
    if let Some(value) = locale {
        // 只接受已知取值；"system" 与空串都归一为跟随系统
        settings.locale = match value.trim() {
            "zh" => Some("zh".to_string()),
            "en" => Some("en".to_string()),
            _ => None,
        };
    }
    if let Some(v) = webdav_url {
        settings.webdav_url = if v.trim().is_empty() {
            None
        } else {
            Some(v.trim().trim_end_matches('/').to_string())
        };
    }
    if let Some(v) = webdav_username {
        settings.webdav_username = if v.trim().is_empty() {
            None
        } else {
            Some(v.trim().to_string())
        };
    }
    if let Some(v) = webdav_password {
        // 密码允许留空（部分服务器匿名可写）；空串视为清除
        settings.webdav_password = if v.is_empty() { None } else { Some(v) };
    }
    if let Some(v) = webdav_enabled {
        settings.webdav_enabled = v;
    }
    state.persist(&settings)?;
    // 全局自动备份开关变化 → 立即应用（开启：扫描并挂线程；关闭：全部停止）
    if settings.auto_backup_enabled != was_enabled {
        let app2 = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = refresh_auto_backup_blocking(&app2) {
                eprintln!("[auto-backup] 应用全局开关失败: {e}");
            }
        });
    }
    Ok(settings)
}

/// 测试 WebDAV 连接：对根目录发 PROPFIND，能拿到 2xx/207 即视为可用
#[tauri::command]
fn test_webdav(
    url: String,
    username: Option<String>,
    password: Option<String>,
) -> Result<webdav::Info, String> {
    let trimmed = url.trim().trim_end_matches('/').to_string();
    if trimmed.is_empty() {
        return Err("请先填写 WebDAV 地址".into());
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err("地址需以 http:// 或 https:// 开头".into());
    }
    webdav::test(&webdav::Config {
        url: trimmed,
        username: username.filter(|s| !s.trim().is_empty()),
        password: password.filter(|s| !s.is_empty()),
    })
}


// ---------------------------------------------------------------- 云存档上传

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CloudUploadReport {
    uploaded: usize,
    skipped: usize,
    failed: usize,
    bytes: u64,
    errors: Vec<String>,
    stopped: Option<String>,
}

const CLOUD_DIR: &str = "GameManageCenter";
const CLOUD_SAVES: &str = "Saves";
const CLOUD_TRAINERS: &str = "Trainers";

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
enum CloudBackupKind {
    Save,
    Trainer,
}

#[derive(serde::Serialize)]
struct CloudBackupEntry {
    #[serde(flatten)]
    remote: webdav::RemoteEntry,
    kind: CloudBackupKind,
}

/// 遍历备份根目录：返回 (游戏目录名, 实例目录, 时间戳)
fn collect_instances(root: &std::path::Path) -> Vec<(String, std::path::PathBuf, String)> {
    let mut out = Vec::new();
    let Ok(games) = std::fs::read_dir(root) else { return out };
    let mut game_dirs: Vec<_> = games.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    game_dirs.sort();
    for game_dir in game_dirs {
        if !game_dir.is_dir() {
            continue;
        }
        let game_name = game_dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let Ok(insts) = std::fs::read_dir(&game_dir) else { continue };
        let mut inst_dirs: Vec<_> = insts.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        inst_dirs.sort();
        for inst in inst_dirs {
            let ts = if inst.is_dir() && inst.join("manifest.json").is_file() {
                inst.file_name()
            } else if inst.is_file() && inst.extension().is_some_and(|ext| ext == "zip") {
                inst.file_stem()
            } else {
                None
            };
            let Some(ts) = ts.map(|name| name.to_string_lossy().into_owned()) else { continue };
            if inst.is_file() && gm_core::backup::validate_date(&ts).is_err() {
                continue;
            }
            out.push((game_name.clone(), inst, ts));
        }
    }
    out
}

/// 从 manifest 读游戏名（比目录名更准，目录名可能被 sanitize 过）
fn manifest_title(instance_dir: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(instance_dir.join("manifest.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("title")
        .and_then(|t| t.as_str())
        .filter(|t| !t.trim().is_empty())
        .map(str::to_string)
}

fn upload_all_blocking(
    cfg: &webdav::Config,
    root: &std::path::Path,
    trainer_root: &std::path::Path,
) -> Result<CloudUploadReport, String> {
    let mut saves_on_server = std::collections::HashSet::new();
    let mut trainers_on_server = std::collections::HashSet::new();
    // An unreadable listing cannot safely be treated as an empty server.
    for entry in list_cloud_files(cfg)? {
        let name = entry.remote.path.rsplit('/').next().unwrap().to_owned();
        match entry.kind {
            CloudBackupKind::Save => saves_on_server.insert(name),
            CloudBackupKind::Trainer => trainers_on_server.insert(name),
        };
    }

    let tmp = tempfile::Builder::new().prefix("gm-cloud-upload-").tempdir()
        .map_err(|e| format!("创建临时目录失败: {e}"))?;
    let tmp_dir = tmp.path();

    let mut report = CloudUploadReport {
        uploaded: 0,
        skipped: 0,
        failed: 0,
        bytes: 0,
        errors: Vec::new(),
        stopped: None,
    };

    let instances = collect_instances(root);
    if !instances.is_empty() {
        webdav::ensure_dir(cfg, &[CLOUD_DIR, CLOUD_SAVES])?;
    }
    for (game_dir, instance, created) in instances {
        let extracted = tmp_dir.join("instance");
        let inst_dir = if instance.is_file() {
            if let Err(e) = gm_core::backup::extract_zip(&instance, &extracted) {
                report.failed += 1;
                report.errors.push(format!("{game_dir}: {e}"));
                let _ = std::fs::remove_dir_all(&extracted);
                continue;
            }
            &extracted
        } else {
            &instance
        };
        let title = manifest_title(inst_dir).unwrap_or(game_dir);
        let name = format!(
            "{}__{}.zip",
            gm_core::cloud::safe_name(&title),
            gm_core::cloud::safe_name(&created)
        );
        let bundle = if saves_on_server.contains(&name) {
            report.skipped += 1;
            None
        } else {
            let out_zip = tmp_dir.join(&name);
            let bundle = gm_core::cloud::build_bundle_indexed(
                inst_dir, instance.parent().unwrap(), &title, &created, &out_zip, true,
            ).and_then(|_| std::fs::read(&out_zip).map_err(|e| format!("读取压缩包失败：{e}")));
            let _ = std::fs::remove_file(&out_zip);
            Some(bundle)
        };
        if inst_dir == &extracted {
            let _ = std::fs::remove_dir_all(&extracted);
        }
        match bundle {
            Some(Ok(bytes)) => {
                let remote = format!("{CLOUD_DIR}/{CLOUD_SAVES}/{name}");
                if !send_cloud_backup(cfg, &remote, bytes, &mut report) {
                    return Ok(report);
                }
                saves_on_server.insert(name);
            }
            Some(Err(e)) => {
                report.failed += 1;
                report.errors.push(format!("{title}: {e}"));
            }
            None => {}
        }
    }

    let trainers = gm_core::trainers::install::scan_installed(trainer_root);
    if !trainers.is_empty() {
        if let Err(error) = webdav::ensure_dir(cfg, &[CLOUD_DIR, CLOUD_TRAINERS]) {
            report.stopped = Some(error);
            return Ok(report);
        }
        for trainer in trainers {
            match gm_core::cloud::build_trainer_bundle(trainer_root, &trainer) {
                Ok((name, _)) if trainers_on_server.contains(&name) => report.skipped += 1,
                Ok((name, bytes)) => {
                    let remote = format!("{CLOUD_DIR}/{CLOUD_TRAINERS}/{name}");
                    if !send_cloud_backup(cfg, &remote, bytes, &mut report) {
                        break;
                    }
                    trainers_on_server.insert(name);
                }
                Err(error) => {
                    report.failed += 1;
                    report.errors.push(format!("{}: {error}", trainer.manifest.meta.game_name));
                }
            }
        }
    }
    Ok(report)
}

fn send_cloud_backup(
    cfg: &webdav::Config, remote: &str, bytes: Vec<u8>, report: &mut CloudUploadReport,
) -> bool {
    match webdav::upload(cfg, remote, bytes) {
        Ok(count) => {
            report.uploaded += 1;
            report.bytes += count;
            true
        }
        Err(error) => {
            report.failed += 1;
            report.stopped = Some(error);
            false
        }
    }
}

/// 把全部备份打包上传到 WebDAV（云端已有的同名文件跳过）
#[tauri::command]
async fn upload_backups_to_webdav(
    state: tauri::State<'_, AppState>,
) -> Result<CloudUploadReport, String> {
    // ⚠️ 必须先取 root：backups_root() 内部会 lock settings，
    // 若放在下面的锁作用域里调用，同一线程重复加锁会直接死锁。
    let root = state.backups_root();
    let trainer_root = trainers_root(&state);
    let cfg = {
        let s = lock_or_recover(&state.settings);
        if !s.webdav_enabled {
            return Err("未启用云存档，请先在「设置 → 扩展」里打开".into());
        }
        let url = s
            .webdav_url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| "未配置 WebDAV 地址".to_string())?;
        webdav::Config {
            url,
            username: s.webdav_username.clone(),
            password: s.webdav_password.clone(),
        }
    };
    tauri::async_runtime::spawn_blocking(move || upload_all_blocking(&cfg, &root, &trainer_root))
        .await
        .map_err(|e| format!("任务失败: {e}"))?
}


#[derive(serde::Serialize)]
#[serde(untagged)]
enum CloudRestore {
    Save(gm_core::cloud::ExtractInfo),
    Trainer(gm_core::cloud::TrainerRestore),
}

fn download_cloud_file(
    cfg: &webdav::Config,
    file_name: &str,
    kind: CloudBackupKind,
    backups_root: &std::path::Path,
    trainer_root: &std::path::Path,
) -> Result<CloudRestore, String> {
    let (folder, name) = match (kind, file_name.split_once('/')) {
        (CloudBackupKind::Save, Some((CLOUD_SAVES, name))) => (Some(CLOUD_SAVES), name),
        (CloudBackupKind::Save, None) => (None, file_name), // Legacy saves.
        (CloudBackupKind::Trainer, Some((CLOUD_TRAINERS, name))) => (Some(CLOUD_TRAINERS), name),
        (CloudBackupKind::Trainer, None) => (Some(CLOUD_TRAINERS), file_name),
        _ => return Err("非法的云备份路径".into()),
    };
    if !name.ends_with(".zip") || name.contains(['/', '\\']) {
        return Err("非法的云备份路径".into());
    }
    let remote = match folder {
        Some(dir) => format!("{CLOUD_DIR}/{dir}/{name}"),
        None => format!("{CLOUD_DIR}/{name}"),
    };
    let bytes = webdav::download(cfg, &remote)?;
    if matches!(kind, CloudBackupKind::Trainer) {
        return gm_core::cloud::restore_trainer_bundle(bytes, trainer_root).map(CloudRestore::Trainer);
    }
    let tmp = tempfile::Builder::new().prefix("gm-cloud-download-").tempdir()
        .map_err(|e| format!("创建临时目录失败: {e}"))?;
    let tmp_zip = tmp.path().join("backup.zip");
    std::fs::write(&tmp_zip, &bytes).map_err(|e| format!("写入临时文件失败: {e}"))?;
    gm_core::cloud::extract_bundle(&tmp_zip, backups_root).map(CloudRestore::Save)
}

/// 从云端下载存档备份或恢复已安装的修改器。
#[tauri::command]
async fn download_cloud_backup(
    state: tauri::State<'_, AppState>,
    file_name: String,
    kind: Option<CloudBackupKind>,
) -> Result<CloudRestore, String> {
    // 同上：先取 root，避免与 settings 锁互相嵌套导致死锁
    let root = state.backups_root();
    let trainer_root = trainers_root(&state);
    let cfg = {
        let s = lock_or_recover(&state.settings);
        if !s.webdav_enabled {
            return Err("未启用云存档".into());
        }
        let url = s
            .webdav_url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| "未配置 WebDAV 地址".to_string())?;
        webdav::Config {
            url,
            username: s.webdav_username.clone(),
            password: s.webdav_password.clone(),
        }
    };

    tauri::async_runtime::spawn_blocking(move || {
        download_cloud_file(&cfg, &file_name, kind.unwrap_or(CloudBackupKind::Save), &root, &trainer_root)
    })
    .await
    .map_err(|e| format!("任务失败: {e}"))?
}

fn list_cloud_files(cfg: &webdav::Config) -> Result<Vec<CloudBackupEntry>, String> {
    let Some(entries) = webdav::list(cfg, CLOUD_DIR)? else { return Ok(Vec::new()) };
    let is_backup = |entry: &webdav::RemoteEntry| {
        !entry.is_dir && !entry.path.contains(['/', '\\']) && entry.path.ends_with(".zip")
    };
    let mut output = Vec::new();
    let mut saves = std::collections::HashSet::new();
    for (folder, kind) in [(CLOUD_SAVES, CloudBackupKind::Save), (CLOUD_TRAINERS, CloudBackupKind::Trainer)] {
        if !entries.iter().any(|entry| entry.is_dir && entry.path == folder) {
            continue;
        }
        let dir = format!("{CLOUD_DIR}/{folder}");
        let children = webdav::list(cfg, &dir)?.ok_or_else(|| format!("云备份目录已不存在：{dir}"))?;
        for mut remote in children.into_iter().filter(is_backup) {
            if matches!(kind, CloudBackupKind::Save) {
                saves.insert(remote.path.clone());
            }
            remote.path = format!("{folder}/{}", remote.path);
            output.push(CloudBackupEntry { remote, kind });
        }
    }
    output.extend(entries.into_iter().filter(is_backup).filter(|entry| !saves.contains(&entry.path))
        .map(|remote| CloudBackupEntry { remote, kind: CloudBackupKind::Save }));
    Ok(output)
}

/// 列出云端已有备份（文件名、大小、修改时间）
#[tauri::command]
async fn list_cloud_backups(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<CloudBackupEntry>, String> {
    let cfg = {
        let s = lock_or_recover(&state.settings);
        if !s.webdav_enabled {
            return Err("未启用云存档".into());
        }
        let url = s
            .webdav_url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| "未配置 WebDAV 地址".to_string())?;
        webdav::Config {
            url,
            username: s.webdav_username.clone(),
            password: s.webdav_password.clone(),
        }
    };
    tauri::async_runtime::spawn_blocking(move || list_cloud_files(&cfg))
        .await
        .map_err(|e| format!("任务失败: {e}"))?
}

#[cfg(test)]
mod cloud_tests;

#[tauri::command]
fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

#[tauri::command]
fn get_autostart(app: tauri::AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(app: tauri::AppHandle, enabled: bool) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let autolaunch = app.autolaunch();
    if enabled {
        autolaunch.enable().map_err(|e| e.to_string())?;
    } else {
        autolaunch.disable().map_err(|e| e.to_string())?;
    }
    Ok(autolaunch.is_enabled().unwrap_or(false))
}

// ======================================================================
// 环境探测与扫描命令
// ======================================================================

/// 校验一个 SQLite 文件确为有效的存档数据库（返回游戏条数）
fn validate_database(path: &std::path::Path) -> Result<i64, String> {
    let db = gm_core::database::Database::open_readonly(path)?;
    db.validate_catalog()
}

/// 当前存档数据库信息（条数 / 来源 / 更新时间）
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDatabaseInfo {
    pub count: i64,
    /// "user" = 应用内更新过；"bundled" = 随应用分发
    pub source: String,
    /// 文件最后修改时间（RFC3339；内置资源为构建时间）
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
}

#[tauri::command]
fn save_database_info(state: tauri::State<AppState>) -> Result<SaveDatabaseInfo, String> {
    let path = lock_or_recover(&state.db_path).clone();
    validate_database(&path)?;
    let count = gm_core::database::Database::open_readonly(&path)?.managed_game_count()?;
    let user_db = state.app_data_dir.join("database.db");
    let source = if path == user_db || path == state.app_data_dir.join("catalog-effective.db") { "user" } else { "bundled" }.to_string();
    let updated_at = std::fs::metadata(&path)
        .ok().and_then(|m| m.modified().ok())
        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        ;
    Ok(SaveDatabaseInfo { count, source, updated_at })
}

/// 应用内更新存档数据库：从发布页下载 → 校验 → 原子落盘到应用数据目录
/// → 热切换当前数据库并重建中文名索引。校验失败不影响正在使用的数据库。
#[tauri::command]
async fn update_save_database(app: tauri::AppHandle) -> Result<SaveDatabaseInfo, String> {
    use tauri::Manager;
    const DATABASE_URL: &str =
        "https://github.com/LinkJudge/Game-Manage-Center/releases/latest/download/gm-database.db";
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let client = download_client()?;
        let bytes = client
            .get(DATABASE_URL)
            .send()
            .map_err(|e| format!("下载数据库失败: {e}"))?
            .error_for_status()
            .map_err(|e| {
                let status = e.status().unwrap_or_default();
                if status == reqwest::StatusCode::NOT_FOUND {
                    "发布页上还没有数据库资产（gm-database.db），需要先发布一次".to_string()
                } else {
                    format!("数据库下载被拒绝（{status}）")
                }
            })?
            .bytes()
            .map_err(|e| format!("读取数据库失败: {e}"))?;

        // 校验：先落临时文件再整体验证，失败的下载不碰现有数据库
        let target = state.app_data_dir.join("database.db");
        let tmp = state.app_data_dir.join("database.db.tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| format!("写入临时文件失败: {e}"))?;
        let (count, zh) = (|| {
            let db = gm_core::database::Database::open_readonly(&tmp)?;
            let count = db.validate_catalog()?;
            let zh = gm_core::trainers::ZhNameIndex::build_full(db.title_names()?);
            Ok::<_, String>((count, zh))
        })().map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("下载数据库校验失败: {e}")
        })?;
        std::fs::rename(&tmp, &target).map_err(|e| format!("替换数据库失败: {e}"))?;
        let effective = gm_core::catalog_overlay::prepare_user_catalog(
            &target, &state.bundled_db_path, &state.app_data_dir.join("catalog-effective.db"),
        )?;
        *lock_or_recover(&state.db_path) = effective.path;
        *write_or_recover(&state.trainer_zh) = zh;

        let updated_at = std::fs::metadata(&target)
            .ok().and_then(|m| m.modified().ok())
            .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
            ;
        Ok(SaveDatabaseInfo {
            count,
            source: "user".to_string(),
            updated_at,
        })
    })
    .await
    .map_err(|e| format!("数据库更新任务失败: {e}"))?
}

#[tauri::command]
async fn scan_installed_games(
    state: tauri::State<'_, AppState>,
    all_accounts: Option<bool>,
    previous_game_ids: Option<Vec<i64>>,
) -> Result<gm_core::scanner::ScanOutput, String> {
    let db_path = lock_or_recover(&state.db_path).clone();
    let customs_path = state.custom_games_path.clone();
    let backups_root = state.backups_root();
    tauri::async_runtime::spawn_blocking(move || {
        let db = gm_core::database::Database::open_readonly(&db_path)?;
        let env = gm_core::detect::detect();
        let home = home_dir();
        let customs = gm_core::custom::load(&customs_path);
        let mut known_ids: Vec<i64> = gm_core::backup::backup_counts(&backups_root)
            .into_iter().filter_map(|(id, count)| (count > 0).then_some(id)).collect();
        known_ids.extend(previous_game_ids.unwrap_or_default());
        gm_core::scanner::quick_scan_with_history(&db, &env, &home, all_accounts.unwrap_or(false), &customs, &known_ids)
    })
    .await
    .map_err(|e| format!("扫描任务失败: {e}"))?
}

#[tauri::command]
async fn scan_deep_games(
    state: tauri::State<'_, AppState>,
    all_accounts: Option<bool>,
) -> Result<gm_core::scanner::ScanOutput, String> {
    let db_path = lock_or_recover(&state.db_path).clone();
    let customs_path = state.custom_games_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = gm_core::database::Database::open_readonly(&db_path)?;
        let env = gm_core::detect::detect();
        let home = home_dir();
        let customs = gm_core::custom::load(&customs_path);
        gm_core::scanner::deep_scan(&db, &env, &home, all_accounts.unwrap_or(false), &customs)
    })
    .await
    .map_err(|e| format!("深度扫描任务失败: {e}"))?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameInstall {
    id: i64,
    path: PathBuf,
    #[serde(default)]
    package_families: Vec<String>,
}

#[tauri::command]
async fn running_game_starts(installs: Vec<GameInstall>) -> Result<HashMap<i64, u64>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use sysinfo::{ProcessRefreshKind, System, UpdateKind};

        let installs: Vec<_> = installs.into_iter()
            .filter(|install| install.path.is_absolute() && install.path.parent().is_some())
            .map(|mut install| {
                install.path = process_path(&install.path);
                install
            })
            .collect();
        let mut starts = HashMap::new();
        if installs.is_empty() {
            return starts;
        }
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessRefreshKind::new().with_exe(UpdateKind::OnlyIfNotSet),
        );
        let has_packages = installs.iter().any(|install| !install.package_families.is_empty());
        for process in system.processes().values() {
            let exe = process.exe().map(process_path);
            let name = exe.as_deref().and_then(std::path::Path::file_name)
                .and_then(|name| name.to_str()).unwrap_or_else(|| process.name());
            let helper = name.to_ascii_lowercase();
            let helper = helper.strip_suffix(".exe").unwrap_or(&helper);
            if helper.contains("crashreport") || helper.contains("crashhandler")
                || helper.contains("crashpad")
                || helper.starts_with("unins") || helper.starts_with("vc_redist")
                || ["setup", "install", "dxsetup", "gamelaunchhelper", "launcher"].contains(&helper)
            {
                continue;
            }
            let Some(started) = process.start_time().checked_mul(1000).filter(|ms| *ms > 0) else {
                continue;
            };
            let parent = exe.as_deref().and_then(std::path::Path::parent);
            let mut matches = matching_game_ids(&installs, parent, None);
            if matches.is_empty() && has_packages {
                let family = process_package_family(process.pid().as_u32());
                matches = matching_game_ids(&installs, None, family.as_deref());
            }
            for id in matches {
                starts.entry(id).and_modify(|latest: &mut u64| *latest = (*latest).max(started))
                    .or_insert(started);
            }
        }
        starts
    }).await.map_err(|error| error.to_string())
}

fn matching_game_ids(installs: &[GameInstall], parent: Option<&std::path::Path>, family: Option<&str>) -> Vec<i64> {
    if let Some(family) = family {
        return installs.iter().filter(|install| {
            install.package_families.iter().any(|value| value.eq_ignore_ascii_case(family))
        }).map(|install| install.id).collect();
    }
    let Some(parent) = parent else { return Vec::new(); };
    let candidates = installs.iter().filter(|install| parent.starts_with(&install.path));
    let depth = candidates.clone().map(|install| install.path.components().count()).max();
    candidates.filter(|install| Some(install.path.components().count()) == depth)
        .map(|install| install.id).collect()
}

#[cfg(test)]
#[test]
fn game_activity_finds_a_packaged_game_without_a_matching_exe_directory() {
    let game = GameInstall {
        id: 26177,
        path: PathBuf::from("library/minecraft/content"),
        package_families: vec!["microsoft.minecraftuwp_8wekyb3d8bbwe".into()],
    };
    let installs = [game];
    let different_root = std::path::Path::new("windowsapps/Microsoft.MinecraftUWP_1.0");
    assert!(matching_game_ids(&installs, Some(different_root), None).is_empty());
    assert_eq!(matching_game_ids(&installs, None, Some("Microsoft.MinecraftUWP_8wekyb3d8bbwe")), vec![26177]);
    assert!(matching_game_ids(&installs, None, Some("Microsoft.MinecraftWindowsBeta_8wekyb3d8bbwe")).is_empty());
}

#[cfg(windows)]
fn process_package_family(pid: u32) -> Option<String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS},
        Storage::Packaging::Appx::GetPackageFamilyName,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    let mut buffer = [0u16; 128];
    let mut len = buffer.len() as u32;
    // Query the installed Windows package identity using a read-only process handle.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let result = GetPackageFamilyName(process, &mut len, buffer.as_mut_ptr());
        CloseHandle(process);
        (result == ERROR_SUCCESS && len > 1 && len as usize <= buffer.len())
            .then(|| String::from_utf16_lossy(&buffer[..len as usize - 1]))
    }
}

#[cfg(not(windows))]
fn process_package_family(_: u32) -> Option<String> {
    None
}

fn process_path(path: &std::path::Path) -> PathBuf {
    #[cfg(windows)]
    {
        let normalized = path.to_string_lossy().replace('/', "\\");
        let normalized = normalized.strip_prefix(r"\\?\").unwrap_or(&normalized);
        PathBuf::from(normalized.to_lowercase())
    }
    #[cfg(not(windows))]
    path.to_path_buf()
}

// ======================================================================
// 自定义游戏命令
// ======================================================================

#[tauri::command]
fn list_custom_games(state: tauri::State<AppState>) -> Vec<gm_core::custom::CustomGame> {
    gm_core::custom::load(&state.custom_games_path)
}

#[tauri::command]
fn save_custom_games(
    state: tauri::State<AppState>,
    games: Vec<gm_core::custom::CustomGame>,
) -> Result<Vec<gm_core::custom::CustomGame>, String> {
    let mut games = games;
    gm_core::custom::assign_ids(&mut games);
    // 清洗：去掉空名字/空路径的条目
    games.retain(|g| !g.name.trim().is_empty() && !g.paths.is_empty());
    gm_core::custom::save(&state.custom_games_path, &games)?;
    Ok(games)
}

#[tauri::command]
fn pick_file(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .blocking_pick_file()
        .map(|p| p.to_string())
}

// ======================================================================
// 备份与恢复命令
// ======================================================================

#[tauri::command]
async fn backup_game(
    state: tauri::State<'_, AppState>,
    pcgw_id: i64,
    all_accounts: Option<bool>,
) -> Result<String, String> {
    let db_path = lock_or_recover(&state.db_path).clone();
    let customs_path = state.custom_games_path.clone();
    let root = state.backups_root();
    let max = state.max_backups();
    let compress = state.compress();
    tauri::async_runtime::spawn_blocking(move || {
        let db = gm_core::database::Database::open_readonly(&db_path)?;
        let customs = gm_core::custom::load(&customs_path);
        let entry = backup_entry(&db, &customs, pcgw_id)?
            .ok_or_else(|| if pcgw_id <= -(1i64 << 50) { "没有找到可备份的存档文件".to_string() } else { format!("数据库里没有 pcgw_id = {pcgw_id} 的游戏") })?;
        let env = gm_core::installed::bind_catalog(&db, &gm_core::detect::detect())?;
        let home = home_dir();
        let scanned =
            gm_core::scanner::scan_game(&entry, &env, &home, all_accounts.unwrap_or(false));
        if scanned.resolved_files.is_empty() {
            return Err("没有找到可备份的存档文件".to_string());
        }
        gm_core::backup::backup_game(&entry, &scanned.resolved_files, &root, max, compress)
    })
    .await
    .map_err(|e| format!("备份任务失败: {e}"))?
}

fn backup_entry(
    db: &gm_core::database::Database,
    customs: &[gm_core::custom::CustomGame],
    id: i64,
) -> Result<Option<gm_core::database::GameEntry>, String> {
    if id < 0 {
        return Ok(customs.iter().find(|game| game.id == id).map(gm_core::custom::to_game_entry));
    }
    db.get_game(id)
}

#[tauri::command]
async fn list_backups(
    state: tauri::State<'_, AppState>,
    pcgw_id: i64,
) -> Result<Option<gm_core::backup::GameBackups>, String> {
    let root = state.backups_root();
    tauri::async_runtime::spawn_blocking(move || {
        gm_core::backup::list_backups(&root, pcgw_id)
    })
    .await
    .map_err(|e| format!("任务失败: {e}"))?
}

#[tauri::command]
async fn check_restore_conflict(
    state: tauri::State<'_, AppState>,
    pcgw_id: i64,
    date: String,
) -> Result<gm_core::restore::ConflictInfo, String> {
    let root = state.backups_root();
    let db_path = lock_or_recover(&state.db_path).clone();
    let customs_path = state.custom_games_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = gm_core::database::Database::open_readonly(&db_path)?;
        let customs = gm_core::custom::load(&customs_path);
        let entry = backup_entry(&db, &customs, pcgw_id)?
            .ok_or_else(|| if pcgw_id <= -(1i64 << 50) { "没有找到可备份的存档文件".to_string() } else { format!("数据库里没有 pcgw_id = {pcgw_id} 的游戏") })?;
        let env = gm_core::installed::bind_catalog(&db, &gm_core::detect::detect())?;
        let home = home_dir();
        let game = gm_core::backup::list_backups(&root, pcgw_id)?
            .ok_or_else(|| "该游戏还没有任何备份".to_string())?;
        gm_core::restore::check_restore_conflict(&root, &game, &date, &env, &home).map(|mut info| {
            // 目标不存在时视为无冲突（本地没有存档就谈不上覆盖）
            if entry
                .install_folder
                .as_deref()
                .and_then(|f| gm_core::scanner::find_install_path(f, &env.install_paths))
                .is_none()
                && info.local_ms.is_none()
            {
                info.conflict = false;
            }
            info
        })
    })
    .await
    .map_err(|e| format!("任务失败: {e}"))?
}

#[tauri::command]
async fn restore_backup(
    state: tauri::State<'_, AppState>,
    pcgw_id: i64,
    date: String,
    force: Option<bool>,
) -> Result<gm_core::restore::RestoreResult, String> {
    let root = state.backups_root();
    tauri::async_runtime::spawn_blocking(move || {
        let env = gm_core::detect::detect();
        let home = home_dir();
        let game = gm_core::backup::list_backups(&root, pcgw_id)?
            .ok_or_else(|| "该游戏还没有任何备份".to_string())?;
        gm_core::restore::restore_backup(&root, &game, &date, &env, &home, force.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("任务失败: {e}"))?
}

#[tauri::command]
async fn list_all_backups(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<gm_core::backup::GameBackups>, String> {
    let root = state.backups_root();
    tauri::async_runtime::spawn_blocking(move || gm_core::backup::list_all_backups(&root))
        .await
        .map_err(|e| format!("任务失败: {e}"))?
}

#[tauri::command]
async fn delete_backup(
    state: tauri::State<'_, AppState>,
    pcgw_id: i64,
    date: String,
) -> Result<(), String> {
    let root = state.backups_root();
    tauri::async_runtime::spawn_blocking(move || {
        gm_core::backup::delete_backup(&root, pcgw_id, &date)
    })
    .await
    .map_err(|e| format!("任务失败: {e}"))?
}

#[tauri::command]
async fn set_backup_permanent(
    state: tauri::State<'_, AppState>,
    pcgw_id: i64,
    date: String,
    permanent: bool,
) -> Result<(), String> {
    let root = state.backups_root();
    tauri::async_runtime::spawn_blocking(move || {
        gm_core::backup::set_backup_permanent(&root, pcgw_id, &date, permanent)
    })
    .await
    .map_err(|e| format!("任务失败: {e}"))?
}

// ======================================================================
// 自动备份命令
// ======================================================================
// 自动备份（全局开关）
// ======================================================================

/// 依据全局开关同步自动备份：
/// 开启 → 为所有已安装游戏挂"存档变化即备份" + "游戏退出时备份"两条线程；
/// 关闭 → 全部停止。返回本轮新启动的任务数。
fn refresh_auto_backup_blocking(app: &tauri::AppHandle) -> Result<usize, String> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    if !required_update::background_allowed() { return Ok(0); }
    let settings = lock_or_recover(&state.settings).clone();
    if !settings.auto_backup_enabled {
        lock_or_recover(auto_backup::manager()).stop_all();
        return Ok(0);
    }
    let db_path = lock_or_recover(&state.db_path).clone();
    let root = state.backups_root();
    let max = state.max_backups();
    let compress = state.compress();
    let customs_path = state.custom_games_path.clone();
    let output = gm_core::scanner::quick_scan(
        &gm_core::database::Database::open_readonly(&db_path)?,
        &gm_core::detect::detect(),
        &home_dir(),
        false,
        &gm_core::custom::load(&customs_path),
    )?;
    let keep: Vec<i64> = output.games.iter().filter(|g| !g.resolved_files.is_empty()).map(|g| g.entry.pcgw_id).collect();
    let mut started = 0usize;
    {
        let mut manager = lock_or_recover(auto_backup::manager());
        if !required_update::background_allowed() { return Ok(0); }
        manager.retain(&keep); // 停止已不在列表中的游戏（卸载/移除）
        for game in &output.games {
            if game.resolved_files.is_empty() { continue; }
            let id = game.entry.pcgw_id;
            if manager.is_active(id) {
                continue; // 已在监测，不重复挂线程
            }
            let paths: Vec<PathBuf> = game
                .resolved_files
                .iter()
                .map(|r| PathBuf::from(&r.resolved))
                .collect();
            manager.start_watcher(id, paths, db_path.clone(), root.clone(), max, compress);
            started += 1;
            if id >= 0 {
                if let Some(ip) = &game.install_path {
                    let exes = auto_backup::collect_exe_names(std::path::Path::new(ip));
                    manager.start_exit(id, exes, db_path.clone(), root.clone(), max, compress);
                    started += 1;
                }
            }
        }
    }
    Ok(started)
}

// 批量操作 / 备份迁移 / 打开目录
// ======================================================================

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchResult {
    pub pcgw_id: i64,
    pub title: String,
    pub ok: bool,
    pub message: Option<String>,
}

#[tauri::command]
async fn batch_backup(
    state: tauri::State<'_, AppState>,
    ids: Vec<i64>,
) -> Result<Vec<BatchResult>, String> {
    let db_path = lock_or_recover(&state.db_path).clone();
    let customs_path = state.custom_games_path.clone();
    let root = state.backups_root();
    let max = state.max_backups();
    let compress = state.compress();
    tauri::async_runtime::spawn_blocking(move || {
        let db = gm_core::database::Database::open_readonly(&db_path)?;
        let customs = gm_core::custom::load(&customs_path);
        let env = gm_core::installed::bind_catalog(&db, &gm_core::detect::detect())?;
        let home = home_dir();
        let mut out = Vec::new();
        for id in ids {
            let result = (|| -> Result<String, String> {
                let entry = backup_entry(&db, &customs, id)?
                    .ok_or_else(|| if id <= -(1i64 << 50) { "没有找到可备份的存档文件".to_string() } else { format!("数据库里没有 pcgw_id = {id} 的游戏") })?;
                let scanned = gm_core::scanner::scan_game(&entry, &env, &home, false);
                if scanned.resolved_files.is_empty() {
                    return Err("没有找到可备份的存档文件".to_string());
                }
                gm_core::backup::backup_game(&entry, &scanned.resolved_files, &root, max, compress)
            })();
            // 失败时标题从库里补（备份成功时 result 里已有路径，标题单独查）
            let title = backup_entry(&db, &customs, id)
                .ok()
                .flatten()
                .map(|e| e.title)
                .or_else(|| env.installed_games.iter().find(|g|gm_core::installed::local_id(g)==id).map(|g|g.title.clone()))
                .unwrap_or_else(|| id.to_string());
            out.push(BatchResult {
                pcgw_id: id,
                title,
                ok: result.is_ok(),
                message: result.err(),
            });
        }
        Ok(out)
    })
    .await
    .map_err(|e| format!("批量任务失败: {e}"))?
}

#[tauri::command]
async fn batch_restore_latest(
    state: tauri::State<'_, AppState>,
    ids: Vec<i64>,
) -> Result<Vec<BatchResult>, String> {
    let root = state.backups_root();
    let db_path = lock_or_recover(&state.db_path).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = gm_core::database::Database::open_readonly(&db_path)?;
        let env = gm_core::installed::bind_catalog(&db, &gm_core::detect::detect())?;
        let home = home_dir();
        let mut out = Vec::new();
        for id in ids {
            let title = db
                .get_game(id)
                .ok()
                .flatten()
                .map(|e| e.title)
                .or_else(|| env.installed_games.iter().find(|g|gm_core::installed::local_id(g)==id).map(|g|g.title.clone()))
                .unwrap_or_else(|| id.to_string());
            let result = (|| -> Result<String, String> {
                let game = gm_core::backup::list_backups(&root, id)?
                    .ok_or_else(|| "没有任何备份".to_string())?;
                let latest = &game.backups[0];
                let conflict =
                    gm_core::restore::check_restore_conflict(&root, &game, &latest.date, &env, &home)?;
                if conflict.conflict {
                    return Err("本地存档较新，已跳过（请单独恢复并确认）".to_string());
                }
                gm_core::restore::restore_backup(&root, &game, &latest.date, &env, &home, false)
                    .map(|r| format!("恢复 {} 个路径", r.restored_paths))
            })();
            out.push(BatchResult {
                pcgw_id: id,
                title,
                ok: result.is_ok(),
                message: result.err(),
            });
        }
        Ok(out)
    })
    .await
    .map_err(|e| format!("批量任务失败: {e}"))?
}

#[tauri::command]
async fn migrate_backups(
    state: tauri::State<'_, AppState>,
    new_path: String,
) -> Result<usize, String> {
    let old_root = state.backups_root();
    let new_root = std::path::PathBuf::from(&new_path);
    let moved = tauri::async_runtime::spawn_blocking(move || -> Result<usize, String> {
        if old_root == new_root {
            return Ok(0);
        }
        std::fs::create_dir_all(&new_root).map_err(|e| format!("创建新目录失败: {e}"))?;
        let mut moved = 0usize;
        for entry in std::fs::read_dir(&old_root).map_err(|e| e.to_string())?.flatten() {
            if !entry.metadata().map(|m| m.is_dir()).unwrap_or(false) {
                continue;
            }
            let dest = new_root.join(entry.file_name());
            // 同盘直接改名；跨盘退化为复制 + 删除
            if std::fs::rename(entry.path(), &dest).is_err() {
                gm_core::backup::copy_dir_recursive(&entry.path(), &dest)?;
                std::fs::remove_dir_all(entry.path()).map_err(|e| e.to_string())?;
            }
            moved += 1;
        }
        Ok(moved)
    })
    .await
    .map_err(|e| format!("迁移任务失败: {e}"))??;

    // 迁移成功后才切换设置里的备份位置
    let mut settings = lock_or_recover(&state.settings).clone();
    settings.backup_path = Some(new_path);
    state.persist(&settings)?;
    Ok(moved)
}

#[tauri::command]
fn open_game_backup_folder(
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
    pcgw_id: i64,
) -> Result<(), String> {
    // 只打开已存在的游戏备份目录；绝不创建——未备份的游戏在右键菜单里不出现此项
    let dir = gm_core::backup::game_dir_for(&state.backups_root(), pcgw_id)
        .ok_or_else(|| "该游戏还没有备份记录".to_string())?;
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// 各游戏的备份数量（右键菜单"是否已备份"的判断依据）
#[tauri::command]
fn backup_counts(state: tauri::State<AppState>) -> std::collections::HashMap<i64, u32> {
    gm_core::backup::backup_counts(&state.backups_root())
}

/// 打开存档所在文件夹：路径是目录就开它本身，是文件就开父目录
#[tauri::command]
fn open_save_folder(app: tauri::AppHandle, path: String) -> Result<(), String> {
    let p = std::path::PathBuf::from(&path);
    if !p.exists() {
        return Err(format!("路径不存在: {path}"));
    }
    let dir = if p.is_dir() {
        p
    } else {
        p.parent()
            .map(std::path::PathBuf::from)
            .ok_or_else(|| "无法定位父目录".to_string())?
    };
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

/// 获取游戏方形封面（带本地磁盘缓存；失败时返回 null，由前端回退字母图标）
#[tauri::command]
async fn get_game_cover(
    state: tauri::State<'_, AppState>,
    title: String,
    pcgw_id: Option<i64>,
    steam_id: Option<String>,
    install_path: Option<String>,
) -> Result<Option<String>, String> {
    let app_data_dir = state.app_data_dir.clone();
    let db_path = lock_or_recover(&state.db_path).clone();
    tauri::async_runtime::spawn_blocking(move || {
        game_cover::fetch_cover(
            &app_data_dir,
            &db_path,
            &title,
            pcgw_id,
            steam_id,
            install_path,
        )
    })
    .await
    .map_err(|e| format!("封面任务失败: {e}"))?
}

/// 清空已下载的游戏封面缓存
#[tauri::command]
fn clear_game_cover_cache(state: tauri::State<AppState>) -> Result<u64, String> {
    game_cover::clear_cache(&state.app_data_dir)
}

fn steamgriddb_key(state: &AppState) -> Result<String, String> {
    state
        .settings
        .lock()
        .unwrap()
        .steamgriddb_api_key
        .clone()
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| "请先在 设置 → 游戏图标 中配置 SteamGridDB API Key".to_string())
}

#[tauri::command]
fn steamgriddb_status(state: tauri::State<AppState>) -> bool {
    steamgriddb_key(&state).is_ok()
}

/// 搜索 SteamGridDB 候选图标
#[tauri::command]
async fn steamgriddb_candidates(
    state: tauri::State<'_, AppState>,
    title: String,
    steam_id: Option<String>,
    pcgw_id: Option<i64>,
) -> Result<steamgriddb::SgdbOptions, String> {
    let api_key = steamgriddb_key(&state)?;
    let db_path = lock_or_recover(&state.db_path).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let appid = game_cover::resolve_steam_appid(
            &db_path,
            &title,
            pcgw_id,
            steam_id.as_deref(),
        );
        steamgriddb::search_candidates(&api_key, &title, appid.as_deref())
    })
    .await
    .map_err(|e| format!("搜索任务失败: {e}"))?
}

/// 应用选中的 SteamGridDB 图标
#[tauri::command]
async fn steamgriddb_apply_cover(
    state: tauri::State<'_, AppState>,
    title: String,
    pcgw_id: Option<i64>,
    steam_id: Option<String>,
    candidate_url: String,
) -> Result<String, String> {
    let app_data_dir = state.app_data_dir.clone();
    let db_path = lock_or_recover(&state.db_path).clone();
    tauri::async_runtime::spawn_blocking(move || {
        steamgriddb::apply_candidate(
            &app_data_dir,
            &db_path,
            &title,
            pcgw_id,
            steam_id,
            &candidate_url,
        )
    })
    .await
    .map_err(|e| format!("应用图标失败: {e}"))?
}

/// 批量补全缺失封面
#[tauri::command]
async fn steamgriddb_fill_missing(
    state: tauri::State<'_, AppState>,
    requests: Vec<steamgriddb::CoverLookup>,
) -> Result<steamgriddb::FillSummary, String> {
    let api_key = steamgriddb_key(&state)?;
    let app_data_dir = state.app_data_dir.clone();
    let db_path = lock_or_recover(&state.db_path).clone();
    tauri::async_runtime::spawn_blocking(move || {
        steamgriddb::fill_missing(&api_key, &app_data_dir, &db_path, requests)
    })
    .await
    .map_err(|e| format!("补全任务失败: {e}"))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            use tauri::Manager;
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        // 更新策略通过本仓库的 Release 附件分发。
        .setup(|app| {
            use tauri::Manager;
            let app_data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("无法定位应用数据目录: {e}"))?;

            // 产品改名一次性迁移：旧标识符数据目录 → 新标识符（设置/自定义游戏/修改器/备份跟随）
            if let Some(old_dir) = app_data_dir.parent().map(|p| p.join("com.gamemanager.app")) {
                if old_dir.exists() && !app_data_dir.exists() {
                    if let Err(e) = std::fs::rename(&old_dir, &app_data_dir) {
                        // 跨盘等场景退化为复制（保留旧目录兜底）
                        gm_core::backup::copy_dir_recursive(&old_dir, &app_data_dir)
                            .map_err(|ce| format!("迁移失败: rename {e}; copy {ce}"))?;
                    }
                    eprintln!("[migrate] 数据目录已迁移: {} → {}", old_dir.display(), app_data_dir.display());
                }
            }

            let settings_path = app_data_dir.join("settings.json");
            let settings = AppSettings::load(&settings_path);
            let mut db_path = database_path(app.handle()).unwrap_or_else(|_| PathBuf::new());
            // Development runs exercise the catalog exported in this checkout.
            let dev_catalog = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/database.db");
            let use_dev_catalog = cfg!(debug_assertions) && dev_catalog.is_file();
            if use_dev_catalog {
                db_path = dev_catalog;
            }
            let bundled_db_path = db_path.clone();

            // 用户更新过的存档数据库优先于内置资源（更新功能写入 app_data/database.db）
            let user_db = app_data_dir.join("database.db");
            if !use_dev_catalog && user_db != db_path && user_db.exists() {
                let valid = gm_core::database::Database::open_readonly(&user_db)
                    .and_then(|db| db.validate_catalog())
                    .map(|n| n > 0)
                    .unwrap_or(false);
                if valid {
                    eprintln!("[database] 使用用户更新的存档数据库: {}", user_db.display());
                    db_path = user_db.clone();
                } else {
                    eprintln!("[database] 用户数据库损坏，回退内置资源");
                }
            }

            if db_path == user_db && !bundled_db_path.as_os_str().is_empty() {
                match gm_core::catalog_overlay::prepare_user_catalog(
                    &user_db, &bundled_db_path, &app_data_dir.join("catalog-effective.db"),
                ) {
                    Ok(effective) => {
                        if effective.filled_games > 0 {
                            eprintln!("[database] 从内置目录补齐 {} 个游戏的空路径，原用户库保持不变", effective.filled_games);
                        }
                        db_path = effective.path;
                    }
                    Err(e) => eprintln!("[database] 路径补全未启用，继续使用原用户库: {e}"),
                }
            }

            // 修改器目录：内置 resources/trainers + 用户更新目录 app_data/trainers
            // （后者覆盖同来源，缺目录降级为空注册表）
            let (trainers, trainer_errors) = gm_core::trainers::TrainerRegistry::load_dirs(&[
                trainers_dir(app.handle()),
                app_data_dir.join("trainers"),
            ]);
            for e in &trainer_errors {
                eprintln!("[trainers] {e}");
            }
            let trainer_zh = gm_core::database::Database::open_readonly(&db_path)
                .and_then(|db| db.title_names())
                .map(gm_core::trainers::ZhNameIndex::build_full)
                .unwrap_or_else(|e| {
                    eprintln!("[trainers] 中文名索引构建失败: {e}");
                    gm_core::trainers::ZhNameIndex::empty()
                });

            app.manage(required_update::RequiredUpdateState::load(app_data_dir.join("update-policy.json")));

            app.manage(AppState {
                settings: Mutex::new(settings),
                db_path: Mutex::new(db_path),
                bundled_db_path,
                settings_path,
                custom_games_path: app_data_dir.join("custom_games.json"),
                app_data_dir: app_data_dir.clone(),
                trainers: std::sync::RwLock::new(trainers),
                trainer_zh: std::sync::RwLock::new(trainer_zh),
                trainer_downloads: Mutex::new(HashMap::new()),
            });

            // 系统托盘：显示主窗口 / 打开备份文件夹 / 退出
            use tauri::{
                menu::{Menu, MenuItem},
                tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
            };
            let show = MenuItem::with_id(app, "show", "显示主窗口", true, None::<&str>)?;
            let open_backups =
                MenuItem::with_id(app, "open_backups", "打开备份文件夹", false, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &open_backups, &quit])?;
            app.manage(required_update_commands::BackupMenuItem(open_backups.clone()));
            TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().expect("missing app icon").clone())
                .tooltip("Game Manage Center")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    "open_backups" => {
                        if !app.state::<required_update::RequiredUpdateState>().can_use() { return; }
                        let root = app.state::<AppState>().backups_root();
                        let _ = std::fs::create_dir_all(&root);
                        use tauri_plugin_opener::OpenerExt;
                        let _ = app.opener().open_path(root.to_string_lossy(), None::<&str>);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let _ = check_required_update(handle.clone()).await;
                    tokio::time::sleep(std::time::Duration::from_secs(300)).await;
                }
            });
            Ok(())
        })
        // 关闭主窗口：按设置进入托盘（默认）或直接退出；真正退出也可走托盘菜单
        .on_window_event(|window, event| {
            use tauri::Manager;
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    if !window.state::<required_update::RequiredUpdateState>().can_use() {
                        window.app_handle().exit(0);
                        return;
                    }
                    let to_tray = window
                        .app_handle()
                        .try_state::<AppState>()
                        .map(|s| lock_or_recover(&s.settings).close_to_tray)
                        .unwrap_or(true);
                    if to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(|invoke: tauri::ipc::Invoke<tauri::Wry>| {
            use tauri::Manager;
            let allowed = invoke.message.webview_ref().state::<required_update::RequiredUpdateState>()
                .command_allowed(invoke.message.command());
            if !allowed { invoke.resolver.reject("UPDATE_REQUIRED"); return true; }
            let handler: fn(tauri::ipc::Invoke<tauri::Wry>) -> bool = tauri::generate_handler![
            required_update_status,
            check_required_update,
            open_required_update,
            exit_app,
            app_info,
            check_app_update,
            list_modules,
            list_trainer_sources,
            search_trainers,
            match_trainers,
            list_installed_trainers,
            download_trainer,
            update_trainer,
            cancel_trainer_download,
            launch_installed_trainer,
            delete_installed_trainer,
            check_trainer_updates,
            update_trainer_catalog,
            add_defender_exclusion,
            test_webdav,
            upload_backups_to_webdav,
            list_cloud_backups,
            download_cloud_backup,
            scan_installed_games,
            running_game_starts,
            save_database_info,
            update_save_database,
            scan_deep_games,
            list_custom_games,
            save_custom_games,
            pick_file,
            backup_game,
            list_backups,
            list_all_backups,
            check_restore_conflict,
            restore_backup,
            delete_backup,
            set_backup_permanent,
            batch_backup,
            batch_restore_latest,
            migrate_backups,
            open_game_backup_folder,
            backup_counts,
            open_save_folder,
            get_game_cover,
            clear_game_cover_cache,
            steamgriddb_status,
            steamgriddb_candidates,
            steamgriddb_apply_cover,
            steamgriddb_fill_missing,
            get_settings,
            save_settings,
            pick_folder,
            get_autostart,
            set_autostart
        ];
            handler(invoke)
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod proxy_tests {
    use super::parse_proxy_server;

    #[test]
    fn parses_single_host_port() {
        assert_eq!(
            parse_proxy_server("127.0.0.1:7897").as_deref(),
            Some("http://127.0.0.1:7897")
        );
    }

    #[test]
    fn parses_per_scheme_form_preferring_https() {
        assert_eq!(
            parse_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7891;ftp=1.2.3.4:21").as_deref(),
            Some("http://127.0.0.1:7891")
        );
    }

    #[test]
    fn keeps_existing_scheme_and_rejects_empty() {
        assert_eq!(
            parse_proxy_server("socks5://127.0.0.1:1080").as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
        assert_eq!(parse_proxy_server("  "), None);
        assert_eq!(parse_proxy_server("https="), None);
    }
}

#[cfg(test)]
mod proxy_alive_tests {
    use super::proxy_reachable;

    #[test]
    fn rejects_closed_local_port_quickly() {
        // 空闲端口：本机应当立刻 ECONNREFUSED
        let started = std::time::Instant::now();
        assert!(!proxy_reachable("http://127.0.0.1:1"));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn rejects_garbage_input() {
        assert!(!proxy_reachable(""));
        assert!(!proxy_reachable("://"));
    }
}

#[cfg(test)]
mod shown_total_tests {
    use super::shown_total;

    /// 回归护栏：total 为 0 时必须原样传 0，不能回退成已下载量，
    /// 否则前端算出的百分比恒等于 100%（进度条一直满格）。
    #[test]
    fn unknown_total_stays_zero() {
        assert_eq!(shown_total(0, 92 * 1024), 0);
        assert_eq!(shown_total(0, 0), 0);
    }

    /// 目录里的 sizeBytes 基本准确时，直接当分母。
    #[test]
    fn known_total_passes_through() {
        assert_eq!(shown_total(648_192, 8_192), 648_192);
        assert_eq!(shown_total(648_192, 648_175), 648_192);
    }

    /// 分母明显偏小（zip→exe，实测 1,027,604 vs 1,885,696）时交回滑动条，
    /// 而不是让百分比永远停在 100%。
    #[test]
    fn wrong_total_falls_back_to_unknown() {
        assert_eq!(shown_total(1_027_604, 1_885_696), 0);
        // 5% 容差内不算证伪，避免最后几个字节抖动
        assert_eq!(shown_total(1_027_604, 1_040_000), 1_027_604);
    }
}
