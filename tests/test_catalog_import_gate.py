from contextlib import closing
import gzip
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

SCRIPTS = Path(__file__).resolve().parents[1] / 'scripts/db'
sys.path.insert(0, str(SCRIPTS))
from make_release_db import export_database


class CatalogGateTests(unittest.TestCase):
    def setUp(self):
        folder = self.enterContext(TemporaryDirectory())
        self.target = Path(folder) / 'development.db'
        self.source = Path(folder) / 'wiki.db'
        self.output = Path(folder) / 'export.db'
        self.backups = Path(folder) / 'backups'
        with closing(sqlite3.connect(self.target)) as db, db:
            db.executescript('''CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,
                name_zh_hant TEXT, install_dir TEXT, steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
                INSERT INTO games VALUES(10,'Existing Game',NULL,NULL,NULL,123,NULL,'{}','[]');
                CREATE TABLE steam_raw (steam_appid TEXT PRIMARY KEY,payload BLOB,fetched_at TEXT);
                CREATE TABLE steam_products (steam_appid TEXT PRIMARY KEY,product_type TEXT);
                CREATE TABLE steam_names (steam_appid TEXT PRIMARY KEY,name_en TEXT,status TEXT);
                INSERT INTO steam_products VALUES('777','game'),('888','game');
                INSERT INTO steam_names VALUES('777','Different Game','ok'),('888','Correct Game™','en_only');''')
        with closing(sqlite3.connect(self.source)) as db, db:
            db.execute('''CREATE TABLE games(title TEXT,wiki_page_id INTEGER PRIMARY KEY,install_folder TEXT,
                       steam_id INTEGER,gog_id INTEGER,save_location TEXT,platform TEXT,wiki_revision INTEGER,
                       unresolved_buckets TEXT)''')
            paths = json.dumps({'win':['C:/Game/Saves'],'win_kinds':['saves'],
                                'mac':[],'mac_kinds':[],'linux':[],'linux_kinds':[],'reg':[],'reg_kinds':[]})
            db.executemany('INSERT INTO games VALUES(?,?,NULL,?,?,?,NULL,100,\'[]\')', [
                ('Existing Game', 10, 999, 111, paths),
                ('Unrelated Title', 20, 777, 222, paths),
                ('Correct Game', 30, 888, 333, paths)])

    def test_wiki_updates_paths_but_keeps_unproven_store_ids_out(self):
        runner = subprocess.run([sys.executable,'-X','utf8',str(SCRIPTS/'apply_pcgw_delta.py'),
                                 '--source',str(self.source),'--target',str(self.target),'--backup-dir',str(self.backups)],
                                capture_output=True,text=True,encoding='utf8')
        self.assertEqual(runner.returncode,0,runner.stderr)
        with closing(sqlite3.connect(self.target)) as db:
            self.assertEqual(db.execute('SELECT pcgw_id,steam_appid,gog_appid FROM games ORDER BY pcgw_id').fetchall(),
                             [(10,123,None),(30,888,None)])
            self.assertEqual(json.loads(db.execute('SELECT save_paths FROM games WHERE pcgw_id=10').fetchone()[0])['win'],
                             ['C:/Game/Saves'])

    def test_failed_source_validation_leaves_previous_export(self):
        self.output.write_bytes(b'earlier export')
        with closing(sqlite3.connect(self.target)) as db, db:
            db.execute('INSERT INTO steam_raw VALUES (?,?,?)',('123',gzip.compress(b'{"steam_appid":999,"type":"game"}'),'2026-11-15'))
        with self.assertRaisesRegex(ValueError,'Steam.*123'):
            export_database(self.target,self.output,self.backups)
        self.assertEqual(self.output.read_bytes(),b'earlier export')


if __name__ == '__main__':
    unittest.main()
