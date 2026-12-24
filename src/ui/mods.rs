//! Settings → Mods: the native mods found (`crate::mods`), their switches and
//! sliders.

use crate::app::App;
use crate::i18n::{Locale, gettext};
use crate::model::Action;
use crate::mods::{self, ModSetting, SettingKind};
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
                    if setting_control(ui, &palette, locale, id, setting, &mut value) {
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
    locale: Locale,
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
        SettingKind::Color => {
            let was = mods::rgb(*value);
            let mut color = was;
            color_control(ui, palette, locale, setting, &mut color);
            *value = mods::from_rgb(color);
            color != was
        }
    }
}

/// The colours in one row of a colour setting's popup, and their size.
const SWATCHES: usize = 7;
const SWATCH: f32 = 28.0;
const SWATCH_GAP: f32 = 6.0;

/// A box of `color` that can be clicked, ringed when `chosen`.
fn swatch(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    label: &str,
    color: [u8; 3],
    chosen: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size([SWATCH; 2].into(), egui::Sense::click());
    let [r, g, b] = color;
    let line = if chosen {
        egui::Stroke::new(2.0, palette.text)
    } else {
        egui::Stroke::new(1.0, palette.text.gamma_multiply(0.25))
    };
    let fill = egui::Color32::from_rgb(r, g, b);
    ui.painter()
        .rect(rect, 6.0, fill, line, egui::StrokeKind::Inside);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::ColorButton, true, chosen, label)
    });
    theme::focus_ring(ui, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A box of `color` that opens the setting's own colours, any other, and a
/// field for its `#rrggbb`.
fn color_control(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    locale: Locale,
    setting: &ModSetting,
    color: &mut [u8; 3],
) {
    let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
    let shown = hex(*color);
    let label = format!("{} {shown}", setting.label);
    let button = swatch(ui, palette, &label, *color, false);
    widgets::menu_popup(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(widgets::menu_frame(palette).inner_margin(12))
        .show(|ui| {
            let width = SWATCHES as f32 * (SWATCH + SWATCH_GAP) - SWATCH_GAP;
            ui.set_width(width);
            ui.spacing_mut().item_spacing = [SWATCH_GAP; 2].into();
            for row in setting.options.chunks(SWATCHES) {
                ui.horizontal(|ui| {
                    for name in row {
                        let Some(option) = crate::activity::parse_color(name) else {
                            continue;
                        };
                        if swatch(ui, palette, name, option, option == *color).clicked() {
                            *color = option;
                            ui.close();
                        }
                    }
                });
            }
            any_color(ui, &setting.label, width, color);
            // What is being typed stays as typed until it is a colour.
            let id = ui.id().with("hex");
            let typing = ui.data(|data| data.get_temp::<String>(id));
            let mut text = typing.unwrap_or_else(|| hex(*color));
            let field = widgets::text_edit(
                ui,
                locale,
                egui::TextEdit::singleline(&mut text)
                    .font(theme::regular(14.0))
                    .desired_width(width),
            );
            ui.ctx()
                .accesskit_node_builder(field.id, |node| node.set_label(setting.label.as_str()));
            if field.changed()
                && let Some(typed) = crate::activity::parse_color(&text)
            {
                *color = typed;
            }
            let focused = field.has_focus();
            ui.data_mut(|data| {
                if focused {
                    data.insert_temp(id, text);
                } else {
                    data.remove::<String>(id);
                }
            });
        });
}

/// The colour of a hue, saturation and brightness from 0 to 1.
fn from_hsv([h, s, v]: [f32; 3]) -> [u8; 3] {
    [5.0, 3.0, 1.0].map(|n| {
        let k = (n + h * 6.0) % 6.0;
        let part = v - v * s * k.min(4.0 - k).clamp(0.0, 1.0);
        (part * 255.0).round() as u8
    })
}

fn to_hsv(color: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = color.map(|part| f32::from(part) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let span = max - min;
    let h = if span == 0.0 {
        0.0
    } else if max == r {
        (g - b) / span
    } else if max == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    let s = if max == 0.0 { 0.0 } else { span / max };
    [(h / 6.0).rem_euclid(1.0), s, max]
}

/// Picks any colour: a box of saturations across and brightnesses up, over a
/// bar of hues.
fn any_color(ui: &mut egui::Ui, label: &str, width: f32, color: &mut [u8; 3]) {
    use egui::{Color32, Rect, Sense, Stroke, pos2, vec2};
    let solid = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    // Kept while it gives this colour: greys have no hue of their own.
    let id = ui.id().with("hsv");
    let kept = ui.data(|data| data.get_temp::<[f32; 3]>(id));
    let mut hsv = kept
        .filter(|hsv| from_hsv(*hsv) == *color)
        .unwrap_or_else(|| to_hsv(*color));
    let was = hsv;
    let place = |ui: &mut egui::Ui, height: f32| {
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, label));
        let at = response.interact_pointer_pos().map(|at| {
            let at = (at - rect.min) / rect.size();
            [at.x.clamp(0.0, 1.0), at.y.clamp(0.0, 1.0)]
        });
        (rect, at)
    };
    // A quad with a colour at each corner: left top, right top, left bottom,
    // right bottom.
    let quad = |ui: &egui::Ui, rect: Rect, colors: [Color32; 4]| {
        let mut mesh = egui::Mesh::default();
        let corners = [
            rect.left_top(),
            rect.right_top(),
            rect.left_bottom(),
            rect.right_bottom(),
        ];
        for (corner, color) in corners.into_iter().zip(colors) {
            mesh.colored_vertex(corner, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 2, 3);
        ui.painter().add(mesh);
    };

    let (shades, at) = place(ui, 120.0);
    if let Some([x, y]) = at {
        (hsv[1], hsv[2]) = (x, 1.0 - y);
    }
    let (hues, at) = place(ui, 14.0);
    if let Some([x, _]) = at {
        // The two ends are the same red.
        hsv[0] = x.min(0.999);
    }

    let hue = |h: f32| solid(from_hsv([h, 1.0, 1.0]));
    let (white, full, clear) = (Color32::WHITE, hue(hsv[0]), Color32::TRANSPARENT);
    quad(ui, shades, [white, full, white, full]);
    quad(ui, shades, [clear, clear, Color32::BLACK, Color32::BLACK]);
    for step in 0..6 {
        let (from, to) = (step as f32 / 6.0, (step + 1) as f32 / 6.0);
        let x = |part: f32| hues.left() + hues.width() * part;
        let part = Rect::from_min_max(pos2(x(from), hues.top()), pos2(x(to), hues.bottom()));
        let (from, to) = (hue(from), hue(to));
        quad(ui, part, [from, to, from, to]);
    }
    let knob = |ui: &egui::Ui, rect: Rect, x: f32, y: f32, fill: Color32| {
        // Inside its box at the ends.
        let at = rect.shrink(7.0).clamp(rect.min + rect.size() * vec2(x, y));
        ui.painter().circle(at, 6.0, fill, Stroke::new(2.0, white));
        ui.painter()
            .circle_stroke(at, 7.0, Stroke::new(1.0, Color32::from_black_alpha(90)));
    };
    knob(ui, shades, hsv[1], 1.0 - hsv[2], solid(from_hsv(hsv)));
    knob(ui, hues, hsv[0], 0.5, full);

    if hsv != was {
        *color = from_hsv(hsv);
    }
    ui.data_mut(|data| data.insert_temp(id, hsv));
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
    locale: Locale,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_survives_its_hue_saturation_and_brightness() {
        for color in [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [15, 52, 96],
            [233, 69, 96],
            [1, 200, 199],
            [120, 121, 3],
        ] {
            assert_eq!(from_hsv(to_hsv(color)), color);
        }
    }

    #[test]
    fn a_colours_popup_opens_and_its_swatches_choose() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let setting: ModSetting = serde_json::from_str(
            r##"{"key": "a", "label": "Tint", "type": "color", "options": ["#0f3460"]}"##,
        )
        .unwrap();
        let mut value = 0.0;
        let mut now = 0.0;
        let mut frame = |events: Vec<egui::Event>| {
            now += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600.0, 600.0),
                )),
                time: Some(now),
                events,
                ..Default::default()
            };
            let mut changed = false;
            let mut out = ctx.run_ui(input, |ui| {
                let palette = theme::Palette::dark();
                let locale = Locale::default();
                changed |= setting_control(ui, &palette, locale, "m", &setting, &mut value);
            });
            out.textures_delta.clear();
            (value, changed)
        };
        let click = |at: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut press = |at: egui::Pos2| {
            frame(vec![egui::Event::PointerMoved(at)]);
            frame(vec![click(at, true)]);
            let done = frame(vec![click(at, false)]);
            frame(vec![]);
            done
        };
        // The box itself, then the first colour under it.
        let button = egui::pos2(20.0, 20.0);
        assert_eq!(press(button), (0.0, false));
        assert!(egui::Popup::is_any_open(&ctx));
        assert_eq!(press(egui::pos2(26.0, 62.0)), (0x0f3460 as f32, true));
        assert!(!egui::Popup::is_any_open(&ctx));
    }
}
