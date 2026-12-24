//! What the native mods that are on change in the window's shell: their
//! backdrop drawn behind every page.
//!
//! [`set`] notes it at the start of each frame; the parts that paint the
//! shell's grounds ask here.

use std::cell::Cell;

use egui::Color32;

use crate::theme::Palette;

thread_local! {
    static BEHIND: Cell<bool> = const { Cell::new(false) };
}

/// Notes whether a mod's backdrop lies `behind` the pages this frame.
pub fn set(behind: bool) {
    BEHIND.set(behind);
}

/// Whether a mod's backdrop lies behind the pages.
pub fn behind() -> bool {
    BEHIND.get()
}

/// A ground of the shell: `native`, or over a mod's backdrop only black of
/// alpha `black`, so that it shows.
pub fn ground(native: Color32, black: u8) -> Color32 {
    if behind() {
        Color32::from_black_alpha(black)
    } else {
        native
    }
}

/// `palette` for words over a mod's backdrop: its greys are TIDAL's white at
/// part strength as they look over black, and are see-through again here.
pub fn inks(palette: Palette) -> Palette {
    let over = |grey: Color32| Color32::from_white_alpha(grey.g());
    Palette {
        secondary: over(palette.secondary),
        dim: over(palette.dim),
        outline: over(palette.outline),
        ..palette
    }
}

/// What a header's art fades into at its foot: black, or the mod's backdrop.
pub fn art_foot(foot: Color32) -> Color32 {
    ground(foot, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grounds_are_the_apps_own_without_a_mod() {
        assert_eq!(ground(Color32::RED, 77), Color32::RED);
        set(true);
        assert_eq!(ground(Color32::RED, 77), Color32::from_black_alpha(77));
        assert_eq!(art_foot(Color32::BLACK), Color32::TRANSPARENT);
        assert!(super::super::plugin_dom::page_see_through());
        set(false);
    }

    #[test]
    fn greys_over_a_backdrop_look_as_they_do_over_black() {
        let dark = Palette::dark();
        let over = inks(dark);
        // Premultiplied: what they add to black is the grey itself.
        assert_eq!(over.secondary.g(), dark.secondary.g());
        assert!(over.secondary.a() < 255);
        assert_eq!(over.text, dark.text);
    }
}
