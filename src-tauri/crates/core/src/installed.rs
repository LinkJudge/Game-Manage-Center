//! Installed-game evidence, independent of save-path coverage in the catalog.
use crate::{database::GameEntry, detect::{DetectedEnvironment, InstallRoot}};
use std::{collections::{HashMap, HashSet}, path::Path};
#[cfg(target_os="windows")]
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct InstalledGame {
    pub path: String,
    pub title: String,
    pub platform: String,
    pub steam_id: Option<String>,
    pub gog_id: Option<String>,
    pub package_family: Option<String>,
    pub installed_at_ms: Option<u64>,
    /// Unclassified registry entries are accepted only after a catalog match.
    pub catalog_only: bool,
    pub catalog_ids: Option<Vec<i64>>,
    pub product_type: Option<String>,
}

pub fn name_key(value: &str) -> String {
    value.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Only recognized release-edition suffixes are removed; sequels remain distinct.
pub fn edition_key(value: &str) -> String {
    let key = name_key(value);
    for suffix in ["gameoftheyearedition", "definitiveedition", "completeedition", "ultimateedition", "deluxeedition", "standardedition", "gotyedition"] {
        if let Some(base) = key.strip_suffix(suffix) {
            if base.len() >= 5 { return base.to_string(); }
        }
    }
    key
}

pub fn matches(entry: &GameEntry, game: &InstalledGame) -> bool {
    if let Some(ids) = &game.catalog_ids {
        return ids.contains(&entry.pcgw_id) || (ids.is_empty() && entry.pcgw_id == local_id(game));
    }
    if let (Some(a), Some(b)) = (&entry.steam_id, &game.steam_id) { return a == b; }
    if let (Some(a), Some(b)) = (&entry.gog_id, &game.gog_id) { return a == b; }
    let folder = Path::new(&game.path).file_name().unwrap_or_default().to_string_lossy();
    [Some(entry.title.as_str()), entry.install_folder.as_deref(),entry.zh_cn.as_deref(),entry.zh_hant.as_deref()].into_iter().flatten().any(|name| {
        let key = edition_key(name);
        !key.is_empty() && (key == edition_key(&game.title) || (!game.catalog_only && key == edition_key(&folder)))
    })
}

/// Local-only identity: JS-safe and outside the sequential custom-game range.
pub fn local_id(game: &InstalledGame) -> i64 {
    let hash = path_key(&game.path).bytes().fold(0xcbf29ce484222325u64, |h,b|(h ^ b as u64).wrapping_mul(0x100000001b3));
    -(1i64 << 50) - (hash & ((1u64 << 48) - 1)) as i64
}

/// Bind once against the complete identity index so ambiguous aliases are
/// rejected consistently by both ordinary and deep scans.
pub fn bind_catalog(db: &crate::database::Database, env: &DetectedEnvironment) -> Result<DetectedEnvironment,String> {
    let mut bound = env.clone();
    bound.steam_apps.retain(|id,_|db.product_type(id).is_none_or(crate::products::is_catalog_game_type));
    for game in &mut bound.installed_games {
        if let Some(kind) = game.steam_id.as_deref().and_then(|id|db.product_type(id)) { game.product_type=Some(kind.into()); }
    }
    bound.installed_games.retain(|g|g.product_type.as_deref().is_none_or(crate::products::is_catalog_game_type));
    if bound.installed_games.iter().all(|g|g.catalog_ids.is_some()) { return Ok(bound); }
    #[cfg(target_os = "windows")]
    {
        if bound.installed_games.iter().any(|g| g.package_family.is_some()) {
            let package_ids = db.xbox_package_ids()?;
            bound.installed_games.retain_mut(|game| {
                let Some(family) = &game.package_family else { return true; };
                if let Some(ids) = package_ids.get(family).filter(|ids| ids.len() == 1) {
                    game.catalog_ids = Some(ids.clone());
                    return true;
                }
                // A Store registration alone does not tell us whether this is a game.
                !game.catalog_only
            });
        }
    }
    let identities = db.install_identities()?;
    let mut names: HashMap<String,Vec<i64>> = HashMap::new();
    let mut steam: HashMap<String,Vec<i64>> = HashMap::new();
    let mut gog: HashMap<String,Vec<i64>> = HashMap::new();
    let by_id: HashMap<i64,&GameEntry> = identities.iter().map(|g|(g.pcgw_id,g)).collect();
    for item in &identities {
        for name in [Some(item.title.as_str()),item.install_folder.as_deref(),item.zh_cn.as_deref(),item.zh_hant.as_deref()].into_iter().flatten() {
            let key = edition_key(name);
            if !key.is_empty() { names.entry(key).or_default().push(item.pcgw_id); }
        }
        if let Some(id) = &item.steam_id { steam.entry(id.clone()).or_default().push(item.pcgw_id); }
        if let Some(id) = &item.gog_id { gog.entry(id.clone()).or_default().push(item.pcgw_id); }
    }
    for game in &mut bound.installed_games {
        if game.catalog_ids.is_some() { continue; }
        let mut ids = game.steam_id.as_ref().and_then(|id|steam.get(id)).or_else(||game.gog_id.as_ref().and_then(|id|gog.get(id))).cloned().unwrap_or_default();
        if ids.is_empty() {
            let folder = Path::new(&game.path).file_name().unwrap_or_default().to_string_lossy();
            let folder_key = if game.catalog_only { String::new() } else { edition_key(&folder) };
            for key in [edition_key(&game.title),folder_key] { if let Some(found)=names.get(&key) { ids.extend(found); } }
            ids.sort_unstable();ids.dedup();
            ids.retain(|id|matches(by_id[id],game));
            if ids.len()!=1 { ids.clear(); }
        }
        game.catalog_ids = Some(ids);
    }
    Ok(bound)
}

pub(crate) fn tool_title(title: &str) -> bool {
    let key = name_key(title);
    ["epicgameslauncher", "epiconlineservices", "goggalaxy", "ubisoftconnect", "ubisoftgamelauncher", "ubisoftgamelaunchercore", "eadesktop", "ealauncher", "origin", "rockstargameslauncher", "rockstargamessocialclub", "socialclub", "launcher", "battle.net", "battlenet", "steam", "steamworksshared", "commonredist", "directx", "support", "tools", "engine"].contains(&key.as_str())
        || key.contains("redistributable")
}

pub(crate) fn path_key(path: &str) -> String { path.replace('\\', "/").trim_end_matches('/').to_lowercase() }

fn push(games: &mut Vec<InstalledGame>, game: InstalledGame) {
    if tool_title(&game.title) || !Path::new(&game.path).is_dir() { return; }
    if let Some(old) = games.iter_mut().find(|g| path_key(&g.path) == path_key(&game.path)) {
        // A manifest/registry title is stronger than a directory fallback.
        if old.title == Path::new(&old.path).file_name().unwrap_or_default().to_string_lossy() && !game.title.is_empty() { old.title = game.title; }
        if old.steam_id.is_none() { old.steam_id = game.steam_id; }
        if old.gog_id.is_none() { old.gog_id = game.gog_id; }
        if old.package_family.is_none() { old.package_family = game.package_family; }
        if old.installed_at_ms.is_none() { old.installed_at_ms = game.installed_at_ms; }
        if old.product_type.is_none() { old.product_type = game.product_type; }
        old.catalog_only &= game.catalog_only;
        if old.platform == "本地" && game.platform != "本地" { old.platform = game.platform; }
        return;
    }
    games.push(game);
}

pub fn epic_records(json: &str) -> Vec<InstalledGame> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else { return vec![]; };
    let items: Vec<&serde_json::Value> = match value.get("InstallationList").and_then(|v|v.as_array()) {
        Some(list) => list.iter().collect(), None => vec![&value],
    };
    items.into_iter().filter_map(|v| {
        if v.get("bIsIncompleteInstall").and_then(|x|x.as_bool()) == Some(true) { return None; }
        let path = v.get("InstallLocation")?.as_str()?.to_string();
        let title = v.get("DisplayName").and_then(|v|v.as_str()).filter(|s|!s.is_empty())
            .map(str::to_string).unwrap_or_else(|| Path::new(&path).file_name().unwrap_or_default().to_string_lossy().into_owned());
        if tool_title(&title) { return None; }
        Some(InstalledGame { path, title, platform:"Epic".into(), ..Default::default() })
    }).collect()
}

