//! Native mods: folders in the mods folder, put there by hand or installed
//! from a link ([`install`]), each a `mod.json` and the shaders it names (`docs/_reference/native-mods.md`).
//!
//! A mod is data. Its shaders draw where the app asks them to, from what the
//! app hands them, so a mod reaches no file, network or sign-in. A mod is off
//! until the user turns it on.

pub mod install;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

/// The `api` a manifest names: what this app offers mods.
const API: u32 = 1;
/// The largest `mod.json` or shader read.
const MAX_FILE: u64 = 256 * 1024;
const MAX_SETTINGS: usize = 64;
/// Holds the link a mod was installed from; one put there by hand has none.
const SOURCE_FILE: &str = ".source";
/// The longest a cover may take to change, in seconds.
const MAX_TRANSITION: f32 = 15.0;
/// The most the player bar's corners are rounded, or its gap to the window's
/// edges, in points.
const MAX_BAR_GAP: f32 = 64.0;
/// The most the page is blurred under the player bar, in points.
const MAX_BAR_BLUR: f32 = 100.0;
/// The furthest the line being sung moves in, in points.
const MAX_LYRICS_SHIFT: f32 = 64.0;
/// The most a line of lyrics is blurred, in percent of its letters' size.
const MAX_LYRICS_BLUR: f32 = 20.0;

/// What Settings saves of mods, by the mods' folder names.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModSettings {
    pub enabled: BTreeSet<String>,
    /// The values moved off their defaults.
    pub values: BTreeMap<String, BTreeMap<String, f32>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    api: u32,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    /// Who else the mod owes, shown with its author.
    #[serde(default)]
    pub credits: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub settings: Vec<ModSetting>,
    backdrop: Option<HookEntry>,
    cover: Option<HookEntry>,
    player_bar: Option<BarEntry>,
    lyrics: Option<LyricsEntry>,
}

/// A slider, handed to the mod's shaders as `u_<key>`.
#[derive(Clone, Debug, Deserialize)]
pub struct ModSetting {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

/// A number, or the key of the setting that holds it.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Amount {
    Fixed(f32),
    Setting(String),
}

impl Amount {
    /// Whether it stays from `min` to `max` wherever `settings` are put.
    fn within(&self, min: f32, max: f32, settings: &[ModSetting]) -> bool {
        let allowed = min..=max;
        match self {
            Self::Fixed(value) => allowed.contains(value),
            Self::Setting(key) => settings
                .iter()
                .any(|s| s.key == *key && allowed.contains(&s.min) && allowed.contains(&s.max)),
        }
    }
}

/// A part of the app the mod draws.
#[derive(Clone, Debug, Deserialize)]
struct HookEntry {
    shader: String,
    /// How long one song's cover takes to give way to the next, in seconds.
    transition: Option<Amount>,
    /// The backdrop's: lay the app's shading for the text over it. A mod that darkens its
    /// own backdrop turns this off.
    #[serde(default = "yes")]
    shade: bool,
    /// The backdrop's: draw it behind every page too.
    #[serde(default)]
    everywhere: bool,
}

/// The player bar as a dark glass card over the page.
#[derive(Clone, Debug, Deserialize)]
struct BarEntry {
    /// Its corners, and its gap to the window's edges, in points.
    #[serde(default = "none")]
    radius: Amount,
    #[serde(default = "none")]
    spacing: Amount,
    /// How dark it is, from 0 to 100.
    tint: Amount,
    /// How much what lies under it is blurred, in points.
    #[serde(default = "none")]
    blur: Amount,
}

/// The words of the now-playing view.
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
struct LyricsEntry {
    /// Percent of the app's own size.
    size: Amount,
    /// How strongly the line being sung glows, from 0 to 100.
    glow: Amount,
    /// How far the line being sung moves in from the edge, in points.
    shift: Amount,
    /// How blurred the lines furthest from it are, in percent of the letters' size.
    blur: Amount,
    /// How opaque, and how large beside it, the other lines are, in percent.
    unsung_opacity: Amount,
    unsung_size: Amount,
    /// Move to the next line one line after another, not all at once.
    cascade: bool,
}

