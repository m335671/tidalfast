//! The `styles` of native mods: CSS values for the app's named parts
//! (`crate::luna::dom_anchors`), taken straight to what the interface draws
//! from ([`DomOverlay`]), with no script and no Luna.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;
use serde_json::{Map, Value};

use super::{Found, Manifest, ModSetting, ModSettings, SettingKind};
use crate::luna::dom::{DomOverlay, HostOverride, Style};
use crate::theme::Icon;

const MAX_RULES: usize = 256;

/// The states of the app a rule can wait for, as `@name`.
pub const STATES: [&str; 7] = [
    "@playing",
    "@now-playing",
    "@quality-low",
    "@quality-high",
    "@quality-lossless",
    "@quality-max",
    "@light",
];

/// Before a part's name: the state of the pointer being over that part.
const HOVER: &str = "@hover:";

/// One name or a list of them.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Names {
    One(String),
    Many(Vec<String>),
}

impl Names {
    fn iter(&self) -> impl Iterator<Item = &str> {
        match self {
            Self::One(name) => std::slice::from_ref(name),
            Self::Many(names) => names,
        }
        .iter()
        .map(String::as_str)
    }
}

/// A button a mod adds to the now-playing view's header. It turns itself on
/// and off, off when the app starts, and rules name its `key` like a switch.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Button {
    pub key: String,
    label: String,
    /// The app's icon of that name.
    icon: String,
    /// The label and icon while it is on, its own when left out.
    on_label: Option<String>,
    on_icon: Option<String>,
    /// When it is shown, as for a [`Rule`].
    when: Option<Names>,
}

/// A mod's [`Button`] as it stands.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownButton {
    /// The mod and the button's key.
    pub id: (String, String),
    pub label: String,
    pub icon: Icon,
}

fn icon(name: &str) -> Option<Icon> {
    let named = |icon: &Icon| {
        let file = icon.uri().rsplit('/').next().unwrap_or_default();
        let file = file.strip_prefix("tidalfast-icon-").unwrap_or(file);
        let file = file.strip_prefix("lucide-").unwrap_or(file);
        file.strip_suffix(".svg") == Some(name)
    };
    Icon::ALL.iter().copied().find(named)
}

/// CSS properties and their values, in which `{key}` is a setting's.
type Declarations = BTreeMap<String, String>;

/// A look for some of the app's parts.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// The parts, by name; a `*` in one stands for any words but no `:`.
    part: Names,
    /// Settings that must be on (`key`) or at a value (`key=2`) and states of
    /// the app ([`STATES`]), all of them; a `!` in front turns one round.
    when: Option<Names>,
    #[serde(default)]
    style: Declarations,
    /// The boxes under and over what the part holds.
    #[serde(default)]
    before: Declarations,
    #[serde(default)]
    after: Declarations,
}

