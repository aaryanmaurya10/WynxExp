use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
    #[default]
    System,
}

impl ThemeMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "System",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorPalettePreset {
    #[default]
    ObsidianCobalt,
    MidnightEmerald,
    RoseQuartz,
    FrostedAlabaster,
    CrimsonNoir,
    AmethystDusk,
    DeepLagoon,
    ArcticGlacier,
    SolarGold,
    CyberMint,
    SakuraPeach,
    NeonMagenta,
    RoyalIndigo,
    SunsetCoral,
    Custom,
}

impl ColorPalettePreset {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ObsidianCobalt => "Graphite",
            Self::MidnightEmerald => "Sage",
            Self::RoseQuartz => "Amber",
            Self::FrostedAlabaster => "Paper",
            Self::CrimsonNoir => "Crimson",
            Self::AmethystDusk => "Amethyst",
            Self::DeepLagoon => "Lagoon",
            Self::ArcticGlacier => "Glacier",
            Self::SolarGold => "Solar Gold",
            Self::CyberMint => "Cyber Mint",
            Self::SakuraPeach => "Sakura",
            Self::NeonMagenta => "Magenta",
            Self::RoyalIndigo => "Indigo",
            Self::SunsetCoral => "Coral",
            Self::Custom => "Custom",
        }
    }
}

/// Multi-shade gradient border glow presets rendered along glass rims and active frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BorderGlowStyle {
    #[default]
    AccentBlend,
    PrismaticCyan,
    SolarFlare,
    AuroraEmerald,
    NeonOrchid,
    CrimsonEmber,
    FrostSilver,
}

