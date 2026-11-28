"""离线迁移小黑盒来源为 Steam AppID 主键；旧记录完整保留在历史表。

默认只读预览；--apply 在独占写事务中迁移，先导出并校验完整备份。
不联网、不修改 games，不允许修改内置资源库或用户运行库。
"""
from __future__ import annotations
import argparse
from collections import defaultdict
from contextlib import contextmanager
from datetime import datetime, timezone, timedelta
import hashlib
import json
import os
from pathlib import Path
import sqlite3
from make_release_db import connection

ROOT = Path(__file__).resolve().parents[2]

def validate_target(path):
    path = Path(path).resolve()
    forbidden = {(ROOT/'src-tauri/resources/database.db').resolve()}
    if os.environ.get('APPDATA'):
        forbidden.add((Path(os.environ['APPDATA'])/'com.gamemanagecenter.app/database.db').resolve())
    if path in forbidden or not path.is_file():
        raise ValueError('只允许迁移现有开发库，不允许修改内置资源或用户运行库')
    with connection(path.as_uri()+'?mode=ro',uri=True) as conn:
        conn.execute('SELECT pcgw_id,name_en,name_zh,steam_appid FROM games LIMIT 0')
    return path

@contextmanager
def single_collector(lock_path=None):
    """与本地采集器使用同一内核锁，不依赖未公开的采集程序。"""
    path = lock_path or ROOT.parent/'.workbuddy/xhh-collection.lock'
    path.parent.mkdir(parents=True,exist_ok=True)
    with path.open('a+b') as handle:
        if handle.tell()==0:
            handle.write(b'0');handle.flush()
        handle.seek(0)
        try:
            if os.name=='nt':
                import msvcrt
                msvcrt.locking(handle.fileno(),msvcrt.LK_NBLCK,1)
            else:
                import fcntl
                fcntl.flock(handle.fileno(),fcntl.LOCK_EX|fcntl.LOCK_NB)
        except OSError as error:
            raise RuntimeError('仍有采集器运行；先正常停止再迁移') from error
        try:
            yield
        finally:
            handle.seek(0)
            if os.name=='nt':
                msvcrt.locking(handle.fileno(),msvcrt.LK_UNLCK,1)
            else:
                fcntl.flock(handle.fileno(),fcntl.LOCK_UN)

NAME_SCHEMA = """CREATE TABLE xhh_names (
 steam_appid TEXT NOT NULL PRIMARY KEY,
 source TEXT NOT NULL DEFAULT 'xiaoheihe' CHECK(source='xiaoheihe'),
 name TEXT, status TEXT NOT NULL, checked_at TEXT NOT NULL,
 name_en TEXT, name_ja TEXT
)"""
RAW_SCHEMA = """CREATE TABLE xhh_raw (
 steam_appid TEXT NOT NULL PRIMARY KEY, payload BLOB NOT NULL, fetched_at TEXT NOT NULL
)"""

def tables(conn):
    return {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}

def digest_rows(rows):
    h = hashlib.sha256()
    for row in rows:
        for value in row:
            raw = value if isinstance(value, bytes) else json.dumps(value, ensure_ascii=False).encode('utf-8')
            h.update(len(raw).to_bytes(8, 'big')); h.update(raw)
    return h.hexdigest()

def table_digest(conn, table):
    # Names are internal constants, never user-supplied SQL identifiers.
    return digest_rows(conn.execute(f'SELECT * FROM {table} ORDER BY 1,2'))

def rank(row, time_key):
    dt = datetime.fromisoformat(row[time_key])
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone(timedelta(hours=8)))
    return dt.timestamp(), -int(row['pcgw_id'])

