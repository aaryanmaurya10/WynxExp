use wynx_core::{BackdropMode, BackgroundStyle, BorderGlowStyle, ColorPalettePreset, ThemeMode};
use wynx_gfx::{FrameDrawList, RectInstance, TextSpan};

use crate::layout::UiLayoutRects;
use crate::state::{
    ExplorerState, HitAction, HitBox, OptionsTab, SettingAction, SliderKind, SliderTrack,
};
use crate::theme::ResolvedTheme;

const ACCENT_SWATCHES: [[f32; 3]; 16] = [
    [0.23, 0.51, 0.96], // Cobalt
    [0.14, 0.76, 0.84], // Cyan
    [0.13, 0.90, 0.66], // Cyber Mint
    [0.30, 0.76, 0.54], // Sage
    [0.96, 0.72, 0.19], // Solar Gold
    [0.88, 0.56, 0.30], // Amber
    [0.98, 0.35, 0.28], // Sunset Coral
    [0.92, 0.25, 0.31], // Crimson
    [0.93, 0.36, 0.55], // Sakura
    [0.92, 0.22, 0.66], // Neon Magenta
    [0.64, 0.42, 0.96], // Amethyst
    [0.35, 0.40, 0.95], // Royal Indigo
    [0.12, 0.58, 0.72], // Arctic Teal
    [0.56, 0.62, 0.72], // Steel
    [0.84, 0.88, 0.94], // Frost White
    [0.98, 0.58, 0.22], // Tangerine
];

const SECONDARY_SWATCHES: [[f32; 3]; 12] = [
    [0.54, 0.36, 0.96], // Electric Violet
    [0.18, 0.72, 0.84], // Teal Cyan
    [0.16, 0.72, 0.96], // Sky Azure
    [0.30, 0.82, 0.64], // Seafoam
    [0.96, 0.70, 0.22], // Warm Gold
    [0.97, 0.42, 0.17], // Solar Orange
    [0.96, 0.52, 0.26], // Sunset Peach
    [0.88, 0.32, 0.42], // Ruby Rose
    [0.92, 0.40, 0.74], // Orchid Pink
    [0.43, 0.27, 1.00], // Deep UV
    [0.28, 0.82, 0.80], // Aqua Glow
    [0.74, 0.78, 0.86], // Silver Mist
];

const TINT_SWATCHES: [[f32; 3]; 10] = [
    [0.10, 0.10, 0.11], // Obsidian
    [0.09, 0.11, 0.15], // Slate Navy
    [0.07, 0.11, 0.12], // Cyber Deep
    [0.09, 0.11, 0.10], // Sage Dark
    [0.11, 0.10, 0.08], // Warm Charcoal
    [0.11, 0.09, 0.10], // Crimson Noir
    [0.11, 0.08, 0.13], // Plum Noir
    [0.09, 0.10, 0.15], // Midnight Indigo
    [0.96, 0.96, 0.97], // Paper Light
    [0.92, 0.95, 0.98], // Arctic Ice
];

const PALETTE_PRESETS: [ColorPalettePreset; 14] = [
    ColorPalettePreset::ObsidianCobalt,
    ColorPalettePreset::MidnightEmerald,
    ColorPalettePreset::RoseQuartz,
    ColorPalettePreset::CrimsonNoir,
    ColorPalettePreset::AmethystDusk,
    ColorPalettePreset::DeepLagoon,
    ColorPalettePreset::SolarGold,
    ColorPalettePreset::CyberMint,
    ColorPalettePreset::NeonMagenta,
    ColorPalettePreset::RoyalIndigo,
    ColorPalettePreset::SunsetCoral,
    ColorPalettePreset::FrostedAlabaster,
    ColorPalettePreset::ArcticGlacier,
    ColorPalettePreset::SakuraPeach,
];

