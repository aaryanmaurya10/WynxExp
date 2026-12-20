//! GPU-accelerated `wgpu` + `glyphon` Liquid Glass renderer and Win32 DWM integration.

pub mod atlas;
pub mod blur;
pub mod dwm;
pub mod renderer;

pub use atlas::IconAtlas;
pub use dwm::{
    CaptionHitState, DwmBackdrop, configure_dwm_backdrop, extract_hwnd,
    install_borderless_hittest, is_windows_dark_mode, set_device_change_callback,
};
pub use renderer::{
    FrameDrawList, GfxRenderer, GlassPanelInstance, GlassRenderConfig, IconInstance, RectInstance,
    ShadowInstance, TextSpan, VectorGlyph, VectorIconInstance,
};

#[cfg(test)]
mod tests {
    #[test]
    fn validate_all_wgsl_shaders() {
        let shaders = [
            ("ambient_bg.wgsl", include_str!("../../../assets/shaders/ambient_bg.wgsl")),
            ("blit.wgsl", include_str!("../../../assets/shaders/blit.wgsl")),
            ("kawase_down.wgsl", include_str!("../../../assets/shaders/kawase_down.wgsl")),
            ("kawase_up.wgsl", include_str!("../../../assets/shaders/kawase_up.wgsl")),
            ("glass_shadow.wgsl", include_str!("../../../assets/shaders/glass_shadow.wgsl")),
            ("liquid_glass.wgsl", include_str!("../../../assets/shaders/liquid_glass.wgsl")),
            ("rect_sdf.wgsl", include_str!("../../../assets/shaders/rect_sdf.wgsl")),
            ("icon_quad.wgsl", include_str!("../../../assets/shaders/icon_quad.wgsl")),
            ("vector_icon.wgsl", include_str!("../../../assets/shaders/vector_icon.wgsl")),
        ];

        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        for (name, src) in shaders {
            let module = naga::front::wgsl::parse_str(src)
                .unwrap_or_else(|e| panic!("WGSL parse failed in {name}: {}", e.emit_to_string(src)));
            validator
                .validate(&module)
                .unwrap_or_else(|e| panic!("WGSL validation failed in {name}: {e}"));
        }
    }
}