impl BorderGlowStyle {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AccentBlend => "Accent Dual",
            Self::PrismaticCyan => "Prismatic",
            Self::SolarFlare => "Solar Flare",
            Self::AuroraEmerald => "Aurora",
            Self::NeonOrchid => "Neon Orchid",
            Self::CrimsonEmber => "Crimson Ember",
            Self::FrostSilver => "Frost Silver",
        }
    }

    #[must_use]
    pub fn all() -> [Self; 7] {
        [
            Self::AccentBlend,
            Self::PrismaticCyan,
            Self::SolarFlare,
            Self::AuroraEmerald,
            Self::NeonOrchid,
            Self::CrimsonEmber,
            Self::FrostSilver,
        ]
    }

    #[must_use]
    pub fn colors(self, primary: [f32; 3], secondary: [f32; 3]) -> ([f32; 3], [f32; 3]) {
        match self {
            Self::AccentBlend => (primary, secondary),
            Self::PrismaticCyan => ([0.18, 0.78, 0.98], [0.46, 0.36, 0.98]),
            Self::SolarFlare => ([0.98, 0.76, 0.20], [0.96, 0.34, 0.24]),
            Self::AuroraEmerald => ([0.16, 0.92, 0.66], [0.14, 0.66, 0.94]),
            Self::NeonOrchid => ([0.96, 0.28, 0.74], [0.48, 0.32, 0.98]),
            Self::CrimsonEmber => ([0.96, 0.22, 0.32], [0.96, 0.62, 0.20]),
            Self::FrostSilver => ([0.88, 0.94, 1.00], [0.56, 0.70, 0.92]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackdropMode {
    #[default]
    Mica,
    Acrylic,
    MicaAlt,
    None,
}

impl BackdropMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mica => "Mica",
            Self::Acrylic => "Acrylic",
            Self::MicaAlt => "Mica Alt",
            Self::None => "Off",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackgroundStyle {
    #[default]
    SteppedWaves,
    AuroraMesh,
    ConstellationGrid,
    LiquidCaustics,
    CustomImage,
}

impl BackgroundStyle {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SteppedWaves => "Waves",
            Self::AuroraMesh => "Aurora",
            Self::ConstellationGrid => "Nodes",
            Self::LiquidCaustics => "Caustics",
            Self::CustomImage => "Image",
        }
    }

    #[must_use]
    pub fn style_id(self) -> f32 {
        match self {
            Self::SteppedWaves => 0.0,
            Self::AuroraMesh => 1.0,
            Self::ConstellationGrid => 2.0,
            Self::LiquidCaustics => 3.0,
            Self::CustomImage => 4.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RowDensity {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

impl RowDensity {
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Compact => Self::Standard,
            Self::Standard => Self::Comfortable,
            Self::Comfortable => Self::Compact,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Standard => "Standard",
            Self::Comfortable => "Comfy",
        }
    }

    #[must_use]
    pub fn padding_px(self) -> f32 {
        match self {
            Self::Compact => 10.0,
            Self::Standard => 16.0,
            Self::Comfortable => 24.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ViewMode {
    ExtraLargeIcons,
    LargeIcons,
    MediumIcons,
    SmallIcons,
    List,
    #[default]
    Details,
    Tiles,
    Content,
}

impl ViewMode {
    pub const ALL: [Self; 8] = [
        Self::ExtraLargeIcons,
        Self::LargeIcons,
        Self::MediumIcons,
        Self::SmallIcons,
        Self::List,
        Self::Details,
        Self::Tiles,
        Self::Content,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExtraLargeIcons => "Extra large icons",
            Self::LargeIcons => "Large icons",
            Self::MediumIcons => "Medium icons",
            Self::SmallIcons => "Small icons",
            Self::List => "List",
            Self::Details => "Details",
            Self::Tiles => "Tiles",
            Self::Content => "Content",
        }
    }

    #[must_use]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ExtraLargeIcons => "XL",
            Self::LargeIcons => "LG",
            Self::MediumIcons => "MD",
            Self::SmallIcons => "SM",
            Self::List => "LIST",
            Self::Details => "VIEW",
            Self::Tiles => "TILES",
            Self::Content => "CONTENT",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: ThemeMode,
    pub palette: ColorPalettePreset,
    pub backdrop: BackdropMode,
    pub background_style: BackgroundStyle,
    /// Optional custom wallpaper image path used when `background_style == CustomImage`.
    pub background_image: Option<PathBuf>,
    /// Darkening/scrim factor over custom background image (`0.0..=0.80`).
    pub background_image_dim: f32,
    /// Enables cursor-reactive animations, parallax, and click ripple effects on the background.
    pub interactive_background: bool,
    /// Automatically extracts harmonized primary/secondary accents when choosing a custom background image.
    pub auto_accent_from_background: bool,
    /// Primary UI accent color `[r, g, b]` in `0.0..=1.0`.
    pub accent_rgb: [f32; 3],
    /// Secondary UI accent color `[r, g, b]` in `0.0..=1.0` for dual-tone combinations.
    pub accent_secondary_rgb: [f32; 3],
    /// Accent intensity multiplier (`0.35..=1.60`).
    pub accent_intensity: f32,
    /// Infuses sculpted 3D wave crests with dual primary + secondary accent reflections.
    pub wave_accent_glow: bool,
    /// Uses accent color subtly on active chrome borders & dock highlights.
    pub accent_chrome_borders: bool,
    /// Renders multi-shade glowing gradient borders around glass surfaces and active cards.
    pub glowing_gradient_borders: bool,
    /// Shade pair used by glowing gradient borders.
    pub border_glow_style: BorderGlowStyle,
    /// Luminous strength of the gradient border glow (`0.20..=1.60`).
    pub border_glow_intensity: f32,
    /// Glass surface tint color `[r, g, b]` in `0.0..=1.0`.
    pub tint_rgb: [f32; 3],
    /// Contrast multiplier applied to refracted backdrop (`0.85..=1.35`).
    pub surface_contrast: f32,
    /// Dual-Kawase blur offset (`0.0..=2.5`).
    pub blur_radius: f32,
    /// Glass opacity (`0.15..=0.92`; lower = more translucent).
    pub opacity: f32,
    /// Edge bevel refractive displacement in pixels (`0.0..=32.0`).
    pub refraction_intensity: f32,
    /// Directional 1px specular rim brightness (`0.0..=0.90`).
    pub specular_brightness: f32,
    /// Edge RGB chromatic dispersion in pixels (`0.0..=4.0`).
    pub chromatic_aberration: f32,
    pub reduced_transparency: bool,
    pub reduced_motion: bool,
    pub auto_gpu_fallback: bool,
    /// Icon size in pixels (`16.0..=56.0`) adjusted via `Ctrl+` / `Ctrl-`.
    pub icon_size: f32,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            palette: ColorPalettePreset::ObsidianCobalt,
            backdrop: BackdropMode::Mica,
            background_style: BackgroundStyle::SteppedWaves,
            background_image: None,
            background_image_dim: 0.34,
            interactive_background: true,
            auto_accent_from_background: true,
            accent_rgb: [0.23, 0.51, 0.96],
            accent_secondary_rgb: [0.54, 0.36, 0.96],
            accent_intensity: 1.0,
            wave_accent_glow: true,
            accent_chrome_borders: true,
            glowing_gradient_borders: true,
            border_glow_style: BorderGlowStyle::AccentBlend,
            border_glow_intensity: 0.78,
            tint_rgb: [0.10, 0.10, 0.11],
            surface_contrast: 1.03,
            blur_radius: 1.25,
            opacity: 0.72,
            refraction_intensity: 14.0,
            specular_brightness: 0.24,
            chromatic_aberration: 1.1,
            reduced_transparency: false,
            reduced_motion: false,
            auto_gpu_fallback: true,
            icon_size: 20.0,
        }
    }
}

impl AppearanceConfig {
    #[must_use]
    pub fn is_dark(&self, system_is_dark: bool) -> bool {
        match self.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => system_is_dark,
        }
    }

    pub fn apply_preset(&mut self, preset: ColorPalettePreset) {
        self.palette = preset;
        match preset {
            ColorPalettePreset::ObsidianCobalt => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.23, 0.51, 0.96];
                self.accent_secondary_rgb = [0.54, 0.36, 0.96];
                self.tint_rgb = [0.10, 0.10, 0.11];
            }
            ColorPalettePreset::MidnightEmerald => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.30, 0.76, 0.54];
                self.accent_secondary_rgb = [0.18, 0.72, 0.84];
                self.tint_rgb = [0.09, 0.11, 0.10];
            }
            ColorPalettePreset::RoseQuartz => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.88, 0.56, 0.30];
                self.accent_secondary_rgb = [0.88, 0.32, 0.42];
                self.tint_rgb = [0.11, 0.10, 0.09];
            }
            ColorPalettePreset::FrostedAlabaster => {
                self.theme = ThemeMode::Light;
                self.accent_rgb = [0.15, 0.42, 0.88];
                self.accent_secondary_rgb = [0.46, 0.32, 0.88];
                self.tint_rgb = [0.96, 0.96, 0.97];
            }
            ColorPalettePreset::CrimsonNoir => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.92, 0.25, 0.31];
                self.accent_secondary_rgb = [0.96, 0.52, 0.26];
                self.tint_rgb = [0.11, 0.09, 0.10];
            }
            ColorPalettePreset::AmethystDusk => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.64, 0.42, 0.96];
                self.accent_secondary_rgb = [0.92, 0.40, 0.74];
                self.tint_rgb = [0.10, 0.09, 0.13];
            }
            ColorPalettePreset::DeepLagoon => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.14, 0.76, 0.84];
                self.accent_secondary_rgb = [0.24, 0.54, 0.96];
                self.tint_rgb = [0.08, 0.11, 0.13];
            }
            ColorPalettePreset::ArcticGlacier => {
                self.theme = ThemeMode::Light;
                self.accent_rgb = [0.12, 0.58, 0.72];
                self.accent_secondary_rgb = [0.23, 0.51, 0.96];
                self.tint_rgb = [0.92, 0.95, 0.98];
            }
            ColorPalettePreset::SolarGold => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.96, 0.72, 0.19];
                self.accent_secondary_rgb = [0.97, 0.42, 0.17];
                self.tint_rgb = [0.11, 0.10, 0.08];
            }
            ColorPalettePreset::CyberMint => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.13, 0.90, 0.66];
                self.accent_secondary_rgb = [0.16, 0.72, 0.96];
                self.tint_rgb = [0.07, 0.11, 0.12];
            }
            ColorPalettePreset::SakuraPeach => {
                self.theme = ThemeMode::Light;
                self.accent_rgb = [0.93, 0.36, 0.55];
                self.accent_secondary_rgb = [0.97, 0.62, 0.36];
                self.tint_rgb = [0.98, 0.94, 0.95];
            }
            ColorPalettePreset::NeonMagenta => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.92, 0.22, 0.66];
                self.accent_secondary_rgb = [0.43, 0.27, 1.00];
                self.tint_rgb = [0.11, 0.08, 0.13];
            }
            ColorPalettePreset::RoyalIndigo => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.35, 0.40, 0.95];
                self.accent_secondary_rgb = [0.28, 0.82, 0.80];
                self.tint_rgb = [0.09, 0.10, 0.15];
            }
            ColorPalettePreset::SunsetCoral => {
                self.theme = ThemeMode::Dark;
                self.accent_rgb = [0.98, 0.35, 0.28];
                self.accent_secondary_rgb = [0.96, 0.70, 0.22];
                self.tint_rgb = [0.12, 0.09, 0.09];
            }
            ColorPalettePreset::Custom => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeaturesConfig {
    /// Show hidden (`FILE_ATTRIBUTE_HIDDEN`) files and folders in listings.
    pub show_hidden: bool,
    /// Display file extensions inline in the file list view.
    pub show_extensions: bool,
    /// Send deleted items to the Windows Recycle Bin by default instead of permanent delete.
    pub use_recycle_bin: bool,
    /// Require confirmation before permanently deleting items.
    pub confirm_permanent_delete: bool,
    /// Show uppercase labels beneath icons in the centered Glass Navigation dock.
    pub show_dock_labels: bool,
    /// Show the right-hand Inspector preview pane.
    pub show_inspector: bool,
    /// Row vertical density.
    pub row_density: RowDensity,
    /// Active directory view style (icons, list, details, tiles, content).
    pub view_mode: ViewMode,
    /// Resizable Locations sidebar width in logical pixels.
    pub sidebar_width: f32,
    /// Resizable Inspector panel width in logical pixels.
    pub inspector_width: f32,
}

