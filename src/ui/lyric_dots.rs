//! Three dots that fill up while the band plays on between the words, for a
//! mod that asks for them (`crate::mods::LyricsLook::dots`). Their size and
//! timing are Radiant Lyrics'.

use egui::{Color32, Rect, pos2};

/// The fades in and out.
const IN_MS: f32 = 400.0;
const OUT_MS: f32 = 350.0;
/// Before a dot fills, and what filling adds.
const EMPTY: f32 = 0.25;
/// Parts of the letters' size.
const DIAMETER: f32 = 0.4;
const MARGIN: f32 = 0.08;
/// The row before the first line, in parts of the letters' size.
pub const ROW: f32 = 0.8;
/// How often they are drawn: a dot takes two seconds or more to fill.
pub const FRAME: std::time::Duration = std::time::Duration::from_millis(66);

/// How opaque each dot is at `heard`, in a break from `start` to `end`;
/// `None` outside it.
pub fn opacities(heard: u32, (start, end): (u32, u32)) -> Option<[f32; 3]> {
    if !(start..end).contains(&heard) {
        return None;
    }
    let (gone, left) = ((heard - start) as f32, (end - heard) as f32);
    let shown = (gone / IN_MS).min(left / OUT_MS).min(1.0);
    let filled = gone / ((end - start) as f32 - OUT_MS).max(1.0);
    Some(
        [0.0, 1.0, 2.0]
            .map(|dot| shown * (EMPTY + (1.0 - EMPTY) * (filled * 3.0 - dot).clamp(0.0, 1.0))),
    )
}

/// Draws `dots` in `row`, `extra` as opaque as they are, for letters `size`
/// high.
pub fn paint(ui: &egui::Ui, row: Rect, size: f32, rtl: bool, extra: f32, dots: [f32; 3]) {
    // At the right for right-to-left words; they still fill from the left.
    let pitch = (DIAMETER + 2.0 * MARGIN) * size;
    let left = if rtl {
        row.right() - 3.0 * pitch
    } else {
        row.left()
    };
    for (index, opacity) in dots.into_iter().enumerate() {
        ui.painter().circle_filled(
            pos2(left + (index as f32 + 0.5) * pitch, row.center().y),
            DIAMETER / 2.0 * size,
            Color32::WHITE.gamma_multiply(opacity * extra),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_fill_one_after_another_and_are_gone_outside_the_break() {
        let span = (1_000, 11_350);
        assert_eq!(opacities(999, span), None);
        assert_eq!(opacities(11_350, span), None);
        assert_eq!(opacities(1_000, span), Some([0.0; 3]), "fades in");
        let half = opacities(6_000, span).unwrap();
        assert_eq!(half[0], 1.0);
        assert!((half[1] - 0.625).abs() < 0.001, "half full: {half:?}");
        assert_eq!(half[2], EMPTY);
        assert_eq!(opacities(11_000, span), Some([1.0; 3]));
        assert!(opacities(11_175, span).unwrap()[0] < 0.51, "fades out");
    }
}
