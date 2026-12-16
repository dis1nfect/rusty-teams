//! "Activity in other accounts and orgs", the panel the button at the bottom of the Teams rail
//! opens (ADR 0043): the chats and channels of every account and org the window does not show,
//! newest first, filtered by Unread, Channels and Chats. A row opens its chat in that account or
//! org.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use store::Sidebar;

use super::widgets::icon;
use crate::app_state::AppState;
use crate::i18n::tr;
use crate::theme;

/// Rows the panel lists at most.
pub const MAX_ENTRIES: usize = 50;
pub const PANEL_WIDTH: f32 = 380.;
const PANEL_HEIGHT: f32 = 480.;
pub(crate) const PANEL_TAG: &str = "shell/islands/rail/other-activity";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Chat,
    Channel,
}

/// The chips of the panel. Unread is on when the panel opens, as in Teams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filter {
    pub unread_only: bool,
    pub kind: Option<Kind>,
}

impl Default for Filter {
    fn default() -> Filter {
        Filter {
            unread_only: true,
            kind: None,
        }
    }
}

impl Filter {
    /// Chats and Channels exclude each other; picking the one that is on turns it off.
    fn toggle_kind(&mut self, kind: Kind) {
        self.kind = (self.kind != Some(kind)).then_some(kind);
    }
}

/// One row. `owner` is the state that opens it: the loaded org itself, or for an org nobody
/// opened yet its account's home org together with `org`.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry<S> {
    pub owner: S,
    pub org: Option<app_base::orgs::Org>,
    /// The org or account the row belongs to.
    pub place: String,
    pub title: String,
    pub preview: String,
    pub at: Option<DateTime<Utc>>,
    pub unread: bool,
    pub kind: Kind,
    pub conversation_id: String,
}

/// The chats and the visible channels of one loaded org.
pub fn entries_of<S: Clone>(owner: &S, place: &str, sidebar: &Sidebar) -> Vec<Entry<S>> {
    let chats = sidebar.chats.iter().map(|chat| Entry {
        owner: owner.clone(),
        org: None,
        place: place.to_owned(),
        title: chat.display_title(),
        preview: chat.last_message_preview.clone().unwrap_or_default(),
        at: chat.last_message_at,
        unread: chat.unread,
        kind: Kind::Chat,
        conversation_id: chat.id.clone(),
    });
    let channels = sidebar
        .teams
        .iter()
        .filter(|team| !team.hidden)
        .flat_map(|team| {
            team.channels
                .iter()
                .filter(|channel| !team.hidden_channel_ids.contains(&channel.id))
                .map(|channel| Entry {
                    owner: owner.clone(),
                    org: None,
                    place: place.to_owned(),
                    title: format!("{} › {}", team.team.name, channel.name),
                    preview: String::new(),
                    at: channel.last_message_at,
                    unread: channel.unread,
                    kind: Kind::Channel,
                    conversation_id: channel.id.clone(),
                })
        });
    chats.chain(channels).collect()
}

/// The chats with new messages of an org nobody opened yet: only their ids are known.
pub fn watched_entries<S: Clone>(
    home: &S,
    org: &app_base::orgs::Org,
    chats: &HashSet<String>,
    title: &str,
) -> Vec<Entry<S>> {
    let mut ids: Vec<&String> = chats.iter().collect();
    ids.sort();
    ids.into_iter()
        .map(|id| Entry {
            owner: home.clone(),
            org: Some(org.clone()),
            place: org.name.clone(),
            title: title.to_owned(),
            preview: String::new(),
            at: None,
            unread: true,
            kind: Kind::Chat,
            conversation_id: id.clone(),
        })
        .collect()
}

/// The rows `filter` keeps, newest first, at most [`MAX_ENTRIES`].
pub fn filtered<S>(mut entries: Vec<Entry<S>>, filter: Filter) -> Vec<Entry<S>> {
    entries.retain(|entry| {
        (!filter.unread_only || entry.unread) && filter.kind.is_none_or(|kind| entry.kind == kind)
    });
    // Newest first; the unknown times of watched orgs' chats last.
    entries.sort_by(|left, right| right.at.cmp(&left.at));
    entries.truncate(MAX_ENTRIES);
    entries
}

pub enum OtherActivityEvent {
    /// A row was opened: the popover closes.
    Opened,
}

pub struct OtherActivityPanel {
    filter: Filter,
    _observation: Option<Subscription>,
}

