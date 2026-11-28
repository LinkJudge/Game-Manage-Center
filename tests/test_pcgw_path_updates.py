"""PCGW delta regression: fill missing paths without erasing existing routes."""
import importlib.util,json,sqlite3,subprocess,sys,tempfile,unittest
from contextlib import closing
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
SCRIPT=ROOT/'scripts/db/apply_pcgw_delta.py'
SPEC=importlib.util.spec_from_file_location('pcgw_delta_paths',SCRIPT);M=importlib.util.module_from_spec(SPEC);SPEC.loader.exec_module(M)
EMPTY=json.dumps({k:[] for k in ['win','reg','mac','linux','win_kinds','reg_kinds','mac_kinds','linux_kinds']})
def paths(value):
 data=json.loads(EMPTY);data.update(win=[value],win_kinds=['saves']);return json.dumps(data)

class PathUpdateTests(unittest.TestCase):
 def test_structured_empty_arrays_are_empty(self):self.assertTrue(M.is_empty('save_paths',EMPTY))
 def test_invalid_paths_cannot_replace_valid_paths(self):self.assertTrue(M.is_empty('save_paths','{"win":"not an array"}'))
 def test_real_paths_are_not_empty(self):self.assertFalse(M.is_empty('save_paths',paths('C:/Saves')))
 def run_plan(self,old,new,*options,apply=False,revision=None,previous_revision=None,unresolved='[]'):
  with tempfile.TemporaryDirectory() as directory:
   folder=Path(directory);source=folder/'upstream.db';target=folder/'target.db'
   c=sqlite3.connect(source)
   c.execute('CREATE TABLE games(title TEXT,wiki_page_id INTEGER,install_folder TEXT,steam_id INTEGER,gog_id INTEGER,save_location TEXT,platform TEXT)')
   c.execute('INSERT INTO games VALUES(?,?,?,?,?,?,?)',('PCGW title',208385,'changed folder',4115450,None,new,'["Steam"]'));c.commit();c.close()
   if revision is not None:
    with closing(sqlite3.connect(source)) as c, c:
     c.execute('ALTER TABLE games ADD COLUMN wiki_revision INTEGER')
     c.execute('ALTER TABLE games ADD COLUMN unresolved_buckets TEXT')
     c.execute('UPDATE games SET wiki_revision=?, unresolved_buckets=?',(revision,unresolved))
   c=sqlite3.connect(target)
   c.execute('CREATE TABLE games(pcgw_id INTEGER PRIMARY KEY,name_en TEXT,name_zh TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT)')
   c.execute('INSERT INTO games VALUES(?,?,?,?,?,?,?,?)',(208385,'Original','影之刃零','Original folder',4115450,None,old,'["Steam"]'));c.commit();c.close()
   if previous_revision is not None:
    with closing(sqlite3.connect(target)) as c, c:
     c.execute('CREATE TABLE pcgw_path_revisions(pcgw_id INTEGER PRIMARY KEY,revid INTEGER,unresolved_buckets TEXT)')
     c.execute('INSERT INTO pcgw_path_revisions VALUES(?,?,?)',(208385,previous_revision,'[]'))
   args=[sys.executable,"-X","utf8",str(SCRIPT),'--source',str(source),'--target',str(target),'--backup-dir',str(folder/'backups'),*options]
   if not apply:args.append('--dry-run')
   p=subprocess.run(args,capture_output=True,text=True,encoding='utf-8')
   self.assertEqual(p.returncode,0,p.stderr)
   if apply:
    c=sqlite3.connect(target);row=c.execute('SELECT name_en,name_zh,install_dir,save_paths FROM games').fetchone();c.close()
    return row
   return p.stdout
 def test_default_plan_includes_newly_available_paths(self):
  output=self.run_plan(EMPTY,paths('C:/Saves'))
  self.assertRegex(output,r'save_paths\s+变化 1')
  self.assertRegex(output,r'install_dir\s+变化 0')
 def test_default_plan_keeps_existing_paths(self):
  self.assertRegex(self.run_plan(paths('old'),paths('new')),r'save_paths\s+变化 0')
 def test_opt_in_does_not_erase_with_structured_empty_paths(self):
  self.assertRegex(self.run_plan(paths('old'),EMPTY,'--update-save-paths'),r'save_paths\s+变化 0')
 def test_opt_in_allows_nonempty_path_revision(self):
  self.assertRegex(self.run_plan(paths('old'),paths('new'),'--update-save-paths'),r'save_paths\s+变化 1')
 def test_apply_fills_path_without_touching_names_or_folder(self):
  self.assertEqual(self.run_plan(EMPTY,paths('C:/Saves'),apply=True),('Original','影之刃零','Original folder',paths('C:/Saves')))
 def test_apply_empty_revision_preserves_existing_paths(self):
  self.assertEqual(self.run_plan(paths('old'),EMPTY,'--update-save-paths',apply=True)[3],paths('old'))

 def test_revision_adopts_changed_paths_without_opt_in(self):
  self.assertEqual(json.loads(self.run_plan(paths('old'),paths('new'),apply=True,revision=20)[3]),json.loads(paths('new')))

 def test_revision_applies_confirmed_empty_paths(self):
  self.assertEqual(json.loads(self.run_plan(paths('old'),EMPTY,apply=True,revision=20)[3]),json.loads(EMPTY))

 def test_stale_source_cannot_override_current_paths(self):
  self.assertEqual(self.run_plan(paths('keep'),paths('stale'),'--paths-only',apply=True,revision=10,previous_revision=20)[3],paths('keep'))

 def test_unresolved_windows_text_keeps_prior_windows_and_applies_linux(self):
  new=json.loads(EMPTY);new.update(linux=['/games/save'],linux_kinds=['saves'])
  actual=json.loads(self.run_plan(paths('keep'),json.dumps(new),'--paths-only',apply=True,revision=20,unresolved='["win"]')[3])
  self.assertEqual(actual['win'],['keep'])
  self.assertEqual(actual['linux'],['/games/save'])

if __name__=='__main__':unittest.main()
