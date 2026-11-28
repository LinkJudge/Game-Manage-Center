<div align="center">

<img src="public/icons/app.svg" width="88" alt="Game Manage Center">

# 遊戲管理中心

**Game Manage Center** · 統一管理遊戲存檔和修改器

[简体中文](README.md) | 繁體中文 | [English](README.en.md)

[![License](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.6.0-2ea44f.svg)](https://github.com/LinkJudge/Game-Manage-Center/releases)
[![Platform](https://img.shields.io/badge/platform-Windows%20x64-0078D6.svg)](#)
[![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB.svg)](https://tauri.app)
[![React](https://img.shields.io/badge/React-19-61DAFB.svg)](https://react.dev)
[![Rust](https://img.shields.io/badge/Rust-gm--core-000000.svg)](src-tauri/crates/core)

</div>

---

遊戲存檔分散在 `AppData`、`Documents` 和遊戲安裝目錄裡。遊戲管理中心把「尋找存檔 → 備份 → 還原」和「尋找修改器 → 下載 → 啟動」收在一個視窗。

內建資料庫收錄 **52,182 款遊戲**，其中 **14,234 款**有 Windows 存檔或設定路徑。修改器目錄收錄 **1,284 筆**，遊戲名稱支援簡體、繁體和英文。v0.6.0 安裝包約 **12.5 MiB**。

## 功能

### <img src="public/icons/save.svg" width="28" height="28" align="texttop" alt=""> 存檔管理

| 能力 | 說明 |
|---|---|
| **本機掃描** | 識別 Steam / Epic / GOG / Ubisoft Connect / EA app / Xbox 的已安裝遊戲。支援依平台篩選，尚未找到存檔的遊戲也會顯示。 |
| **備份** | 單款或批次備份存檔和設定檔案，可選 ZIP 壓縮。 |
| **自動備份** | 開啟後，在存檔檔案變更或遊戲結束時自動備份。 |
| **還原** | 本機檔案比備份新時先提示確認。已有備份中的登錄檔項目仍可還原。 |
| **雲端備份** | 透過 WebDAV 分別上傳、查看和下載存檔與修改器備份。 |
| **備份管理** | 輪換上限、永久固定、刪除、備份位置遷移 |
| **深度掃描** | 尋找已解除安裝遊戲留下的存檔和設定檔案。 |
| **自訂遊戲** | 手動加入遊戲及要備份的檔案或資料夾。 |
| **系統匣** | 關窗可駐留背景，系統匣選單可直接還原或結束 |

### <img src="public/icons/trainer.svg" width="28" height="28" align="texttop" alt=""> 修改器管理

| 能力 | 說明 |
|---|---|
| **目錄搜尋** | 支援簡體、繁體和英文，可用關鍵字、縮寫和拼音搜尋。 |
| **聯動匹配** | 依已安裝的遊戲比對目錄中的修改器。 |
| **下載安裝** | 顯示下載進度，支援下載長度和解壓縮校驗。等待網路回應時可取消。依遊戲和版本套件管理安裝。 |
| **已安裝管理** | 啟動（自動彈 UAC 提權）、開啟目錄、刪除、就地更新（先裝新包再刪舊包） |
| **多來源** | 風靈月影主站 765 筆、歷史歸檔 464 筆、小幸 55 筆。同一款遊戲的多個來源合併顯示。 |
| **命名規則** | 顯示來源原名，原名非目標語言時用遊戲庫譯名兜底 |
| **殘留偵測** | 已安裝但遊戲已解除安裝的修改器單獨歸類，可一鍵清理 |
| **Defender 助手** | 一鍵把修改器目錄加入排除項，避免防毒誤刪 |

### <img src="public/icons/mod.svg" width="28" height="28" align="texttop" alt=""> MOD 管理

目前提供 MOD 頁面入口。安裝、版本管理與衝突排查仍在規劃中。

### <img src="public/icons/settings.svg" width="28" height="28" align="texttop" alt=""> 設定與更新

| 能力 | 說明 |
|---|---|
| **軟體更新** | 一般更新提醒可設為每次啟動、7 天、30 天或從不。[更新策略](docs/update-policy.md) |
| **資料庫更新** | 應用內從 Release 拉取最新資料庫資產（`gm-database.db`），校驗後原子替換 |
| **目錄更新** | 修改器目錄線上更新，完整校驗通過才替換並熱重載 |
| **三語介面** | 支援簡體中文、繁體中文和英文。缺少簡體名稱時依序顯示繁體和英文。缺少繁體名稱時顯示英文。 |
| **視覺** | 彩色功能圖示搭配線條圖示，支援淺色和深色主題。 |

### <img src="public/icons/extensions.svg" width="28" height="28" align="texttop" alt=""> 擴充功能

| 能力 | 說明 |
|---|---|
| **遊戲封面** | 依序使用 Steam 本機快取、Steam CDN、程式圖示或字母圖示。支援透過 SteamGridDB 手動選圖。 |
| **擴充頁** | 設定內獨立頁籤，承載封面等擴充功能 |

## 快速開始

**直接使用**

下載 [v0.6.0 Windows x64 安裝程式](https://github.com/LinkJudge/Game-Manage-Center/releases/download/v0.6.0/Game.Manage.Center_0.6.0_x64-setup.exe)，按兩下安裝。支援 Windows 10 和 Windows 11。

安裝包內建遊戲資料庫。也可從[發布頁面](https://github.com/LinkJudge/Game-Manage-Center/releases/tag/v0.6.0)下載 [`gm-database.db`](https://github.com/LinkJudge/Game-Manage-Center/releases/download/v0.6.0/gm-database.db)。已安裝的程式可在「設定 → 存檔」更新資料庫。

**從原始碼建置**

需要 Node.js 20.19+（20.x）或 22.12+、Rust stable、Visual Studio C++ 建置工具和 Python 3.10+。

```powershell
npm ci
curl.exe -fL -o src-tauri/resources/database.db https://github.com/LinkJudge/Game-Manage-Center/releases/download/v0.6.0/gm-database.db
python scripts/db/make_release_db.py --check
npm run tauri build
```

開發時執行 `npm run tauri dev`。建置命令會產生 NSIS 安裝程式。

## 技術棧

| 層 | 技術 |
|---|---|
| 桌面框架 | Tauri 2 |
| 引擎 | Rust — `gm-core` crate，與介面無關、可獨立單測；workspace 同時測試命令層 |
| 前端 | React 19 + TypeScript + Tailwind 4 |
| 元件 | Radix UI（shadcn 風格封裝） |
| 資料 | SQLite（遊戲目錄與存檔路徑） |

引擎層透過模組註冊表（`crates/core/src/module.rs`）為各模組提供統一接入點。

## 專案結構

```
Game-Manage-Center/
├── src/                   React 前端（頁面、元件、三語 i18n）
├── src-tauri/
│   ├── src/               Tauri 命令層（檔案、網路、下載、雲端存檔）
│   ├── crates/core/       gm-core 引擎：掃描 / 備份 / 還原 / 修改器 / 路徑解析
│   └── resources/         遊戲庫 database.db、修改器目錄、7-Zip
├── scripts/
│   ├── pcgw/              PCGamingWiki 採集管道
│   ├── zh-names/          中文名補全（含繁體、日文通道）
│   ├── db/                發布庫匯出與校驗
│   └── preflight.py       發布前合規自檢
└── docs/                  資料來源總表、資料庫報告
```

## 路線圖

- [x] <img src="public/icons/save.svg" width="18" align="texttop" alt=""> **存檔管理** — 掃描 / 備份 / 還原 / 自動備份（v0.1.0）
- [x] <img src="public/icons/trainer.svg" width="18" align="texttop" alt=""> **修改器** — 目錄搜尋、下載安裝、啟動與更新（v0.2.0）
- [x] **視覺與多來源** — 介面重做、封面鏈、多來源摺疊（v0.4.0）
- [x] **資料自主與三語** — 自採資料庫、雲端存檔、簡繁英介面與遊戲名（v0.5.0）
- [x] **多平台掃描與雲端備份**（v0.6.0）
- [ ] <img src="public/icons/mod.svg" width="18" align="texttop" alt=""> **MOD** — 安裝、版本管理與衝突排查

## 授權

<img src="public/icons/about.svg" width="22" height="22" align="texttop" alt=""> 本專案程式碼以 **GPL-3.0-only** 授權（見 [LICENSE](LICENSE)）。

### 資料來源

| 資料 | 來源 | 授權 |
|---|---|---|
| 遊戲目錄、存檔路徑 | [PCGamingWiki](https://www.pcgamingwiki.com) 社群（自採管道增量同步） | CC BY-NC-SA（署名-非商業性使用-相同方式共享） |
| 遊戲名 | Steam、小黑盒及已核實的原平台名稱 | 各歸原作者 |
| 修改器目錄 | [風靈月影](https://flingtrainer.com)、歷史歸檔及小幸 | 版權歸原作者，僅收錄目錄資訊 |
| 遊戲封面 | Steam CDN / 本機快取 / SteamGridDB（可選） | 各歸屬原平台 |

**資料庫僅限非商業用途。** 商業專案需更換資料來源或取得授權。

修改器軟體本體由風靈月影官方分發，本應用僅提供下載與管理，**不修改、不再分發**任何修改器檔案。
小幸來源同理——只開啟其官網 / 網盤頁面，不繞過任何授權或付費機制。

### 第三方元件

安裝包內附帶 **7-Zip**（`resources/bin/7z.exe`、`7z.dll`），用於解壓縮修改器壓縮包。
版權歸 Igor Pavlov 所有，主體為 GNU LGPL，`7z.dll` 部分程式碼另含 unRAR 限制與 BSD 條款。
完整許可見 [`src-tauri/resources/bin/LICENSE-7zip.txt`](src-tauri/resources/bin/LICENSE-7zip.txt)，
原始碼可從 <https://www.7-zip.org/source.html> 取得。

其他依賴（Tauri、React、Radix UI、Lucide 等）均為 MIT / Apache-2.0 / ISC 許可，
與 GPL-3.0 相容，各自版權與許可隨依賴套件分發。

### 與引用方無關

本專案為個人開源專案，與 PCGamingWiki、風靈月影（FLiNG）、小幸均**無隸屬、合作或授權關係**，
也未獲得其背書。應用名稱、圖示與上述任何一方無關。

### 使用須知

修改器功能僅面向**單人遊戲**。在多人連線遊戲中使用修改器可能違反該遊戲的服務條款，
導致封號或其他處罰，風險由使用者自行承擔。本應用不提供任何繞過反作弊、線上驗證或付費授權的能力。

存檔備份 / 還原會讀寫遊戲目錄下的檔案，請在操作前自行確認目標路徑。因誤操作、
第三方修改器或遊戲更新導致的資料遺失，本專案不承擔責任。

## 開發

```bash
cd src-tauri
cargo test --workspace     # 引擎與命令層單元測試
cargo clippy --workspace   # 靜態檢查
```

發布前自檢（憑證、個人路徑、超大檔案、違規措辭）：

```bash
python scripts/preflight.py
```

資料來源與採集方式的完整說明見 [docs/data-sources.md](docs/data-sources.md)。
