use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use wynx_core::ViewMode;
use wynx_fs::{ArchiveFormat, FsEngine, ListSort, OpSnapshot, OpState, is_archive_path};
use wynx_gfx::{
    FrameDrawList, GfxRenderer, GlassPanelInstance, IconInstance, RectInstance, ShadowInstance,
    TextSpan, VectorGlyph, VectorIconInstance,
};

use crate::layout::{RectPx, UiLayoutRects, compute_layout_with_widths};
use crate::settings_view::draw_settings_tab_view;
use crate::state::{
    CompressModalState, ContextMenuAction, ContextMenuState, DropAction, DropTargetHitBox,
    ExplorerState, HitAction, HitBox, ResizePanel, SettingAction, format_tab_title,
};
use crate::theme::ResolvedTheme;

/// Builds the 4-pass render list following the unslop direction:
/// - Quiet neutral Graphite static chrome (`toolbar`, `sidebar`, `inspector`)
/// - Crisp 1.5px vector SDF glyphs (`VectorIconInstance`)
/// - Rich optical Liquid Glass reserved for floating overlays (`status_pill`, `context_menu`, `settings`, `palette`)
pub fn build_frame(
    state: &mut ExplorerState,
    fs: &FsEngine,
    gfx: &mut GfxRenderer,
    width: f32,
    height: f32,
) -> (FrameDrawList, UiLayoutRects) {
    let ops = fs.snapshots();
    let active_op = ops
        .iter()
        .find(|o| !o.state.is_terminal())
        .or_else(|| ops.last());
    let show_queue_bar = active_op.is_some();

    gfx.ensure_brand_logo(crate::brand_logo::build_wynx_brand_logo_rgba);

    let theme = ResolvedTheme::resolve_with_colors(
        &state.config.appearance,
        state.system_is_dark,
        state.gpu_fallback_active,
        state.anim_accent,
        state.anim_secondary,
        state.anim_tint,
    );

    let layout = compute_layout_with_widths(
        width,
        height,
        state.show_inspector,
        show_queue_bar,
        state.config.features.sidebar_width,
        state.config.features.inspector_width,
    );
    state.clamp_scroll(layout.list_body.h);
    state.hit_boxes.clear();
    state.drop_targets.clear();
    state.caption_interactive_rects.clear();
    state.sidebar_resize_rect = None;
    state.inspector_resize_rect = None;
    state.hovered_idx = None;

    if state.drag_state.is_some() {
        let lb = layout.list_body;
        if state.is_home() {
            state.drop_targets.push(DropTargetHitBox {
                x: lb.x,
                y: lb.y,
                w: lb.w,
                h: lb.h,
                label: "Quick Access".into(),
                action: DropAction::PinToQuickAccess,
            });
        } else if state.is_recycle_bin() {
            state.drop_targets.push(DropTargetHitBox {
                x: lb.x,
                y: lb.y,
                w: lb.w,
                h: lb.h,
                label: "Recycle Bin".into(),
                action: DropAction::IntoTrash,
            });
        } else if !state.search_active {
            state.drop_targets.push(DropTargetHitBox {
                x: lb.x,
                y: lb.y,
                w: lb.w,
                h: lb.h,
                label: format_tab_title(&state.current_dir, false, ""),
                action: DropAction::IntoDir(state.current_dir.clone()),
            });
        }
    }

    let mut frame = FrameDrawList {
        glass_cfg: theme.glass_render_cfg,
        ..Default::default()
    };
    let bg_amp = if state.config.appearance.interactive_background
        && !state.config.appearance.reduced_motion
    {
        1.0
    } else {
        0.0
    };
    frame.glass_cfg.bg_anim = [
        state.bg_time,
        state.pointer_uv[0],
        state.pointer_uv[1],
        state.pointer_energy,
    ];
    frame.glass_cfg.bg_ripple = [state.click_uv[0], state.click_uv[1], state.click_age, bg_amp];

    // --- SCENE LAYER (behind floating glass surfaces) ---
    let lh = layout.list_header;
    let lb = layout.list_body;
    let has_custom_image = matches!(
        state.config.appearance.background_style,
        wynx_core::BackgroundStyle::CustomImage
    ) && state.config.appearance.background_image.is_some();
    let list_card_bg = if theme.is_dark {
        [
            theme.chrome_tint[0],
            theme.chrome_tint[1],
            theme.chrome_tint[2],
            if state.config.appearance.reduced_transparency {
                0.90
            } else if has_custom_image {
                0.62
            } else {
                0.48
            },
        ]
    } else {
        [
            1.0,
            1.0,
            1.0,
            if state.config.appearance.reduced_transparency {
                0.92
            } else if has_custom_image {
                0.72
            } else {
                0.58
            },
        ]
    };
    frame.scene_rects.push(
        RectInstance::new(lh.x, lh.y, lh.w, lh.h + lb.h, 20.0, list_card_bg)
            .with_border(theme.control_border, 1.0),
    );
    if state.is_home() {
        draw_home_view(state, &theme, fs, gfx, &layout, &mut frame);
    } else if state.is_options() {
        draw_settings_tab_view(state, &theme, &layout, &mut frame);
    } else {
        let vm = state.view_metrics(lb.x, lb.w);
        if vm.show_column_header {
            draw_list_header(state, &theme, &layout, &mut frame);
            draw_virtualized_rows(state, &theme, fs, gfx, &layout, lb, &mut frame);
        } else {
            let full_body = RectPx {
                x: lh.x,
                y: lh.y + 8.0,
                w: lh.w,
                h: (lh.h + lb.h - 14.0).max(40.0),
            };
            draw_virtualized_rows(state, &theme, fs, gfx, &layout, full_body, &mut frame);
        }
    }

    // --- FLOATING GLASS NAVIGATION & CAPSULE CHROME ---
    draw_toolbar(state, &theme, fs, &layout, &mut frame);

    add_glass_surface(
        &mut frame,
        layout.sidebar,
        20.0,
        &theme,
        if has_custom_image { 0.14 } else { 0.04 },
    );
    draw_sidebar(state, &theme, &layout, &mut frame);

    if let Some(insp) = layout.inspector {
        add_glass_surface(&mut frame, insp, 20.0, &theme, 0.02);
        draw_inspector(state, &theme, fs, gfx, insp, &mut frame);
    }

    let modal_blocking = state.palette_open
        || state.finder_open
        || state.view_menu_open
        || state.context_menu.is_some()
        || state.confirm_delete_paths.is_some()
        || state.compress_modal.is_some();
    if !modal_blocking {
        let sb_handle = RectPx {
            x: layout.sidebar.x + layout.sidebar.w - 3.0,
            y: layout.sidebar.y + 14.0,
            w: 18.0,
            h: (layout.sidebar.h - 28.0).max(24.0),
        };
        state.sidebar_resize_rect = Some(sb_handle);
        add_panel_resize_handle(state, &theme, &mut frame, sb_handle, ResizePanel::Sidebar);

        if let Some(insp) = layout.inspector {
            let insp_handle = RectPx {
                x: insp.x - 15.0,
                y: insp.y + 14.0,
                w: 18.0,
                h: (insp.h - 28.0).max(24.0),
            };
            state.inspector_resize_rect = Some(insp_handle);
            add_panel_resize_handle(
                state,
                &theme,
                &mut frame,
                insp_handle,
                ResizePanel::Inspector,
            );
        }
    }

    // --- FOCUSED FLOATING LIQUID GLASS FOOTER CAPSULES ---
    draw_status_and_queue(state, &theme, active_op, &layout, &mut frame);

    if state.view_menu_open || state.view_menu_anim > 0.01 {
        draw_view_mode_menu(state, &theme, width, height, &mut frame);
    }

    if state.palette_open {
        draw_command_palette(state, &theme, width, height, &mut frame);
    }

    if let Some(menu) = state.context_menu.clone() {
        draw_context_menu(state, &menu, &theme, width, height, &mut frame);
    }

    if let Some(paths) = state.confirm_delete_paths.clone() {
        draw_confirm_delete_modal(state, &paths, &theme, width, height, &mut frame);
    }

    if let Some(modal) = state.compress_modal.clone() {
        draw_compress_modal(state, &modal, &theme, width, height, &mut frame);
    }

    if state.finder_open || state.finder_anim > 0.008 {
        draw_spotlight_finder(state, &theme, fs, gfx, width, height, &mut frame);
    }

    if state.drag_state.is_some() {
        draw_drag_overlay(state, &theme, width, height, &mut frame);
    }

    (frame, layout)
}

/// Quiet structural chrome surface (low-refraction frosted graphite + hairline border).
pub fn add_chrome_surface(
    frame: &mut FrameDrawList,
    rect: RectPx,
    radius: f32,
    theme: &ResolvedTheme,
) {
    frame.shadows.push(ShadowInstance::new(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        12.0,
        4.0,
        theme.chrome_shadow_alpha,
    ));
    let mut panel = GlassPanelInstance::new(rect.x, rect.y, rect.w, rect.h, radius, theme.chrome_tint);
    panel.params = [
        radius,
        theme.bevel_width,
        theme.chrome_refract_px,
        theme.blur_mix,
    ];
    panel.optics = [0.0, theme.chrome_specular, theme.contrast, 0.006];
    frame.glass_panels.push(panel);
}

/// Rich optical Liquid Glass surface for floating overlays (transfer pill, context menu, modals).
pub fn add_glass_surface(
    frame: &mut FrameDrawList,
    rect: RectPx,
    radius: f32,
    theme: &ResolvedTheme,
    extra_opacity: f32,
) {
    frame.shadows.push(ShadowInstance::new(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        16.0,
        6.0,
        theme.shadow_alpha,
    ));
    let mut tint = theme.glass_tint;
    tint[3] = (tint[3] + extra_opacity).clamp(0.20, 0.96);
    let mut panel = GlassPanelInstance::new(rect.x, rect.y, rect.w, rect.h, radius, tint);
    panel.params = [radius, theme.bevel_width, theme.refract_px, theme.blur_mix];
    panel.optics = [theme.ca_px, theme.specular, theme.contrast, 0.008];
    frame.glass_panels.push(panel);
}

/// Topmost Pass-5 surface for modals and context menus so underlying foreground icons/text never bleed through.
#[allow(clippy::too_many_arguments)]
pub fn add_modal_overlay_surface(
    state: &mut ExplorerState,
    frame: &mut FrameDrawList,
    rect: RectPx,
    radius: f32,
    theme: &ResolvedTheme,
    anim: f32,
    screen_w: f32,
    screen_h: f32,
    with_scrim: bool,
) {
    if with_scrim {
        frame.overlay_rects.push(RectInstance::new(
            0.0,
            0.0,
            screen_w,
            screen_h,
            0.0,
            [0.0, 0.0, 0.0, 0.48 * anim],
        ));
    }
    frame.shadows.push(ShadowInstance::new(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        radius,
        22.0,
        8.0,
        theme.shadow_alpha * anim,
    ));
    let backing_alpha = if theme.is_dark { 0.92 * anim } else { 0.96 * anim };
    let backing = [
        theme.chrome_tint[0],
        theme.chrome_tint[1],
        theme.chrome_tint[2],
        backing_alpha,
    ];
    let rim = if theme.is_dark {
        [1.0, 1.0, 1.0, 0.16 * anim]
    } else {
        [0.10, 0.11, 0.14, 0.16 * anim]
    };
    frame.overlay_rects.push(
        RectInstance::new(rect.x, rect.y, rect.w, rect.h, radius, backing).with_border(rim, 1.0),
    );
    state.hit_boxes.push(HitBox {
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: rect.h,
        action: HitAction::Noop,
    });
}

