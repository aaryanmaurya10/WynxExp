# Changelog

All notable changes to **WynxExp** (by **Aaryan Maurya** / [@aaryanmaurya10](https://github.com/aaryanmaurya10)) and the **WynxExp Setup Wizard** are documented in this file.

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
