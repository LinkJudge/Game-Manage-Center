"""Derive product types without deleting source names or compressed responses."""
from __future__ import annotations
import argparse
from contextlib import closing
from collections import Counter
from datetime import datetime, timezone
import gzip
import hashlib
import io
import json
from pathlib import Path
import sqlite3

ROOT = Path(__file__).resolve().parents[2]
GAME_TYPES = {"game", "demo", "mod"}
SCHEMA = """CREATE TABLE IF NOT EXISTS steam_products(
 steam_appid TEXT PRIMARY KEY, product_type TEXT NOT NULL, source TEXT NOT NULL,
 observed_at TEXT NOT NULL, evidence_sha256 TEXT NOT NULL, parent_steam_appid TEXT
)"""

def normalized_type(value):
    value = str(value or "").strip().lower()
    return {"software": "application", "soundtrack": "music"}.get(value, value)

def utc_stamp(value):
    try:
        dt = datetime.fromisoformat(str(value).replace("Z", "+00:00"))
        if dt.tzinfo is None: dt = dt.replace(tzinfo=timezone.utc)
        return dt.astimezone(timezone.utc).isoformat(timespec="seconds")
    except (ValueError, TypeError): return "1970-01-01T00:00:00+00:00"

def raw_fact(appid, payload, observed_at):
    if not str(appid).isdigit() or int(appid) <= 0: raise ValueError("invalid appid")
    # Bound decompression; malformed/oversized raw remains untouched for review.
    with gzip.GzipFile(fileobj=io.BytesIO(payload)) as archive:
        data = archive.read(20 * 1024 * 1024 + 1)
    if len(data) > 20 * 1024 * 1024: raise ValueError("oversized raw")
    value = json.loads(data)
    if not isinstance(value, dict): return None
    if isinstance(value.get(str(appid)), dict): value = value[str(appid)].get("data", {})
    elif isinstance(value.get("data"), dict): value = value["data"]
    if not isinstance(value, dict): return None
    if value.get("steam_appid") is not None and str(value["steam_appid"]) != str(appid): raise ValueError("raw identity mismatch")
    kind = normalized_type(value.get("type"))
    if not kind: return None
    if value.get("steam_appid") is None: raise ValueError("missing raw identity")
    parent = value.get("fullgame")
    parent = str(parent["appid"]) if isinstance(parent, dict) and parent.get("appid") else None
    return (str(appid), kind, "steam_raw", utc_stamp(observed_at), hashlib.sha256(payload).hexdigest(), parent)

def raw_is_archived(conn):
    if not conn.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='catalog_meta'").fetchone():
        return False
    return conn.execute("SELECT 1 FROM catalog_meta WHERE key='raw_usage' AND value='archive_only'").fetchone() is not None


def collect_facts(conn, overrides=None):
    tables = {r[0] for r in conn.execute("SELECT name FROM sqlite_master WHERE type='table'")}
    facts = {}; issues = Counter(); pending = []; inspected = 0
    def accept(fact):
        previous = facts.get(fact[0])
        if previous and previous[2] == "manual_review" and fact[2] != "manual_review":
            return
        if previous is None or fact[3] >= previous[3]: facts[fact[0]] = fact
    archived = raw_is_archived(conn)
    if archived:
        # The migration verifies coverage before recording this policy. A missing
        # classification table is an error; old responses must not silently rebuild it.
        for fact in conn.execute("""SELECT steam_appid,product_type,source,observed_at,evidence_sha256,
                parent_steam_appid FROM steam_products"""):
            accept(tuple(fact))
    if "extra_name_decisions" in tables:
        for appid, kind, stamp, digest in conn.execute("SELECT steam_appid,product_type,checked_at,evidence_sha256 FROM extra_name_decisions"):
            accept((str(appid), normalized_type(kind), "extra_name_decisions", utc_stamp(stamp), digest, None))
    if "steam_raw" in tables and not archived:
        columns = {r[1] for r in conn.execute("PRAGMA table_info(steam_raw)")}
        stamp_column = "fetched_at" if "fetched_at" in columns else "'1970-01-01T00:00:00Z'"
        # Short reads avoid holding a single long read lock over live collection.
        after = ""
        while True:
            rows = conn.execute(f"SELECT steam_appid,payload,{stamp_column} FROM steam_raw WHERE steam_appid>? ORDER BY steam_appid LIMIT 256", (after,)).fetchall()
            if not rows: break
            for appid, payload, stamp in rows:
                inspected += 1
                try:
                    fact = raw_fact(appid, payload, stamp)
                    if fact: accept(fact)
                    else:
                        issues["missing_type"] += 1
                        pending.append({"steam_appid": str(appid), "reason": "missing_type", "evidence_sha256": hashlib.sha256(payload).hexdigest()})
                except (ValueError, OSError, EOFError, TypeError) as error:
                    issues["invalid_raw"] += 1
                    pending.append({"steam_appid": str(appid), "reason": type(error).__name__, "evidence_sha256": hashlib.sha256(payload).hexdigest()})
            after = rows[-1][0]
    if overrides is None:
        overrides = json.loads((Path(__file__).with_name("product_type_overrides.json")).read_text(encoding="utf-8"))
    for appid, item in overrides.items():
        encoded = json.dumps(item, sort_keys=True).encode()
        facts[str(appid)] = (str(appid), normalized_type(item["product_type"]), item["source"], utc_stamp(item["observed_at"]), hashlib.sha256(encoded).hexdigest(), None)
    return facts, {"raw_inspected": inspected, "types": dict(Counter(f[1] for f in facts.values())), "issues": dict(issues), "pending": pending}

def write_table(conn, facts):
    conn.execute(SCHEMA)
    conn.executemany("""INSERT INTO steam_products VALUES(?,?,?,?,?,?)
      ON CONFLICT(steam_appid) DO UPDATE SET product_type=excluded.product_type,
      source=excluded.source,observed_at=excluded.observed_at,
      evidence_sha256=excluded.evidence_sha256,parent_steam_appid=excluded.parent_steam_appid
      WHERE excluded.source='manual_review' OR
            (steam_products.source<>'manual_review' AND excluded.observed_at>=steam_products.observed_at)""", facts.values())

def write_index(path, facts):
    path = Path(path); path.parent.mkdir(parents=True, exist_ok=True)
    value = {"schema_version": 1, "generated_at": datetime.now(timezone.utc).isoformat(timespec="seconds"), "types": {key: facts[key][1] for key in sorted(facts, key=lambda x:int(x))}}
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(json.dumps(value, separators=(",", ":")) + "\n", encoding="utf-8")
    temporary.replace(path)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db", type=Path, default=ROOT / "scripts/pcgw/database/gmc-dev-full.db")
    parser.add_argument("--index", type=Path)
    parser.add_argument("--apply", action="store_true", help="只新增/更新类型表，不修改来源数据")
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    with closing(sqlite3.connect(args.db.resolve().as_uri()+"?mode=ro", uri=True, timeout=5)) as conn:
        facts, report = collect_facts(conn)
    if args.apply:
        with closing(sqlite3.connect(args.db, timeout=5)) as conn, conn: write_table(conn, facts)
    if args.index: write_index(args.index, facts)
    report["classified"] = len(facts); report["managed_game_types"] = sorted(GAME_TYPES)
    report["legacy_type_review"] = {"advertising": "可能是已下架游戏；保留已有游戏身份，未确认安装项不能据此当作游戏"}
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({k:v for k,v in report.items() if k!='pending'}, ensure_ascii=False))

if __name__ == "__main__": main()
