//! A native mod's change of cover in the now-playing view (`crate::mods`).
//! The mod draws only while one cover gives way to the next; the app's own
//! cover is there before and after.

use std::sync::Arc;

use egui::Rect;

use super::{cover_tilt, mod_shader, widgets};
use crate::app::App;

/// The usual length of a change, as the background's.
const SECONDS: f32 = 0.65;

/// A cover: what tells it from another song's, and the artwork drawn.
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
    /// Takes the cover `key`, drawn from `url`, as the one shown in `pass`.
    /// Another song's starts a change, unless the view was away meanwhile.
    fn show(&mut self, key: &str, url: &str, pass: u64, now: f64) {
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
                    key: key.into(),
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

/// Paints the turned-on mod's change of cover over the cover at `rect`,
/// inside its tilt. `key` stays the same for one song's cover, whichever
/// `url` it is drawn from.
pub fn paint(app: &App, ui: &egui::Ui, rect: Rect, key: &str, url: &str) {
    let Some((hook, values)) = app.settings.mods.cover(&app.mods) else {
        return;
    };
    let ctx = ui.ctx();
    let id = egui::Id::new("mod-cover");
    let now = ctx.input(|input| input.time);
    let pass = ctx.cumulative_pass_nr();
    let mut change = ctx.data(|data| data.get_temp::<Change>(id).unwrap_or_default());
    let texture = |url: &str| widgets::cover_texture(ui, url, rect, app.backend.art());
    if let Some(cover) = texture(url) {
        change.show(key, url, pass, now);
        let seconds = crate::motion::seconds(ctx, hook.transition.unwrap_or(SECONDS));
        if let Some(mix) = change.part(seconds, now)
            && let Some(previous) = change.previous.as_ref().and_then(|p| texture(&p.url))
        {
            ui.painter().add(mod_shader::shape(
                rect,
                cover_tilt::projected(rect),
                hook,
                mod_shader::Frame {
                    cover: cover.id,
                    previous: previous.id,
                    fit: [cover, previous].map(|t| widgets::cover_uv(t.size, rect).size()),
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
    fn a_change_runs_only_between_two_covers_seen_one_after_the_other() {
        let mut change = Change::default();
        change.show("a", "a-small", 1, 0.0);
        assert_eq!(change.part(2.0, 0.0), None, "the first cover");
        change.show("a", "a-large", 2, 0.1);
        assert_eq!(change.part(2.0, 0.1), None, "another size of it");
        change.show("b", "b", 3, 1.0);
        change.show("b", "b", 4, 2.0);
        assert_eq!(change.part(2.0, 2.0), Some(0.5));
        assert_eq!(&*change.previous.as_ref().unwrap().url, "a-large");
        assert_eq!(change.part(2.0, 3.0), None, "over");
        change.show("c", "c", 5, 3.0);
        assert_eq!(change.part(0.0, 3.0), None, "reduced motion");
        change.show("d", "d", 9, 4.0);
        assert_eq!(change.part(2.0, 4.0), None, "the view was away");
        change.show("e", "e", 10, 5.0);
        change.show("e", "e", 20, 5.5);
        assert_eq!(change.part(2.0, 5.5), None, "away in the middle");
    }
}