def read_plan(conn):
    present = tables(conn)
    if 'name_sources' not in present:
        if 'xhh_names' not in present:
            raise ValueError('没有可迁移的小黑盒名称表')
        for table in ('xhh_names', 'xhh_raw'):
            cols = list(conn.execute(f'PRAGMA table_info({table})'))
            if [r[1] for r in cols if r[5]] != ['steam_appid']:
                raise ValueError(f'{table} 主键不符合预期')
        return {'already_migrated': True}, None, None
    if {'xhh_names', 'xhh_name_history', 'xhh_raw_history'} & present:
        raise ValueError('发现混合迁移状态；未覆盖现有表')
    columns = [r[1] for r in conn.execute('PRAGMA table_info(name_sources)')]
    required = ['pcgw_id','source','name','status','checked_at','name_en','name_ja']
    if set(columns) != set(required):
        raise ValueError('旧名称字段不符合预期；先核对结构，未丢弃额外列')
    game_ids = dict(conn.execute('SELECT pcgw_id,steam_appid FROM games'))
    def collect(table):
        groups = defaultdict(list)
        cols = [r[1] for r in conn.execute(f'PRAGMA table_info({table})')]
        for values in conn.execute(f'SELECT * FROM {table}'):
            row = dict(zip(cols, values))
            value = str(game_ids.get(row['pcgw_id']) or '')
            if not value.isascii() or not value.isdigit() or int(value) <= 0:
                raise ValueError(f"{table}: PCGW {row['pcgw_id']} 无有效 AppID，未迁移")
            if table == 'name_sources' and row['source'] != 'xiaoheihe':
                raise ValueError('旧表存在其他来源，不能改作小黑盒表')
            groups[str(int(value))].append(row)
        return groups
    names = collect('name_sources')
    raws = collect('xhh_raw') if 'xhh_raw' in present else {}
    conflicts = []
    for appid, rows in names.items():
        if len({(r['name'],r['status'],r['name_en'],r['name_ja']) for r in rows}) > 1:
            conflicts.append({'steam_appid':appid,'records':rows,
                              'selected_pcgw_id':max(rows,key=lambda r:rank(r,'checked_at'))['pcgw_id']})
    report = {'already_migrated':False,'old_names':sum(map(len,names.values())),
              'names_by_appid':len(names),'old_raw':sum(map(len,raws.values())),
              'raw_by_appid':len(raws),'conflicting_appids':len(conflicts),'conflicts':conflicts,
              'selection':'最新本地保存时间；同时间取较小 PCGW ID。仅生成来源当前值，不修改 games。',
              'mapping':'历史 AppID 来自迁移时 games 映射，不冒充历史请求日志。'}
    return report, names, raws

