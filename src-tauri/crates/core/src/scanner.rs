//! 快速/深度扫描引擎。
//!
//! 快速扫描的性能模型：
//! 1. 枚举所有游戏库根目录的直接子目录 → "目录名 → 路径"映射（首个根目录优先）
//! 2. 数据库按 install_folder IN (目录名) 查出真正已安装的游戏（分块查询，
//!    规避 SQLite 变量数上限）
//! 3. 解析已安装、之前扫到以及备份历史中的游戏；深扫再检查其余目录条目
//!
//! 单游戏扫描：每个模板解析出的具体路径若实测大小 > 0 则纳入；
//! 只检测文件存档和设置，不探测 reg 桶；安装识别的注册表读取由 detect 负责。

use crate::database::{Database, GameEntry};
use crate::custom::CustomGame;
use crate::detect::{InstallRoot, DetectedEnvironment};
use crate::installed::InstalledGame;
use crate::platform::Platform;
use crate::resolve::{resolve_template, ResolveContext, ResolvedPath};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::Path;
use std::time::SystemTime;

/// 备份树自己的清单文件（当前与遗留格式），统计游戏存档大小时跳过
pub const SKIP_FILES: &[&str] = &["manifest.json", "backup_info.json"];

fn epoch_ms(t: SystemTime) -> u64 {
    t.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 递归统计目录大小与最近修改时间；路径不存在按零处理
pub fn walk_size(path: &Path) -> (u64, Option<u64>) {
    let Ok(metadata) = std::fs::metadata(path) else {
        return (0, None);
    };
    if !metadata.is_dir() {
        return (metadata.len(), metadata.modified().ok().map(epoch_ms));
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return (0, None);
    };
    let mut total = 0u64;
    let mut latest: Option<u64> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if SKIP_FILES.contains(&name.as_str()) {
            continue;
        }
        let (size, modified) = walk_size(&entry.path());
        total += size;
        if modified.is_some_and(|m| latest.is_none_or(|l| m > l)) {
            latest = modified;
        }
    }
    (total, latest)
}

/// 游戏库根目录 → 直接子目录 → (平台, 路径) 列表。
/// 同一游戏目录可同时出现在多个平台库下（多平台安装检测的依据）；
/// 同平台内首个根目录优先。
pub fn build_install_folder_map(roots: &[InstallRoot]) -> HashMap<String, Vec<(String, String)>> {
    index_install_folders(roots).0
}

type InstallFolders = HashMap<String, Vec<(String, String)>>;

fn index_install_folders(roots: &[InstallRoot]) -> (InstallFolders, Vec<InstallRoot>) {
    let mut map = InstallFolders::new();
    let mut incomplete = Vec::new();
    for root in roots {
        let entries = match std::fs::read_dir(&root.path) {
            Ok(entries) => entries,
            Err(err) => {
                if !matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) {
                    incomplete.push(root.clone());
                }
                continue;
            }
        };
        let mut fully_listed = true;
        for entry in entries {
            let Ok(entry) = entry else {
                fully_listed = false;
                continue;
            };
            let path = entry.path();
            let is_dir = match entry.file_type() {
                Ok(kind) if !kind.is_symlink() => kind.is_dir(),
                _ => match path.metadata() {
                    Ok(metadata) => metadata.is_dir(),
                    Err(err) => {
                        fully_listed &= err.kind() == ErrorKind::NotFound;
                        false
                    }
                },
            };
            if is_dir {
                let name = entry.file_name().to_string_lossy().to_string();
                let list = map.entry(name).or_default();
                if !list.iter().any(|(p, _)| p == &root.platform) {
                    list.push((root.platform.clone(), path.to_string_lossy().to_string()));
                }
            }
        }
        if !fully_listed {
            incomplete.push(root.clone());
        }
    }
    (map, incomplete)
}

struct ScanIndex<'a> {
    by_folder: InstallFolders,
    incomplete_roots: Vec<InstallRoot>,
    names: HashSet<String>,
    aliases: HashMap<String, Option<String>>,
    installed_by_id: HashMap<i64, Vec<&'a InstalledGame>>,
}

impl<'a> ScanIndex<'a> {
    fn new(bound: &'a DetectedEnvironment) -> Self {
        let (by_folder, incomplete_roots) = index_install_folders(&bound.install_paths);
        let names = by_folder.keys().map(|name| name.to_ascii_lowercase()).collect();
        let mut aliases: HashMap<String, Option<String>> = HashMap::new();
        for (name, entries) in &by_folder {
            let key = crate::installed::edition_key(name);
            if key.is_empty() { continue; }
            for (_, path) in entries {
                aliases.entry(key.clone()).and_modify(|previous| {
                    if previous.as_ref() != Some(path) { *previous = None; }
                }).or_insert_with(|| Some(path.clone()));
            }
        }
        let mut installed_by_id: HashMap<i64, Vec<&InstalledGame>> = HashMap::new();
        for game in &bound.installed_games {
            match game.catalog_ids.as_deref().expect("catalog binding populates game IDs") {
                [] => installed_by_id.entry(crate::installed::local_id(game)).or_default().push(game),
                ids => {
                    for &id in ids {
                        installed_by_id.entry(id).or_default().push(game);
                    }
                }
            }
        }
        Self { by_folder, incomplete_roots, names, aliases, installed_by_id }
    }

    fn contains(&self, name: &str) -> bool {
        self.names.contains(&name.to_ascii_lowercase())
    }

    fn candidate_roots<'r>(&'r self, name: &str, roots: &'r [InstallRoot]) -> &'r [InstallRoot] {
        // Nested paths and Windows aliases need the filesystem's own lookup.
        if self.contains(name) || !name.is_ascii() || name.contains(['/', '\\', ':', '~']) || name.ends_with([' ', '.']) {
            roots
        } else {
            // A failed listing does not prove a particular child is inaccessible.
            &self.incomplete_roots
        }
    }

    fn game_dir(&self, name: &str, roots: &[InstallRoot]) -> Option<String> {
        let (direct, _) = find_installed(name, self.candidate_roots(name, roots));
        direct.or_else(|| self.aliases.get(&crate::installed::edition_key(name)).cloned().flatten())
    }
}

/// 单游戏安装路径判定：首个命中的根目录
pub fn find_install_path(install_folder: &str, roots: &[InstallRoot]) -> Option<String> {
    let direct = find_installed(install_folder, roots).0;
    if direct.is_some() { return direct; }
    let wanted = crate::installed::edition_key(install_folder);
    if wanted.is_empty() { return None; }
    let mut matches: Vec<String> = build_install_folder_map(roots).into_iter()
        .filter(|(folder,_)|crate::installed::edition_key(folder)==wanted)
        .flat_map(|(_,paths)|paths.into_iter().map(|(_,path)|path)).collect();
    matches.sort();matches.dedup();
    (matches.len()==1).then(||matches.remove(0))
}