fn draw_toolbar(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    fs: &FsEngine,
    layout: &UiLayoutRects,
    frame: &mut FrameDrawList,
) {
    let tb = layout.toolbar;

    // =========================================================================
    // ROW 0: Browser-Style Tab Strip + Brand Logo + Window Controls
    // =========================================================================
    let row0_y = tb.y + 2.0;
    let tab_h = 34.0;
    let tab_r = 14.0;

    // 1. Floating Translucent Fluent WX Brand Logo (top-left, no ambient glow)
    let brand_w = 42.0;
    let brand_hb = HitBox {
        x: tb.x,
        y: row0_y - 1.0,
        w: brand_w,
        h: tab_h + 2.0,
        action: HitAction::TogglePalette,
    };
    state
        .caption_interactive_rects
        .push([tb.x, row0_y - 1.0, brand_w, tab_h + 2.0]);
    let brand_hov = brand_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    state.brand_hovered = brand_hov;
    let hov = state.brand_hover_anim;

    if hov > 0.01 || state.palette_open {
        let active_k = if state.palette_open { hov.max(0.75) } else { hov };
        let halo_bg = if theme.is_dark {
            [1.0, 1.0, 1.0, 0.08 * active_k]
        } else {
            [1.0, 1.0, 1.0, 0.42 * active_k]
        };
        let halo_rim = if theme.is_dark {
            [1.0, 1.0, 1.0, 0.24 * active_k]
        } else {
            [0.12, 0.14, 0.18, 0.18 * active_k]
        };
        frame.fg_rects.push(
            RectInstance::new(tb.x, row0_y - 1.0, brand_w, tab_h + 2.0, 13.0, halo_bg)
                .with_border(halo_rim, 1.0),
        );
    }

    let logo_size = 33.0 + 4.0 * hov;
    let logo_cx = tb.x + brand_w * 0.5;
    let logo_cy = row0_y + tab_h * 0.5 - 0.6 * hov;
    let lum = 1.0 + 0.08 * hov;
    frame.brand_logo = Some(IconInstance {
        rect: [
            logo_cx - logo_size * 0.5,
            logo_cy - logo_size * 0.5,
            logo_size,
            logo_size,
        ],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        tint: [lum, lum, lum, 0.96 + 0.04 * hov],
    });
    state.hit_boxes.push(brand_hb);

    // 2. Right-aligned Window Controls Glass Capsule (Min / Max / Close) on Row 0
    let win_cap_w = 104.0;
    let win_cap_x = tb.x + tb.w - win_cap_w;
    state
        .caption_interactive_rects
        .push([win_cap_x, row0_y, win_cap_w, tab_h]);
    add_glass_surface(
        frame,
        RectPx {
            x: win_cap_x,
            y: row0_y,
            w: win_cap_w,
            h: tab_h,
        },
        17.0,
        theme,
        0.04,
    );
    for (idx, (glyph, action, hover_col)) in [
        (VectorGlyph::Minimize, HitAction::WinMinimize, theme.control_hover),
        (VectorGlyph::Maximize, HitAction::WinMaximize, theme.control_hover),
        (VectorGlyph::Close, HitAction::WinClose, [0.90, 0.26, 0.30, 0.88]),
    ]
    .into_iter()
    .enumerate()
    {
        let wx = win_cap_x + 6.0 + idx as f32 * 31.0;
        let wy = row0_y + 2.0;
        let hb = HitBox {
            x: wx,
            y: wy,
            w: 30.0,
            h: 30.0,
            action,
        };
        let hovered = hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        if hovered {
            frame
                .fg_rects
                .push(RectInstance::new(wx, wy, 30.0, 30.0, 15.0, hover_col));
        }
        let icon_col = if hovered && glyph == VectorGlyph::Close {
            [1.0, 0.96, 0.96, 1.0]
        } else {
            theme.icon_secondary
        };
        frame.fg_vector_icons.push(VectorIconInstance::new(
            wx + 7.5,
            wy + 7.5,
            15.0,
            glyph,
            icon_col,
        ));
        state.hit_boxes.push(hb);
    }

    // 3. Browser-Style Multi-Tab Strip (with flowy open, close & active-pill glide animations)
    let tabs_x = tb.x + brand_w + 10.0;
    let plus_w = 32.0;
    let tab_gap = 6.0;
    let max_strip_w = (win_cap_x - tabs_x - plus_w - 20.0).max(96.0);
    let tab_count = state.tabs.len().max(1);

    #[derive(Clone)]
    struct VisualTabSlot {
        live_idx: Option<usize>,
        title: String,
        glyph: VectorGlyph,
        search_active: bool,
        anim: f32,
        weight: f32,
    }

    let mut slots: Vec<VisualTabSlot> = Vec::with_capacity(tab_count + state.closing_tabs.len());
    for idx in 0..tab_count {
        let is_active = idx == state.active_tab;
        let tab_dir = state.tab_dir(idx).map(PathBuf::from);
        let tab_search = if is_active {
            state.search_active
        } else {
            state.tabs.get(idx).is_some_and(|t| t.search_active)
        };
        let glyph = if tab_search {
            VectorGlyph::Search
        } else if tab_dir.as_deref().is_some_and(wynx_core::is_home_path) {
            VectorGlyph::Home
        } else if tab_dir.as_deref().is_some_and(wynx_core::is_options_path) {
            VectorGlyph::Sliders
        } else if tab_dir.as_deref().is_some_and(wynx_core::is_recycle_bin_path) {
            VectorGlyph::Trash
        } else if let Some(special) = tab_dir.as_deref().and_then(special_location_glyph) {
            special
        } else {
            VectorGlyph::Folder
        };
        let open_k = state.tabs.get(idx).map_or(1.0, |t| t.open_anim).clamp(0.05, 1.0);
        let eased = 1.0 - (1.0 - open_k).powi(3);
        slots.push(VisualTabSlot {
            live_idx: Some(idx),
            title: state.tab_display_title(idx),
            glyph,
            search_active: tab_search,
            anim: open_k,
            weight: eased,
        });
    }
    // Insert closing tabs at their original relative slot so neighbors glide smoothly together.
    let mut closing_sorted = state.closing_tabs.clone();
    closing_sorted.sort_by_key(|c| c.index);
    for (offset, ct) in closing_sorted.into_iter().enumerate() {
        let insert_at = (ct.index + offset).min(slots.len());
        let anim = ct.anim.clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - anim).powi(3);
        let glyph = if ct.is_search {
            VectorGlyph::Search
        } else if ct.is_home {
            VectorGlyph::Home
        } else if ct.is_trash {
            VectorGlyph::Trash
        } else {
            VectorGlyph::Folder
        };
        slots.insert(
            insert_at,
            VisualTabSlot {
                live_idx: None,
                title: ct.title,
                glyph,
                search_active: ct.is_search,
                anim,
                weight: eased,
            },
        );
    }

    let eff_count: f32 = slots.iter().map(|s| s.weight).sum::<f32>().max(1.0);
    let total_gaps = slots.len().saturating_sub(1) as f32 * tab_gap;
    let base_tab_w = ((max_strip_w - total_gaps) / eff_count).clamp(86.0, 206.0);

    // First pass: resolve each slot X & W so we can draw the gliding active highlight underneath text.
    let mut resolved_rects: Vec<(f32, f32, VisualTabSlot)> = Vec::with_capacity(slots.len());
    let mut cur_tx = tabs_x;
    state.tab_active_target = None;
    for slot in slots {
        let avail_r = win_cap_x - plus_w - 8.0 - cur_tx;
        if avail_r < 24.0 {
            break;
        }
        let tw = (base_tab_w * slot.weight).min(avail_r);
        let weight_k = slot.weight;
        if slot.live_idx == Some(state.active_tab) {
            state.tab_active_target = Some((cur_tx, tw));
        }
        resolved_rects.push((cur_tx, tw, slot));
        cur_tx += tw + (tab_gap * weight_k);
    }

    // Draw background pills for inactive / closing tabs, and the gliding glass capsule for active tab.
    for (tx, tw, slot) in &resolved_rects {
        let is_active = slot.live_idx == Some(state.active_tab);
        if is_active {
            continue;
        }
        let alpha_k = slot.anim.clamp(0.0, 1.0);
        if let Some(idx) = slot.live_idx {
            let tab_hb = HitBox {
                x: *tx,
                y: row0_y,
                w: *tw,
                h: tab_h,
                action: HitAction::SwitchTab(idx),
            };
            let tab_hov = tab_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
            let drop_hov = state.drag_state.is_some() && tab_hov && !slot.search_active;
            let mut bg = if drop_hov {
                [theme.accent[0], theme.accent[1], theme.accent[2], 0.28]
            } else if tab_hov {
                theme.control_hover
            } else {
                theme.control_bg
            };
            bg[3] *= alpha_k;
            let mut border = if drop_hov {
                theme.accent
            } else {
                theme.control_border
            };
            border[3] *= alpha_k;
            frame.fg_rects.push(
                RectInstance::new(*tx, row0_y, *tw, tab_h, tab_r, bg)
                    .with_border(border, if drop_hov { 1.3 } else { 0.85 }),
            );
        } else {
            let mut bg = theme.control_bg;
            bg[3] *= alpha_k * 0.85;
            let mut border = theme.control_border;
            border[3] *= alpha_k * 0.7;
            frame.fg_rects.push(
                RectInstance::new(*tx, row0_y, *tw, tab_h, tab_r, bg).with_border(border, 0.8),
            );
        }
    }

    if let Some((target_x, target_w)) = state.tab_active_target {
        let gx = if state.tab_indicator_init {
            state.tab_active_anim_x
        } else {
            target_x
        };
        let gw = if state.tab_indicator_init {
            state.tab_active_anim_w.max(24.0)
        } else {
            target_w.max(24.0)
        };
        add_glass_surface(
            frame,
            RectPx {
                x: gx,
                y: row0_y,
                w: gw,
                h: tab_h,
            },
            tab_r,
            theme,
            0.12,
        );
        frame.fg_rects.push(
            RectInstance::new(gx, row0_y, gw, tab_h, tab_r, theme.raised_bg)
                .with_glow_border(theme.active_hairline, 1.15),
        );
    }

    // Second pass: register hit boxes, drop targets, icons, labels, and close buttons cleanly on top.
    for (tx, tw, slot) in resolved_rects {
        let alpha_k = slot.anim.clamp(0.0, 1.0);
        if tw < 26.0 {
            continue;
        }
        let is_active = slot.live_idx == Some(state.active_tab);
        let tab_hov = slot.live_idx.is_some()
            && HitBox {
                x: tx,
                y: row0_y,
                w: tw,
                h: tab_h,
                action: HitAction::Noop,
            }
            .contains(state.mouse_pos.0, state.mouse_pos.1);
        let drop_hov =
            state.drag_state.is_some() && !is_active && tab_hov && !slot.search_active;

        if let Some(idx) = slot.live_idx {
            state
                .caption_interactive_rects
                .push([tx, row0_y, tw, tab_h]);
            if state.drag_state.is_some() && !is_active && !slot.search_active {
                state.drop_targets.push(DropTargetHitBox {
                    x: tx,
                    y: row0_y,
                    w: tw,
                    h: tab_h,
                    label: slot.title.clone(),
                    action: DropAction::IntoTab(idx),
                });
            }
        }

        let mut icon_col = if is_active || drop_hov {
            theme.accent
        } else {
            theme.icon_secondary
        };
        icon_col[3] *= alpha_k;
        frame.fg_vector_icons.push(VectorIconInstance::new(
            tx + 10.0,
            row0_y + 10.0,
            14.0,
            slot.glyph,
            icon_col,
        ));

        let show_close = slot.live_idx.is_some() && (tab_count > 1 || tab_hov || is_active);
        let text_reserve_r = if show_close { 26.0 } else { 10.0 };
        if tw > 52.0 {
            let mut txt_col = if is_active || tab_hov || drop_hov {
                theme.text_primary
            } else {
                theme.text_secondary
            };
            txt_col[3] = ((txt_col[3] as f32) * alpha_k).round() as u8;
            frame.fg_texts.push(TextSpan {
                text: slot.title,
                x: tx + 29.0,
                y: row0_y + 8.0,
                max_w: (tw - 29.0 - text_reserve_r).max(12.0),
                max_h: 18.0,
                font_size: 12.5,
                line_height: 18.0,
                color: txt_col,
                bold: is_active,
            });
        }

        if let Some(idx) = slot.live_idx {
            state.hit_boxes.push(HitBox {
                x: tx,
                y: row0_y,
                w: tw,
                h: tab_h,
                action: HitAction::SwitchTab(idx),
            });
            if show_close && tw >= 76.0 {
                let close_hb = HitBox {
                    x: tx + tw - 24.0,
                    y: row0_y + 6.0,
                    w: 20.0,
                    h: 22.0,
                    action: HitAction::CloseTab(idx),
                };
                let close_hov = close_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
                if close_hov {
                    frame.fg_rects.push(RectInstance::new(
                        close_hb.x,
                        close_hb.y + 1.0,
                        20.0,
                        20.0,
                        10.0,
                        [0.90, 0.28, 0.30, 0.72],
                    ));
                }
                let mut close_col = if close_hov {
                    [1.0, 0.96, 0.96, 1.0]
                } else {
                    theme.icon_secondary
                };
                close_col[3] *= alpha_k;
                frame.fg_vector_icons.push(VectorIconInstance::new(
                    close_hb.x + 4.5,
                    close_hb.y + 5.5,
                    11.0,
                    VectorGlyph::Close,
                    close_col,
                ));
                state.hit_boxes.push(close_hb);
            }
        }
    }

    // New Tab (+) button right after tabs
    if cur_tx + plus_w <= win_cap_x - 6.0 {
        state
            .caption_interactive_rects
            .push([cur_tx, row0_y + 1.0, plus_w, tab_h - 2.0]);
        let plus_hb = HitBox {
            x: cur_tx,
            y: row0_y + 1.0,
            w: plus_w,
            h: tab_h - 2.0,
            action: HitAction::NewTab,
        };
        let plus_hov = plus_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        frame.fg_rects.push(
            RectInstance::new(
                plus_hb.x,
                plus_hb.y,
                plus_hb.w,
                plus_hb.h,
                16.0,
                if plus_hov {
                    theme.control_hover
                } else {
                    theme.control_bg
                },
            )
            .with_border(theme.control_border, 0.8),
        );
        frame.fg_vector_icons.push(VectorIconInstance::new(
            plus_hb.x + 9.0,
            plus_hb.y + 9.0,
            14.0,
            VectorGlyph::Plus,
            if plus_hov {
                theme.text_primary
                    .map(|c| c as f32 / 255.0)
            } else {
                theme.icon_secondary
            },
        ));
        state.hit_boxes.push(plus_hb);
    }

    // =========================================================================
    // ROW 1: Floating Liquid Glass Navigation + Address + Search + Actions
    // [< > ^]  [Editable Address Capsule]  [Search]  [Options]  [+ New]
    // =========================================================================
    let row1_y = tb.y + 42.0;
    let cap_h = 38.0;
    let cap_r = 19.0;

    // 1. Navigation Glass Capsule (< > ^ Refresh)
    let nav_x = tb.x;
    let nav_w = 135.0;
    add_glass_surface(
        frame,
        RectPx {
            x: nav_x,
            y: row1_y,
            w: nav_w,
            h: cap_h,
        },
        cap_r,
        theme,
        0.04,
    );
    for (idx, (glyph, action, enabled)) in [
        (VectorGlyph::Back, HitAction::NavBack, state.history_idx > 0),
        (
            VectorGlyph::Forward,
            HitAction::NavForward,
            state.history_idx + 1 < state.history.len(),
        ),
        (
            VectorGlyph::Up,
            HitAction::NavUp,
            !state.is_home()
                && !state.is_options()
                && !state.is_recycle_bin()
                && state.current_dir.parent().is_some(),
        ),
        (
            VectorGlyph::Refresh,
            HitAction::RefreshDir,
            !state.is_home() && !state.is_options(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let bx = nav_x + 6.0 + idx as f32 * 31.0;
        let by = row1_y + 4.0;
        let hb = HitBox {
            x: bx,
            y: by,
            w: 30.0,
            h: 30.0,
            action,
        };
        let hovered = enabled && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        if hovered {
            frame
                .fg_rects
                .push(RectInstance::new(bx, by, 30.0, 30.0, 15.0, theme.control_hover));
        }
        frame.fg_vector_icons.push(VectorIconInstance::new(
            bx + 7.5,
            by + 7.5,
            15.0,
            glyph,
            if enabled {
                theme.icon_secondary
            } else {
                [theme.icon_muted[0], theme.icon_muted[1], theme.icon_muted[2], 0.42]
            },
        ));
        if enabled {
            state.hit_boxes.push(hb);
        }
    }

    // 2. Primary Action Accent Capsule (+ New)
    let new_w = 88.0;
    let new_x = tb.x + tb.w - new_w;
    let new_hb = HitBox {
        x: new_x,
        y: row1_y,
        w: new_w,
        h: cap_h,
        action: HitAction::NewFolder,
    };
    let new_hov = new_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let accent_fill = if new_hov {
        [
            (theme.accent[0] + 0.08).min(1.0),
            (theme.accent[1] + 0.08).min(1.0),
            (theme.accent[2] + 0.08).min(1.0),
            0.98,
        ]
    } else {
        [theme.accent[0], theme.accent[1], theme.accent[2], 0.92]
    };
    frame.shadows.push(ShadowInstance::new(
        new_x,
        row1_y,
        new_w,
        cap_h,
        cap_r,
        14.0,
        5.0,
        theme.shadow_alpha * 0.80,
    ));
    frame.fg_rects.push(
        RectInstance::new(new_x, row1_y, new_w, cap_h, cap_r, accent_fill)
            .with_border([theme.accent_secondary[0], theme.accent_secondary[1], theme.accent_secondary[2], 0.55], 1.2),
    );
    frame.fg_vector_icons.push(VectorIconInstance::new(
        new_x + 14.0,
        row1_y + 11.5,
        15.0,
        VectorGlyph::Plus,
        [1.0, 0.98, 0.98, 1.0],
    ));
    frame.fg_texts.push(TextSpan {
        text: "New".into(),
        x: new_x + 34.0,
        y: row1_y + 10.0,
        max_w: 44.0,
        max_h: 20.0,
        font_size: 13.0,
        line_height: 18.0,
        color: [255, 252, 252, 255],
        bold: true,
    });
    state.hit_boxes.push(new_hb);

    // 3. Smoked Glass Options Capsule
    let options_w = 98.0;
    let options_x = new_x - options_w - 8.0;
    add_glass_surface(
        frame,
        RectPx {
            x: options_x,
            y: row1_y,
            w: options_w,
            h: cap_h,
        },
        cap_r,
        theme,
        0.04,
    );
    let opt_hb = HitBox {
        x: options_x,
        y: row1_y,
        w: options_w,
        h: cap_h,
        action: HitAction::ToggleSettings,
    };
    let opt_hov = opt_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let opt_active = state.is_options();
    if opt_active || opt_hov {
        let ov = if opt_active {
            theme.raised_bg
        } else {
            theme.control_hover
        };
        let mut r = RectInstance::new(options_x, row1_y, options_w, cap_h, cap_r, ov);
        if opt_active {
            r = r.with_glow_border(theme.active_hairline, 1.1);
        }
        frame.fg_rects.push(r);
    }
    frame.fg_vector_icons.push(VectorIconInstance::new(
        options_x + 14.0,
        row1_y + 11.5,
        15.0,
        VectorGlyph::Sliders,
        if opt_active { theme.accent } else { theme.icon_secondary },
    ));
    frame.fg_texts.push(TextSpan {
        text: "Options".into(),
        x: options_x + 34.0,
        y: row1_y + 10.0,
        max_w: 56.0,
        max_h: 20.0,
        font_size: 13.0,
        line_height: 18.0,
        color: if opt_active {
            theme.text_primary
        } else {
            theme.text_secondary
        },
        bold: opt_active,
    });
    state.hit_boxes.push(opt_hb);

    // 4. Single Search Icon Capsule (opens centered blurred Finder)
    let search_w = cap_h;
    let search_x = options_x - search_w - 8.0;
    add_glass_surface(
        frame,
        RectPx {
            x: search_x,
            y: row1_y,
            w: search_w,
            h: cap_h,
        },
        cap_r,
        theme,
        0.04,
    );
    let search_hb = HitBox {
        x: search_x,
        y: row1_y,
        w: search_w,
        h: cap_h,
        action: HitAction::FocusSearch,
    };
    let search_hov = search_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let search_lit = state.finder_open || state.search_active;
    if search_lit || search_hov {
        let ov = if search_lit {
            theme.raised_bg
        } else {
            theme.control_hover
        };
        let mut r = RectInstance::new(search_x, row1_y, search_w, cap_h, cap_r, ov);
        if search_lit {
            r = r.with_glow_border(theme.accent, 1.2);
        }
        frame.fg_rects.push(r);
    }
    frame.fg_vector_icons.push(VectorIconInstance::new(
        search_x + (search_w - 16.0) * 0.5,
        row1_y + (cap_h - 16.0) * 0.5,
        16.0,
        VectorGlyph::Search,
        if search_lit {
            theme.accent
        } else if search_hov {
            if theme.is_dark { [1.0, 1.0, 1.0, 1.0] } else { [0.06, 0.06, 0.08, 1.0] }
        } else {
            theme.icon_secondary
        },
    ));
    if state.search_active {
        frame.fg_rects.push(RectInstance::new(
            search_x + search_w - 10.0,
            row1_y + 6.0,
            5.0,
            5.0,
            2.5,
            theme.accent,
        ));
    }
    state.hit_boxes.push(search_hb);

    // 5. Single Editable Address / Breadcrumb Glass Capsule
    let addr_x = nav_x + nav_w + 8.0;
    let addr_w = (search_x - addr_x - 8.0).max(150.0);
    add_glass_surface(
        frame,
        RectPx {
            x: addr_x,
            y: row1_y,
            w: addr_w,
            h: cap_h,
        },
        cap_r,
        theme,
        0.02,
    );
    draw_breadcrumbs(state, theme, frame, addr_x, row1_y, addr_w, cap_h);

    // =========================================================================
    // ROW 2: Centered Floating "Glass Navigation" Capsule Dock
    // Stacked Vector Icon + Uppercase Label (matching template glass pill dock)
    // =========================================================================
    let dock_y = tb.y + 86.0;
    let dock_h = 54.0;
    let dock_r = 27.0;

    let can_create = !state.is_home() && !state.is_options() && !state.is_recycle_bin();
    let has_sel = !state.is_home() && !state.is_options() && !state.selected.is_empty();
    let has_clip = can_create && state.clipboard.is_some();
    let undo_enabled = fs.undo_label().is_some();
    let redo_enabled = fs.redo_label().is_some();
    let filter_active = state.filter != crate::state::ViewFilter::All;
    let filter_short = match state.filter {
        crate::state::ViewFilter::All => "ALL",
        crate::state::ViewFilter::DirsOnly => "DIRS",
        crate::state::ViewFilter::FilesOnly => "FILES",
    };
    let sort_short = match state.sort {
        ListSort::NameAsc => "A-Z",
        ListSort::NameDesc => "Z-A",
        ListSort::SizeDesc => "SIZE",
        ListSort::ModifiedDesc => "DATE",
        ListSort::TypeAsc => "TYPE",
    };

    let can_expand = can_create
        && state.selected.len() == 1
        && state
            .selected_paths()
            .first()
            .is_some_and(|p| p.is_file() && is_archive_path(p));

    let view_mode = state.config.features.view_mode;
    let dock_items: [(VectorGlyph, &str, bool, bool, HitAction); 17] = [
        (VectorGlyph::Plus, "NEW", can_create, false, HitAction::NewFolder),
        (
            VectorGlyph::Cut,
            "CUT",
            can_create && has_sel,
            false,
            HitAction::ContextAction(ContextMenuAction::Cut),
        ),
        (
            VectorGlyph::Copy,
            "COPY",
            can_create && has_sel,
            false,
            HitAction::ContextAction(ContextMenuAction::Copy),
        ),
        (
            VectorGlyph::Paste,
            "PASTE",
            has_clip,
            false,
            HitAction::ContextAction(ContextMenuAction::Paste),
        ),
        (
            VectorGlyph::Rename,
            "RENAME",
            can_create && has_sel,
            false,
            HitAction::ContextAction(ContextMenuAction::Rename),
        ),
        (
            VectorGlyph::Trash,
            "DELETE",
            has_sel,
            false,
            HitAction::ContextAction(if state.is_recycle_bin() {
                ContextMenuAction::DeletePermanent
            } else {
                ContextMenuAction::Trash
            }),
        ),
        (
            VectorGlyph::File,
            "ZIP",
            can_create && has_sel,
            false,
            HitAction::ContextAction(ContextMenuAction::CompressPrompt),
        ),
        (
            VectorGlyph::Folder,
            "EXPAND",
            can_expand,
            false,
            HitAction::ContextAction(ContextMenuAction::ExpandSubfolder),
        ),
        (
            VectorGlyph::PathLink,
            "PATH",
            true,
            false,
            HitAction::ContextAction(ContextMenuAction::CopyPath),
        ),
        (
            VectorGlyph::Info,
            "PROPS",
            has_sel,
            false,
            HitAction::ContextAction(ContextMenuAction::Properties),
        ),
        (
            VectorGlyph::Share,
            "SHARE",
            has_sel,
            false,
            HitAction::ContextAction(ContextMenuAction::Share),
        ),
        (
            view_mode_glyph(view_mode),
            view_mode.short_label(),
            true,
            state.view_menu_open,
            HitAction::ToggleViewMenu,
        ),
        (VectorGlyph::Filter, filter_short, true, filter_active, HitAction::CycleFilter),
        (
            if state.config.features.show_hidden {
                VectorGlyph::Eye
            } else {
                VectorGlyph::EyeOff
            },
            "HIDDEN",
            true,
            state.config.features.show_hidden,
            HitAction::Setting(SettingAction::ToggleShowHidden),
        ),
        (VectorGlyph::Sort, sort_short, true, false, HitAction::CycleSort),
        (VectorGlyph::Undo, "UNDO", undo_enabled, false, HitAction::Undo),
        (VectorGlyph::Redo, "REDO", redo_enabled, false, HitAction::Redo),
    ];

    let count = dock_items.len() as f32;
    let slot_w = ((tb.w - 36.0) / count).clamp(40.0, 64.0);
    let dock_w = (slot_w * count + 32.0).min(tb.w);
    let dock_x = tb.x + (tb.w - dock_w) * 0.5;

    add_glass_surface(
        frame,
        RectPx {
            x: dock_x,
            y: dock_y,
            w: dock_w,
            h: dock_h,
        },
        dock_r,
        theme,
        0.13,
    );

    if state.dock_hover_alpha > 0.01 {
        let mut hover_col = theme.control_hover;
        hover_col[3] *= state.dock_hover_alpha;
        frame.fg_rects.push(RectInstance::new(
            state.dock_hover_anim_x,
            dock_y + 5.0,
            slot_w - 4.0,
            dock_h - 10.0,
            18.0,
            hover_col,
        ));
    }

    let show_labels = state.config.features.show_dock_labels;
    let mut next_hover_x = None;
    let mut ix = dock_x + (dock_w - slot_w * count) * 0.5;
    for (glyph, label, enabled, active, action) in dock_items {
        let hb = HitBox {
            x: ix + 2.0,
            y: dock_y + 5.0,
            w: slot_w - 4.0,
            h: dock_h - 10.0,
            action,
        };
        let hovered = enabled && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        if hovered {
            next_hover_x = Some(hb.x);
        }

        if active {
            let pill_col = [theme.accent[0], theme.accent[1], theme.accent[2], 0.24];
            let r = RectInstance::new(hb.x, hb.y, hb.w, hb.h, 18.0, pill_col)
                .with_border(theme.active_hairline, 1.0);
            frame.fg_rects.push(r);
        }

        let icon_col = if !enabled {
            [theme.icon_muted[0], theme.icon_muted[1], theme.icon_muted[2], 0.62]
        } else if active {
            theme.accent
        } else if hovered {
            if theme.is_dark { [1.0, 1.0, 1.0, 1.0] } else { [0.06, 0.06, 0.08, 1.0] }
        } else {
            theme.icon_secondary
        };

        let icon_sz = if show_labels { 15.0 } else { 18.0 };
        let icon_y = if show_labels {
            dock_y + 11.0
        } else {
            dock_y + (dock_h - icon_sz) * 0.5
        };
        frame.fg_vector_icons.push(VectorIconInstance::new(
            ix + (slot_w - icon_sz) * 0.5,
            icon_y,
            icon_sz,
            glyph,
            icon_col,
        ));

        if show_labels {
            let approx_text_w = label.len() as f32 * 5.6;
            let label_x = ix + ((slot_w - approx_text_w) * 0.5).max(2.0);
            frame.fg_texts.push(TextSpan {
                text: label.into(),
                x: label_x,
                y: dock_y + 32.0,
                max_w: (slot_w - 4.0).max(24.0),
                max_h: 16.0,
                font_size: 9.5,
                line_height: 14.0,
                color: if !enabled {
                    [
                        theme.text_muted[0],
                        theme.text_muted[1],
                        theme.text_muted[2],
                        178,
                    ]
                } else if active || hovered {
                    theme.text_primary
                } else {
                    theme.text_secondary
                },
                bold: active,
            });
        }

        if enabled {
            state.hit_boxes.push(hb);
        }
        ix += slot_w;
    }
    state.dock_hover_x = next_hover_x;
}

fn draw_breadcrumbs(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    max_w: f32,
    h: f32,
) {
    if let Some(ref edit_buf) = state.path_edit {
        let active_wash = [
            theme.accent[0],
            theme.accent[1],
            theme.accent[2],
            if theme.is_dark { 0.11 } else { 0.08 },
        ];
        frame.fg_rects.push(
            RectInstance::new(x, y, max_w, h, h * 0.5, active_wash)
                .with_border(theme.accent, 1.3),
        );
        frame.fg_vector_icons.push(VectorIconInstance::new(
            x + 14.0,
            y + (h - 14.0) * 0.5,
            14.0,
            VectorGlyph::PathLink,
            theme.accent,
        ));

        let show_pills = max_w > 240.0;
        let right_reserve = if show_pills { 108.0 } else { 18.0 };
        let text_max_w = (max_w - 38.0 - right_reserve).max(60.0);
        let max_chars = ((text_max_w / 7.4).floor() as usize).max(12);
        let char_len = edit_buf.chars().count();
        let display_buf = if char_len > max_chars {
            let skip = char_len - max_chars.saturating_sub(1);
            let tail: String = edit_buf.chars().skip(skip).collect();
            format!("…{tail}|")
        } else {
            format!("{edit_buf}|")
        };

        frame.fg_texts.push(TextSpan {
            text: display_buf,
            x: x + 36.0,
            y: y + 9.0,
            max_w: text_max_w,
            max_h: 20.0,
            font_size: 13.5,
            line_height: 20.0,
            color: theme.text_primary,
            bold: false,
        });
        if show_pills {
            let chip_h = 22.0;
            let chip_y = y + (h - chip_h) * 0.5;
            let esc_w = 38.0;
            let ent_w = 48.0;
            let esc_x = x + max_w - esc_w - 8.0;
            let ent_x = esc_x - ent_w - 6.0;
            draw_capsule_chip(theme, frame, ent_x, chip_y, ent_w, chip_h, "Enter", true);
            draw_capsule_chip(theme, frame, esc_x, chip_y, esc_w, chip_h, "Esc", false);
        }
        state.hit_boxes.push(HitBox {
            x,
            y,
            w: max_w,
            h,
            action: HitAction::FocusPathEdit,
        });
        return;
    }

    let pill_hb = HitBox {
        x,
        y,
        w: max_w,
        h,
        action: HitAction::FocusPathEdit,
    };
    let pill_hovered = pill_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    if pill_hovered {
        let hover_wash = if theme.is_dark {
            [1.0, 1.0, 1.0, 0.045]
        } else {
            [0.0, 0.0, 0.0, 0.035]
        };
        frame.fg_rects.push(
            RectInstance::new(x, y, max_w, h, h * 0.5, hover_wash)
                .with_border(theme.active_hairline, 1.0),
        );
    }
    state.hit_boxes.push(pill_hb);

    let mut chain: Vec<(String, PathBuf)> = Vec::new();
    if wynx_core::is_home_path(&state.current_dir) {
        chain.push(("Home".to_string(), state.current_dir.clone()));
    } else if wynx_core::is_options_path(&state.current_dir) {
        chain.push(("Options".to_string(), state.current_dir.clone()));
    } else if wynx_core::is_recycle_bin_path(&state.current_dir) {
        chain.push(("Recycle Bin".to_string(), state.current_dir.clone()));
    } else {
        let mut cur: Option<&std::path::Path> = Some(state.current_dir.as_path());
        while let Some(p) = cur {
            let label = p
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| p.display().to_string().trim_end_matches('\\').to_string());
            chain.push((label, p.to_path_buf()));
            cur = p.parent();
        }
        chain.reverse();
    }

    let est_width = |items: &[(String, PathBuf)]| -> f32 {
        items
            .iter()
            .map(|(lbl, _)| (lbl.len() as f32 * 8.0 + 24.0).max(40.0))
            .sum::<f32>()
    };
    let mut start_idx = 0usize;
    while start_idx + 1 < chain.len() && est_width(&chain[start_idx..]) > max_w - 84.0 {
        start_idx += 1;
    }

    let mut cx = x + 8.0;
    for (i, (label, path)) in chain.iter().enumerate().skip(start_idx) {
        let seg_w =
            (label.len() as f32 * 8.0 + 18.0).clamp(36.0, (max_w - (cx - x) - 12.0).max(36.0));
        if cx + seg_w > x + max_w - 8.0 {
            break;
        }
        let is_last = i + 1 == chain.len();
        let hb = HitBox {
            x: cx,
            y: y + 5.0,
            w: seg_w,
            h: h - 10.0,
            action: HitAction::NavigatePath(path.clone()),
        };
        let hovered = hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        let can_drop = !is_last
            && !wynx_core::is_home_path(path)
            && !wynx_core::is_recycle_bin_path(path);
        let drop_hov = state.drag_state.is_some() && can_drop && hovered;
        if state.drag_state.is_some() && can_drop {
            state.drop_targets.push(DropTargetHitBox {
                x: hb.x,
                y: hb.y,
                w: hb.w,
                h: hb.h,
                label: label.clone(),
                action: DropAction::IntoDir(path.clone()),
            });
        }

        if drop_hov {
            let bg = [theme.accent[0], theme.accent[1], theme.accent[2], 0.24];
            frame.fg_rects.push(
                RectInstance::new(cx, y + 5.0, seg_w, h - 10.0, 14.0, bg)
                    .with_border(theme.accent, 1.3),
            );
        } else if is_last || hovered {
            let bg = if hovered {
                theme.control_hover
            } else {
                theme.raised_bg
            };
            frame
                .fg_rects
                .push(RectInstance::new(cx, y + 5.0, seg_w, h - 10.0, 14.0, bg));
        }

        frame.fg_texts.push(TextSpan {
            text: label.clone(),
            x: cx + 9.0,
            y: y + 9.0,
            max_w: seg_w - 14.0,
            max_h: 20.0,
            font_size: 13.0,
            line_height: 18.0,
            color: if is_last {
                theme.text_primary
            } else {
                theme.text_secondary
            },
            bold: false,
        });
        state.hit_boxes.push(hb);
        cx += seg_w;

        if !is_last && cx + 16.0 < x + max_w - 12.0 {
            frame.fg_vector_icons.push(VectorIconInstance::new(
                cx + 2.0,
                y + 13.0,
                12.0,
                VectorGlyph::Forward,
                theme.icon_muted,
            ));
            cx += 16.0;
        }
    }

    if pill_hovered && x + max_w - cx > 74.0 {
        let chip_w = 54.0;
        let chip_h = 22.0;
        draw_capsule_chip(
            theme,
            frame,
            x + max_w - chip_w - 8.0,
            y + (h - chip_h) * 0.5,
            chip_w,
            chip_h,
            "Ctrl+L",
            false,
        );
    }
}

