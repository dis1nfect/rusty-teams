use gpui_kit::Context;

use crate::app_state::{AppEvent, AppState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Notifications,
    Appearance,
    Chats,
    Calls,
    Calendar,
    CalendarAccounts,
    Devices,
    Agents,
    Mcp,
    /// Local mods: themes, sounds and chat backgrounds from the mods folder (ADR 0044).
    Mods,
    Help,
    About,
}

impl AppState {
    pub fn open_settings(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        cx.emit(AppEvent::Settings(section));
    }
}
