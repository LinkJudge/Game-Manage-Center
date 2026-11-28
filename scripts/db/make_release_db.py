#!/usr/bin/env python3
"""从开发全量库导出发布快照：保留原库，裁 raw，兼容 0.3/0.4 读取。"""
from __future__ import annotations
from contextlib import contextmanager
import argparse
import gzip
import io
import json
import os
import runpy
import sqlite3
import tempfile
from datetime import datetime
from pathlib import Path


@contextmanager
def connection(*args, **kwargs):
    conn = sqlite3.connect(*args, **kwargs)
    try:
        with conn:
            yield conn
    finally:
        conn.close()

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_SOURCE = ROOT / "scripts/pcgw/database/gmc-dev-full.db"
DEFAULT_OUT = ROOT / "src-tauri/resources/database.db"
REQUIRED = ("pcgw_id","name_en","name_zh","name_zh_hant","install_dir","steam_appid","gog_appid","save_paths","stores")
LEGACY = {"title":"name_en","wiki_page_id":"pcgw_id","install_folder":"install_dir",
          "steam_id":"steam_appid","gog_id":"gog_appid","platform":"stores","zh_CN":"name_zh","save_location":"save_paths"}
BUCKETS = ("win", "mac", "linux", "reg")


def validate_paths(conn: sqlite3.Connection) -> None:
    for page, raw in conn.execute('SELECT pcgw_id,save_paths FROM games'):
        try:
            data = json.loads(raw or '{}')
            if not isinstance(data, dict):
                raise ValueError('路径不是 JSON 对象')
            for bucket in BUCKETS:
                paths = data.get(bucket, [])
                kinds = data.get(bucket + '_kinds')
                if not isinstance(paths, list) or any(not isinstance(path, str) for path in paths):
                    raise ValueError(f'{bucket} 路径列表无效')
                if kinds is not None and (not isinstance(kinds, list) or len(kinds) != len(paths)
                                          or any(kind not in ('saves','config','reg') for kind in kinds)):
                    raise ValueError(f'{bucket} 路径与用途未对齐')
        except (ValueError, TypeError) as error:
            raise ValueError(f'Wiki 页面 {page} 的路径校验失败 ({error})') from error