fn draw_capsule_chip(
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    accented: bool,
) {
    let r = h * 0.5;
    let (bg, border, text_color) = if accented {
        (
            [theme.accent[0], theme.accent[1], theme.accent[2], 0.24],
            [theme.accent[0], theme.accent[1], theme.accent[2], 0.55],
            theme.text_primary,
        )
    } else if theme.is_dark {
        (
            [1.0, 1.0, 1.0, 0.08],
            [1.0, 1.0, 1.0, 0.16],
            theme.text_secondary,
        )
    } else {
        (
            [0.0, 0.0, 0.0, 0.055],
            [0.0, 0.0, 0.0, 0.14],
            theme.text_secondary,
        )
    };
    frame
        .fg_rects
        .push(RectInstance::new(x, y, w, h, r, bg).with_border(border, 1.0));
    let est_w = label.len() as f32 * 6.0;
    frame.fg_texts.push(TextSpan {
        text: label.into(),
        x: x + ((w - est_w) * 0.5).max(6.0),
        y: y + (h - 15.0) * 0.5,
        max_w: (w - 8.0).max(20.0),
        max_h: 16.0,
        font_size: 11.0,
        line_height: 15.0,
        color: text_color,
        bold: accented,
    });
}

fn add_panel_resize_handle(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    handle: RectPx,
    panel: ResizePanel,
) {
    let hb = HitBox {
        x: handle.x,
        y: handle.y,
        w: handle.w,
        h: handle.h,
        action: HitAction::StartResize(panel),
    };
    let is_active = state.active_resize == Some(panel);
    let is_hovered = hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    if is_active || is_hovered {
        let grip_h = 52.0_f32.min(handle.h * 0.4);
        let grip_y = if is_active || is_hovered {
            (state.mouse_pos.1 - grip_h * 0.5)
                .clamp(handle.y + 8.0, (handle.y + handle.h - grip_h - 8.0).max(handle.y + 8.0))
        } else {
            handle.y + (handle.h - grip_h) * 0.5
        };
        let grip_w = if is_active { 4.0 } else { 3.0 };
        let grip_x = handle.x + (handle.w - grip_w) * 0.5;
        let col = if is_active {
            theme.accent
        } else {
            theme.active_hairline
        };
        frame
            .fg_rects
            .push(RectInstance::new(grip_x, grip_y, grip_w, grip_h, grip_w * 0.5, col));
    }
    state.hit_boxes.push(hb);
}

fn keycap_width(label: &str) -> f32 {
    (label.len() as f32 * 7.2 + 16.0).max(32.0)
}

fn draw_keycap_layer(
    rects: &mut Vec<RectInstance>,
    texts: &mut Vec<TextSpan>,
    theme: &ResolvedTheme,
    x: f32,
    y: f32,
    label: &str,
) {
    let w = keycap_width(label);
    let (bg, border) = if theme.is_dark {
        ([0.07, 0.08, 0.10, 0.92], [1.0, 1.0, 1.0, 0.24])
    } else {
        ([1.0, 1.0, 1.0, 0.96], [0.08, 0.09, 0.11, 0.22])
    };
    rects.push(RectInstance::new(x, y, w, 22.0, 6.0, bg).with_border(border, 1.0));
    texts.push(TextSpan {
        text: label.into(),
        x: x + 8.0,
        y: y + 3.0,
        max_w: w - 12.0,
        max_h: 16.0,
        font_size: 11.5,
        line_height: 16.0,
        color: theme.text_primary,
        bold: true,
    });
}

fn draw_overlay_keycap(
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    x: f32,
    y: f32,
    label: &str,
) {
    draw_keycap_layer(
        &mut frame.overlay_rects,
        &mut frame.overlay_texts,
        theme,
        x,
        y,
        label,
    );
}

fn draw_sidebar_row(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    frame: &mut FrameDrawList,
    sx: f32,
    sy: f32,
    sw: f32,
    label: String,
    glyph: VectorGlyph,
    is_current: bool,
    action: HitAction,
    drop_target: Option<DropAction>,
) {
    let hb = HitBox {
        x: sx,
        y: sy,
        w: sw,
        h: 32.0,
        action,
    };
    let hovered = hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let mut drop_hov = false;
    if let (true, Some(drop_act)) = (state.drag_state.is_some(), drop_target) {
        drop_hov = hovered;
        state.drop_targets.push(DropTargetHitBox {
            x: sx,
            y: sy,
            w: sw,
            h: 32.0,
            label: label.clone(),
            action: drop_act,
        });
    }

    if drop_hov {
        let col = [theme.accent[0], theme.accent[1], theme.accent[2], 0.22];
        frame
            .fg_rects
            .push(RectInstance::new(sx, sy, sw, 32.0, 8.0, col).with_border(theme.accent, 1.3));
    } else if is_current || hovered {
        let col = if is_current {
            theme.raised_bg
        } else {
            theme.row_hover
        };
        let mut r = RectInstance::new(sx, sy, sw, 32.0, 8.0, col);
        if is_current {
            r = r.with_border(theme.active_hairline, 1.0);
        }
        frame.fg_rects.push(r);
    }

    let icon_color = if is_current || drop_hov {
        theme.accent
    } else if glyph == VectorGlyph::Downloads {
        if theme.is_dark {
            [0.36, 0.80, 0.98, 0.92]
        } else {
            [0.10, 0.48, 0.84, 0.95]
        }
    } else if glyph == VectorGlyph::Documents {
        if theme.is_dark {
            [0.96, 0.78, 0.34, 0.92]
        } else {
            [0.78, 0.54, 0.12, 0.95]
        }
    } else {
        theme.icon_muted
    };

    frame.fg_vector_icons.push(VectorIconInstance::new(
        sx + 10.0,
        sy + 8.0,
        16.0,
        glyph,
        icon_color,
    ));

    frame.fg_texts.push(TextSpan {
        text: label,
        x: sx + 34.0,
        y: sy + 6.0,
        max_w: sw - 42.0,
        max_h: 20.0,
        font_size: 14.0,
        line_height: 20.0,
        color: if is_current || drop_hov {
            theme.text_primary
        } else {
            theme.text_secondary
        },
        bold: false,
    });
    state.hit_boxes.push(hb);
}