fn gog_identity(text: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let id = |value: &serde_json::Value| value.as_str().map(str::to_string).or_else(||value.as_u64().map(|n|n.to_string()));
    let game_id = id(v.get("gameId")?)?;
    if let Some(root_id) = v.get("rootGameId").and_then(id) {
        if root_id != game_id { return None; }
    }
    Some((game_id,v.get("name")?.as_str()?.to_string()))
}

fn executable_in(dir: &Path, depth: usize, budget: &mut usize) -> bool {
    if depth > 3 || *budget == 0 { return false; }
    let Ok(entries) = std::fs::read_dir(dir) else { return false; };
    let mut children = Vec::new();
    for item in entries.flatten() {
        if *budget == 0 { break; } *budget -= 1;
        let Ok(kind) = item.file_type() else { continue; };
        if kind.is_symlink() { continue; }
        let name = item.file_name().to_string_lossy().to_lowercase();
        if kind.is_file() && name.ends_with(".exe") && !["unins", "uninstall", "setup", "install", "crash", "vc_redist", "dxsetup", "launcher", "eac", "easyanticheat", "battleye"].iter().any(|s|name.contains(s)) { return true; }
        if kind.is_dir() && ![".egstore", "engine", "redist", "_commonredist", "support", "directx", "__installer", "extras"].contains(&name.as_str()) { children.push(item.path()); }
    }
    children.sort();
    children.into_iter().any(|p|executable_in(&p, depth + 1, budget))
}