impl Rule {
    fn sections(&self) -> [(&'static str, &Declarations); 3] {
        [
            ("style", &self.style),
            ("before", &self.before),
            ("after", &self.after),
        ]
    }
}

/// Whether every condition of a `when` holds.
fn holds(when: Option<&Names>, on: &dyn Fn(&str) -> bool) -> bool {
    when.into_iter()
        .flat_map(Names::iter)
        .all(|name| match name.strip_prefix('!') {
            Some(name) => !on(name),
            None => on(name),
        })
}

/// A setting's name and, for `key=2`, the value it must have.
fn condition(name: &str) -> (&str, Option<f32>) {
    match name.split_once('=') {
        Some((key, value)) => (key, Some(value.parse().unwrap_or(f32::NAN))),
        None => (name, None),
    }
}

/// A setting's value as a style writes it: a number, or a colour's red, green
/// and blue for `rgb()` and `rgba()`.
fn written(setting: &ModSetting, value: f32) -> String {
    if setting.kind == SettingKind::Color {
        let [r, g, b] = super::rgb(value);
        return format!("{r}, {g}, {b}");
    }
    value.to_string()
}

/// `value` with each `{key}` replaced by what `read` gives, or the key it
/// does not know.
fn filled(value: &str, read: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some((before, after)) = rest.split_once('{') {
        let (key, after) = after
            .split_once('}')
            .ok_or_else(|| "a { without its }".to_owned())?;
        out.push_str(before);
        out.push_str(&read(key).ok_or_else(|| format!("no setting {key:?}"))?);
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}

/// A CSS `transition` as the interface reads it: `property seconds delay
/// timing` for each.
fn transition(value: &str) -> String {
    let seconds = |word: &str| {
        let number = |unit: &str| word.strip_suffix(unit)?.parse::<f32>().ok();
        number("ms").map(|ms| ms / 1000.0).or_else(|| number("s"))
    };
    let entry = |entry: &str| {
        let (mut name, mut timing, mut times) = ("all", "ease", Vec::new());
        // A timing function is one word there.
        let entry = entry.trim().replace(", ", ",");
        for word in entry.split_whitespace() {
            if let Some(time) = seconds(word) {
                times.push(time);
            } else if word.contains('(')
                || word.starts_with("ease")
                || matches!(word, "linear" | "step-start" | "step-end")
            {
                timing = word;
            } else {
                name = word;
            }
        }
        times.resize(2, 0.0);
        format!("{name} {} {} {timing}", times[0], times[1])
    };
    let entries = crate::ui::css_motion::split_list(value)
        .into_iter()
        .map(entry);
    entries.collect::<Vec<_>>().join(",")
}

/// Refuses a value that would fetch something: a mod reaches no network.
fn harmless(value: &str) -> Result<(), String> {
    let lower = value.to_ascii_lowercase();
    if lower.contains("url(") || lower.contains("image-set(") || lower.contains('\\') {
        return Err("a mod cannot load pictures".into());
    }
    Ok(())
}

pub(super) fn check(manifest: &Manifest) -> Result<(), String> {
    if manifest.styles.len() > MAX_RULES {
        return Err(format!("mod.json: more than {MAX_RULES} styles"));
    }
    let setting = |key: &str| {
        let found = manifest.settings.iter().find(|s| s.key == key);
        found.map(|s| written(s, s.default))
    };
    let value = |name: &str, value: &str| {
        filled(value, setting)
            .and_then(|value| harmless(&value))
            .map_err(|why| format!("mod.json: {name}: {why}"))
    };
    for (name, text) in &manifest.vars {
        if !name.starts_with("--") {
            return Err(format!("mod.json: vars: {name:?} must start with --"));
        }
        value(name, text)?;
    }
    for button in &manifest.buttons {
        for name in [Some(&button.icon), button.on_icon.as_ref()] {
            if let Some(name) = name.filter(|name| icon(name).is_none()) {
                return Err(format!("mod.json: buttons: no icon {name:?}"));
            }
        }
    }
    let whens = manifest.styles.iter().map(|rule| &rule.when);
    for when in whens.chain(manifest.buttons.iter().map(|button| &button.when)) {
        for name in when.iter().flat_map(Names::iter) {
            let name = name.strip_prefix('!').unwrap_or(name);
            let (key, value) = condition(name);
            let known = setting(key).is_some() && !value.is_some_and(f32::is_nan);
            let known = known
                || STATES.contains(&name)
                || name.starts_with(HOVER)
                || manifest.buttons.iter().any(|button| button.key == name);
            if !known {
                return Err(format!("mod.json: when: no setting or state {name:?}"));
            }
        }
    }
    for rule in &manifest.styles {
        for (property, text) in rule.sections().into_iter().flat_map(|(_, all)| all) {
            // One the interface does not draw is left out of its style.
            let one = Map::from_iter([(property.clone(), Value::from("0"))]);
            let known: Result<Style, _> = serde_json::from_value(one.into());
            if !known.is_ok_and(|style| !style.is_empty()) {
                return Err(format!("mod.json: styles: {property:?} is not supported"));
            }
            value(property, text)?;
        }
    }
    Ok(())
}

/// What the mods turned on make of the interface, kept until something it is
/// made of changes.
#[derive(Default)]
pub struct Styles {
    made_from: Option<(Vec<u64>, ModSettings, States)>,
    overlay: Option<Arc<DomOverlay>>,
    /// The buttons that are on.
    pressed: BTreeSet<(String, String)>,
    buttons: Vec<ShownButton>,
    names_lyrics: bool,
}

/// What a `when` can hold: the app's [`STATES`], the parts under the
/// pointer, and the mods' buttons that are on.
#[derive(Clone, Default, PartialEq)]
struct States {
    app: Vec<&'static str>,
    hovered: Vec<String>,
    pressed: BTreeSet<(String, String)>,
}

/// The mods turned on that change how the app's parts look.
fn styling<'a>(
    mods: &'a [Found],
    settings: &'a ModSettings,
) -> impl Iterator<Item = (&'a str, &'a super::Mod)> {
    mods.iter()
        .filter(|entry| settings.enabled.contains(&entry.id))
        .filter_map(|entry| Some((entry.id.as_str(), entry.found.as_ref().ok()?)))
        .filter(|(_, found)| !found.manifest.styles.is_empty() || !found.manifest.vars.is_empty())
}

/// Styles that change nothing.
pub fn nothing() -> Arc<DomOverlay> {
    static NOTHING: std::sync::LazyLock<Arc<DomOverlay>> = std::sync::LazyLock::new(|| {
        Arc::new(overlay(
            std::iter::empty(),
            &ModSettings::default(),
            &States::default(),
        ))
    });
    Arc::clone(&NOTHING)
}

impl Styles {
    /// The look of the app's parts under `settings`, in the [`STATES`] of the
    /// app and with the pointer over the parts `hovered` tells; `None` when no
    /// mod turned on styles any.
    pub fn overlay(
        &mut self,
        mods: &[Found],
        settings: &ModSettings,
        app: Vec<&'static str>,
        hovered: impl Fn(&str) -> Option<bool>,
    ) -> Option<Arc<DomOverlay>> {
        let on = || styling(mods, settings);
        if on().next().is_none() {
            *self = Self::default();
            return None;
        }
        let was = self.made_from.as_ref().map(|(_, _, states)| states);
        let mut over: Vec<String> = on()
            .flat_map(|(_, found)| &found.manifest.styles)
            .flat_map(|rule| rule.when.iter().flat_map(Names::iter))
            .filter_map(|name| name.trim_start_matches('!').strip_prefix(HOVER))
            .filter(|part| {
                // Not known before the page is described: as it was.
                hovered(part)
                    .unwrap_or_else(|| was.is_some_and(|was| was.hovered.iter().any(|p| p == part)))
            })
            .map(str::to_owned)
            .collect();
        over.sort();
        over.dedup();
        let same = self.made_from.as_ref().is_some_and(|(serials, was, at)| {
            was == settings
                && at.app == app
                && at.hovered == over
                && at.pressed == self.pressed
                && on()
                    .map(|(_, found)| found.serial)
                    .eq(serials.iter().copied())
        });
        if !same {
            let states = States {
                app,
                hovered: over,
                pressed: self.pressed.clone(),
            };
            let manifests = || on().map(|(id, found)| (id, &found.manifest));
            let mut new = overlay(manifests(), settings, &states);
            // Only parts changed, not what all of them are drawn with: what
            // was made for the others stays.
            if let Some(old) = &self.overlay
                && old.vars == new.vars
                && old.patterns == new.patterns
            {
                new.root_theme_version = old.root_theme_version;
            }
            self.overlay = Some(Arc::new(new));
            self.buttons = manifests()
                .flat_map(|(id, manifest)| buttons(id, manifest, settings, &states))
                .collect();
            // A part, or a condition on one, whatever holds now.
            self.names_lyrics = manifests().flat_map(|(_, m)| &m.styles).any(|rule| {
                let when = rule.when.iter().flat_map(Names::iter);
                rule.part.iter().chain(when).any(fits_lyrics)
            });
            let serials = on().map(|(_, found)| found.serial).collect();
            self.made_from = Some((serials, settings.clone(), states));
        }
        self.overlay.clone()
    }

