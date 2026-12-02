fn main() {
    #[cfg(target_os = "macos")]
    {
        use gpui::{RenderGlyphParams, font, point, px};

        let text = gpui_platform::current_platform(false).text_system();
        let font_id = text
            .font_id(&font(".SystemUIFont"))
            .expect("the macOS UI font should be available");
        let glyph_id = text
            .glyph_for_char(font_id, 'A')
            .expect("the macOS UI font should contain a Latin glyph");
        let params = RenderGlyphParams {
            font_id,
            glyph_id,
            font_size: px(14.),
            subpixel_variant: point(0, 0),
            scale_factor: 1.,
            is_emoji: false,
            subpixel_rendering: false,
            dilation: 0,
        };
        let bounds = text.glyph_raster_bounds(&params).unwrap();
        let (_, pixels) = text.rasterize_glyph(&params, bounds).unwrap();
        assert!(
            pixels.into_iter().any(|alpha| alpha != 0),
            "the macOS text system should rasterize a visible glyph"
        );
    }
}