/// Renders the dedicated full-pane **Options** browser tab (`wynx://options`) cleanly
/// with spacious cards, smooth sub-tab pill gliding, and zero overlapping overlays.
pub fn draw_settings_tab_view(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    layout: &UiLayoutRects,
    frame: &mut FrameDrawList,
) {
    state.slider_tracks.clear();

    let lh = layout.list_header;
    let lb = layout.list_body;
    let area_x = lh.x;
    let area_y = lh.y;
    let area_w = lh.w;
    let vis_top = area_y - 8.0;
    let vis_bot = layout.status_pill.y;

    let pad_x = 28.0_f32;
    let content_x = area_x + pad_x;
    let content_w = (area_w - pad_x * 2.0).max(260.0);

    let scroll = state.scroll_y;
    let start_y = area_y + 22.0 - scroll;
    let mut cy = start_y;

    // -------------------------------------------------------------------------
    // 1. Clean Hero Header + Telemetry + Reset Button
    // -------------------------------------------------------------------------
    if cy + 44.0 > vis_top && cy < vis_bot {
        frame.scene_texts.push(TextSpan {
            text: "Options & Customization".into(),
            x: content_x,
            y: cy,
            max_w: (content_w - 220.0).max(160.0),
            max_h: 26.0,
            font_size: 18.5,
            line_height: 24.0,
            color: theme.text_primary,
            bold: true,
        });
        let perf_txt = if state.config.appearance.reduced_transparency {
            format!("{:.1} ms · Reduced glass · Live auto-save", state.last_frame_ms)
        } else if state.gpu_fallback_active && state.config.appearance.auto_gpu_fallback {
            format!("{:.1} ms · GPU fallback · Live auto-save", state.last_frame_ms)
        } else {
            format!("{:.1} ms · Full Liquid Glass · Live auto-save", state.last_frame_ms)
        };
        frame.scene_texts.push(TextSpan {
            text: perf_txt,
            x: content_x,
            y: cy + 25.0,
            max_w: (content_w - 160.0).max(160.0),
            max_h: 18.0,
            font_size: 12.0,
            line_height: 16.0,
            color: theme.text_secondary,
            bold: false,
        });

        draw_pill_btn(
            state,
            theme,
            frame,
            content_x + content_w - 134.0,
            cy + 6.0,
            134.0,
            32.0,
            "Reset Defaults",
            false,
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::ResetDefaults),
        );
    }
    cy += 56.0;

    // -------------------------------------------------------------------------
    // 2. Flowy Segmented Sub-Tab Navigation Bar with Gliding Active Capsule
    // -------------------------------------------------------------------------
    let nav_h = 40.0_f32;
    let subtabs = [
        (OptionsTab::Appearance, "Colors & Theme"),
        (OptionsTab::BordersAndGlass, "Borders & Glass"),
        (OptionsTab::Background, "Background & FX"),
        (OptionsTab::Features, "Workspace"),
    ];
    let nav_rect_w = content_w.min(680.0);
    let slot_w = (nav_rect_w - 10.0) / subtabs.len() as f32;

    state.options_pill_target = None;
    for (idx, (tab, _)) in subtabs.iter().enumerate() {
        if *tab == state.options_tab {
            let tx = content_x + 5.0 + idx as f32 * slot_w;
            state.options_pill_target = Some((tx, slot_w));
        }
    }

    if cy + nav_h > vis_top && cy < vis_bot {
        frame.scene_rects.push(
            RectInstance::new(content_x, cy, nav_rect_w, nav_h, 20.0, theme.control_bg)
                .with_border(theme.control_border, 1.0),
        );

        // Draw gliding active capsule underneath labels
        if let Some((target_x, target_w)) = state.options_pill_target {
            let gx = if state.options_pill_init {
                state.options_pill_anim_x
            } else {
                target_x
            };
            let gw = if state.options_pill_init {
                state.options_pill_anim_w
            } else {
                target_w
            };
            frame.scene_rects.push(
                RectInstance::new(gx, cy + 4.0, gw, nav_h - 8.0, 16.0, theme.raised_bg)
                    .with_glow_border(theme.active_hairline, 1.2),
            );
        }

        for (idx, (tab, label)) in subtabs.into_iter().enumerate() {
            let tx = content_x + 5.0 + idx as f32 * slot_w;
            let ty = cy + 4.0;
            let th = nav_h - 8.0;
            let active = state.options_tab == tab;
            let hb = HitBox {
                x: tx,
                y: ty,
                w: slot_w,
                h: th,
                action: HitAction::Setting(SettingAction::SetOptionsTab(tab)),
            };
            let hovered = cy < vis_bot && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
            if !active && hovered {
                frame
                    .scene_rects
                    .push(RectInstance::new(tx, ty, slot_w, th, 16.0, theme.control_hover));
            }
            let est_w = label.len() as f32 * 6.8;
            frame.scene_texts.push(TextSpan {
                text: label.into(),
                x: tx + ((slot_w - est_w) * 0.5).max(8.0),
                y: ty + 7.0,
                max_w: slot_w - 14.0,
                max_h: 18.0,
                font_size: 12.5,
                line_height: 18.0,
                color: if active || hovered {
                    theme.text_primary
                } else {
                    theme.text_secondary
                },
                bold: active,
            });
            state.hit_boxes.push(hb);
        }
    }
    cy += nav_h + 18.0;

    // Smooth entrance slide & fade when switching sub-tabs
    let sub_k = state.options_subtab_anim.clamp(0.0, 1.0);
    let eased_sub = 1.0 - (1.0 - sub_k).powi(3);
    let slide_offset = (1.0 - eased_sub) * 14.0;
    cy += slide_offset;

    match state.options_tab {
        OptionsTab::Appearance => {
            cy = draw_colors_tab(state, theme, content_x, cy, content_w, vis_top, vis_bot, frame);
        }
        OptionsTab::BordersAndGlass => {
            cy = draw_borders_glass_tab(state, theme, content_x, cy, content_w, vis_top, vis_bot, frame);
        }
        OptionsTab::Background => {
            cy = draw_background_tab(state, theme, content_x, cy, content_w, vis_top, vis_bot, frame);
        }
        OptionsTab::Features => {
            cy = draw_features_tab(state, theme, content_x, cy, content_w, vis_top, vis_bot, frame);
        }
    }

    // Config file path & authorship caption cleanly at bottom
    if cy + 44.0 > vis_top && cy < vis_bot {
        frame.scene_texts.push(TextSpan {
            text: format!(
                "WynxExp v{} · Created by {} (@{}) · {}",
                env!("CARGO_PKG_VERSION"),
                wynx_core::WYNXEXP_AUTHOR,
                wynx_core::WYNXEXP_GITHUB_USER,
                wynx_core::WYNXEXP_REPOSITORY
            ),
            x: content_x + 4.0,
            y: cy + 2.0,
            max_w: content_w - 8.0,
            max_h: 18.0,
            font_size: 11.5,
            line_height: 16.0,
            color: theme.text_secondary,
            bold: false,
        });
        frame.scene_texts.push(TextSpan {
            text: format!("Config saved at: {}", wynx_core::AppConfig::config_path().display()),
            x: content_x + 4.0,
            y: cy + 22.0,
            max_w: content_w - 8.0,
            max_h: 18.0,
            font_size: 11.5,
            line_height: 16.0,
            color: theme.text_muted,
            bold: false,
        });
    }
    cy += 52.0;

    state.options_content_height = (cy - start_y) + 32.0;
    state.clamp_scroll(lb.h);
}

