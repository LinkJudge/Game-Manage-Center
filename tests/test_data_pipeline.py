"""数据库导出和采集保护的离线回归，不访问任何第三方接口。"""
import gzip
import hashlib
from importlib.util import find_spec
import sqlite3
import sys
import tempfile
import unittest
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT/"scripts/db"),str(ROOT/"scripts/zh-names")]
from make_release_db import export_database, connection
import web_display
from catalog_input import validate_target

LOCAL_COLLECTION_TESTS = find_spec("collection_state") is not None
if LOCAL_COLLECTION_TESTS:
    from collection_state import BudgetExceeded, daily_usage, reserve_request, single_collector

class PipelineTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.source = self.root/"full.db"
        self.out = self.root/"release.db"
        self.backups = self.root/"backups"
        with connection(self.source) as conn:
            conn.executescript("""
            CREATE TABLE games(id INTEGER PRIMARY KEY,pcgw_id INTEGER UNIQUE,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
            INSERT INTO games VALUES(1,100,'Game','简体','繁體','Game',123,456,'{"win":["x"]}','["Steam"]');
            CREATE TABLE name_sources(pcgw_id INTEGER,source TEXT,checked_at TEXT);
            CREATE TABLE steam_raw(steam_appid TEXT,payload BLOB);
            CREATE TABLE xhh_raw(pcgw_id INTEGER,payload BLOB);
            """)
            conn.execute("INSERT INTO steam_raw VALUES('123', ?)",
                         (gzip.compress(b'{"type":"game","steam_appid":123}', mtime=0),))
            conn.execute("INSERT INTO xhh_raw VALUES(100, ?)",
                         (gzip.compress(b'{"steam_appid":123,"name":"Game"}', mtime=0),))
    def digest(self,p):
        return hashlib.sha256(p.read_bytes()).hexdigest()
    def test_export_keeps_source_and_supports_old_and_new_queries(self):
        before=self.digest(self.source)
        result=export_database(self.source,self.out,self.backups)
        self.assertEqual(result["games"],1)
        self.assertEqual(before,self.digest(self.source))
        with connection(self.out) as conn:
            new=conn.execute("SELECT name_en,pcgw_id,install_dir,steam_appid,gog_appid,stores,name_zh,save_paths FROM games").fetchall()
            old=conn.execute("SELECT title,wiki_page_id,install_folder,steam_id,gog_id,platform,zh_CN,save_location FROM games").fetchall()
            self.assertEqual(new,old)
            self.assertEqual(conn.execute("SELECT count(*) FROM sqlite_master WHERE name IN ('steam_raw','xhh_raw')").fetchone()[0],0)
        export_database(self.source,self.out,self.backups)
        self.assertEqual(len(list(self.backups.glob("*.bak"))),1)
    def test_export_removes_only_software_pages_from_the_snapshot(self):
        with connection(self.source) as conn:
            conn.executescript("""
                INSERT INTO games(id,pcgw_id,name_en,steam_appid) VALUES
                    (2,101,'Game editor',123),(3,102,'Standalone game',NULL);
                CREATE TABLE wiki_software_pages(pcgw_id INTEGER PRIMARY KEY);
                INSERT INTO wiki_software_pages VALUES(101);
                CREATE TABLE pcgw_path_revisions(pcgw_id INTEGER PRIMARY KEY,revision INTEGER);
                INSERT INTO pcgw_path_revisions VALUES(100,4),(101,7),(102,9);
            """)
        before = self.digest(self.source)
        result = export_database(self.source, self.out, self.backups)
        self.assertEqual(result["games"], 2)
        with connection(self.out) as conn:
            self.assertEqual(conn.execute("SELECT pcgw_id,name_en FROM games ORDER BY pcgw_id").fetchall(),
                             [(100, "Game"), (102, "Standalone game")])
            self.assertEqual(conn.execute("SELECT * FROM pcgw_path_revisions ORDER BY pcgw_id").fetchall(),
                             [(100, 4), (102, 9)])
        self.assertEqual(self.digest(self.source), before)

    def test_export_respects_reviewed_scope_without_excluding_other_game_versions(self):
        with connection(self.source) as conn:
            conn.executescript("""
                INSERT INTO games(id,pcgw_id,name_en,steam_appid) VALUES
                    (2,101,'Animation software',124),(3,102,'Original game in a collection',125);
                CREATE TABLE catalog_scope_exclusions(pcgw_id INTEGER PRIMARY KEY);
                INSERT INTO catalog_scope_exclusions VALUES(101);
                CREATE TABLE pcgw_path_revisions(pcgw_id INTEGER PRIMARY KEY,revision INTEGER);
                INSERT INTO pcgw_path_revisions VALUES(100,4),(101,7),(102,9);
            """)
        before = self.digest(self.source)
        self.assertEqual(export_database(self.source, self.out, self.backups)["games"], 2)
        with connection(self.out) as conn:
            self.assertEqual(conn.execute("SELECT pcgw_id FROM games ORDER BY pcgw_id").fetchall(), [(100,), (102,)])
            self.assertEqual(conn.execute("SELECT pcgw_id FROM pcgw_path_revisions ORDER BY pcgw_id").fetchall(),
                             [(100,), (102,)])
        self.assertEqual(self.digest(self.source), before)

    def assert_export_rejects_raw_change(self, sql, reason):
        export_database(self.source, self.out, self.backups)
        before = self.digest(self.out)
        with connection(self.source) as conn:
            conn.execute(sql)
        with self.assertRaisesRegex(ValueError, reason):
            export_database(self.source, self.out, self.backups)
        self.assertEqual(self.digest(self.out), before)

    def test_unmapped_legacy_xhh_cannot_replace_a_verified_export(self):
        self.assert_export_rejects_raw_change("UPDATE xhh_raw SET pcgw_id=999",
                                            "无法确定对应的 Steam 商品编号")

    def test_corrupt_steam_raw_cannot_replace_a_verified_export(self):
        self.assert_export_rejects_raw_change("UPDATE steam_raw SET payload=X'1234'",
                                            "Steam 有效原文校验失败")

    def test_active_writer_aborts_without_replacing_output(self):
        export_database(self.source,self.out,self.backups);before=self.digest(self.out)
        with connection(self.source) as lock:
            lock.execute("BEGIN IMMEDIATE")
            with self.assertRaises(sqlite3.OperationalError):
                export_database(self.source,self.out,self.backups)
            self.assertEqual(before,self.digest(self.out))
    def test_same_path_and_empty_input_are_rejected(self):
        with self.assertRaises(ValueError):export_database(self.source,self.source,self.backups)
        with connection(self.source) as conn:conn.execute("DELETE FROM games")
        with self.assertRaises(ValueError):export_database(self.source,self.out,self.backups)
        self.assertFalse(self.out.exists())

    def test_verified_member_name_survives_while_localized_titles_take_precedence(self):
        with connection(self.source) as conn:
            web_display.initialize(conn)
            conn.execute("INSERT INTO catalog_original_titles VALUES(100,'Member II',7,'catalog_snapshot','digest')")
            web_display.apply_pages(conn,[100])
            self.assertEqual(('Member II',)*3,conn.execute("SELECT name_en,name_zh,name_zh_hant FROM games").fetchone())
            conn.executemany("INSERT INTO web_display_titles VALUES(100,?,?,?,?,?,?)", [
                ('xhh_api','schinese','成员二','official-url','2026-11-28','evidence'),
                ('steam','english','Member II™','official-url','2026-11-28','evidence'),
            ])
            web_display.apply_pages(conn,[100])
            self.assertEqual(('Member II™','成员二','Member II™'),conn.execute("SELECT name_en,name_zh,name_zh_hant FROM games").fetchone())
        export_database(self.source,self.out,self.backups)
        with connection(self.out) as published:
            self.assertEqual(('Member II™','成员二','Member II™'),published.execute("SELECT name_en,name_zh,name_zh_hant FROM games").fetchone())
            self.assertIsNone(published.execute("SELECT 1 FROM sqlite_master WHERE name='catalog_original_titles'").fetchone())
    def test_disproved_steam_id_cannot_return_on_reimport(self):
        with connection(self.source) as conn:
            web_display.initialize(conn)
            conn.execute("INSERT INTO steam_identity_corrections VALUES (100,999,123,'proof')")
            conn.execute("UPDATE games SET steam_appid=999 WHERE pcgw_id=100")
            self.assertEqual((123,),conn.execute("SELECT steam_appid FROM games").fetchone())
            conn.execute("INSERT OR REPLACE INTO games(id,pcgw_id,name_en,steam_appid) VALUES(1,100,'Game',999)")
            self.assertEqual((123,),conn.execute("SELECT steam_appid FROM games").fetchone())
            conn.execute("UPDATE games SET steam_appid=555 WHERE pcgw_id=100")
            self.assertEqual((555,),conn.execute("SELECT steam_appid FROM games").fetchone())

    @unittest.skipUnless(LOCAL_COLLECTION_TESTS, "requires the local collection tools")
    def test_daily_budget_counts_failed_attempts_and_survives_restart(self):
        with connection(self.source) as conn:
            conn.execute("INSERT INTO name_sources VALUES(100,'xiaoheihe',?)",(datetime.now().isoformat(),))
        reserve_request(self.source,limit=3);reserve_request(self.source,limit=3)
        with self.assertRaises(BudgetExceeded):reserve_request(self.source,limit=3)
        with connection(self.source) as conn:self.assertEqual(daily_usage(conn),3)
    @unittest.skipUnless(LOCAL_COLLECTION_TESTS, "requires the local collection tools")
    def test_process_lock_excludes_second_collector(self):
        lock=self.root/"collector.lock"
        with single_collector(lock):
            with self.assertRaises(RuntimeError):
                with single_collector(lock):pass
        with single_collector(lock):pass
    def test_collection_refuses_bundled_database(self):
        with self.assertRaises(ValueError):validate_target(ROOT/"src-tauri/resources/database.db")
        self.assertEqual(validate_target(self.source),self.source)

if __name__=="__main__":unittest.main()