fn special_location_glyph(path: &Path) -> Option<VectorGlyph> {
    static USERPROFILE_DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let name = path.file_name().and_then(|n| n.to_str())?;
    let is_downloads = name.eq_ignore_ascii_case("Downloads");
    let is_documents = name.eq_ignore_ascii_case("Documents");
    if !is_downloads && !is_documents {
        return None;
    }
    let home_opt = USERPROFILE_DIR.get_or_init(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    let matches_user_root = home_opt.as_ref().is_some_and(|home| {
        path.parent()
            .is_some_and(|p| p == home.as_path() || p == home.join("OneDrive"))
    });
    if matches_user_root {
        Some(if is_downloads {
            VectorGlyph::Downloads
        } else {
            VectorGlyph::Documents
        })
    } else {
        None
    }
}

fn draw_sidebar(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    layout: &UiLayoutRects,
    frame: &mut FrameDrawList,
) {
    let sx = layout.sidebar.x + 12.0;
    let sw = layout.sidebar.w - 24.0;
    let mut sy = layout.sidebar.y + 16.0;
    let max_y = layout.sidebar.y + layout.sidebar.h - 12.0;

    // 1. Locations (Home, Desktop, Downloads, Documents, Pictures, Recycle Bin)
    frame.fg_texts.push(TextSpan {
        text: "Locations".into(),
        x: sx + 8.0,
        y: sy,
        max_w: sw,
        max_h: 18.0,
        font_size: 12.5,
        line_height: 16.0,
        color: theme.text_secondary,
        bold: true,
    });
    sy += 24.0;

    let sidebar_count = state.sidebar.len();
    for idx in 0..sidebar_count {
        let (is_drive, path, label) = {
            let loc = &state.sidebar[idx];
            (loc.is_drive, loc.path.clone(), loc.label.clone())
        };
        if is_drive {
            continue;
        }
        if sy + 32.0 > max_y {
            break;
        }
        let is_current = !state.search_active && state.current_dir == path;
        let glyph = if wynx_core::is_home_path(&path) {
            VectorGlyph::Home
        } else if wynx_core::is_recycle_bin_path(&path) {
            VectorGlyph::Trash
        } else if label.eq_ignore_ascii_case("Downloads") {
            VectorGlyph::Downloads
        } else if label.eq_ignore_ascii_case("Documents") {
            VectorGlyph::Documents
        } else if let Some(special) = special_location_glyph(&path) {
            special
        } else {
            VectorGlyph::Folder
        };
        let drop_act = if wynx_core::is_recycle_bin_path(&path) {
            Some(DropAction::IntoTrash)
        } else if wynx_core::is_home_path(&path) {
            Some(DropAction::PinToQuickAccess)
        } else {
            Some(DropAction::IntoDir(path))
        };
        draw_sidebar_row(
            state,
            theme,
            frame,
            sx,
            sy,
            sw,
            label,
            glyph,
            is_current,
            HitAction::SidebarItem(idx),
            drop_act,
        );
        sy += 35.0;
    }

    // 2. Quick Access (folders pinned in Home -> Quick Access)
    let pinned_folders: Vec<PathBuf> = state
        .config
        .home
        .pinned
        .iter()
        .filter(|p| p.is_dir())
        .cloned()
        .collect();

    if sy + 52.0 <= max_y {
        sy += 12.0;
        let qa_top = sy;
        let qa_row_count = pinned_folders.len().max(1);
        let qa_est_h = (28.0 + qa_row_count as f32 * 35.0).min((max_y - qa_top).max(36.0));

        let qa_zone_hov = state.drag_state.is_some()
            && state.mouse_pos.0 >= sx - 4.0
            && state.mouse_pos.0 <= sx + sw + 4.0
            && state.mouse_pos.1 >= qa_top - 4.0
            && state.mouse_pos.1 <= qa_top + qa_est_h + 4.0;

        if qa_zone_hov {
            frame.fg_rects.push(
                RectInstance::new(
                    sx - 4.0,
                    qa_top - 4.0,
                    sw + 8.0,
                    qa_est_h + 6.0,
                    10.0,
                    [theme.accent[0], theme.accent[1], theme.accent[2], 0.14],
                )
                .with_border(theme.accent, 1.3),
            );
        }

        frame.fg_vector_icons.push(VectorIconInstance::new(
            sx + 6.0,
            sy + 1.5,
            12.0,
            VectorGlyph::Pin,
            if qa_zone_hov {
                theme.accent
            } else {
                theme.icon_secondary
            },
        ));
        frame.fg_texts.push(TextSpan {
            text: if qa_zone_hov {
                "Quick Access · Drop to pin".into()
            } else {
                "Quick Access".into()
            },
            x: sx + 22.0,
            y: sy,
            max_w: (sw - 24.0).max(40.0),
            max_h: 18.0,
            font_size: 12.5,
            line_height: 16.0,
            color: if qa_zone_hov {
                [
                    (theme.accent[0] * 255.0).round() as u8,
                    (theme.accent[1] * 255.0).round() as u8,
                    (theme.accent[2] * 255.0).round() as u8,
                    255,
                ]
            } else {
                theme.text_secondary
            },
            bold: true,
        });
        sy += 24.0;

        if pinned_folders.is_empty() {
            if sy + 28.0 <= max_y {
                frame.fg_texts.push(TextSpan {
                    text: "Drop or pin folders here".into(),
                    x: sx + 10.0,
                    y: sy + 4.0,
                    max_w: (sw - 16.0).max(40.0),
                    max_h: 18.0,
                    font_size: 12.0,
                    line_height: 16.0,
                    color: theme.text_secondary,
                    bold: false,
                });
                sy += 28.0;
            }
        } else {
            for p in pinned_folders {
                if sy + 32.0 > max_y {
                    break;
                }
                let is_current = !state.search_active && state.current_dir == p;
                let label = format_tab_title(&p, false, "");
                let qa_glyph = special_location_glyph(&p).unwrap_or(VectorGlyph::Pin);
                draw_sidebar_row(
                    state,
                    theme,
                    frame,
                    sx,
                    sy,
                    sw,
                    label,
                    qa_glyph,
                    is_current,
                    HitAction::NavigatePath(p),
                    None,
                );
                sy += 35.0;
            }
        }

        // Push Quick Access drop hitbox after its pinned rows so dropping anywhere inside Quick Access pins reliably.
        if state.drag_state.is_some() {
            let actual_h = (sy - qa_top + 6.0).max(qa_est_h);
            state.drop_targets.push(DropTargetHitBox {
                x: sx - 4.0,
                y: qa_top - 4.0,
                w: sw + 8.0,
                h: actual_h,
                label: "Quick Access".into(),
                action: DropAction::PinToQuickAccess,
            });
        }
    }

    // 3. Drives
    let mut drew_drive_gap = false;
    for idx in 0..sidebar_count {
        let (is_drive, path, label) = {
            let loc = &state.sidebar[idx];
            (loc.is_drive, loc.path.clone(), loc.label.clone())
        };
        if !is_drive {
            continue;
        }
        if !drew_drive_gap {
            drew_drive_gap = true;
            sy += 12.0;
            if sy + 24.0 > max_y {
                break;
            }
            frame.fg_texts.push(TextSpan {
                text: "Drives".into(),
                x: sx + 8.0,
                y: sy,
                max_w: sw,
                max_h: 18.0,
                font_size: 12.5,
                line_height: 16.0,
                color: theme.text_secondary,
                bold: true,
            });
            sy += 24.0;
        }
        if sy + 32.0 > max_y {
            break;
        }
        let is_current = !state.search_active && state.current_dir == path;
        draw_sidebar_row(
            state,
            theme,
            frame,
            sx,
            sy,
            sw,
            label,
            VectorGlyph::Drive,
            is_current,
            HitAction::SidebarItem(idx),
            Some(DropAction::IntoDir(path)),
        );
        sy += 35.0;
    }
}

fn draw_inspector(
    state: &ExplorerState,
    theme: &ResolvedTheme,
    fs: &FsEngine,
    gfx: &mut GfxRenderer,
    insp: RectPx,
    frame: &mut FrameDrawList,
) {
    let px = insp.x + 16.0;
    let pw = insp.w - 32.0;
    let mut py = insp.y + 16.0;

    frame.fg_texts.push(TextSpan {
        text: "Inspector".into(),
        x: px,
        y: py,
        max_w: pw,
        max_h: 18.0,
        font_size: 12.0,
        line_height: 16.0,
        color: theme.text_muted,
        bold: false,
    });
    py += 24.0;

    let Some(idx) = state.focused_idx.or_else(|| state.selected.iter().next().copied()) else {
        frame.fg_texts.push(TextSpan {
            text: "No selection".into(),
            x: px,
            y: py + 4.0,
            max_w: pw,
            max_h: 24.0,
            font_size: 13.0,
            line_height: 18.0,
            color: theme.text_muted,
            bold: false,
        });
        return;
    };

    let Some(entry) = state.entries.get(idx) else {
        return;
    };

    let preview_box_h = 96.0;
    let preview_bg = if theme.is_dark {
        [0.06, 0.06, 0.07, 0.60]
    } else {
        [1.0, 1.0, 1.0, 0.65]
    };
    frame.fg_rects.push(
        RectInstance::new(px, py, pw, preview_box_h, 12.0, preview_bg)
            .with_border(theme.control_border, 1.0),
    );
    let uv_opt = gfx.icon_atlas.get_uv(&entry.full_path).or_else(|| {
        fs.thumbnail_or_request(&entry.full_path, 64).map(|bmp| {
            gfx.icon_atlas
                .upload(&gfx.queue, &entry.full_path, bmp.width, bmp.height, &bmp.rgba)
        })
    });
    if let Some(uv) = uv_opt {
        frame.fg_icons.push(IconInstance {
            rect: [px + (pw - 52.0) * 0.5, py + 22.0, 52.0, 52.0],
            uv_rect: uv,
            tint: [1.0, 1.0, 1.0, 1.0],
        });
    }
    py += preview_box_h + 16.0;

    frame.fg_texts.push(TextSpan {
        text: entry.name.clone(),
        x: px,
        y: py,
        max_w: pw,
        max_h: 44.0,
        font_size: 14.0,
        line_height: 20.0,
        color: theme.text_primary,
        bold: true,
    });
    py += 36.0;

    let kind_str = if entry.flags.is_dir() {
        "Folder".to_string()
    } else if entry.ext.is_empty() {
        "File".to_string()
    } else {
        format!("{} file", entry.ext.to_ascii_uppercase())
    };
    let size_str = if entry.flags.is_dir() {
        "--".to_string()
    } else {
        format_bytes(entry.size)
    };
    let mod_str = format_unix_ms(entry.modified_unix_ms);

    let mut attrs = Vec::new();
    if entry.flags.is_readonly() {
        attrs.push("Read-only");
    }
    if entry.flags.is_hidden() {
        attrs.push("Hidden");
    }
    if entry.flags.is_system() {
        attrs.push("System");
    }
    let attr_str = if attrs.is_empty() {
        "Standard".to_string()
    } else {
        attrs.join(", ")
    };

    for (k, v) in [
        ("Kind", kind_str),
        ("Size", size_str),
        ("Modified", mod_str),
        ("Attributes", attr_str),
    ] {
        frame.fg_texts.push(TextSpan {
            text: k.into(),
            x: px,
            y: py,
            max_w: 80.0,
            max_h: 20.0,
            font_size: 12.0,
            line_height: 16.0,
            color: theme.text_muted,
            bold: false,
        });
        frame.fg_texts.push(TextSpan {
            text: v,
            x: px + 80.0,
            y: py,
            max_w: (pw - 80.0).max(40.0),
            max_h: 20.0,
            font_size: 13.0,
            line_height: 18.0,
            color: theme.text_secondary,
            bold: false,
        });
        py += 24.0;
    }
}

fn draw_home_view(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    fs: &FsEngine,
    gfx: &mut GfxRenderer,
    layout: &UiLayoutRects,
    frame: &mut FrameDrawList,
) {
    let lh = layout.list_header;
    let body = layout.list_body;
    let area = RectPx {
        x: lh.x,
        y: lh.y,
        w: lh.w,
        h: lh.h + body.h,
    };
    let modal_blocks = state.palette_open
        || state.context_menu.is_some()
        || state.confirm_delete_paths.is_some()
        || state.compress_modal.is_some();

    let zoom = (state.config.appearance.icon_size / 20.0).clamp(0.82, 1.55);
    let pad_x = 22.0_f32;
    let content_x = area.x + pad_x;
    let content_w = (area.w - pad_x * 2.0).max(200.0);
    let cols = if content_w >= 860.0 * zoom.min(1.18) {
        4usize
    } else if content_w >= 560.0 * zoom.min(1.18) {
        3usize
    } else {
        2usize
    };
    let col_gap = 12.0_f32;
    let card_w = (content_w - col_gap * (cols as f32 - 1.0)) / cols as f32;
    let card_h = (64.0_f32 * zoom).round();
    let pinned_len = state.config.home.pinned.len();
    let pin_rows = if pinned_len == 0 {
        1usize
    } else {
        pinned_len.div_ceil(cols)
    };
    let quick_block_h = if pinned_len == 0 {
        56.0
    } else {
        pin_rows as f32 * (card_h + 10.0)
    };
    let recent_len = state.config.home.recent_files.len();
    let recent_block_h = if recent_len == 0 {
        56.0
    } else {
        recent_len as f32 * 42.0
    };
    state.home_content_height = 24.0 + 34.0 + quick_block_h + 28.0 + 34.0 + recent_block_h + 36.0;
    state.clamp_scroll(body.h);

    let scroll = state.scroll_y;
    let mut cy = area.y + 20.0 - scroll;
    let vis_top = area.y - 6.0;
    let vis_bot = layout.status_pill.y;

    // -------------------------------------------------------------------------
    // SECTION 1: QUICK ACCESS (Pinned Folders & Files)
    // -------------------------------------------------------------------------
    if cy + 28.0 > vis_top && cy < vis_bot {
        frame.scene_texts.push(TextSpan {
            text: "Quick Access".into(),
            x: content_x,
            y: cy,
            max_w: 180.0,
            max_h: 22.0,
            font_size: 15.0,
            line_height: 20.0,
            color: theme.text_primary,
            bold: true,
        });
        let sub = if pinned_len == 0 {
            "Right-click any folder or file to pin here".to_string()
        } else {
            format!("{pinned_len} pinned · Right-click any item to pin or unpin")
        };
        frame.scene_texts.push(TextSpan {
            text: sub,
            x: content_x + 118.0,
            y: cy + 3.0,
            max_w: (content_w - 130.0).max(80.0),
            max_h: 18.0,
            font_size: 12.0,
            line_height: 16.0,
            color: theme.text_secondary,
            bold: false,
        });
    }
    cy += 34.0;

    if pinned_len == 0 {
        if cy + 52.0 > vis_top && cy < vis_bot {
            frame.scene_rects.push(
                RectInstance::new(content_x, cy, content_w, 50.0, 14.0, theme.control_bg)
                    .with_border(theme.control_border, 1.0),
            );
            frame.scene_texts.push(TextSpan {
                text: "No pinned folders or files yet. Right-click any folder or file in WynxExp and choose \"Pin to Quick Access\".".into(),
                x: content_x + 16.0,
                y: cy + 16.0,
                max_w: content_w - 32.0,
                max_h: 20.0,
                font_size: 13.0,
                line_height: 18.0,
                color: theme.text_secondary,
                bold: false,
            });
        }
        cy += 58.0;
    } else {
        let pinned_paths = state.config.home.pinned.clone();
        for (idx, p) in pinned_paths.iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let cx = content_x + col as f32 * (card_w + col_gap);
            let card_y = cy + row as f32 * (card_h + 10.0);
            if card_y + card_h < vis_top || card_y > vis_bot + 72.0 {
                continue;
            }

            let card_hb = HitBox {
                x: cx,
                y: card_y,
                w: card_w,
                h: card_h,
                action: HitAction::OpenPath(p.clone()),
            };
            let unpin_hb = HitBox {
                x: cx + card_w - 28.0,
                y: card_y + 8.0,
                w: 20.0,
                h: 20.0,
                action: HitAction::UnpinPath(p.clone()),
            };
            let card_hov =
                !modal_blocks && card_y < vis_bot && card_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
            let unpin_hov =
                !modal_blocks && card_y < vis_bot && unpin_hb.contains(state.mouse_pos.0, state.mouse_pos.1);

            let card_bg = if card_hov {
                theme.control_hover
            } else {
                theme.control_bg
            };
            let border = if card_hov {
                theme.active_hairline
            } else {
                theme.control_border
            };
            frame.scene_rects.push(
                RectInstance::new(cx, card_y, card_w, card_h, 14.0, card_bg).with_border(border, 1.0),
            );

            let card_icon_sz = (32.0 * zoom).clamp(24.0, 48.0);
            let is_dir = p.is_dir();
            let uv_opt = gfx.icon_atlas.get_uv(p).or_else(|| {
                fs.thumbnail_or_request(p, if card_icon_sz > 38.0 { 64 } else { 48 })
                    .map(|bmp| gfx.icon_atlas.upload(&gfx.queue, p, bmp.width, bmp.height, &bmp.rgba))
            });
            let icon_x = cx + 14.0;
            let icon_y = card_y + (card_h - card_icon_sz) * 0.5;
            if let Some(uv) = uv_opt {
                frame.scene_icons.push(IconInstance {
                    rect: [icon_x, icon_y, card_icon_sz, card_icon_sz],
                    uv_rect: uv,
                    tint: [1.0, 1.0, 1.0, 1.0],
                });
            } else {
                let ph_col = if is_dir {
                    theme.accent
                } else {
                    theme.icon_muted
                };
                frame.scene_rects.push(RectInstance::new(
                    icon_x + 2.0,
                    icon_y + 2.0,
                    (card_icon_sz - 4.0).max(16.0),
                    (card_icon_sz - 4.0).max(16.0),
                    8.0,
                    ph_col,
                ));
            }

            let title = p
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| p.display().to_string());
            let subtitle = if is_dir {
                p.parent()
                    .and_then(|par| par.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Pinned folder")
                    .to_string()
            } else {
                p.parent()
                    .and_then(|par| par.file_name().or_else(|| Some(par.as_os_str())))
                    .and_then(|n| n.to_str())
                    .unwrap_or("Pinned file")
                    .to_string()
            };

            let card_text_x = cx + 24.0 + card_icon_sz;
            let title_fs = (13.5 * (0.82 + 0.18 * zoom)).clamp(12.0, 18.0);
            let sub_fs = (11.5 * (0.85 + 0.15 * zoom)).clamp(10.5, 14.5);
            frame.scene_texts.push(TextSpan {
                text: title,
                x: card_text_x,
                y: card_y + card_h * 0.20,
                max_w: (cx + card_w - card_text_x - 32.0).max(40.0),
                max_h: 22.0,
                font_size: title_fs,
                line_height: (title_fs + 4.0).round(),
                color: theme.text_primary,
                bold: true,
            });
            frame.scene_texts.push(TextSpan {
                text: subtitle,
                x: card_text_x,
                y: card_y + card_h * 0.54,
                max_w: (cx + card_w - card_text_x - 16.0).max(40.0),
                max_h: 18.0,
                font_size: sub_fs,
                line_height: (sub_fs + 4.0).round(),
                color: theme.text_secondary,
                bold: false,
            });

            if card_hov {
                frame.scene_rects.push(RectInstance::new(
                    unpin_hb.x,
                    unpin_hb.y,
                    unpin_hb.w,
                    unpin_hb.h,
                    10.0,
                    if unpin_hov {
                        [0.88, 0.28, 0.30, 0.78]
                    } else {
                        theme.raised_bg
                    },
                ));
                frame.scene_texts.push(TextSpan {
                    text: "x".into(),
                    x: unpin_hb.x + 6.5,
                    y: unpin_hb.y + 1.5,
                    max_w: 14.0,
                    max_h: 16.0,
                    font_size: 11.5,
                    line_height: 15.0,
                    color: theme.text_primary,
                    bold: true,
                });
            }

            if !modal_blocks && card_y < vis_bot {
                state.hit_boxes.push(card_hb);
                if card_hov {
                    state.hit_boxes.push(unpin_hb);
                }
            }
        }
        cy += pin_rows as f32 * (card_h + 10.0);
    }

    cy += 22.0;

    // -------------------------------------------------------------------------
    // SECTION 2: RECENT FILES (Files Opened in WynxExp Only — No Folders)
    // -------------------------------------------------------------------------
    if cy + 28.0 > vis_top && cy < vis_bot {
        frame.scene_texts.push(TextSpan {
            text: "Recent Files".into(),
            x: content_x,
            y: cy,
            max_w: 160.0,
            max_h: 22.0,
            font_size: 15.0,
            line_height: 20.0,
            color: theme.text_primary,
            bold: true,
        });
        frame.scene_texts.push(TextSpan {
            text: "Files opened in WynxExp".into(),
            x: content_x + 112.0,
            y: cy + 3.0,
            max_w: (content_w - 200.0).max(80.0),
            max_h: 18.0,
            font_size: 12.0,
            line_height: 16.0,
            color: theme.text_secondary,
            bold: false,
        });

        if recent_len > 0 && !modal_blocks {
            let clr_w = 64.0;
            let clr_x = content_x + content_w - clr_w;
            let clr_hb = HitBox {
                x: clr_x,
                y: cy - 2.0,
                w: clr_w,
                h: 24.0,
                action: HitAction::ClearRecentFiles,
            };
            let clr_hov = clr_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
            frame.scene_rects.push(
                RectInstance::new(
                    clr_x,
                    cy - 2.0,
                    clr_w,
                    24.0,
                    12.0,
                    if clr_hov {
                        theme.control_hover
                    } else {
                        theme.control_bg
                    },
                )
                .with_border(theme.control_border, 1.0),
            );
            frame.scene_texts.push(TextSpan {
                text: "Clear".into(),
                x: clr_x + 17.0,
                y: cy + 2.0,
                max_w: clr_w - 16.0,
                max_h: 16.0,
                font_size: 11.5,
                line_height: 16.0,
                color: theme.text_secondary,
                bold: false,
            });
            state.hit_boxes.push(clr_hb);
        }
    }
    cy += 32.0;

    if recent_len == 0 {
        if cy + 50.0 > vis_top && cy < vis_bot {
            frame.scene_rects.push(
                RectInstance::new(content_x, cy, content_w, 50.0, 12.0, theme.control_bg)
                    .with_border(theme.control_border, 1.0),
            );
            frame.scene_texts.push(TextSpan {
                text: "No files opened yet. Double-click any file inside WynxExp to see it appear here.".into(),
                x: content_x + 16.0,
                y: cy + 16.0,
                max_w: content_w - 32.0,
                max_h: 20.0,
                font_size: 13.0,
                line_height: 18.0,
                color: theme.text_secondary,
                bold: false,
            });
        }
    } else {
        let recent_items = state.config.home.recent_files.clone();
        for rec in &recent_items {
            let row_h = 38.0_f32;
            if cy + row_h >= vis_top && cy <= vis_bot + 72.0 {
                let hb = HitBox {
                    x: content_x,
                    y: cy,
                    w: content_w,
                    h: row_h,
                    action: HitAction::OpenRecentFile(rec.path.clone()),
                };
                let hovered =
                    !modal_blocks && cy < vis_bot && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
                frame.scene_rects.push(RectInstance::new(
                    content_x,
                    cy,
                    content_w,
                    row_h,
                    10.0,
                    if hovered {
                        theme.row_hover
                    } else {
                        [theme.control_bg[0], theme.control_bg[1], theme.control_bg[2], 0.03]
                    },
                ));

                let uv_opt = gfx.icon_atlas.get_uv(&rec.path).or_else(|| {
                    fs.thumbnail_or_request(&rec.path, 48).map(|bmp| {
                        gfx.icon_atlas
                            .upload(&gfx.queue, &rec.path, bmp.width, bmp.height, &bmp.rgba)
                    })
                });
                let icon_x = content_x + 12.0;
                let icon_y = cy + (row_h - 22.0) * 0.5;
                if let Some(uv) = uv_opt {
                    frame.scene_icons.push(IconInstance {
                        rect: [icon_x, icon_y, 22.0, 22.0],
                        uv_rect: uv,
                        tint: [1.0, 1.0, 1.0, 1.0],
                    });
                } else {
                    frame.scene_rects.push(RectInstance::new(
                        icon_x + 2.0,
                        icon_y + 2.0,
                        18.0,
                        18.0,
                        4.0,
                        theme.icon_muted,
                    ));
                }

                let name = rec
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("File")
                    .to_string();
                let folder = rec
                    .path
                    .parent()
                    .and_then(|p| p.to_str())
                    .unwrap_or("")
                    .to_string();
                let time_str = format_unix_ms(rec.opened_unix_ms);

                let name_w = (content_w * 0.34).clamp(140.0, 280.0);
                let time_w = 132.0;
                let folder_w = (content_w - 48.0 - name_w - time_w - 24.0).max(80.0);

                frame.scene_texts.push(TextSpan {
                    text: name,
                    x: content_x + 44.0,
                    y: cy + 9.0,
                    max_w: name_w,
                    max_h: 20.0,
                    font_size: 13.5,
                    line_height: 18.0,
                    color: theme.text_primary,
                    bold: false,
                });
                frame.scene_texts.push(TextSpan {
                    text: folder,
                    x: content_x + 44.0 + name_w + 12.0,
                    y: cy + 10.0,
                    max_w: folder_w,
                    max_h: 18.0,
                    font_size: 12.0,
                    line_height: 16.0,
                    color: theme.text_muted,
                    bold: false,
                });
                frame.scene_texts.push(TextSpan {
                    text: time_str,
                    x: content_x + content_w - time_w - 12.0,
                    y: cy + 10.0,
                    max_w: time_w,
                    max_h: 18.0,
                    font_size: 12.0,
                    line_height: 16.0,
                    color: theme.text_muted,
                    bold: false,
                });

                if !modal_blocks && cy < vis_bot {
                    state.hit_boxes.push(hb);
                }
            }
            cy += 42.0;
        }
    }
}

