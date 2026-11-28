#!/usr/bin/env python3
"""按小黑盒、Steam、现有有效值的顺序生成名称重建差异。

小黑盒通过 xhh_names.steam_appid 关联，不再依赖 PCGW 来源主键。
默认只生成报告，--apply 才写入开发库。英文候选仍使用 Steam 有效原名，
否则保留当前主名；小黑盒英文第二顺位尚待补齐。
同名候选继续保守保护；games 的身份键是 id / pcgw_id，名称不是主键。
"""

from __future__ import annotations

import argparse
import csv
import re
import shutil
import sqlite3
import sys
from collections import Counter
from datetime import datetime
from pathlib import Path
from catalog_input import validate_target

CJK = re.compile(r"[\u3400-\u9fff]")

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_DB = ROOT / "scripts" / "pcgw" / "database" / "gmc-dev-full.db"
BACKUP_DIR = ROOT.parent / ".workbuddy-backup" / "database-history" / "current"


def build_plan(conn: sqlite3.Connection, drop_legacy: bool = False) -> list[dict]:
    """算出每一行游戏的新旧名字与变化类型。"""
    if conn.execute("SELECT 1 FROM sqlite_master WHERE name='preferred_web_titles'").fetchone():
        verified = {}
        for page, locale, title in conn.execute('SELECT pcgw_id,locale,title FROM preferred_web_titles'):
            verified.setdefault(page, {})[locale] = title
        rows = []
        for page, app, old_en, old_zh in conn.execute('SELECT pcgw_id,steam_appid,name_en,name_zh FROM games'):
            titles = verified.get(page, {})
            new_en, new_zh = titles.get('english', old_en), titles.get('schinese', old_zh)
            rows.append(dict(wiki_page_id=page, steam_id=app, old_title=old_en, new_title=new_en,
                             title_change='same' if old_en==new_en else 'change', title_src='web' if 'english' in titles else 'legacy',
                             old_zh=old_zh, new_zh=new_zh, zh_change='same' if old_zh==new_zh else 'modify' if old_zh else 'add',
                             zh_src='web' if 'schinese' in titles else 'legacy'))
        return rows
    official = {
        str(r[0]): (r[1], r[2], r[3])
        for r in conn.execute(
            "SELECT steam_appid, name_zh, name_en, status FROM steam_names"
        )
    }
    xhh = {}
    for appid, name, status in conn.execute(
        "SELECT steam_appid, name, status FROM xhh_names WHERE source='xiaoheihe'"
    ):
        xhh[str(appid)] = (name, status)
    xhh_platform = {}
    if conn.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='xhh_platform_names'").fetchone():
        for page, name in conn.execute("SELECT pcgw_id,name FROM xhh_platform_names WHERE name IS NOT NULL"):
            if CJK.search(name):
                xhh_platform.setdefault(page, set()).add(name)

    shared_appids={str(a) for a,count in conn.execute(
        "SELECT steam_appid,COUNT(*) FROM games WHERE steam_appid>0 GROUP BY steam_appid HAVING COUNT(*)>1"
    )}

    rows = []
    for title, page_id, steam_id, zh_cn in conn.execute(
        "SELECT name_en AS title, pcgw_id AS wiki_page_id, steam_appid AS steam_id, name_zh AS zh_CN FROM games"
    ):
        off = official.get(str(steam_id)) if steam_id is not None else None
        name_zh, name_en, off_status = off if off else (None, None, None)
        xhh_name, xhh_status = xhh.get(str(steam_id), (None, None))
        if steam_id is None and len(xhh_platform.get(page_id, ())) == 1:
            xhh_name, xhh_status = next(iter(xhh_platform[page_id])), "named"

        old_zh = (zh_cn or "").strip() or None

        # 中文名：小黑盒 > 官方 > 现有值（人工兜底）
        # 戢翎 2026-10-29 定：小黑盒优先。理由是 Steam 官方名常带英文括注与书名号
        # （「斗技场的阿利娜 Alina of the Arena」「《神力科莎EVO》 Assetto Corsa EVO」），
        # 小黑盒是国内玩家习惯的简洁叫法。
        # ⚠️ 不默认清空人工兜底：赛博朋克 2077 这类既不在热销榜、小黑盒也没覆盖的
        # 3A 大作会直接失去中文名。要严格「只留自己采集的」用 --drop-legacy。
        if xhh_status == "named" and xhh_name:
            new_zh, zh_src = xhh_name, "xiaoheihe"
        elif off_status == "ok" and name_zh:
            new_zh, zh_src = name_zh, "official"
        elif old_zh and not drop_legacy:
            new_zh, zh_src = old_zh, "legacy"
        else:
            new_zh, zh_src = None, "none"

        # A store product can contain several works or replace an older version.
        # Preserve per-page names until that relationship has been confirmed.
        if str(steam_id) in shared_appids and (new_zh or '').strip()!=old_zh:
            new_zh,zh_src=old_zh,'ambiguous_appid_keep'

        # 英文名：官方优先，保留原值兜底
        #
        # ⚠️ steam_names.name_en 里可能存的是中文：appdetails 用 l=schinese 请求，
        # 官方有中文时返回的就是中文名，采集端把同一个值同时写进了 name_zh 和 name_en
        # （实测 1,975 条 name_en == name_zh）。直接拿来当英文主名会把中文写进 name_en，
        # 曾经一次落库污染了 873 条。
        # 这里强制过滤：含汉字的一律不算英文名，保留现有 title。
        en_name = (name_en or "").strip()
        if en_name and CJK.search(en_name):
            en_name = ""
        new_title = en_name or title
        title_src = "official" if (name_en or "").strip() and new_title != title else (
            "official(same)" if (name_en or "").strip() else "keep"
        )

        new_zh_v = (new_zh or "").strip() or None

        if old_zh == new_zh_v:
            zh_change = "same"
        elif old_zh is None:
            zh_change = "add"
        elif new_zh_v is None:
            zh_change = "clear"      # 人工兜底被清空
        else:
            zh_change = "modify"

        rows.append(
            {
                "wiki_page_id": page_id,
                "steam_id": steam_id,
                "old_title": title,
                "new_title": new_title,
                "title_change": "change" if new_title != title else "same",
                "title_src": title_src,
                "old_zh": old_zh,
                "new_zh": new_zh_v,
                "zh_change": zh_change,
                "zh_src": zh_src,
            }
        )

    # ---- 同名候选保护 ----
    # Steam 官方对同系列多部作品常返回同一个 name（如 Black Ops 7 与 Warzone 2.0 都叫
    # "Call of Duty®"，CS:GO 与 CS2 都叫 "Counter-Strike 2"）。虽然当前名称不再是主键，仍保守保留重复候选，避免误认游戏；
    # 把两个不同游戏并成一条。规则：新名字若在整批结果里不唯一，就保留原名不替换。
    counts = Counter(r["new_title"] for r in rows)
    for r in rows:
        if counts[r["new_title"]] > 1 and r["new_title"] != r["old_title"]:
            r["new_title"] = r["old_title"]
            r["title_change"] = "same"
            r["title_src"] = "conflict-keep"
    return rows