/// 单游戏安装检测：返回（首个安装路径, 全部安装平台，按检测顺序去重）
pub fn find_installed(
    install_folder: &str,
    roots: &[InstallRoot],
) -> (Option<String>, Vec<String>) {
    if install_folder.is_empty() {
        return (None, Vec::new());
    }
    let mut first_path: Option<String> = None;
    let mut platforms: Vec<String> = Vec::new();
    for root in roots {
        let candidate = Path::new(&root.path).join(install_folder);
        if candidate.exists() {
            if first_path.is_none() {
                first_path = Some(candidate.to_string_lossy().to_string());
            }
            if !platforms.contains(&root.platform) {
                platforms.push(root.platform.clone());
            }
        }
    }
    (first_path, platforms)
}

/// 目录里是否至少有一个真实文件（浅递归）。
/// 用于剔除"卸载后残留的空壳文件夹"——目录还在但游戏文件已清空
fn dir_has_any_file(dir: &Path, depth: u32) -> bool {
    if depth > 4 {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            return true;
        }
        if p.is_dir() && dir_has_any_file(&p, depth + 1) {
            return true;
        }
    }
    false
}

/// 带核验的安装检测（扫描用，剔除卸载残留误判）：
/// - Steam：已知 steam_id 时以 appmanifest 为准——卸载时 Steam 会删掉 acf，
///   之后残留在 steamapps/common 的同名文件夹不再算作已安装；
/// - 已支持的其他启动器要求可执行文件。其余目录需有实际文件。
pub fn find_installed_verified(
    install_folder: &str,
    roots: &[InstallRoot],
    steam_id: Option<&str>,
    steam_apps: &HashMap<String, String>,
) -> (Option<String>, Vec<String>) {
    if install_folder.is_empty() {
        return (None, Vec::new());
    }
    let mut first_path: Option<String> = None;
    let mut platforms: Vec<String> = Vec::new();

    // Steam：appmanifest 权威判定（acf 在 = 装了，acf 删了 = 卸了）
    if let Some(sid) = steam_id {
        if let Some(p) = steam_apps.get(sid) {
            if Path::new(p).exists() {
                first_path = Some(p.clone());
                platforms.push("Steam".to_string());
            }
        }
    }

    for root in roots {
        // 已知 steam_id 的游戏在 Steam 库目录上只认 appmanifest，
        // 不走文件夹存在性兜底——否则卸载残留文件夹必然误判
        if root.platform == "Steam" && steam_id.is_some() {
            continue;
        }
        let candidate = Path::new(&root.path).join(install_folder);
        let installed = if matches!(root.platform.as_str(), "EA" | "Xbox" | "Epic" | "GOG") {
            crate::installed::has_game_executable(&candidate)
        } else {
            candidate.is_dir() && dir_has_any_file(&candidate, 0)
        };
        if installed {
            if first_path.is_none() {
                first_path = Some(candidate.to_string_lossy().to_string());
            }
            if !platforms.contains(&root.platform) {
                platforms.push(root.platform.clone());
            }
        }
    }
    (first_path, platforms)
}

