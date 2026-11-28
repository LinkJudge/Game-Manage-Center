# 游戏数据库

v0.6.0 发布数据随 Windows 安装包提供，也可以从[发布页](https://github.com/LinkJudge/Game-Manage-Center/releases/tag/v0.6.0)下载 `gm-database.db`。

| 项目 | 游戏数 |
|---|---:|
| 收录的游戏 | 52,182 |
| 有 Windows 存档或设置文件路径 | 14,234 |
| 有任一系统的路径规则 | 15,086 |
| 简体名称字段有值 | 49,003 |
| 繁体名称字段有值 | 44,511 |

名称字段包含来源使用的原名。路径规则由程序在本机展开，实际可用性取决于游戏版本、安装位置和账号。[数据来源](data-sources.md)

## 统计与校验

将发布页的数据库保存为 `src-tauri/resources/database.db`，在仓库根目录运行。

```powershell
python scripts/db/catalog_stats.py --db src-tauri/resources/database.db
python scripts/db/make_release_db.py --check
```

## 历史快照

| 版本 | 游戏数 | 简体名称字段有值 | 有任一路径规则 |
|---|---:|---:|---:|
| 0.1–0.2 | 52,006 | 7,584 | 15,189 |
| 0.3 | 52,033 | 7,584 | 15,219 |
| 0.4 | 52,033 | 9,672 | 15,219 |
| 0.5 | 52,202 | 13,724 | 15,266 |