impl Default for LyricsEntry {
    fn default() -> Self {
        use crate::ui::lyrics_follow::{LINE_OPACITY_INACTIVE, LINE_SCALE_INACTIVE};
        Self {
            size: Amount::Fixed(100.0),
            glow: none(),
            shift: none(),
            blur: none(),
            unsung_opacity: Amount::Fixed(LINE_OPACITY_INACTIVE * 100.0),
            unsung_size: Amount::Fixed(LINE_SCALE_INACTIVE * 100.0),
            cascade: false,
        }
    }
}

/// The look of the now-playing view's words, as the mod's settings stand.
/// All but `shift` are fractions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LyricsLook {
    pub size: f32,
    pub glow: f32,
    /// In points.
    pub shift: f32,
    pub blur: f32,
    pub unsung_opacity: f32,
    pub unsung_size: f32,
    pub cascade: bool,
}

fn none() -> Amount {
    Amount::Fixed(0.0)
}

/// The player bar's look, as the mod's settings stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarLook {
    pub radius: f32,
    pub spacing: f32,
    /// 0 to 1.
    pub tint: f32,
    pub blur: f32,
}

fn yes() -> bool {
    true
}

/// A shader as read; compiled when first drawn.
#[derive(Debug)]
pub struct Shader {
    /// Tells one reading of a shader from the next.
    pub serial: u64,
    pub source: String,
    /// Why the GPU driver refused it.
    pub error: OnceLock<String>,
}

/// What draws a part of the app.
#[derive(Debug)]
pub struct Hook {
    pub shader: Shader,
    transition: Option<Amount>,
    pub shade: bool,
    /// Draw it behind every page, not only the now-playing view.
    pub everywhere: bool,
    /// Every `u_` name of the mod's settings, in the manifest's order.
    pub uniforms: Vec<String>,
}

#[derive(Debug)]
pub struct Mod {
    pub manifest: Manifest,
    /// Behind the now-playing view.
    pub backdrop: Option<Arc<Hook>>,
    /// The now-playing cover, while it changes.
    pub cover: Option<Arc<Hook>>,
}

impl Hook {
    /// How long a change of cover takes, given the settings' `values`; `None`
    /// for the app's own length.
    pub fn seconds(&self, values: &[f32]) -> Option<f32> {
        match self.transition.as_ref()? {
            Amount::Fixed(seconds) => Some(*seconds),
            Amount::Setting(key) => self
                .uniforms
                .iter()
                .position(|name| name.strip_prefix("u_") == Some(key))
                .and_then(|at| values.get(at).copied()),
        }
    }
}

impl Mod {
    pub fn hooks(&self) -> impl Iterator<Item = &Arc<Hook>> {
        self.backdrop.iter().chain(&self.cover)
    }
}

/// A folder in the mods folder, and the mod in it or why it has none.
#[derive(Debug)]
pub struct Found {
    pub id: String,
    /// The link it was installed from, which can update or remove it.
    pub source: Option<String>,
    pub found: Result<Mod, String>,
}

/// The mods in `dir`, by folder name. A missing folder holds none.
pub fn scan(dir: &Path) -> Vec<Found> {
    let mut mods: Vec<Found> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry.path().is_dir() && !entry.file_name().to_string_lossy().starts_with('.')
        })
        .map(|entry| Found {
            id: entry.file_name().to_string_lossy().into_owned(),
            source: std::fs::read_to_string(entry.path().join(SOURCE_FILE)).ok(),
            found: load(&entry.path()),
        })
        .collect();
    mods.sort_by(|a, b| a.id.cmp(&b.id));
    mods
}

fn load(dir: &Path) -> Result<Mod, String> {
    let manifest: Manifest =
        serde_json::from_str(&read(dir, "mod.json")?).map_err(|e| format!("mod.json: {e}"))?;
    check(&manifest)?;
    let hook = |entry: &Option<HookEntry>| -> Result<Option<Arc<Hook>>, String> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let Some(entry) = entry else {
            return Ok(None);
        };
        Ok(Some(Arc::new(Hook {
            shader: Shader {
                serial: SERIAL.fetch_add(1, Ordering::Relaxed),
                source: read(dir, &entry.shader)?,
                error: OnceLock::new(),
            },
            transition: entry.transition.clone(),
            shade: entry.shade,
            everywhere: entry.everywhere,
            uniforms: manifest
                .settings
                .iter()
                .map(|setting| format!("u_{}", setting.key))
                .collect(),
        })))
    };
    let (backdrop, cover) = (hook(&manifest.backdrop)?, hook(&manifest.cover)?);
    Ok(Mod {
        manifest,
        backdrop,
        cover,
    })
}