/// 扫描结果：一个游戏
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedGame {
    pub entry: GameEntry,
    /// False for a discovered installation with no unambiguous catalog match.
    pub catalog_matched: bool,
    pub product_type: Option<String>,
    pub install_path: Option<String>,
    pub install_paths: Vec<String>,
    pub package_families: Vec<String>,
    pub installed_at_ms: Option<u64>,
    pub last_played_ms: Option<u64>,
    /// 实际安装了该游戏的平台（多平台都装了则有多个）
    pub installed_platforms: Vec<String>,
    pub resolved_files: Vec<ResolvedPath>,
    /// Legacy IPC field retained for cache compatibility; current scans leave it empty.
    pub registry_candidates: Vec<ResolvedPath>,
    pub backup_size: u64,
    pub latest_modified_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanOutput {
    pub games: Vec<ScannedGame>,
    pub scanned_roots: usize,
    pub detected_folders: usize,
    /// true = 深度扫描（含已卸载游戏的残留存档）
    pub deep: bool,
}

/// 过宽模板防护：解析结果恰好是用户根目录（主目录/Documents/AppData 各级/
/// ProgramData 等）的模板属于 wiki 垃圾数据（如 Nethergate 的"整个 Documents"、
/// Oregon Trail II 的 Documents 根）——备份它们等于全盘搬运，直接跳过。
pub fn is_protected_root(path: &str, platform: Platform, home: &Path) -> bool {
    const PROTECTED: &[&str] = &[
        "userprofile",
        "userprofile/documents",
        "userprofile/appdata/locallow",
        "appdata",
        "localappdata",
        "programdata",
        "public",
        "windir",
        "programfiles",
    ];
    let norm = |p: &str| {
        p.replace('/', "\\")
            .to_lowercase()
            .trim_end_matches(['\\', '/'])
            .to_string()
    };
    let target = norm(path);
    if target.is_empty() {
        return true;
    }
    PROTECTED.iter().any(|token| {
        crate::paths::resolve_one(token, platform, &crate::paths::game_env, home)
            .map(|p| norm(&p) == target)
            .unwrap_or(false)
    })
}

/// 合并规则（SPEC §3）：一条解析路径是另一条的子目录（或与另一条相同）时丢弃，
/// 只保留父目录——数据库常给同一游戏同时登记父目录与子目录模板
/// （如 Dying Light 的 `userdata\<uid>\239140\` 与 `...\239140\remote\out\`），
/// 不去重会导致子路径内容被备份两次、大小重复计入。
/// Windows 路径大小写不敏感，比较前统一小写并去掉尾分隔符。
fn dedup_subpaths(paths: &mut Vec<ResolvedPath>) {
    if paths.len() < 2 {
        return;
    }
    let norm = |p: &str| {
        p.replace('/', "\\")
            .to_lowercase()
            .trim_end_matches('\\')
            .to_string()
    };
    // 短路径在前，保证父目录先入 kept、子路径随后被支配判定命中
    paths.sort_by(|a, b| {
        let (na, nb) = (norm(&a.resolved), norm(&b.resolved));
        na.len().cmp(&nb.len()).then_with(|| na.cmp(&nb))
    });
    let mut kept: Vec<(String, ResolvedPath)> = Vec::with_capacity(paths.len());
    for p in paths.drain(..) {
        let n = norm(&p.resolved);
        let dominated = kept.iter().any(|(k, _)| n == *k || n.starts_with(&format!("{k}\\")));
        if !dominated {
            kept.push((n, p));
        }
    }
    *paths = kept.into_iter().map(|(_, p)| p).collect();
}

/// 单游戏文件解析：仅扫描当前平台的存档、设置文件，忽略注册表路径。
pub fn scan_game(
    entry: &GameEntry,
    env: &DetectedEnvironment,
    home: &Path,
    all_accounts: bool,
) -> ScannedGame {
    let installs = env.installed_games.iter().filter(|game| crate::installed::matches(entry, game));
    scan_game_with_installs(entry, env, home, all_accounts, None, installs)
}

fn scan_indexed_game(
    entry: &GameEntry,
    env: &DetectedEnvironment,
    home: &Path,
    all_accounts: bool,
    index: &ScanIndex<'_>,
) -> ScannedGame {
    let installs = index.installed_by_id.get(&entry.pcgw_id).into_iter().flatten().copied();
    scan_game_with_installs(entry, env, home, all_accounts, Some(index), installs)
}

fn scan_game_with_installs<'a>(
    entry: &GameEntry,
    env: &DetectedEnvironment,
    home: &Path,
    all_accounts: bool,
    folders: Option<&ScanIndex<'_>>,
    installs: impl Iterator<Item = &'a InstalledGame>,
) -> ScannedGame {
    let (bucket, kinds): (&[String], &[String]) = match env.platform {
        Platform::Windows => (&entry.paths.win, &entry.paths.win_kinds),
        Platform::MacOS => (&entry.paths.mac, &entry.paths.mac_kinds),
        Platform::Linux => (&entry.paths.linux, &entry.paths.linux_kinds),
    };
    let (mut install_path, mut installed_platforms) = entry
        .install_folder
        .as_deref()
        .map(|folder| {
            let roots = folders.map_or(env.install_paths.as_slice(), |index| {
                index.candidate_roots(folder, &env.install_paths)
            });
            find_installed_verified(
                folder,
                roots,
                entry.steam_id.as_deref(),
                &env.steam_apps,
            )
        })
        .unwrap_or((None, Vec::new()));

    let mut product_type = None;
    let mut registered_install_date = None;
    let mut ea_install = false;
    let mut install_paths: Vec<_> = install_path.iter().cloned().collect();
    let mut package_families = Vec::new();
    for game in installs {
        if Path::new(&game.path).is_dir() {
            if game.product_type.is_some() { product_type=game.product_type.clone(); }
            if install_path.is_none() { install_path = Some(game.path.clone()); }
            let game_path = crate::installed::path_key(&game.path);
            if !install_paths.iter().any(|path| crate::installed::path_key(path) == game_path) {
                install_paths.push(game.path.clone());
            }
            if let Some(family) = &game.package_family {
                if !package_families.contains(family) {
                    package_families.push(family.clone());
                }
            }
            if install_path.as_deref().is_some_and(|path| crate::installed::path_key(path) == game_path) {
                registered_install_date = registered_install_date.or(game.installed_at_ms);
                ea_install |= game.platform == "EA";
            }
            if !installed_platforms.contains(&game.platform) { installed_platforms.push(game.platform.clone()); }
        }
    }

    // {{p|game}} 的解析目录与"是否已安装"解耦：未判安装时回退到残留的同名文件夹——
    // 卸载后留在安装目录里的存档仍能扫到（模板只匹配真实存在的文件，
    // 文件夹真为空时不会解析出任何结果，不会误判）
    let game_dir = install_path.clone().or_else(|| {
        let folder = entry.install_folder.as_deref()?;
        if !bucket.iter().any(|template| {
            let text = template.to_ascii_lowercase();
            text.contains("{{p|game}}") || text.contains("{{path|game}}")
        }) { return None; }
        match folders {
            Some(index) => index.game_dir(folder, &env.install_paths),
            None => find_install_path(folder, &env.install_paths),
        }
    });

    let steam_path = env.steam_path.clone();
    let ubisoft_path = env.ubisoft_path.clone();
    // A catalog row that only names the install root cannot identify save data.
    // Include every detected installation and the fallback for uninstalled games.
    let install_keys: Vec<_> = install_paths.iter().chain(game_dir.iter())
        .map(|p| crate::installed::path_key(p)).collect();
    let ctx = ResolveContext {
        platform: env.platform,
        env: &crate::paths::game_env,
        home,
        game_dir,
        steam_dir: steam_path,
        ubisoft_dir: ubisoft_path,
        accounts: &env.accounts,
        all_accounts,
    };

    let mut resolved_files = Vec::new();
    let mut backup_size = 0u64;
    let mut latest_modified_ms: Option<u64> = None;

    // 先收集全部模板的解析结果，再合并（大小统计必须在去重之后，否则子路径重复计入）
    let mut candidates: Vec<ResolvedPath> = Vec::new();
    for (idx, template) in bucket.iter().enumerate() {
        if entry.pcgw_id > 0 && !template.starts_with("{{") && !Path::new(template).is_absolute() {
            continue;
        }
        // 类型与路径数组平行（saves/config），缺失时按存档兜底
        let content_kind = kinds.get(idx).cloned().unwrap_or_else(|| "saves".to_string());
        for mut resolved in resolve_template(template, &ctx) {
            // 过宽模板防护：整目录垃圾模板（Documents 根等）直接跳过
            if is_protected_root(&resolved.resolved, env.platform, home) {
                continue;
            }
            if entry.pcgw_id > 0 {
                let target = crate::installed::path_key(&resolved.resolved);
                if !Path::new(&resolved.resolved).is_absolute()
                    || install_keys.iter().any(|install| install == &target
                        || install.strip_prefix(&target).is_some_and(|rest| rest.starts_with('/'))) {
                    continue;
                }
            }
            resolved.content_kind = content_kind.clone();
            candidates.push(resolved);
        }
    }
    dedup_subpaths(&mut candidates);
    for resolved in candidates {
        let (size, modified) = walk_size(Path::new(&resolved.resolved));
        if size > 0 {
            backup_size += size;
            if modified.is_some_and(|m| latest_modified_ms.is_none_or(|l| m > l)) {
                latest_modified_ms = modified;
            }
            resolved_files.push(resolved);
        }
    }

    let installed_at_ms = install_path.as_deref().and_then(|path| installation_date_ms(path, registered_install_date, ea_install));
    let last_played_ms = entry.steam_id.as_ref()
        .and_then(|id| env.steam_last_played_ms.get(id).copied());
    ScannedGame {
        entry: entry.clone(),
        catalog_matched: entry.pcgw_id > -(1i64 << 50),
        product_type,
        install_path,
        install_paths,
        package_families,
        installed_at_ms,
        last_played_ms,
        installed_platforms,
        resolved_files,
        registry_candidates: Vec::new(),
        backup_size,
        latest_modified_ms,
    }
}