def validate_active_sources(conn: sqlite3.Connection, *, check_raw: bool = True) -> None:
    tables = {name for name, in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    if check_raw and 'xhh_raw' in tables:
        columns = {row[1] for row in conn.execute('PRAGMA table_info(xhh_raw)')}
        if 'steam_appid' in columns:
            rows = conn.execute('SELECT steam_appid,payload FROM xhh_raw')
        elif 'pcgw_id' in columns:
            rows = conn.execute('''SELECT g.steam_appid,r.payload FROM xhh_raw r
                LEFT JOIN games g ON g.pcgw_id=r.pcgw_id''')
        else:
            raise ValueError('小黑盒原文表缺少 Steam 或 Wiki 编号')
        for appid, packed in rows:
            try:
                if not str(appid).isdigit() or int(appid) <= 0:
                    raise ValueError('无法确定对应的 Steam 商品编号')
                with gzip.GzipFile(fileobj=io.BytesIO(packed)) as archive:
                    raw = archive.read(20 * 1024 * 1024 + 1)
                if len(raw) > 20 * 1024 * 1024:
                    raise ValueError('原文过大')
                data = json.loads(raw)
                if not isinstance(data, dict):
                    raise ValueError('原文不是对象')
                if any(data.get(key) is not None and str(data[key]) != str(appid) for key in ('steam_appid','appid','app_id')):
                    raise ValueError('响应商品编号不同')
            except (ValueError, TypeError, OSError, EOFError) as error:
                raise ValueError(f'小黑盒 AppID {appid} 的有效原文校验失败 ({error})') from error
    if 'xhh_names' in tables:
        row = conn.execute('''SELECT g.pcgw_id FROM games g JOIN xhh_names n ON n.steam_appid=CAST(g.steam_appid AS TEXT)
            WHERE n.status='review_identity' AND n.name IS NOT NULL AND trim(n.name)=trim(g.name_zh) LIMIT 1''').fetchone()
        if row:
            raise ValueError(f'Wiki 页面 {row[0]} 仍在使用待确认的小黑盒名称')

def excluded_game_pages(conn: sqlite3.Connection) -> str:
    tables = {name for name, in conn.execute("SELECT name FROM sqlite_schema WHERE type='table'")}
    filters = [
        f"SELECT pcgw_id FROM {table}"
        for table in ("wiki_software_pages", "catalog_scope_exclusions")
        if table in tables
    ]
    return " UNION ".join(filters) or "SELECT NULL WHERE 0"


def validate(conn: sqlite3.Connection, legacy: bool = False, exclude_software: bool = False) -> dict:
    if conn.execute("PRAGMA quick_check(1)").fetchone()[0] != "ok":
        raise ValueError("SQLite 完整性检查失败")
    conn.execute("SELECT " + ",".join(REQUIRED) + " FROM games LIMIT 1").fetchall()
    subset = f" WHERE pcgw_id NOT IN ({excluded_game_pages(conn)})" if exclude_software else ""
    count, zh, hant = conn.execute("""SELECT count(*),count(NULLIF(trim(name_zh),'')),
        count(NULLIF(trim(name_zh_hant),'')) FROM games"""+subset).fetchone()
    if not count:
        raise ValueError("拒绝导出空数据库")
    validate_paths(conn)
    if legacy:
        conn.execute("SELECT " + ",".join(LEGACY) + " FROM games LIMIT 1").fetchall()
    return {"games":count, "zh":zh, "hant":hant}

def backup_file(source: Path, destination: Path) -> None:
    with connection(source.as_uri()+"?mode=ro", uri=True) as src, connection(destination) as dst:
        src.backup(dst)

def export_database(source: Path, out: Path, backup_dir: Path | None = None) -> dict:
    source, out = source.resolve(), out.resolve()
    if source == out:
        raise ValueError("源库与输出库不能相同")
    if not source.is_file():
        raise ValueError("开发全量库不存在，请先准备开发库或下载发布库用于构建")
    out.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=out.name+".", suffix=".tmp", dir=out.parent)
    os.close(fd)
    tmp = Path(temporary)
    try:
        # 保留写锁直到 SQLite backup 完成；有采集写入者时直接报错。
        with connection(source, timeout=0) as guard:
            guard.execute("BEGIN IMMEDIATE")
            with connection(source.as_uri()+"?mode=ro",uri=True) as src, connection(tmp) as dst:
                expected = validate(src, exclude_software=True)
                src.backup(dst)
            guard.rollback()
        with connection(tmp) as conn:
            # Classify the frozen snapshot before dropping raw, not the live
            # collector database. Old clients ignore this additional table.
            classifier = runpy.run_path(str(Path(__file__).with_name("classify_products.py")))
            facts, quality = classifier["collect_facts"](conn)
            if quality['issues'].get('invalid_raw'):
                ids = ', '.join(row['steam_appid'] for row in quality['pending'] if row['reason'] != 'missing_type')
                raise ValueError(f'Steam 有效原文校验失败 ({ids})')
            validate_active_sources(conn, check_raw=not classifier["raw_is_archived"](conn))
            classifier["write_table"](conn, facts)
            excluded = excluded_game_pages(conn)
            conn.execute(f"DELETE FROM games WHERE pcgw_id IN ({excluded})")
            if conn.execute("SELECT 1 FROM sqlite_master WHERE name='pcgw_path_revisions'").fetchone():
                conn.execute(f"DELETE FROM pcgw_path_revisions WHERE pcgw_id IN ({excluded})")
            conn.execute("DROP TABLE IF EXISTS catalog_scope_exclusions")
            for field in ('name_en','name_zh','name_zh_hant'):
                conn.execute(f'DROP TRIGGER IF EXISTS web_evidence_{field}')
            conn.execute('DROP VIEW IF EXISTS preferred_web_titles')
            conn.execute('DROP TABLE IF EXISTS web_display_titles')
            conn.execute('DROP TABLE IF EXISTS catalog_original_titles')
            for operation in ('insert','update'):
                conn.execute(f'DROP TRIGGER IF EXISTS verified_steam_id_{operation}')
            conn.execute('DROP TABLE IF EXISTS steam_identity_corrections')
            for table in ("steam_raw","xhh_raw","xhh_extra_raw","xhh_name_history","xhh_raw_history","xhh_platform_names","xhh_api_observations","collection_request_days","extra_name_decisions","games_name_backup"):
                conn.execute(f"DROP TABLE IF EXISTS {table}")
            cols = {r[1].lower() for r in conn.execute("PRAGMA table_xinfo(games)")}
            for alias, origin in LEGACY.items():
                if alias.lower() not in cols:
                    conn.execute(f'ALTER TABLE games ADD COLUMN "{alias}" GENERATED ALWAYS AS ("{origin}") VIRTUAL')
            conn.commit()
            conn.execute("PRAGMA journal_mode=DELETE")
            conn.execute("VACUUM")
            actual = validate(conn, legacy=True)
            if actual != expected:
                raise ValueError("导出前后游戏或名称数量变化，未替换输出")
        if out.exists():
            backup_dir = backup_dir or ROOT.parent/".workbuddy-backup/release-db"
            backup_dir.mkdir(parents=True,exist_ok=True)
            backup_file(out, backup_dir/(out.name+"."+datetime.now().strftime("%Y%m%d-%H%M%S-%f")+".bak"))
        os.replace(tmp,out)
        return {**actual,"output":str(out),"bytes":out.stat().st_size,"legacy_compatibility":"0.3/0.4"}
    finally:
        tmp.unlink(missing_ok=True)

def main() -> int:
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source",type=Path,default=DEFAULT_SOURCE)
    parser.add_argument("--out",type=Path,default=DEFAULT_OUT)
    parser.add_argument("--check",action="store_true",help="只读验证输出，不导出、不联网")
    args=parser.parse_args()
    try:
        if args.check:
            with connection(args.out.resolve().as_uri()+"?mode=ro",uri=True) as conn:
                result=validate(conn,legacy=True)
        else:
            result=export_database(args.source,args.out)
        print(json.dumps(result,ensure_ascii=False,indent=2))
        return 0
    except (OSError,ValueError,sqlite3.Error) as error:
        print(f"导出失败：{error}")
        return 1
if __name__=="__main__":
    raise SystemExit(main())