#[allow(clippy::too_many_arguments)]
fn draw_colors_tab(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    x: f32,
    mut y: f32,
    w: f32,
    vis_top: f32,
    vis_bot: f32,
    frame: &mut FrameDrawList,
) -> f32 {
    let gap = 16.0;
    let two_col = w >= 720.0;

    // Row 1: Theme Mode & DWM Backdrop cards
    if two_col {
        let card_w = (w - gap) * 0.5;
        let card_h = 98.0;
        draw_card_box(theme, frame, x, y, card_w, card_h, vis_top, vis_bot, false);
        draw_card_title(theme, frame, x + 18.0, y + 14.0, "Theme Polarity", vis_top, vis_bot);
        let modes = [
            (ThemeMode::Dark, "Dark"),
            (ThemeMode::Light, "Light"),
            (ThemeMode::System, "System"),
        ];
        let bw = ((card_w - 36.0 - 16.0) / 3.0).clamp(64.0, 120.0);
        for (i, (m, lbl)) in modes.into_iter().enumerate() {
            draw_pill_btn(
                state,
                theme,
                frame,
                x + 18.0 + i as f32 * (bw + 8.0),
                y + 48.0,
                bw,
                32.0,
                lbl,
                state.config.appearance.theme == m,
                vis_top,
                vis_bot,
                HitAction::Setting(SettingAction::SetTheme(m)),
            );
        }

        let rx = x + card_w + gap;
        draw_card_box(theme, frame, rx, y, card_w, card_h, vis_top, vis_bot, false);
        draw_card_title(theme, frame, rx + 18.0, y + 14.0, "Windows Frame Backdrop", vis_top, vis_bot);
        let bds = [
            BackdropMode::Mica,
            BackdropMode::Acrylic,
            BackdropMode::MicaAlt,
            BackdropMode::None,
        ];
        let bw2 = ((card_w - 36.0 - 18.0) / 4.0).clamp(56.0, 108.0);
        for (i, bd) in bds.into_iter().enumerate() {
            draw_pill_btn(
                state,
                theme,
                frame,
                rx + 18.0 + i as f32 * (bw2 + 6.0),
                y + 48.0,
                bw2,
                32.0,
                bd.as_str(),
                state.config.appearance.backdrop == bd,
                vis_top,
                vis_bot,
                HitAction::Setting(SettingAction::SetBackdrop(bd)),
            );
        }
        y += card_h + gap;
    } else {
        let card_h = 154.0;
        draw_card_box(theme, frame, x, y, w, card_h, vis_top, vis_bot, false);
        draw_card_title(theme, frame, x + 18.0, y + 14.0, "Theme & Frame Backdrop", vis_top, vis_bot);
        let modes = [
            (ThemeMode::Dark, "Dark"),
            (ThemeMode::Light, "Light"),
            (ThemeMode::System, "System"),
        ];
        let bw = ((w - 36.0 - 16.0) / 3.0).clamp(64.0, 120.0);
        for (i, (m, lbl)) in modes.into_iter().enumerate() {
            draw_pill_btn(
                state,
                theme,
                frame,
                x + 18.0 + i as f32 * (bw + 8.0),
                y + 46.0,
                bw,
                32.0,
                lbl,
                state.config.appearance.theme == m,
                vis_top,
                vis_bot,
                HitAction::Setting(SettingAction::SetTheme(m)),
            );
        }
        let bds = [
            BackdropMode::Mica,
            BackdropMode::Acrylic,
            BackdropMode::MicaAlt,
            BackdropMode::None,
        ];
        let bw2 = ((w - 36.0 - 18.0) / 4.0).clamp(56.0, 108.0);
        for (i, bd) in bds.into_iter().enumerate() {
            draw_pill_btn(
                state,
                theme,
                frame,
                x + 18.0 + i as f32 * (bw2 + 6.0),
                y + 94.0,
                bw2,
                32.0,
                bd.as_str(),
                state.config.appearance.backdrop == bd,
                vis_top,
                vis_bot,
                HitAction::Setting(SettingAction::SetBackdrop(bd)),
            );
        }
        y += card_h + gap;
    }

    // Row 2: Curated Color Palettes (14 palettes!)
    let cols = if w >= 860.0 {
        5usize
    } else if w >= 620.0 {
        4usize
    } else {
        3usize
    };
    let pal_rows = PALETTE_PRESETS.len().div_ceil(cols);
    let pal_card_h = 54.0 + pal_rows as f32 * 40.0 + 8.0;
    draw_card_box(theme, frame, x, y, w, pal_card_h, vis_top, vis_bot, false);
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Color Palettes (14 Curated Themes)",
        vis_top,
        vis_bot,
    );
    let pill_w = (w - 36.0 - (cols - 1) as f32 * 10.0) / cols as f32;
    for (idx, preset) in PALETTE_PRESETS.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let px = x + 18.0 + col as f32 * (pill_w + 10.0);
        let py = y + 48.0 + row as f32 * 40.0;
        let mut preview = state.config.appearance.clone();
        preview.apply_preset(*preset);
        draw_palette_btn(
            state,
            theme,
            frame,
            px,
            py,
            pill_w,
            32.0,
            preset.as_str(),
            preview.accent_rgb,
            preview.accent_secondary_rgb,
            state.config.appearance.palette == *preset,
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::SetPalette(*preset)),
        );
    }
    y += pal_card_h + gap;

    // Row 3: Custom Accents + Surface Tint + Intensity + Wave Glow
    let sw_card_h = 266.0;
    draw_card_box(theme, frame, x, y, w, sw_card_h, vis_top, vis_bot, false);
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Custom Colors & Accent Tuning",
        vis_top,
        vis_bot,
    );

    let mut sy = y + 52.0;
    draw_row_label(theme, frame, x + 18.0, sy + 2.0, "Primary Accent", vis_top, vis_bot);
    for (i, rgb) in ACCENT_SWATCHES.iter().enumerate() {
        let sx = x + 148.0 + i as f32 * 28.0;
        if sx + 22.0 > x + w - 16.0 {
            break;
        }
        draw_swatch(
            state,
            theme,
            frame,
            sx,
            sy,
            *rgb,
            color_near(state.config.appearance.accent_rgb, *rgb),
            [1.0, 1.0, 1.0, 0.96],
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::SetAccent(*rgb)),
        );
    }
    sy += 38.0;

    draw_row_label(theme, frame, x + 18.0, sy + 2.0, "Secondary Shade", vis_top, vis_bot);
    for (i, rgb) in SECONDARY_SWATCHES.iter().enumerate() {
        let sx = x + 148.0 + i as f32 * 28.0;
        if sx + 22.0 > x + w - 16.0 {
            break;
        }
        draw_swatch(
            state,
            theme,
            frame,
            sx,
            sy,
            *rgb,
            color_near(state.config.appearance.accent_secondary_rgb, *rgb),
            [1.0, 1.0, 1.0, 0.96],
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::SetSecondaryAccent(*rgb)),
        );
    }
    sy += 38.0;

    draw_row_label(theme, frame, x + 18.0, sy + 2.0, "Surface Tint", vis_top, vis_bot);
    for (i, rgb) in TINT_SWATCHES.iter().enumerate() {
        let sx = x + 148.0 + i as f32 * 28.0;
        if sx + 22.0 > x + w - 16.0 {
            break;
        }
        draw_swatch(
            state,
            theme,
            frame,
            sx,
            sy,
            *rgb,
            color_near(state.config.appearance.tint_rgb, *rgb),
            theme.accent,
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::SetTint(*rgb)),
        );
    }
    sy += 44.0;

    let app = &state.config.appearance;
    draw_slider_row(
        state,
        theme,
        frame,
        x + 18.0,
        sy,
        w - 36.0,
        SliderKind::AccentIntensity,
        "Accent saturation & strength",
        app.accent_intensity,
        0.35,
        1.60,
        &format!("{:.0}%", app.accent_intensity * 100.0),
        vis_top,
        vis_bot,
    );
    sy += 46.0;

    let toggle_w = (w - 48.0) * 0.5;
    draw_toggle_chip(
        state,
        theme,
        frame,
        x + 18.0,
        sy,
        toggle_w,
        "Wave accent glow",
        state.config.appearance.wave_accent_glow,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::ToggleWaveAccentGlow),
    );
    draw_toggle_chip(
        state,
        theme,
        frame,
        x + 18.0 + toggle_w + 12.0,
        sy,
        toggle_w,
        "Accent active hairlines",
        state.config.appearance.accent_chrome_borders,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::ToggleAccentChromeBorders),
    );

    y + sw_card_h + 16.0
}

