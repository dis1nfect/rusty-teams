//! Mods: folders of data that change how Rusty Teams looks and sounds on this computer
//! (ADR 0044, docs/mods.md). A mod is a folder in the mods folder with a `mod.json`: a color
//! theme, notification sounds and a chat background. Mods hold no code, and nothing of them
//! leaves the device or reaches anyone else.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;

use serde::Deserialize;

pub const MODS_FOLDER: &str = "mods";
pub const MANIFEST_FILE: &str = "mod.json";
/// App setting: the ids of the enabled mods, one per line.
pub const ENABLED_KEY: &str = "mods.enabled";
const DEFAULT_BACKGROUND_OPACITY: f32 = 0.25;
const MAX_SOUND_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: Option<String>,
    version: Option<String>,
    author: Option<String>,
    description: Option<String>,
    theme: Option<ThemeManifest>,
    sounds: Option<SoundsManifest>,
    chat_background: Option<BackgroundManifest>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeManifest {
    /// The built-in scheme the colors start from; the active one when left out.
    base: Option<String>,
    #[serde(default)]
    dark: BTreeMap<String, String>,
    #[serde(default)]
    light: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SoundsManifest {
    notification: Option<String>,
    urgent: Option<String>,
    ringtone: Option<String>,
    ringback: Option<String>,
    reconnecting: Option<String>,
    meeting_joined: Option<String>,
    call_ended: Option<String>,
    meeting_left: Option<String>,
    meeting_reminder: Option<String>,
}

/// The sounds of calls and meetings a mod can replace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CallSound {
    /// An incoming call; the short beep for a second call stays.
    Ringtone,
    /// The other side is ringing.
    Ringback,
    Reconnecting,
    MeetingJoined,
    CallEnded,
    MeetingLeft,
    MeetingReminder,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackgroundManifest {
    image: String,
    opacity: Option<f32>,
}

/// The colors a mod theme sets, per shade, as 0xRRGGBB.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModTheme {
    pub base: Option<String>,
    pub dark: Vec<(String, u32)>,
    pub light: Vec<(String, u32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatBackground {
    pub image: PathBuf,
    /// 0 to 1: how much of the picture shows through the chat's own background.
    pub opacity: f32,
}

/// One mod as the mods folder holds it. `problems` lists what could not be used; the rest of
/// the mod still works.
#[derive(Debug, Clone, PartialEq)]
pub struct Mod {
    /// The folder name: stable, and what the enabled list stores.
    pub id: String,
    pub folder: PathBuf,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub theme: Option<ModTheme>,
    pub notification_sound: Option<PathBuf>,
    pub urgent_sound: Option<PathBuf>,
    pub call_sounds: BTreeMap<CallSound, PathBuf>,
    pub chat_background: Option<ChatBackground>,
    pub problems: Vec<String>,
}

impl Mod {
    /// Whether the mod changes anything at all.
    pub fn changes_something(&self) -> bool {
        self.theme.is_some()
            || self.notification_sound.is_some()
            || self.urgent_sound.is_some()
            || !self.call_sounds.is_empty()
            || self.chat_background.is_some()
    }
}

/// The mods folder of this app: beside the caches of the account the process was started for.
pub fn folder() -> Option<PathBuf> {
    store::account::process()
        .data_local_dir()
        .map(|folder| folder.join(MODS_FOLDER))
}

/// Every mod in `folder`, sorted by id. A missing folder holds none.
pub fn scan(folder: &Path) -> Vec<Mod> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut mods: Vec<Mod> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let id = entry.file_name().to_str()?.to_owned();
            (!id.starts_with('.')).then(|| read_mod(&id, &entry.path()))
        })
        .collect();
    mods.sort_by(|left, right| left.id.cmp(&right.id));
    mods
}

