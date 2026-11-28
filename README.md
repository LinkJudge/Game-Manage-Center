# 游戏管理中心

[繁體中文](README.zh-Hant.md) · [English](README.en.md)

游戏管理中心是一款 Windows 64 位桌面应用，用于查找、备份和恢复游戏存档，以及管理修改器。

## 功能

- 识别 Steam、Epic、GOG、Ubisoft Connect、EA app 和 Xbox 等平台的本机游戏，可按已安装平台筛选。已安装游戏即使没有存档也会显示。
- 备份和恢复存档及设置文件，支持批量操作、自动备份和自定义路径。深度扫描可查找卸载后留下的存档。
- 按游戏查找、安装和管理修改器。配置 WebDAV 后，可手动上传、查看和下载存档及修改器备份。
- 支持简体中文、繁体中文和英文，以及深浅色主题。MOD 管理入口预留。

## 安装与构建

在 [Releases](https://github.com/LinkJudge/Game-Manage-Center/releases) 下载安装程序，支持 Windows 10 和 Windows 11 x64。

从源码构建需要 Node.js 20.19+ 或 22.12+、Rust、Visual Studio C++ 生成工具和 Python 3.10+。先将对应版本的 `gm-database.db` 放到 `src-tauri/resources/database.db`，再执行以下命令。

```powershell
npm ci
python scripts/db/make_release_db.py --check
npm run tauri build
```

开发运行使用 `npm run tauri dev`。构建生成 NSIS 安装包。

## 数据与许可

0.6.0 的内置目录收录 **52,182 款游戏**，其中 **14,234 款**有 Windows 存档或设置路径规则。规则是否命中取决于游戏版本和本机实际路径。[数据来源](docs/data-sources.md)

代码采用 [GPL-3.0-only](LICENSE)。目录与路径取自 PCGamingWiki，按 CC BY-NC-SA 使用。数据库仅供非商业用途。修改器及封面归各自作者或平台所有，修改器功能面向单人游戏。安装包附带 [7-Zip 许可](src-tauri/resources/bin/LICENSE-7zip.txt)。
