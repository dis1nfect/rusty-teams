//! Reads the mods folder and applies the enabled mods to the theme, the sounds and the chat
//! background (ADR 0044). The enabled list is an app setting, the same for every account.

use std::path::PathBuf;

use app_base::mods::{self, Active, Mod, ModSound};
use gpui_kit::*;
use store::Store;

/// The mods the folder held at the last reload, and which of them are on.
#[derive(Default)]
pub struct LoadedMods {
    pub folder: Option<PathBuf>,
    pub mods: Vec<Mod>,
    pub enabled: Vec<String>,
}

impl Global for LoadedMods {}

/// Loads the mods at start, before the first window draws.
pub fn install(store: &Store, cx: &mut App) {
    reload(store, cx);
}

pub fn loaded(cx: &App) -> Option<&LoadedMods> {
    cx.try_global::<LoadedMods>()
}

fn enabled(store: &Store) -> Vec<String> {
    mods::parse_enabled(
        &store
            .meta(mods::ENABLED_KEY)
            .ok()
            .flatten()
            .unwrap_or_default(),
    )
}

/// Reads the folder again and applies what the enabled mods change.
pub fn reload(store: &Store, cx: &mut App) {
    let folder = mods::folder();
    let found = folder.as_deref().map(mods::scan).unwrap_or_default();
    let enabled = enabled(store);
    mods::set_active(Active::from_mods(&found, &enabled));
    for problem in found
        .iter()
        .filter(|found| enabled.contains(&found.id))
        .flat_map(|found| {
            found
                .problems
                .iter()
                .map(move |problem| (&found.id, problem))
        })
    {
        app_base::diagnostics::record(format!("mods: {}: {}", problem.0, problem.1));
    }
    cx.set_global(LoadedMods {
        folder,
        mods: found,
        enabled,
    });
    crate::theme::apply(cx);
    cx.refresh_windows();
}

/// Turns the mod `id` on or off and applies the change at once.
pub fn set_enabled(id: &str, on: bool, store: &Store, cx: &mut App) {
    let mut enabled = enabled(store);
    enabled.retain(|known| known != id);
    if on {
        enabled.push(id.to_owned());
    }
    if let Err(error) = store.set_meta(mods::ENABLED_KEY, &enabled.join("\n")) {
        app_base::diagnostics::record(format!("mods: enabled list not saved: {error}"));
    }
    reload(store, cx);
}

/// Opens the mods folder in the file manager, making it first when there is none yet.
pub fn open_folder(cx: &App) {
    let Some(folder) = loaded(cx).and_then(|loaded| loaded.folder.clone()) else {
        return;
    };
    if let Err(error) = std::fs::create_dir_all(&folder) {
        app_base::diagnostics::record(format!("mods: folder not made: {error}"));
        return;
    }
    app_base::downloads::reveal_in_file_manager(&folder);
}

/// Plays `path`, a mod's MP3, beside the call and the other sounds.
pub fn play_sound(sound: ModSound, cx: &App) {
    cx.background_executor()
        .spawn(async move {
            match std::fs::read(&sound.path) {
                Ok(bytes) => app_base::notify::platform::play_mp3_until_at(
                    bytes,
                    false,
                    Default::default(),
                    sound.volume,
                ),
                Err(error) => {
                    app_base::diagnostics::record(format!("mods: sound not read: {error}"))
                }
            }
        })
        .detach();
}