impl Default for FeaturesConfig {
    fn default() -> Self {
        Self {
            show_hidden: true,
            show_extensions: true,
            use_recycle_bin: true,
            confirm_permanent_delete: true,
            show_dock_labels: true,
            show_inspector: true,
            row_density: RowDensity::Standard,
            view_mode: ViewMode::Details,
            sidebar_width: 236.0,
            inspector_width: 272.0,
        }
    }
}

/// Sentinel virtual path representing the Home (Quick Access + Recent Files) landing view.
pub const HOME_SENTINEL: &str = "wynx://home";
/// Sentinel virtual path representing the dedicated Options / Customization tab.
pub const OPTIONS_SENTINEL: &str = "wynx://options";
/// Sentinel virtual path representing the Windows Recycle Bin view.
pub const RECYCLE_BIN_SENTINEL: &str = "shell:RecycleBinFolder";

#[must_use]
pub fn is_home_path(path: &Path) -> bool {
    path == Path::new(HOME_SENTINEL)
}

#[must_use]
pub fn is_options_path(path: &Path) -> bool {
    path == Path::new(OPTIONS_SENTINEL)
}

#[must_use]
pub fn is_recycle_bin_path(path: &Path) -> bool {
    path == Path::new(RECYCLE_BIN_SENTINEL)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentFileEntry {
    pub path: PathBuf,
    pub opened_unix_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HomeConfig {
    pub pinned: Vec<PathBuf>,
    pub pinned_initialized: bool,
    pub recent_files: Vec<RecentFileEntry>,
}

impl HomeConfig {
    pub const MAX_RECENT_FILES: usize = 24;

    #[must_use]
    pub fn is_pinned(&self, path: &Path) -> bool {
        self.pinned
            .iter()
            .any(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
    }

    /// Ensures `path` is pinned (no-op if already present). Returns `true` if newly added.
    pub fn ensure_pinned(&mut self, path: &Path) -> bool {
        self.pinned_initialized = true;
        if self.is_pinned(path) {
            false
        } else {
            self.pinned.push(path.to_path_buf());
            true
        }
    }

    /// Toggles pin state for `path` (folder or file). Returns `true` if now pinned.
    pub fn toggle_pin(&mut self, path: &Path) -> bool {
        self.pinned_initialized = true;
        if let Some(pos) = self
            .pinned
            .iter()
            .position(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        {
            self.pinned.remove(pos);
            false
        } else {
            self.pinned.push(path.to_path_buf());
            true
        }
    }

    /// Records a file opened in WynxExp (deduped, newest first, capped).
    pub fn record_recent_file(&mut self, path: &Path, opened_unix_ms: i64) {
        self.recent_files
            .retain(|r| !r.path.as_os_str().eq_ignore_ascii_case(path.as_os_str()));
        self.recent_files.insert(
            0,
            RecentFileEntry {
                path: path.to_path_buf(),
                opened_unix_ms,
            },
        );
        self.recent_files.truncate(Self::MAX_RECENT_FILES);
    }

    pub fn remove_recent_file(&mut self, path: &Path) {
        self.recent_files
            .retain(|r| !r.path.as_os_str().eq_ignore_ascii_case(path.as_os_str()));
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub appearance: AppearanceConfig,
    pub features: FeaturesConfig,
    pub home: HomeConfig,
}

impl AppConfig {
    #[must_use]
    pub fn config_path() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(appdata).join("WynxExp").join("config.toml");
        }
        if let Some(home) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return PathBuf::from(home)
                .join("AppData")
                .join("Roaming")
                .join("WynxExp")
                .join("config.toml");
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(local).join("WynxExp").join("config.toml");
        }
        PathBuf::from("wynxexp_config.toml")
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config {}", path.display()))?;
        let clean = raw.trim_start_matches('\u{FEFF}');
        if let Ok(parsed) = toml::from_str::<Self>(clean) {
            return Ok(parsed);
        }

        // Section-level recovery so one invalid or outdated key never discards all user options.
        let table: toml::Table = toml::from_str(clean)
            .with_context(|| format!("failed to parse TOML config {}", path.display()))?;
        let mut recovered = Self::default();
        if let Some(app_val) = table.get("appearance").cloned() {
            if let Ok(app) = app_val.try_into::<AppearanceConfig>() {
                recovered.appearance = app;
            }
        }
        if let Some(feat_val) = table.get("features").cloned() {
            if let Ok(feat) = feat_val.try_into::<FeaturesConfig>() {
                recovered.features = feat;
            }
        }
        if let Some(home_val) = table.get("home").cloned() {
            if let Ok(home) = home_val.try_into::<HomeConfig>() {
                recovered.home = home;
            }
        }
        Ok(recovered)
    }

    #[must_use]
    pub fn load_or_default() -> Self {
        Self::load_from(&Self::config_path()).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let text = toml::to_string_pretty(self).context("failed to serialize AppConfig to TOML")?;
        let tmp = path.with_extension("toml.tmp");
        if fs::write(&tmp, text.as_bytes()).is_ok() {
            if fs::rename(&tmp, path).is_ok() {
                return Ok(());
            }
            let _ = fs::remove_file(&tmp);
        }
        fs::write(path, text.as_bytes())
            .with_context(|| format!("failed to write config {}", path.display()))?;
        Ok(())
    }

    pub fn save_default(&self) -> Result<()> {
        self.save_to(&Self::config_path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_toml_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.appearance.apply_preset(ColorPalettePreset::AmethystDusk);
        cfg.appearance.blur_radius = 1.9;
        cfg.appearance.accent_intensity = 1.25;
        cfg.appearance.reduced_transparency = true;
        cfg.features.show_hidden = false;
        cfg.features.row_density = RowDensity::Comfortable;
        cfg.features.view_mode = ViewMode::Tiles;

        let tmp = std::env::temp_dir().join(format!("wynx_cfg_test_{}.toml", std::process::id()));
        cfg.save_to(&tmp).unwrap();
        let loaded = AppConfig::load_from(&tmp).unwrap();
        assert_eq!(loaded.appearance.palette, ColorPalettePreset::AmethystDusk);
        assert!((loaded.appearance.blur_radius - 1.9).abs() < 1e-5);
        assert!((loaded.appearance.accent_intensity - 1.25).abs() < 1e-5);
        assert!(loaded.appearance.reduced_transparency);
        assert!(!loaded.features.show_hidden);
        assert_eq!(loaded.features.row_density, RowDensity::Comfortable);
        assert_eq!(loaded.features.view_mode, ViewMode::Tiles);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn config_full_populated_roundtrip_preserves_every_option() {
        let mut cfg = AppConfig::default();
        cfg.appearance.theme = ThemeMode::Light;
        cfg.appearance.palette = ColorPalettePreset::Custom;
        cfg.appearance.backdrop = BackdropMode::Acrylic;
        cfg.appearance.background_style = BackgroundStyle::CustomImage;
        cfg.appearance.background_image = Some(PathBuf::from(r"C:\Wallpapers\hero.png"));
        cfg.appearance.accent_rgb = [0.91, 0.27, 0.55];
        cfg.appearance.accent_secondary_rgb = [0.18, 0.72, 0.94];
        cfg.appearance.glowing_gradient_borders = false;
        cfg.appearance.border_glow_style = BorderGlowStyle::AuroraEmerald;
        cfg.appearance.border_glow_intensity = 1.42;
        cfg.appearance.icon_size = 32.0;
        cfg.features.show_hidden = false;
        cfg.features.show_extensions = false;
        cfg.features.show_inspector = false;
        cfg.features.view_mode = ViewMode::Content;
        cfg.features.sidebar_width = 280.0;
        cfg.features.inspector_width = 320.0;
        cfg.home.ensure_pinned(Path::new(r"C:\Projects"));
        cfg.home
            .record_recent_file(Path::new(r"C:\Projects\notes.txt"), 123_456);

        let tmp = std::env::temp_dir().join(format!("wynx_full_cfg_{}.toml", std::process::id()));
        // Save twice to exercise overwriting an existing file on Windows.
        cfg.save_to(&tmp).unwrap();
        cfg.save_to(&tmp).unwrap();
        let loaded = AppConfig::load_from(&tmp).unwrap();
        assert_eq!(loaded, cfg);
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn home_pins_and_recent_files_behave_cleanly() {
        let mut home = HomeConfig::default();
        let dir_a = PathBuf::from("C:\\Projects");
        let file_b = PathBuf::from("C:\\Projects\\notes.txt");
        assert!(home.toggle_pin(&dir_a));
        assert!(home.toggle_pin(&file_b));
        assert!(home.is_pinned(&dir_a));
        assert!(!home.ensure_pinned(&dir_a));
        assert!(!home.toggle_pin(&dir_a));
        assert!(!home.is_pinned(&dir_a));

        home.record_recent_file(&file_b, 1000);
        home.record_recent_file(Path::new("C:\\Projects\\other.rs"), 2000);
        home.record_recent_file(&file_b, 3000);
        assert_eq!(home.recent_files.len(), 2);
        assert_eq!(home.recent_files[0].path, file_b);
        assert_eq!(home.recent_files[0].opened_unix_ms, 3000);
    }
}