impl EventEmitter<OtherActivityEvent> for OtherActivityPanel {}

impl OtherActivityPanel {
    pub fn new(cx: &mut Context<Self>) -> OtherActivityPanel {
        let observation = crate::loaded_accounts::handle(cx)
            .map(|accounts| cx.observe(&accounts, |_, _, cx| cx.notify()));
        OtherActivityPanel {
            filter: Filter::default(),
            _observation: observation,
        }
    }

    fn open(&mut self, entry: &Entry<Entity<AppState>>, cx: &mut Context<Self>) {
        let conversation_id = entry.conversation_id.clone();
        entry.owner.update(cx, |state, cx| match &entry.org {
            Some(org) => state.switch_org(org, Some(&conversation_id), cx),
            None => state.request_focus(Some(&conversation_id), cx),
        });
        cx.emit(OtherActivityEvent::Opened);
    }

    fn chip(
        &self,
        id: &'static str,
        label: String,
        selected: bool,
        on_click: impl Fn(&mut Filter) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px(px(10.))
            .h(px(26.))
            .flex()
            .items_center()
            .rounded_full()
            .border(px(if selected { 2. } else { 1. }))
            .border_color(if selected {
                theme::text()
            } else {
                theme::border()
            })
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::text())
            .cursor_pointer()
            .hover(|chip| chip.bg(theme::row_hover()))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                on_click(&mut this.filter);
                cx.notify();
            }))
    }

    fn row(
        &self,
        index: usize,
        entry: Entry<Entity<AppState>>,
        today: chrono::NaiveDate,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let time = entry
            .at
            .map(|at| crate::format::list_time_label(at, today, app_base::format::Zone::Local));
        let weight = if entry.unread {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        let line = |text: String, color: Hsla| {
            div()
                .w_full()
                .truncate()
                .text_size(px(12.))
                .text_color(color)
                .child(text)
        };
        h_flex()
            .id(("other-activity-row", index))
            .w_full()
            .px(px(16.))
            .py(px(8.))
            .gap(px(10.))
            .items_center()
            .cursor_pointer()
            .hover(|row| row.bg(theme::row_hover()))
            .child(
                div()
                    .flex_none()
                    .size(px(8.))
                    .rounded_full()
                    .when(entry.unread, |dot| dot.bg(theme::accent())),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(line(entry.place.clone(), theme::text_muted()))
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(weight)
                            .text_color(theme::text())
                            .child(entry.title.clone()),
                    )
                    .when(!entry.preview.is_empty(), |text| {
                        text.child(line(entry.preview.clone(), theme::text_soft()))
                    }),
            )
            .children(time.map(|time| {
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(time)
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.open(&entry, cx)))
    }
}