fn draw_list_header(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    layout: &UiLayoutRects,
    frame: &mut FrameDrawList,
) {
    let h = layout.list_header;
    frame.scene_rects.push(RectInstance::new(
        h.x + 12.0,
        h.y + h.h - 1.0,
        (h.w - 24.0).max(20.0),
        1.0,
        0.0,
        theme.control_border,
    ));

    let name_col_w = (h.w - 300.0).max(160.0);
    let cols = [
        (
            h.x + 44.0,
            name_col_w - 44.0,
            "Name",
            if state.sort == ListSort::NameAsc {
                ListSort::NameDesc
            } else {
                ListSort::NameAsc
            },
        ),
        (h.x + name_col_w, 108.0, "Size", ListSort::SizeDesc),
        (
            h.x + name_col_w + 112.0,
            165.0,
            "Modified",
            ListSort::ModifiedDesc,
        ),
    ];

    for (cx, cw, label, next_sort) in cols {
        frame.scene_texts.push(TextSpan {
            text: label.into(),
            x: cx,
            y: h.y + 8.0,
            max_w: cw,
            max_h: 18.0,
            font_size: 12.0,
            line_height: 16.0,
            color: theme.text_muted,
            bold: false,
        });
        state.hit_boxes.push(HitBox {
            x: cx,
            y: h.y,
            w: cw,
            h: h.h,
            action: HitAction::SortBy(next_sort),
        });
    }
}

fn draw_virtualized_rows(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    fs: &FsEngine,
    gfx: &mut GfxRenderer,
    layout: &UiLayoutRects,
    body: RectPx,
    frame: &mut FrameDrawList,
) {
    state.last_list_w = body.w;
    let total = state.entries.len();
    if total == 0 {
        let msg = if state.is_loading_dir {
            "Loading"
        } else if state.search_active {
            "No matches"
        } else {
            "Empty folder"
        };
        frame.scene_texts.push(TextSpan {
            text: msg.into(),
            x: body.x + 24.0,
            y: body.y + 24.0,
            max_w: body.w - 40.0,
            max_h: 24.0,
            font_size: 14.0,
            line_height: 20.0,
            color: theme.text_muted,
            bold: false,
        });
        return;
    }

    let mode = state.config.features.view_mode;
    let m = state.view_metrics(body.x, body.w);
    let cols = m.cols.max(1);
    let pitch_y = m.cell_h + m.gap_y;
    let total_rows = total.div_ceil(cols);
    let start_row = (state.scroll_y / pitch_y).floor().max(0.0) as usize;
    let visible_rows = ((body.h + 76.0) / pitch_y).ceil() as usize + 2;
    let end_row = (start_row + visible_rows).min(total_rows);
    let start_idx = (start_row * cols).min(total);
    let end_idx = (end_row * cols).min(total);

    let zoom = (m.icon_sz / 20.0).clamp(0.75, 2.50);
    let icon_req_px = if m.icon_sz > 64.0 {
        128
    } else if m.icon_sz > 38.0 {
        96
    } else {
        64
    };
    let row_font_sz = if mode == ViewMode::Details {
        (14.0 * (0.78 + 0.22 * zoom)).clamp(12.0, 20.0)
    } else {
        13.0
    };
    let row_line_h = (row_font_sz + 5.0).round();
    let meta_font_sz = (12.5 * (0.82 + 0.18 * (state.config.appearance.icon_size / 20.0)))
        .clamp(11.0, 16.5);

    let prefetch_end = (end_idx + cols * 4).min(total);
    for idx in end_idx..prefetch_end {
        let _ = fs.thumbnail_or_request(&state.entries[idx].full_path, icon_req_px);
    }

    let modal_blocks_rows = state.palette_open
        || state.finder_open
        || state.view_menu_open
        || state.context_menu.is_some()
        || state.confirm_delete_paths.is_some()
        || state.compress_modal.is_some();
    let name_col_w = (body.w - 308.0).max(160.0);

    for idx in start_idx..end_idx {
        let row_i = idx / cols;
        let col_i = idx % cols;
        let cell_x = m.start_x + col_i as f32 * (m.cell_w + m.gap_x);
        let cell_y = body.y + (row_i as f32 * pitch_y) - state.scroll_y;
        if cell_y + m.cell_h < body.y - 4.0 {
            continue;
        }

        let entry = &state.entries[idx];
        let is_selected = state.selected.contains(&idx);
        let cell_hb = if mode == ViewMode::Details {
            HitBox {
                x: body.x,
                y: cell_y + 2.0,
                w: (body.w - 12.0).max(40.0),
                h: m.cell_h - 4.0,
                action: HitAction::FileRow(idx),
            }
        } else {
            HitBox {
                x: cell_x,
                y: cell_y,
                w: m.cell_w,
                h: m.cell_h,
                action: HitAction::FileRow(idx),
            }
        };

        let is_hovered = !modal_blocks_rows
            && !layout.status_pill.contains(state.mouse_pos.0, state.mouse_pos.1)
            && cell_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        if is_hovered {
            state.hovered_idx = Some(idx);
        }

        let is_drag_source = state
            .drag_state
            .as_ref()
            .is_some_and(|d| !d.is_external && d.sources.contains(&entry.full_path));
        let can_drop_into_row =
            entry.flags.is_dir() && !is_drag_source && !state.is_recycle_bin();
        let drop_hovered = state.drag_state.is_some() && can_drop_into_row && is_hovered;
        if state.drag_state.is_some()
            && can_drop_into_row
            && cell_y + m.cell_h > body.y
            && cell_y < layout.status_pill.y
        {
            state.drop_targets.push(DropTargetHitBox {
                x: cell_hb.x,
                y: cell_hb.y,
                w: cell_hb.w,
                h: cell_hb.h,
                label: entry.name.clone(),
                action: DropAction::IntoDir(entry.full_path.clone()),
            });
        }

        let corner_r = match mode {
            ViewMode::ExtraLargeIcons | ViewMode::LargeIcons | ViewMode::Tiles | ViewMode::Content => 12.0,
            _ => 8.0,
        };
        if drop_hovered {
            let col = [theme.accent[0], theme.accent[1], theme.accent[2], 0.22];
            frame.scene_rects.push(
                RectInstance::new(cell_hb.x, cell_hb.y, cell_hb.w, cell_hb.h, corner_r, col)
                    .with_border(theme.accent, 1.4),
            );
        } else if is_selected {
            let sel_col = if is_drag_source {
                [
                    theme.row_selected[0],
                    theme.row_selected[1],
                    theme.row_selected[2],
                    theme.row_selected[3] * 0.55,
                ]
            } else {
                theme.row_selected
            };
            frame.scene_rects.push(
                RectInstance::new(cell_hb.x, cell_hb.y, cell_hb.w, cell_hb.h, corner_r, sel_col)
                    .with_glow_border(theme.row_selected_border, 1.2),
            );
        } else if is_hovered {
            frame.scene_rects.push(RectInstance::new(
                cell_hb.x,
                cell_hb.y,
                cell_hb.w,
                cell_hb.h,
                corner_r,
                theme.row_hover,
            ));
        } else if matches!(mode, ViewMode::Tiles | ViewMode::Content) {
            let subtle = [
                theme.control_bg[0],
                theme.control_bg[1],
                theme.control_bg[2],
                theme.control_bg[3] * 0.52,
            ];
            frame.scene_rects.push(
                RectInstance::new(cell_hb.x, cell_hb.y, cell_hb.w, cell_hb.h, corner_r, subtle)
                    .with_border(
                        [
                            theme.control_border[0],
                            theme.control_border[1],
                            theme.control_border[2],
                            theme.control_border[3] * 0.55,
                        ],
                        0.8,
                    ),
            );
        }

        let uv_opt = gfx.icon_atlas.get_uv(&entry.full_path).or_else(|| {
            fs.thumbnail_or_request(&entry.full_path, icon_req_px)
                .map(|bmp| {
                    gfx.icon_atlas.upload(
                        &gfx.queue,
                        &entry.full_path,
                        bmp.width,
                        bmp.height,
                        &bmp.rgba,
                    )
                })
        });
        let icon_alpha = if entry.flags.is_hidden() { 0.68 } else { 1.0 };
        let draw_item_icon = |frame: &mut FrameDrawList, ix: f32, iy: f32, sz: f32| {
            if let Some(uv) = uv_opt {
                frame.scene_icons.push(IconInstance {
                    rect: [ix, iy, sz, sz],
                    uv_rect: uv,
                    tint: [1.0, 1.0, 1.0, icon_alpha],
                });
            } else {
                let col = if entry.flags.is_dir() {
                    [theme.accent[0], theme.accent[1], theme.accent[2], icon_alpha]
                } else {
                    [
                        theme.icon_muted[0],
                        theme.icon_muted[1],
                        theme.icon_muted[2],
                        0.7 * icon_alpha,
                    ]
                };
                let box_sz = (sz - 4.0).max(12.0);
                frame.scene_rects.push(RectInstance::new(
                    ix + 2.0,
                    iy + 2.0,
                    box_sz,
                    box_sz,
                    6.0,
                    col,
                ));
            }
        };

        let display_name = if let Some((r_idx, ref buf)) = state.rename_active {
            if r_idx == idx {
                format!("{buf}|")
            } else {
                entry.name.clone()
            }
        } else if state.search_active && matches!(mode, ViewMode::Details | ViewMode::Content) {
            entry.full_path.display().to_string()
        } else if !state.config.features.show_extensions
            && !entry.flags.is_dir()
            && !entry.ext.is_empty()
        {
            let dot_ext_len = entry.ext.len() + 1;
            if entry.name.len() > dot_ext_len
                && entry.name[entry.name.len() - dot_ext_len..]
                    .eq_ignore_ascii_case(&format!(".{}", entry.ext))
            {
                entry.name[..entry.name.len() - dot_ext_len].to_string()
            } else {
                entry.name.clone()
            }
        } else {
            entry.name.clone()
        };

        let name_color = if entry.flags.is_hidden() {
            if is_selected {
                [
                    theme.text_primary[0],
                    theme.text_primary[1],
                    theme.text_primary[2],
                    230,
                ]
            } else {
                theme.text_hidden
            }
        } else {
            theme.text_primary
        };
        let kind_label = if entry.flags.is_dir() {
            "Folder".to_string()
        } else if entry.ext.is_empty() {
            "File".to_string()
        } else {
            format!("{} file", entry.ext.to_ascii_uppercase())
        };
        let size_str = if entry.flags.is_dir() {
            "--".to_string()
        } else {
            format_bytes(entry.size)
        };

        match mode {
            ViewMode::Details => {
                let text_x = body.x + 26.0 + m.icon_sz;
                let text_y_off = (m.cell_h - row_line_h) * 0.5;
                draw_item_icon(frame, body.x + 12.0, cell_y + (m.cell_h - m.icon_sz) * 0.5, m.icon_sz);
                frame.scene_texts.push(TextSpan {
                    text: display_name,
                    x: text_x,
                    y: cell_y + text_y_off,
                    max_w: (body.x + name_col_w - text_x - 12.0).max(80.0),
                    max_h: m.cell_h - 4.0,
                    font_size: row_font_sz,
                    line_height: row_line_h,
                    color: name_color,
                    bold: entry.flags.is_dir(),
                });
                frame.scene_texts.push(TextSpan {
                    text: size_str,
                    x: body.x + name_col_w,
                    y: cell_y + text_y_off + 1.0,
                    max_w: 100.0,
                    max_h: m.cell_h - 4.0,
                    font_size: meta_font_sz,
                    line_height: row_line_h,
                    color: theme.text_secondary,
                    bold: false,
                });
                frame.scene_texts.push(TextSpan {
                    text: format_unix_ms(entry.modified_unix_ms),
                    x: body.x + name_col_w + 112.0,
                    y: cell_y + text_y_off + 1.0,
                    max_w: 172.0,
                    max_h: m.cell_h - 4.0,
                    font_size: meta_font_sz,
                    line_height: row_line_h,
                    color: theme.text_muted,
                    bold: false,
                });
            }
            ViewMode::ExtraLargeIcons | ViewMode::LargeIcons | ViewMode::MediumIcons => {
                let ix = cell_hb.x + (cell_hb.w - m.icon_sz) * 0.5;
                let iy = cell_hb.y + 8.0;
                draw_item_icon(frame, ix, iy, m.icon_sz);
                let lbl_fs = if mode == ViewMode::MediumIcons { 11.5 } else { 12.5 };
                let max_lbl_w = (cell_hb.w - 10.0).max(36.0);
                let approx_w = display_name.chars().count() as f32 * (lbl_fs * 0.52);
                let tx = if approx_w < max_lbl_w {
                    cell_hb.x + (cell_hb.w - approx_w) * 0.5
                } else {
                    cell_hb.x + 5.0
                };
                frame.scene_texts.push(TextSpan {
                    text: display_name,
                    x: tx,
                    y: iy + m.icon_sz + 5.0,
                    max_w: max_lbl_w,
                    max_h: 32.0,
                    font_size: lbl_fs,
                    line_height: 15.0,
                    color: name_color,
                    bold: entry.flags.is_dir(),
                });
            }
            ViewMode::SmallIcons | ViewMode::List => {
                let ix = cell_hb.x + 8.0;
                let iy = cell_hb.y + (cell_hb.h - m.icon_sz) * 0.5;
                draw_item_icon(frame, ix, iy, m.icon_sz);
                let tx = ix + m.icon_sz + 8.0;
                frame.scene_texts.push(TextSpan {
                    text: display_name,
                    x: tx,
                    y: cell_hb.y + (cell_hb.h - 18.0) * 0.5,
                    max_w: (cell_hb.x + cell_hb.w - tx - 8.0).max(40.0),
                    max_h: 20.0,
                    font_size: 13.0,
                    line_height: 18.0,
                    color: name_color,
                    bold: entry.flags.is_dir(),
                });
            }
            ViewMode::Tiles => {
                let ix = cell_hb.x + 12.0;
                let iy = cell_hb.y + (cell_hb.h - m.icon_sz) * 0.5;
                draw_item_icon(frame, ix, iy, m.icon_sz);
                let tx = ix + m.icon_sz + 12.0;
                let tw = (cell_hb.x + cell_hb.w - tx - 10.0).max(40.0);
                frame.scene_texts.push(TextSpan {
                    text: display_name,
                    x: tx,
                    y: cell_hb.y + 9.0,
                    max_w: tw,
                    max_h: 20.0,
                    font_size: 13.5,
                    line_height: 18.0,
                    color: name_color,
                    bold: entry.flags.is_dir(),
                });
                let sub = if entry.flags.is_dir() {
                    kind_label
                } else {
                    format!("{kind_label} · {size_str}")
                };
                frame.scene_texts.push(TextSpan {
                    text: sub,
                    x: tx,
                    y: cell_hb.y + 30.0,
                    max_w: tw,
                    max_h: 18.0,
                    font_size: 11.5,
                    line_height: 16.0,
                    color: theme.text_muted,
                    bold: false,
                });
            }
            ViewMode::Content => {
                let ix = cell_hb.x + 14.0;
                let iy = cell_hb.y + (cell_hb.h - m.icon_sz) * 0.5;
                draw_item_icon(frame, ix, iy, m.icon_sz);
                let tx = ix + m.icon_sz + 14.0;
                let right_meta_w = 188.0_f32.min(cell_hb.w * 0.36);
                let name_w = (cell_hb.x + cell_hb.w - right_meta_w - tx - 16.0).max(80.0);
                frame.scene_texts.push(TextSpan {
                    text: display_name,
                    x: tx,
                    y: cell_hb.y + 8.0,
                    max_w: name_w,
                    max_h: 20.0,
                    font_size: 13.5,
                    line_height: 18.0,
                    color: name_color,
                    bold: entry.flags.is_dir(),
                });
                frame.scene_texts.push(TextSpan {
                    text: format!("Type: {kind_label}"),
                    x: tx,
                    y: cell_hb.y + 29.0,
                    max_w: name_w,
                    max_h: 18.0,
                    font_size: 11.5,
                    line_height: 16.0,
                    color: theme.text_muted,
                    bold: false,
                });
                let rx = cell_hb.x + cell_hb.w - right_meta_w - 12.0;
                frame.scene_texts.push(TextSpan {
                    text: format!("Modified: {}", format_unix_ms(entry.modified_unix_ms)),
                    x: rx,
                    y: cell_hb.y + 9.0,
                    max_w: right_meta_w,
                    max_h: 18.0,
                    font_size: 11.5,
                    line_height: 16.0,
                    color: theme.text_secondary,
                    bold: false,
                });
                frame.scene_texts.push(TextSpan {
                    text: if entry.flags.is_dir() {
                        "Directory".into()
                    } else {
                        format!("Size: {size_str}")
                    },
                    x: rx,
                    y: cell_hb.y + 29.0,
                    max_w: right_meta_w,
                    max_h: 18.0,
                    font_size: 11.5,
                    line_height: 16.0,
                    color: theme.text_muted,
                    bold: false,
                });
            }
        }

        if !modal_blocks_rows && cell_y < layout.status_pill.y {
            state.hit_boxes.push(cell_hb);
        }
    }

    let total_h = total_rows as f32 * pitch_y;
    if body.h > 4.0 && total_h > body.h {
        let track_x = body.x + body.w - 6.0;
        let min_thumb = 24.0_f32.min(body.h);
        let thumb_h = ((body.h / total_h) * body.h).clamp(min_thumb, body.h);
        let max_scroll = (total_h - body.h).max(1.0);
        let thumb_y = body.y + (state.scroll_y / max_scroll) * (body.h - thumb_h);
        frame.scene_rects.push(RectInstance::new(
            track_x,
            thumb_y,
            4.0,
            thumb_h,
            2.0,
            theme.control_border,
        ));
    }
}

