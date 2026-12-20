use taffy::prelude::*;

/// Pixel rectangles computed via `taffy` Flexbox layout for floating Liquid Glass panels.
#[derive(Debug, Clone, Copy)]
pub struct UiLayoutRects {
    pub toolbar: RectPx,
    pub sidebar: RectPx,
    pub list_header: RectPx,
    pub list_body: RectPx,
    pub inspector: Option<RectPx>,
    pub status_pill: RectPx,
}

#[derive(Debug, Clone, Copy)]
pub struct RectPx {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectPx {
    #[must_use]
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

/// Computes responsive Flexbox panel geometry using `taffy` with floating margins so
/// scrolling file content passes beneath the top/bottom glass surfaces for live refraction.
pub fn compute_layout(
    width: f32,
    height: f32,
    show_inspector: bool,
    show_queue_bar: bool,
) -> UiLayoutRects {
    compute_layout_with_widths(width, height, show_inspector, show_queue_bar, 236.0, 272.0)
}

/// Computes responsive Flexbox panel geometry using caller-supplied sidebar and inspector widths.
pub fn compute_layout_with_widths(
    width: f32,
    height: f32,
    show_inspector: bool,
    show_queue_bar: bool,
    sidebar_width: f32,
    inspector_width: f32,
) -> UiLayoutRects {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    let pad = 14.0_f32;
    let gap = 12.0_f32;

    let show_insp = show_inspector && width >= 860.0;
    let mut sb_w = sidebar_width.clamp(160.0, (width * 0.36).clamp(160.0, 420.0));
    let mut insp_w = inspector_width.clamp(200.0, (width * 0.40).clamp(200.0, 480.0));
    if show_insp {
        let max_side_sum = (width - 2.0 * pad - 2.0 * gap - 320.0).max(360.0);
        if sb_w + insp_w > max_side_sum {
            let scale = max_side_sum / (sb_w + insp_w);
            sb_w = (sb_w * scale).max(160.0);
            insp_w = (max_side_sum - sb_w).max(200.0);
        }
    } else {
        sb_w = sb_w.min((width - 2.0 * pad - gap - 260.0).max(160.0));
    }

    let toolbar = tree
        .new_leaf(Style {
            size: Size {
                width: auto(),
                height: length(144.0_f32),
            },
            flex_shrink: 0.0,
            ..Default::default()
        })
        .unwrap();

    let sidebar = tree
        .new_leaf(Style {
            size: Size {
                width: length(sb_w),
                height: auto(),
            },
            flex_shrink: 0.0,
            ..Default::default()
        })
        .unwrap();

    let list_header = tree
        .new_leaf(Style {
            size: Size {
                width: auto(),
                height: length(36.0_f32),
            },
            flex_shrink: 0.0,
            ..Default::default()
        })
        .unwrap();

    let list_body = tree
        .new_leaf(Style {
            flex_grow: 1.0,
            ..Default::default()
        })
        .unwrap();

    let main_col = tree
        .new_with_children(
            Style {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                ..Default::default()
            },
            &[list_header, list_body],
        )
        .unwrap();

    let insp_leaf = if show_insp {
        Some(
            tree.new_leaf(Style {
                size: Size {
                    width: length(insp_w),
                    height: auto(),
                },
                flex_shrink: 0.0,
                ..Default::default()
            })
            .unwrap(),
        )
    } else {
        None
    };

    let body_children: Vec<NodeId> = match insp_leaf {
        Some(insp) => vec![sidebar, main_col, insp],
        None => vec![sidebar, main_col],
    };

    let body_row = tree
        .new_with_children(
            Style {
                flex_direction: FlexDirection::Row,
                flex_grow: 1.0,
                gap: Size {
                    width: length(gap),
                    height: length(0.0_f32),
                },
                ..Default::default()
            },
            &body_children,
        )
        .unwrap();

    let root = tree
        .new_with_children(
            Style {
                flex_direction: FlexDirection::Column,
                size: Size {
                    width: length(width),
                    height: length(height),
                },
                padding: Rect {
                    left: length(pad),
                    right: length(pad),
                    top: length(pad),
                    bottom: length(pad),
                },
                gap: Size {
                    width: length(0.0_f32),
                    height: length(gap),
                },
                ..Default::default()
            },
            &[toolbar, body_row],
        )
        .unwrap();

    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(height),
        },
    )
    .unwrap();

    let body_l = tree.layout(body_row).unwrap();
    let main_l = tree.layout(main_col).unwrap();
    let tb_l = tree.layout(toolbar).unwrap();
    let sb_l = tree.layout(sidebar).unwrap();
    let lh_l = tree.layout(list_header).unwrap();
    let lb_l = tree.layout(list_body).unwrap();

    let list_body_rect = RectPx {
        x: body_l.location.x + main_l.location.x + lb_l.location.x,
        y: body_l.location.y + main_l.location.y + lb_l.location.y,
        w: lb_l.size.width,
        h: lb_l.size.height,
    };

    let pill_h = if show_queue_bar { 76.0_f32 } else { 44.0_f32 };
    let status_pill = RectPx {
        x: list_body_rect.x,
        y: (height - pad - pill_h).max(list_body_rect.y),
        w: list_body_rect.w.max(200.0),
        h: pill_h,
    };

    let inspector = insp_leaf.map(|leaf| {
        let il = tree.layout(leaf).unwrap();
        RectPx {
            x: body_l.location.x + il.location.x,
            y: body_l.location.y + il.location.y,
            w: il.size.width,
            h: il.size.height,
        }
    });

    UiLayoutRects {
        toolbar: RectPx {
            x: tb_l.location.x,
            y: tb_l.location.y,
            w: tb_l.size.width,
            h: tb_l.size.height,
        },
        sidebar: RectPx {
            x: body_l.location.x + sb_l.location.x,
            y: body_l.location.y + sb_l.location.y,
            w: sb_l.size.width,
            h: sb_l.size.height,
        },
        list_header: RectPx {
            x: body_l.location.x + main_l.location.x + lh_l.location.x,
            y: body_l.location.y + main_l.location.y + lh_l.location.y,
            w: lh_l.size.width,
            h: lh_l.size.height,
        },
        list_body: list_body_rect,
        inspector,
        status_pill,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_allocates_consistent_panes() {
        let rects = compute_layout(1280.0, 800.0, true, true);
        assert_eq!(rects.toolbar.h, 144.0);
        assert_eq!(rects.sidebar.w, 236.0);
        assert!(rects.inspector.is_some());
        assert_eq!(rects.status_pill.h, 76.0);
        assert!(rects.list_body.w > 600.0);
        assert!(rects.list_body.h > 500.0);
    }

    #[test]
    fn layout_handles_degenerate_tiny_window() {
        let rects = compute_layout(1.0, 1.0, true, false);
        assert!(rects.list_body.h >= 0.0);
        assert!(rects.status_pill.w >= 0.0);
    }

    #[test]
    fn layout_respects_custom_resizable_panel_widths() {
        let rects = compute_layout_with_widths(1440.0, 900.0, true, false, 300.0, 340.0);
        assert_eq!(rects.sidebar.w, 300.0);
        assert_eq!(rects.inspector.unwrap().w, 340.0);
        assert!(rects.list_body.w > 600.0);
    }
}
