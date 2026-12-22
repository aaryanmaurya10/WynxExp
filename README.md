# WynxExp

> **GitHub Repository Description (copy into your repository's "About" field):**
> High-performance Windows File Explorer in Rust with NTFS MFT/USN instant search, non-blocking Tokio/Win32 CRUD, cross-app OLE drag-and-drop, and a GPU-accelerated `wgpu` Liquid Glass UI.

[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20(x64)-0078D4?logo=windows)](https://www.microsoft.com/windows)
[![Language](https://img.shields.io/badge/rust-2024%20edition-orange?logo=rust)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)

**WynxExp** is a native Windows desktop file manager engineered in Rust for sub-10ms system-wide file search, fluid 60–120+ FPS virtualized browsing, and hardware-accelerated optical glassmorphism.

---

## Key Capabilities

- **NTFS MFT & Real-Time USN Search Engine:**
  - Directly reads NTFS Master File Tables (`FSCTL_ENUM_USN_DATA`) and monitors live filesystem mutations via the USN Change Journal (`FSCTL_READ_USN_JOURNAL`).
  - Automatic parallel `jwalk` + `ReadDirectoryChangesW` fallback for unprivileged runs, FAT32/exFAT drives, USB storage, and network shares.
  - Structure-of-Arrays (SoA) arena, 64-bit character-presence bitmask, trigram prefiltering, `rayon` parallelism, and `nucleo-matcher` fuzzy ranking supporting `ext:`, `in:`, `type:`, `fuzzy:`, and `regex:` queries.
- **USB Hot-Plug Detection & Incremental Indexing:**
  - Listens for Win32 `WM_DEVICECHANGE` arrival/removal notifications and volume mask updates so newly attached USB drives appear immediately in the sidebar and are indexed incrementally without restarting.
- **Non-Blocking Native Windows Operations:**
  - Asynchronous `tokio` worker queues paired with Win32 `IFileOperation`, native Recycle Bin & permanent delete confirmations, Undo/Redo operation stack, "Open with..." system dialog (`SHOpenWithDialog`), and Shell Properties.
  - Cross-application Windows clipboard (`CF_HDROP` + `Preferred DropEffect`) and external OLE `DoDragDrop` so files copy, cut, paste, and drag smoothly between WynxExp, Windows Explorer, WhatsApp, Discord, browsers, and Desktop.
  - Built-in archive compression and extraction (`.zip`, `.7z`, `.tar`, `.tar.gz`, `.tar.zst`, `.tar.xz`, `.tar.bz2`).
- **GPU-Accelerated Liquid Glass UI (`wgpu` + WGSL):**
  - Multi-layer Kawase downsampled backdrop blur pyramid, SDF rounded-bevel edge refraction, subtle chromatic edge dispersion, DWM Acrylic/Mica/MicaAlt integration, and animated dual-shade **Glowing Gradient Borders**.
  - Browser-style multi-tab workspace, 8 explorer view styles (**Extra large / Large / Medium / Small icons**, **List**, **Details**, **Tiles**, **Content**), centered blurred **Spotlight Finder** (`Ctrl+F`), toolbar **Refresh** control, resizable Locations/Quick Access/Drives sidebar and Inspector pane, Home Quick Access drag-to-pin & Recent Files, `MB4`/`MB5` history navigation, hidden-files quick toggle (`Ctrl+H`), zoom scaling (`Ctrl++`/`-`/`0` & `Ctrl+Wheel`), and a dedicated `wynx://options` settings tab persisted to `%APPDATA%\WynxExp\config.toml`.
- **100% Local & Privacy-First:**
  - Zero telemetry, zero analytics, and zero background network communication. See [PRIVACY_POLICY.txt](docs/PRIVACY_POLICY.txt).

---

## Workspace Architecture

| Crate | Responsibility |
| :--- | :--- |
| [`wynx-core`](crates/wynx-core) | Shared domain models, TOML appearance/home configuration, wallpaper accent extraction, structured search query parser, and Named Pipe IPC framing. |
| [`wynx-indexer`](crates/wynx-indexer) | NTFS MFT/USN scanner & watcher, `jwalk`/`notify` fallback, incremental volume mount/unmount indexing, SoA UTF-8 filename arena, trigram inverted index, and parallel query engine. |
| [`wynx-service`](crates/wynx-service) | Optional elevated Windows Service (`WynxExpIndexer`) serving index queries to unprivileged UI clients over an ACL-protected Named Pipe (`\\.\pipe\wynxexp-indexer`). |
| [`wynx-cli`](crates/wynx-cli) | Diagnostic and benchmark CLI (`scan`, `stats`, `query`, `repl`) supporting both standalone indexing and service IPC queries. |
| [`wynx-fs`](crates/wynx-fs) | Non-blocking directory enumeration, virtualized icon/thumbnail cache (`SHGetFileInfoW`), `IFileOperation` CRUD workers, Undo/Redo stack, and archive compression/expansion. |
| [`wynx-gfx`](crates/wynx-gfx) | `wgpu` rendering pipeline, multi-pass WGSL blur & optical glass displacement shaders, SDF vector glyph renderer, icon atlas, and Win32 DWM/`WM_NCHITTEST`/`WM_DEVICECHANGE` window integration. |
| [`wynx-ui`](crates/wynx-ui) | Retained UI state (`ExplorerState`), tab manager, responsive layout geometry, theme/palette resolution, main chrome/file view, and dedicated Options view. |
| [`wynx-app`](crates/wynx-app) | Native desktop application entrypoint (`WynxExp.exe`), `winit` event loop, OS clipboard (`CF_HDROP`), OLE `DoDragDrop`, volume hot-plug monitor, and search bridge. |
| [`wynx-setup`](crates/wynx-setup) | Self-contained versioned Win32 installer and uninstaller (`WynxExpSetup-v<version>-win64.exe`) with compressed embedded payload, silent mode, and `Apps & Features` integration. |

---

## Documentation

- **[User & Operations Guide](docs/USER_GUIDE.md)** — Full manual covering installation, navigation, search syntax, cross-app drag-and-drop, archives, glass customization, configuration keys, and shortcuts.
- **[Release & Setup Versioning Guide](docs/RELEASING.md)** — How to bump versions, build versioned setup wizards (`WynxExpSetup-vX.Y.Z-win64.exe`), verify checksums, and publish GitHub Releases.
- **[Changelog](CHANGELOG.md)** — Version history for WynxExp and the Setup Wizard.
- **Legal:** [LICENSE](LICENSE) · [TERMS_AND_CONDITIONS.txt](docs/TERMS_AND_CONDITIONS.txt) · [PRIVACY_POLICY.txt](docs/PRIVACY_POLICY.txt)

---

## Getting Started

### Option 1: Install Prebuilt Release (End Users)

1. Download the latest **`WynxExpSetup-v<version>-win64.exe`** (or the Portable ZIP) from the [Releases](https://github.com/aaryanmaurya10/WynxExp/releases) page.
2. Run the setup wizard, review the Terms & Conditions and Privacy Policy, choose your install location, and launch **WynxExp**.

### Option 2: Build from Source (Developers)

**Prerequisites:**
- Windows 10 (1903+) or Windows 11 (x64) with DirectX 12 or Vulkan GPU drivers
- [Rust Toolchain](https://rustup.rs/) (stable, Rust 2024 edition)
- Optional: MinGW-w64 `windres` (if available on `PATH` or `C:\ProgramData\mingw64\mingw64\bin\windres.exe`) to embed `.exe` icons and `VERSIONINFO` resources

```powershell
# Run the full workspace test suite
cargo test --workspace

# Run WynxExp directly in release mode
cargo run --release -p wynx-app

# Build the versioned setup wizard and portable release bundle into dist\
powershell -ExecutionPolicy Bypass -File .\scripts\build-release.ps1
```

### Optional: Elevated Search Broker & CLI

```powershell
# Terminal 1 (Administrator PowerShell) — full NTFS MFT/USN indexing service:
cargo run --release -p wynx-service -- console

# Terminal 2 (Standard User PowerShell) — query CLI:
cargo run --release -p wynx-cli -- stats
cargo run --release -p wynx-cli -- query "ext:rs,toml glass"
```

---

## Author & License

Created and maintained by **Aaryan Maurya** ([@aaryanmaurya10](https://github.com/aaryanmaurya10)) · Official Repository: [aaryanmaurya10/WynxExp](https://github.com/aaryanmaurya10/WynxExp)

Dual-licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0) or [MIT License](http://opensource.org/licenses/MIT), at your option. See [LICENSE](LICENSE).
