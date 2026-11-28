"""库外名称清理的离线回归：保留未决数据、复用来源、完整归档和安全失败。"""
import hashlib,json,sqlite3,sys,tempfile,unittest
from pathlib import Path
from unittest.mock import patch
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT/'scripts/db'))
import curate_extra_names as module
from curate_extra_names import make_plan,apply_plan,apply_file,daily_usage
from make_release_db import connection,export_database

class ExtraCurationTests(unittest.TestCase):
 def setUp(self):
  self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup);self.root=Path(self.tmp.name);self.db=self.root/'full.db'
  self.c=sqlite3.connect(self.db);self.addCleanup(self.c.close)
  self.c.executescript('''
  CREATE TABLE games(id INTEGER PRIMARY KEY,pcgw_id INTEGER UNIQUE,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);
  INSERT INTO games VALUES(1,101,'A',NULL,NULL,'A',1,NULL,'{}','[]');
  INSERT INTO games VALUES(2,102,'B','人工名',NULL,'B',2,NULL,'{}','[]');
  CREATE TABLE xhh_names(steam_appid TEXT PRIMARY KEY,source TEXT,name TEXT,status TEXT,checked_at TEXT,name_en TEXT,name_ja TEXT);
  INSERT INTO xhh_names VALUES('2','xiaoheihe','较新来源名','named','2026-11-03T12:00:00','Keep EN','Keep JA');
  CREATE TABLE extra_names(steam_appid TEXT PRIMARY KEY,name TEXT,status TEXT,hot_rank INTEGER,checked_at TEXT);
  INSERT INTO extra_names VALUES('1','中文甲','named',1,'2026-11-03T10:00:00');
  INSERT INTO extra_names VALUES('2','旧来源名','named',2,'2026-11-03T10:00:00');
  INSERT INTO extra_names VALUES('3','未确定','named',3,'2026-11-03T10:00:00');
  INSERT INTO extra_names VALUES('4','Some DLC','latin',4,'2026-11-03T10:00:00');
  ''')
  self.targets=[dict(zip(('steam_appid','name','status','hot_rank','checked_at'),r)) for r in self.c.execute('SELECT * FROM extra_names')]
  self.rows=[{'steam_appid':str(a),'kind':kind,'pcgw_pages':[{'pageid':100+a}] if confirmed else []} for a,kind,confirmed in [(1,'game',True),(2,'game',True),(3,'game',False),(4,'dlc',False)]]
 def plan(self):return make_plan(self.c,self.rows,self.targets,'verified-digest','audit/results.json')
 def apply(self,plan=None):
  plan=plan or self.plan();self.c.execute('BEGIN IMMEDIATE')
  try:r=apply_plan(self.c,plan);self.c.commit();return r
  except BaseException:self.c.rollback();raise
 def test_only_unconfirmed_games_remain(self):
  self.apply();self.assertEqual(self.c.execute('SELECT steam_appid FROM extra_names').fetchall(),[('3',)])
  self.assertEqual(self.c.execute('SELECT COUNT(*) FROM extra_name_decisions').fetchone()[0],4)
 def test_reuses_name_and_only_fills_missing_main_value(self):
  self.apply();self.assertEqual(self.c.execute('SELECT name_zh FROM games ORDER BY id').fetchall(),[('中文甲',),('人工名',)])
  self.assertEqual(self.c.execute("SELECT name FROM xhh_names WHERE steam_appid='1'").fetchone()[0],'中文甲')
 def test_existing_source_all_fields_are_untouched(self):
  before=self.c.execute("SELECT * FROM xhh_names WHERE steam_appid='2'").fetchone();self.apply()
  self.assertEqual(before,self.c.execute("SELECT * FROM xhh_names WHERE steam_appid='2'").fetchone())
 def test_unreviewed_new_records_are_retained(self):
  self.c.execute("INSERT INTO extra_names VALUES('999','new','latin',999,'2026-11-03T10:00:00')");self.c.commit();self.apply()
  self.assertEqual({r[0] for r in self.c.execute('SELECT steam_appid FROM extra_names')},{'3','999'})
 def test_changed_record_aborts_before_deletion(self):
  self.c.execute("UPDATE extra_names SET name='changed' WHERE steam_appid='4'");self.c.commit()
  with self.assertRaises(ValueError):self.plan()
  self.assertEqual(self.c.execute('SELECT COUNT(*) FROM extra_names').fetchone()[0],4)
 def test_multi_page_appid_is_not_automatically_renamed(self):
  self.c.execute("INSERT INTO games VALUES(3,103,'Alias',NULL,NULL,'Alias',1,NULL,'{}','[]')");self.c.commit();r=self.apply()
  self.assertFalse(r['name_fills']);self.assertIsNone(self.c.execute('SELECT name_zh FROM games WHERE id=1').fetchone()[0])
 def test_japanese_title_is_not_written_as_chinese(self):
  self.c.execute("UPDATE extra_names SET name='日本語タイトル' WHERE steam_appid='1'");self.c.commit()
  self.targets[0]['name']='日本語タイトル';self.apply()
  self.assertIsNone(self.c.execute('SELECT name_zh FROM games WHERE id=1').fetchone()[0])
 def test_budget_usage_survives_deleted_history(self):
  used=daily_usage(self.c,'2026-11-03');self.apply();self.assertEqual(daily_usage(self.c,'2026-11-03'),used)
 def test_existing_budget_and_failed_requests_survive(self):
  self.c.execute('CREATE TABLE collection_request_days(day TEXT PRIMARY KEY,baseline INTEGER,requests INTEGER)');self.c.execute("INSERT INTO collection_request_days VALUES('2026-11-03',100,17)");self.c.commit()
  self.apply();self.assertEqual(daily_usage(self.c,'2026-11-03'),117)
 def test_idempotence(self):
  self.apply();self.assertTrue(self.plan()['already_applied'])
 def test_failure_rolls_back_deletion_and_promotions(self):
  plan=self.plan();plan['name_fills'][0]['pcgw_id']=999;self.c.execute('BEGIN IMMEDIATE')
  with self.assertRaises(ValueError):apply_plan(self.c,plan)
  self.c.rollback();self.assertEqual(self.c.execute('SELECT COUNT(*) FROM extra_names').fetchone()[0],4)
  self.assertFalse(self.c.execute("SELECT 1 FROM xhh_names WHERE steam_appid='1'").fetchone())
 def test_file_workflow_keeps_complete_archive(self):
  with patch.object(module,'ROOT',self.root/'repo'):
   r=apply_file(self.db,self.rows,self.targets,'verified-digest','audit/results.json',self.root/'backups')
  with connection(r['archive']) as a:self.assertEqual(a.execute('SELECT COUNT(*) FROM extra_names').fetchone()[0],4)
  self.assertTrue(Path(r['backup']).is_file())
 def test_public_export_excludes_review_and_budget_state(self):
  self.apply();out=self.root/'release.db';export_database(self.db,out)
  with connection(out) as c:
   names={r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type='table'")}
   self.assertFalse(names&{'extra_name_decisions','collection_request_days'})

if __name__=='__main__':unittest.main()
