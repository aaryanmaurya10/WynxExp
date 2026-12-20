use wynx_core::{AppearanceConfig, BackgroundStyle};
use wynx_gfx::GlassRenderConfig;

/// Resolved neutral ramp and optical shader parameters derived from `AppearanceConfig`,
/// Windows System Theme, and automatic GPU fallback state.
#[derive(Debug, Clone, Copy)]
pub struct ResolvedTheme {
    pub is_dark: bool,
    pub accent: [f32; 4],
    pub accent_secondary: [f32; 4],
    pub glass_tint: [f32; 4],
    pub chrome_tint: [f32; 4],
    pub raised_bg: [f32; 4],
    pub control_bg: [f32; 4],
    pub control_hover: [f32; 4],
    pub control_border: [f32; 4],
    pub active_hairline: [f32; 4],
    pub row_hover: [f32; 4],
    pub row_selected: [f32; 4],
    pub row_selected_border: [f32; 4],
    pub text_primary: [u8; 4],
    pub text_secondary: [u8; 4],
    pub text_muted: [u8; 4],
    pub text_hidden: [u8; 4],
    pub icon_secondary: [f32; 4],
    pub icon_muted: [f32; 4],
    pub shadow_alpha: f32,
    pub chrome_shadow_alpha: f32,

    pub bevel_width: f32,
    pub refract_px: f32,
    pub chrome_refract_px: f32,
    pub blur_mix: f32,
    pub ca_px: f32,
    pub specular: f32,
    pub chrome_specular: f32,
    pub contrast: f32,
    pub glass_render_cfg: GlassRenderConfig,
}

impl ResolvedTheme {
    #[must_use]
    pub fn resolve(
        app: &AppearanceConfig,
        system_is_dark: bool,
        gpu_fallback_active: bool,
    ) -> Self {
        Self::resolve_with_colors(
            app,
            system_is_dark,
            gpu_fallback_active,
            app.accent_rgb,
            app.accent_secondary_rgb,
            app.tint_rgb,
        )
    }

