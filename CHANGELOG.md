# Changelog

All notable changes to **WynxExp** (by **Aaryan Maurya** / [@aaryanmaurya10](https://github.com/aaryanmaurya10)) and the **WynxExp Setup Wizard** are documented in this file.

## [1.0.1] — 2026-12-22

### Setup Wizard (`WynxExpSetup-v1.0.1-win64.exe`)
- Updated setup wizard version metadata (`1.0.1`), installer payload, `VERSIONINFO`, and legal document headers (`Terms & Conditions`, `Privacy Policy`).

### Application (`WynxExp.exe`)
- **Fixed Drag & Drop (Internal, External & Quick Access):** Resolved drop targets before clearing drag state on mouse release/drop, prevented borderless window edge jitter from hijacking internal drags into external OLE drags, and fixed dropping folders onto **Quick Access** / **Home** in the sidebar to pin them reliably with a glowing drop-zone highlight.
- **Unified Date Sorting (`Sort by Date`):** Sorting by modification date now compares files and folders together strictly by timestamp (`modified_unix_ms` descending) instead of keeping folders pinned above files.
- **Navigation Refresh Button:** Added a dedicated circular **Refresh** vector icon button directly inside the top-left Navigation capsule alongside **Back**, **Forward**, and **Up**.
- **8 Explorer View Styles (`Tiles`, `Content`, Icon Grids, `List`, `Details`):** Added a Liquid Glass **View** dropdown menu in the Action Dock supporting **Extra large icons**, **Large icons**, **Medium icons**, **Small icons**, **List**, **Details**, **Tiles**, and **Content** — persisted cleanly in `config.toml`.
- **Spotlight-Style Centered Finder & Whole-Drive Search:** Replaced the top-right search box with a single **Search** icon button; clicking it (or pressing `Ctrl+F`) opens a centered, frosted-glass Finder card (no refractive distortion) over a very light background blur with `Ctrl+A` / `Shift+Arrow`/`Home`/`End` selection, `Ctrl+C`/`X`/`V`, click-outside/`Esc` dismissal, lock-free staging index merges, and full-drive startup/live indexing across all mounted drives (`C:\`, `D:\`, etc.).
- **Reliable Settings Persistence (`config.toml`):** Hardened atomic config saving/loading with Windows write fallback, UTF-8 BOM & per-section TOML recovery, `show_inspector` persistence, and guaranteed shutdown/unfocus flushes so Options stay saved across restarts.

## [1.0.0] — 2026-12-20

### Setup Wizard (`WynxExpSetup-v1.0.0-win64.exe`)
- Introduced strict semantic versioning across the setup wizard filename (`WynxExpSetup-v<version>-win64.exe`), Win32 `VERSIONINFO` resource, application manifest, wizard window/header title, and Windows `Apps & Features` `DisplayVersion`.
- Self-contained zstd-compressed payload extraction, interactive DPI-aware Win32 UI, `--silent` and `--dir <path>` automation flags, `--uninstall` / `--uninstall --quiet` support with optional `%APPDATA%\WynxExp` cleanup, and full Terms & Conditions + Privacy Policy viewer.

### Application (`WynxExp.exe`)
- NTFS Master File Table (MFT) + live USN Change Journal indexer with parallel `jwalk` + `ReadDirectoryChangesW` fallback and optional elevated Windows Service (`WynxExpIndexer`).
- Real-time USB drive hot-plug detection (`WM_DEVICECHANGE` + volume monitor) with automatic sidebar drive refresh and incremental index updates.
- GPU-accelerated `wgpu` Liquid Glass renderer with DWM Mica/Acrylic backdrop, Kawase blur pyramid, SDF edge refraction, 14 color palettes, custom wallpaper accent matching, and animated dual-shade Glowing Gradient Borders.
- Multi-tab browsing, resizable Locations/Quick Access/Drives sidebar and Inspector, distinct `Downloads` and `Documents` vector logos, `MB4`/`MB5` Back/Forward mouse navigation, zoom scaling (`Ctrl++`/`-`/`0` & `Ctrl+Wheel`), and quick Show/Hide Hidden Files toggle (`Ctrl+H`, Action Dock button, and Context Menu).
- Non-blocking `tokio` + Win32 `IFileOperation` CRUD with Undo/Redo, multi-format archive compression/extraction (`.zip`, `.7z`, `.tar`, `.tar.gz`, `.tar.zst`, `.tar.xz`, `.tar.bz2`), cross-app `CF_HDROP` clipboard, and external OLE `DoDragDrop` support.
