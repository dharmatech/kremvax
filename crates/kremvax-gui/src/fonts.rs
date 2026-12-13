//! Bundled fonts.
//!
//! GPUI Kit's default font is a virtual system font that GPUI maps to an
//! installed family. On Linux that mapping lost bold text in the Phase 0
//! spike, so the client brings its own: Noto Sans and Noto Sans Mono, under
//! the SIL Open Font License (`assets/fonts/OFL.txt`).

use std::borrow::Cow;

use gpui_kit::App;
use gpui_kit::component::Theme;

pub const SANS: &str = "Noto Sans";
pub const MONO: &str = "Noto Sans Mono";

const FONTS: [&[u8]; 6] = [
    include_bytes!("../assets/fonts/NotoSans-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSans-Bold.ttf"),
    include_bytes!("../assets/fonts/NotoSans-Italic.ttf"),
    include_bytes!("../assets/fonts/NotoSans-BoldItalic.ttf"),
    include_bytes!("../assets/fonts/NotoSansMono-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansMono-Bold.ttf"),
];

/// Load the bundled fonts and make them the theme's fonts.
pub fn load(cx: &mut App) {
    let fonts = FONTS.iter().map(|f| Cow::Borrowed(*f)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("kremvax-gui: could not load the bundled fonts: {e}");
        return;
    }
    Theme::update(cx, |theme| {
        theme.font_family = SANS.into();
        theme.mono_font_family = MONO.into();
    });
}