    /// Whether a style is for the lyrics or their lines, or depends on them.
    pub fn names_lyrics(&self) -> bool {
        self.names_lyrics
    }

    /// The buttons to show, in the mods' order.
    pub fn buttons(&self) -> &[ShownButton] {
        &self.buttons
    }

    /// Turns a button on, or off when it is.
    pub fn press(&mut self, button: &(String, String)) {
        if !self.pressed.remove(button) {
            self.pressed.insert(button.clone());
        }
    }
}

/// Whether the part `name`, or the one the pointer is over in the condition
/// `name`, can be the lyrics or one of their lines.
fn fits_lyrics(name: &str) -> bool {
    let part = name.trim_start_matches('!');
    let part = part.strip_prefix(HOVER).unwrap_or(part);
    match part.split_once('*') {
        Some((start, _)) => start.starts_with("lyric") || "lyric".starts_with(start),
        None => part.starts_with("lyric"),
    }
}

/// Whether the condition `name` of mod `id` holds.
fn is_on(
    id: &str,
    manifest: &Manifest,
    settings: &ModSettings,
    states: &States,
    name: &str,
) -> bool {
    let (key, wanted) = condition(name);
    let setting = manifest.settings.iter().find(|s| s.key == key);
    states.app.contains(&name)
        || name
            .strip_prefix(HOVER)
            .is_some_and(|part| states.hovered.iter().any(|p| p == part))
        || states.pressed.iter().any(|(m, key)| m == id && key == name)
        || setting.is_some_and(|setting| {
            let value = settings.value(id, setting);
            wanted.map_or(value != 0.0, |at| value == at)
        })
}

fn buttons(
    id: &str,
    manifest: &Manifest,
    settings: &ModSettings,
    states: &States,
) -> Vec<ShownButton> {
    let on = |name: &str| is_on(id, manifest, settings, states, name);
    let shown = |button: &Button| {
        let (mut label, mut name) = (&button.label, &button.icon);
        if on(&button.key) {
            label = button.on_label.as_ref().unwrap_or(label);
            name = button.on_icon.as_ref().unwrap_or(name);
        }
        Some(ShownButton {
            id: (id.to_owned(), button.key.clone()),
            label: label.clone(),
            icon: icon(name)?,
        })
    };
    let all = manifest.buttons.iter();
    all.filter(|button| holds(button.when.as_ref(), &on))
        .filter_map(shown)
        .collect()
}

fn overlay<'a>(
    mods: impl Iterator<Item = (&'a str, &'a Manifest)>,
    settings: &ModSettings,
    states: &States,
) -> DomOverlay {
    static VERSION: AtomicU64 = AtomicU64::new(1);
    let version = VERSION.fetch_add(1, Ordering::Relaxed);
    let mut parts: BTreeMap<&str, Map<String, Value>> = BTreeMap::new();
    let mut vars = BTreeMap::new();
    for (id, manifest) in mods {
        let read = |key: &str| {
            let setting: Option<&ModSetting> = manifest.settings.iter().find(|s| s.key == key);
            setting.map(|setting| written(setting, settings.value(id, setting)))
        };
        let on = |name: &str| is_on(id, manifest, settings, states, name);
        for (name, value) in &manifest.vars {
            if let Ok(value) = filled(value, read) {
                vars.insert(name.clone(), value);
            }
        }
        for rule in manifest
            .styles
            .iter()
            .filter(|rule| holds(rule.when.as_ref(), &on))
        {
            for part in rule.part.iter() {
                let look = parts.entry(part).or_default();
                for (section, declarations) in rule.sections() {
                    if declarations.is_empty() {
                        continue;
                    }
                    let into = look.entry(section).or_insert_with(|| Map::new().into());
                    for (property, value) in declarations {
                        if let Ok(mut value) = filled(value, read) {
                            if property == "transition" {
                                value = transition(&value);
                            }
                            into[property] = value.into();
                        }
                    }
                }
            }
        }
    }
    let mut out = DomOverlay {
        version,
        theme_version: version,
        root_theme_version: version,
        vars: vars.into(),
        ..DomOverlay::default()
    };
    for (part, look) in parts {
        let mut host: HostOverride = serde_json::from_value(look.into()).unwrap_or_default();
        host.glass = host.style.background_image.is_none();
        if part.contains('*') {
            out.patterns.push((part.into(), host));
        } else {
            out.hosts.insert(part.into(), host);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(json: &str) -> Result<Vec<Found>, String> {
        let root = crate::paths::unique_test_dir("mods-styles");
        std::fs::create_dir_all(root.join("m")).unwrap();
        std::fs::write(root.join("m/mod.json"), json).unwrap();
        let mods = super::super::scan(&root);
        match &mods[0].found {
            Ok(_) => Ok(mods),
            Err(error) => Err(error.clone()),
        }
    }

    #[test]
    fn only_styles_of_the_lyrics_name_them() {
        for name in ["lyrics", "lyric:3", "lyric:*", "*", "!@hover:lyrics", "l*"] {
            assert!(fits_lyrics(name), "{name}");
        }
        for name in ["now-playing-tab:lyrics", "cover", "card-*", "@playing"] {
            assert!(!fits_lyrics(name), "{name}");
        }
    }

    #[test]
    fn a_mod_styles_parts_by_its_settings_and_the_apps_state() {
        let mods = found(
            r#"{"api": 1, "name": "x", "vars": {"--wave-x": "rgb({round}, 0, 0)"},
            "settings": [
              {"key": "round", "label": "l", "min": 0, "max": 50, "default": 5},
              {"key": "wide", "label": "l", "type": "switch"}],
            "styles": [
              {"part": ["footer-player", "card-cover:*"],
               "style": {"border-radius": "{round}px", "opacity": "1"}},
              {"part": "footer-player", "when": ["wide", "@playing"],
               "style": {"opacity": "0.5"}, "before": {"color": "red"}},
              {"part": "sidebar", "when": ["!wide", "round=5"], "style": {"display": "none"}}]}"#,
        )
        .unwrap();
        let mut settings = ModSettings::default();
        let mut styles = Styles::default();
        assert!(
            styles.overlay(&mods, &settings, vec![], |_| None).is_none(),
            "off"
        );
        settings.enabled.insert("m".into());
        let first = styles
            .overlay(&mods, &settings, vec!["@playing"], |_| None)
            .unwrap();
        let again = styles
            .overlay(&mods, &settings, vec!["@playing"], |_| None)
            .unwrap();
        assert!(Arc::ptr_eq(&first, &again), "kept");
        assert_eq!(first.vars["--wave-x"], "rgb(5, 0, 0)");
        let bar = &first.hosts["footer-player"];
        assert_eq!(bar.style.border_radius.as_deref(), Some("5px"));
        assert_eq!(bar.style.opacity.as_deref(), Some("1"));
        assert!(first.host("sidebar").unwrap().style.hidden());
        assert!(first.host("card-cover:12").is_some());
        assert!(first.host("card:12").is_none());
        assert!(first.host("card-cover:12:frame").is_none());

        settings.values = [("m".into(), [("wide".into(), 1.0)].into())].into();
        let wide = styles
            .overlay(&mods, &settings, vec!["@playing"], |_| None)
            .unwrap();
        assert!(wide.version > first.version);
        let bar = &wide.hosts["footer-player"];
        assert_eq!(bar.style.opacity.as_deref(), Some("0.5"), "the last wins");
        assert_eq!(bar.style.border_radius.as_deref(), Some("5px"));
        assert!(bar.before.is_some());
        assert!(wide.host("sidebar").is_none());
        let paused = styles.overlay(&mods, &settings, vec![], |_| None).unwrap();
        assert!(paused.hosts["footer-player"].before.is_none());
    }

    #[test]
    fn a_colour_setting_is_written_for_rgba() {
        let mods = found(
            r##"{"api": 1, "name": "x",
            "settings": [{"key": "tint", "label": "l", "type": "color", "default": "#0f3460"}],
            "styles": [{"part": "footer-player",
              "style": {"background-color": "rgba({tint}, 50%)"}},
              {"part": "sidebar", "when": "!tint", "style": {"opacity": "0"}}]}"##,
        )
        .unwrap();
        let mut settings = ModSettings::default();
        settings.enabled.insert("m".into());
        let mut styles = Styles::default();
        let mut look = |settings: &ModSettings| {
            let all = styles.overlay(&mods, settings, vec![], |_| None).unwrap();
            let bar = all.hosts["footer-player"].style.background_color.clone();
            (bar.unwrap(), all.hosts.contains_key("sidebar"))
        };
        assert_eq!(look(&settings), ("rgba(15, 52, 96, 50%)".into(), false));
        settings.values = [("m".into(), [("tint".into(), 0.0)].into())].into();
        assert_eq!(look(&settings), ("rgba(0, 0, 0, 50%)".into(), true));
    }

    #[test]
    fn a_button_and_the_pointer_turn_styles_on() {
        let mods = found(
            r#"{"api": 1, "name": "x",
            "settings": [{"key": "offer", "label": "l", "type": "switch", "default": true}],
            "buttons": [{"key": "hidden", "label": "Hide", "icon": "eye-off",
              "on_label": "Show", "on_icon": "eye", "when": "offer"}],
            "styles": [{"part": "footer-player", "when": ["hidden", "!@hover:footer-player"],
              "style": {"opacity": "0"}}]}"#,
        )
        .unwrap();
        let mut settings = ModSettings::default();
        settings.enabled.insert("m".into());
        let mut styles = Styles::default();
        let hides = |styles: &mut Styles, over: Option<bool>| {
            let all = styles.overlay(&mods, &settings, vec![], |_| over).unwrap();
            (
                all.hosts.contains_key("footer-player"),
                all.root_theme_version,
            )
        };
        let (hidden, root) = hides(&mut styles, Some(false));
        assert!(!hidden);
        let button = styles.buttons()[0].clone();
        assert_eq!((&*button.label, button.icon), ("Hide", Icon::EyeOff));
        styles.press(&button.id);
        assert_eq!(hides(&mut styles, Some(false)), (true, root));
        assert_eq!(styles.buttons()[0].label, "Show");
        assert!(!hides(&mut styles, Some(true)).0, "under the pointer");
        assert!(!hides(&mut styles, None).0, "as it was");
        styles.press(&button.id);
        assert!(!hides(&mut styles, Some(false)).0);

        settings.values = [("m".into(), [("offer".into(), 0.0)].into())].into();
        styles.overlay(&mods, &settings, vec![], |_| None);
        assert!(styles.buttons().is_empty());
    }

    #[test]
    fn a_transition_is_written_as_in_css() {
        for (css, ours) in [
            ("opacity 0.4s ease-in-out", "opacity 0.4 0 ease-in-out"),
            (
                "opacity 150ms, color 1s cubic-bezier(.4, 0, .2, 1) 0.5s",
                "opacity 0.15 0 ease,color 1 0.5 cubic-bezier(.4,0,.2,1)",
            ),
            (".3s", "all 0.3 0 ease"),
        ] {
            assert_eq!(transition(css), ours);
        }
    }

    #[test]
    fn a_luna_theme_wins_over_a_mod_property_by_property() {
        let overlay = |json: &str| serde_json::from_str::<DomOverlay>(json).unwrap();
        let theme = overlay(
            r##"{"version": 9, "vars": {"--a": "theme"},
            "hosts": {"sidebar": {"style": {"color": "red"}}}}"##,
        );
        let mods = overlay(
            r##"{"version": 2, "vars": {"--a": "mod", "--b": "mod"}, "hosts": {
            "sidebar": {"style": {"color": "blue", "opacity": "0.5"}, "before": {"color": "blue"}},
            "cover": {"style": {"border-radius": "5px"}}}}"##,
        );
        let both = theme.over(&mods);
        assert_eq!(both.version, 9);
        assert_eq!((&*both.vars["--a"], &*both.vars["--b"]), ("theme", "mod"));
        let sidebar = &both.hosts["sidebar"];
        assert_eq!(sidebar.style.color.as_deref(), Some("red"));
        assert_eq!(sidebar.style.opacity.as_deref(), Some("0.5"));
        assert!(sidebar.before.is_some());
        assert!(both.hosts.contains_key("cover"));
    }

    #[test]
    fn a_style_that_cannot_work_says_why() {
        for (style, why) in [
            (r#""style": {"background": "red"}"#, "not supported"),
            (r#""style": {"colour": "red"}"#, "not supported"),
            (r#""style": {"width": "{gone}px"}"#, "no setting"),
            (r#""style": {"width": "{gone"}"#, "without its"),
            (
                r#""style": {"background-image": "URL(https://a.b/c.png)"}"#,
                "cannot load",
            ),
            (r#""when": "@asleep""#, "no setting or state"),
            (r#""when": "gone=1""#, "no setting or state"),
            (r#""styel": {}"#, "unknown field"),
            (
                r#""style": {}}], "buttons": [{"key": "b", "label": "l", "icon": "nope""#,
                "no icon",
            ),
            (
                r#""style": {}}], "buttons": [{"key": "B b", "label": "l", "icon": "eye""#,
                "cannot be used",
            ),
        ] {
            let json =
                format!(r#"{{"api": 1, "name": "x", "styles": [{{"part": "sidebar", {style}}}]}}"#);
            let error = found(&json).unwrap_err();
            assert!(error.contains(why), "{style}: {error}");
        }
    }
}
