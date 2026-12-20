# Release & Setup Versioning Guide

This guide explains how **WynxExp** and its **Setup Wizard** are versioned, built, verified, and published to GitHub Releases.

---

## 1. Versioned Setup Wizard Architecture

The workspace root [Cargo.toml](../Cargo.toml) (`[workspace.package] version`) acts as the **single source of truth**:

- **`crates/wynx-app/build.rs`** embeds `CARGO_PKG_VERSION` into `WynxExp.exe`'s Win32 `VERSIONINFO` (`FileVersion` & `ProductVersion`).
- **`crates/wynx-setup/build.rs`** embeds `CARGO_PKG_VERSION` into the setup executable's Win32 `VERSIONINFO` (`FileVersion`, `ProductVersion`, `OriginalFilename`) and Win32 application manifest (`<assemblyIdentity version="...">`).
- **`crates/wynx-setup/src/main.rs`** reads `env!("CARGO_PKG_VERSION")` at compile time for the window title (`WynxExp vX.Y.Z Setup`), welcome/completion text, and Windows `Apps & Features` `DisplayVersion` registry key.
- **`scripts/build-release.ps1`** reads the version from `Cargo.toml` and packages distinct versioned release assets under `dist\WynxExp-<version>-win64\`:
  - **`WynxExpSetup-v<version>-win64.exe`** — Self-contained versioned installer & uninstaller
  - **`WynxExp-<version>-win64-Portable.zip`** — Standalone portable package
  - **`SHA256SUMS.txt`** — SHA-256 verification manifest

---

## 2. Cutting a New Versioned Release

### Step 1: Bump Version Numbers
Run the helper script with the new `MAJOR.MINOR.PATCH` version:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\bump-version.ps1 -Version 1.1.0
```

This updates `Cargo.toml` (`[workspace.package] version`) and `installer/WynxExp.iss` (`MyAppVersion`).

### Step 2: Update Documentation & Changelog
Add a release section in [CHANGELOG.md](../CHANGELOG.md) summarizing changes to both **WynxExp** and the **Setup Wizard**.

### Step 3: Run Workspace Tests
```powershell
cargo test --workspace --locked
```

### Step 4: Build Release & Versioned Setup Wizard
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-release.ps1
```

(Pass `-Offline` if building in an air-gapped/sandboxed environment.)

Verify generated files inside `dist\WynxExp-<version>-win64\`:
- `WynxExpSetup-v<version>-win64.exe`
- `WynxExp-<version>-win64-Portable.zip`
- `SHA256SUMS.txt`

---

## 3. Uploading the Latest Release to GitHub

1. **Commit and push the version bump & tag:**
   ```powershell
   git add Cargo.toml Cargo.lock CHANGELOG.md installer/WynxExp.iss
   git commit -m "chore(release): prepare v1.1.0"
   git tag -a v1.1.0 -m "WynxExp v1.1.0"
   git push origin main --tags
   ```

2. **Publish via GitHub CLI (`gh`)** *(recommended)*:
   ```powershell
   gh release create v1.1.0 `
     .\dist\WynxExp-1.1.0-win64\WynxExpSetup-v1.1.0-win64.exe `
     .\dist\WynxExp-1.1.0-win64\WynxExp-1.1.0-win64-Portable.zip `
     .\dist\WynxExp-1.1.0-win64\SHA256SUMS.txt `
     --title "WynxExp v1.1.0" `
     --notes-file CHANGELOG.md
   ```
   *(Or use `--generate-notes` / paste the relevant release notes section from `CHANGELOG.md`.)*

3. **Or publish via GitHub Web UI:**
   - Open your repository on GitHub -> click **Releases** -> **Draft a new release**.
   - Click **Choose a tag** -> select or create **`v1.1.0`** (matching `[workspace.package] version`).
   - Set **Release title** to `WynxExp v1.1.0` and paste notes from `CHANGELOG.md`.
   - Drag and drop all three assets from `dist\WynxExp-1.1.0-win64\`:
     1. `WynxExpSetup-v1.1.0-win64.exe`
     2. `WynxExp-1.1.0-win64-Portable.zip`
     3. `SHA256SUMS.txt`
   - Ensure **Set as the latest release** is checked and click **Publish release**.
