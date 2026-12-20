//! Taffy layout, virtualized list/grid views, theme resolution, and Settings UI for WynxExp.

pub mod brand_ico;
pub mod brand_logo;
pub mod layout;
pub mod settings_view;
pub mod state;
pub mod theme;
pub mod view;

pub use brand_ico::encode_rgba256_to_ico;
pub use brand_logo::build_wynx_brand_logo_rgba;
pub use layout::{RectPx, UiLayoutRects, compute_layout, compute_layout_with_widths};
pub use state::{
    CompressModalState, ContextMenuAction, ContextMenuState, DragState, DropAction,
    DropTargetHitBox, ExplorerRow, ExplorerState, ExplorerTab, HitAction, HitBox, OptionsTab,
    ResizePanel, SettingAction, SidebarLocation, SliderKind, SliderTrack, ViewFilter,
};
pub use theme::ResolvedTheme;
pub use view::build_frame;