/// Refuses a file name that could lead out of the mod's folder.
fn plain_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']) {
        return Err(format!("{name}: must be a file in the mod's folder"));
    }
    Ok(())
}

/// Reads `name` from the mod's own folder.
fn read(dir: &Path, name: &str) -> Result<String, String> {
    plain_name(name)?;
    let path = dir.join(name);
    let fail = |e: std::io::Error| format!("{name}: {e}");
    let kind = std::fs::symlink_metadata(&path).map_err(fail)?;
    if !kind.is_file() {
        return Err(format!("{name}: must be a file in the mod's folder"));
    }
    if kind.len() > MAX_FILE {
        return Err(format!("{name}: larger than {} KB", MAX_FILE / 1024));
    }
    std::fs::read_to_string(&path).map_err(fail)
}

fn check(manifest: &Manifest) -> Result<(), String> {
    if manifest.api != API {
        return Err(format!(
            "made for mod API {}, this Tidalfast has {API}",
            manifest.api
        ));
    }
    if manifest.name.trim().is_empty() {
        return Err("mod.json: name is empty".into());
    }
    if manifest.settings.len() > MAX_SETTINGS {
        return Err(format!("mod.json: more than {MAX_SETTINGS} settings"));
    }
    let mut keys = BTreeSet::new();
    for setting in &manifest.settings {
        let key = &setting.key;
        // A key goes into the shader as a name.
        let named = key.starts_with(|c: char| c.is_ascii_lowercase())
            && key.len() <= 32
            && key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && !key.contains("__");
        if !named || crate::ui::mod_shader::RESERVED.contains(&key.as_str()) || !keys.insert(key) {
            return Err(format!("mod.json: setting key {key:?} cannot be used"));
        }
        if !(setting.min.is_finite()
            && setting.max.is_finite()
            && setting.min < setting.max
            && (setting.min..=setting.max).contains(&setting.default))
        {
            return Err(format!("mod.json: setting {key:?} has no valid range"));
        }
    }
    let transitions = manifest
        .hooks()
        .filter_map(|hook| Some(("transition", hook.transition.as_ref()?, 0.0, MAX_TRANSITION)));
    let bar = manifest.player_bar.iter().flat_map(|bar| {
        [
            ("radius", &bar.radius, 0.0, MAX_BAR_GAP),
            ("spacing", &bar.spacing, 0.0, MAX_BAR_GAP),
            ("tint", &bar.tint, 0.0, 100.0),
            ("blur", &bar.blur, 0.0, MAX_BAR_BLUR),
        ]
    });
    let lyrics = manifest.lyrics.iter().flat_map(|lyrics| {
        [
            ("size", &lyrics.size, 50.0, 200.0),
            ("glow", &lyrics.glow, 0.0, 100.0),
            ("shift", &lyrics.shift, 0.0, MAX_LYRICS_SHIFT),
            ("blur", &lyrics.blur, 0.0, MAX_LYRICS_BLUR),
            ("unsung_opacity", &lyrics.unsung_opacity, 10.0, 100.0),
            ("unsung_size", &lyrics.unsung_size, 50.0, 100.0),
        ]
    });
    for (name, amount, min, max) in transitions.chain(bar).chain(lyrics) {
        if !amount.within(min, max, &manifest.settings) {
            return Err(format!(
                "mod.json: {name} must be {min} to {max}, or a setting that is"
            ));
        }
    }
    Ok(())
}

impl Manifest {
    /// The files it names, besides itself.
    fn files(&self) -> impl Iterator<Item = &str> {
        self.hooks().map(|entry| entry.shader.as_str())
    }

    fn hooks(&self) -> impl Iterator<Item = &HookEntry> {
        self.backdrop.iter().chain(&self.cover)
    }
}