fn read_mod(id: &str, folder: &Path) -> Mod {
    let mut found = Mod {
        id: id.to_owned(),
        folder: folder.to_path_buf(),
        name: id.to_owned(),
        version: None,
        author: None,
        description: None,
        theme: None,
        notification_sound: None,
        urgent_sound: None,
        call_sounds: BTreeMap::new(),
        chat_background: None,
        problems: Vec::new(),
    };
    let manifest = match std::fs::read(folder.join(MANIFEST_FILE)) {
        Ok(bytes) => match serde_json::from_slice::<Manifest>(&bytes) {
            Ok(manifest) => manifest,
            Err(error) => {
                found.problems.push(format!("{MANIFEST_FILE}: {error}"));
                return found;
            }
        },
        Err(_) => {
            found.problems.push(format!("no {MANIFEST_FILE}"));
            return found;
        }
    };
    if let Some(name) = manifest.name.filter(|name| !name.trim().is_empty()) {
        found.name = name.trim().to_owned();
    }
    found.version = manifest.version;
    found.author = manifest.author;
    found.description = manifest.description;
    if let Some(theme) = manifest.theme {
        found.theme = Some(ModTheme {
            base: theme.base,
            dark: colors(&theme.dark, "dark", &mut found.problems),
            light: colors(&theme.light, "light", &mut found.problems),
        });
    }
    if let Some(sounds) = manifest.sounds {
        found.notification_sound = sounds
            .notification
            .and_then(|file| sound(folder, &file, &mut found.problems));
        found.urgent_sound = sounds
            .urgent
            .and_then(|file| sound(folder, &file, &mut found.problems));
        for (kind, file) in [
            (CallSound::Ringtone, sounds.ringtone),
            (CallSound::Ringback, sounds.ringback),
            (CallSound::Reconnecting, sounds.reconnecting),
            (CallSound::MeetingJoined, sounds.meeting_joined),
            (CallSound::CallEnded, sounds.call_ended),
            (CallSound::MeetingLeft, sounds.meeting_left),
            (CallSound::MeetingReminder, sounds.meeting_reminder),
        ] {
            if let Some(path) = file.and_then(|file| sound(folder, &file, &mut found.problems)) {
                found.call_sounds.insert(kind, path);
            }
        }
    }
    if let Some(background) = manifest.chat_background {
        match inside(folder, &background.image) {
            Some(image) if image.is_file() => {
                found.chat_background = Some(ChatBackground {
                    image,
                    opacity: background
                        .opacity
                        .unwrap_or(DEFAULT_BACKGROUND_OPACITY)
                        .clamp(0., 1.),
                })
            }
            _ => found
                .problems
                .push(format!("chat background {}: not found", background.image)),
        }
    }
    found
}

fn colors(
    entries: &BTreeMap<String, String>,
    shade: &str,
    problems: &mut Vec<String>,
) -> Vec<(String, u32)> {
    entries
        .iter()
        .filter_map(|(name, value)| match parse_color(value) {
            Some(color) => Some((name.clone(), color)),
            None => {
                problems.push(format!("theme.{shade}.{name}: {value} is no #rrggbb color"));
                None
            }
        })
        .collect()
}