#[allow(clippy::too_many_arguments)]
fn draw_borders_glass_tab(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    x: f32,
    mut y: f32,
    w: f32,
    vis_top: f32,
    vis_bot: f32,
    frame: &mut FrameDrawList,
) -> f32 {
    let gap = 16.0;
    let glow_styles = BorderGlowStyle::all();
    let cols = if w >= 780.0 { 4usize } else { 3usize };
    let rows = glow_styles.len().div_ceil(cols);
    let glow_card_h = 148.0 + rows as f32 * 40.0;

    // Card 1: Glowing Gradient Borders
    draw_card_box(
        theme,
        frame,
        x,
        y,
        w,
        glow_card_h,
        vis_top,
        vis_bot,
        state.config.appearance.glowing_gradient_borders,
    );
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Glowing Gradient Borders",
        vis_top,
        vis_bot,
    );

    draw_toggle_chip(
        state,
        theme,
        frame,
        x + w - 218.0,
        y + 10.0,
        200.0,
        "Gradient border glow",
        state.config.appearance.glowing_gradient_borders,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::ToggleGlowingBorders),
    );

    let mut gy = y + 50.0;
    let pill_w = (w - 36.0 - (cols - 1) as f32 * 10.0) / cols as f32;
    for (idx, style) in glow_styles.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let px = x + 18.0 + col as f32 * (pill_w + 10.0);
        let py = gy + row as f32 * 40.0;
        let (ca, cb) = style.colors(
            state.config.appearance.accent_rgb,
            state.config.appearance.accent_secondary_rgb,
        );
        let active = state.config.appearance.glowing_gradient_borders
            && state.config.appearance.border_glow_style == *style;
        draw_palette_btn(
            state,
            theme,
            frame,
            px,
            py,
            pill_w,
            32.0,
            style.as_str(),
            ca,
            cb,
            active,
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::SetBorderGlowStyle(*style)),
        );
    }
    gy += rows as f32 * 40.0 + 12.0;

    draw_slider_row(
        state,
        theme,
        frame,
        x + 18.0,
        gy,
        w - 36.0,
        SliderKind::BorderGlowIntensity,
        "Gradient border glow intensity",
        state.config.appearance.border_glow_intensity,
        0.15,
        1.60,
        &format!("{:.0}%", state.config.appearance.border_glow_intensity * 100.0),
        vis_top,
        vis_bot,
    );
    y += glow_card_h + gap;

    // Card 2: Liquid Glass Optics (2 columns when wide!)
    let app = &state.config.appearance;
    let sliders = [
        (
            SliderKind::BlurRadius,
            "Backdrop blur radius",
            app.blur_radius,
            0.0,
            2.5,
            format!("{:.2}", app.blur_radius),
        ),
        (
            SliderKind::Opacity,
            "Glass tint opacity",
            app.opacity,
            0.15,
            0.92,
            format!("{:.0}%", app.opacity * 100.0),
        ),
        (
            SliderKind::Refraction,
            "Edge refraction displacement",
            app.refraction_intensity,
            0.0,
            32.0,
            format!("{:.1} px", app.refraction_intensity),
        ),
        (
            SliderKind::Specular,
            "Specular 1px rim light",
            app.specular_brightness,
            0.0,
            0.90,
            format!("{:.0}%", app.specular_brightness * 100.0),
        ),
        (
            SliderKind::ChromaticAberration,
            "Chromatic edge dispersion",
            app.chromatic_aberration,
            0.0,
            4.0,
            format!("{:.1} px", app.chromatic_aberration),
        ),
        (
            SliderKind::Contrast,
            "Refracted surface contrast",
            app.surface_contrast,
            0.85,
            1.35,
            format!("{:.2}x", app.surface_contrast),
        ),
    ];

    let two_col = w >= 680.0;
    let sl_rows = if two_col {
        sliders.len().div_ceil(2)
    } else {
        sliders.len()
    };
    let glass_card_h = 56.0 + sl_rows as f32 * 46.0 + 12.0;
    draw_card_box(theme, frame, x, y, w, glass_card_h, vis_top, vis_bot, false);
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Liquid Glass Optics",
        vis_top,
        vis_bot,
    );

    if two_col {
        let col_w = (w - 56.0) * 0.5;
        for (i, (kind, lbl, val, min, max, txt)) in sliders.into_iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            let sx = x + 18.0 + col as f32 * (col_w + 20.0);
            let sy = y + 52.0 + row as f32 * 46.0;
            draw_slider_row(state, theme, frame, sx, sy, col_w, kind, lbl, val, min, max, &txt, vis_top, vis_bot);
        }
    } else {
        for (i, (kind, lbl, val, min, max, txt)) in sliders.into_iter().enumerate() {
            let sy = y + 52.0 + i as f32 * 46.0;
            draw_slider_row(state, theme, frame, x + 18.0, sy, w - 36.0, kind, lbl, val, min, max, &txt, vis_top, vis_bot);
        }
    }

    y + glass_card_h + 16.0
}

