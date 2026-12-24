//! The `styles` of native mods: CSS values for the app's named parts
//! (`crate::luna::dom_anchors`), taken straight to what the interface draws
//! from ([`DomOverlay`]), with no script and no Luna.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;
use serde_json::{Map, Value};

use super::{Found, Manifest, ModSetting, ModSettings};
use crate::luna::dom::{DomOverlay, HostOverride, Style};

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

    fn applies(&self, on: &dyn Fn(&str) -> bool) -> bool {
        self.when
            .iter()
            .flat_map(Names::iter)
            .all(|name| match name.strip_prefix('!') {
                Some(name) => !on(name),
                None => on(name),
            })
    }
}

/// A setting's name and, for `key=2`, the value it must have.
fn condition(name: &str) -> (&str, Option<f32>) {
    match name.split_once('=') {
        Some((key, value)) => (key, Some(value.parse().unwrap_or(f32::NAN))),
        None => (name, None),
    }
}

/// `value` with each `{key}` replaced by what `read` gives, or the key it
/// does not know.
fn filled(value: &str, read: impl Fn(&str) -> Option<f32>) -> Result<String, String> {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some((before, after)) = rest.split_once('{') {
        let (key, after) = after
            .split_once('}')
            .ok_or_else(|| "a { without its }".to_owned())?;
        out.push_str(before);
        out.push_str(
            &read(key)
                .ok_or_else(|| format!("no setting {key:?}"))?
                .to_string(),
        );
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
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
        found.map(|s| s.default)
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
    for rule in &manifest.styles {
        for name in rule.when.iter().flat_map(Names::iter) {
            let name = name.strip_prefix('!').unwrap_or(name);
            let (key, value) = condition(name);
            let known = setting(key).is_some() && !value.is_some_and(f32::is_nan);
            if !STATES.contains(&name) && !known {
                return Err(format!("mod.json: when: no setting or state {name:?}"));
            }
        }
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
    made_from: Option<(Vec<u64>, ModSettings, Vec<&'static str>)>,
    overlay: Option<Arc<DomOverlay>>,
}

/// Styles that change nothing.
pub fn nothing() -> Arc<DomOverlay> {
    static NOTHING: std::sync::LazyLock<Arc<DomOverlay>> = std::sync::LazyLock::new(|| {
        Arc::new(overlay(std::iter::empty(), &ModSettings::default(), &[]))
    });
    Arc::clone(&NOTHING)
}

impl Styles {
    /// The look of the app's parts under `settings`, given the [`STATES`] it
    /// is in; `None` when no mod turned on styles any.
    pub fn overlay(
        &mut self,
        mods: &[Found],
        settings: &ModSettings,
        states: Vec<&'static str>,
    ) -> Option<Arc<DomOverlay>> {
        let on = || {
            mods.iter()
                .filter(|entry| settings.enabled.contains(&entry.id))
                .filter_map(|entry| Some((entry.id.as_str(), entry.found.as_ref().ok()?)))
                .filter(|(_, found)| {
                    !found.manifest.styles.is_empty() || !found.manifest.vars.is_empty()
                })
        };
        if on().next().is_none() {
            *self = Self::default();
            return None;
        }
        let same = self.made_from.as_ref().is_some_and(|(serials, was, at)| {
            was == settings
                && *at == states
                && on()
                    .map(|(_, found)| found.serial)
                    .eq(serials.iter().copied())
        });
        if !same {
            let manifests = on().map(|(id, found)| (id, &found.manifest));
            self.overlay = Some(Arc::new(overlay(manifests, settings, &states)));
            let serials = on().map(|(_, found)| found.serial).collect();
            self.made_from = Some((serials, settings.clone(), states));
        }
        self.overlay.clone()
    }
}

fn overlay<'a>(
    mods: impl Iterator<Item = (&'a str, &'a Manifest)>,
    settings: &ModSettings,
    states: &[&str],
) -> DomOverlay {
    static VERSION: AtomicU64 = AtomicU64::new(1);
    let version = VERSION.fetch_add(1, Ordering::Relaxed);
    let mut parts: BTreeMap<&str, Map<String, Value>> = BTreeMap::new();
    let mut vars = BTreeMap::new();
    for (id, manifest) in mods {
        let read = |key: &str| {
            let setting: Option<&ModSetting> = manifest.settings.iter().find(|s| s.key == key);
            setting.map(|setting| settings.value(id, setting))
        };
        let on = |name: &str| {
            let (key, wanted) = condition(name);
            states.contains(&name)
                || read(key).is_some_and(|value| wanted.map_or(value != 0.0, |at| value == at))
        };
        for (name, value) in &manifest.vars {
            if let Ok(value) = filled(value, read) {
                vars.insert(name.clone(), value);
            }
        }
        for rule in manifest.styles.iter().filter(|rule| rule.applies(&on)) {
            for part in rule.part.iter() {
                let look = parts.entry(part).or_default();
                for (section, declarations) in rule.sections() {
                    if declarations.is_empty() {
                        continue;
                    }
                    let into = look.entry(section).or_insert_with(|| Map::new().into());
                    for (property, value) in declarations {
                        if let Ok(value) = filled(value, read) {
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
        vars,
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
        assert!(styles.overlay(&mods, &settings, vec![]).is_none(), "off");
        settings.enabled.insert("m".into());
        let first = styles.overlay(&mods, &settings, vec!["@playing"]).unwrap();
        let again = styles.overlay(&mods, &settings, vec!["@playing"]).unwrap();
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
        let wide = styles.overlay(&mods, &settings, vec!["@playing"]).unwrap();
        assert!(wide.version > first.version);
        let bar = &wide.hosts["footer-player"];
        assert_eq!(bar.style.opacity.as_deref(), Some("0.5"), "the last wins");
        assert_eq!(bar.style.border_radius.as_deref(), Some("5px"));
        assert!(bar.before.is_some());
        assert!(wide.host("sidebar").is_none());
        let paused = styles.overlay(&mods, &settings, vec![]).unwrap();
        assert!(paused.hosts["footer-player"].before.is_none());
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
        ] {
            let json =
                format!(r#"{{"api": 1, "name": "x", "styles": [{{"part": "sidebar", {style}}}]}}"#);
            let error = found(&json).unwrap_err();
            assert!(error.contains(why), "{style}: {error}");
        }
    }
}