pub(crate) fn has_game_executable(dir: &Path) -> bool {
    executable_in(dir, 0, &mut 4096)
}

fn folder_game(dir: &Path, platform: &str) -> Option<InstalledGame> {
    let title = dir.file_name()?.to_string_lossy().into_owned();
    #[cfg(target_os = "windows")]
    if crate::xbox::has_config(dir) { return None; }
    if tool_title(&title) || !has_game_executable(dir) { return None; }
    let mut game = InstalledGame { path:dir.to_string_lossy().into_owned(), title, platform:platform.into(), ..Default::default() };
    if dir.join(".egstore").is_dir() { game.platform = "Epic".into(); }
    if let Ok(items) = std::fs::read_dir(dir) {
        for item in items.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with("goggame-") && name.ends_with(".info") {
                if let Ok(text) = std::fs::read_to_string(item.path()) {
                    if let Some((id,title)) = gog_identity(&text) {
                        game.gog_id = Some(id);
                        game.title = title;
                        game.platform = "GOG".into();
                        break;
                    }
                }
            }
        }
    }
    Some(game)
}

/// Enumerate library children only; never recursively traverse an entire disk.
pub fn library_games(roots: &[InstallRoot]) -> Vec<InstalledGame> {
    let mut games = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        // Steam's appmanifest remains authoritative; do not revive leftovers.
        if root.platform == "Steam" { continue; }
        let path = Path::new(&root.path);
        let leaf = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        if path.parent().is_none() || ["program files", "program files (x86)", "windows", "users", "appdata"].contains(&leaf.as_str()) { continue; }
        if !seen.insert(path_key(&root.path)) { continue; }
        let Ok(children) = std::fs::read_dir(&root.path) else { continue; };
        for child in children.flatten() {
            if !child.file_type().is_ok_and(|t|t.is_dir() && !t.is_symlink()) { continue; }
            if root.platform == "Epic" && !child.path().join(".egstore").is_dir() { continue; }
            if let Some(game) = folder_game(&child.path(), &root.platform) { push(&mut games, game); }
        }
    }
    games
}