#[allow(clippy::too_many_arguments)]
fn draw_background_tab(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    x: f32,
    mut y: f32,
    w: f32,
    vis_top: f32,
    vis_bot: f32,
    frame: &mut FrameDrawList,
) -> f32 {
    let gap = 16.0;

    // Card 1: Living Canvas + Wallpaper Image
    let canvas_card_h = 204.0;
    draw_card_box(theme, frame, x, y, w, canvas_card_h, vis_top, vis_bot, false);
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Interactive Backdrop & Custom Wallpaper",
        vis_top,
        vis_bot,
    );

    let styles = [
        BackgroundStyle::SteppedWaves,
        BackgroundStyle::AuroraMesh,
        BackgroundStyle::ConstellationGrid,
        BackgroundStyle::LiquidCaustics,
        BackgroundStyle::CustomImage,
    ];
    let sbw = ((w - 36.0 - 32.0) / 5.0).clamp(72.0, 140.0);
    for (i, st) in styles.into_iter().enumerate() {
        draw_pill_btn(
            state,
            theme,
            frame,
            x + 18.0 + i as f32 * (sbw + 8.0),
            y + 48.0,
            sbw,
            32.0,
            st.as_str(),
            state.config.appearance.background_style == st,
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::SetBackgroundStyle(st)),
        );
    }

    let wy = y + 94.0;
    draw_pill_btn(
        state,
        theme,
        frame,
        x + 18.0,
        wy,
        136.0,
        32.0,
        "Choose Image...",
        false,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::BrowseBackgroundImage),
    );
    let has_img = state.config.appearance.background_image.is_some();
    if has_img {
        draw_pill_btn(
            state,
            theme,
            frame,
            x + 162.0,
            wy,
            116.0,
            32.0,
            "Match Accent",
            false,
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::MatchAccentFromBackground),
        );
        draw_pill_btn(
            state,
            theme,
            frame,
            x + 286.0,
            wy,
            72.0,
            32.0,
            "Clear",
            false,
            vis_top,
            vis_bot,
            HitAction::Setting(SettingAction::ClearBackgroundImage),
        );
    }
    let img_lbl = state
        .config
        .appearance
        .background_image
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("No custom image selected")
        .to_string();
    let lx = if has_img { x + 372.0 } else { x + 168.0 };
    if wy + 24.0 > vis_top && wy < vis_bot && lx + 80.0 < x + w - 16.0 {
        frame.scene_texts.push(TextSpan {
            text: img_lbl,
            x: lx,
            y: wy + 7.0,
            max_w: (x + w - 18.0 - lx).max(40.0),
            max_h: 18.0,
            font_size: 12.5,
            line_height: 16.0,
            color: theme.text_secondary,
            bold: false,
        });
    }

    draw_slider_row(
        state,
        theme,
        frame,
        x + 18.0,
        y + 144.0,
        w - 36.0,
        SliderKind::BgImageDim,
        "Wallpaper scrim dim",
        state.config.appearance.background_image_dim,
        0.0,
        0.80,
        &format!("{:.0}%", state.config.appearance.background_image_dim * 100.0),
        vis_top,
        vis_bot,
    );
    y += canvas_card_h + gap;

    // Card 2: Interactive Effects & Performance Toggles
    let app = &state.config.appearance;
    let toggles = [
        (
            "Cursor ripple & parallax",
            app.interactive_background,
            HitAction::Setting(SettingAction::ToggleInteractiveBackground),
        ),
        (
            "Auto-pick accent from wallpaper",
            app.auto_accent_from_background,
            HitAction::Setting(SettingAction::ToggleAutoAccentFromBg),
        ),
        (
            "Reduced transparency",
            app.reduced_transparency,
            HitAction::Setting(SettingAction::ToggleReducedTransparency),
        ),
        (
            "Flowy animations",
            !app.reduced_motion,
            HitAction::Setting(SettingAction::ToggleReducedMotion),
        ),
        (
            "Auto GPU quality fallback",
            app.auto_gpu_fallback,
            HitAction::Setting(SettingAction::ToggleAutoGpuFallback),
        ),
    ];
    let two_col = w >= 660.0;
    let t_rows = if two_col { toggles.len().div_ceil(2) } else { toggles.len() };
    let fx_card_h = 56.0 + t_rows as f32 * 38.0 + 10.0;
    draw_card_box(theme, frame, x, y, w, fx_card_h, vis_top, vis_bot, false);
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Motion & GPU Performance",
        vis_top,
        vis_bot,
    );
    if two_col {
        let cw = (w - 48.0) * 0.5;
        for (i, (lbl, active, act)) in toggles.into_iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            draw_toggle_chip(
                state,
                theme,
                frame,
                x + 18.0 + col as f32 * (cw + 12.0),
                y + 50.0 + row as f32 * 38.0,
                cw,
                lbl,
                active,
                vis_top,
                vis_bot,
                act,
            );
        }
    } else {
        for (i, (lbl, active, act)) in toggles.into_iter().enumerate() {
            draw_toggle_chip(
                state,
                theme,
                frame,
                x + 18.0,
                y + 50.0 + i as f32 * 38.0,
                w - 36.0,
                lbl,
                active,
                vis_top,
                vis_bot,
                act,
            );
        }
    }

    y + fx_card_h + 16.0
}

