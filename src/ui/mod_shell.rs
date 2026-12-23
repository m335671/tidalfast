//! What the native mods that are on change in the window's shell: their
//! backdrop drawn behind every page, and the player bar's look.
//!
//! [`set`] notes it at the start of each frame; the parts that paint the
//! shell's grounds ask here.

use std::cell::Cell;

use egui::{Color32, CornerRadius, Margin};

use super::theme_layout::Floating;
use crate::mods::BarLook;
use crate::theme::Palette;

#[derive(Clone, Copy, Default)]
struct Shell {
    behind: bool,
    bar: Option<BarLook>,
}

thread_local! {
    static SHELL: Cell<Shell> = Cell::new(Shell::default());
}

/// Whether a mod's backdrop lies `behind` the pages this frame, and the look
/// a mod gives the player bar.
pub fn set(behind: bool, bar: Option<BarLook>) {
    SHELL.set(Shell { behind, bar });
}

/// Whether a mod's backdrop lies behind the pages.
pub fn behind() -> bool {
    SHELL.get().behind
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

/// The player bar's look, when a mod gives it one.
pub fn bar() -> Option<BarLook> {
    SHELL.get().bar
}

/// [`bar`] as the card it makes: off the window's sides and foot.
pub fn floating() -> Option<Floating> {
    let bar = bar()?;
    let gap = bar.spacing.round() as i8;
    Some(Floating {
        gaps: Margin {
            left: gap,
            right: gap,
            top: 0,
            bottom: gap,
        },
        radius: CornerRadius::same(bar.radius.round() as u8),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grounds_and_the_bar_are_the_apps_own_without_a_mod() {
        let ctx = egui::Context::default();
        let docked = super::super::player_bar::reserved_height(&ctx);
        assert_eq!(ground(Color32::RED, 77), Color32::RED);
        assert_eq!(floating(), None);

        set(
            true,
            Some(BarLook {
                radius: 5.0,
                spacing: 10.0,
                tint: 0.5,
                blur: 15.0,
            }),
        );
        assert_eq!(ground(Color32::RED, 77), Color32::from_black_alpha(77));
        assert_eq!(art_foot(Color32::BLACK), Color32::TRANSPARENT);
        assert!(super::super::plugin_dom::page_see_through());
        assert!(super::super::player_bar::page_runs_under(&ctx));
        assert_eq!(
            super::super::player_bar::reserved_height(&ctx),
            docked + 10.0
        );
        set(false, None);
        assert!(!super::super::player_bar::page_runs_under(&ctx));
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