impl Render for OtherActivityPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = crate::loaded_accounts::handle(cx)
            .map(|accounts| filtered(accounts.read(cx).other_activity(cx), self.filter))
            .unwrap_or_default();
        let today = chrono::Local::now().date_naive();
        let filter = self.filter;
        let chips = h_flex()
            .px(px(16.))
            .py(px(12.))
            .gap(px(8.))
            .child(self.chip(
                "other-activity-unread",
                tr("other_activity.unread"),
                filter.unread_only,
                |filter| filter.unread_only = !filter.unread_only,
                cx,
            ))
            .child(self.chip(
                "other-activity-channels",
                tr("other_activity.channels"),
                filter.kind == Some(Kind::Channel),
                |filter| filter.toggle_kind(Kind::Channel),
                cx,
            ))
            .child(self.chip(
                "other-activity-chats",
                tr("other_activity.chats"),
                filter.kind == Some(Kind::Chat),
                |filter| filter.toggle_kind(Kind::Chat),
                cx,
            ));
        let body = if entries.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(16.))
                .child(icon(IconName::Search, 48., theme::text_muted()))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme::text())
                        .child(tr("other_activity.empty")),
                )
                .into_any_element()
        } else {
            let rows: Vec<AnyElement> = entries
                .into_iter()
                .enumerate()
                .map(|(index, entry)| self.row(index, entry, today, cx).into_any_element())
                .collect();
            v_flex()
                .id("other-activity-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pb(px(8.))
                .children(rows)
                .into_any_element()
        };
        v_flex()
            .debug_selector(|| PANEL_TAG.into())
            .w(px(PANEL_WIDTH))
            .h(px(PANEL_HEIGHT))
            .child(
                div()
                    .px(px(16.))
                    .py(px(14.))
                    .text_size(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::text())
                    .child(tr("other_activity.title")),
            )
            .child(div().h(px(1.)).w_full().bg(theme::border()))
            .child(chips)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use chrono::{TimeZone, Utc};
    use store::{ChannelRecord, ChatRecord, Sidebar, SidebarTeam, TeamRecord};

    use super::{Filter, Kind, MAX_ENTRIES, entries_of, filtered, watched_entries};

    fn sidebar() -> Sidebar {
        let at = |minute| Some(Utc.with_ymd_and_hms(2026, 12, 16, 9, minute, 0).unwrap());
        let chat = |id: &str, unread, minute| ChatRecord {
            id: id.into(),
            kind: "group".into(),
            title: id.into(),
            last_message_at: at(minute),
            unread,
            ..Default::default()
        };
        Sidebar {
            chats: vec![chat("read", false, 30), chat("new", true, 10)],
            teams: vec![SidebarTeam {
                team: TeamRecord {
                    id: "team".into(),
                    name: "Design".into(),
                },
                channels: vec![
                    ChannelRecord {
                        id: "general".into(),
                        team_id: "team".into(),
                        name: "General".into(),
                        membership_type: None,
                        last_message_at: at(20),
                        unread: true,
                    },
                    ChannelRecord {
                        id: "hidden".into(),
                        team_id: "team".into(),
                        name: "Hidden".into(),
                        membership_type: None,
                        last_message_at: at(50),
                        unread: true,
                    },
                ],
                hidden: false,
                rights: Default::default(),
                hidden_channel_ids: vec!["hidden".into()],
                notifications: Default::default(),
                mentions: Default::default(),
            }],
        }
    }

    fn ids<S>(entries: &[super::Entry<S>]) -> Vec<&str> {
        entries
            .iter()
            .map(|entry| entry.conversation_id.as_str())
            .collect()
    }

    #[test]
    fn unread_is_on_at_first_and_rows_come_newest_first() {
        let entries = entries_of(&1, "Fabrikam", &sidebar());
        assert_eq!(
            ids(&filtered(entries.clone(), Filter::default())),
            ["general", "new"]
        );
        let all = Filter {
            unread_only: false,
            kind: None,
        };
        assert_eq!(
            ids(&filtered(entries.clone(), all)),
            ["read", "general", "new"]
        );
        assert!(entries.iter().all(|entry| entry.place == "Fabrikam"));
        assert_eq!(entries[2].title, "Design › General");
    }

    #[test]
    fn chats_and_channels_exclude_each_other() {
        let entries = entries_of(&1, "Fabrikam", &sidebar());
        let mut filter = Filter::default();
        filter.toggle_kind(Kind::Channel);
        assert_eq!(ids(&filtered(entries.clone(), filter)), ["general"]);
        filter.toggle_kind(Kind::Chat);
        assert_eq!(ids(&filtered(entries.clone(), filter)), ["new"]);
        filter.toggle_kind(Kind::Chat);
        assert_eq!(filter.kind, None);
    }

    #[test]
    fn a_watched_org_lists_its_new_chats_after_the_dated_rows() {
        let org = app_base::orgs::Org {
            id: "guest".into(),
            name: "Northwind".into(),
            guest: true,
        };
        let chats: HashSet<String> = ["b".to_owned(), "a".to_owned()].into();
        let mut entries = watched_entries(&2, &org, &chats, "New messages");
        assert_eq!(ids(&entries), ["a", "b"]);
        assert!(
            entries
                .iter()
                .all(|entry| entry.org.as_ref() == Some(&org) && entry.unread)
        );
        entries.extend(entries_of(&1, "Fabrikam", &sidebar()));
        let rows = filtered(entries, Filter::default());
        assert_eq!(ids(&rows), ["general", "new", "a", "b"]);
    }

    #[test]
    fn the_list_is_capped() {
        let many = (0..MAX_ENTRIES + 5)
            .map(|index| super::Entry {
                owner: 1,
                org: None,
                place: String::new(),
                title: String::new(),
                preview: String::new(),
                at: None,
                unread: true,
                kind: Kind::Chat,
                conversation_id: index.to_string(),
            })
            .collect();
        assert_eq!(filtered(many, Filter::default()).len(), MAX_ENTRIES);
    }
}