impl ModSettings {
    /// Forgets mod `id`: its switch and its settings.
    pub fn forget(&mut self, id: &str) {
        self.enabled.remove(id);
        self.values.remove(id);
    }

    /// The value of `setting` in mod `id`, within its range.
    pub fn value(&self, id: &str, setting: &ModSetting) -> f32 {
        self.values
            .get(id)
            .and_then(|values| values.get(&setting.key))
            .copied()
            .filter(|value| value.is_finite())
            .unwrap_or(setting.default)
            .clamp(setting.min, setting.max)
    }

    /// Turns mod `id` on or off. One mod draws a part of the app, so turning
    /// one on turns off any other that draws a part it does.
    pub fn set_enabled(&mut self, mods: &[Found], id: &str, on: bool) {
        if !on {
            self.enabled.remove(id);
            return;
        }
        let draws = |entry: &Found| match &entry.found {
            Ok(found) => [
                found.backdrop.is_some(),
                found.cover.is_some(),
                found.manifest.player_bar.is_some(),
                found.manifest.lyrics.is_some(),
            ],
            Err(_) => [false; 4],
        };
        if let Some(parts) = mods.iter().find(|entry| entry.id == id).map(draws) {
            for other in mods {
                if parts.iter().zip(draws(other)).any(|(a, b)| *a && b) {
                    self.enabled.remove(&other.id);
                }
            }
        }
        self.enabled.insert(id.to_owned());
    }

    /// The backdrop the turned-on mod draws and its settings' values, or
    /// `None` where the app draws its own: no such mod, or a broken shader.
    pub fn backdrop(&self, mods: &[Found]) -> Option<(Arc<Hook>, Vec<f32>)> {
        self.hook(mods, |found| found.backdrop.as_ref())
    }

    /// [`Self::backdrop`], for the change of cover.
    pub fn cover(&self, mods: &[Found]) -> Option<(Arc<Hook>, Vec<f32>)> {
        self.hook(mods, |found| found.cover.as_ref())
    }

    /// The look the turned-on mod gives the player bar.
    pub fn bar(&self, mods: &[Found]) -> Option<BarLook> {
        self.look(mods, |manifest, value| {
            let bar = manifest.player_bar.as_ref()?;
            Some(BarLook {
                radius: value(&bar.radius),
                spacing: value(&bar.spacing),
                tint: value(&bar.tint) / 100.0,
                blur: value(&bar.blur),
            })
        })
    }

    /// The look the turned-on mod gives the now-playing view's words.
    pub fn lyrics(&self, mods: &[Found]) -> Option<LyricsLook> {
        self.look(mods, |manifest, value| {
            let lyrics = manifest.lyrics.as_ref()?;
            Some(LyricsLook {
                size: value(&lyrics.size) / 100.0,
                glow: value(&lyrics.glow) / 100.0,
                shift: value(&lyrics.shift),
                blur: value(&lyrics.blur) / 100.0,
                unsung_opacity: value(&lyrics.unsung_opacity) / 100.0,
                unsung_size: value(&lyrics.unsung_size) / 100.0,
                cascade: lyrics.cascade,
            })
        })
    }

    /// What `read` makes of the first turned-on mod that has it, given what
    /// each [`Amount`] stands at.
    fn look<T>(
        &self,
        mods: &[Found],
        read: impl Fn(&Manifest, &dyn Fn(&Amount) -> f32) -> Option<T>,
    ) -> Option<T> {
        mods.iter()
            .filter(|entry| self.enabled.contains(&entry.id))
            .find_map(|entry| {
                let manifest = &entry.found.as_ref().ok()?.manifest;
                read(manifest, &|amount| match amount {
                    Amount::Fixed(value) => *value,
                    Amount::Setting(key) => manifest
                        .settings
                        .iter()
                        .find(|setting| setting.key == *key)
                        .map_or(0.0, |setting| self.value(&entry.id, setting)),
                })
            })
    }