#[allow(clippy::too_many_arguments)]
fn draw_features_tab(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    x: f32,
    mut y: f32,
    w: f32,
    vis_top: f32,
    vis_bot: f32,
    frame: &mut FrameDrawList,
) -> f32 {
    let gap = 16.0;
    let f = &state.config.features;
    let feature_toggles = [
        (
            "Show hidden files",
            f.show_hidden,
            HitAction::Setting(SettingAction::ToggleShowHidden),
        ),
        (
            "Show file extensions",
            f.show_extensions,
            HitAction::Setting(SettingAction::ToggleShowExtensions),
        ),
        (
            "Use Recycle Bin by default",
            f.use_recycle_bin,
            HitAction::Setting(SettingAction::ToggleUseRecycleBin),
        ),
        (
            "Confirm permanent delete",
            f.confirm_permanent_delete,
            HitAction::Setting(SettingAction::ToggleConfirmPermanentDelete),
        ),
        (
            "Action dock labels",
            f.show_dock_labels,
            HitAction::Setting(SettingAction::ToggleShowDockLabels),
        ),
        (
            "Inspector pane",
            state.show_inspector,
            HitAction::ToggleInspector,
        ),
    ];

    let two_col = w >= 660.0;
    let t_rows = if two_col {
        feature_toggles.len().div_ceil(2)
    } else {
        feature_toggles.len()
    };
    let feat_card_h = 56.0 + t_rows as f32 * 38.0 + 10.0;
    draw_card_box(theme, frame, x, y, w, feat_card_h, vis_top, vis_bot, false);
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Explorer Behavior",
        vis_top,
        vis_bot,
    );
    if two_col {
        let cw = (w - 48.0) * 0.5;
        for (i, (lbl, active, act)) in feature_toggles.into_iter().enumerate() {
            let col = i % 2;
            let row = i / 2;
            draw_toggle_chip(
                state,
                theme,
                frame,
                x + 18.0 + col as f32 * (cw + 12.0),
                y + 50.0 + row as f32 * 38.0,
                cw,
                lbl,
                active,
                vis_top,
                vis_bot,
                act,
            );
        }
    } else {
        for (i, (lbl, active, act)) in feature_toggles.into_iter().enumerate() {
            draw_toggle_chip(
                state,
                theme,
                frame,
                x + 18.0,
                y + 50.0 + i as f32 * 38.0,
                w - 36.0,
                lbl,
                active,
                vis_top,
                vis_bot,
                act,
            );
        }
    }
    y += feat_card_h + gap;

    // Card 2: Layout, Zoom & View Filters
    let layout_card_h = 178.0;
    draw_card_box(theme, frame, x, y, w, layout_card_h, vis_top, vis_bot, false);
    draw_card_title(
        theme,
        frame,
        x + 18.0,
        y + 14.0,
        "Zoom, Density & Filters",
        vis_top,
        vis_bot,
    );

    let mut ry = y + 52.0;
    draw_row_label(
        theme,
        frame,
        x + 18.0,
        ry + 4.0,
        "Zoom / Icon Size (Ctrl+ + / - / 0)",
        vis_top,
        vis_bot,
    );
    let zoom_pct = ((state.config.appearance.icon_size / 20.0) * 100.0).round() as u32;
    draw_pill_btn(
        state,
        theme,
        frame,
        x + w - 216.0,
        ry,
        36.0,
        30.0,
        "-",
        false,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::AdjustIconSize(-4.0)),
    );
    if ry + 24.0 > vis_top && ry < vis_bot {
        frame.scene_texts.push(TextSpan {
            text: format!("{}% ({}px)", zoom_pct, state.config.appearance.icon_size as u32),
            x: x + w - 174.0,
            y: ry + 6.0,
            max_w: 88.0,
            max_h: 18.0,
            font_size: 12.5,
            line_height: 18.0,
            color: theme.text_primary,
            bold: true,
        });
    }
    draw_pill_btn(
        state,
        theme,
        frame,
        x + w - 82.0,
        ry,
        36.0,
        30.0,
        "+",
        false,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::AdjustIconSize(4.0)),
    );
    draw_pill_btn(
        state,
        theme,
        frame,
        x + w - 42.0,
        ry,
        24.0,
        30.0,
        "0",
        false,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::AdjustIconSize(20.0 - state.config.appearance.icon_size)),
    );
    ry += 40.0;

    draw_row_label(theme, frame, x + 18.0, ry + 4.0, "Row spacing density", vis_top, vis_bot);
    draw_pill_btn(
        state,
        theme,
        frame,
        x + w - 148.0,
        ry,
        130.0,
        30.0,
        state.config.features.row_density.as_str(),
        true,
        vis_top,
        vis_bot,
        HitAction::Setting(SettingAction::CycleRowDensity),
    );
    ry += 40.0;

    draw_row_label(theme, frame, x + 18.0, ry + 4.0, "Default list view filter", vis_top, vis_bot);
    draw_pill_btn(
        state,
        theme,
        frame,
        x + w - 148.0,
        ry,
        130.0,
        30.0,
        state.filter.label(),
        state.filter != crate::state::ViewFilter::All,
        vis_top,
        vis_bot,
        HitAction::CycleFilter,
    );

    y + layout_card_h + 16.0
}