fn installation_created_ms(path: &str) -> Option<u64> {
    let created = std::fs::metadata(path).ok()?.created().ok()?;
    u64::try_from(created.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis()).ok()
}

fn ea_install_completed_ms(path: &Path) -> Option<u64> {
    use std::io::{Read, Seek, SeekFrom};

    const TAIL_LENGTH: u64 = 16 * 1024;
    const EXIT_MARKER: &str = "Installer finished with exit code:";
    let mut log = std::fs::File::open(path.join("__Installer").join("InstallLog.txt")).ok()?;
    let metadata = log.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let mut bom = [0; 2];
    log.read_exact(&mut bom).ok()?;
    let utf16 = matches!(bom, [0xff, 0xfe] | [0xfe, 0xff]);
    let start = metadata.len().saturating_sub(TAIL_LENGTH);
    let start = if utf16 { start - start % 2 } else { start };
    log.seek(SeekFrom::Start(start)).ok()?;
    let mut tail = Vec::new();
    log.take(TAIL_LENGTH).read_to_end(&mut tail).ok()?;
    let text = if utf16 {
        let (words, _) = tail.as_chunks::<2>();
        let chars: Vec<_> = words.iter().copied().map(|bytes| {
            if bom[0] == 0xff { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) }
        }).collect();
        String::from_utf16_lossy(&chars)
    } else {
        String::from_utf8_lossy(&tail).into_owned()
    };
    let (_, result) = text.rsplit_once(EXIT_MARKER)?;
    if result.lines().next()?.trim() != "0" {
        return None;
    }
    let completed = metadata.modified().ok()?;
    u64::try_from(completed.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis()).ok()
}

fn installation_date_ms(path: &str, registered: Option<u64>, ea_install: bool) -> Option<u64> {
    if ea_install {
        // EA can create the game directory hours before it has finished downloading.
        if let Some(completed) = ea_install_completed_ms(Path::new(path)) {
            return Some(completed);
        }
    }
    let created = installation_created_ms(path);
    let Some(registered) = registered else { return created; };
    // The recorded date has no time of day. Keep the better precision if
    // the folder was created on that same local day.
    let local_date = |ms: u64| {
        chrono::DateTime::from_timestamp_millis(i64::try_from(ms).ok()?)
            .map(|date| date.with_timezone(&chrono::Local).date_naive())
    };
    created.filter(|&ms| local_date(ms) == local_date(registered)).or(Some(registered))
}

/// 确保 entry.install_folder 可用于匹配：
/// 1) 已命中库目录则不动；2) 有 steam_id 且 appmanifest 能定位 → 用其目录名；
/// 3) 否则用"标题≈目录名"兜底。
fn ensure_install_folder(
    entry: &mut GameEntry,
    folders: &ScanIndex<'_>,
    steam_apps: &HashMap<String, String>,
) {
    if let Some(f) = entry.install_folder.as_deref() {
        if folders.contains(f) {
            return;
        }
    }
    if let Some(sid) = entry.steam_id.as_deref() {
        if let Some(p) = steam_apps.get(sid) {
            if let Some(name) = Path::new(p).file_name() {
                entry.install_folder = Some(name.to_string_lossy().to_string());
                return;
            }
        }
    }
    if entry.install_folder.is_none() {
        entry.install_folder = Some(entry.title.clone());
    }
}

/// 快速扫描：已安装游戏全量解析（对应 getGameDataFromDB 快速模式）+ 自定义游戏
pub fn quick_scan(
    db: &Database,
    env: &DetectedEnvironment,
    home: &Path,
    all_accounts: bool,
    customs: &[CustomGame],
) -> Result<ScanOutput, String> {
    quick_scan_with_history(db, env, home, all_accounts, customs, &[])
}

/// Check current saves for previously seen games and games with backups.
pub fn quick_scan_with_history(
    db: &Database,
    env: &DetectedEnvironment,
    home: &Path,
    all_accounts: bool,
    customs: &[CustomGame],
    known_ids: &[i64],
) -> Result<ScanOutput, String> {
    let bound = crate::installed::bind_catalog(db, env)?;
    let folders = ScanIndex::new(&bound);
    quick_scan_bound(db, &bound, home, all_accounts, customs, known_ids, &folders)
}