    fn hook(
        &self,
        mods: &[Found],
        pick: fn(&Mod) -> Option<&Arc<Hook>>,
    ) -> Option<(Arc<Hook>, Vec<f32>)> {
        mods.iter()
            .filter(|entry| self.enabled.contains(&entry.id))
            .find_map(|entry| {
                let found = entry.found.as_ref().ok()?;
                let hook = pick(found)?;
                hook.shader.error.get().is_none().then(|| {
                    let values = found
                        .manifest
                        .settings
                        .iter()
                        .map(|setting| self.value(&entry.id, setting))
                        .collect();
                    (Arc::clone(hook), values)
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_a_mod_on_turns_off_only_those_that_draw_the_same_part() {
        let root = crate::paths::unique_test_dir("mods-parts");
        for (id, parts) in [
            ("back", r#""backdrop": {"shader": "a.frag"}"#),
            ("cover", r#""cover": {"shader": "a.frag", "transition": 3}"#),
            (
                "both",
                r#""backdrop": {"shader": "a.frag"},
                "cover": {"shader": "a.frag", "transition": "long"},
                "settings": [{"key": "long", "label": "l", "min": 1, "max": 9, "default": 2}]"#,
            ),
        ] {
            write(&root, id, &format!(r#"{{"api": 1, "name": "x", {parts}}}"#));
        }
        let mods = scan(&root);
        let mut settings = ModSettings::default();
        settings.set_enabled(&mods, "back", true);
        settings.set_enabled(&mods, "cover", true);
        assert_eq!(settings.enabled.len(), 2, "each draws its own part");
        let seconds = |settings: &ModSettings| {
            let (hook, values) = settings.cover(&mods).unwrap();
            hook.seconds(&values)
        };
        assert_eq!(seconds(&settings), Some(3.0));
        settings.set_enabled(&mods, "both", true);
        assert_eq!(settings.enabled.iter().collect::<Vec<_>>(), ["both"]);
        assert_eq!(seconds(&settings), Some(2.0), "the setting's value");
        settings.set_enabled(&mods, "cover", true);
        assert_eq!(settings.enabled.iter().collect::<Vec<_>>(), ["cover"]);
        assert!(settings.backdrop(&mods).is_none());
    }

    #[test]
    fn a_mod_gives_the_player_bar_a_look_from_its_settings() {
        let root = crate::paths::unique_test_dir("mods-bar");
        let bar = |id: &str, bar: &str| {
            write(
                &root,
                id,
                &format!(
                    r#"{{"api": 1, "name": "x", "player_bar": {bar},
                    "settings": [{{"key": "gap", "label": "l", "min": 0, "max": 50, "default": 10}},
                    {{"key": "far", "label": "l", "min": 0, "max": 500, "default": 10}}]}}"#
                ),
            );
        };
        bar("a", r#"{"spacing": "gap", "tint": 50, "blur": 15}"#);
        bar("b", r#"{"tint": 0}"#);
        bar("far", r#"{"spacing": "far", "tint": 50}"#);
        bar("missing", r#"{"spacing": "nothing", "tint": 50}"#);
        let mods = scan(&root);
        for entry in &mods {
            assert_eq!(entry.found.is_ok(), entry.id.len() == 1, "{}", entry.id);
        }
        let mut settings = ModSettings::default();
        assert_eq!(settings.bar(&mods), None);
        settings.set_enabled(&mods, "b", true);
        settings.set_enabled(&mods, "a", true);
        assert_eq!(settings.enabled.len(), 1, "one mod draws the bar");
        settings.values = [("a".into(), [("gap".into(), 20.0)].into())].into();
        assert_eq!(
            settings.bar(&mods),
            Some(BarLook {
                radius: 0.0,
                spacing: 20.0,
                tint: 0.5,
                blur: 15.0
            })
        );
    }

    #[test]
    fn a_mod_gives_the_lyrics_a_look_and_the_rest_stays_the_apps_own() {
        let root = crate::paths::unique_test_dir("mods-lyrics");
        for (id, lyrics) in [
            ("a", r#"{"size": "big", "glow": 30, "cascade": true}"#),
            ("tiny", r#"{"size": 10}"#),
            ("smeared", r#"{"blur": 90}"#),
        ] {
            write(
                &root,
                id,
                &format!(
                    r#"{{"api": 1, "name": "x", "lyrics": {lyrics},
                    "settings": [{{"key": "big", "label": "l", "min": 50, "max": 200, "default": 150}}]}}"#
                ),
            );
        }
        let mods = scan(&root);
        for entry in &mods {
            assert_eq!(entry.found.is_ok(), entry.id == "a", "{}", entry.id);
        }
        let mut settings = ModSettings::default();
        assert_eq!(settings.lyrics(&mods), None);
        settings.set_enabled(&mods, "a", true);
        assert_eq!(settings.bar(&mods), None);
        assert_eq!(
            settings.lyrics(&mods),
            Some(LyricsLook {
                size: 1.5,
                glow: 0.3,
                shift: 0.0,
                blur: 0.0,
                unsung_opacity: 0.55,
                unsung_size: 0.9,
                cascade: true,
            })
        );
    }

    fn write(root: &Path, id: &str, manifest: &str) {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mod.json"), manifest).unwrap();
        std::fs::write(dir.join("a.frag"), "void main() {}").unwrap();
    }

    const GOOD: &str = r#"{"api": 1, "name": "Good", "backdrop": {"shader": "a.frag"},
        "settings": [{"key": "warp", "label": "Warp", "min": 0, "max": 2, "default": 1}]}"#;

    #[test]
    fn a_folder_with_a_manifest_is_a_mod_and_a_broken_one_says_why() {
        let root = crate::paths::unique_test_dir("mods-scan");
        assert!(scan(&root.join("missing")).is_empty());
        write(&root, "good", GOOD);
        let setting = |key: &str, range: &str| {
            format!(
                r#"{{"api": 1, "name": "x", "settings": [{{"key": "{key}", "label": "l", {range}}}]}}"#
            )
        };
        let fine = r#""min": 0, "max": 1, "default": 0"#;
        for (id, manifest, why) in [
            ("api", r#"{"api": 9, "name": "x"}"#.to_owned(), "mod API 9"),
            ("json", "{".to_owned(), "mod.json"),
            (
                "outside",
                r#"{"api": 1, "name": "x", "backdrop": {"shader": "../good/a.frag"}}"#.to_owned(),
                "in the mod's folder",
            ),
            ("inject", setting("a;}", fine), "cannot be used"),
            ("reserved", setting("time", fine), "cannot be used"),
            (
                "range",
                setting("a", r#""min": 1, "max": 0, "default": 0"#),
                "no valid range",
            ),
        ] {
            write(&root, id, &manifest);
            let mods = scan(&root);
            let entry = mods.iter().find(|entry| entry.id == id).unwrap();
            let error = entry.found.as_ref().unwrap_err();
            assert!(error.contains(why), "{id}: {error}");
        }
        assert!(
            scan(&root)
                .iter()
                .any(|m| m.id == "good" && m.found.is_ok())
        );
    }

    #[test]
    fn the_example_mods_load() {
        let mods = scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods"));
        assert!(!mods.is_empty());
        for entry in mods {
            entry.found.unwrap();
        }
    }

    #[test]
    fn one_mod_draws_the_backdrop_with_its_values_in_range() {
        let root = crate::paths::unique_test_dir("mods-backdrop");
        write(&root, "a", GOOD);
        write(&root, "b", GOOD);
        write(&root, "plain", r#"{"api": 1, "name": "Plain"}"#);
        let mods = scan(&root);
        let mut settings = ModSettings::default();
        assert!(settings.backdrop(&mods).is_none(), "off until turned on");
        for id in ["plain", "a", "b"] {
            settings.set_enabled(&mods, id, true);
        }
        assert_eq!(
            settings.enabled.iter().collect::<Vec<_>>(),
            ["b", "plain"],
            "b took the backdrop from a"
        );
        assert_eq!(settings.backdrop(&mods).unwrap().1, [1.0]);
        for (saved, used) in [(9.0, 2.0), (f32::NAN, 1.0)] {
            settings.values = [("b".into(), [("warp".into(), saved)].into())].into();
            assert_eq!(settings.backdrop(&mods).unwrap().1, [used]);
        }
        let broken = settings.backdrop(&mods).unwrap().0;
        broken.shader.error.set("no".into()).unwrap();
        assert!(settings.backdrop(&mods).is_none(), "the app draws its own");
    }
}
