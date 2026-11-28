"""小黑盒 AppID 迁移的离线回归：重复、冲突、历史保留、预算和导出。"""
import gzip
import hashlib
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
sys.path[:0]=[str(ROOT/'scripts/db'),str(ROOT/'scripts/zh-names')]
from migrate_xhh_appid import migrate_connection, read_plan, table_digest
from make_release_db import export_database, connection

class XhhMigrationTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup)
        self.path=Path(self.tmp.name)/'full.db'
        self.c=sqlite3.connect(self.path);self.addCleanup(self.c.close)
        self.c.executescript('''
        CREATE TABLE games(id INTEGER PRIMARY KEY,pcgw_id INTEGER UNIQUE,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
        INSERT INTO games VALUES(1,100,'Game A',NULL,NULL,'Game',123,NULL,'{}','[]');
        INSERT INTO games VALUES(2,101,'Game B','旧译',NULL,'Game',123,NULL,'{}','[]');
        INSERT INTO games VALUES(3,102,'Other',NULL,NULL,'Other',456,NULL,'{}','[]');
        CREATE TABLE name_sources(pcgw_id INTEGER,source TEXT,name TEXT,status TEXT,checked_at TEXT,name_en TEXT,name_ja TEXT,PRIMARY KEY(pcgw_id,source));
        INSERT INTO name_sources VALUES(100,'xiaoheihe','旧名','named','2026-11-03T10:00:00','Old',NULL);
        INSERT INTO name_sources VALUES(101,'xiaoheihe','新名','named','2026-11-03T11:00:00','New',NULL);
        INSERT INTO name_sources VALUES(102,'xiaoheihe',NULL,'no_name','2026-11-03T11:00:00',NULL,NULL);
        CREATE TABLE xhh_raw(pcgw_id INTEGER PRIMARY KEY,payload BLOB,fetched_at TEXT);
        CREATE TABLE steam_names(steam_appid TEXT,name_zh TEXT,name_en TEXT,status TEXT);
        CREATE TABLE extra_names(steam_appid TEXT,name TEXT,status TEXT,hot_rank INTEGER,checked_at TEXT);
        ''')
        old_raw = gzip.compress(b'{"steam_appid":123,"name":"Old"}', mtime=0)
        self.new_raw = gzip.compress(b'{"steam_appid":123,"name":"New"}', mtime=0)
        self.c.executemany('INSERT INTO xhh_raw VALUES(?,?,?)',
                           [(100, old_raw, '2026-11-03T10:00:00'),
                            (101, self.new_raw, '2026-11-03T11:00:00')])
        self.c.commit()
    def apply(self):
        self.c.execute('BEGIN IMMEDIATE')
        try:
            r=migrate_connection(self.c);self.c.commit();return r
        except BaseException:
            self.c.rollback();raise
    def test_latest_result_preserves_all_original_values(self):
        before=table_digest(self.c,'games');r=self.apply()
        self.assertEqual((r['old_names'],r['names_by_appid'],r['conflicting_appids']),(3,2,1))
        self.assertEqual(self.c.execute("SELECT name FROM xhh_names WHERE steam_appid='123'").fetchone()[0],'新名')
        self.assertEqual(self.c.execute('SELECT COUNT(*) FROM xhh_name_history').fetchone()[0],3)
        self.assertEqual(self.c.execute("SELECT payload FROM xhh_raw WHERE steam_appid='123'").fetchone()[0],self.new_raw)
        self.assertEqual(self.c.execute('SELECT COUNT(*) FROM xhh_raw_history').fetchone()[0],2)
        self.assertEqual(table_digest(self.c,'games'),before)
        self.assertFalse(self.c.execute("SELECT 1 FROM sqlite_master WHERE name='name_sources'").fetchone())
        self.assertEqual(self.c.execute('PRAGMA quick_check').fetchone()[0],'ok')
    def test_idempotent(self):
        self.apply();before=table_digest(self.c,'xhh_names')
        self.assertTrue(self.apply()['already_migrated'])
        self.assertEqual(before,table_digest(self.c,'xhh_names'))
    def test_preview_does_not_write(self):
        self.c.close();before=hashlib.sha256(self.path.read_bytes()).hexdigest()
        self.c=sqlite3.connect(self.path.as_uri()+'?mode=ro',uri=True);self.addCleanup(self.c.close)
        self.assertEqual(read_plan(self.c)[0]['names_by_appid'],2)
        self.assertEqual(before,hashlib.sha256(self.path.read_bytes()).hexdigest())
    def test_invalid_mapping_aborts(self):
        self.c.execute('UPDATE games SET steam_appid=0 WHERE pcgw_id=100');self.c.commit()
        with self.assertRaises(ValueError):self.apply()
        self.assertEqual(self.c.execute('SELECT COUNT(*) FROM name_sources').fetchone()[0],3)
    def test_other_source_aborts(self):
        self.c.execute("UPDATE name_sources SET source='other' WHERE pcgw_id=100");self.c.commit()
        with self.assertRaises(ValueError):self.apply()
        self.assertFalse(self.c.execute("SELECT 1 FROM sqlite_master WHERE name='xhh_names'").fetchone())
    def test_late_error_rolls_back_table_renames(self):
        self.c.execute("UPDATE name_sources SET checked_at='bad-time' WHERE pcgw_id=102");self.c.commit()
        with self.assertRaises(ValueError):self.apply()
        self.assertEqual(self.c.execute('SELECT COUNT(*) FROM name_sources').fetchone()[0],3)
        self.assertEqual(self.c.execute('SELECT COUNT(*) FROM xhh_raw').fetchone()[0],2)


    def test_release_excludes_both_histories(self):
        self.apply();out=Path(self.tmp.name)/'release.db';export_database(self.path,out)
        with connection(out) as c:
            present={r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type='table'")}
            self.assertIn('xhh_names',present)
            self.assertFalse(present & {'xhh_raw','xhh_name_history','xhh_raw_history'})

if __name__=='__main__':unittest.main()
