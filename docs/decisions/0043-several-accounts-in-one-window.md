---
status: proposed
date: 2026-12-16
superseded-by:
---

# ADR 0043: Several accounts in one window

Step 3 of #395. Builds on ADR 0030 (account slots) and ADR 0041 (orgs switch in place).

## Context

New Teams on the desktop lists several work, school and personal accounts in the account menu, adds one with "Add another account" and switches between them in place (Microsoft support: "Manage accounts and organizations in Microsoft Teams"). Rusty Teams could only run a second account as its own process with `--account` (ADR 0030), with its own window and tray icon and no picker in the app.

Options were: an account menu that starts or focuses the `--account` instances, one window per account; or every account in this process, shown in the one window like the orgs of ADR 0041. #395 asked for the second, and the per-session refactor (#522) and the in-place org switch (#570) made it possible without an IPC layer.

## Decision

- The account the process was started for (the default one, or the one `--account` names) is always loaded first. Every other account is a named account slot of ADR 0030 (`account-2`, `account-3`, ...: its own data folder, cache, sign-in browser profile and port, WebView2 folder) opened in this process. A new slot never takes a name whose data folder already exists, so an account someone runs with `--account` is not taken over.
- `accounts.json` in the process account's data folder lists the added slots, the one the window showed last and the slots whose sign-out is pending. A `--account` instance keeps its own list. `--database` and `--endpoint` pin the app to one session: no added accounts then.
- Each account has its own `AccountSession`, backend, call registration and `LoadedOrgs`. `LoadedAccounts` holds them and the account the window shows; `MainRoot` shows that account's shown org. Accounts behind it keep syncing: their toasts name their org, a click shows that account and opens the chat, and the account menu counts their unread chats.
- The account menu lists the other accounts (picture, name, email, unread chats) below the orgs of the shown account, then "Add another account". While the shown account has no profile yet (its sign-in, or the email prompt), the title bar shows a plain picture with the same list.
- "Add another account" opens a new slot on the email prompt of ADR 0031, which gets a Cancel button. Once the email is known the app restarts, as it does for the first account, and the new account signs in beside the others. On Windows an added work account starts without OS single sign-on, so Microsoft's account picker shows instead of the Windows account the first account already holds.
- App settings (appearance, language, devices, notifications, ...) live in the process account's cache, which every added account reads (`Store::take_app_settings_from`), as guest orgs do (ADR 0041). Data of the account stays in its own cache.
- One call at a time across every org of every account. Rings and meeting reminders come from every account's home org; one account's are on screen at a time (a ring first), and the next account's show when those end.
- "Sign out" in the menu of an added account removes it from the list and, after the restart, its files, as ADR 0029 does for the first account. Signing out of the first account works as before and keeps the added accounts.
- The process claims each added account's single-instance name, so a later `teams --account account-2` start does not open that account a second time; it raises this window, and a command it carries (`--join`, ...) runs in the account the window shows. A slot another process already runs is not opened here.
- MCP agents, the macOS menu and the inline video player stay with the process account.

## Consequences

- Several accounts share one window, tray icon and taskbar entry; switching keeps every account's chat, scroll position and drafts.
- Each loaded account costs its own engine, realtime socket, presence link and sign-in browser (WebView2 on Windows).
- Adding an account restarts the app once, after the email. The added account's sign-in browser starts only then.
- Two accounts ringing at once show one after the other, not side by side.
- Logs, crash reports and the support bundle are the process's, so they cover every loaded account; ADR 0030's promise that one account's bundle never holds another's holds only for `--account` instances.
- The per-account notification toggle of Teams is not built; every account notifies.
- Not yet run against real accounts. Written on a machine whose security policy blocks compiled build scripts, so its first build has to happen elsewhere, such as CI.
