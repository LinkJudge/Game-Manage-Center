# 遊戲管理中心

[简体中文](README.md) · [English](README.en.md)

遊戲管理中心是一款 Windows 64 位元桌面應用程式，用來尋找、備份及還原遊戲存檔，也可以管理修改器。

## 功能

- 辨識 Steam、Epic、GOG、Ubisoft Connect、EA app 和 Xbox 等平台的本機遊戲，可依已安裝的平台篩選。已安裝的遊戲即使沒有存檔也會顯示。
- 備份及還原存檔與設定檔，支援批次操作、自動備份和自訂路徑。深度掃描可找出解除安裝後留下的存檔。
- 依遊戲搜尋、安裝及管理修改器。設定 WebDAV 後，可手動上傳、查看及下載存檔與修改器備份。
- 支援簡體中文、繁體中文及英文，以及淺色與深色主題。MOD 管理入口預留。

## 安裝與建置

在 [Releases](https://github.com/LinkJudge/Game-Manage-Center/releases) 下載安裝程式，支援 Windows 10 和 Windows 11 x64。

從原始碼建置需要 Node.js 20.19+ 或 22.12+、Rust、Visual Studio C++ 建置工具和 Python 3.10+。先將對應版本的 `gm-database.db` 放到 `src-tauri/resources/database.db`，再執行以下命令。

```powershell
npm ci
python scripts/db/make_release_db.py --check
npm run tauri build
```

開發時使用 `npm run tauri dev`。建置會產生 NSIS 安裝程式。

## 資料與授權

0.6.0 內建目錄收錄 **52,182 款遊戲**，其中 **14,234 款**有 Windows 存檔或設定檔的路徑規則。是否找到檔案取決於遊戲版本和本機實際路徑。[資料來源](docs/data-sources.md)

程式碼採用 [GPL-3.0-only](LICENSE)。目錄與路徑取自 PCGamingWiki，依 CC BY-NC-SA 使用。資料庫僅供非商業用途。修改器及封面歸各自作者或平台所有，修改器功能以單人遊戲為對象。安裝程式附帶 [7-Zip 授權](src-tauri/resources/bin/LICENSE-7zip.txt)。
