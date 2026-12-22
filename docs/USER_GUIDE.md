# WynxExp User & Operations Manual

**Product:** WynxExp  
**Version:** 1.0.1  
**Author:** Aaryan Maurya ([@aaryanmaurya10](https://github.com/aaryanmaurya10))  
**Repository:** https://github.com/aaryanmaurya10/WynxExp  
**Platform:** Microsoft Windows 10 / Windows 11 (x64)

---

## 1. Overview & System Requirements

**WynxExp** is an offline, GPU-accelerated Windows file manager combining direct NTFS Master File Table indexing, non-blocking asynchronous filesystem operations, native Windows Shell integration, and a configurable Liquid Glass user interface.

### Minimum Requirements
- **Operating System:** Windows 10 (64-bit) or Windows 11 (64-bit)
- **Graphics:** DirectX 12 or Vulkan-capable GPU (integrated or discrete); automatic fallback switches to reduced transparency if sustained frame times exceed target latency
- **Storage:** ~20 MB free disk space
- **Permissions:** Standard user account for normal browsing, file CRUD, and local profile indexing; Administrator privileges are optional and only required for raw NTFS MFT/USN scanning via `wynx-service` or `wynx-cli`

---

## 2. Installation & Uninstallation

### 2.1 Interactive Setup Wizard
1. Launch **`WynxExpSetup-v<version>-win64.exe`**.
2. On the **Welcome** step, review the overview and click **Next >**.
3. On the **Legal Review** step, switch between **Terms & Conditions** and **Privacy Policy**, review both documents, check **I have read and agree to the Terms & Conditions and Privacy Policy**, and click **Next >**.
4. Choose your destination directory (default: `%LOCALAPPDATA%\Programs\WynxExp`) and optional desktop/Start Menu shortcuts or user `PATH` registration, then click **Install**.
5. Once complete, click **Finish** to launch WynxExp.

### 2.2 Unattended / CLI Setup & Removal
The versioned setup executable supports scripted deployment and cleanup:

```powershell
# Silent install to default directory (%LOCALAPPDATA%\Programs\WynxExp)
.\WynxExpSetup-v1.0.1-win64.exe --silent

# Silent install to a custom folder
.\WynxExpSetup-v1.0.1-win64.exe --silent --dir "D:\Apps\WynxExp"

# Interactive uninstall (also registered in Windows Settings -> Apps)
"$env:LOCALAPPDATA\Programs\WynxExp\WynxExpSetup.exe" --uninstall

# Silent uninstall
"$env:LOCALAPPDATA\Programs\WynxExp\WynxExpSetup.exe" --uninstall --quiet
```

### 2.3 Portable Usage
Extract **`WynxExp-<version>-win64-Portable.zip`** into any folder and run `WynxExp.exe`. User configuration (`config.toml`) is still stored cleanly per user under `%APPDATA%\WynxExp\config.toml`.

---

## 3. Navigation, Tabs & Workspace Layout

### 3.1 Multi-Tab Interface
- **Open New Tab:** Click `+` in the tab bar, press `Ctrl+T`, or **Middle-Click** any folder, drive, or sidebar location.
- **Switch Tabs:** Click a tab, or press `Ctrl+Tab` / `Ctrl+Shift+Tab`.
- **Close Tab:** Click a tab's close button, press `Ctrl+W`, or **Middle-Click** a tab. Each tab preserves its own back/forward navigation history, filter, sort order, and scroll position.

### 3.2 Address Bar & History Navigation
- **Breadcrumb Bar:** Click any path segment to jump straight to that ancestor directory.
- **Direct Path Editing (`Ctrl+L` or `Alt+D`):** Opens the inline path editor. Supports drive roots (`C:`), environment home shorthands (`~`, `~\Downloads`), and built-in virtual views (`home`, `recycle bin`, `options`).
- **Back / Forward / Up / Refresh Navigation:** Use the toolbar `<`, `>`, `^`, and circular `⟳` Refresh buttons inside the top-left Navigation capsule, press **`F5` / `Ctrl+R`** to reload directories if external changes occur, or use mouse side buttons **`MB4` (Previous)** and **`MB5` (Next)**.

### 3.3 View Styles (`Extra large icons` to `Tiles` & `Content`)
Click the **VIEW** button in the top Action Dock to choose from 8 Windows-style layouts:
- **Extra large icons**, **Large icons**, **Medium icons**, **Small icons** — Scalable responsive grids driven by your **Icon Zoom** (`Ctrl++`/`-`/`0`).
- **List** — Compact multi-column vertical/horizontal flow.
- **Details** — Virtualized full-width columns (*Name*, *Kind*, *Size*, *Modified*) with unified **Sort by Date** (interleaves files and folders chronologically) and `Ctrl+H` hidden toggle.
- **Tiles** — Two-line horizontal cards showing large icons, filename, type, and size.
- **Content** — Rich single-column content rows showing preview icon, name, path/type, size, and timestamp.

### 3.4 Resizable Sidebar & Inspector
Drag the vertical dividers on either edge of the window to resize the left **Sidebar** and right **Inspector** pane. Widths are persisted automatically in `config.toml`.

- **Locations:** Quick links to **Home**, **Desktop**, **Downloads** (down-arrow tray glyph), **Documents** (folded document glyph), **Pictures**, and **Recycle Bin**.
- **Quick Access:** Folders pinned from anywhere in WynxExp appear both in the Home view and under **Quick Access** in the sidebar. You can also drag a folder directly onto Quick Access to pin it.
- **Drives & Automatic USB Hot-Plug:** Mounted internal, network, and external USB drives appear under **Drives**. Plugging in or disconnecting a USB drive updates the **Drives** list automatically and triggers an incremental background index update without restarting WynxExp. If the active tab was inside a removed drive, WynxExp safely returns to **Home**.
- **Inspector (`Ctrl+I`):** Displays preview thumbnails/icons, item type, size, modification timestamp, and Win32 attributes (`Hidden`, `System`, `Read-only`).

---

## 4. Searching Files (Spotlight Finder Overlay)

Click the **Search** magnifying-glass icon in the top-right toolbar or press **`Ctrl+F`** to open the centered frosted-glass **Spotlight Finder** overlay with a light background defocus:
- Type to search millions of indexed files in real time across mounted volumes.
- Edit smoothly with **`Ctrl+A`** (select all text), **`Shift+Arrows` / `Shift+Home` / `Shift+End`** (range selection), **`Ctrl+Arrows`** (word navigation), and **`Ctrl+C` / `Ctrl+X` / `Ctrl+V`**.
- Click any live result to open it directly, press **`Enter`** to apply results into the main explorer view, or click **anywhere outside** the Finder card (or press **`Esc`**) to dismiss smoothly.

### Supported Query Operators
| Operator | Meaning | Example |
| :--- | :--- | :--- |
| *(plain terms)* | Substring / multi-token path & filename match | `invoice 2026` |
| `ext:` | Filter by one or more comma-separated extensions | `ext:rs,toml cargo` |
| `in:` | Restrict results to a directory prefix | `in:C:\Projects shader` |
| `type:` | Restrict to `file` or `dir` | `type:dir assets` |
| `fuzzy:` | Nucleo fuzzy subsequence matching | `fuzzy:wynxcfg` |
| `regex:` | Full regular-expression matching | `regex:^main_.*\.(rs\|wgsl)$` |

Press **`Esc`** or click outside the Finder overlay to close it without losing your current directory, or click the **`X`** clear button inside the input bar to reset the search filter.

---

## 5. File Operations, Clipboard, Drag & Drop & Archives

### 5.1 Standard Operations & Selection
- **Selection:** Click to select; `Ctrl+Click` toggles individual items; `Shift+Click` selects an entire range between anchor and target; `Ctrl+A` selects all items in the active folder.
- **Create:** Click **NEW** in the Action Dock or press `Ctrl+Shift+N` for a new folder; use the empty-space context menu for **New text file**.
- **Rename (`F2`):** Inline filename editing confirmed with `Enter`.
- **Delete (`Del` / `Shift+Del`):** Sends items to the Windows Recycle Bin (`Del`) or deletes permanently (`Shift+Del`) with an explicit confirmation prompt.
- **Undo / Redo (`Ctrl+Z` / `Ctrl+Y`):** Reverses or replays supported move, copy, rename, and delete actions via the operation queue.
- **Open With & Properties:** Right-click any item for **Open with...** (native Windows application picker), **Properties** (`Alt+Enter`), or **Share** (copies path & reveals item in Explorer).

### 5.2 Hidden Files Toggle (`Show / Hide Hidden Files`)
Toggle visibility of items marked with the Windows `Hidden` attribute using any of:
- Clicking the **`HIDDEN`** eye button on the top Action Dock
- Pressing **`Ctrl+H`**
- Right-clicking an empty area in the file pane and choosing **Show hidden files** / **Hide hidden files**
- Toggling **Show hidden files** under **Options -> Features**

### 5.3 Cross-Application Clipboard & External Drag-and-Drop
- **Cross-App Copy/Cut/Paste (`Ctrl+C`, `Ctrl+X`, `Ctrl+V`):** Mirrors selections to the native Windows clipboard (`CF_HDROP` + `Preferred DropEffect`). Files copied in WynxExp paste directly into WhatsApp, Discord, Windows Explorer, browsers, and email clients; files copied in external apps paste into any folder open in WynxExp.
- **In-App Drag & Drop:** Dragging within WynxExp moves files by default (`Ctrl+Drag` forces Copy); dropping onto a tab opens/targets that tab's folder; dropping onto **Recycle Bin** trashes items; dropping onto **Quick Access** pins them.
- **External Drag & Drop (`OLE DoDragDrop`):** Dragging selected items out past the WynxExp window edge hands off directly to Windows OLE drag-and-drop so you can drop files onto WhatsApp chats, Desktop, Windows Explorer, or web upload targets.
- **External Drops Into WynxExp:** Drag files from Windows Explorer or other apps directly onto WynxExp folders, tabs, **Quick Access**, or **Recycle Bin**.

### 5.4 Archive Compression & Extraction
- **Compress:** Select one or more items, click **ZIP** in the Action Dock or choose **Compress to...** in the context menu, type an archive name, and pick from `.zip`, `.7z`, `.tar.gz`, `.tar.zst`, `.tar.xz`, `.tar.bz2`, or `.tar`.
- **Extract:** Right-click any supported archive to **Extract here**, **Extract to subfolder (`EXPAND`)**, or **Extract to folder...**.

---

## 6. Appearance, Liquid Glass & Options (`wynx://options`)

Click **Options** in the toolbar or press `Ctrl+,` to open the dedicated **Options** tab (`wynx://options`). All settings save immediately to `%APPDATA%\WynxExp\config.toml`.

- **Appearance Tab:**
  - **Theme:** `Dark`, `Light`, or `System` (automatically follows Windows light/dark changes).
  - **Color Palettes & Custom Swatches:** Choose from 14 curated palettes (`Graphite`, `Sage`, `Amber`, `Crimson`, `Amethyst`, `Lagoon`, `Paper`, `Glacier`, `SolarGold`, `CyberMint`, `SakuraPeach`, `NeonMagenta`, `RoyalIndigo`, `SunsetCoral`) or customize Primary (`16` swatches), Secondary (`12` swatches), and Tint (`10` swatches) colors plus Accent Intensity.
  - **Window Backdrop:** `Mica`, `Acrylic`, `Mica Alt`, or `Off`.
- **Borders & Glass Tab:**
  - **Glowing Gradient Borders:** Enable/disable animated dual-shade GPU gradient borders, choose from `BorderGlowStyle` presets (`AccentBlend`, `PrismaticCyan`, `SolarFlare`, `AuroraEmerald`, `NeonOrchid`, `CrimsonEmber`, `FrostSilver`), and adjust Glow Intensity.
  - **Optical Glass Tuning:** Adjust Blur Radius, Glass Opacity, Edge Refraction, Specular Border, Chromatic Edge Dispersion, and Surface Contrast.
- **Background Tab:**
  - Choose built-in shader backdrops (`FlowingRibbons`, `FrostedWaves`, `MinimalMesh`, `SolidSurface`) or browse a **Custom Image** wallpaper with adjustable dim overlay and one-click **Auto-Match Accent from Background**.
- **Features & Performance Tab:**
  - Toggle **Show hidden files**, **Show file extensions**, **Use Recycle Bin by default**, **Confirm permanent delete**, **Action dock labels**, **Inspector pane**, **Reduced glass**, **Reduced motion**, and **Auto GPU fallback**, or adjust **Row Density** (`Compact`, `Comfortable`, `Spacious`) and **Icon Zoom** (`14–72 px`).

---

## 7. Complete Keyboard & Mouse Shortcut Reference

| Input | Action |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` | Open new tab / Close active tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Switch to next / previous open tab |
| `Middle-Click` (tab / folder / drive) | Close tab / Open target in new tab |
| `MB4` / `MB5` (mouse side buttons) | Navigate previous / next folder in history |
| `Ctrl+F` | Open centered Liquid Glass Spotlight Finder |
| `Ctrl+L` or `Alt+D` | Edit address bar path directly |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom icons & cards in / out / reset (`100%`) |
| `Ctrl+MouseWheel` | Smoothly zoom icons & Home cards |
| `Ctrl+H` | Toggle Show / Hide hidden files |
| `Ctrl+,` | Open or toggle the Options tab (`wynx://options`) |
| `Ctrl+I` | Toggle the right-hand Inspector pane |
| `Ctrl+K` | Open or close the Shortcuts modal |
| `Ctrl+A` / `Shift+Click` | Select all items / Select contiguous range |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste (in-app & cross-app OS clipboard) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo file operations |
| `Ctrl+Shift+N` | Create a new folder |
| `F2` / `F5` (or `Ctrl+R`) | Rename selected item / Refresh current folder |
| `Del` / `Shift+Del` | Send to Recycle Bin / Permanent delete |
| `Alt+Enter` | Open Windows Properties dialog |
| `Esc` | Cancel drag, close menus, clear search, or close dialogs |

---

## 8. Troubleshooting

- **Only user profile folders appear in Search:** Run `wynx-service` elevated (or run `wynx-cli` from an Administrator PowerShell) to index full system NTFS MFT records across all fixed drives; unprivileged sessions index `%USERPROFILE%` plus newly attached removable/USB drives via parallel fallback.
- **Visual stuttering on older GPUs:** Keep **Auto GPU fallback** enabled in **Options -> Features**, or enable **Reduced glass** / **Reduced motion**.
- **Resetting all settings:** Open **Options -> Features** and click **Reset**, or delete `%APPDATA%\WynxExp\config.toml` while WynxExp is closed.