fn quick_scan_bound(
    db: &Database,
    env: &DetectedEnvironment,
    home: &Path,
    all_accounts: bool,
    customs: &[CustomGame],
    known_ids: &[i64],
    index: &ScanIndex<'_>,
) -> Result<ScanOutput, String> {
    let folders: Vec<&str> = index.by_folder.keys().map(String::as_str).collect();
    let scan_entry = |entry: &GameEntry| scan_indexed_game(entry, env, home, all_accounts, index);

    let mut games = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut matched_folders: Vec<String> = Vec::new();

    // ① 先按 Steam AppID 精确匹配。
    // Steam 的安装目录名与游戏名经常对不上（Sekiro / Titanfall2 / Prototype™ /
    // RESIDENT EVIL 7 biohazard），只靠目录名会漏掉一批已安装游戏。
    let installed_ids: Vec<&str> = env.steam_apps.keys().map(String::as_str).collect();
    for chunk in installed_ids.chunks(500) {
        for mut entry in db.list_games_by_steam_ids(chunk)? {
            ensure_install_folder(&mut entry, index, &env.steam_apps);
            if let Some(f) = &entry.install_folder {
                matched_folders.push(f.clone());
            }
            if seen_ids.insert(entry.pcgw_id) { games.push(scan_entry(&entry)); }
        }
    }

    // ② 再按安装目录名匹配（覆盖非 Steam 平台、以及库里没有 AppID 的记录）
    for chunk in folders.chunks(500) {
        for mut entry in db.list_games_by_install_folder(chunk)? {
            ensure_install_folder(&mut entry, index, &env.steam_apps);
            if let Some(f) = &entry.install_folder {
                matched_folders.push(f.clone());
            }
            if seen_ids.insert(entry.pcgw_id) { games.push(scan_entry(&entry)); }
        }
    }

    // EA/R星等 install_folder 缺失或与目录名不一致的游戏：按"标题≈目录名"兜底匹配
    let unmatched: Vec<&str> = folders
        .iter()
        .filter(|f| !matched_folders.iter().any(|m| m.eq_ignore_ascii_case(f)))
        .copied()
        .collect();
    for chunk in unmatched.chunks(500) {
        for mut entry in db.list_games_by_titles(chunk)? {
            ensure_install_folder(&mut entry, index, &env.steam_apps);
            if seen_ids.insert(entry.pcgw_id) { games.push(scan_entry(&entry)); }
        }
    }

    // Launcher identities and edition-directory aliases. Index lightweight
    // identities once; do not load every game's paths or fuzzy-match sequels.
    if !env.installed_games.is_empty() {
        let mut occupied: HashSet<i64> = customs.iter().map(|g| g.id).collect();
        for installed in &env.installed_games {
            if !Path::new(&installed.path).is_dir() { continue; }
            let ids = installed.catalog_ids.clone().unwrap_or_default();
            if !ids.is_empty() {
                for id in ids {
                    if !seen_ids.insert(id) { continue; }
                    if let Some(mut entry) = db.get_game(id)? {
                        ensure_install_folder(&mut entry, index, &env.steam_apps);
                        games.push(scan_entry(&entry));
                    }
                }
            } else if !installed.catalog_only && installed.product_type.as_deref().is_some_and(crate::products::is_game_type) {
                let mut id = crate::installed::local_id(installed);
                while !occupied.insert(id) { id -= 1; }
                let entry = GameEntry {
                    title:installed.title.clone(),pcgw_id:id,
                    install_folder:Path::new(&installed.path).file_name().map(|f|f.to_string_lossy().into_owned()),
                    steam_id:installed.steam_id.clone(),gog_id:installed.gog_id.clone(),
                    platforms:vec![installed.platform.clone()],zh_cn:None,zh_hant:None,
                    paths:Default::default(),
                };
                let mut scanned = scan_entry(&entry);
                scanned.installed_at_ms = installation_date_ms(
                    &installed.path, installed.installed_at_ms, installed.platform == "EA",
                );
                scanned.install_path = Some(installed.path.clone());
                scanned.install_paths = vec![installed.path.clone()];
                scanned.package_families = installed.package_family.iter().cloned().collect();
                scanned.installed_platforms = vec![installed.platform.clone()];
                scanned.product_type = installed.product_type.clone();
                seen_ids.insert(entry.pcgw_id);
                games.push(scanned);
            }
        }
    }

    // 自定义游戏（负数 id）：直接按用户提供的路径扫描
    for custom in customs {
        let entry = crate::custom::to_game_entry(custom);
        let mut scanned = scan_entry(&entry);
        if scanned.installed_platforms.is_empty() {
            scanned.installed_platforms = vec!["自定义".into()];
        }
        seen_ids.insert(entry.pcgw_id);
        games.push(scanned);
    }

    for &id in known_ids {
        if !seen_ids.insert(id) { continue; }
        let Some(mut entry) = db.get_game(id)? else { continue; };
        ensure_install_folder(&mut entry, index, &env.steam_apps);
        games.push(scan_entry(&entry));
    }

    games.retain(|game| game.install_path.is_some() || !game.resolved_files.is_empty());
    games.sort_by_key(|a| a.entry.title.to_lowercase());

    Ok(ScanOutput {
        scanned_roots: env.install_paths.len(),
        detected_folders: index.by_folder.len(),
        games,
        deep: false,
    })
}

