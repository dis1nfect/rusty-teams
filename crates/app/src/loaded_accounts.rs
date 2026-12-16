//! Several Microsoft accounts in one window, as in new Teams (ADR 0043).
//!
//! The account the process was started for is always loaded first. Every other account the user
//! added is a named account slot (ADR 0030) with its own session, cache and sign-in browser,
//! opened in this process. Each account keeps its orgs in its own [`LoadedOrgs`]; the window
//! shows one account's shown org, and the others keep syncing behind it, so their toasts, rings
//! and unread counts still come in. Switching shows the other account's views in place.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app_base::accounts::Accounts;
use app_base::presence_link;
use app_base::single_instance;
use app_base::user_activity::UserInput;
use gpui_kit::*;
use store::Store;
use store::account::Account;

use crate::account_session::AccountSession;
use crate::app_state::AppState;
use crate::loaded_orgs::{self, LoadedOrgs, LoadedOrgsEvent};
use crate::views::shell::OpenTarget;

/// What the process needs to stop for every account when it quits: the presence endpoints to
/// unregister and, on Linux and macOS, the sign-in browsers.
#[derive(Clone, Default)]
pub struct ExitHooks(Arc<Mutex<ExitList>>);

#[derive(Default)]
struct ExitList {
    presence: Vec<presence_link::Unregister>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    browsers: Vec<crate::linux_browser::BrowserHost>,
}

impl ExitHooks {
    fn add(&self, session: &AccountSession) {
        let mut list = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        list.presence.push(session.presence());
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        list.browsers.extend(session.browser());
    }

    /// Unregisters the presence endpoint of every added account. Each gets `timeout`.
    pub fn unregister_presence(&self, timeout: Duration) {
        let presence = std::mem::take(
            &mut self
                .0
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .presence,
        );
        for unregister in presence {
            unregister.on_exit(timeout);
        }
    }

    /// Stops the sign-in browser of every added account.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn stop_browsers(&self) {
        let browsers = std::mem::take(
            &mut self
                .0
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .browsers,
        );
        for browser in browsers {
            browser.stop();
        }
    }
}

/// What opening another account needs from the start of the process.
pub struct AccountsSetup {
    pub process: Account,
    pub demo: bool,
    pub read_only: bool,
    pub demo_sync: Option<Duration>,
    /// `--database` and `--endpoint` point at one session the app does not own: no other
    /// accounts then.
    pub enabled: bool,
    pub user_input: Arc<UserInput>,
    pub exit: ExitHooks,
}

impl AccountsSetup {
    fn arguments(&self) -> crate::Arguments {
        crate::Arguments {
            demo: self.demo,
            // The demo's other account is a personal one, so the two look different.
            demo_personal: self.demo,
            read_only: self.read_only,
            demo_sync: self.demo_sync,
            ..crate::Arguments::default()
        }
    }

    fn registry_path(&self) -> Option<std::path::PathBuf> {
        (!self.demo && self.enabled)
            .then(|| Accounts::path(&self.process))
            .flatten()
    }
}

struct LoadedAccount {
    orgs: Entity<LoadedOrgs>,
    _subscription: Subscription,
    /// Unread chats of the account change what the rail and its panel show.
    _observation: Subscription,
}

pub struct LoadedAccounts {
    setup: AccountsSetup,
    /// The process account's cache: every account reads the app settings there.
    primary_store: Arc<Store>,
    registry: Accounts,
    accounts: Vec<LoadedAccount>,
    shown: usize,
}

pub enum LoadedAccountsEvent {
    /// The window shows another account or org, or should open `open` in the one it shows.
    Shown { open: Option<OpenTarget> },
    /// An org or an account was stopped; its views go.
    Closed(Entity<AppState>),
}

impl EventEmitter<LoadedAccountsEvent> for LoadedAccounts {}

struct LoadedAccountsHandle(Entity<LoadedAccounts>);

impl Global for LoadedAccountsHandle {}

/// One row of the account menu for an account the window does not show.
#[derive(Clone)]
pub struct OtherAccount {
    /// The account's home org: its profile and the state a pick shows.
    pub home: Entity<AppState>,
    pub label: String,
    pub email: String,
    pub unread: usize,
}

/// A tile at the bottom of the rail: another account (`org` empty) or another org of the
/// account the window shows.
#[derive(Clone)]
pub struct OtherPlace {
    pub owner: Entity<AppState>,
    pub org: Option<app_base::orgs::Org>,
    pub name: String,
    pub unread: usize,
}

