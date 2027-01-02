# Settings

What you choose in **Settings** is kept in one JSON file, which your AI can edit too:

- on a Mac and on Linux, `~/.config/northroom/settings.json`
- on Windows, `%APPDATA%\Northroom\settings.json`

Ask the AI in Northroom for what you want changed, such as "make search Ctrl+P".

A change applies as soon as the file is saved. Any key can be left out, and Northroom's own then
applies. What Northroom does not know is kept as it is. A file that is not valid JSON changes
nothing: the settings in use stay, and Northroom says which line is wrong.

```json
{
  "keys": { "search": "ctrl+p", "new-session": "ctrl+shift+n", "sidebar": "" },
  "appearance": {
    "theme": "dark",
    "skin": "ronin",
    "changes": { "ronin": { "dark": { "accent": "#B79BFF" }, "picture": 60 } },
    "textSize": 110,
    "font": "Avenir Next",
    "codeFont": "Menlo"
  },
  "agents": ["claude --model opus", "aider"],
  "agents_hidden": ["codex"]
}
```

## Keyboard shortcuts

**Settings ▸ Shortcuts** lists every command with its keys. Press the keys, then press the ones you
want; Delete is none, and Reset gives back Northroom's own. Keys another command has are pressed
twice, and that one loses them.

In the file, `keys` gives a command its shortcut, by the command's name. Write what is held and then
one letter, digit or sign: `ctrl+p`, `ctrl+alt+1`, `cmd+shift+k`. Control has to be held, or Command
on a Mac. With Shift it has to be a letter, since what Shift makes of a digit goes by the keyboard.
An empty one, `""`, is no shortcut.

- A shortcut you give to one command is taken from the command that came with it.
- Undo, cut, copy, paste and select all keep theirs, and can't be given away.
- What you type in hears a key first. In a terminal on Windows and Linux, Control with a letter goes
  to the program that runs there.

The commands:

|                                   |                                                                                                                                     |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Going places                      | `search`, `home`, `back`, `forward`, `next-session`, `settings`, `keyboard-shortcuts`, `computer-1` to `computer-9`                 |
| Tabs and sessions                 | `new-session`, `close-tab`, `reopen-closed-tab`, `open-in-new-tab`                                                                  |
| The window                        | `sidebar`, `widgets`, `edit-widgets`, `pin-widget`, `full-screen`, `minimize`, `zoom-in`, `zoom-out`, `actual-size`, `hidden-files` |
| The open file or page             | `reload`, `show-source`, `rotate-left`, `rotate-right`, `find-in-page`, `open-location`, `open-in-browser`                          |
| The files selected in the sidebar | `new-page`, `new-folder`, `import`, `rename`, `compress`, `duplicate`, `share`, `reveal`, `trash`                                   |
| Northroom                         | `change-folder`, `connect-device`, `connect-over-ssh`, `stay-reachable`, `check-for-updates`, `quit`                                |

## Appearance

`appearance` holds the theme and what you changed of it.

- `theme` is `light`, `dark` or `system`. With `system`, `"followDay": true` goes by the sun.
- `skin` is the theme's id, such as `ronin`.
- `changes` holds your changes to a theme by its id, for `light` and `dark`: `accent`, `cta`,
  `background`, `foreground`, `needsYou`, `finished`, `working` and `idle` as `#RRGGBB`, and
  `contrast` from 0 to 100. For both, `picture` is how much of the theme's picture shows, from 0
  to 100.
- `rotate` is `collection` or `all`, for a new theme each day.
- `"playGif": false` stills the themes that move.
- `textSize` is 80, 90, 100, 110, 125, 150, 175 or 200 per cent.
- `font` and `codeFont` name fonts on this computer.

[Skins](skins.md) says how to make a theme.

## The rest

- `agents` lists commands a new session can start with, flags included, besides the agents found on
  this computer. Northroom asks you before it first runs one. `agents_hidden` takes agents off that
  menu.
- `drive` is the folder Northroom shows. A change applies the next time it opens.