fn draw_status_and_queue(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    active_op: Option<&OpSnapshot>,
    layout: &UiLayoutRects,
    frame: &mut FrameDrawList,
) {
    let sb = layout.status_pill;
    let show_twin_pills = active_op.is_none() && sb.w >= 540.0;
    let left_rect = if show_twin_pills {
        RectPx {
            x: sb.x,
            y: sb.y,
            w: sb.w - 246.0,
            h: sb.h,
        }
    } else {
        sb
    };
    let pill_r = (left_rect.h * 0.5).min(24.0);
    add_glass_surface(frame, left_rect, pill_r, theme, 0.08);

    let summary = if state.search_active {
        let source = if state.service_connected {
            "wynx-service"
        } else {
            "Local index"
        };
        format!(
            "{} results · {:.2} ms · {}",
            state.entries.len(),
            state.search_elapsed_ms,
            source,
        )
    } else if state.is_home() {
        format!(
            "Home · {} pinned · {} recent files",
            state.config.home.pinned.len(),
            state.config.home.recent_files.len(),
        )
    } else if state.is_recycle_bin() {
        format!(
            "Recycle Bin · {} items · {} selected",
            state.entries.len(),
            state.selected.len()
        )
    } else if state.status_message != "Ready" && !state.status_message.starts_with("Loaded ") {
        format!(
            "{} items · {} selected · {}",
            state.entries.len(),
            state.selected.len(),
            state.status_message
        )
    } else {
        format!(
            "{} items · {} selected",
            state.entries.len(),
            state.selected.len()
        )
    };

    frame.fg_texts.push(TextSpan {
        text: summary,
        x: left_rect.x + 18.0,
        y: left_rect.y + 13.0,
        max_w: (left_rect.w - 36.0).max(80.0),
        max_h: 20.0,
        font_size: 13.0,
        line_height: 18.0,
        color: theme.text_secondary,
        bold: false,
    });

    if show_twin_pills {
        // Twin dark/glass capsule pills at bottom-right (matching template footer pills).
        let cap_y = sb.y + 2.0;
        let cap_h = 40.0;
        let cap_r = 20.0;
        let insp_w = 112.0;
        let key_w = 122.0;
        let key_x = sb.x + sb.w - key_w;
        let insp_x = key_x - insp_w - 8.0;

        for (px, pw, glyph, label, active, action) in [
            (
                insp_x,
                insp_w,
                VectorGlyph::Inspector,
                "Inspector",
                state.show_inspector,
                HitAction::ToggleInspector,
            ),
            (
                key_x,
                key_w,
                VectorGlyph::Menu,
                "Shortcuts",
                state.palette_open,
                HitAction::TogglePalette,
            ),
        ] {
            add_glass_surface(
                frame,
                RectPx {
                    x: px,
                    y: cap_y,
                    w: pw,
                    h: cap_h,
                },
                cap_r,
                theme,
                0.14,
            );
            let hb = HitBox {
                x: px,
                y: cap_y,
                w: pw,
                h: cap_h,
                action,
            };
            let hovered = hb.contains(state.mouse_pos.0, state.mouse_pos.1);
            if active || hovered {
                let mut r = RectInstance::new(
                    px,
                    cap_y,
                    pw,
                    cap_h,
                    cap_r,
                    if active {
                        theme.raised_bg
                    } else {
                        theme.control_hover
                    },
                );
                if active {
                    r = r.with_border(theme.active_hairline, 1.0);
                }
                frame.fg_rects.push(r);
            }
            frame.fg_vector_icons.push(VectorIconInstance::new(
                px + 14.0,
                cap_y + 12.5,
                15.0,
                glyph,
                if active {
                    theme.accent
                } else {
                    theme.icon_secondary
                },
            ));
            frame.fg_texts.push(TextSpan {
                text: label.into(),
                x: px + 34.0,
                y: cap_y + 11.0,
                max_w: pw - 42.0,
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

    if let Some(op) = active_op {
        let qy = sb.y + 40.0;
        let bar_w = (sb.w * 0.34).clamp(132.0, 300.0);
        let bar_x = sb.x + sb.w - bar_w - 156.0;
        let frac = op.progress_fraction();

        let state_txt = match &op.state {
            OpState::Running => {
                let mbps = op.speed_bps / (1024.0 * 1024.0);
                if mbps > 0.05 {
                    format!("{} ({mbps:.1} MB/s)", op.label)
                } else {
                    format!("{} ({}/{})", op.label, op.items_done, op.items_total.max(1))
                }
            }
            OpState::Paused => format!("{} · Paused", op.label),
            OpState::Completed => format!("{} · Done", op.label),
            OpState::Cancelled => format!("{} · Cancelled", op.label),
            OpState::Failed(e) => format!("{} · Failed: {e}", op.label),
            OpState::Queued => format!("{} · Queued", op.label),
        };

        frame.fg_texts.push(TextSpan {
            text: state_txt,
            x: sb.x + 18.0,
            y: qy + 4.0,
            max_w: (bar_x - sb.x - 24.0).max(100.0),
            max_h: 18.0,
            font_size: 13.0,
            line_height: 18.0,
            color: theme.text_primary,
            bold: false,
        });

        if bar_x > sb.x + 120.0 {
            frame.fg_rects.push(RectInstance::new(
                bar_x,
                qy + 10.0,
                bar_w,
                6.0,
                3.0,
                theme.control_hover,
            ));
            let fill_col = match op.state {
                OpState::Failed(_) => [0.90, 0.28, 0.30, 1.0],
                OpState::Completed => [0.30, 0.76, 0.54, 1.0],
                _ => theme.accent,
            };
            frame.fg_rects.push(RectInstance::new(
                bar_x,
                qy + 10.0,
                (bar_w * frac).max(6.0),
                6.0,
                3.0,
                fill_col,
            ));
        }

        if !op.state.is_terminal() {
            let pause_x = sb.x + sb.w - 144.0;
            let cancel_x = sb.x + sb.w - 76.0;

            frame.fg_rects.push(
                RectInstance::new(pause_x, qy, 64.0, 28.0, 14.0, theme.control_bg)
                    .with_border(theme.control_border, 1.0),
            );
            frame.fg_texts.push(TextSpan {
                text: if matches!(op.state, OpState::Paused) {
                    "Resume".into()
                } else {
                    "Pause".into()
                },
                x: pause_x + 12.0,
                y: qy + 5.0,
                max_w: 50.0,
                max_h: 18.0,
                font_size: 12.0,
                line_height: 16.0,
                color: theme.text_primary,
                bold: false,
            });
            state.hit_boxes.push(HitBox {
                x: pause_x,
                y: qy,
                w: 64.0,
                h: 28.0,
                action: HitAction::TogglePauseOp(op.id),
            });

            frame.fg_rects.push(
                RectInstance::new(cancel_x, qy, 64.0, 28.0, 14.0, [0.72, 0.22, 0.24, 0.72])
                    .with_border([0.90, 0.34, 0.36, 0.45], 1.0),
            );
            frame.fg_texts.push(TextSpan {
                text: "Cancel".into(),
                x: cancel_x + 12.0,
                y: qy + 5.0,
                max_w: 50.0,
                max_h: 18.0,
                font_size: 12.0,
                line_height: 16.0,
                color: [255, 240, 240, 255],
                bold: false,
            });
            state.hit_boxes.push(HitBox {
                x: cancel_x,
                y: qy,
                w: 64.0,
                h: 28.0,
                action: HitAction::CancelOp(op.id),
            });
        }
    }
}

fn draw_context_menu(
    state: &mut ExplorerState,
    menu: &ContextMenuState,
    theme: &ResolvedTheme,
    width: f32,
    height: f32,
    frame: &mut FrameDrawList,
) {
    let has_clipboard = state.clipboard.is_some();

    let items: Vec<(&str, &str, ContextMenuAction, bool, bool)> = if let Some(ref target) = menu.target_path {
        let pinned = state.config.home.is_pinned(target);
        let pin_label = if pinned {
            "Unpin from Quick Access"
        } else {
            "Pin to Quick Access"
        };
        let is_file = target.is_file();
        let mut out = vec![("Open", "Enter", ContextMenuAction::Open, true, false)];
        if is_file {
            out.push((
                "Open with...",
                "",
                ContextMenuAction::OpenWith,
                true,
                false,
            ));
            out.push((
                "Open containing folder",
                "",
                ContextMenuAction::OpenContainingFolder,
                true,
                false,
            ));
        } else {
            out.push((
                "Open in new tab",
                "Mid-click",
                ContextMenuAction::OpenInNewTab,
                true,
                false,
            ));
        }
        out.push((pin_label, "", ContextMenuAction::TogglePin, true, false));
        if menu.from_recent {
            out.push((
                "Remove from Recent",
                "",
                ContextMenuAction::RemoveRecent,
                true,
                false,
            ));
        }
        out.push(("Copy path", "", ContextMenuAction::CopyPath, true, false));
        out.push((
            "Properties",
            "Alt+Enter",
            ContextMenuAction::Properties,
            true,
            false,
        ));
        out
    } else if state.is_recycle_bin() && menu.target_row.is_some() {
        vec![
            ("Restore", "", ContextMenuAction::RestoreFromTrash, true, false),
            (
                "Delete permanently",
                "Shift+Del",
                ContextMenuAction::DeletePermanent,
                true,
                true,
            ),
            (
                "Properties",
                "Alt+Enter",
                ContextMenuAction::Properties,
                true,
                false,
            ),
        ]
    } else if menu.target_row.is_some() {
        let first_sel = state.selected_paths().into_iter().next();
        let pinned = first_sel
            .as_ref()
            .is_some_and(|p| state.config.home.is_pinned(p));
        let pin_label = if pinned {
            "Unpin from Quick Access"
        } else {
            "Pin to Quick Access"
        };
        let is_img = first_sel.as_ref().is_some_and(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif"
                    )
                })
        });
        let is_archive = state.selected.len() == 1
            && first_sel
                .as_ref()
                .is_some_and(|p| p.is_file() && is_archive_path(p));
        let mut items = vec![("Open", "Enter", ContextMenuAction::Open, true, false)];
        if state.selected.len() == 1 && first_sel.as_ref().is_some_and(|p| p.is_file()) {
            items.push((
                "Open with...",
                "",
                ContextMenuAction::OpenWith,
                true,
                false,
            ));
        } else if first_sel.as_ref().is_some_and(|p| p.is_dir()) {
            items.push((
                "Open in new tab",
                "Mid-click",
                ContextMenuAction::OpenInNewTab,
                true,
                false,
            ));
        }
        items.push((pin_label, "", ContextMenuAction::TogglePin, true, false));
        if is_archive {
            items.push((
                "Extract here",
                "",
                ContextMenuAction::ExpandHere,
                true,
                false,
            ));
            items.push((
                "Extract to subfolder",
                "",
                ContextMenuAction::ExpandSubfolder,
                true,
                false,
            ));
            items.push((
                "Extract to folder...",
                "",
                ContextMenuAction::ExpandPickDest,
                true,
                false,
            ));
        }
        items.push((
            "Compress to...",
            "",
            ContextMenuAction::CompressPrompt,
            true,
            false,
        ));
        if is_img {
            items.push((
                "Set as background",
                "",
                ContextMenuAction::SetAsBackground,
                true,
                false,
            ));
        }
        items.extend([
            ("Copy", "Ctrl+C", ContextMenuAction::Copy, true, false),
            ("Cut", "Ctrl+X", ContextMenuAction::Cut, true, false),
            (
                "Paste here",
                "Ctrl+V",
                ContextMenuAction::Paste,
                has_clipboard,
                false,
            ),
            ("Rename", "F2", ContextMenuAction::Rename, true, false),
            ("Copy path", "", ContextMenuAction::CopyPath, true, false),
            ("Share", "", ContextMenuAction::Share, true, false),
            (
                "Move to Recycle Bin",
                "Del",
                ContextMenuAction::Trash,
                true,
                true,
            ),
            (
                "Delete permanently",
                "Shift+Del",
                ContextMenuAction::DeletePermanent,
                true,
                true,
            ),
            (
                "Properties",
                "Alt+Enter",
                ContextMenuAction::Properties,
                true,
                false,
            ),
        ]);
        items
    } else {
        let cur_pinned = state.config.home.is_pinned(&state.current_dir);
        let cur_pin_label = if cur_pinned {
            "Unpin folder from Quick Access"
        } else {
            "Pin folder to Quick Access"
        };
        vec![
            (
                cur_pin_label,
                "",
                ContextMenuAction::TogglePinCurrentDir,
                !state.is_home() && !state.is_recycle_bin(),
                false,
            ),
            (
                "New folder",
                "Ctrl+Shift+N",
                ContextMenuAction::NewFolder,
                true,
                false,
            ),
            (
                "New text file",
                "",
                ContextMenuAction::NewFile,
                true,
                false,
            ),
            (
                "Paste here",
                "Ctrl+V",
                ContextMenuAction::Paste,
                has_clipboard,
                false,
            ),
            ("Copy path", "", ContextMenuAction::CopyPath, true, false),
            (
                if state.config.features.show_hidden {
                    "Hide hidden files"
                } else {
                    "Show hidden files"
                },
                "Ctrl+H",
                ContextMenuAction::ToggleShowHidden,
                true,
                false,
            ),
            ("Refresh", "F5", ContextMenuAction::Refresh, true, false),
            (
                "Options",
                "Ctrl+,",
                ContextMenuAction::OpenSettings,
                true,
                false,
            ),
        ]
    };

    let anim = state.context_anim.clamp(0.1, 1.0);
    let mw = 264.0_f32;
    let item_h = 32.0_f32;
    let mh = 16.0 + items.len() as f32 * item_h;
    let mx = menu.x.clamp(12.0, (width - mw - 12.0).max(12.0));
    let my = menu.y.clamp(12.0, (height - mh - 12.0).max(12.0)) + (1.0 - anim) * 8.0;

    // Nested radius: 16px outer - 8px padding = 8px inner item radius
    add_modal_overlay_surface(
        state,
        frame,
        RectPx {
            x: mx,
            y: my,
            w: mw,
            h: mh,
        },
        16.0,
        theme,
        anim,
        width,
        height,
        false,
    );

    let mut iy = my + 8.0;
    for (label, shortcut, action, enabled, destructive) in items {
        let hb = HitBox {
            x: mx + 8.0,
            y: iy,
            w: mw - 16.0,
            h: item_h,
            action: HitAction::ContextAction(action),
        };
        let hovered = enabled && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        if hovered {
            let hover_col = if destructive {
                [0.86, 0.26, 0.28, 0.28]
            } else {
                theme.raised_bg
            };
            frame
                .overlay_rects
                .push(RectInstance::new(hb.x, hb.y, hb.w, hb.h, 8.0, hover_col));
        }

        let label_col = if !enabled {
            theme.text_muted
        } else if destructive && hovered {
            [248, 224, 226, 255]
        } else {
            theme.text_primary
        };
        frame.overlay_texts.push(TextSpan {
            text: label.into(),
            x: mx + 16.0,
            y: iy + 7.0,
            max_w: 152.0,
            max_h: 20.0,
            font_size: 13.0,
            line_height: 18.0,
            color: label_col,
            bold: false,
        });

        if !shortcut.is_empty() {
            let kw = keycap_width(shortcut);
            draw_overlay_keycap(theme, frame, mx + mw - kw - 12.0, iy + 5.0, shortcut);
        }

        if enabled {
            state.hit_boxes.push(hb);
        }
        iy += item_h;
    }
}