/// Holds the process account and opens every account added before, showing the one the window
/// showed last time.
pub fn install(
    primary: Entity<AppState>,
    guests: crate::loaded_orgs::GuestSetup,
    setup: AccountsSetup,
    cx: &mut App,
) -> Entity<LoadedAccounts> {
    let primary_store = primary.read(cx).store.clone();
    let primary_orgs = loaded_orgs::install(primary, guests, true, cx);
    let registry = load_registry(&setup, |key| {
        let home = primary_orgs.read(cx).home().clone();
        home.update(cx, |state, cx| {
            state.raise_notice(app_base::ui_locale::tr(key), None, cx)
        });
    });
    let accounts = cx.new(|cx| {
        let subscription = cx.subscribe(&primary_orgs, LoadedAccounts::on_orgs_event);
        let mut accounts = LoadedAccounts {
            setup,
            primary_store,
            registry,
            accounts: vec![LoadedAccount {
                _observation: cx.observe(&primary_orgs, |_, _, cx| cx.notify()),
                orgs: primary_orgs,
                _subscription: subscription,
            }],
            shown: 0,
        };
        for name in accounts.registry.list.clone() {
            let Ok(account) = Account::named(&name) else {
                continue;
            };
            if accounts.open_account(account, cx).is_none() {
                app_base::diagnostics::record(format!(
                    "accounts: {name} not opened here, it runs on its own"
                ));
            }
        }
        accounts
    });
    cx.set_global(LoadedAccountsHandle(accounts.clone()));
    let shown = accounts.read(cx).registry.shown.clone();
    if let Some(name) = shown {
        accounts.update(cx, |accounts, cx| {
            if let Some(index) = accounts.index_of_name(&name, cx) {
                accounts.show_index(index, None, cx);
            }
        });
    }
    accounts
}

