# 数据库维护与发布

从仓库根运行，使用 Python 3.10+。脚本只处理本地数据；不会自动启动采集或修改系统代理。

## 三份数据库

- 开发全量库：scripts/pcgw/database/gmc-dev-full.db，采集、增量合并和名字重建写这里。
- 内置发布库：src-tauri/resources/database.db，供开发运行与打包。
- AppData 运行库：由应用内更新管理，维护脚本不直接修改用户库。

## 源码构建准备

数据库不在 git 中。仅需构建应用时，从最新 Release 下载 gm-database.db 到 src-tauri/resources/database.db，然后运行：

```powershell
python scripts/db/make_release_db.py --check
```

不需要为构建应用重新采集。只有维护数据时才需要开发全量库与采集依赖。

## 从全量库导出

先确认采集已停止：

```powershell
python scripts/db/make_release_db.py
python scripts/db/make_release_db.py --check
python scripts/db/catalog_stats.py --db src-tauri/resources/database.db
```

导出通过SQLite backup获取一致快照，有写入者则失败；源库原样保留。
副本裁剪steam_raw/xhh_raw/xhh_extra_raw、xhh_name_history/xhh_raw_history、xhh_platform_names、extra_name_decisions和日预算表，添加兼容0.3/0.4的虚拟列，然后VACUUM。
验证游戏与名称数量不变、结构可读后，先备份原输出，再原子替换。备份位于工作区根的.workbuddy-backup/release-db。
源与输出相同、空库、不兼容结构均拒绝。

发布时将输出以gm-database.db上传到Release。每次发Release必须同时携带安装包和gm-trainers-fling.json，保证应用更新入口有对应资产。

## PCGamingWiki 增量

```powershell
node scripts/pcgw/incremental-sync.cjs --since <上次同步时间> --proxy <仅供本次请求使用的代理>
node scripts/pcgw/sync-pcgamingwiki.js
python scripts/db/apply_pcgw_delta.py --dry-run
python scripts/db/apply_pcgw_delta.py
```

`apply_pcgw_delta.py` 默认合并到开发全量库，按最新可用的 Wiki 修订替换该页的路径。抓取失败、重定向和暂时无法解析的路径保留原值，旧缓存无法覆盖已记录的新修订。已有游戏的商店编号单独核验，Wiki 路径合并不会修改它。新页面必须有可用路径，并与未绑定的 Steam 游戏编号及已保存的官方标题同时吻合。安装目录、平台列表和标题覆盖需显式选择，`--paths-only` 可忽略这三项选项。

导出会检查路径与用途数组、Steam 有效原文里的 AppID，以及小黑盒有效原文中明确返回的商品编号。已标记待核对的小黑盒标题不能作为当前简体显示名。校验失败时会保留上一份可用的输出数据库。
实际合并前停止采集写入进程，先检查dry-run结果；备份使用SQLite快照，`--backup-dir`可指定本地恢复点目录。中间库生成成功不等于路径已进入最终发布库，导出后还需核验样例路径。
migrate_schema.py仅用于导入历史结构；不再指向已删除的旧fork目录。

## 离线回归

```powershell
python -m unittest discover -s tests -p test_data_pipeline.py
```


## 小黑盒来源结构迁移

停止所有写入开发库的采集任务后，先预览，再执行：

```powershell
python scripts/db/migrate_xhh_appid.py
python scripts/db/migrate_xhh_appid.py --apply
```

工具先通过 SQLite backup 备份并核对内容，再在独占事务内将 name_sources 整理为 xhh_names；xhh_names 与 xhh_raw 均使用 Steam AppID 主键。所有原记录分别保留在 xhh_name_history、xhh_raw_history。同 AppID 按最新保存时间选取当前结果，差异输出到 --report 指定的 JSON，games 不变。无有效 AppID、未知字段或其他来源记录会中止迁移；重复执行不重写已迁移的表。内置资源库和用户运行库不接受此迁移。


## 已核验库外名称整理

```powershell
python scripts/db/curate_extra_names.py --audit-dir <核验目录>
python scripts/db/curate_extra_names.py --audit-dir <核验目录> --apply
```

核验目录需包含完整分类、目标快照和已通过的PCGW验证结果。默认只读预览；执行前停止采集，工具先备份全库并校验原始名称归档，再在独占事务内清理。未确认游戏保留，已确认名称复用到xhh_names；已有来源和非空主表名称不覆盖，多页面AppID不自动改名。处置台账用于防止重采；旧预算用量保持不变。发布导出裁去处置台账和预算表。


## 商品类型分类

```powershell
python scripts/db/classify_products.py --apply --index src-tauri/resources/steam-product-types.json --report <本地报告路径>
```

从已有Steam raw、已核验的库外处置记录和显式复核修正中提取类型，新增/更新`steam_products`，不删除来源名称、raw或游戏主表。`--apply`只写类型表；`--index`生成程序使用的轻量类型索引，不包含原始响应。原始类型、证据摘要、观察时间和本体AppID关联分别保存，无法解析的响应写入本地报告的pending清单。

游戏、试玩和独立模组与软件、DLC、原声、视频分开处理。`advertising`可能对应已有目录确认的游戏，保留原始标记并复核，不按字面直接删除。类型不明的安装候选不直接作为游戏展示。

发布导出会在冻结副本中自动重建类型表，再裁掉raw；旧客户端可忽略新增表。发版前还应刷新编译进应用的类型索引，并检查本地待核实清单。不要用删除raw的方式做业务过滤。