def report(rows: list[dict], csv_path: Path | None) -> None:
    total = len(rows)
    t_change = sum(1 for r in rows if r["title_change"] == "change")
    zh_add = sum(1 for r in rows if r["zh_change"] == "add")
    zh_mod = sum(1 for r in rows if r["zh_change"] == "modify")
    zh_clear = sum(1 for r in rows if r["zh_change"] == "clear")
    zh_same = sum(1 for r in rows if r["zh_change"] == "same")
    zh_have_before = sum(1 for r in rows if r["old_zh"])
    zh_have_after = sum(1 for r in rows if r["new_zh"])

    print("=" * 68)
    print("游戏名重建 · 对比报告（只读，未修改数据库）")
    print("=" * 68)
    print(f"游戏总数            {total}")
    print()
    print("-- 中文名 zh_CN --")
    print(f"  改动前有中文名    {zh_have_before}  ({zh_have_before / total * 100:.1f}%)")
    print(f"  改动后有中文名    {zh_have_after}  ({zh_have_after / total * 100:.1f}%)")
    print(f"  新增              {zh_add}")
    print(f"  覆盖修改          {zh_mod}")
    print(f"  ⚠️ 清空人工兜底   {zh_clear}")
    print(f"  无变化            {zh_same}")
    print(f"  来源分布          ", end="")
    src = {}
    for r in rows:
        if r["new_zh"]:
            src[r["zh_src"]] = src.get(r["zh_src"], 0) + 1
    print(" / ".join(f"{k}={v}" for k, v in sorted(src.items())) or "无")
    print()
    print("-- 英文主名 name_en --")
    print(f"  会变更            {t_change}  ({t_change / total * 100:.1f}%)")
    print()
    if zh_clear:
        print("⚠️ 「清空人工兜底」= 严格执行「抛弃原作者人工整理」：")
        print("   这些游戏将不再有中文名，界面回退显示英文原名。")
        print()
    if t_change:
        print("名称变更还需核对以下影响：")
        print("   1) 备份目录名 = game_dir_name(title)（backup.rs:392），")
        print("      改名后新备份进新目录，旧备份留在旧目录 → 同一游戏备份分裂。")
        print("      目录归属靠 game_index.json 的 wiki_page_id，可做目录迁移。")
        print("   2) 修改器匹配用 title 做名称归一化，改名会影响匹配结果。")
        print()

    # 同名候选检测
    seen: dict[str, list] = {}
    for r in rows:
        seen.setdefault(r["new_title"], []).append(r["old_title"])
    conflicts = {k: v for k, v in seen.items() if len(v) > 1}
    print(f"同名候选（同一来源英文名对应多个目录条目）: {len(conflicts)}")
    for k, v in list(conflicts.items())[:5]:
        print(f"   {k!r} <- {v}")
    if len(conflicts) > 5:
        print(f"   ... 还有 {len(conflicts) - 5} 组，见 CSV")

    if csv_path:
        csv_path.parent.mkdir(parents=True, exist_ok=True)
        with csv_path.open("w", newline="", encoding="utf-8-sig") as fh:
            writer = csv.DictWriter(
                fh,
                fieldnames=[
                    "wiki_page_id", "steam_id", "old_title", "new_title",
                    "title_change", "title_src", "old_zh", "new_zh",
                    "zh_change", "zh_src",
                ],
            )
            writer.writeheader()
            for r in rows:
                if r["title_change"] == "change" or r["zh_change"] != "same":
                    writer.writerow(r)
        print(f"\n差异明细已导出：{csv_path}")


