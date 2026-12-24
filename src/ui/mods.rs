//! Settings → Mods: the native mods found (`crate::mods`), their switches and
//! sliders.

use crate::app::App;
use crate::i18n::gettext;
use crate::model::Action;
use crate::mods::{ModSetting, SettingKind};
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
    let busy = app.mod_install.busy;
    let mut settings = std::mem::take(&mut app.settings.mods);

    let title = gettext(locale, "Mods");
    let folder = gettext(locale, "Mods folder");
    let folder_note = gettext(
        locale,
        "Install a mod from a link, or put its folder here and reload. Mods draw parts of the app and cannot reach your account, files or network.",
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
                    if reload_button(ui, &palette, &reload) {
                        app.actions.push(Action::ReloadMods);
                    }
                    if theme::soft_button(ui, &palette, None, &open, false).clicked() {
                        app.actions.push(Action::OpenModsFolder);
                    }
                });
            });
            widgets::setting_row_separator(ui, &palette);
            install_field(app, ui);
            widgets::setting_row_separator(ui, &palette);
            let names = gettext(locale, "Show the names of parts");
            let note = gettext(
                locale,
                "For writing mods: names what is under the pointer, as a mod's styles call it.",
            );
            widgets::setting_row(ui, &palette, &names, &note, |ui| {
                widgets::switch(ui, &palette, &names, &mut app.mod_part_names);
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
                        source_row(ui, &palette, locale, entry, busy, &mut app.actions);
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
            source_row(ui, &palette, locale, entry, busy, &mut app.actions);
            if !on {
                return;
            }
            if let Some(error) = found.hooks().find_map(|hook| hook.shader.error.get()) {
                let label = gettext(locale, "This mod could not be drawn");
                widgets::setting_row(ui, &palette, &label, error, |_| {});
            }
            for setting in &manifest.settings {
                widgets::setting_row(ui, &palette, &setting.label, &setting.description, |ui| {
                    let mut value = settings.value(id, setting);
                    if setting_control(ui, &palette, id, setting, &mut value) {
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

/// The control of `setting`, at `value`; whether it moved it.
fn setting_control(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    id: &str,
    setting: &ModSetting,
    value: &mut f32,
) -> bool {
    match setting.kind {
        SettingKind::Slider => {
            let range = setting.min..=setting.max;
            setting_slider(ui, palette, value, range, |s| s, |v| v).changed()
        }
        SettingKind::Switch => {
            let mut on = *value != 0.0;
            let changed = widgets::switch(ui, palette, &setting.label, &mut on).changed();
            *value = f32::from(u8::from(on));
            changed
        }
        SettingKind::Choice => {
            let was = *value as usize;
            let mut at = was;
            let shown = setting.options.get(at).map_or("", String::as_str);
            widgets::tidal_combo_style(ui, palette);
            egui::ComboBox::from_id_salt(("mod-choice", id, &setting.key))
                .icon(widgets::combo_chevron)
                .selected_text(shown)
                .width(200.0_f32.min(ui.available_width()))
                .show_ui(ui, |ui| {
                    for (index, option) in setting.options.iter().enumerate() {
                        ui.selectable_value(&mut at, index, option);
                    }
                })
                .response
                .widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::ComboBox,
                        true,
                        setting.label.as_str(),
                    )
                });
            *value = at as f32;
            at != was
        }
    }
}

/// How long the Reload button turns after a click, in seconds. Reloading takes
/// no time to see.
const RELOAD_TURN: f64 = 0.6;

/// The Reload button, a turning ring in its place just after a click; whether
/// it was clicked.
fn reload_button(ui: &mut egui::Ui, palette: &theme::Palette, label: &str) -> bool {
    let id = egui::Id::new("mods-reload");
    let now = ui.input(|input| input.time);
    let clicked: Option<(f64, egui::Vec2)> = ui.data(|data| data.get_temp(id));
    if let Some((_, size)) = clicked.filter(|(at, _)| now - at < RELOAD_TURN) {
        ui.allocate_ui_with_layout(
            size,
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.set_min_size(size);
                let ring = egui::Rect::from_center_size(ui.max_rect().center(), [18.0; 2].into());
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(ring));
                theme::spinner(&mut ui, 18.0, palette.secondary).widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, false, label)
                });
            },
        );
        ui.ctx().request_repaint();
        return false;
    }
    let button = theme::soft_button(ui, palette, None, label, false);
    if button.clicked() {
        ui.data_mut(|data| data.insert_temp(id, (now, button.rect.size())));
        ui.ctx().request_repaint();
    }
    button.clicked()
}

/// The link a mod installs from.
fn install_field(app: &mut App, ui: &mut egui::Ui) {
    let palette = app.palette;
    let locale = app.locale;
    let install = gettext(locale, "Install");
    let label = gettext(locale, "Install from a link");
    let field = widgets::labeled_field(
        ui,
        &palette,
        locale,
        &label,
        &mut app.mod_install.link,
        "https://.../mod.json",
        false,
    );
    let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let ready = !app.mod_install.busy && !app.mod_install.link.trim().is_empty();
        let clicked = ui
            .add_enabled_ui(ready, |ui| theme::pill_button(ui, &palette, &install, true))
            .inner
            .clicked();
        if ready && (clicked || entered) {
            let link = app.mod_install.link.clone();
            app.actions.push(Action::InstallMod(link));
        }
        if app.mod_install.busy {
            ui.spinner();
        } else if let Some(error) = &app.mod_install.error {
            theme::text(ui, error, theme::medium(13.0), palette.danger);
        }
    });
}

/// Update and Remove, for a mod installed from a link.
fn source_row(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    locale: crate::i18n::Locale,
    entry: &crate::mods::Found,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let Some(source) = &entry.source else {
        return;
    };
    let label = gettext(locale, "Installed from a link");
    let (update, remove) = (gettext(locale, "Update"), gettext(locale, "Remove"));
    let width = theme::soft_button_width(ui, &update) + theme::soft_button_width(ui, &remove) + 6.0;
    widgets::setting_row_sized(ui, palette, &label, source, width, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            // Laid right to left.
            if theme::soft_button(ui, palette, None, &remove, false).clicked() {
                actions.push(Action::RemoveMod(entry.id.clone()));
            }
            ui.add_enabled_ui(!busy, |ui| {
                if theme::soft_button(ui, palette, None, &update, false).clicked() {
                    actions.push(Action::InstallMod(source.clone()));
                }
            });
        });
    });
}