/// Finishes sign-outs of added accounts that a restart left pending, before anything opens them.
fn load_registry(setup: &AccountsSetup, mut notice: impl FnMut(&'static str)) -> Accounts {
    let Some(path) = setup.registry_path() else {
        return Accounts::default();
    };
    let mut registry = Accounts::load(&path, &setup.process);
    let before = registry.clone();
    // The marker may have been published just before an interrupted registry rename.
    for name in registry.list.clone() {
        if let Ok(account) = Account::named(&name)
            && matches!(crate::sign_out::is_pending(&account), Ok(true))
        {
            registry.remove(&name, true);
        }
    }
    registry.signing_out.retain(|name| {
        let Ok(account) = Account::named(name) else {
            return false;
        };
        // A standalone start can consume the marker and sign in again. Never recreate
        // a marker from a stale slot name, even if the registry could not be saved.
        match crate::sign_out::is_pending(&account) {
            Ok(false) => return false,
            Err(_) => {
                notice("sign_out.incomplete");
                return true;
            }
            Ok(true) => {}
        }
        // Another process runs this slot and holds its files: try again next time. Not a claim:
        // that would hold the slot's name until quit and keep a later standalone start of it out.
        if single_instance::is_running(&account.scoped(crate::SINGLE_INSTANCE_NAME)) {
            return true;
        }
        if let Some(key) = crate::sign_out::finish_pending(&account) {
            notice(key);
            return key == "sign_out.incomplete";
        }
        if let Some(folder) = account.data_local_dir() {
            let _ = std::fs::remove_dir(folder);
        }
        false
    });
    if registry != before
        && let Err(error) = registry.save(&path)
    {
        app_base::diagnostics::record(format!("accounts: list not saved: {error}"));
    }
    registry
}

pub fn handle(cx: &App) -> Option<Entity<LoadedAccounts>> {
    cx.try_global::<LoadedAccountsHandle>()
        .map(|handle| handle.0.clone())
}

/// Every loaded org of every account: the process account's orgs first.
pub fn all_states(cx: &App) -> Vec<Entity<AppState>> {
    handle(cx)
        .map(|accounts| accounts.read(cx).states(cx))
        .unwrap_or_default()
}

/// The org the window shows.
pub fn shown_state(cx: &App) -> Option<Entity<AppState>> {
    Some(handle(cx)?.read(cx).shown_state(cx))
}

/// Every account's home org, where its rings and meeting reminders come from.
pub fn homes(cx: &App) -> Vec<Entity<AppState>> {
    handle(cx)
        .map(|accounts| accounts.read(cx).homes(cx))
        .unwrap_or_default()
}

/// The home org of the account the window shows.
pub fn shown_home(cx: &App) -> Option<Entity<AppState>> {
    let accounts = handle(cx)?;
    let accounts = accounts.read(cx);
    Some(
        accounts.accounts[accounts.shown]
            .orgs
            .read(cx)
            .home()
            .clone(),
    )
}

impl LoadedAccounts {
    pub fn shown_state(&self, cx: &App) -> Entity<AppState> {
        self.accounts[self.shown].orgs.read(cx).shown().clone()
    }

    pub fn states(&self, cx: &App) -> Vec<Entity<AppState>> {
        self.accounts
            .iter()
            .flat_map(|account| account.orgs.read(cx).states())
            .collect()
    }

    pub fn homes(&self, cx: &App) -> Vec<Entity<AppState>> {
        self.accounts
            .iter()
            .map(|account| account.orgs.read(cx).home().clone())
            .collect()
    }

    /// The chats and channels of every org of every account the window does not show, and the
    /// new chats of orgs nobody opened yet, for the rail's panel (ADR 0043). Unfiltered.
    pub fn other_activity(
        &self,
        cx: &App,
    ) -> Vec<crate::views::other_activity::Entry<Entity<AppState>>> {
        use crate::views::other_activity::{entries_of, watched_entries};
        let shown = self.shown_state(cx);
        let new_messages = app_base::ui_locale::tr("other_activity.new_messages");
        let mut entries = Vec::new();
        for account in &self.accounts {
            let orgs = account.orgs.read(cx);
            let home = orgs.home().clone();
            let states = orgs.states();
            let (account_name, _) = account_label(&home, cx);
            let mut loaded = std::collections::HashSet::new();
            for state in &states {
                let read = state.read(cx);
                if let Some(org) = read.org() {
                    loaded.insert(org.id.clone());
                }
                if *state == shown {
                    continue;
                }
                let place = read
                    .org()
                    .map(|org| org.name.clone())
                    .unwrap_or_else(|| account_name.clone());
                entries.extend(entries_of(state, &place, &read.sidebar));
            }
            let home_state = home.read(cx);
            for (org_id, chats) in &home_state.org_unread {
                if loaded.contains(org_id) {
                    continue;
                }
                if let Some(org) = home_state.orgs.list.iter().find(|org| &org.id == org_id) {
                    entries.extend(watched_entries(&home, org, chats, &new_messages));
                }
            }
        }
        entries
    }

    /// The tiles at the bottom of the rail: every other account, and every other org of the
    /// account the window shows, each with its unread chats.
    pub fn other_places(&self, cx: &App) -> Vec<OtherPlace> {
        let shown_home = self.accounts[self.shown].orgs.read(cx).home().clone();
        let shown_state = self.shown_state(cx);
        let home = shown_home.read(cx);
        let mut places: Vec<OtherPlace> = home
            .switchable_orgs()
            .iter()
            .filter(|org| {
                Some(org.id.as_str()) != shown_state.read(cx).org().map(|own| own.id.as_str())
            })
            .map(|org| OtherPlace {
                owner: shown_home.clone(),
                org: Some(org.clone()),
                name: org.name.clone(),
                unread: home.org_unread_count(org),
            })
            .collect();
        places.extend(self.others(cx).into_iter().map(|other| {
            let name = other
                .home
                .read(cx)
                .org()
                .map(|org| org.name.clone())
                .unwrap_or_else(|| other.label.clone());
            OtherPlace {
                owner: other.home,
                org: None,
                name,
                unread: other.unread,
            }
        }));
        places
    }

    /// Whether `state` belongs to the account the process was started for.
    pub fn is_primary(&self, state: &Entity<AppState>, cx: &App) -> bool {
        self.index_of_state(state, cx) == Some(0)
    }

    /// The accounts the window does not show, for the account menu.
    pub fn others(&self, cx: &App) -> Vec<OtherAccount> {
        self.accounts
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != self.shown)
            .map(|(_, account)| {
                let orgs = account.orgs.read(cx);
                let home = orgs.home().clone();
                let unread = account_unread(&orgs.states(), &home, cx);
                let (label, email) = account_label(&home, cx);
                OtherAccount {
                    home,
                    label,
                    email,
                    unread,
                }
            })
            .collect()
    }

    /// "Add another account" is offered unless a `--database` or `--endpoint` start pins the
    /// app to one session.
    pub fn can_add(&self) -> bool {
        self.setup.enabled
    }

    pub fn len(&self) -> usize {
        self.accounts.len()
    }

    fn index_of_state(&self, state: &Entity<AppState>, cx: &App) -> Option<usize> {
        self.accounts
            .iter()
            .position(|account| account.orgs.read(cx).states().contains(state))
    }

    fn index_of_name(&self, name: &str, cx: &App) -> Option<usize> {
        self.accounts
            .iter()
            .position(|account| account.orgs.read(cx).account().name() == Some(name))
    }

    /// Shows the account `state` belongs to, with the org it showed last.
    pub fn show_account_of(&mut self, state: &Entity<AppState>, cx: &mut Context<Self>) {
        if let Some(index) = self.index_of_state(state, cx) {
            self.show_index(index, None, cx);
        }
    }

    fn show_index(&mut self, index: usize, open: Option<OpenTarget>, cx: &mut Context<Self>) {
        if index != self.shown && index < self.accounts.len() {
            let previous = std::mem::replace(&mut self.shown, index);
            self.accounts[previous]
                .orgs
                .clone()
                .update(cx, |orgs, cx| orgs.set_visible(false, cx));
            self.accounts[index]
                .orgs
                .clone()
                .update(cx, |orgs, cx| orgs.set_visible(true, cx));
            let name = self.accounts[index]
                .orgs
                .read(cx)
                .account()
                .name()
                .filter(|_| index != 0)
                .map(str::to_owned);
            self.registry.show(name.as_deref());
            self.save_registry();
            self.follow_call(cx);
        }
        cx.emit(LoadedAccountsEvent::Shown { open });
        cx.notify();
    }

    /// "Add another account": a new account slot that starts with the sign-in email prompt. Once
    /// the email is known the app restarts, and the new account signs in beside the others.
    pub fn add_account(&mut self, cx: &mut Context<Self>) {
        if !self.setup.enabled {
            return;
        }
        let name = self.registry.new_slot(&self.setup.process, |name| {
            !self.setup.demo
                && (app_base::accounts::folder_exists(name)
                    || Account::named(name).is_ok_and(|account| {
                        single_instance::is_running(&account.scoped(crate::SINGLE_INSTANCE_NAME))
                    }))
        });
        let Ok(account) = Account::named(&name) else {
            return;
        };
        let Some(index) = self.open_account(account, cx) else {
            return;
        };
        self.registry.add(&name);
        self.show_index(index, None, cx);
    }

    /// Leaves an added account whose email prompt the user cancelled: back to the first account.
    pub fn cancel_added(&mut self, state: &Entity<AppState>, cx: &mut Context<Self>) {
        let Some(index) = self.index_of_state(state, cx).filter(|index| *index != 0) else {
            return;
        };
        let account = self.accounts[index].orgs.read(cx).account().clone();
        if let Some(name) = account.name() {
            // Its cache may already exist: the next start removes it.
            if !self.setup.demo
                && let Err(error) = crate::sign_out::mark_pending(&account)
            {
                let text = app_base::ui_locale::tr("notice.generic_detail")
                    .replace("%{detail}", &error.to_string());
                state.update(cx, |state, cx| state.raise_notice(text, None, cx));
                return;
            }
            self.registry.remove(name, true);
        }
        state.update(cx, |state, _| state.cancel_email_restart());
        if self.shown == index {
            self.show_index(0, None, cx);
        }
        let removed = self.accounts.remove(index);
        if self.shown > index {
            self.shown -= 1;
        }
        self.save_registry();
        let states = removed.orgs.read(cx).states();
        for state in states {
            if let Some(center) = crate::views::shell::notification_center(cx) {
                center.update(cx, |center, _| center.forget_org(&state));
            }
            crate::views::shell::forget_org_parts(&state, cx);
            cx.emit(LoadedAccountsEvent::Closed(state));
        }
        cx.notify();
    }

    /// The slot name of `state`'s account when it is an added one.
    pub fn added_name(&self, state: &Entity<AppState>, cx: &App) -> Option<String> {
        let index = self.index_of_state(state, cx).filter(|index| *index != 0)?;
        Some(
            self.accounts[index]
                .orgs
                .read(cx)
                .account()
                .name()?
                .to_owned(),
        )
    }

    /// Stage the registry change and publish it once the restart commits the marker.
    pub fn sign_out_added(
        &mut self,
        name: &str,
        restart: impl FnOnce() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        match self.setup.registry_path() {
            Some(path) => self.registry.sign_out(&path, name, restart),
            None => restart(),
        }
    }

    fn save_registry(&self) {
        let Some(path) = self.setup.registry_path() else {
            return;
        };
        if let Err(error) = self.registry.save(&path) {
            app_base::diagnostics::record(format!("accounts: list not saved: {error}"));
        }
    }

    /// Opens `account` in this process, behind the shown one. `None` when another process
    /// already runs it (`teams --account <name>`).
    fn open_account(&mut self, account: Account, cx: &mut Context<Self>) -> Option<usize> {
        if !self.setup.demo {
            let instance = account.scoped(crate::SINGLE_INSTANCE_NAME).into_owned();
            if single_instance::is_running(&instance)
                || single_instance::claim(&instance, false, "") != single_instance::Claim::Primary
            {
                return None;
            }
            if !matches!(crate::sign_out::is_pending(&account), Ok(false)) {
                app_base::diagnostics::record(
                    "accounts: a sign-out of an added account is pending",
                );
                return None;
            }
        }
        let arguments = self.setup.arguments();
        let mut session = AccountSession::open(account, &arguments);
        session
            .store
            .take_app_settings_from(self.primary_store.clone());
        #[cfg(windows)]
        session.start(
            &arguments,
            &self.setup.user_input,
            format!(
                "{} - {}",
                app_base::app_name(),
                app_base::ui_locale::tr("auth.sign_in")
            ),
        );
        #[cfg(not(windows))]
        session.start(&arguments, &self.setup.user_input);
        self.setup.exit.add(&session);
        let (store, mut mode, mut guests) = (session.store.clone(), session.mode, session.guests());
        // The demo's pictures come from the network only when the first account loads them too;
        // tests never do, and a download finishing on another thread breaks their determinism.
        let demo_downloads = self.accounts[0]
            .orgs
            .read(cx)
            .home()
            .read(cx)
            .mode
            .demo_downloads;
        mode.demo_downloads = demo_downloads;
        guests.mode.demo_downloads = demo_downloads;
        let mut events = None;
        let state = cx.new(|_| {
            let mut state = AppState::new(store, mode);
            events = session.connect(&mut state);
            state
        });
        if self.setup.demo {
            crate::demo::start_session(&state, cx);
            // One org: the demo's org list belongs to the first account.
            state.update(cx, |state, _| {
                state.orgs.replace_list(Vec::new());
                state.org_unread.clear();
                state.org_sign_in.clear();
            });
        }
        if let Some(events) = events {
            events.forward(state.clone(), cx);
        }
        if let Some(center) = crate::views::shell::notification_center(cx) {
            center.update(cx, |center, cx| center.watch_org(&state, cx));
        }
        let orgs = loaded_orgs::install(state, guests, false, cx);
        let subscription = cx.subscribe(&orgs, Self::on_orgs_event);
        self.accounts.push(LoadedAccount {
            _observation: cx.observe(&orgs, |_, _, cx| cx.notify()),
            orgs,
            _subscription: subscription,
        });
        Some(self.accounts.len() - 1)
    }

    fn on_orgs_event(
        &mut self,
        orgs: Entity<LoadedOrgs>,
        event: &LoadedOrgsEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .accounts
            .iter()
            .position(|account| account.orgs == orgs)
        else {
            return;
        };
        match event {
            LoadedOrgsEvent::Shown { open, requested } => {
                if index == self.shown {
                    cx.emit(LoadedAccountsEvent::Shown { open: open.clone() });
                } else if *requested {
                    self.show_index(index, open.clone(), cx);
                }
            }
            LoadedOrgsEvent::Closed(state) => cx.emit(LoadedAccountsEvent::Closed(state.clone())),
            LoadedOrgsEvent::Call => self.follow_call(cx),
            LoadedOrgsEvent::HangUpElsewhere(answering) => {
                for other in self
                    .states(cx)
                    .into_iter()
                    .filter(|other| other != answering)
                {
                    other.update(cx, |state, cx| {
                        if state.call.is_some() {
                            state.leave_call(cx);
                        }
                    });
                }
            }
        }
    }

    /// One call at a time across every org of every account: the others refuse a second one,
    /// and the call windows and call sounds follow the org that holds the call.
    pub(crate) fn follow_call(&mut self, cx: &mut Context<Self>) {
        let states = self.states(cx);
        let holder = states
            .iter()
            .find(|state| state.read(cx).call.is_some())
            .cloned();
        for state in &states {
            let elsewhere = holder.as_ref().is_some_and(|holder| holder != state);
            state.update(cx, |state, cx| state.set_call_elsewhere(elsewhere, cx));
        }
        let target =
            holder.unwrap_or_else(|| self.accounts[self.shown].orgs.read(cx).home().clone());
        if let Some(center) = crate::views::shell::notification_center(cx) {
            center.update(cx, |center, cx| center.follow_call(&target, cx));
        }
        if let Some(windows) = crate::views::shell::call_windows(cx) {
            windows.update(cx, |windows, _| windows.follow(&target));
        }
        // Deferred: it reads the loaded accounts, which are being updated here.
        #[cfg(target_os = "macos")]
        cx.defer(move |cx| crate::mac_terminate::note_calls(&target, cx));
    }
}