def apply_changes(conn: sqlite3.Connection, rows: list[dict]) -> None:
    """显式 --apply 时调用；在事务内写入差异。"""
    todo = [r for r in rows if r["title_change"] == "change" or r["zh_change"] != "same"]
    print(f"准备写入 {len(todo)} 行……")
    with conn:
        for r in todo:
            conn.execute(
                "UPDATE games SET name_en = ?, name_zh = ? WHERE pcgw_id = ?",
                (r["new_title"], r["new_zh"], r["wiki_page_id"]),
            )
    print(f"已写入 {len(todo)} 行。")


def main() -> int:
    parser = argparse.ArgumentParser(description="重建游戏名（默认只读出报告）")
    parser.add_argument("--db", type=Path, default=DEFAULT_DB)
    parser.add_argument("--csv", type=Path, help="导出差异明细 CSV")
    parser.add_argument(
        "--apply", action="store_true", help="真正落库（会先备份数据库）"
    )
    parser.add_argument(
        "--drop-legacy",
        action="store_true",
        help="严格模式：清空原作者人工整理的中文名（默认保留作第三优先级兜底）",
    )
    args = parser.parse_args()
    args.db = validate_target(args.db)

    if not args.db.exists():
        print(f"[错误] 找不到数据库：{args.db}")
        return 1

    conn = sqlite3.connect(args.db)
    rows = build_plan(conn, args.drop_legacy)
    report(rows, args.csv)

    if not args.apply:
        print("\n[只读模式] 未修改数据库。加 --apply 才会落库。")
        conn.close()
        return 0

    BACKUP_DIR.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    backup = BACKUP_DIR / f"database-before-rebuild-{stamp}.db"
    conn.close()
    shutil.copy2(args.db, backup)
    print(f"\n已备份：{backup}")

    conn = sqlite3.connect(args.db)
    try:
        apply_changes(conn, rows)
    except Exception as error:  # noqa: BLE001
        conn.close()
        print(f"[失败] {type(error).__name__}: {error}")
        print(f"数据库未受影响，可从备份恢复：{backup}")
        return 1
    conn.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