#[cfg(target_os="windows")]
fn drive_roots() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let bits = unsafe { GetLogicalDrives() };
    (0..26).filter_map(|i| {
        if bits & (1 << i) == 0 { return None; }
        let path = format!("{}:\\", (b'A' + i) as char);
        let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        // Skip network/CD drives; discovery must not wait on remote shares.
        matches!(unsafe { GetDriveTypeW(wide.as_ptr()) }, 2 | 3).then(||PathBuf::from(path))
    }).collect()
}

#[cfg(target_os="windows")]
pub fn discover(env: &mut DetectedEnvironment) {
    let mut games = Vec::new();
    for (id, path) in &env.steam_apps {
        push(&mut games, InstalledGame { path:path.clone(), title:Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned(), platform:"Steam".into(), steam_id:Some(id.clone()), ..Default::default() });
    }
    if let Some(data) = std::env::var_os("PROGRAMDATA") {
        let data = PathBuf::from(data);
        if let Ok(text) = std::fs::read_to_string(data.join("Epic/UnrealEngineLauncher/LauncherInstalled.dat")) {
            for game in epic_records(&text) { push(&mut games, game); }
        }
        if let Ok(items) = std::fs::read_dir(data.join("Epic/EpicGamesLauncher/Data/Manifests")) {
            for item in items.flatten().filter(|p|p.path().extension().is_some_and(|e|e=="item")) {
                if let Ok(text) = std::fs::read_to_string(item.path()) { for game in epic_records(&text) { push(&mut games, game); } }
            }
        }
    }
    // Registered games may use any disk or custom directory. Do not mistake
    // launcher uninstall entries for game installations.
    for (hive, key) in [
        (winreg::enums::HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (winreg::enums::HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (winreg::enums::HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        let Ok(root) = winreg::RegKey::predef(hive).open_subkey(key) else { continue; };
        for key in root.enum_keys().flatten() {
            let Ok(reg) = root.open_subkey(&key) else { continue; };
            let title = reg.get_value::<String,_>("DisplayName").unwrap_or_default();
            let lower = title.to_lowercase();
            if lower.ends_with(" dlc") || lower.ends_with(" soundtrack") || lower.ends_with(" season pass") || lower.contains("pre-order") { continue; }
            let publisher = reg.get_value::<String,_>("Publisher").unwrap_or_default().to_lowercase();
            let platform = if publisher.contains("gog") {"GOG"} else if publisher.contains("ubisoft") {"Ubisoft"} else if publisher.contains("epic") {"Epic"} else if publisher.contains("electronic arts") {"EA"} else if publisher.contains("rockstar") {"Rockstar"} else if publisher.contains("blizzard") {"Battle.net"} else {"本地"};
            let path = reg.get_value::<String,_>("InstallLocation").unwrap_or_default();
            if title.is_empty() || tool_title(&title) || path.is_empty() { continue; }
            if platform == "本地" {
                push(&mut games, InstalledGame{path,title,platform:platform.into(),catalog_only:true,..Default::default()});
                continue;
            }
            if let Some(mut game) = folder_game(Path::new(&path), platform) {
                // GOG base-game metadata outranks DLC uninstall display names.
                if game.gog_id.is_none() { game.title = title; }
                // For MSI packages InstallDate can mean the last repair or update.
                if reg.get_value::<u32, _>("WindowsInstaller").unwrap_or(0) == 0 {
                    game.installed_at_ms = reg.get_value::<String,_>("InstallDate").ok().and_then(|date| install_date_ms(&date));
                }
                push(&mut games, game);
            }
        }
    }
    let mut roots = env.install_paths.clone();
    for drive in drive_roots() {
        for base in [drive.clone(), drive.join("Program Files"), drive.join("Program Files (x86)")] {
            for (folder, platform) in [("Epic Games","Epic"),("EpicGames","Epic"),("GOG Games","GOG"),("GOG Galaxy/Games","GOG"),("EA Games","EA"),("Origin Games","EA"),("Ubisoft Games","Ubisoft"),("Ubisoft/Ubisoft Game Launcher/games","Ubisoft"),("XboxGames","Xbox"),("Battle.net","Battle.net"),("Rockstar Games","Rockstar"),("Games","本地"),("Game","本地"),("游戏","本地")] {
                let path = base.join(folder);
                if path.is_dir() { roots.push(InstallRoot { path:path.to_string_lossy().into_owned(), platform:platform.into() }); }
            }
        }
    }
    for game in library_games(&roots) { push(&mut games, game); }
    for game in crate::xbox::discover(&roots) { push(&mut games, game); }
    games.sort_by_key(|game|path_key(&game.path));
    for game in &games {
        if game.catalog_only || game.package_family.is_some() { continue; }
        if let Some(parent) = Path::new(&game.path).parent() {
            let path = parent.to_string_lossy().into_owned();
            if !env.install_paths.iter().any(|r|path_key(&r.path)==path_key(&path)) { env.install_paths.push(InstallRoot{path,platform:game.platform.clone()}); }
        }
    }
    env.installed_games = games;
}

#[cfg(target_os="windows")]
fn install_date_ms(value: &str) -> Option<u64> {
    if value.len() != 8 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let date = chrono::NaiveDate::parse_from_str(value, "%Y%m%d").ok()?;
    if date > chrono::Local::now().date_naive() { return None; }
    let midnight = date.and_hms_opt(0, 0, 0)?.and_local_timezone(chrono::Local).earliest()?;
    u64::try_from(midnight.timestamp_millis()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_scan_orders_ea_by_install_completion_after_earlier_download() {
        let root = std::env::temp_dir().join(format!("gm-ea-install-{}", std::process::id()));
        let ea = root.join("EA/GridLegends");
        let xbox = root.join("Xbox/Soul Hackers 2");
        let log = ea.join("__Installer/InstallLog.txt");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::fs::write(ea.join("GridLegends.exe"), b"fixture").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::create_dir_all(&xbox).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let mut log_bytes = vec![0xff, 0xfe];
        log_bytes.extend("23:15:00  Installer finished with exit code: 0\r\n"
            .encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(&log, log_bytes).unwrap();

        let roots = vec![InstallRoot {
            path: root.join("EA").to_string_lossy().into_owned(),
            platform: "EA".into(),
        }];
        let mut env = DetectedEnvironment {
            install_paths: roots.clone(),
            installed_games: library_games(&roots),
            ..Default::default()
        };
        // Registry InstallLocation may end in a separator while the library path does not.
        env.installed_games[0].path.push(std::path::MAIN_SEPARATOR);
        env.installed_games.push(InstalledGame {
            path: xbox.to_string_lossy().into_owned(),
            title: "Soul Hackers 2".into(),
            platform: "Xbox".into(),
            ..Default::default()
        });
        let db_path = root.join("catalog.db");
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
            INSERT INTO games VALUES(1,'GRID Legends',NULL,NULL,'GridLegends',NULL,NULL,'{}','[]');
            INSERT INTO games VALUES(2,'Soul Hackers 2',NULL,NULL,'Soul Hackers 2',NULL,NULL,'{}','[]');").unwrap();
        drop(conn);
        let db = crate::database::Database::open_readonly(&db_path).unwrap();
        let install_order = || {
            let mut rows = crate::scanner::quick_scan(&db, &env, &root, false, &[]).unwrap().games;
            rows.sort_by_key(|g| std::cmp::Reverse(g.installed_at_ms));
            rows.into_iter().map(|g| g.entry.pcgw_id).collect::<Vec<_>>()
        };
        let completed = install_order();
        std::fs::write(&log, "Installer finished with exit code: 0\nInstaller finished with exit code: 1\n").unwrap();
        let failed = install_order();
        drop(db);
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(completed, [1, 2]);
        assert_eq!(failed, [2, 1]);
    }

    #[test]
    fn installed_games_without_saves_and_edition_folders_survive_quick_scan() {
        let root = std::env::temp_dir().join(format!("gm-installed-{}",std::process::id()));
        for name in ["Fortnite", "BioshockInfiniteCompleteEdition", "MysteryGame"] {
            let dir = root.join(name).join(".egstore");std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(root.join(name).join("game.exe"),b"fixture").unwrap();
        }
        let path = root.join("catalog.db");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
            INSERT INTO games VALUES(101,'Fortnite',NULL,NULL,'Fortnite',NULL,NULL,'{}','[]');
            INSERT INTO games VALUES(102,'BioShock Infinite',NULL,NULL,'BioShock Infinite',8870,NULL,'{}','[]');
            INSERT INTO games VALUES(103,'Mystery Game 2',NULL,NULL,'MysteryGame2',NULL,NULL,'{}','[]');
            INSERT INTO games VALUES(104,'Mystery-Game',NULL,NULL,'Other104',NULL,NULL,'{}','[]');
            INSERT INTO games VALUES(105,'Mystery Game',NULL,NULL,'Other105',NULL,NULL,'{}','[]');
            INSERT INTO games VALUES(106,'Shadow Play',NULL,NULL,'ShadowPlay',NULL,NULL,'{}','[]');").unwrap();
        drop(conn);
        let roots = vec![InstallRoot{path:root.to_string_lossy().into_owned(),platform:"Epic".into()}];
        let mut env = DetectedEnvironment{install_paths:roots.clone(),installed_games:library_games(&roots),..Default::default()};
        for game in &mut env.installed_games { game.product_type=Some("game".into()); }
        let software=root.join("Software/ShadowPlay");std::fs::create_dir_all(&software).unwrap();std::fs::write(software.join("app.exe"),b"fixture").unwrap();
        env.installed_games.push(InstalledGame{path:software.to_string_lossy().into_owned(),title:"NVIDIA ShadowPlay 11.0.9.0".into(),catalog_only:true,..Default::default()});
        let db = crate::database::Database::open_readonly(&path).unwrap();
        let scan = crate::scanner::quick_scan(&db,&env,&root,false,&[]).unwrap();
        assert!(scan.games.iter().any(|g|g.entry.pcgw_id==102 && g.install_path.as_ref().is_some_and(|p|p.contains("BioshockInfiniteCompleteEdition"))),"Epic edition folder must match even without any save files");
        assert!(scan.games.iter().any(|g|g.entry.title=="MysteryGame" && g.install_path.is_some()),"an installed game missing from the catalog must remain visible");
        assert!(!scan.games.iter().any(|g|g.entry.pcgw_id==103),"do not conflate a game with its sequel");
        let deep=crate::scanner::deep_scan(&db,&env,&root,false,&[]).unwrap();
        assert!(deep.games.iter().any(|g|g.entry.pcgw_id==102 && g.install_path.is_some()));
        assert!(deep.games.iter().any(|g|g.entry.title=="MysteryGame" && g.entry.pcgw_id < -(1i64<<50)));
        assert!(!deep.games.iter().any(|g|[103,104,105,106].contains(&g.entry.pcgw_id)),"deep scans must reject ambiguous aliases, sequels and software folder coincidences");
        assert!(scan.games.iter().all(|g|g.entry.pcgw_id.unsigned_abs() < (1u64<<53)),"local IDs must remain lossless in JS");
        drop(db);std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn manifests_ignore_incomplete_installs_and_launchers() {
        assert!(epic_records(r#"{"DisplayName":"Epic Games Launcher","InstallLocation":"D:/Epic"}"#).is_empty());
        assert!(epic_records(r#"{"DisplayName":"Game","InstallLocation":"D:/Games/Game","bIsIncompleteInstall":true}"#).is_empty());
        let records=epic_records(r#"{"DisplayName":"Real Game","InstallLocation":"D:/Other/CodeName"}"#);
        assert_eq!(records[0].title,"Real Game");
        assert!(tool_title("Epic Online Services"));
        assert!(tool_title("Ubisoft Game Launcher Core"));
        assert!(tool_title("Social Club"));
        assert_ne!(edition_key("Game 2"),edition_key("Game"));
    }

    #[test]
    fn library_fallback_does_not_revive_uninstalled_steam_or_launcher_folders() {
        let root=std::env::temp_dir().join(format!("gm-library-filter-{}",std::process::id()));
        for name in ["RemovedGame","Launcher"] { std::fs::create_dir_all(root.join(name)).unwrap();std::fs::write(root.join(name).join("app.exe"),b"fixture").unwrap(); }
        assert!(library_games(&[InstallRoot{path:root.to_string_lossy().into_owned(),platform:"Steam".into()}]).is_empty());
        assert!(library_games(&[InstallRoot{path:root.to_string_lossy().into_owned(),platform:"Epic".into()}]).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gog_dlc_metadata_cannot_replace_the_base_game_identity() {
        let dlc=r#"{"gameId":"2009792833","rootGameId":"1957528513","name":"Ghostrunner pre-order KATANA DLC"}"#;
        let base=r#"{"gameId":"1957528513","rootGameId":"1957528513","name":"Ghostrunner"}"#;
        assert!(gog_identity(dlc).is_none());
        assert_eq!(gog_identity(base),Some(("1957528513".into(),"Ghostrunner".into())));
        let root=std::env::temp_dir().join(format!("gm-gog-identity-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("game.exe"),b"fixture").unwrap();
        std::fs::write(root.join("goggame-1.info"),dlc).unwrap();
        std::fs::write(root.join("goggame-2.info"),base).unwrap();
        let game=folder_game(&root,"GOG").unwrap();
        assert_eq!(game.title,"Ghostrunner");assert_eq!(game.gog_id.as_deref(),Some("1957528513"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn software_and_unclassified_apps_are_not_game_inventory() {
        let root=std::env::temp_dir().join(format!("gm-game-only-{}",std::process::id()));
        for name in ["RealGame","Wallpaper","UnknownTool","NewGame"] { std::fs::create_dir_all(root.join(name)).unwrap();std::fs::write(root.join(name).join("app.exe"),b"fixture").unwrap(); }
        let path=root.join("db.sqlite");let c=rusqlite::Connection::open(&path).unwrap();
        c.execute_batch("CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
          INSERT INTO games VALUES(1,'Wallpaper Engine',NULL,NULL,'Wallpaper',431960,NULL,'{}','[]');
          INSERT INTO games VALUES(2,'Real Game',NULL,NULL,'RealGame',NULL,NULL,'{}','[]');").unwrap();drop(c);
        let mut env=DetectedEnvironment{install_paths:vec![InstallRoot{path:root.to_string_lossy().into_owned(),platform:"Steam".into()}],..Default::default()};
        env.steam_apps.insert("431960".into(),root.join("Wallpaper").to_string_lossy().into_owned());
        env.installed_games=vec![
          InstalledGame{path:root.join("Wallpaper").to_string_lossy().into_owned(),title:"Wallpaper Engine".into(),platform:"Steam".into(),steam_id:Some("431960".into()),..Default::default()},
          InstalledGame{path:root.join("UnknownTool").to_string_lossy().into_owned(),title:"Unknown Tool".into(),..Default::default()},
          InstalledGame{path:root.join("NewGame").to_string_lossy().into_owned(),title:"Confirmed New Game".into(),product_type:Some("game".into()),..Default::default()},
        ];
        let db=crate::database::Database::open_readonly(&path).unwrap();
        let quick=crate::scanner::quick_scan(&db,&env,&root,false,&[]).unwrap();
        assert!(quick.games.iter().any(|g|g.entry.title=="Confirmed New Game"));
        assert!(!quick.games.iter().any(|g|g.entry.pcgw_id==1 || g.entry.title=="Unknown Tool"));
        let deep=crate::scanner::deep_scan(&db,&env,&root,false,&[]).unwrap();
        assert!(!deep.games.iter().any(|g|g.entry.pcgw_id==1 || g.entry.title=="Unknown Tool"));
        drop(db);std::fs::remove_dir_all(root).unwrap();
    }
}
