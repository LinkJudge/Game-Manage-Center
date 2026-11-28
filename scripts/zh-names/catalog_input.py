"""Validate the development catalog and Steam product identity."""

from contextlib import closing
import os
from pathlib import Path
import sqlite3

ROOT = Path(__file__).resolve().parents[2]


def steam_product_for(entry: dict, appid: str) -> dict | None:
    """Reject a response whose body belongs to a different product."""
    data = entry.get("data")
    if isinstance(data, dict) and str(data.get("steam_appid")) == appid:
        return data
    return None


def validate_target(path: Path) -> Path:
    path = path.resolve()
    forbidden = {(ROOT / "src-tauri/resources/database.db").resolve()}
    if os.environ.get("APPDATA"):
        forbidden.add((Path(os.environ["APPDATA"]) / "com.gamemanagecenter.app/database.db").resolve())
    if path in forbidden:
        raise ValueError("采集必须写开发全量库，不能写发布库或应用运行库")
    if not path.is_file():
        raise ValueError(f"开发全量库不存在：{path}")
    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as conn:
        conn.execute("SELECT pcgw_id, name_en, name_zh, steam_appid FROM games LIMIT 0")
    return path
