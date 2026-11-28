<div align="center">

<img src="public/icons/app.svg" width="88" alt="Game Manage Center">

# Game Manage Center

**Game Manage Center** · Game saves and trainers in one window

[简体中文](README.md) | [繁體中文](README.zh-Hant.md) | English

[![License](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.6.0-2ea44f.svg)](https://github.com/LinkJudge/Game-Manage-Center/releases)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D6.svg)](#)
[![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB.svg)](https://tauri.app)
[![React](https://img.shields.io/badge/React-19-61DAFB.svg)](https://react.dev)
[![Rust](https://img.shields.io/badge/Rust-gm--core-000000.svg)](src-tauri/crates/core)

</div>

---

Game saves live in `AppData`, `Documents` and game install folders. Game Manage Center puts “find saves → back up → restore” and “find trainers → download → launch” in one window.

The built-in catalog has **52,182 games**, including **14,234** with Windows save or settings paths. The trainer catalog has **1,284 entries**. The app displays game names in Simplified Chinese, Traditional Chinese or English. The v0.6.0 installer is about **12.5 MiB**.

## Features

### <img src="public/icons/save.svg" width="28" height="28" align="texttop" alt=""> Save Management

| Capability | Details |
|---|---|
| **Library scan** | Find installed games from Steam / Epic / GOG / Ubisoft Connect / EA app / Xbox. Filter by platform. Installed games appear even when the scan finds no saves. |
| **Backup** | Back up save and settings files for one or more games, with optional ZIP compression. |
| **Auto backup** | Back up when save files change or when a game exits. |
| **Restore** | Confirm before replacing newer local files. You can still restore registry entries from older backups. |
| **Cloud backup** | Upload, list and download save and trainer backups in separate WebDAV folders. |
| **Backup manager** | Rotation limits, pinning, deletion, backup location migration |
| **Deep scan** | Find save and settings files left behind by uninstalled games. |
| **Custom games** | Add games and select files or folders to back up. |
| **System tray** | Stays resident when closed; restore or exit from the tray menu |

### <img src="public/icons/trainer.svg" width="28" height="28" align="texttop" alt=""> Trainer Management

| Capability | Details |
|---|---|
| **Catalog search** | Search in Simplified Chinese, Traditional Chinese or English using keywords, abbreviations or pinyin. |
| **Linked matching** | Match catalog trainers to installed games. |
| **Download & install** | Track download progress and verify download length and archive contents. Cancel while waiting for the network. Manage installs by game and package. |
| **Installed manager** | Launch (automatic UAC elevation), open folder, delete, in-place update (new package first, then old removed) |
| **Multiple sources** | 765 entries from FLiNG, 464 from its archive and 55 from XiaoXing. The catalog groups sources by game. |
| **Naming rules** | Shows the source's original name, falling back to the catalog's translated name when needed |
| **Leftover detection** | Trainers whose games are gone are grouped separately for one-click cleanup |
| **Defender assistant** | One click to whitelist the trainer folder |

### <img src="public/icons/mod.svg" width="28" height="28" align="texttop" alt=""> MOD Management

The MOD page is available. Installation, version management and conflict resolution are planned.

### <img src="public/icons/settings.svg" width="28" height="28" align="texttop" alt=""> Settings & Updates

| Capability | Details |
|---|---|
| **App updates** | Set update notices to every launch, 7 days, 30 days or never. [Update policy](docs/update-policy.md) |
| **Database update** | In-app download of the latest database asset (`gm-database.db`) from Releases, verified then atomically replaced |
| **Catalog update** | Online trainer-catalog update, replaced only after full verification |
| **Three languages** | Choose Simplified Chinese, Traditional Chinese or English. Simplified mode falls back to Traditional Chinese, then English. Traditional mode falls back to English. |
| **Visuals** | Light and dark themes with color and outline icons. |

### <img src="public/icons/extensions.svg" width="28" height="28" align="texttop" alt=""> Extensions

| Capability | Details |
|---|---|
| **Game covers** | Use the Steam cache, Steam CDN, executable icon or a letter tile, in that order. You can also pick covers through SteamGridDB. |
| **Extensions page** | A dedicated settings tab hosting covers and future extensions |

## Getting started

**Binary**

Download and run the [v0.6.0 Windows x64 installer](https://github.com/LinkJudge/Game-Manage-Center/releases/download/v0.6.0/Game.Manage.Center_0.6.0_x64-setup.exe) on Windows 10 or Windows 11.

The installer includes the game database. You can also download [`gm-database.db`](https://github.com/LinkJudge/Game-Manage-Center/releases/download/v0.6.0/gm-database.db) from the [release page](https://github.com/LinkJudge/Game-Manage-Center/releases/tag/v0.6.0). In the app, use Settings → Saves to update the database.

**From source**

You need Node.js 20.19+ (20.x) or 22.12+, Rust stable, Visual Studio Build Tools with the C++ desktop workload, and Python 3.10+.

```powershell
npm ci
curl.exe -fL -o src-tauri/resources/database.db https://github.com/LinkJudge/Game-Manage-Center/releases/download/v0.6.0/gm-database.db
python scripts/db/make_release_db.py --check
npm run tauri build
```

Use `npm run tauri dev` for development. The build command creates an NSIS installer.

## Tech stack

| Layer | Technology |
|---|---|
| Desktop | Tauri 2 |
| Engine | Rust — `gm-core` crate, UI-independent and unit-tested; workspace tests also cover the command layer |
| Frontend | React 19 + TypeScript + Tailwind 4 |
| Components | Radix UI (shadcn-style) |
| Data | SQLite (game catalog and save paths) |

The engine exposes a module registry in `crates/core/src/module.rs`.

## Project layout

```
Game-Manage-Center/
├── src/                   React frontend (pages, components, trilingual i18n)
├── src-tauri/
│   ├── src/               Tauri command layer (files, network, downloads, cloud saves)
│   ├── crates/core/       gm-core engine: scan / backup / restore / trainers / path resolution
│   └── resources/         Game database, trainer catalogs, 7-Zip
├── scripts/
│   ├── pcgw/              PCGamingWiki collection pipeline
│   ├── zh-names/          Chinese name collection (incl. Traditional, Japanese channels)
│   ├── db/                Release database export and validation
│   └── preflight.py       Pre-release compliance check
└── docs/                  Data-source notes, database report
```

## Roadmap

- [x] <img src="public/icons/save.svg" width="18" align="texttop" alt=""> **Save management** — scan / backup / restore / auto backup (v0.1.0)
- [x] <img src="public/icons/trainer.svg" width="18" align="texttop" alt=""> **Trainers** — catalog search, download & install, launch and update (v0.2.0)
- [x] **Visuals & multi-source** — UI redesign, cover pipeline, source collapsing (v0.4.0)
- [x] **Data ownership & trilingual UI** — self-collected database, cloud saves, zh-Hans/zh-Hant/en (v0.5.0)
- [x] **Multi-platform scanning and cloud backups** (v0.6.0)
- [ ] <img src="public/icons/mod.svg" width="18" align="texttop" alt=""> **MODs** — install, version management, conflict resolution

## License

<img src="public/icons/about.svg" width="22" height="22" align="texttop" alt=""> This project's code is licensed under **GPL-3.0-only** (see [LICENSE](LICENSE)).

### Data sources

| Data | Source | License |
|---|---|---|
| Game catalog, save paths | [PCGamingWiki](https://www.pcgamingwiki.com) community (self-collected incremental pipeline) | CC BY-NC-SA |
| Game names | Steam, XiaoHeiHe and verified original store titles | Belongs to respective authors |
| Trainer catalog | [FLiNG](https://flingtrainer.com), its archive and XiaoXing | Copyright of respective authors. Catalog metadata only. |
| Game covers | Steam CDN / local cache / SteamGridDB (optional) | Belongs to respective platforms |

**The bundled database is for non-commercial use.** Use a different data source or obtain permission for commercial use.

Trainer binaries are distributed by FLiNG officially; this app only downloads and manages them,
and **never modifies or re-distributes** trainer files. The XiaoXing source works the same way —
it only opens official pages, bypassing no license or payment mechanism.

### Third-party components

The installer bundles **7-Zip** (`resources/bin/7z.exe`, `7z.dll`) for extracting trainer archives.
Copyright Igor Pavlov; primarily GNU LGPL, with unRAR and BSD restrictions in parts of `7z.dll`.
Full license in [`src-tauri/resources/bin/LICENSE-7zip.txt`](src-tauri/resources/bin/LICENSE-7zip.txt),
source from <https://www.7-zip.org/source.html>.

Other dependencies (Tauri, React, Radix UI, Lucide, etc.) are MIT / Apache-2.0 / ISC licensed and
compatible with GPL-3.0.

### Not affiliated

This is a personal open-source project with **no affiliation, partnership or endorsement** from
PCGamingWiki, FLiNG or XiaoXing. The app name and icon are unrelated to any of them.

### Disclaimer

Trainer features are intended for **single-player games** only. Using trainers in online multiplayer
games may violate the game's terms of service and lead to bans or other penalties — use at your own
risk. This app provides no way to bypass anti-cheat, online verification or paid licensing.

Backup / restore reads and writes files inside game folders — verify target paths first. The project
is not liable for data loss caused by misuse, third-party trainers or game updates.

## Development

```bash
cd src-tauri
cargo test --workspace     # engine and command-layer unit tests
cargo clippy --workspace   # lint
```

Pre-release compliance check (credentials, personal paths, oversized files, wording):

```bash
python scripts/preflight.py
```

Full notes on data sources and collection: [docs/data-sources.md](docs/data-sources.md).