def migrate_connection(conn):
    if not conn.in_transaction:
        raise ValueError('迁移必须在调用方的独占写事务中运行')
    report, names, raws = read_plan(conn)
    if report['already_migrated']:
        return report
    before = {t:table_digest(conn,t) for t in ('games','name_sources')}
    if 'xhh_raw' in tables(conn):
        before['xhh_raw'] = table_digest(conn,'xhh_raw')
    conn.execute('ALTER TABLE name_sources RENAME TO xhh_name_history')
    conn.execute('ALTER TABLE xhh_name_history ADD COLUMN steam_appid TEXT')
    conn.executemany('UPDATE xhh_name_history SET steam_appid=? WHERE pcgw_id=? AND source=?',
                     [(a,r['pcgw_id'],r['source']) for a,rs in names.items() for r in rs])
    conn.execute('CREATE INDEX idx_xhh_name_history_appid ON xhh_name_history(steam_appid,checked_at)')
    conn.execute(NAME_SCHEMA)
    for appid, rows in names.items():
        r = max(rows,key=lambda r:rank(r,'checked_at'))
        conn.execute('INSERT INTO xhh_names VALUES(?,?,?,?,?,?,?)',
                     (appid,r['source'],r['name'],r['status'],r['checked_at'],r['name_en'],r['name_ja']))
    conn.execute('CREATE INDEX idx_xhh_names_status ON xhh_names(status)')
    conn.execute('CREATE INDEX idx_xhh_names_name ON xhh_names(name)')
    if 'xhh_raw' in tables(conn):
        conn.execute('ALTER TABLE xhh_raw RENAME TO xhh_raw_history')
        conn.execute('ALTER TABLE xhh_raw_history ADD COLUMN steam_appid TEXT')
        conn.executemany('UPDATE xhh_raw_history SET steam_appid=? WHERE pcgw_id=?',
                         [(a,r['pcgw_id']) for a,rs in raws.items() for r in rs])
        conn.execute('CREATE INDEX idx_xhh_raw_history_appid ON xhh_raw_history(steam_appid)')
    conn.execute(RAW_SCHEMA)
    for appid, rows in raws.items():
        r = max(rows,key=lambda r:rank(r,'fetched_at'))
        conn.execute('INSERT INTO xhh_raw VALUES(?,?,?)',(appid,r['payload'],r['fetched_at']))
    # Preserve both the values and original column order in the historical projection.
    original_cols = [r[1] for r in conn.execute('PRAGMA table_info(xhh_name_history)')][:-1]
    history_cols = ','.join(original_cols)
    if digest_rows(conn.execute(f'SELECT {history_cols} FROM xhh_name_history ORDER BY 1,2')) != before['name_sources']:
        raise ValueError('名称历史校验失败')
    if 'xhh_raw' in before and digest_rows(conn.execute('SELECT pcgw_id,payload,fetched_at FROM xhh_raw_history ORDER BY 1,2')) != before['xhh_raw']:
        raise ValueError('raw 历史校验失败')
    if table_digest(conn,'games') != before['games']:
        raise ValueError('games 意外变化')
    report['games_unchanged'] = True
    report['history_verified'] = True
    return report

def migrate_file(path, backup_dir):
    path = validate_target(Path(path))
    backup_dir = Path(backup_dir); backup_dir.mkdir(parents=True,exist_ok=True)
    with single_collector(), single_collector(ROOT.parent/'.workbuddy/steam-name-collection.lock'):
        with connection(path,timeout=0) as guard:
            guard.execute('BEGIN IMMEDIATE')
            try:
                report, _, _ = read_plan(guard)
                if report['already_migrated']:
                    return report
                backup = backup_dir / ('gmc-dev-full-before-xhh-'+datetime.now().strftime('%Y%m%d-%H%M%S-%f')+'.db')
                with connection(path.as_uri()+'?mode=ro',uri=True) as src, connection(backup) as dst:
                    src.backup(dst)
                    if dst.execute('PRAGMA quick_check').fetchone()[0] != 'ok':
                        raise ValueError('备份校验失败')
                    for table in tables(src):
                        if table_digest(src,table) != table_digest(dst,table):
                            raise ValueError('备份内容校验失败: '+table)
                report = migrate_connection(guard)
                if guard.execute('PRAGMA quick_check').fetchone()[0] != 'ok':
                    raise ValueError('迁移库校验失败')
                report['backup'] = str(backup)
                report['backup_sha256'] = hashlib.sha256(backup.read_bytes()).hexdigest()
                guard.commit()
                return report
            except BaseException:
                guard.rollback(); raise

def main():
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--db',type=Path,default=ROOT/'scripts/pcgw/database/gmc-dev-full.db')
    ap.add_argument('--apply',action='store_true')
    ap.add_argument('--backup-dir',type=Path,default=ROOT.parent/'.workbuddy-backup/xhh-appid-20261104')
    ap.add_argument('--report',type=Path)
    args=ap.parse_args()
    if args.apply:
        result=migrate_file(args.db,args.backup_dir)
    else:
        with connection(validate_target(args.db).as_uri()+'?mode=ro',uri=True) as conn:
            result,_,_=read_plan(conn)
    if args.report:
        args.report.parent.mkdir(parents=True,exist_ok=True)
        args.report.write_text(json.dumps(result,ensure_ascii=False,indent=2),encoding='utf-8')
    print(json.dumps({k:v for k,v in result.items() if k!='conflicts'},ensure_ascii=False,indent=2))

if __name__=='__main__': main()
