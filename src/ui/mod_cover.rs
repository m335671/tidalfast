//! A native mod's change of cover (`crate::mods`), in the now-playing view and
//! the player bar.
//! The mod draws only while one cover gives way to the next; the app's own
//! cover is there before and after.

use std::sync::Arc;

use egui::Rect;

use super::plugin_dom::CoverStyle;
use super::{cover_tilt, mod_shader, widgets};
use crate::app::App;

/// The usual length of a change, as the background's.
const SECONDS: f32 = 0.65;

/// A cover: the same `key` at any size, and the address drawn.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    key: Arc<str>,
    url: Arc<str>,
}

#[derive(Clone, Debug, Default)]
struct Change {
    current: Option<Shown>,
    previous: Option<Shown>,
    since: f64,
    /// The pass this was last drawn in.
    pass: Option<u64>,
}

impl Change {
    /// Takes the cover at `url` as the one shown in `pass`.
    /// Another song's starts a change, unless the view was away meanwhile.
    fn show(&mut self, url: &str, pass: u64, now: f64) {
        let key = crate::images::art_key(url);
        let away = self.pass.is_none_or(|seen| pass > seen + 1);
        self.pass = Some(pass);
        if away {
            self.previous = None;
        }
        match &mut self.current {
            Some(shown) if *shown.key == *key => {
                if *shown.url != *url {
                    shown.url = url.into();
                }
            }
            current => {
                let last = current.replace(Shown {
                    key: key.as_ref().into(),
                    url: url.into(),
                });
                self.previous = last.filter(|_| !away);
                self.since = now;
            }
        }
    }

    /// How far a change of `seconds` is, 0 to 1; `None` when none is on.
    fn part(&mut self, seconds: f32, now: f64) -> Option<f32> {
        let part = (now - self.since) as f32 / seconds;
        if self.previous.is_some() && seconds > 0.0 && part < 1.0 {
            return Some(part.max(0.0));
        }
        self.previous = None;
        None
    }
}

/// 0 to 1 out of a cover's key (FNV-1a).
fn seed(key: &str) -> f32 {
    let hash = key.bytes().fold(2_166_136_261_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(16_777_619)
    });
    (hash % 1000) as f32 / 1000.0
}

/// The corners a change is drawn with, over a cover with `style` or else
/// `radius`; `None` where it is not drawn. A cover a theme restyles changes
/// the theme's way, and so does one the shader cannot match (recoloured or
/// see-through), but a mod that rounds the cover keeps its own change.
pub fn corners(style: Option<&CoverStyle>, radius: f32) -> Option<f32> {
    let Some(style) = style else {
        return Some(radius);
    };
    let plain = style.filter.is_none() && style.opacity >= 1.0;
    (plain && !super::plugin_dom::over_tidal()).then(|| style.radius.unwrap_or(radius))
}

/// Paints the turned-on mod's change of cover over the cover of `url` at
/// `rect`, inside its tilt. `place` tells apart the places that show it.
pub fn paint(app: &App, ui: &egui::Ui, place: &str, rect: Rect, radius: f32, url: &str) {
    let Some((hook, values)) = app.settings.mods.cover(&app.mods) else {
        return;
    };
    let ctx = ui.ctx();
    let id = egui::Id::new(("mod-cover", place));
    let now = ctx.input(|input| input.time);
    let pass = ctx.cumulative_pass_nr();
    let mut change = ctx.data(|data| data.get_temp::<Change>(id).unwrap_or_default());
    let texture = |url: &str| widgets::cover_texture(ui, url, rect, app.backend.art());
    if let Some(cover) = texture(url) {
        change.show(url, pass, now);
        let seconds = crate::motion::seconds(ctx, hook.seconds(&values).unwrap_or(SECONDS));
        if let Some(mix) = change.part(seconds, now)
            && let Some(previous) = change.previous.as_ref().and_then(|p| texture(&p.url))
        {
            ui.painter().add(mod_shader::shape(
                rect,
                cover_tilt::projected(rect),
                hook,
                mod_shader::Frame {
                    since: None,
                    cover: cover.id,
                    previous: previous.id,
                    fit: [cover, previous].map(|t| widgets::cover_uv(t.size, rect).size()),
                    radius,
                    seed: change.current.as_ref().map_or(0.0, |c| seed(&c.key)),
                    mix,
                    time: (now - change.since) as f32,
                    values,
                },
            ));
            ctx.request_repaint();
        }
    } else if change.pass.is_some_and(|seen| pass == seen + 1) {
        // Still loading: the last song's cover stands in for it.
        change.pass = Some(pass);
    }
    ctx.data_mut(|data| data.insert_temp(id, change));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cover_a_mod_rounds_keeps_its_change() {
        let rounded = CoverStyle {
            radius: Some(10.0),
            ..CoverStyle::plain()
        };
        assert_eq!(corners(None, 3.0), Some(3.0));
        assert_eq!(corners(Some(&rounded), 3.0), Some(10.0));
        let faded = CoverStyle {
            opacity: 0.5,
            ..CoverStyle::plain()
        };
        assert_eq!(corners(Some(&faded), 3.0), None);
    }

    #[test]
    fn a_change_runs_only_between_two_covers_seen_one_after_the_other() {
        let mut change = Change::default();
        change.show("art/a/80x80.jpg", 1, 0.0);
        assert_eq!(change.part(2.0, 0.0), None, "the first cover");
        change.show("art/a/160x160.jpg", 2, 0.1);
        assert_eq!(change.part(2.0, 0.1), None, "another size of it");
        change.show("art/b/80x80.jpg", 3, 1.0);
        change.show("art/b/80x80.jpg", 4, 2.0);
        assert_eq!(change.part(2.0, 2.0), Some(0.5));
        assert_eq!(&*change.previous.as_ref().unwrap().url, "art/a/160x160.jpg");
        assert_eq!(change.part(2.0, 3.0), None, "over");
        change.show("art/c/80x80.jpg", 5, 3.0);
        assert_eq!(change.part(0.0, 3.0), None, "reduced motion");
        change.show("art/d/80x80.jpg", 9, 4.0);
        assert_eq!(change.part(2.0, 4.0), None, "the view was away");
        change.show("art/e/80x80.jpg", 10, 5.0);
        change.show("art/e/80x80.jpg", 20, 5.5);
        assert_eq!(change.part(2.0, 5.5), None, "away in the middle");
    }
}
