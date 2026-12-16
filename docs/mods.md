# Mods

A mod is a folder that changes how Rusty Teams looks and sounds **on your computer only**.
Mods are data, not code: nothing in them runs, and nothing they change reaches other people or
your Teams account.

## Use a mod

1. Open **Settings > Mods** and press **Open mods folder**.
2. Copy the mod's folder into it, for example `docs/mods-example/midnight-blue`.
3. Press **Reload**, then switch the mod on.

When two enabled mods change the same thing, the first one in folder name order wins.

## Write a mod

A mod folder holds a `mod.json` and the files it names. Every part is optional.

```json
{
  "name": "Ocean",
  "version": "1.0",
  "author": "You",
  "description": "What it does.",
  "theme": {
    "base": "teams",
    "dark": { "accent": "#1e90ff", "background": "#08111f" },
    "light": { "accent": "#0a66c2" }
  },
  "sounds": { "notification": "ping.mp3", "urgent": "alarm.mp3", "ringtone": "ring.mp3" },
  "chat_background": { "image": "waves.jpg", "opacity": 0.25 }
}
```

| Part | Rules |
|---|---|
| `theme.base` | A built-in color scheme to start from (its id). Without it, the scheme you picked. |
| `theme.dark`, `theme.light` | `#rrggbb` colors. The names are the fields of `Palette` in `crates/app-base/src/theme/schemes.rs`, such as `background`, `surface`, `accent`, `text_strong`, `bubble_own`, `bubble_other`. Unknown names are ignored. High contrast is never changed. |
| `sounds` | MP3 files of at most 5 MB inside the mod folder. `notification` and `urgent` replace the message sounds; `ringtone` (incoming call, looped), `ringback` (the other side rings, looped), `reconnecting` (looped), `meeting_joined`, `call_ended`, `meeting_left` and `meeting_reminder` replace the call and meeting sounds. The beep for a second incoming call stays. |
| `chat_background` | A picture inside the mod folder, drawn behind the messages. `opacity` is 0 to 1, 0.25 by default. |

File paths are relative to the mod folder; a path that leaves it is refused. Problems are shown
under the mod in Settings > Mods, and the rest of the mod still works.
