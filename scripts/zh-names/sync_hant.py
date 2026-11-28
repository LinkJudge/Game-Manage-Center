"""同步开发库的繁体名称。默认只统计，--apply 才更新。"""

from __future__ import annotations

import argparse
import sqlite3
import sys
import time
from pathlib import Path

DB = Path(__file__).resolve().parents[2] / "scripts" / "pcgw" / "database" / "gmc-dev-full.db"


def is_real_hant(text: str) -> bool:
    """能转成不同的繁体 = 原文含简体，不算真繁体。"""
    from zhconv import convert
    return bool(text.strip()) and convert(text, "zh-tw") == text


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--apply", action="store_true", help="真正写库（默认只统计）")
    args = ap.parse_args()

    started = time.time()
    conn = sqlite3.connect(f"file:{DB.as_posix()}?mode=rw", uri=True, timeout=30)
    conn.execute("PRAGMA busy_timeout=30000")
    if conn.execute("SELECT 1 FROM sqlite_master WHERE name='preferred_web_titles'").fetchone():
        with conn:
            rows = conn.execute("""SELECT p.title,g.pcgw_id FROM games g JOIN preferred_web_titles p USING(pcgw_id)
                WHERE p.locale='tchinese' AND g.name_zh_hant IS NOT p.title""").fetchall()
            if args.apply:
                conn.executemany('UPDATE games SET name_zh_hant=? WHERE pcgw_id=?', rows)
        conn.close()
        print(f'按已核实网页同步繁中名称，差异 {len(rows)} 项。')
        return 0

    raw = {
        str(appid): (name or "").strip()
        for appid, name in conn.execute(
            "SELECT steam_appid, name_zh_hant FROM steam_names"
        )
    }
    games = conn.execute(
        "SELECT id, steam_appid, name_zh_hant FROM games WHERE steam_appid IS NOT NULL"
    ).fetchall()

    keep, drop, unchanged = [], [], 0
    for gid, appid, old in games:
        value = raw.get(str(appid), "")
        if value and is_real_hant(value):
            if value != (old or ""):
                keep.append((value, gid))
        else:
            # 没采到、或其实是简体 → 清空（显示层会回退）
            if old or "":
                drop.append((gid,))
            else:
                unchanged += 1

    print(f"steam_names 记录 {len(raw):,} 个 appid；games 有 appid 的行 {len(games):,}")
    print(f"  写入真繁体：{len(keep):,} 行")
    print(f"  清空（无繁中/实为简体）：{len(drop):,} 行")
    print(f"  本来就没值：{unchanged:,} 行")

    if not args.apply:
        print("\n[dry-run] 未写库，加 --apply 执行")
        conn.close()
        return 0

    with conn:
        if keep:
            conn.executemany("UPDATE games SET name_zh_hant = ? WHERE id = ?", keep)
        if drop:
            conn.executemany("UPDATE games SET name_zh_hant = NULL WHERE id = ?", drop)

    total = conn.execute(
        "SELECT COUNT(*) FROM games WHERE name_zh_hant IS NOT NULL AND trim(name_zh_hant) <> ''"
    ).fetchone()[0]
    conn.close()
    print(f"\n完成：games.name_zh_hant 非空 {total:,} 条，用时 {time.time() - started:.1f} 秒")
    return 0


if __name__ == "__main__":
    sys.exit(main())
