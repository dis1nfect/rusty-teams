---
status: proposed
date: 2026-12-16
superseded-by:
---

# ADR 0044: Mods are local folders of data

## Context

Users want to change how the app looks and sounds. Options were: script mods that run code in
the app; a plugin interface; or folders of data the app reads. Code would see chats and account
sessions and could send data or messages. GUARDRAILS.md allows a different look and own local
settings, and never own formats or properties on the server.

## Decision

- A mod is a folder with `mod.json` in `mods/` of the app's data folder (docs/mods.md): a color
  theme, the notification, call and meeting sounds and a chat background. No code.
- Settings > Mods lists them with a switch each. The enabled list is an app setting
  (`mods.enabled`), shared by all accounts, never written to Teams.
- A mod reads only files inside its own folder. The first enabled mod in folder name order wins
  for each part. High contrast stays untouched.
- Scripting stays with the MCP server, which already has review before anything is sent.

## Consequences

- Mods are safe to share: the worst a mod can do is look or sound bad.
- Anything that needs behavior (rules, nicknames, shortcuts) needs a new part in `mod.json`.
- A chat background sent to or seen by others is not possible without server data, which
  GUARDRAILS.md forbids.
