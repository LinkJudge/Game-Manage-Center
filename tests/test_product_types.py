import gzip,json,sqlite3,sys,tempfile,unittest
from contextlib import closing
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'scripts/db'))
from classify_products import collect_facts,write_table,raw_fact

class ProductTypesTests(unittest.TestCase):
    def test_types_and_parent_links_are_separate_from_preserved_raw(self):
        c=sqlite3.connect(':memory:');c.execute('CREATE TABLE steam_raw(steam_appid TEXT PRIMARY KEY,payload BLOB,fetched_at TEXT)')
        for appid,kind in [('1','game'),('2','application'),('3','dlc'),('4','music')]:
            value={'steam_appid':int(appid),'type':kind}
            if kind=='dlc':value['fullgame']={'appid':'1'}
            c.execute('INSERT INTO steam_raw VALUES(?,?,?)',(appid,gzip.compress(json.dumps(value).encode()),'2026-11-05T01:00:00Z'))
        before=c.execute('SELECT * FROM steam_raw ORDER BY steam_appid').fetchall()
        facts,report=collect_facts(c,{});write_table(c,facts)
        self.assertEqual(report['types'],{'game':1,'application':1,'dlc':1,'music':1})
        self.assertEqual(c.execute('SELECT parent_steam_appid FROM steam_products WHERE steam_appid=\'3\'').fetchone()[0],'1')
        self.assertEqual(before,c.execute('SELECT * FROM steam_raw ORDER BY steam_appid').fetchall())
        write_table(c,facts);self.assertEqual(c.execute('SELECT count(*) FROM steam_products').fetchone()[0],4)

    def test_untyped_or_wrong_identity_is_not_assumed_to_be_game(self):
        self.assertIsNone(raw_fact('1',gzip.compress(b'{"name":"Unknown"}'),'2026-11-05'))
        with self.assertRaises(ValueError):raw_fact('1',gzip.compress(b'{"steam_appid":2,"type":"game"}'),'2026-11-05')

    def test_release_snapshot_keeps_classification_after_raw_is_removed(self):
        from make_release_db import export_database
        with tempfile.TemporaryDirectory() as temp:
            source=Path(temp)/'source.db';out=Path(temp)/'release.db'
            c=sqlite3.connect(source)
            c.executescript("CREATE TABLE games(pcgw_id INTEGER,name_en TEXT,name_zh TEXT,name_zh_hant TEXT,install_dir TEXT,steam_appid INTEGER,gog_appid INTEGER,save_paths TEXT,stores TEXT);INSERT INTO games VALUES(1,'Game',NULL,NULL,'Game',NULL,NULL,'{}','[]');CREATE TABLE steam_raw(steam_appid TEXT PRIMARY KEY,payload BLOB,fetched_at TEXT);")
            payload=gzip.compress(b'{"steam_appid":431960,"type":"application"}')
            c.execute('INSERT INTO steam_raw VALUES(?,?,?)',('431960',payload,'2026-11-05T12:00:00Z'));c.commit();c.close()
            export_database(source,out)
            with closing(sqlite3.connect(out)) as c:
                self.assertEqual(c.execute("SELECT product_type FROM steam_products WHERE steam_appid='431960'").fetchone()[0],'application')
                self.assertIsNone(c.execute("SELECT name FROM sqlite_master WHERE name='steam_raw'").fetchone())
            with closing(sqlite3.connect(source)) as c:self.assertEqual(c.execute('SELECT payload FROM steam_raw').fetchone()[0],payload)

    def test_archived_responses_do_not_supply_product_types(self):
        from make_release_db import validate_active_sources
        with closing(sqlite3.connect(':memory:')) as db:
            db.executescript("""CREATE TABLE catalog_meta(key,value);
                INSERT INTO catalog_meta VALUES('raw_usage','archive_only');
                CREATE TABLE steam_products(steam_appid,product_type,source,observed_at,evidence_sha256,parent_steam_appid);
                INSERT INTO steam_products VALUES('100','game','official','2026-11-01','proof',NULL);
                CREATE TABLE steam_raw(steam_appid,payload,fetched_at);
                CREATE TABLE xhh_raw(steam_appid,payload);
                INSERT INTO steam_raw VALUES('100',x'00','2026-11-02');
                INSERT INTO xhh_raw VALUES('100',x'00');""")
            def deny_raw(op, table, field, schema, caller):
                if op==sqlite3.SQLITE_READ and table in ('steam_raw','xhh_raw') and field=='payload':
                    return sqlite3.SQLITE_DENY
                return sqlite3.SQLITE_OK
            db.set_authorizer(deny_raw)
            facts, report=collect_facts(db,{})
            self.assertEqual(facts['100'][1],'game')
            self.assertEqual(report['raw_inspected'],0)
            validate_active_sources(db,check_raw=False)

if __name__=='__main__':unittest.main()