fn view_mode_glyph(mode: ViewMode) -> VectorGlyph {
    match mode {
        ViewMode::ExtraLargeIcons => VectorGlyph::ViewExtraLarge,
        ViewMode::LargeIcons => VectorGlyph::ViewLarge,
        ViewMode::MediumIcons => VectorGlyph::ViewMedium,
        ViewMode::SmallIcons => VectorGlyph::ViewSmall,
        ViewMode::List => VectorGlyph::ViewList,
        ViewMode::Details => VectorGlyph::ViewDetails,
        ViewMode::Tiles => VectorGlyph::ViewTiles,
        ViewMode::Content => VectorGlyph::ViewContent,
    }
}

fn draw_view_mode_menu(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    width: f32,
    height: f32,
    frame: &mut FrameDrawList,
) {
    let raw = state.view_menu_anim.clamp(0.02, 1.0);
    let anim = 1.0 - (1.0 - raw).powi(3);
    let mw = 232.0_f32;
    let item_h = 33.0_f32;
    let mh = 16.0 + ViewMode::ALL.len() as f32 * item_h;
    let (ax, ay) = state.view_menu_anchor.unwrap_or((width * 0.5, 148.0));
    let mx = (ax - mw * 0.5).clamp(12.0, (width - mw - 12.0).max(12.0));
    let my = ay.clamp(12.0, (height - mh - 12.0).max(12.0)) + (1.0 - anim) * 8.0;

    add_modal_overlay_surface(
        state,
        frame,
        RectPx {
            x: mx,
            y: my,
            w: mw,
            h: mh,
        },
        16.0,
        theme,
        anim,
        width,
        height,
        false,
    );

    let active_mode = state.config.features.view_mode;
    let mut iy = my + 8.0;
    for mode in ViewMode::ALL {
        let is_cur = mode == active_mode;
        let hb = HitBox {
            x: mx + 8.0,
            y: iy,
            w: mw - 16.0,
            h: item_h,
            action: HitAction::Setting(SettingAction::SetViewMode(mode)),
        };
        let hovered = state.view_menu_open && hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        if is_cur || hovered {
            let fill = if is_cur {
                [theme.accent[0], theme.accent[1], theme.accent[2], 0.20 * anim]
            } else {
                [theme.raised_bg[0], theme.raised_bg[1], theme.raised_bg[2], theme.raised_bg[3] * anim]
            };
            let mut r = RectInstance::new(hb.x, hb.y, hb.w, hb.h, 8.0, fill);
            if is_cur {
                r = r.with_glow_border(theme.accent, 1.0);
            }
            frame.overlay_rects.push(r);
        }

        if is_cur {
            frame.overlay_rects.push(RectInstance::new(
                mx + 15.0,
                iy + 14.0,
                5.0,
                5.0,
                2.5,
                theme.accent,
            ));
        }

        frame.overlay_vector_icons.push(VectorIconInstance::new(
            mx + 28.0,
            iy + 8.5,
            16.0,
            view_mode_glyph(mode),
            if is_cur {
                theme.accent
            } else if hovered {
                if theme.is_dark { [1.0, 1.0, 1.0, 1.0] } else { [0.06, 0.06, 0.08, 1.0] }
            } else {
                theme.icon_secondary
            },
        ));

        let mut tc = if is_cur || hovered {
            theme.text_primary
        } else {
            theme.text_secondary
        };
        tc[3] = ((tc[3] as f32) * anim).round() as u8;
        frame.overlay_texts.push(TextSpan {
            text: mode.label().into(),
            x: mx + 52.0,
            y: iy + 7.5,
            max_w: mw - 66.0,
            max_h: 20.0,
            font_size: 13.0,
            line_height: 18.0,
            color: tc,
            bold: is_cur,
        });

        if state.view_menu_open {
            state.hit_boxes.push(hb);
        }
        iy += item_h;
    }
}

fn draw_spotlight_finder(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    fs: &FsEngine,
    gfx: &mut GfxRenderer,
    width: f32,
    height: f32,
    frame: &mut FrameDrawList,
) {
    state.sync_search_cursor_bounds();
    let t = state.finder_anim.clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - t).powi(3);
    frame.overlay_blur_strength = eased;

    // Very subtle full-window veil + click-anywhere-outside to dismiss cleanly.
    let scrim = if theme.is_dark {
        [0.02, 0.03, 0.05, 0.12 * eased]
    } else {
        [0.94, 0.96, 1.0, 0.10 * eased]
    };
    if state.finder_open {
        state.hit_boxes.push(HitBox {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
            action: HitAction::CloseFinder,
        });
    }

    let has_query = !state.search_text.trim().is_empty();
    let max_preview = if has_query && state.search_active {
        state.entries.len().min(7)
    } else {
        0
    };
    let card_w = 760.0_f32.min((width - 48.0).max(360.0)) * (0.96 + 0.04 * eased);
    let input_h = 56.0_f32;
    let header_h = 84.0_f32;
    let body_h = if has_query {
        if max_preview == 0 {
            54.0
        } else {
            36.0 + max_preview as f32 * 48.0
        }
    } else {
        0.0
    };
    let card_h = (header_h + body_h).min((height - 64.0).max(header_h));
    let cx = (width - card_w) * 0.5;
    let cy = ((height - card_h) * 0.5).max(24.0) + (1.0 - eased) * 14.0;

    // Finder backdrop card hitbox absorbs clicks inside Finder so only outside clicks close it.
    if state.finder_open {
        state.hit_boxes.push(HitBox {
            x: cx,
            y: cy,
            w: card_w,
            h: card_h,
            action: HitAction::Noop,
        });
    }

    // Subtle atmospheric veil around the Finder without blurring away background clarity.
    frame.shadows.push(ShadowInstance::new(
        cx,
        cy,
        card_w,
        card_h,
        22.0,
        26.0,
        8.0,
        theme.shadow_alpha * 1.15 * eased,
    ));

    // Clean frosted glassmorphism for the Finder card (refract_px = 0.0, ca_px = 0.0 -> zero distortion/displacement).
    let glass_tint = if theme.is_dark {
        [
            theme.glass_tint[0],
            theme.glass_tint[1],
            theme.glass_tint[2],
            (theme.glass_tint[3].max(0.46) + 0.12).clamp(0.48, 0.78) * eased,
        ]
    } else {
        [0.97, 0.98, 1.0, 0.72 * eased]
    };
    let mut finder_glass = GlassPanelInstance::new(cx, cy, card_w, card_h, 22.0, glass_tint);
    finder_glass.params = [22.0, 2.0, 0.0, 0.90];
    finder_glass.optics = [0.0, theme.specular.clamp(0.12, 0.26), 1.04, 0.008];
    frame.overlay_glass_panels.push(finder_glass);

    // Subtle crisp 1px outer frosted hairline + faint screen veil.
    frame
        .overlay_rects
        .push(RectInstance::new(0.0, 0.0, width, height, 0.0, scrim));
    frame.overlay_rects.push(
        RectInstance::new(cx, cy, card_w, card_h, 22.0, [0.0, 0.0, 0.0, 0.0])
            .with_border(theme.control_border, 1.0 * eased),
    );

    // Search input row
    let ix = cx + 16.0;
    let iy = cy + 14.0;
    let input_w = card_w - 32.0;
    frame.overlay_rects.push(
        RectInstance::new(
            ix,
            iy,
            input_w,
            input_h,
            15.0,
            if theme.is_dark {
                [
                    theme.control_bg[0],
                    theme.control_bg[1],
                    theme.control_bg[2],
                    (theme.control_bg[3] * 0.78) * eased,
                ]
            } else {
                [1.0, 1.0, 1.0, 0.65 * eased]
            },
        )
        .with_border(theme.control_border, 1.0 * eased),
    );
    frame.overlay_vector_icons.push(VectorIconInstance::new(
        ix + 15.0,
        iy + 17.5,
        21.0,
        VectorGlyph::Search,
        [theme.accent[0], theme.accent[1], theme.accent[2], eased],
    ));

    let text_x = ix + 48.0;
    let text_y = iy + 17.0;
    let font_sz = 16.5_f32;
    let line_h = 22.0_f32;
    let right_btn_reserve = if has_query { 76.0 } else { 48.0 };
    let text_max_w = (input_w - 56.0 - right_btn_reserve).max(120.0);

    // Selection highlight (`Ctrl+A`, `Shift+Left/Right/Home/End`) & vertical cursor caret.
    if state.finder_open && !state.search_text.is_empty() {
        if let Some((lo, hi)) = state.search_selection_range() {
            let x0 = gfx.measure_text_width(&state.search_text[..lo], font_sz, line_h, false);
            let x1 = gfx.measure_text_width(&state.search_text[..hi], font_sz, line_h, false);
            let sel_x = text_x + x0.min(text_max_w);
            let sel_w = (x1.min(text_max_w) - x0.min(text_max_w)).max(2.0);
            frame.overlay_rects.push(RectInstance::new(
                sel_x,
                iy + 13.0,
                sel_w,
                30.0,
                6.0,
                [theme.accent[0], theme.accent[1], theme.accent[2], 0.36 * eased],
            ));
        }
    }
    if state.finder_open && state.search_focused {
        let cur_w =
            gfx.measure_text_width(&state.search_text[..state.search_cursor], font_sz, line_h, false);
        let caret_x = text_x + cur_w.min(text_max_w - 2.0);
        frame.overlay_rects.push(RectInstance::new(
            caret_x,
            iy + 14.0,
            2.0,
            28.0,
            1.0,
            [theme.accent[0], theme.accent[1], theme.accent[2], 0.95 * eased],
        ));
    }

    let disp_query = if state.search_text.is_empty() {
        "Search files & folders...".to_string()
    } else {
        state.search_text.clone()
    };
    let mut q_col = if state.search_text.is_empty() {
        theme.text_muted
    } else {
        theme.text_primary
    };
    q_col[3] = ((q_col[3] as f32) * eased).round() as u8;
    frame.overlay_texts.push(TextSpan {
        text: disp_query,
        x: text_x,
        y: text_y,
        max_w: text_max_w,
        max_h: line_h + 2.0,
        font_size: font_sz,
        line_height: line_h,
        color: q_col,
        bold: false,
    });

    if !state.search_text.is_empty() {
        let clr_x = ix + input_w - 76.0;
        let clr_hb = HitBox {
            x: clr_x,
            y: iy + 16.0,
            w: 24.0,
            h: 24.0,
            action: HitAction::ClearSearch,
        };
        let clr_hov = state.finder_open && clr_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        frame.overlay_vector_icons.push(VectorIconInstance::new(
            clr_x + 5.0,
            iy + 21.0,
            14.0,
            VectorGlyph::Close,
            if clr_hov {
                if theme.is_dark { [1.0, 1.0, 1.0, 1.0] } else { [0.06, 0.06, 0.08, 1.0] }
            } else {
                theme.icon_muted
            },
        ));
        if state.finder_open {
            state.hit_boxes.push(clr_hb);
        }
    }

    let esc_x = ix + input_w - 44.0;
    draw_overlay_keycap(theme, frame, esc_x, iy + 17.0, "Esc");
    if state.finder_open {
        state.hit_boxes.push(HitBox {
            x: esc_x,
            y: iy + 16.0,
            w: 36.0,
            h: 24.0,
            action: HitAction::CloseFinder,
        });
    }

    if !has_query {
        return;
    }

    let content_y = cy + header_h + 2.0;
    if max_preview == 0 {
        let mut msg_c = theme.text_muted;
        msg_c[3] = ((msg_c[3] as f32) * eased).round() as u8;
        let status_line = if state.search_loading {
            format!("Searching for \"{}\"...", state.search_text.trim())
        } else {
            "No matches found".to_string()
        };
        frame.overlay_texts.push(TextSpan {
            text: status_line,
            x: ix + 8.0,
            y: content_y + 10.0,
            max_w: input_w - 16.0,
            max_h: 22.0,
            font_size: 14.0,
            line_height: 18.0,
            color: msg_c,
            bold: false,
        });
        return;
    }

    let mut hdr_c = theme.text_muted;
    hdr_c[3] = ((hdr_c[3] as f32) * eased).round() as u8;
    let hdr_line = if state.search_loading {
        format!("Searching for \"{}\"...", state.search_text.trim())
    } else {
        format!(
            "{} matches ({:.2} ms) · Enter to keep in view, click to open",
            state.entries.len(),
            state.search_elapsed_ms
        )
    };
    frame.overlay_texts.push(TextSpan {
        text: hdr_line,
        x: ix + 8.0,
        y: content_y + 2.0,
        max_w: input_w - 16.0,
        max_h: 18.0,
        font_size: 12.0,
        line_height: 16.0,
        color: hdr_c,
        bold: false,
    });

    let mut ry = content_y + 24.0;
    for idx in 0..max_preview {
        let entry = &state.entries[idx];
        let rhb = HitBox {
            x: ix,
            y: ry,
            w: input_w,
            h: 44.0,
            action: HitAction::OpenPath(entry.full_path.clone()),
        };
        let hov = state.finder_open && rhb.contains(state.mouse_pos.0, state.mouse_pos.1);
        if hov {
            frame.overlay_rects.push(
                RectInstance::new(
                    rhb.x,
                    rhb.y,
                    rhb.w,
                    rhb.h,
                    11.0,
                    [theme.accent[0], theme.accent[1], theme.accent[2], 0.22 * eased],
                )
                .with_border(theme.accent, 1.0 * eased),
            );
        }

        let _ = fs.thumbnail_or_request(&entry.full_path, 48);
        let _ = gfx.icon_atlas.get_uv(&entry.full_path);
        frame.overlay_vector_icons.push(VectorIconInstance::new(
            rhb.x + 14.0,
            rhb.y + 13.0,
            18.0,
            if entry.flags.is_dir() {
                VectorGlyph::Folder
            } else {
                VectorGlyph::File
            },
            if entry.flags.is_dir() {
                [theme.accent[0], theme.accent[1], theme.accent[2], eased]
            } else {
                [theme.icon_secondary[0], theme.icon_secondary[1], theme.icon_secondary[2], eased]
            },
        ));

        let mut nc = theme.text_primary;
        nc[3] = ((nc[3] as f32) * eased).round() as u8;
        frame.overlay_texts.push(TextSpan {
            text: entry.name.clone(),
            x: rhb.x + 42.0,
            y: rhb.y + 5.0,
            max_w: rhb.w - 56.0,
            max_h: 19.0,
            font_size: 13.5,
            line_height: 18.0,
            color: nc,
            bold: entry.flags.is_dir(),
        });

        let mut pc = theme.text_muted;
        pc[3] = ((pc[3] as f32) * eased).round() as u8;
        frame.overlay_texts.push(TextSpan {
            text: entry.full_path.display().to_string(),
            x: rhb.x + 42.0,
            y: rhb.y + 23.0,
            max_w: rhb.w - 56.0,
            max_h: 16.0,
            font_size: 11.5,
            line_height: 15.0,
            color: pc,
            bold: false,
        });

        if state.finder_open {
            state.hit_boxes.push(rhb);
        }
        ry += 48.0;
    }
}