/// 深度扫描：全库逐条解析（含已卸载游戏的残留存档）。
/// {{p|game}} 类模板因安装目录未命中自动跳过，只有真实存在的
/// AppData/文档/Steam 云等文件路径会浮出，不探测注册表存档。
pub fn deep_scan(
    db: &Database,
    env: &DetectedEnvironment,
    home: &Path,
    all_accounts: bool,
    customs: &[CustomGame],
) -> Result<ScanOutput, String> {
    let bound = crate::installed::bind_catalog(db,env)?;
    let env = &bound;
    let folders = ScanIndex::new(env);
    let mut games = quick_scan_bound(db, env, home, all_accounts, customs, &[], &folders)?.games;
    let already_scanned: HashSet<i64> = games.iter().map(|g| g.entry.pcgw_id).collect();
    let mut all: Vec<GameEntry> = db.list_all_games()?;
    all.retain(|entry| !already_scanned.contains(&entry.pcgw_id));
    for entry in all.iter_mut() {
        ensure_install_folder(entry, &folders, &env.steam_apps);
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(8);
    let chunk_size = all.len().div_ceil(workers).max(1);
    let folders = &folders;
    let results = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for chunk in all.chunks(chunk_size) {
            handles.push(s.spawn(move || {
                let mut out = Vec::new();
                for entry in chunk {
                    let scanned = scan_indexed_game(entry, env, home, all_accounts, folders);
                    if scanned.install_path.is_some() || !scanned.resolved_files.is_empty()
                    {
                        out.push(scanned);
                    }
                }
                out
            }));
        }
        let chunks: Vec<_> = handles.into_iter().map(|handle| handle.join()).collect();
        let mut results = Vec::new();
        for chunk in chunks {
            results.extend(chunk.map_err(|_| "深度扫描工作线程异常退出".to_string())?);
        }
        Ok::<_, String>(results)
    })?;

    games.extend(results);
    games.sort_by_key(|a| a.entry.title.to_lowercase());

    Ok(ScanOutput {
        scanned_roots: env.install_paths.len(),
        detected_folders: games.len(),
        games,
        deep: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::SaveLocations;
    use crate::resolve::AccountIds;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn launcher_library_save_alone_is_not_an_installation() {
        let dir = tempfile::tempdir().unwrap();
        for platform in ["EA", "Xbox", "Epic", "GOG"] {
            let root = dir.path().join(platform);
            write_file(&root.join("RemovedGame/Save/slot.sav"), 50);
            let roots = [InstallRoot { path: root.to_string_lossy().into_owned(), platform: platform.into() }];
            assert!(find_installed_verified("RemovedGame", &roots, None, &HashMap::new()).0.is_none(),
                "{platform} save files cannot establish installation");
            assert!(find_install_path("RemovedGame", &roots).is_some(), "the save directory must still be locatable");
            write_file(&root.join("RemovedGame/bin/Game.exe"), 100);
            assert!(find_installed_verified("RemovedGame", &roots, None, &HashMap::new()).0.is_some());
        }
    }

    #[test]
    fn quick_scan_rechecks_previously_installed_games_after_launcher_records_disappear() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let db_path = home.join("catalog.db");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);").unwrap();
        let mut env = DetectedEnvironment { platform: Platform::Windows, ..Default::default() };
        for (index, platform) in ["EA", "Xbox", "Epic", "GOG"].into_iter().enumerate() {
            let id = (index + 1) as i64;
            let name = format!("{platform} game");
            let install = home.join(&name);
            write_file(&install.join("Game.exe"), 100);
            let save = home.join(format!("Saves/{id}/slot.sav"));
            if id == 2 { write_file(&save, 40); }
            let paths = serde_json::json!({"win": [save.to_string_lossy()]}).to_string();
            conn.execute("INSERT INTO games(pcgw_id,name_en,save_paths,stores) VALUES(?1,?2,?3,'[]')", rusqlite::params![id, name, paths]).unwrap();
            env.installed_games.push(crate::installed::InstalledGame {
                title: name, path: install.to_string_lossy().into_owned(), platform: platform.into(),
                catalog_ids: Some(vec![id]), ..Default::default()
            });
        }
        drop(conn);
        let db = Database::open_readonly(&db_path).unwrap();
        let first = quick_scan(&db, &env, home, false, &[]).unwrap();
        assert_eq!(first.games.iter().filter(|game| game.install_path.is_some()).count(), 4);
        let previous_ids: Vec<_> = first.games.iter().map(|game| game.entry.pcgw_id).collect();
        env.installed_games.clear();
        let quick = quick_scan_with_history(&db, &env, home, false, &[], &previous_ids).unwrap();
        let deep = deep_scan(&db, &env, home, false, &[]).unwrap();
        for out in [quick, deep] {
            assert_eq!(out.games.len(), 1);
            let game = &out.games[0];
            assert_eq!(game.entry.pcgw_id, 2);
            assert!(game.install_path.is_none());
            assert_eq!(game.backup_size, 40);
        }
    }

    #[test]
    fn file_scan_does_not_probe_registry_save_templates() {
        let entry = GameEntry {
            title: "Registry-only game".into(), pcgw_id: 9,
            install_folder: None, steam_id: None, gog_id: None,
            platforms: vec![], zh_cn: None, zh_hant: None,
            paths: SaveLocations {
                reg: vec![r"{{p|hkcu}}\Software".into()],
                ..Default::default()
            },
        };
        let env = DetectedEnvironment { platform: Platform::Windows, ..Default::default() };
        let out = scan_game(&entry, &env, &std::env::temp_dir(), false);
        assert!(out.registry_candidates.is_empty(), "file-only scanning must not return registry keys as saves");
        assert!(out.resolved_files.is_empty());
    }

    #[test]
    fn regular_scan_rechecks_local_saves_for_backup_history() {
        let root = std::env::temp_dir().join(format!("gm-history-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("catalog.sqlite");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("DROP TABLE IF EXISTS games; CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);").unwrap();
        for (id, name, saved) in [(1,"Lust Epidemic",true),(2,"The Genesis Order",true),(3,"Treasure of Nadia",true),(4,"Backup without local save",false),(5,"Unrelated leftover",true)] {
            let save = if id == 1 { root.join("lib/Lust Epidemic/slot.sav") } else { root.join(format!("saves/{id}/slot.sav")) };
            if saved { write_file(&save, 64); }
            let paths = serde_json::json!({"win":[save.to_string_lossy()]}).to_string();
            conn.execute("INSERT INTO games(pcgw_id,name_en,install_dir,steam_appid,save_paths,stores) VALUES(?1,?2,?2,?1,?3,'[]')",rusqlite::params![id,name,paths]).unwrap();
        }
        drop(conn);
        let db = Database::open_readonly(&path).unwrap();
        let env = DetectedEnvironment {platform:Platform::Windows,install_paths:vec![steam_root(&root.join("lib"))],..Default::default()};
        let baseline = quick_scan(&db,&env,&root,false,&[]).unwrap();
        assert_eq!(baseline.games.iter().map(|g|g.entry.pcgw_id).collect::<Vec<_>>(),vec![1],"a leftover library directory explains why only the first game was checked");
        let out = quick_scan_with_history(&db,&env,&root,false,&[],&[1,2,3,4,1,999]).unwrap();
        for id in [1,2,3] {
            let game = out.games.iter().find(|g|g.entry.pcgw_id==id);
            assert!(game.is_some(),"backup game {id} has local saves but is missing from the regular scan");
            let game = game.unwrap();
            assert!(game.install_path.is_none());
            assert_eq!(game.resolved_files.len(),1);
        }
        assert_eq!(out.games.len(),3,"do not add missing saves, duplicates, unknown IDs, or unrelated leftovers");
        assert!(!out.deep);
        drop(db);
        fs::remove_dir_all(&root).unwrap();
    }

    fn write_file(path: &Path, size: usize) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, vec![b'x'; size]).unwrap();
    }

    #[test]
    fn walk_size_sums_and_skips_manifests() {
        let root = std::env::temp_dir().join(format!("gm-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write_file(&root.join("saves/a.sav"), 100);
        write_file(&root.join("saves/sub/b.sav"), 50);
        write_file(&root.join("manifest.json"), 99999);
        write_file(&root.join("backup_info.json"), 88888);

        let (size, latest) = walk_size(&root);
        assert_eq!(size, 150); // 清单文件（当前+遗留）被跳过
        assert!(latest.is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn walk_size_missing_path_is_zero() {
        let (size, latest) = walk_size(Path::new("Z:/definitely/not/here"));
        assert_eq!(size, 0);
        assert!(latest.is_none());
    }

    #[test]
    fn install_folder_map_multi_platform() {
        let root = std::env::temp_dir().join(format!("gm-folders-{}", std::process::id()));
        write_file(&root.join("lib1/GameA/save.txt"), 1);
        write_file(&root.join("lib2/GameA/other.txt"), 1);
        write_file(&root.join("lib2/GameB/save.txt"), 1);
        write_file(&root.join("lib3/GameA/again.txt"), 1);

        let map = build_install_folder_map(&[
            InstallRoot { path: root.join("lib1").to_string_lossy().to_string(), platform: "Steam".into() },
            InstallRoot { path: root.join("lib2").to_string_lossy().to_string(), platform: "GOG".into() },
            InstallRoot { path: root.join("lib3").to_string_lossy().to_string(), platform: "Epic".into() },
        ]);
        // GameA 出现在 Steam(lib1)、GOG(lib2)、Epic(lib3) 三个平台库下
        assert_eq!(map["GameA"].len(), 3);
        assert_eq!(map["GameA"][0].0, "Steam");
        assert!(map["GameA"][0].1.contains("lib1"));
        assert!(map["GameA"].iter().any(|(p, _)| p == "GOG"));
        assert!(map["GameA"].iter().any(|(p, _)| p == "Epic"));
        assert!(map["GameB"].iter().any(|(_, path)| path.contains("lib2")));
        let _ = fs::remove_dir_all(&root);
    }

    /// 真实机器集成测试（不进 CI）：cargo test -p gm-core -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_machine_scan_smoke() {
        // 本测试位于 crates/core，数据库在 src-tauri/resources
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/database.db");
        let db = Database::open_readonly(&path).unwrap();
        let env = crate::detect::detect();
        println!("平台: {:?}", env.platform);
        println!("库根目录: {:?}", env.install_paths);
        println!("steam_apps 条目数: {}", env.steam_apps.len());
        println!(
            "账号: steam={:?} ubisoft={:?} epic={:?} xbox={:?} gog={:?} ea={:?}",
            env.accounts.steam, env.accounts.ubisoft, env.accounts.epic,
            env.accounts.xbox, env.accounts.gog, env.accounts.ea
        );
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap();
        let output = quick_scan(&db, &env, &home, false, &[]).unwrap();
        let with_files = output.games.iter().filter(|g| !g.resolved_files.is_empty()).count();
        println!(
            "扫描: {} 个目录 / {} 个游戏命中 install_folder / {} 个有可用文件存档或设置",
            output.detected_folders,
            output.games.len(),
            with_files
        );
        for game in output.games.iter().filter(|g| !g.resolved_files.is_empty()) {
            println!(
                "  - {} ({} | {}) [{}] install={:?} {}",
                game.entry.title,
                game.entry.zh_cn.as_deref().unwrap_or("-"),
                format_bytes(game.backup_size),
                game.installed_platforms.join("+"),
                game.install_path,
                game.resolved_files.first().map(|r| r.resolved.clone()).unwrap_or_default()
            );
            for r in game.resolved_files.iter().skip(1) {
                println!("      + {}", r.resolved);
            }
        }
        // 命中安装但没解析出任何文件的：安装检测对、存档模板失败，诊断专用
        for game in output.games.iter().filter(|g| g.resolved_files.is_empty()) {
            println!(
                "  ? {}（install: {:?}，模板全部未命中）",
                game.entry.title,
                game.install_path.as_deref().unwrap_or("?")
            );
        }
    }

    fn format_bytes(bytes: u64) -> String {
        if bytes < 1024 { return format!("{bytes} B"); }
        if bytes < 1024 * 1024 { return format!("{:.1} KB", bytes as f64 / 1024.0); }
        if bytes < 1024 * 1024 * 1024 { return format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0)); }
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }

    #[test]
    fn dedup_subpaths_drops_child_and_duplicates() {
        // 数据库真实案例：Dying Light 同时登记父目录 239140\ 与子目录 ...\239140\remote\out\，
        // 子路径不去重会双份备份、大小双计（SPEC §3）
        let mk = |resolved: &str, kind: &str| ResolvedPath {
            template: resolved.into(),
            final_template: resolved.into(),
            resolved: resolved.into(),
            kind: crate::resolve::ResolvedKind::File,
            content_kind: kind.into(),
        };
        let mut paths = vec![
            mk(r"C:\U\239140\remote\out", "saves"),
            mk(r"C:\u\239140", "saves"),           // 父目录（大小写不同）
            mk(r"C:\U\239140\remote\out\", "saves"), // 子路径 + 尾分隔符（等价于第一条）
        ];
        dedup_subpaths(&mut paths);
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].resolved, r"C:\u\239140"); // 保留父目录

        // 无包含关系的多条路径互不影响
        let mut paths = vec![mk(r"C:\A", "saves"), mk(r"C:\B", "config")];
        dedup_subpaths(&mut paths);
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn backup_copies_a_save_inside_the_config_folder_only_once() {
        let root = std::env::temp_dir().join(format!("gm-overlap-{}", std::process::id()));
        let config = root.join("Config");
        let saves = config.join("Saves");
        fs::create_dir_all(&saves).unwrap();
        fs::write(config.join("options.ini"), b"options").unwrap();
        fs::write(saves.join("slot-01.sav"), b"test save").unwrap();
        let entry = GameEntry {
            title: "Overlap test".into(),
            pcgw_id: 1,
            install_folder: None,
            steam_id: None,
            gog_id: None,
            platforms: vec![],
            zh_cn: None,
            zh_hant: None,
            paths: SaveLocations {
                win: vec![config.to_string_lossy().into_owned(), saves.to_string_lossy().into_owned()],
                win_kinds: vec!["config".into(), "saves".into()],
                ..Default::default()
            },
        };
        let env = DetectedEnvironment { platform: Platform::Windows, ..Default::default() };
        let scanned = scan_game(&entry, &env, &root, false);
        assert_eq!(scanned.backup_size, 16);
        assert_eq!(scanned.resolved_files.len(), 1);
        assert_eq!(scanned.resolved_files[0].content_kind, "config");
        let backups = root.join("Backups");
        let path = crate::backup::backup_game(&entry, &scanned.resolved_files, &backups, 5, false).unwrap();
        let path = Path::new(&path);
        let manifest: crate::backup::BackupManifest = serde_json::from_slice(
            &fs::read(path.join(crate::backup::MANIFEST_FILE)).unwrap(),
        ).unwrap();
        assert_eq!(manifest.entries.len(), 1);
        assert_eq!(manifest.entries[0].content_type.as_deref(), Some("config"));
        let payload = path.join(&manifest.entries[0].dir);
        assert_eq!(fs::read(payload.join("Saves/slot-01.sav")).unwrap(), b"test save");
        assert_eq!(fs::read(payload.join("options.ini")).unwrap(), b"options");
        fs::remove_file(saves.join("slot-01.sav")).unwrap();
        let game = crate::backup::list_backups(&backups, entry.pcgw_id).unwrap().unwrap();
        let restored = crate::restore::restore_backup(
            &backups, &game, &game.backups[0].date, &env, &root, false,
        ).unwrap();
        assert!(restored.errors.is_empty());
        assert_eq!(fs::read(saves.join("slot-01.sav")).unwrap(), b"test save");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn glob_trailing_slash_template_matches_directory() {
        // 数据库真实案例：BF1 模板以 "\settings\" 结尾（目录+尾分隔符），必须能匹配
        let root = std::env::temp_dir().join(format!("gm-tslash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write_file(&root.join("AppData/Roaming/Battlefield 1/settings/video.cfg"), 10);

        let accounts = AccountIds::default();
        let no_env = |_: &str| -> Option<String> { None };
        let ctx = ResolveContext {
            platform: Platform::Windows,
            env: &no_env,
            home: &root,
            game_dir: None,
            steam_dir: None,
            ubisoft_dir: None,
            accounts: &accounts,
            all_accounts: false,
        };
        let results = resolve_template("{{p|appdata}}\\Battlefield 1\\settings\\", &ctx);
        assert_eq!(results.len(), 1, "尾分隔符目录模板必须匹配: {:?}", results);
        assert!(results[0].resolved.contains("settings"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_game_resolves_templates_and_sizes() {
        let root = std::env::temp_dir().join(format!("gm-game-{}", std::process::id()));
        // 游戏库根目录 lib/ 下的 CoolGame（install_folder 命中）
        write_file(&root.join("lib/CoolGame/saves/s1.sav"), 120);
        write_file(&root.join("lib/CoolGame/saves/s2.sav"), 30);
        write_file(&root.join("lib/CoolGame/main.exe"), 800);

        let entry = GameEntry {
            title: "CoolGame".into(),
            pcgw_id: 1,
            install_folder: Some("CoolGame".into()),
            steam_id: None,
            gog_id: None,
            platforms: vec!["Steam".into()],
            zh_cn: None,
            zh_hant: None,
            paths: SaveLocations {
                // {{p|game}} = install_path（库根目录下的 CoolGame）
                win: vec!["{{p|game}}\\saves\\*.sav".into(), "{{p|game}}".into(),
                          root.join("lib/CoolGame").to_string_lossy().into_owned(),
                          root.join("lib").to_string_lossy().into_owned(), "*.sav".into()],
                reg: vec![],
                mac: vec![],
                linux: vec![],
                win_kinds: vec!["saves".into()],
                reg_kinds: vec![],
                mac_kinds: vec![],
                linux_kinds: vec![],
            },
        };
        let env = DetectedEnvironment {
            platform: Platform::Windows,
            installed_games: vec![],
            install_paths: vec![crate::detect::InstallRoot { path: root.join("lib").to_string_lossy().to_string(), platform: "Steam".into() }],
            steam_apps: HashMap::new(),
            steam_last_played_ms: HashMap::new(),
            steam_path: None,
            ubisoft_path: None,
            accounts: AccountIds::default(),
        };
        let home = root.clone();
        let scanned = scan_game(&entry, &env, &home, false);

        assert_eq!(scanned.resolved_files.len(), 2);
        assert_eq!(scanned.backup_size, 150);
        assert!(scanned.latest_modified_ms.is_some());
        assert!(scanned.install_path.is_some()); // install_folder 命中根目录
        assert!(scanned.resolved_files[0].final_template.contains("{{p|game}}"));
        let _ = fs::remove_dir_all(&root);
    }

    // ==================================================================
    // 卸载残留核验（find_installed_verified）
    // ==================================================================

    fn steam_root(path: &Path) -> crate::detect::InstallRoot {
        crate::detect::InstallRoot {
            path: path.to_string_lossy().to_string(),
            platform: "Steam".into(),
        }
    }

    #[test]
    fn leftover_empty_folder_is_not_installed() {
        // 回归：卸载后 steamapps 里残留的空目录树（只剩空子目录）曾被判为已安装
        let root = std::env::temp_dir().join(format!("gm-leftover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("lib/GhostGame/_CommonRedist/vcredist")).unwrap();

        let roots = vec![steam_root(&root.join("lib"))];
        let apps = HashMap::new();
        let (path, platforms) =
            find_installed_verified("GhostGame", &roots, None, &apps);
        assert!(path.is_none(), "空壳目录树不应判为已安装: {path:?}");
        assert!(platforms.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn folder_with_real_files_is_installed() {
        let root = std::env::temp_dir().join(format!("gm-real-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write_file(&root.join("lib/RealGame/bin/game.exe"), 10);

        let roots = vec![steam_root(&root.join("lib"))];
        let apps = HashMap::new();
        let (path, platforms) = find_installed_verified("RealGame", &roots, None, &apps);
        assert!(path.is_some());
        assert_eq!(platforms, vec!["Steam".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn steam_folder_without_appmanifest_is_not_installed() {
        // 回归（Lust Epidemic 案例）：已知 steam_id 的游戏，acf 已被 Steam 删除
        // （= 已卸载），即使残留文件夹里还有文件也不算已安装
        let root = std::env::temp_dir().join(format!("gm-noacf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write_file(&root.join("lib/GhostGame/leftover.dll"), 10);

        let roots = vec![steam_root(&root.join("lib"))];
        let apps = HashMap::new(); // 无 appmanifest = Steam 已卸载
        let (path, platforms) =
            find_installed_verified("GhostGame", &roots, Some("12345"), &apps);
        assert!(path.is_none(), "acf 缺失的残留文件夹不应判为已安装: {path:?}");
        assert!(platforms.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn steam_appmanifest_is_authoritative_path() {
        // appmanifest 定位的安装目录即使与 install_folder 名称不同也以其为准
        let root = std::env::temp_dir().join(format!("gm-acf-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write_file(&root.join("lib/Actual Dir Name/game.exe"), 10);

        let roots = vec![steam_root(&root.join("lib"))];
        let mut apps = HashMap::new();
        apps.insert(
            "12345".to_string(),
            root.join("lib/Actual Dir Name").to_string_lossy().to_string(),
        );
        let (path, platforms) =
            find_installed_verified("Whatever", &roots, Some("12345"), &apps);
        assert!(path.unwrap().ends_with("Actual Dir Name"));
        assert_eq!(platforms, vec!["Steam".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstalled_game_saves_inside_leftover_folder_still_found() {
        // 回归（Lust Epidemic 案例的另一半）：游戏已卸载（acf 没了）→ 不算已安装；
        // 但存档留在安装目录里（{{p|game}} 模板）→ 必须仍能扫到（残留存档可备份）
        let root = std::env::temp_dir().join(format!("gm-leftsave-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        write_file(&root.join("lib/GhostGame/saves/s1.sav"), 64);

        let entry = GameEntry {
            title: "GhostGame".into(),
            pcgw_id: 7,
            install_folder: Some("GhostGame".into()),
            steam_id: Some("12345".into()), // 已知 id 但无 acf = 已卸载
            gog_id: None,
            platforms: vec!["Steam".into()],
            zh_cn: None,
            zh_hant: None,
            paths: SaveLocations {
                win: vec!["{{p|game}}\\saves\\*.sav".into()],
                reg: vec![],
                mac: vec![],
                linux: vec![],
                win_kinds: vec!["saves".into()],
                reg_kinds: vec![],
                mac_kinds: vec![],
                linux_kinds: vec![],
            },
        };
        let env = DetectedEnvironment {
            platform: Platform::Windows,
            install_paths: vec![steam_root(&root.join("lib"))],
            installed_games: vec![],
            steam_apps: HashMap::new(),
            steam_last_played_ms: HashMap::new(),
            steam_path: None,
            ubisoft_path: None,
            accounts: AccountIds::default(),
        };
        let home = root.clone();
        let scanned = scan_game(&entry, &env, &home, false);

        assert!(scanned.install_path.is_none(), "已卸载不应判安装");
        assert!(scanned.installed_platforms.is_empty());
        assert_eq!(scanned.resolved_files.len(), 1, "残留文件夹里的存档必须扫到");
        assert_eq!(scanned.backup_size, 64);
        let _ = fs::remove_dir_all(&root);
    }
}
