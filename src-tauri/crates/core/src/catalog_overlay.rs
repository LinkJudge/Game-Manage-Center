//! Fill missing user-catalog paths from the bundled catalog without changing either input.
use std::path::{Path, PathBuf};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use rusqlite::{Connection, OpenFlags, params};
use crate::database::{Database, SaveLocations};

pub struct PreparedCatalog {
    pub path: PathBuf,
    pub filled_games: usize,
}

fn parsed_paths(value: Option<&str>) -> Option<SaveLocations> {
    match value.map(str::trim) {
        None | Some("") | Some("[]") => Some(SaveLocations::default()),
        Some(json) => serde_json::from_str(json).ok(),
    }
}

fn populated(paths: &SaveLocations) -> bool {
    [&paths.win, &paths.reg, &paths.mac, &paths.linux]
        .iter().any(|bucket| bucket.iter().any(|p| !p.trim().is_empty()))
}

fn readonly(path: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("读取路径补全来源失败: {e}"))
}

/// Use a derived catalog only when a bundled route fills a completely empty entry.
/// Original names, IDs, folders, auxiliary tables and both input files stay intact.
pub fn prepare_user_catalog(user: &Path, bundled: &Path, output: &Path) -> Result<PreparedCatalog, String> {
    let identity = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    if identity(output) == identity(user) || identity(output) == identity(bundled) {
        return Err("有效数据库不能覆盖原用户库或内置库".into());
    }
    let count = Database::open_readonly(user)?.validate_catalog()?;
    Database::open_readonly(bundled)?.validate_catalog()?;
    let base = readonly(user)?;
    let fallback = readonly(bundled)?;
    let mut available = HashMap::new();
    {
        let mut stmt = fallback.prepare("SELECT pcgw_id, save_paths FROM games").map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,Option<String>>(1)?))).map_err(|e| e.to_string())?;
        for row in rows {
            let (id, raw) = row.map_err(|e| e.to_string())?;
            if raw.as_deref().and_then(|v| parsed_paths(Some(v))).is_some_and(|p| populated(&p)) {
                available.insert(id, raw.unwrap_or_default());
            }
        }
    }
    let mut updates = Vec::new();
    {
        let mut stmt = base.prepare("SELECT pcgw_id, save_paths FROM games").map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,Option<String>>(1)?))).map_err(|e| e.to_string())?;
        for row in rows {
            let (id, raw) = row.map_err(|e| e.to_string())?;
            if parsed_paths(raw.as_deref()).is_some_and(|p| !populated(&p)) {
                if let Some(new) = available.get(&id) { updates.push((id,raw,new.clone())); }
            }
        }
    }
    if updates.is_empty() {
        return Ok(PreparedCatalog { path: user.to_path_buf(), filled_games: 0 });
    }
    let parent = output.parent().ok_or("有效数据库没有父目录")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let temporary = loop {
        let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let p = parent.join(format!("catalog-paths-{}-{serial}.tmp", std::process::id()));
        if !p.exists() { break p; }
    };
    let result = (|| {
        // VACUUM INTO takes a consistent SQLite snapshot, including WAL contents.
        base.execute("VACUUM main INTO ?1", [temporary.to_str().ok_or("数据库路径编码无效")?]).map_err(|e| e.to_string())?;
        {
            let mut derived = Connection::open(&temporary).map_err(|e| e.to_string())?;
            let transaction = derived.transaction().map_err(|e| e.to_string())?;
            for (id, old, new) in &updates {
                let changed = transaction.execute("UPDATE games SET save_paths=?1 WHERE pcgw_id=?2 AND save_paths IS ?3",params![new,id,old]).map_err(|e| e.to_string())?;
                if changed != 1 { return Err("用户目录在补全期间发生变化，保留原库".into()); }
            }
            transaction.commit().map_err(|e| e.to_string())?;
        }
        if Database::open_readonly(&temporary)?.validate_catalog()? != count {
            return Err("补全前后游戏数量不一致".into());
        }
        std::fs::rename(&temporary,output).map_err(|e| format!("启用有效数据库失败: {e}"))?;
        Ok(PreparedCatalog { path: output.to_path_buf(), filled_games: updates.len() })
    })();
    let _ = std::fs::remove_file(&temporary);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use rusqlite::{params, Connection};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture { root: PathBuf, user: PathBuf, bundled: PathBuf, output: PathBuf }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("gmc-path-overlay-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&root).unwrap();
            let f = Self { user: root.join("user.db"), bundled: root.join("bundled.db"), output: root.join("effective.db"), root };
            for p in [&f.user, &f.bundled] {
                let c = Connection::open(p).unwrap();
                c.execute_batch("CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT); CREATE TABLE user_marker(value TEXT); INSERT INTO user_marker VALUES('keep');").unwrap();
            }
            f
        }
        fn row(&self, path: &Path, id: i64, paths: &str) {
            let c = Connection::open(path).unwrap();
            c.execute("INSERT INTO games VALUES(?1,'Original','用户原名','原名繁體','Original folder',4115450,NULL,?2,'[\"Steam\"]')", params![id,paths]).unwrap();
        }
    }
    impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }
    fn paths(path: &str) -> String { serde_json::json!({"win":[path],"reg":[],"mac":[],"linux":[],"win_kinds":["saves"]}).to_string() }

    #[test]
    fn missing_paths_are_filled_without_changing_original_or_names() {
        let f=Fixture::new();f.row(&f.user,208385,"{\"win\":[],\"reg\":[],\"mac\":[],\"linux\":[]}");f.row(&f.bundled,208385,&paths("C:/Verified/Saves"));
        let original=std::fs::read(&f.user).unwrap();
        let selected=prepare_user_catalog(&f.user,&f.bundled,&f.output).unwrap();
        assert_eq!(selected.filled_games,1);assert_eq!(selected.path,f.output);
        let db=Database::open_readonly(&selected.path).unwrap();let game=db.get_game(208385).unwrap().unwrap();
        assert_eq!(game.paths.win,vec!["C:/Verified/Saves"]);assert_eq!(game.zh_cn.as_deref(),Some("用户原名"));assert_eq!(game.title,"Original");
        assert_eq!(std::fs::read(&f.user).unwrap(),original);
        let c=Connection::open(&selected.path).unwrap();assert_eq!(c.query_row("SELECT value FROM user_marker",[],|r|r.get::<_,String>(0)).unwrap(),"keep");
    }
    #[test]
    fn existing_user_paths_take_precedence() {
        let f=Fixture::new();f.row(&f.user,1,&paths("old"));f.row(&f.bundled,1,&paths("new"));
        let selected=prepare_user_catalog(&f.user,&f.bundled,&f.output).unwrap();assert_eq!(selected.path,f.user);assert_eq!(selected.filled_games,0);assert!(!f.output.exists());
    }
    #[test]
    fn empty_or_invalid_bundled_paths_do_not_create_a_cache() {
        for value in ["{}","{\"win\":[]}","invalid"] {
            let f=Fixture::new();f.row(&f.user,1,"{}");f.row(&f.bundled,1,value);
            assert_eq!(prepare_user_catalog(&f.user,&f.bundled,&f.output).unwrap().filled_games,0);assert!(!f.output.exists());
        }
    }
    #[test]
    fn same_steam_appid_does_not_merge_distinct_pcgw_pages() {
        let f=Fixture::new();f.row(&f.user,1,"{}");f.row(&f.bundled,2,&paths("other game"));
        assert_eq!(prepare_user_catalog(&f.user,&f.bundled,&f.output).unwrap().filled_games,0);
    }
    #[test]
    fn malformed_user_paths_are_preserved_for_review() {
        let f=Fixture::new();f.row(&f.user,1,"{\"win\":\"bad type\"}");f.row(&f.bundled,1,&paths("new"));
        assert_eq!(prepare_user_catalog(&f.user,&f.bundled,&f.output).unwrap().filled_games,0);assert!(!f.output.exists());
    }
    #[test]
    fn other_platform_paths_are_not_overwritten() {
        let f=Fixture::new();f.row(&f.user,1,"{\"mac\":[\"old\"]}");f.row(&f.bundled,1,&paths("new"));
        assert_eq!(prepare_user_catalog(&f.user,&f.bundled,&f.output).unwrap().filled_games,0);
    }
    #[test]
    fn original_databases_cannot_be_used_as_output() {
        let f=Fixture::new();f.row(&f.user,1,"{}");f.row(&f.bundled,1,&paths("new"));
        assert!(prepare_user_catalog(&f.user,&f.bundled,&f.user).is_err());assert!(prepare_user_catalog(&f.user,&f.bundled,&f.bundled).is_err());
    }
    #[test]
    fn selected_catalog_reaches_the_real_save_scanner() {
        let f=Fixture::new();let save=f.root.join("slot1.sav");std::fs::write(&save,b"save").unwrap();
        f.row(&f.user,208385,"{}");f.row(&f.bundled,208385,&paths(&save.to_string_lossy()));
        let before=Database::open_readonly(&f.user).unwrap().get_game(208385).unwrap().unwrap();
        let env=crate::detect::DetectedEnvironment { platform:crate::platform::Platform::Windows,..Default::default() };
        assert!(crate::scanner::scan_game(&before,&env,&f.root,false).resolved_files.is_empty());
        let selected=prepare_user_catalog(&f.user,&f.bundled,&f.output).unwrap();
        let after=Database::open_readonly(&selected.path).unwrap().get_game(208385).unwrap().unwrap();
        assert_eq!(crate::scanner::scan_game(&after,&env,&f.root,false).resolved_files.len(),1);
    }
}