fn draw_command_palette(
    state: &mut ExplorerState,
    theme: &ResolvedTheme,
    width: f32,
    height: f32,
    frame: &mut FrameDrawList,
) {
    let anim = state.modal_anim.clamp(0.05, 1.0);
    let pw = 592.0_f32.min(width - 40.0);
    let ph = 668.0_f32.min(height - 40.0);
    let px = (width - pw) * 0.5;
    let py = (height - ph) * 0.24 + (1.0 - anim) * 16.0;

    add_modal_overlay_surface(
        state,
        frame,
        RectPx {
            x: px,
            y: py,
            w: pw,
            h: ph,
        },
        20.0,
        theme,
        anim,
        width,
        height,
        true,
    );

    frame.overlay_texts.push(TextSpan {
        text: "Shortcuts".into(),
        x: px + 20.0,
        y: py + 16.0,
        max_w: 200.0,
        max_h: 24.0,
        font_size: 16.0,
        line_height: 22.0,
        color: theme.text_primary,
        bold: true,
    });
    let esc_w = keycap_width("Esc");
    let esc_x = px + pw - esc_w - 20.0;
    let esc_y = py + 16.0;
    draw_overlay_keycap(theme, frame, esc_x, esc_y, "Esc");
    state.hit_boxes.push(HitBox {
        x: esc_x,
        y: esc_y,
        w: esc_w,
        h: 22.0,
        action: HitAction::TogglePalette,
    });

    let items = [
        ("Ctrl+T / W", "Open new tab or close active tab"),
        ("Ctrl+Tab", "Switch between open tabs"),
        ("MB4 / MB5", "Navigate previous or next folder"),
        ("Drag & Drop", "Move files (Ctrl = Copy, drop on Quick Access = Pin)"),
        ("Ctrl+A", "Select all items in current folder"),
        ("Shift+Click", "Select range of items between two clicks"),
        ("Ctrl+F", "Search global index (ext:rs, in:path, fuzzy:, regex:)"),
        ("Ctrl+L", "Edit directory path in toolbar"),
        ("Ctrl++ / -", "Increase or decrease icon size"),
        ("Ctrl+H", "Show or hide hidden files"),
        ("Ctrl+,", "Open options & appearance"),
        ("Ctrl+I", "Toggle inspector"),
        ("Ctrl+Shift+N", "Create new folder"),
        ("F2", "Rename selected item"),
        ("Del / Shift+Del", "Recycle Bin / Permanent delete"),
        ("Ctrl+Z / Y", "Undo or redo last file action"),
    ];

    let mut iy = py + 54.0;
    for (shortcut, desc) in items {
        frame.overlay_rects.push(RectInstance::new(
            px + 16.0,
            iy,
            pw - 32.0,
            34.0,
            10.0,
            theme.control_bg,
        ));
        draw_overlay_keycap(theme, frame, px + 24.0, iy + 6.0, shortcut);
        frame.overlay_texts.push(TextSpan {
            text: desc.into(),
            x: px + 164.0,
            y: iy + 8.0,
            max_w: pw - 188.0,
            max_h: 18.0,
            font_size: 13.0,
            line_height: 18.0,
            color: theme.text_primary,
            bold: false,
        });
        iy += 36.0;
    }
}

fn draw_confirm_delete_modal(
    state: &mut ExplorerState,
    paths: &[PathBuf],
    theme: &ResolvedTheme,
    width: f32,
    height: f32,
    frame: &mut FrameDrawList,
) {
    let anim = state.modal_anim.clamp(0.05, 1.0);
    let mw = 432.0_f32.min((width - 32.0).max(280.0));
    let mh = 176.0_f32;
    let mx = (width - mw) * 0.5;
    let my = (height - mh) * 0.42 + (1.0 - anim) * 16.0;

    add_modal_overlay_surface(
        state,
        frame,
        RectPx {
            x: mx,
            y: my,
            w: mw,
            h: mh,
        },
        16.0,
        theme,
        anim,
        width,
        height,
        true,
    );

    frame.overlay_texts.push(TextSpan {
        text: "Delete permanently?".into(),
        x: mx + 20.0,
        y: my + 20.0,
        max_w: mw - 40.0,
        max_h: 24.0,
        font_size: 16.0,
        line_height: 22.0,
        color: theme.text_primary,
        bold: true,
    });

    let target_label = if paths.len() == 1 {
        let name = paths[0]
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("this item");
        format!("Permanently remove \"{name}\"? This skips the Recycle Bin and cannot be undone.")
    } else {
        format!(
            "Permanently remove {} selected items? This skips the Recycle Bin and cannot be undone.",
            paths.len()
        )
    };

    frame.overlay_texts.push(TextSpan {
        text: target_label,
        x: mx + 20.0,
        y: my + 52.0,
        max_w: mw - 40.0,
        max_h: 48.0,
        font_size: 13.0,
        line_height: 19.0,
        color: theme.text_secondary,
        bold: false,
    });

    let btn_y = my + mh - 48.0;
    let del_w = 148.0;
    let cancel_w = 88.0;
    let del_x = mx + mw - del_w - 20.0;
    let cancel_x = del_x - cancel_w - 8.0;

    let cancel_hb = HitBox {
        x: cancel_x,
        y: btn_y,
        w: cancel_w,
        h: 32.0,
        action: HitAction::CancelDeleteConfirm,
    };
    let cancel_hov = cancel_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    frame.overlay_rects.push(
        RectInstance::new(
            cancel_x,
            btn_y,
            cancel_w,
            32.0,
            8.0,
            if cancel_hov {
                theme.control_hover
            } else {
                theme.control_bg
            },
        )
        .with_border(theme.control_border, 1.0),
    );
    frame.overlay_texts.push(TextSpan {
        text: "Cancel".into(),
        x: cancel_x + 22.0,
        y: btn_y + 7.0,
        max_w: cancel_w - 24.0,
        max_h: 18.0,
        font_size: 13.0,
        line_height: 18.0,
        color: theme.text_primary,
        bold: false,
    });
    state.hit_boxes.push(cancel_hb);

    let del_hb = HitBox {
        x: del_x,
        y: btn_y,
        w: del_w,
        h: 32.0,
        action: HitAction::ConfirmDeletePermanent,
    };
    let del_hov = del_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    frame.overlay_rects.push(
        RectInstance::new(
            del_x,
            btn_y,
            del_w,
            32.0,
            8.0,
            if del_hov {
                [0.86, 0.24, 0.26, 0.92]
            } else {
                [0.74, 0.22, 0.24, 0.82]
            },
        )
        .with_border([0.96, 0.42, 0.44, 0.6], 1.0),
    );
    frame.overlay_texts.push(TextSpan {
        text: "Delete permanently".into(),
        x: del_x + 14.0,
        y: btn_y + 7.0,
        max_w: del_w - 20.0,
        max_h: 18.0,
        font_size: 13.0,
        line_height: 18.0,
        color: [255, 245, 245, 255],
        bold: true,
    });
    state.hit_boxes.push(del_hb);
}

fn draw_compress_modal(
    state: &mut ExplorerState,
    modal: &CompressModalState,
    theme: &ResolvedTheme,
    width: f32,
    height: f32,
    frame: &mut FrameDrawList,
) {
    let anim = state.modal_anim.clamp(0.05, 1.0);
    let mw = 516.0_f32.min((width - 32.0).max(320.0));
    let mh = 276.0_f32;
    let mx = (width - mw) * 0.5;
    let my = (height - mh) * 0.36 + (1.0 - anim) * 16.0;

    add_modal_overlay_surface(
        state,
        frame,
        RectPx {
            x: mx,
            y: my,
            w: mw,
            h: mh,
        },
        18.0,
        theme,
        anim,
        width,
        height,
        true,
    );

    let x = mx + 22.0;
    let inner_w = mw - 44.0;
    frame.overlay_texts.push(TextSpan {
        text: "Compress items".into(),
        x,
        y: my + 20.0,
        max_w: 220.0,
        max_h: 24.0,
        font_size: 16.0,
        line_height: 22.0,
        color: theme.text_primary,
        bold: true,
    });
    frame.overlay_texts.push(TextSpan {
        text: format!("{} selected", modal.sources.len()),
        x: mx + mw - 120.0,
        y: my + 22.0,
        max_w: 98.0,
        max_h: 20.0,
        font_size: 12.5,
        line_height: 18.0,
        color: theme.text_muted,
        bold: false,
    });

    // Archive file name input pill
    frame.overlay_texts.push(TextSpan {
        text: "Archive name".into(),
        x,
        y: my + 56.0,
        max_w: 140.0,
        max_h: 18.0,
        font_size: 12.0,
        line_height: 16.0,
        color: theme.text_muted,
        bold: false,
    });
    let input_y = my + 78.0;
    frame.overlay_rects.push(
        RectInstance::new(x, input_y, inner_w, 36.0, 10.0, theme.control_bg)
            .with_border(theme.active_hairline, 1.2),
    );
    frame.overlay_texts.push(TextSpan {
        text: format!("{}|.{}", modal.name, modal.format.extension()),
        x: x + 12.0,
        y: input_y + 9.0,
        max_w: inner_w - 24.0,
        max_h: 20.0,
        font_size: 13.5,
        line_height: 18.0,
        color: theme.text_primary,
        bold: false,
    });

    // Format selector pills
    frame.overlay_texts.push(TextSpan {
        text: "Format".into(),
        x,
        y: my + 128.0,
        max_w: 140.0,
        max_h: 18.0,
        font_size: 12.0,
        line_height: 16.0,
        color: theme.text_muted,
        bold: false,
    });
    let fmt_y = my + 150.0;
    let mut fx = x;
    let mut fy = fmt_y;
    for fmt in ArchiveFormat::ALL {
        let lbl = fmt.label();
        let fw = (lbl.len() as f32 * 7.8 + 20.0).max(52.0);
        if fx + fw > x + inner_w {
            fx = x;
            fy += 32.0;
        }
        let active = modal.format == fmt;
        let hb = HitBox {
            x: fx,
            y: fy,
            w: fw,
            h: 28.0,
            action: HitAction::SetCompressFormat(fmt),
        };
        let hovered = hb.contains(state.mouse_pos.0, state.mouse_pos.1);
        frame.overlay_rects.push(
            RectInstance::new(
                fx,
                fy,
                fw,
                28.0,
                14.0,
                if active {
                    theme.raised_bg
                } else if hovered {
                    theme.control_hover
                } else {
                    theme.control_bg
                },
            )
            .with_border(
                if active {
                    theme.active_hairline
                } else {
                    theme.control_border
                },
                1.0,
            ),
        );
        frame.overlay_texts.push(TextSpan {
            text: lbl.into(),
            x: fx + 10.0,
            y: fy + 5.0,
            max_w: fw - 16.0,
            max_h: 18.0,
            font_size: 12.5,
            line_height: 18.0,
            color: if active {
                theme.text_primary
            } else {
                theme.text_secondary
            },
            bold: active,
        });
        state.hit_boxes.push(hb);
        fx += fw + 6.0;
    }

    // Bottom buttons: Cancel | Compress
    let btn_y = my + mh - 48.0;
    let ok_w = 112.0;
    let cancel_w = 88.0;
    let ok_x = mx + mw - ok_w - 22.0;
    let cancel_x = ok_x - cancel_w - 8.0;

    let cancel_hb = HitBox {
        x: cancel_x,
        y: btn_y,
        w: cancel_w,
        h: 32.0,
        action: HitAction::CancelCompress,
    };
    let cancel_hov = cancel_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    frame.overlay_rects.push(
        RectInstance::new(
            cancel_x,
            btn_y,
            cancel_w,
            32.0,
            16.0,
            if cancel_hov {
                theme.control_hover
            } else {
                theme.control_bg
            },
        )
        .with_border(theme.control_border, 1.0),
    );
    frame.overlay_texts.push(TextSpan {
        text: "Cancel".into(),
        x: cancel_x + 22.0,
        y: btn_y + 7.0,
        max_w: cancel_w - 24.0,
        max_h: 18.0,
        font_size: 13.0,
        line_height: 18.0,
        color: theme.text_primary,
        bold: false,
    });
    state.hit_boxes.push(cancel_hb);

    let ok_hb = HitBox {
        x: ok_x,
        y: btn_y,
        w: ok_w,
        h: 32.0,
        action: HitAction::ConfirmCompress,
    };
    let ok_hov = ok_hb.contains(state.mouse_pos.0, state.mouse_pos.1);
    let ok_bg = if ok_hov {
        [
            (theme.accent[0] + 0.08).min(1.0),
            (theme.accent[1] + 0.08).min(1.0),
            (theme.accent[2] + 0.08).min(1.0),
            0.96,
        ]
    } else {
        [theme.accent[0], theme.accent[1], theme.accent[2], 0.90]
    };
    frame.overlay_rects.push(
        RectInstance::new(ok_x, btn_y, ok_w, 32.0, 16.0, ok_bg)
            .with_border([1.0, 1.0, 1.0, 0.28], 1.0),
    );
    frame.overlay_texts.push(TextSpan {
        text: "Compress".into(),
        x: ok_x + 22.0,
        y: btn_y + 7.0,
        max_w: ok_w - 24.0,
        max_h: 18.0,
        font_size: 13.0,
        line_height: 18.0,
        color: [255, 252, 252, 255],
        bold: true,
    });
    state.hit_boxes.push(ok_hb);
}

fn draw_drag_overlay(
    state: &ExplorerState,
    theme: &ResolvedTheme,
    width: f32,
    height: f32,
    frame: &mut FrameDrawList,
) {
    let Some(drag) = &state.drag_state else {
        return;
    };
    let target = state.active_drop_target();
    let (headline, accent_border) = match target.map(|t| &t.action) {
        Some(DropAction::IntoTrash) => ("Move to Recycle Bin".to_string(), true),
        Some(DropAction::PinToQuickAccess) => ("Pin to Quick Access".to_string(), true),
        Some(DropAction::IntoDir(_)) => {
            let tgt_name = target.map_or("Folder", |t| t.label.as_str());
            let verb = if state.force_copy_drag { "Copy to" } else { "Move to" };
            (format!("{verb} {tgt_name}"), true)
        }
        Some(DropAction::IntoTab(idx)) => {
            let tgt_name = target.map_or("Tab", |t| t.label.as_str());
            let tab_dir = state.tab_dir(*idx);
            if tab_dir.is_some_and(wynx_core::is_home_path) {
                ("Pin to Quick Access".to_string(), true)
            } else if tab_dir.is_some_and(wynx_core::is_recycle_bin_path) {
                ("Move to Recycle Bin".to_string(), true)
            } else {
                let verb = if state.force_copy_drag { "Copy to" } else { "Move to" };
                (format!("{verb} {tgt_name}"), true)
            }
        }
        None => {
            let hint = if drag.is_external {
                if state.force_copy_drag {
                    "Drop to copy (Shift = Move)"
                } else {
                    "Drop to move (Shift held)"
                }
            } else if state.force_copy_drag {
                "Copy mode (Ctrl)"
            } else {
                "Drop on folder, tab, or Quick Access"
            };
            (hint.to_string(), false)
        }
    };

    let pill_w = 248.0_f32;
    let pill_h = 54.0_f32;
    let px = (state.mouse_pos.0 + 16.0).clamp(10.0, (width - pill_w - 10.0).max(10.0));
    let py = (state.mouse_pos.1 + 16.0).clamp(10.0, (height - pill_h - 10.0).max(10.0));

    add_glass_surface(
        frame,
        RectPx {
            x: px,
            y: py,
            w: pill_w,
            h: pill_h,
        },
        14.0,
        theme,
        0.14,
    );
    frame.overlay_rects.push(
        RectInstance::new(
            px,
            py,
            pill_w,
            pill_h,
            14.0,
            if accent_border {
                [theme.accent[0], theme.accent[1], theme.accent[2], 0.16]
            } else {
                theme.raised_bg
            },
        )
        .with_border(
            if accent_border {
                theme.accent
            } else {
                theme.active_hairline
            },
            if accent_border { 1.4 } else { 1.0 },
        ),
    );
    frame.overlay_vector_icons.push(VectorIconInstance::new(
        px + 12.0,
        py + 18.0,
        18.0,
        if drag.sources.iter().any(|p| p.is_dir()) {
            VectorGlyph::Folder
        } else {
            VectorGlyph::File
        },
        theme.accent,
    ));
    frame.overlay_texts.push(TextSpan {
        text: drag.label.clone(),
        x: px + 38.0,
        y: py + 9.0,
        max_w: pill_w - 50.0,
        max_h: 18.0,
        font_size: 13.0,
        line_height: 18.0,
        color: theme.text_primary,
        bold: true,
    });
    frame.overlay_texts.push(TextSpan {
        text: headline,
        x: px + 38.0,
        y: py + 29.0,
        max_w: pill_w - 50.0,
        max_h: 16.0,
        font_size: 11.5,
        line_height: 16.0,
        color: if accent_border {
            theme.text_primary
        } else {
            theme.text_muted
        },
        bold: false,
    });
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut unit = 0usize;
    while val >= 1024.0 && unit + 1 < UNITS.len() {
        val /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[unit])
    }
}

fn format_unix_ms(ms: i64) -> String {
    if ms <= 0 {
        return "--".into();
    }
    let secs = (ms / 1000) as u64;
    let Some(_st) = UNIX_EPOCH.checked_add(Duration::from_secs(secs)) else {
        return "--".into();
    };
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let hh = tod / 3600;
    let mm = (tod % 3600) / 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y_adj = y + if m <= 2 { 1 } else { 0 };
    format!("{y_adj:04}-{m:02}-{d:02} {hh:02}:{mm:02}")
}