/// Unread chats of one account: those of its loaded orgs, and those of its orgs nobody opened
/// yet, which only its home org counts. A chat counts once, before and after its org is opened.
fn account_unread(states: &[Entity<AppState>], home: &Entity<AppState>, cx: &App) -> usize {
    let loaded: std::collections::HashSet<String> = states
        .iter()
        .filter_map(|state| state.read(cx).org().map(|org| org.id.clone()))
        .collect();
    let in_loaded: usize = states
        .iter()
        .map(|state| crate::notify::unread_conversation_ids(&state.read(cx).sidebar).len())
        .sum();
    let in_others: usize = home
        .read(cx)
        .org_unread
        .iter()
        .filter(|(org_id, _)| !loaded.contains(*org_id))
        .map(|(_, chats)| chats.len())
        .sum();
    in_loaded + in_others
}

/// The name and email the account menu shows for an account: its profile once known, else the
/// email typed at its sign-in prompt.
pub fn account_label(home: &Entity<AppState>, cx: &App) -> (String, String) {
    let state = home.read(cx);
    let email = if state.own_email.is_empty() {
        app_base::account_context::AccountContext::path(&state.account)
            .map(|path| app_base::account_context::AccountContext::load(&path))
            .and_then(|context| context.typed_email().map(str::to_owned))
            .unwrap_or_default()
    } else {
        state.own_email.clone()
    };
    let label = state
        .directory
        .me
        .as_ref()
        .map(|me| me.display_name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| (!email.is_empty()).then(|| email.clone()))
        .unwrap_or_else(|| app_base::ui_locale::tr("status_menu.new_account"));
    (label, email)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowOptions};
    use store::Store;
    use store::account::Account;

    use super::{AccountsSetup, ExitHooks, LoadedAccounts, install};
    use crate::app_state::{AppHandle, AppState, Mode, Selection};
    use crate::loaded_orgs::GuestSetup;

    const GUEST_ORG: &str = "00000000-0000-4000-8000-00000000fab1";
    const SHARED_CHAT: &str = "19:shared-by-both-accounts@thread.v2";

    fn demo_mode() -> Mode {
        Mode {
            demo: true,
            ..Mode::default()
        }
    }

    fn guests() -> GuestSetup {
        GuestSetup {
            account: Account::default(),
            mode: demo_mode(),
            database: None,
            start_org: None,
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            browser: None,
            #[cfg(windows)]
            task_dialog_host: None,
        }
    }

    fn setup() -> AccountsSetup {
        AccountsSetup {
            process: Account::default(),
            demo: true,
            read_only: false,
            demo_sync: None,
            enabled: true,
            user_input: app_base::user_activity::UserInput::new(),
            exit: ExitHooks::default(),
        }
    }

    fn org(id: &str, name: &str, guest: bool) -> app_base::orgs::Org {
        app_base::orgs::Org {
            id: id.into(),
            name: name.into(),
            guest,
        }
    }

    fn others_unread(accounts: &Entity<LoadedAccounts>, cx: &mut TestAppContext) -> usize {
        cx.update(|cx| accounts.read(cx).others(cx)[0].unread)
    }

    #[gpui_kit::test]
    fn an_added_account_shows_in_place_and_the_first_one_stays_loaded(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let primary = cx.update(|cx| {
            cx.new(|_| AppState::new(Arc::new(Store::open_in_memory().unwrap()), demo_mode()))
        });
        let accounts = cx.update(|cx| install(primary.clone(), guests(), setup(), cx));
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(accounts.read(cx).len(), 1);
            assert!(accounts.read(cx).others(cx).is_empty());
            accounts.update(cx, |accounts, cx| accounts.add_account(cx));
        });
        cx.run_until_parked();
        let added = cx.update(|cx| {
            let loaded = accounts.read(cx);
            assert_eq!(loaded.len(), 2);
            let added = loaded.shown_state(cx);
            assert_ne!(added, primary);
            assert!(added.read(cx).shown && !primary.read(cx).shown);
            assert_eq!(added.read(cx).account.name(), Some("account-2"));
            assert_eq!(cx.global::<AppHandle>().0, added);
            let others = loaded.others(cx);
            assert_eq!(others.len(), 1);
            assert_eq!(others[0].home, primary);
            assert!(!loaded.is_primary(&added, cx) && loaded.is_primary(&primary, cx));
            assert_eq!(loaded.states(cx).len(), 2);
            added
        });

        // A chat of a guest org nobody opened yet counts once, before and after it opens.
        let guest = org(GUEST_ORG, "Fabrikam", true);
        cx.update(|cx| {
            primary.update(cx, |state, _| {
                state.orgs.list = vec![org("home", "Contoso", false), guest.clone()];
                state
                    .org_unread
                    .entry(GUEST_ORG.to_owned())
                    .or_default()
                    .insert("19:demo-host-fab1@thread.v2".to_owned());
            })
        });
        assert_eq!(others_unread(&accounts, cx), 1);
        cx.update(|cx| {
            let loaded = accounts.read(cx);
            // The rail: one tile for the first account, with its unread chat.
            let places = loaded.other_places(cx);
            assert_eq!(places.len(), 1);
            assert_eq!(places[0].owner, primary);
            assert!(places[0].org.is_none() && places[0].unread == 1);
            // Its panel: the new chat of the guest org nobody opened, opened through the home org.
            let activity = loaded.other_activity(cx);
            assert_eq!(activity.len(), 1);
            assert_eq!(activity[0].owner, primary);
            assert_eq!(activity[0].org.as_ref(), Some(&guest));
            assert_eq!(activity[0].place, "Fabrikam");
        });
        cx.update(|cx| primary.update(cx, |state, cx| state.switch_org(&guest, None, cx)));
        cx.run_until_parked();
        cx.update(|cx| {
            // The pick showed the first account with its guest org.
            assert_ne!(accounts.read(cx).shown_state(cx), added);
            accounts.update(cx, |accounts, cx| accounts.show_account_of(&added, cx));
        });
        cx.run_until_parked();
        let opened = cx.update(|cx| {
            let states = accounts.read(cx).states(cx);
            let guest_state = states
                .iter()
                .find(|state| state.read(cx).org().map(|org| org.id.as_str()) == Some(GUEST_ORG))
                .expect("the guest org is loaded")
                .clone();
            // Demo opens the project chat. Mark the same watched direct chat unread.
            guest_state.update(cx, |state, _| {
                for chat in &mut state.sidebar.chats {
                    chat.unread = chat.id == "19:demo-host-fab1@thread.v2";
                }
            });
            crate::notify::unread_conversation_ids(&guest_state.read(cx).sidebar).len()
        });
        assert_eq!(opened, 1);
        assert_eq!(others_unread(&accounts, cx), 1);

        cx.update(|cx| {
            accounts.update(cx, |accounts, cx| accounts.show_account_of(&primary, cx));
            assert!(!added.read(cx).shown);
            // A toast of the other account brings it back.
            added.update(cx, |state, cx| state.request_focus(None, cx));
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(accounts.read(cx).shown_state(cx), added);
            accounts.update(cx, |accounts, cx| accounts.cancel_added(&added, cx));
            let loaded = accounts.read(cx);
            assert_eq!(loaded.len(), 1);
            // Back to the first account, on the guest org it showed last.
            let shown = loaded.shown_state(cx);
            assert!(loaded.is_primary(&shown, cx));
            assert_eq!(
                shown.read(cx).org().map(|org| org.id.as_str()),
                Some(GUEST_ORG)
            );
            assert!(shown.read(cx).shown);
        });
    }

    /// The window and its notification center are open while orgs and accounts switch: no
    /// update may read the loaded accounts while they change, and an urgent message keeps the
    /// account it came from, also when the same chat is open in the account the window shows.
    #[gpui_kit::test]
    fn switching_with_the_window_open_keeps_each_toast_with_its_account(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let primary = cx.update(|cx| {
            crate::theme::apply(cx);
            crate::views::shell::bind_keys(cx);
            let store = Store::open_in_memory().unwrap();
            crate::demo::seed(&store);
            let state = cx.new(|_| AppState::new(Arc::new(store), demo_mode()));
            crate::views::shell::install_globals(
                &state,
                app_base::user_activity::UserInput::new(),
                cx,
            );
            crate::demo::start_session(&state, cx);
            state
        });
        let accounts = cx.update(|cx| install(primary.clone(), guests(), setup(), cx));
        cx.update(|cx| {
            crate::main_window::install(
                |cx| {
                    let (handle, _) =
                        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                            cx.new(|cx| {
                                crate::loaded_orgs::MainRoot::new(
                                    None,
                                    crate::views::shell::Startup::default(),
                                    window,
                                    cx,
                                )
                            })
                        })
                        .expect("open the main window");
                    Some(handle.into())
                },
                cx,
            )
            .unwrap();
        });
        cx.run_until_parked();
        let center = cx.update(|cx| crate::views::shell::notification_center(cx).expect("center"));

        // A guest org of the first account, then a new account, then back.
        let guest = cx.update(|cx| {
            primary
                .read(cx)
                .orgs
                .list
                .iter()
                .find(|org| org.guest)
                .cloned()
                .expect("a demo guest org")
        });
        cx.update(|cx| primary.update(cx, |state, cx| state.switch_org(&guest, None, cx)));
        cx.run_until_parked();
        cx.update(|cx| accounts.update(cx, |accounts, cx| accounts.add_account(cx)));
        cx.run_until_parked();
        let added = cx.update(|cx| accounts.read(cx).shown_state(cx));
        assert_ne!(added, primary);
        cx.update(|cx| accounts.update(cx, |accounts, cx| accounts.show_account_of(&primary, cx)));
        cx.run_until_parked();
        let shown = cx.update(|cx| accounts.read(cx).shown_state(cx));
        assert_ne!(shown, added);

        let sent_at = chrono::Utc::now();
        const REPLY_CHAT: &str = "19:reply@thread.v2";
        const READ_CHAT: &str = "19:read@thread.v2";
        cx.update(|cx| {
            for app in [&shown, &added] {
                app.update(cx, |state, cx| {
                    let chats = [SHARED_CHAT, REPLY_CHAT, READ_CHAT].map(|id| store::ChatRecord {
                        id: id.to_owned(),
                        kind: "group".into(),
                        title: "Shared chat".into(),
                        last_message_at: Some(sent_at),
                        unread: true,
                        ..Default::default()
                    });
                    state.store.upsert_chats(&chats).unwrap();
                    state.reload_sidebar(cx);
                });
            }
            // Two accounts can have opposite presence while the same window is shown.
            for dnd in [&shown, &added] {
                for app in [&shown, &added] {
                    app.update(cx, |state, _| {
                        use crate::data::PresenceKind;
                        let me = state.directory.me.as_ref().unwrap().user_id.clone();
                        state.directory.set_presence(
                            &me,
                            if app == dnd {
                                PresenceKind::DoNotDisturb
                            } else {
                                PresenceKind::Available
                            },
                        );
                    });
                    center.update(cx, |center, cx| {
                        assert_eq!(center.source_dnd(app, cx), app == dnd)
                    });
                }
            }
            shown.update(cx, |state, cx| {
                state.select(Selection::Chat(SHARED_CHAT.into()), cx)
            });
        });
        cx.run_until_parked();
        let original = cx.update(|cx| {
            center.update(cx, |center, cx| {
                center.receive_urgent_for_test(&added, SHARED_CHAT, sent_at, cx);
                let toasts = center.toasts_of(SHARED_CHAT);
                assert_eq!(toasts.len(), 1);
                assert_eq!(toasts[0].1.as_ref(), Some(&added));
                assert!(center.has_mention(&added, SHARED_CHAT, cx));
                toasts[0].0
            })
        });
        cx.update(|cx| shown.update(cx, |_, cx| cx.emit(crate::app_state::AppEvent::Selection)));
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(center.read(cx).has_mention(&added, SHARED_CHAT, cx));
            assert_eq!(center.read(cx).toasts_of(SHARED_CHAT)[0].0, original);
        });

        // Two minutes later the repeat, its reply and its mark-as-read stay with that account.
        let repeat = cx.update(|cx| {
            center.update(cx, |center, cx| {
                center.repeat_urgent(sent_at + chrono::Duration::minutes(2), cx)
            });
            let center = center.read(cx);
            let toasts = center.toasts_of(SHARED_CHAT);
            assert_eq!(toasts.len(), 1);
            assert_eq!(toasts[0].1.as_ref(), Some(&added));
            assert_ne!(toasts[0].0, original);
            assert_eq!(center.target_of(toasts[0].0), added);
            toasts[0].0
        });

        // Close the window into the tray. The replacement root must receive the chat.
        let window = cx.update(|cx| {
            let window = crate::main_window::current(cx).unwrap();
            crate::main_window::hide(cx);
            window
        });
        cx.run_until_parked();
        cx.update(|cx| {
            crate::main_window::note_closed(window.window_id(), cx);
            assert!(crate::main_window::is_hidden(cx));
            center.update(cx, |center, cx| center.activate(repeat, cx));
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!crate::main_window::is_hidden(cx));
            assert_eq!(accounts.read(cx).shown_state(cx), added);
            assert_eq!(
                added.read(cx).selection,
                Some(Selection::Chat(SHARED_CHAT.into()))
            );

            center.update(cx, |center, cx| {
                for chat in [READ_CHAT, REPLY_CHAT] {
                    center.receive_urgent_for_test(&added, chat, sent_at, cx);
                    center.receive_urgent_for_test(&shown, chat, sent_at, cx);
                    let toasts = center.toasts_of(chat);
                    assert_eq!(toasts.len(), 2);
                    let id = toasts
                        .iter()
                        .find(|(_, app)| app.as_ref() == Some(&shown))
                        .unwrap()
                        .0;
                    if chat == READ_CHAT {
                        center.mark_read(id, cx);
                    } else {
                        center.submit_reply(id, "Demo reply".into(), cx);
                    }
                }
            });
        });
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(2));
        cx.run_until_parked();
        cx.update(|cx| {
            for chat in [READ_CHAT, REPLY_CHAT] {
                assert!(!shown.read(cx).store.chat(chat).unwrap().unwrap().unread);
                assert!(added.read(cx).store.chat(chat).unwrap().unwrap().unread);
                assert!(center.read(cx).has_mention(&added, chat, cx));
                assert!(!center.read(cx).has_mention(&shown, chat, cx));
            }
        });
    }
}
