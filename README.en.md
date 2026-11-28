# Game Manage Center

[简体中文](README.md) · [繁體中文](README.zh-Hant.md)

Game Manage Center is a Windows x64 desktop app for finding, backing up, and restoring game saves and for managing trainers.

## Features

- Detect installations from Steam, Epic, GOG, Ubisoft Connect, EA app, Xbox, and other supported launchers. Filter by installed platform and see installed games before a save has been created.
- Back up and restore save and settings files. Use batch operations, automatic backups, custom paths, or a deep scan to find files left behind by uninstalled games.
- Find, install, and manage trainers by game. Configure a WebDAV server to upload, browse, and download save and trainer backups manually.
- Use the app in Simplified Chinese, Traditional Chinese, or English, with light and dark themes. The MOD tab is reserved for future support.

## Install and build

Download the installer from [Releases](https://github.com/LinkJudge/Game-Manage-Center/releases) for Windows 10 or Windows 11 x64.

A source build requires Node.js 20.19+ or 22.12+, Rust, Visual Studio C++ Build Tools, and Python 3.10+. Place the matching version of `gm-database.db` at `src-tauri/resources/database.db` before running these commands.

```powershell
npm ci
python scripts/db/make_release_db.py --check
npm run tauri build
```

Use `npm run tauri dev` to run the development app. The build produces an NSIS installer.

## Data and licenses

Version 0.6.0 includes **52,182 games**. **14,234** have Windows path rules for saves or settings. A match depends on the installed game version and its actual paths. [Data sources](docs/data-sources.md)

The code is licensed under [GPL-3.0-only](LICENSE). Catalog and path data from PCGamingWiki follow CC BY-NC-SA. The database is for noncommercial use. Trainers and cover art belong to their respective authors or platforms. Trainer management is intended for single-player games. The installer includes [the 7-Zip license](src-tauri/resources/bin/LICENSE-7zip.txt).
