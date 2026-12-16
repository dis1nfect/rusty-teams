//! Settings > Mods: the mods in the mods folder, each with its switch, and the way to the folder
//! (ADR 0044). Mods change only what this computer shows and plays.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use super::rows::{caption, row, text_button, toggle_row};
use crate::app_state::AppState;
use crate::i18n::tr;
use crate::theme;

pub(crate) const MODS_TAG: &str = "settings/mods";

/// What a mod changes, for the line under its name.
fn parts(found: &app_base::mods::Mod) -> String {
    let mut parts = Vec::new();
    if found.theme.is_some() || found.glass.is_some() {
        parts.push(tr("settings.mods.theme"));
    }
    if found.notification_sound.is_some()
        || found.urgent_sound.is_some()
        || !found.call_sounds.is_empty()
    {
        parts.push(tr("settings.mods.sounds"));
    }
    if found.chat_background.is_some() {
        parts.push(tr("settings.mods.chat_background"));
    }
    if parts.is_empty() {
        tr("settings.mods.no_changes")
    } else {
        parts.join(" · ")
    }
}

fn detail(found: &app_base::mods::Mod) -> String {
    let mut lines = Vec::new();
    if let Some(description) = found
        .description
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        lines.push(description.trim().to_owned());
    }
    let by = found
        .author
        .as_deref()
        .map(|author| format!(" · {author}"))
        .unwrap_or_default();
    lines.push(format!("{}{by}", parts(found)));
    lines.extend(found.problems.iter().cloned());
    lines.join("\n")
}

pub fn render(app: &Entity<AppState>, cx: &App) -> Div {
    let store = app.read(cx).store.clone();
    let (mods, enabled) = crate::mods::loaded(cx)
        .map(|loaded| (loaded.mods.clone(), loaded.enabled.clone()))
        .unwrap_or_default();
    let reload_store = store.clone();
    let buttons = row()
        .child(
            text_button("settings-mods-open-folder", tr("settings.mods.open_folder"))
                .on_click(|_, _, cx| crate::mods::open_folder(cx)),
        )
        .child(
            text_button("settings-mods-reload", tr("settings.mods.reload"))
                .on_click(move |_, _, cx| crate::mods::reload(&reload_store, cx)),
        );
    let list: Vec<AnyElement> = if mods.is_empty() {
        vec![
            row()
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme::text_muted())
                        .child(tr("settings.mods.empty")),
                )
                .into_any_element(),
        ]
    } else {
        mods.into_iter()
            .map(|found| {
                let on = enabled.contains(&found.id);
                let title = match &found.version {
                    Some(version) => format!("{} {version}", found.name),
                    None => found.name.clone(),
                };
                let color = if found.problems.is_empty() {
                    theme::text_muted()
                } else {
                    theme::amber()
                };
                let (id, store) = (found.id.clone(), store.clone());
                toggle_row(
                    SharedString::from(format!("settings-mod-{}", found.id)),
                    title,
                    detail(&found),
                    color,
                    on,
                )
                .on_click(move |_, _, cx| crate::mods::set_enabled(&id, !on, &store, cx))
                .into_any_element()
            })
            .collect()
    };
    v_flex()
        .debug_selector(|| MODS_TAG.into())
        .w_full()
        .child(
            h_flex().w_full().child(
                div()
                    .px(px(super::rows::ROW_INSET))
                    .pb(px(6.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(theme::text_muted())
                    .child(tr("settings.mods.intro")),
            ),
        )
        .child(buttons)
        .child(caption(tr("settings.mods.installed")))
        .children(list)
}