    #[must_use]
    pub fn resolve_with_colors(
        app: &AppearanceConfig,
        system_is_dark: bool,
        gpu_fallback_active: bool,
        accent_rgb: [f32; 3],
        secondary_rgb: [f32; 3],
        tint_rgb: [f32; 3],
    ) -> Self {
        let is_dark = app.is_dark(system_is_dark);
        let [ar, ag, ab] = accent_rgb;
        let [sr, sg, sb] = secondary_rgb;
        let [tr, tg, tb] = tint_rgb;
        let accent_int = app.accent_intensity.clamp(0.35, 1.60);

        let reduced = app.reduced_transparency;
        let degraded = !reduced && gpu_fallback_active && app.auto_gpu_fallback;
        let has_custom_image = matches!(app.background_style, BackgroundStyle::CustomImage)
            && app.background_image.is_some();

        let (blur_levels, blur_offset, refract_px, ca_px, blur_mix, glass_alpha) = if reduced {
            (0usize, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.96_f32)
        } else if degraded {
            (
                2usize,
                (app.blur_radius * 0.7).clamp(0.0, 1.5),
                app.refraction_intensity * 0.45,
                0.0_f32,
                0.78_f32,
                app.opacity.clamp(if has_custom_image { 0.46 } else { 0.35 }, 0.92),
            )
        } else {
            (
                4usize,
                app.blur_radius.clamp(0.0, 2.5),
                app.refraction_intensity.clamp(0.0, 32.0),
                app.chromatic_aberration.clamp(0.0, 4.0),
                if app.blur_radius <= 0.02 { 0.0 } else { 0.88 },
                app.opacity.clamp(if has_custom_image { 0.36 } else { 0.22 }, 0.92),
            )
        };

        // Keep tint polarity aligned with Dark/Light while faithfully applying user tint & accent.
        let base_tint = if is_dark {
            let luma = 0.2126 * tr + 0.7152 * tg + 0.0722 * tb;
            if luma > 0.45 {
                // User switched from Light tint to Dark mode: invert lightness while keeping hue bias.
                [
                    (0.09 + (tr - 0.88).max(0.0) * 0.4).clamp(0.06, 0.24),
                    (0.09 + (tg - 0.88).max(0.0) * 0.4).clamp(0.06, 0.24),
                    (0.10 + (tb - 0.88).max(0.0) * 0.4).clamp(0.06, 0.24),
                ]
            } else {
                [tr.clamp(0.04, 0.36), tg.clamp(0.04, 0.36), tb.clamp(0.04, 0.36)]
            }
        } else {
            let luma = 0.2126 * tr + 0.7152 * tg + 0.0722 * tb;
            if luma < 0.55 {
                // Dark tint adapted cleanly for Light mode: soft high-key tinted surface.
                [
                    (0.92 + tr * 0.25).clamp(0.84, 0.99),
                    (0.92 + tg * 0.25).clamp(0.84, 0.99),
                    (0.93 + tb * 0.25).clamp(0.84, 0.99),
                ]
            } else {
                [tr.clamp(0.82, 0.99), tg.clamp(0.82, 0.99), tb.clamp(0.82, 0.99)]
            }
        };

        // Gently infuse selected tint into the canvas & structural chrome so Palette/Tint changes
        // apply uniformly across the toolbar, sidebar, inspector, and canvas.
        let canvas_top = if is_dark {
            [
                (base_tint[0] * 0.78 + ar * 0.03).clamp(0.04, 0.24),
                (base_tint[1] * 0.78 + ag * 0.03).clamp(0.04, 0.24),
                (base_tint[2] * 0.78 + ab * 0.03).clamp(0.04, 0.24),
                1.0,
            ]
        } else {
            [
                (base_tint[0] * 0.98 + ar * 0.01).clamp(0.88, 0.99),
                (base_tint[1] * 0.98 + ag * 0.01).clamp(0.88, 0.99),
                (base_tint[2] * 0.98 + ab * 0.01).clamp(0.88, 0.99),
                1.0,
            ]
        };
        let canvas_bottom = if is_dark {
            [
                (canvas_top[0] * 0.86).max(0.03),
                (canvas_top[1] * 0.86).max(0.03),
                (canvas_top[2] * 0.86).max(0.03),
                1.0,
            ]
        } else {
            [
                (canvas_top[0] - 0.025).max(0.84),
                (canvas_top[1] - 0.025).max(0.84),
                (canvas_top[2] - 0.025).max(0.84),
                1.0,
            ]
        };

        let glow_alpha = if app.wave_accent_glow {
            (0.22 * accent_int).clamp(0.05, 0.35)
        } else {
            0.0
        };
        let (border_a, border_b) = app.border_glow_style.colors(accent_rgb, secondary_rgb);
        let border_glow_strength = if app.glowing_gradient_borders && !reduced {
            app.border_glow_intensity.clamp(0.15, 1.60)
        } else {
            0.0
        };
        let glass_render_cfg = GlassRenderConfig {
            blur_offset,
            blur_levels,
            ambient_top: canvas_top,
            ambient_bottom: canvas_bottom,
            ambient_glow_a: [ar, ag, ab, glow_alpha],
            ambient_glow_b: [sr, sg, sb, app.background_style.style_id()],
            bg_anim: [0.0, 0.5, 0.5, 0.0],
            bg_ripple: [
                0.5,
                0.5,
                99.0,
                if app.interactive_background && !app.reduced_motion { 1.0 } else { 0.0 },
            ],
            bg_image_dim: app.background_image_dim,
            border_glow_strength,
            border_glow_a: [border_a[0], border_a[1], border_a[2], 1.0],
            border_glow_b: [border_b[0], border_b[1], border_b[2], 1.0],
        };

        let chrome_alpha = if reduced {
            0.96
        } else if has_custom_image {
            (glass_alpha * 0.84 + 0.16).clamp(0.56, 0.95)
        } else {
            (glass_alpha * 0.86 + 0.08).clamp(0.42, 0.94)
        };
        let border_hairline = if app.accent_chrome_borders {
            [ar, ag, ab, (0.58 * accent_int).clamp(0.24, 0.90)]
        } else if is_dark {
            [0.92, 0.93, 0.96, 0.34]
        } else {
            [0.12, 0.13, 0.16, 0.28]
        };

        if is_dark {
            let chrome_rgb = [
                (base_tint[0] * 0.95 + ar * 0.04 * accent_int).clamp(0.05, 0.36),
                (base_tint[1] * 0.95 + ag * 0.04 * accent_int).clamp(0.05, 0.36),
                (base_tint[2] * 0.95 + ab * 0.04 * accent_int).clamp(0.05, 0.36),
            ];
            let raised = [
                (chrome_rgb[0] + 0.08).min(0.46),
                (chrome_rgb[1] + 0.08).min(0.46),
                (chrome_rgb[2] + 0.08).min(0.46),
                0.92,
            ];
            Self {
                is_dark: true,
                accent: [ar, ag, ab, 1.0],
                accent_secondary: [sr, sg, sb, 1.0],
                glass_tint: [
                    base_tint[0],
                    base_tint[1],
                    base_tint[2],
                    if reduced {
                        0.94
                    } else if has_custom_image {
                        (glass_alpha * 0.84).clamp(0.38, 0.90)
                    } else {
                        (glass_alpha * 0.78).clamp(0.24, 0.88)
                    },
                ],
                chrome_tint: [chrome_rgb[0], chrome_rgb[1], chrome_rgb[2], chrome_alpha],
                raised_bg: raised,
                control_bg: if has_custom_image {
                    [0.06, 0.07, 0.09, 0.36]
                } else {
                    [1.0, 1.0, 1.0, 0.085]
                },
                control_hover: if has_custom_image {
                    [0.10, 0.11, 0.15, 0.50]
                } else {
                    [1.0, 1.0, 1.0, 0.15]
                },
                control_border: if has_custom_image {
                    [1.0, 1.0, 1.0, 0.20]
                } else {
                    [0.95, 0.96, 0.98, 0.13]
                },
                active_hairline: border_hairline,
                row_hover: if has_custom_image {
                    [0.10, 0.11, 0.14, 0.34]
                } else {
                    [1.0, 1.0, 1.0, 0.08]
                },
                row_selected: [ar, ag, ab, (0.28 * accent_int).clamp(0.14, 0.45)],
                row_selected_border: [ar, ag, ab, (0.64 * accent_int).clamp(0.28, 0.94)],
                text_primary: [248, 249, 252, 255],
                text_secondary: if has_custom_image {
                    [236, 238, 244, 255]
                } else {
                    [222, 225, 232, 255]
                },
                text_muted: if has_custom_image {
                    [208, 212, 222, 255]
                } else {
                    [186, 190, 200, 255]
                },
                text_hidden: [198, 202, 212, 235],
                icon_secondary: if has_custom_image {
                    [0.93, 0.94, 0.97, 1.0]
                } else {
                    [0.86, 0.88, 0.92, 1.0]
                },
                icon_muted: if has_custom_image {
                    [0.80, 0.83, 0.88, 1.0]
                } else {
                    [0.72, 0.75, 0.80, 1.0]
                },
                shadow_alpha: 0.34,
                chrome_shadow_alpha: 0.22,
                bevel_width: 15.0,
                refract_px,
                chrome_refract_px: (refract_px * 0.55).min(12.0),
                blur_mix,
                ca_px,
                specular: if reduced { 0.08 } else { app.specular_brightness.max(0.28) },
                chrome_specular: if reduced {
                    0.06
                } else {
                    (app.specular_brightness * 0.70).clamp(0.14, 0.34)
                },
                contrast: app.surface_contrast,
                glass_render_cfg,
            }
        } else {
            let chrome_rgb = [
                (base_tint[0] * 0.97 + ar * 0.03).clamp(0.84, 0.99),
                (base_tint[1] * 0.97 + ag * 0.03).clamp(0.84, 0.99),
                (base_tint[2] * 0.97 + ab * 0.03).clamp(0.84, 0.99),
            ];
            let raised = [
                (chrome_rgb[0] - 0.04).max(0.78),
                (chrome_rgb[1] - 0.04).max(0.78),
                (chrome_rgb[2] - 0.04).max(0.78),
                0.96,
            ];
            Self {
                is_dark: false,
                accent: [ar, ag, ab, 1.0],
                accent_secondary: [sr, sg, sb, 1.0],
                glass_tint: [
                    base_tint[0],
                    base_tint[1],
                    base_tint[2],
                    glass_alpha.max(if has_custom_image { 0.64 } else { 0.52 }),
                ],
                chrome_tint: [
                    chrome_rgb[0],
                    chrome_rgb[1],
                    chrome_rgb[2],
                    chrome_alpha.max(if has_custom_image { 0.78 } else { 0.68 }),
                ],
                raised_bg: raised,
                control_bg: if has_custom_image {
                    [1.0, 1.0, 1.0, 0.44]
                } else {
                    [0.09, 0.09, 0.09, 0.065]
                },
                control_hover: if has_custom_image {
                    [1.0, 1.0, 1.0, 0.62]
                } else {
                    [0.09, 0.09, 0.09, 0.12]
                },
                control_border: [0.09, 0.09, 0.09, 0.16],
                active_hairline: border_hairline,
                row_hover: if has_custom_image {
                    [1.0, 1.0, 1.0, 0.40]
                } else {
                    [0.09, 0.09, 0.09, 0.06]
                },
                row_selected: [ar, ag, ab, (0.18 * accent_int).clamp(0.10, 0.34)],
                row_selected_border: [ar, ag, ab, (0.58 * accent_int).clamp(0.28, 0.90)],
                text_primary: [18, 20, 24, 255],
                text_secondary: [42, 46, 54, 255],
                text_muted: [74, 78, 88, 255],
                text_hidden: [82, 86, 94, 230],
                icon_secondary: [0.18, 0.20, 0.24, 1.0],
                icon_muted: [0.34, 0.36, 0.42, 1.0],
                shadow_alpha: 0.14,
                chrome_shadow_alpha: 0.09,
                bevel_width: 15.0,
                refract_px,
                chrome_refract_px: (refract_px * 0.52).min(10.0),
                blur_mix,
                ca_px,
                specular: if reduced {
                    0.06
                } else {
                    (app.specular_brightness * 0.98).clamp(0.24, 0.52)
                },
                chrome_specular: if reduced {
                    0.05
                } else {
                    (app.specular_brightness * 0.64).clamp(0.14, 0.32)
                },
                contrast: app.surface_contrast,
                glass_render_cfg,
            }
        }
    }
}
