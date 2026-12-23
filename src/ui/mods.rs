//! Settings → Mods: the native mods found (`crate::mods`), their switches and
//! sliders.

use crate::app::App;
use crate::i18n::gettext;
use crate::model::Action;
use crate::theme;

use super::settings::{row_matches, section, setting_slider};
use super::widgets;

/// Draws the page's sections that match `needle` (all of them when it is
/// empty); whether any did.
pub(super) fn sections(app: &mut App, ui: &mut egui::Ui, needle: &str) -> bool {
    let palette = app.palette;
    let locale = app.locale;
    let mut any = false;
    let mut changed = false;
    let mut settings = std::mem::take(&mut app.settings.mods);

    let title = gettext(locale, "Mods");
    let folder = gettext(locale, "Mods folder");
    let folder_note = gettext(
        locale,
        "Put each mod in a folder of its own here, then reload. Mods draw parts of the app and cannot reach your account, files or network.",
    );
    if row_matches(needle, &format!("{title} {folder}"), &folder_note) {
        any = true;
        let (open, reload) = (gettext(locale, "Open folder"), gettext(locale, "Reload"));
        let width =
            theme::soft_button_width(ui, &open) + theme::soft_button_width(ui, &reload) + 6.0;
        section(ui, &palette, &title, |ui| {
            widgets::setting_row_sized(ui, &palette, &folder, &folder_note, width, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Laid right to left.
                    if theme::soft_button(ui, &palette, None, &reload, false).clicked() {
                        app.actions.push(Action::ReloadMods);
                    }
                    if theme::soft_button(ui, &palette, None, &open, false).clicked() {
                        app.actions.push(Action::OpenModsFolder);
                    }
                });
            });
        });
    }

    for entry in &app.mods {
        let id = entry.id.as_str();
        let found = match &entry.found {
            Ok(found) => found,
            Err(error) => {
                if row_matches(needle, id, error) {
                    any = true;
                    section(ui, &palette, id, |ui| {
                        let label = gettext(locale, "This mod could not be loaded");
                        widgets::setting_row(ui, &palette, &label, error, |_| {});
                    });
                }
                continue;
            }
        };
        let manifest = &found.manifest;
        if !row_matches(needle, &manifest.name, &manifest.description) {
            continue;
        }
        any = true;
        let mut on = settings.enabled.contains(id);
        section(ui, &palette, &manifest.name, |ui| {
            let about = [
                &manifest.description,
                &manifest.version,
                &manifest.author,
                &manifest.license,
                &manifest.credits,
            ]
            .into_iter()
            .filter(|text| !text.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
            let label = gettext(locale, "Use this mod");
            widgets::setting_row(ui, &palette, &label, &about, |ui| {
                if widgets::switch(ui, &palette, &manifest.name, &mut on).changed() {
                    settings.set_enabled(&app.mods, id, on);
                    changed = true;
                }
            });
            if let Some(url) = crate::opener::web_address(&manifest.homepage) {
                let label = gettext(locale, "Homepage");
                let open = gettext(locale, "Open");
                widgets::setting_row(ui, &palette, &label, &url, |ui| {
                    if theme::soft_button(ui, &palette, None, &open, false).clicked() {
                        app.actions.push(Action::OpenUrl(url.clone()));
                    }
                });
            }
            if !on {
                return;
            }
            if let Some(error) = found.backdrop.as_ref().and_then(|b| b.shader.error.get()) {
                let label = gettext(locale, "This mod's backdrop could not be drawn");
                widgets::setting_row(ui, &palette, &label, error, |_| {});
            }
            for setting in &manifest.settings {
                widgets::setting_row(ui, &palette, &setting.label, &setting.description, |ui| {
                    let mut value = settings.value(id, setting);
                    let range = setting.min..=setting.max;
                    if setting_slider(ui, &palette, &mut value, range, |s| s, |v| v).changed() {
                        settings
                            .values
                            .entry(id.to_owned())
                            .or_default()
                            .insert(setting.key.clone(), value);
                        changed = true;
                    }
                });
            }
        });
    }

    app.settings.mods = settings;
    if changed {
        app.actions.push(Action::SettingsChanged);
    }
    any
}
