//! Product classification is independent of localized names and save coverage.
use std::{collections::HashMap, sync::OnceLock};
use rusqlite::Connection;

#[derive(serde::Deserialize)]
struct Index {
    #[serde(default)]
    generated_at: String,
    types: HashMap<String,String>,
}

fn bundled() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| serde_json::from_str(include_str!("../../../resources/steam-product-types.json")).expect("valid bundled product classification"))
}

pub fn is_game_type(kind: &str) -> bool { matches!(kind,"game" | "demo" | "mod") }
// Steam's advertising code also occurs on catalog-confirmed playable games.
// Keep catalog-confirmed games; it is not sufficient proof for unknown apps.
pub fn is_catalog_game_type(kind: &str) -> bool { is_game_type(kind) || kind == "advertising" }

pub struct ProductPolicy { types: HashMap<String,String> }

impl ProductPolicy {
    pub fn load(conn: &Connection) -> Self {
        let index = bundled();
        let mut types = index.types.clone();
        // The table is optional so databases from older releases remain valid.
        if let Ok(mut stmt) = conn.prepare("SELECT steam_appid,product_type,observed_at FROM steam_products") {
            if let Ok(rows) = stmt.query_map([], |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?))) {
                for (id,kind,stamp) in rows.flatten() {
                    if !types.contains_key(&id) || stamp >= index.generated_at { types.insert(id,kind); }
                }
            }
        }
        Self { types }
    }
    pub fn kind(&self, id: &str) -> Option<&str> { self.types.get(id).map(String::as_str) }
    pub fn allows_catalog_entry(&self, id: Option<&str>) -> bool {
        id.and_then(|id|self.kind(id)).is_none_or(is_catalog_game_type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_software_is_excluded_and_legacy_catalogs_still_open() {
        let c=Connection::open_in_memory().unwrap();let p=ProductPolicy::load(&c);
        assert_eq!(p.kind("431960"),Some("application"));
        assert!(!p.allows_catalog_entry(Some("431960")));
        assert!(p.allows_catalog_entry(None));
        assert!(!is_game_type("dlc"));assert!(!is_game_type("music"));
        assert!(is_game_type("game"));
    }
    #[test]
    fn newer_classification_can_override_a_bundled_snapshot() {
        let c=Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE steam_products(steam_appid TEXT,product_type TEXT,observed_at TEXT);INSERT INTO steam_products VALUES('999999991','application','9999-01-01');INSERT INTO steam_products VALUES('999999993','advertising','9999-01-01');").unwrap();
        let p=ProductPolicy::load(&c);assert!(!p.allows_catalog_entry(Some("999999991")));
        assert!(p.allows_catalog_entry(Some("999999993")));
        assert!(!is_game_type("advertising"));
    }

    #[test]
    fn catalog_apis_do_not_offer_software_as_games() {
        let path=std::env::temp_dir().join(format!("gm-product-policy-{}.db",std::process::id()));
        let c=Connection::open(&path).unwrap();
        c.execute_batch("CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
          INSERT INTO games VALUES(1,'Wallpaper Engine',NULL,NULL,'wallpaper_engine',431960,NULL,'{}','[]');
          INSERT INTO games VALUES(2,'Real Game',NULL,NULL,'RealGame',NULL,NULL,'{}','[]');").unwrap();
        drop(c);let db=crate::database::Database::open_readonly(&path).unwrap();
        assert_eq!(db.total_games().unwrap(),2);
        assert_eq!(db.managed_game_count().unwrap(),1);
        assert!(db.get_game(1).unwrap().is_none());
        assert!(db.list_games_by_steam_ids(&["431960"]).unwrap().is_empty());
        assert_eq!(db.list_all_games().unwrap().len(),1);
        assert_eq!(db.install_identities().unwrap().len(),1);
        assert_eq!(db.title_names().unwrap().len(),1);
        assert!(db.list_games(Some("Wallpaper"),20,0).unwrap().is_empty());
        drop(db);std::fs::remove_file(path).unwrap();
    }
}