/// `#rrggbb` (or `rrggbb`) to 0xRRGGBB.
pub fn parse_color(value: &str) -> Option<u32> {
    let hex = value.trim().strip_prefix('#').unwrap_or(value.trim());
    (hex.len() == 6 && hex.chars().all(|digit| digit.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

fn sound(folder: &Path, file: &str, problems: &mut Vec<String>) -> Option<PathBuf> {
    let path = inside(folder, file).filter(|path| path.is_file());
    let Some(path) = path else {
        problems.push(format!("sound {file}: not found"));
        return None;
    };
    let mp3 = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp3"));
    let small = path
        .metadata()
        .is_ok_and(|metadata| metadata.len() <= MAX_SOUND_BYTES);
    if !mp3 || !small {
        problems.push(format!("sound {file}: an MP3 file of at most 5 MB"));
        return None;
    }
    Some(path)
}

/// `relative` inside `folder`: a mod only reads its own files.
fn inside(folder: &Path, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    let plain = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    plain.then(|| folder.join(relative))
}

/// What the enabled mods change. For each part the first enabled mod in folder order that has
/// it wins.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Active {
    pub theme: Option<ModTheme>,
    pub notification_sound: Option<PathBuf>,
    pub urgent_sound: Option<PathBuf>,
    pub call_sounds: BTreeMap<CallSound, PathBuf>,
    pub chat_background: Option<ChatBackground>,
}

impl Active {
    pub fn from_mods<'a>(mods: impl IntoIterator<Item = &'a Mod>, enabled: &[String]) -> Active {
        let mut active = Active::default();
        for found in mods.into_iter().filter(|found| enabled.contains(&found.id)) {
            if active.theme.is_none() {
                active.theme = found.theme.clone();
            }
            if active.notification_sound.is_none() {
                active.notification_sound = found.notification_sound.clone();
            }
            if active.urgent_sound.is_none() {
                active.urgent_sound = found.urgent_sound.clone();
            }
            for (kind, path) in &found.call_sounds {
                active
                    .call_sounds
                    .entry(*kind)
                    .or_insert_with(|| path.clone());
            }
            if active.chat_background.is_none() {
                active.chat_background = found.chat_background.clone();
            }
        }
        active
    }
}

static ACTIVE: RwLock<Option<Active>> = RwLock::new(None);

/// Applies `active`: sounds and the chat background are read from here, the theme is built
/// into palettes the theme serves while the mod is on.
pub fn set_active(active: Active) {
    let palettes = active.theme.as_ref().map(theme_palettes);
    crate::theme::set_mod_palettes(palettes);
    *ACTIVE.write().unwrap_or_else(|poison| poison.into_inner()) = Some(active);
}

pub fn active() -> Active {
    ACTIVE
        .read()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone()
        .unwrap_or_default()
}

/// The dark and light palettes of `theme`: its base scheme with the colors it sets.
pub fn theme_palettes(theme: &ModTheme) -> (crate::theme::Palette, crate::theme::Palette) {
    let base = theme
        .base
        .as_deref()
        .and_then(crate::theme::scheme_by_id)
        .unwrap_or_else(crate::theme::scheme);
    let mut dark = base.dark.clone();
    let mut light = base.light.clone();
    for (name, color) in &theme.dark {
        dark.set_color(name, *color);
    }
    for (name, color) in &theme.light {
        light.set_color(name, *color);
    }
    (dark, light)
}

/// The enabled ids as the app setting stores them.
pub fn parse_enabled(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Active, MANIFEST_FILE, inside, parse_color, parse_enabled, scan, theme_palettes};

    fn write(folder: &std::path::Path, file: &str, bytes: &[u8]) {
        let path = folder.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_mod_folder_reads_its_theme_sounds_and_background() {
        let root = tempfile::tempdir().unwrap();
        let ocean = root.path().join("ocean");
        write(
            &ocean,
            MANIFEST_FILE,
            br##"{
                "name": "Ocean",
                "version": "1.0",
                "theme": { "dark": { "accent": "#1e90ff", "nope": "#000000", "red": "blue" } },
                "sounds": { "notification": "ping.mp3", "urgent": "../escape.mp3" },
                "chat_background": { "image": "waves.png", "opacity": 2.0 }
            }"##,
        );
        write(&ocean, "ping.mp3", b"ID3");
        write(&ocean, "waves.png", b"png");
        write(&root.path().join("broken"), MANIFEST_FILE, b"{ not json");
        std::fs::create_dir_all(root.path().join(".hidden")).unwrap();

        let mods = scan(root.path());
        assert_eq!(
            mods.iter()
                .map(|found| found.id.as_str())
                .collect::<Vec<_>>(),
            ["broken", "ocean"]
        );
        let broken = &mods[0];
        assert!(!broken.changes_something() && !broken.problems.is_empty());
        let ocean = &mods[1];
        assert_eq!(ocean.name, "Ocean");
        let theme = ocean.theme.as_ref().unwrap();
        assert!(theme.dark.contains(&("accent".to_owned(), 0x1e90ff)));
        assert_eq!(
            ocean.notification_sound,
            Some(root.path().join("ocean/ping.mp3"))
        );
        // A path out of the mod's folder is refused, and named as a problem.
        assert_eq!(ocean.urgent_sound, None);
        assert!(
            ocean
                .problems
                .iter()
                .any(|problem| problem.contains("escape"))
        );
        assert!(ocean.problems.iter().any(|problem| problem.contains("red")));
        assert_eq!(ocean.chat_background.as_ref().unwrap().opacity, 1.0);

        // The unknown color name is ignored when the palette is built.
        let (dark, light) = theme_palettes(theme);
        assert_eq!(dark.accent, 0x1e90ff);
        assert_ne!(light.accent, 0x1e90ff);
    }

    #[test]
    fn the_first_enabled_mod_wins_each_part() {
        let root = tempfile::tempdir().unwrap();
        for (id, color) in [("a-first", "#111111"), ("b-second", "#222222")] {
            let folder = root.path().join(id);
            write(
                &folder,
                MANIFEST_FILE,
                format!(r#"{{ "theme": {{ "dark": {{ "accent": "{color}" }} }}, "sounds": {{ "notification": "n.mp3" }} }}"#)
                    .as_bytes(),
            );
            write(&folder, "n.mp3", b"ID3");
        }
        let mods = scan(root.path());
        let only_second = Active::from_mods(&mods, &["b-second".to_owned()]);
        assert_eq!(only_second.theme.unwrap().dark[0].1, 0x222222);
        let both = Active::from_mods(&mods, &parse_enabled("b-second\n a-first \n\n"));
        assert_eq!(both.theme.unwrap().dark[0].1, 0x111111);
        assert!(both.notification_sound.unwrap().ends_with("a-first/n.mp3"));
        assert_eq!(Active::from_mods(&mods, &[]), Active::default());
    }

    #[test]
    fn the_example_mod_loads_without_problems() {
        let examples =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/mods-example");
        let mods = scan(&examples);
        assert_eq!(mods.len(), 1);
        assert_eq!(mods[0].problems, Vec::<String>::new());
        let theme = mods[0].theme.as_ref().expect("a theme");
        // Every color name the example uses is one the palette has.
        let mut palette = crate::theme::palettes().next().unwrap().1.clone();
        for (name, color) in theme.dark.iter().chain(&theme.light) {
            assert!(palette.set_color(name, *color), "{name}");
        }
    }

    #[test]
    fn call_sounds_are_read_and_the_first_mod_wins_each() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("a");
        write(
            &first,
            MANIFEST_FILE,
            br#"{ "sounds": { "ringtone": "r.mp3", "call_ended": "missing.mp3" } }"#,
        );
        write(&first, "r.mp3", b"ID3");
        let second = root.path().join("b");
        write(
            &second,
            MANIFEST_FILE,
            br#"{ "sounds": { "ringtone": "r.mp3", "ringback": "b.mp3" } }"#,
        );
        write(&second, "r.mp3", b"ID3");
        write(&second, "b.mp3", b"ID3");
        let mods = scan(root.path());
        assert!(mods[0].changes_something());
        assert!(
            mods[0]
                .problems
                .iter()
                .any(|problem| problem.contains("missing"))
        );
        let active = Active::from_mods(&mods, &parse_enabled("a\nb"));
        assert!(active.call_sounds[&super::CallSound::Ringtone].ends_with("a/r.mp3"));
        assert!(active.call_sounds[&super::CallSound::Ringback].ends_with("b/b.mp3"));
        assert!(
            !active
                .call_sounds
                .contains_key(&super::CallSound::CallEnded)
        );
    }

    #[test]
    fn colors_and_paths_are_checked() {
        assert_eq!(parse_color("#A1b2C3"), Some(0xa1b2c3));
        assert_eq!(parse_color("a1b2c3"), Some(0xa1b2c3));
        assert_eq!(parse_color("#abc"), None);
        assert_eq!(parse_color("#gggggg"), None);
        let root = std::path::Path::new("mods/ocean");
        assert!(inside(root, "sounds/ping.mp3").is_some());
        assert!(inside(root, "../other/ping.mp3").is_none());
        assert!(inside(root, "/etc/passwd").is_none());
    }
}
