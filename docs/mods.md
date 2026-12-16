# Mods

Mods change how Rusty Teams looks and sounds **on your computer only**: colors, sounds and the
chat background. A mod is a folder of data, not code. Nothing in it runs, and nothing it changes
reaches other people or your Teams account.

- [Install a mod](#install-a-mod)
- [Make your first mod](#make-your-first-mod)
- [mod.json reference](#modjson-reference)
- [Colors](#colors)
- [Sounds](#sounds)
- [Chat background](#chat-background)
- [Several mods](#several-mods)
- [Troubleshooting](#troubleshooting)

## Install a mod

1. Open **Settings > Mods** and press **Open mods folder**.
2. Copy the mod's folder into it. Each mod is one folder with a `mod.json` inside:

   ```
   mods/
     midnight-blue/
       mod.json
   ```

3. Press **Reload**, then switch the mod on. The change applies at once.

To remove a mod, switch it off and delete its folder.

The mods folder is:

| System | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\RustyTeams\data\mods` |
| Linux | `~/.local/share/rustyteams/mods` |
| macOS | `~/Library/Application Support/RustyTeams/mods` |

An instance started with `--account <name>` has its own folder (`RustyTeams-<name>`). Accounts you
add inside one window share the mods and which of them are on.

## Make your first mod

1. Make a folder in the mods folder, for example `ocean`. The folder name is the mod's identity.
2. Put a file called `mod.json` in it:

   ```json
   {
     "name": "Ocean",
     "version": "1.0",
     "description": "A blue accent.",
     "theme": {
       "dark": { "accent": "#1e90ff" }
     }
   }
   ```

3. Press **Reload** in Settings > Mods and switch Ocean on.

A finished example is in [`mods-example/midnight-blue`](mods-example/midnight-blue/mod.json).

## mod.json reference

Every field is optional. A field with a name that is not listed here makes the whole file invalid,
so check the spelling.

```json
{
  "name": "Ocean",
  "version": "1.0",
  "author": "You",
  "description": "What it does.",
  "theme": {
    "base": "teams",
    "dark": { "accent": "#1e90ff", "background": "#08111f", "rail_icon_active": "#ff4fa3" },
    "light": { "accent": "#0a66c2" },
    "account_accents": { "@school.example": "#e0a100" }
  },
  "sounds": {
    "notification": "ping.mp3",
    "urgent": "alarm.mp3",
    "ringtone": "ring.mp3",
    "volume": 0.6
  },
  "chat_background": { "image": "waves.jpg", "opacity": 0.25, "dim": 0.2 },
  "glass": { "opacity": 0.8 }
}
```

| Field | Meaning |
|---|---|
| `name` | Shown in Settings > Mods. The folder name is used without it. |
| `version`, `author`, `description` | Shown with the mod. |
| `theme` | Colors, see [Colors](#colors). |
| `sounds` | MP3 files, see [Sounds](#sounds). |
| `chat_background` | A picture, see [Chat background](#chat-background). |
| `glass` | A frosted-glass window, see [Frosted glass](#frosted-glass). |

File paths are relative to the mod's own folder. Subfolders are fine (`"sounds/ping.mp3"`).
Absolute paths and paths containing `..` are refused.

## Colors

```json
"theme": {
  "base": "rusty-teams",
  "dark":  { "background": "#101018" },
  "light": { "background": "#fafaff" }
}
```

- Colors are `#rrggbb`. Shorthand such as `#abc`, color names and transparency are not accepted.
- `dark` and `light` are separate. Set only the colors you want to change.
- `base` is the color scheme to start from: `rusty-teams` or `teams`. Without it, the scheme
  you picked in Settings > Appearance is used.
- The high-contrast theme is never changed.
- Unknown color names are ignored.

Two extra names color only the icons and labels in the left rail: `rail_icon_active` (the selected
one) and `rail_icon` (the others).

`account_accents` gives each account its own accent color, so you can see which one the window
shows. The key is an email address or its ending, such as `@school.example`; the longest match wins.
It sets `accent`, `accent_strong` and `accent_text` in dark and light mode.

| Group | Names |
|---|---|
| Backgrounds | `background`, `surface`, `surface_raised`, `row_hover`, `reply_surface`, `drop_background`, `selection` |
| Menus and popups | `popup`, `popup_hover`, `popup_nested`, `popup_nested_hover` |
| Borders and lines | `border`, `border_strong`, `rule_own` |
| Text | `foreground`, `text_strong`, `text_soft`, `text_muted`, `text_faint` |
| Accent | `accent`, `accent_text`, `accent_soft`, `accent_strong`, `on_accent` |
| Messages | `bubble_own`, `bubble_other`, `reaction_on_own`, `mention_background`, `mention_background_own`, `own_meta`, `own_read` |
| Badges and toasts | `badge_muted`, `toast_mention` |
| Status | `green`, `red`, `red_soft`, `red_tint`, `amber`, `out_of_office` |
| Window buttons | `close_button_hover`, `close_button_pressed` |
| Avatars | `meeting_avatar`, `bot_avatar` |
| Code and quotes | `code_surface`, `code_header_border`, `code_frame`, `inline_code_fill`, `inline_code_fill_own`, `inline_code_border`, `quote_fill`, `table_header` |

Keep text readable: if you change a background, check the text colors against it in both dark
and light mode.

## Sounds

Each sound is an MP3 file of at most 5 MB. `volume`, from 0 to 1, sets how loud all sounds of the
mod play; without it they play at full volume.

| Field | Replaces | Loops |
|---|---|---|
| `notification` | New message | no |
| `urgent` | Urgent message | no |
| `ringtone` | Incoming call. The short beep for a second call stays. | yes |
| `ringback` | The ringing you hear while you call someone | yes |
| `reconnecting` | Call reconnecting | yes |
| `meeting_joined` | You joined a meeting | no |
| `call_ended` | A call ended | no |
| `meeting_left` | You left a meeting | no |
| `meeting_reminder` | A meeting starts | no |

A sound you leave out keeps the built-in one, including the ringtone you picked in Settings.
Your notification settings still apply: a muted or "do not disturb" sound stays silent. The
sound preview buttons in Settings play the built-in sounds.

The call and meeting fields need preview 4 or later. An older version rejects the whole
`mod.json` of a mod that uses them.

## Chat background

```json
"chat_background": { "image": "waves.jpg", "opacity": 0.25 }
```

- The picture is drawn behind the messages of every chat and channel, scaled to fill the area.
- `opacity` is how strongly the picture shows, from 0 to 1. The default is 0.25. Low values keep
  messages easy to read.
- `dim`, from 0 to 1, lays a black layer over the picture so text stays readable. Default 0.
- Only you see it. A background that other people see is not possible: it would need data on the
  Teams server, which this project does not write.

## Frosted glass

```json
"glass": { "opacity": 0.8 }
```

The window shows your desktop blurred behind it, and the chat list and conversation are
see-through. `opacity` runs from 0.3 (very see-through) to 1, and is 0.8 by default. It is not
used in high contrast. How strong the blur looks depends on your system; if text is hard to read,
raise `opacity`.

## Several mods

You can switch on as many as you like. For each part (theme, each sound, chat background), the
first enabled mod that provides it wins, in alphabetical order of folder names. To put one mod
first, rename its folder (for example `00-my-sounds`), press Reload and switch it on again.

So you can keep a theme in one mod and sounds in another.

## Troubleshooting

Settings > Mods shows problems under the mod's name, in amber. The rest of the mod still works,
except when `mod.json` itself cannot be read.

| Message | Fix |
|---|---|
| `no mod.json` | The folder needs a file named exactly `mod.json`, not `mod.json.txt`. |
| `mod.json: ...` | The JSON is invalid or has an unknown field. Check commas, quotes and spelling. |
| `is no #rrggbb color` | Write the color as six hex digits after `#`. |
| `sound ...: not found` | Check the file name and that it is inside the mod folder. |
| `an MP3 file of at most 5 MB` | Convert the file to MP3 or make it smaller. |
| `chat background ...: not found` | Check the file name and that it is inside the mod folder. |

If a change does not show, press **Reload** after editing files.

## Share a mod

Zip the mod's folder and send it. The other person unzips it into their mods folder. Only share
pictures and sounds you are allowed to share.