#[allow(clippy::too_many_arguments)]
fn draw_card_box(
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    vis_top: f32,
    vis_bot: f32,
    glow: bool,
) {
    if y + h < vis_top || y > vis_bot + 40.0 {
        return;
    }
    let bg = if theme.is_dark {
        [
            theme.chrome_tint[0],
            theme.chrome_tint[1],
            theme.chrome_tint[2],
            0.52,
        ]
    } else {
        [1.0, 1.0, 1.0, 0.52]
    };
    let rect = RectInstance::new(x, y, w, h, 16.0, bg);
    let rect = if glow {
        rect.with_glow_border(theme.active_hairline, 1.3)
    } else {
        rect.with_border(theme.control_border, 1.0)
    };
    frame.scene_rects.push(rect);
}

fn draw_card_title(
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    title: &str,
    vis_top: f32,
    vis_bot: f32,
) {
    if y + 22.0 < vis_top || y > vis_bot + 24.0 {
        return;
    }
    frame.scene_texts.push(TextSpan {
        text: title.into(),
        x,
        y,
        max_w: 420.0,
        max_h: 22.0,
        font_size: 14.5,
        line_height: 20.0,
        color: theme.text_primary,
        bold: true,
    });
}

fn draw_row_label(
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    label: &str,
    vis_top: f32,
    vis_bot: f32,
) {
    if y + 20.0 < vis_top || y > vis_bot + 24.0 {
        return;
    }
    frame.scene_texts.push(TextSpan {
        text: label.into(),
        x,
        y,
        max_w: 240.0,
        max_h: 20.0,
        font_size: 13.0,
        line_height: 18.0,
        color: theme.text_secondary,
        bold: false,
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_swatch(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    rgb: [f32; 3],
    active: bool,
    active_border: [f32; 4],
    vis_top: f32,
    vis_bot: f32,
    action: HitAction,
) {
    if y + 24.0 < vis_top || y > vis_bot + 24.0 {
        return;
    }
    let hb = HitBox {
        x,
        y,
        w: 22.0,
        h: 22.0,
        action,
    };
    let hovered = y < vis_bot && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let mut r = RectInstance::new(x, y, 22.0, 22.0, 11.0, [rgb[0], rgb[1], rgb[2], 1.0]);
    if active {
        r = r.with_glow_border(active_border, 2.2);
    } else if hovered {
        r = r.with_border([1.0, 1.0, 1.0, 0.65], 1.5);
    } else {
        r = r.with_border(theme.control_border, 1.0);
    }
    frame.scene_rects.push(r);
    if y < vis_bot {
        state.hit_boxes.push(hb);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_palette_btn(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    col_a: [f32; 3],
    col_b: [f32; 3],
    active: bool,
    vis_top: f32,
    vis_bot: f32,
    action: HitAction,
) {
    if y + h < vis_top || y > vis_bot + 24.0 {
        return;
    }
    let hb = HitBox { x, y, w, h, action };
    let hovered = y < vis_bot && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let bg = if active {
        theme.raised_bg
    } else if hovered {
        theme.control_hover
    } else {
        theme.control_bg
    };
    let r = RectInstance::new(x, y, w, h, h * 0.5, bg);
    let r = if active {
        r.with_glow_border(theme.active_hairline, 1.3)
    } else {
        r.with_border(theme.control_border, 1.0)
    };
    frame.scene_rects.push(r);

    // Dual-shade preview dots on left
    frame.scene_rects.push(
        RectInstance::new(x + 10.0, y + (h - 12.0) * 0.5, 12.0, 12.0, 6.0, [col_a[0], col_a[1], col_a[2], 1.0]),
    );
    frame.scene_rects.push(
        RectInstance::new(
            x + 18.0,
            y + (h - 12.0) * 0.5,
            12.0,
            12.0,
            6.0,
            [col_b[0], col_b[1], col_b[2], 1.0],
        )
        .with_border(bg, 1.0),
    );

    frame.scene_texts.push(TextSpan {
        text: label.into(),
        x: x + 36.0,
        y: y + (h - 16.0) * 0.5,
        max_w: (w - 44.0).max(20.0),
        max_h: h - 4.0,
        font_size: 12.0,
        line_height: 16.0,
        color: if active || hovered {
            theme.text_primary
        } else {
            theme.text_secondary
        },
        bold: active,
    });
    if y < vis_bot {
        state.hit_boxes.push(hb);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_chip(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    active: bool,
    vis_top: f32,
    vis_bot: f32,
    action: HitAction,
) {
    if y + 32.0 < vis_top || y > vis_bot + 24.0 {
        return;
    }
    let hb = HitBox {
        x,
        y,
        w,
        h: 32.0,
        action,
    };
    let hovered = y < vis_bot && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let bg = if active {
        [theme.accent[0], theme.accent[1], theme.accent[2], 0.22]
    } else if hovered {
        theme.control_hover
    } else {
        theme.control_bg
    };
    let r = RectInstance::new(x, y, w, 32.0, 16.0, bg);
    let r = if active {
        r.with_glow_border(theme.active_hairline, 1.1)
    } else {
        r.with_border(theme.control_border, 1.0)
    };
    frame.scene_rects.push(r);
    frame.scene_texts.push(TextSpan {
        text: label.into(),
        x: x + 14.0,
        y: y + 7.0,
        max_w: (w - 58.0).max(20.0),
        max_h: 18.0,
        font_size: 12.5,
        line_height: 18.0,
        color: if active || hovered {
            theme.text_primary
        } else {
            theme.text_secondary
        },
        bold: active,
    });
    frame.scene_texts.push(TextSpan {
        text: if active { "On".into() } else { "Off".into() },
        x: x + w - 34.0,
        y: y + 7.0,
        max_w: 26.0,
        max_h: 18.0,
        font_size: 12.0,
        line_height: 16.0,
        color: if active {
            [
                (theme.accent[0] * 255.0).clamp(0.0, 255.0) as u8,
                (theme.accent[1] * 255.0).clamp(0.0, 255.0) as u8,
                (theme.accent[2] * 255.0).clamp(0.0, 255.0) as u8,
                255,
            ]
        } else {
            theme.text_secondary
        },
        bold: active,
    });
    if y < vis_bot {
        state.hit_boxes.push(hb);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_btn(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    active: bool,
    vis_top: f32,
    vis_bot: f32,
    action: HitAction,
) {
    if y + h < vis_top || y > vis_bot + 24.0 {
        return;
    }
    let hb = HitBox { x, y, w, h, action };
    let hovered = y < vis_bot && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let bg = if active {
        theme.raised_bg
    } else if hovered {
        theme.control_hover
    } else {
        theme.control_bg
    };
    let r = RectInstance::new(x, y, w, h, h * 0.5, bg);
    let r = if active {
        r.with_glow_border(theme.active_hairline, 1.2)
    } else {
        r.with_border(theme.control_border, 1.0)
    };
    frame.scene_rects.push(r);
    let approx_w = label.len() as f32 * 6.4;
    frame.scene_texts.push(TextSpan {
        text: label.into(),
        x: x + ((w - approx_w) * 0.5).max(8.0),
        y: y + (h - 16.0) * 0.5,
        max_w: (w - 12.0).max(16.0),
        max_h: h - 4.0,
        font_size: 12.0,
        line_height: 16.0,
        color: if active || hovered {
            theme.text_primary
        } else {
            theme.text_secondary
        },
        bold: active,
    });
    if y < vis_bot {
        state.hit_boxes.push(hb);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_slider_row(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    w: f32,
    kind: SliderKind,
    label: &str,
    val: f32,
    min: f32,
    max: f32,
    val_txt: &str,
    vis_top: f32,
    vis_bot: f32,
) {
    if y + 36.0 < vis_top || y > vis_bot + 24.0 {
        return;
    }
    frame.scene_texts.push(TextSpan {
        text: label.into(),
        x,
        y,
        max_w: w - 80.0,
        max_h: 18.0,
        font_size: 12.5,
        line_height: 18.0,
        color: theme.text_secondary,
        bold: false,
    });
    frame.scene_texts.push(TextSpan {
        text: val_txt.into(),
        x: x + w - 64.0,
        y,
        max_w: 64.0,
        max_h: 18.0,
        font_size: 12.5,
        line_height: 16.0,
        color: theme.text_primary,
        bold: true,
    });

    let track_y = y + 22.0;
    let track_h = 5.0;
    let norm = ((val - min) / (max - min).max(1e-6)).clamp(0.0, 1.0);
    let fill_w = (w * norm).max(5.0);

    frame.scene_rects.push(RectInstance::new(
        x,
        track_y,
        w,
        track_h,
        2.5,
        theme.control_hover,
    ));
    frame.scene_rects.push(RectInstance::new(
        x,
        track_y,
        fill_w,
        track_h,
        2.5,
        theme.accent,
    ));
    let knob_x = (x + w * norm - 7.0).clamp(x, x + w - 14.0);
    frame.scene_rects.push(
        RectInstance::new(knob_x, track_y - 4.5, 14.0, 14.0, 7.0, [0.97, 0.97, 0.99, 1.0])
            .with_glow_border(theme.accent_secondary, 1.6),
    );

    let hit_y = track_y - 8.0;
    let hit_h = 22.0;
    state.slider_tracks.push(SliderTrack {
        kind,
        x,
        y: hit_y,
        w,
        h: hit_h,
        min,
        max,
    });
    if y < vis_bot {
        state.hit_boxes.push(HitBox {
            x,
            y: hit_y,
            w,
            h: hit_h,
            action: HitAction::SliderStart(kind),
        });
    }
}

fn color_near(a: [f32; 3], b: [f32; 3]) -> bool {
    (a[0] - b[0]).abs() < 0.04 && (a[1] - b[1]).abs() < 0.04 && (a[2] - b[2]).abs() < 0.04
}
