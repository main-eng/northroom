# ADR-0014: Settings are one file people and their agents edit

- The `icons` key groups personal choices by absolute workspace root. Each workspace has `items`
  keyed by relative path and `defaults` keyed by lowercase extension including the dot, `folder` or
  `file` for extensionless files. Values are glyph names from ADR-0013. Resolution starts at the
  item, then its type, then the shipped icon rules and the usual glyph or thumbnail. A reset removes
  a choice so changes to the underlying default reach everyone who inherits it. The sidebar and tabs
  share these choices. The workspace itself has no icon of its own (2026-12-21): a choice kept for
  `.` by a version that offered one is not read. Moves inside Northroom carry the paths with them,
  including descendants and undo. External renames leave choices at the former path.
- `appearance` holds what the person chose and changed, never a copy of what a theme says: `skin`,
  `changes` by theme, `followDay` (ADR-0027, 2026-12-23). An agent that changes a colour writes it
  under `changes.<theme>.<light|dark>`, and taking the line out gives the theme's own back.
- A `drive` change applies at the next start.
- How large the app is drawn is the person's, whatever the theme (`appearance.textSize`, in per
  cent, 2026-12-23). ⌘+ and ⌘− go through eight steps from 80 to 200, ⌘0 goes back to 100, and
  Settings ▸ Appearance ▸ Customize has a Size row; with a web tab in front the keys are the page's
  (ADR-0028). The whole window grows, not its letters alone, as a page does in a browser: every
  layout keeps its points, and GPUI is told the window is that much smaller and its pixels that much
  closer (`kit::zoom`, over GPUI's own `Platform` and `PlatformWindow`), so words, glyphs, rows and
  fields stay in proportion, are drawn sharp at every size, and no screen has a second layout to
  look after. Drawn is the largest step up to the chosen one that leaves layouts 720 by 450 points,
  less in a small window; the choice is kept and comes back as the window grows
  (`window::text_size`). The system's own views (a web page, a film) are placed in the system's
  points, and the Mac's window buttons, which it draws at one size, stay in the middle of the title
  bar.
  - **Rejected:** scaling the type alone (every row, field and button is as tall as its words at one
    size, so each would need its own rule); settings for row spacing, corners and scroll bars (each
    is a look nobody has checked with the others, and a theme carries the look whole).
- The app's own commands have their shortcuts from its `keys` key (2026-12-28, `menus::shortcuts`):
  each command by a name (`search`, `new-session`, `sidebar`; `docs/settings.md` lists the 52) and
  the keys as people write them, `ctrl+p`. They are set in the one place that describes the menus,
  so the menu bar, the drawn menus, search and a press all have the new ones, on each system, as
  soon as the file is saved. What is left out keeps its own, an empty one has none, and keys given
  to one command are taken from the one that came with them. What can't be used (no such command, no
  such keys, keys two commands are given, keys of the Edit menu) is said in a notice, and the rest
  still applies; so is a file that is not valid JSON, with the line. The person is the owner,
  2026-12-28: "Is there a binding json people can edit if they want", "or ais", then "I feel like
  most stuff should be editable like herdr". Copied: herdr's `[keys]` table in the one settings
  file.
  - **Rejected:** the keys that edit text, which every field on each system has. Function keys and
    keys with a name (Return, the arrows): a menu's shortcut is one character (`Shortcut`), and
    nobody has asked for one. Shift with a digit or a sign: Windows and macOS tell of it by what the
    keyboard types, which differs by country.
  - **A person sets them in Settings ▸ Shortcuts** (2026-12-31, `menus::shortcuts::page`), which
    Keyboard Shortcuts… opens. Until then that item wrote every command into the file and opened it
    in Notepad or TextEdit, and a screen was turned down here as 52 rows for what is set once. The
    owner reversed it: "It should have a interface. The file is more for AI's to be able to edit."
    Every command there is on this system stands on one sheet in six groups, two columns where there
    is room, with its keys on a cap. A press on the cap asks for keys and the next ones pressed are
    the command's, at once, with no Save; Delete is none, Escape or a press elsewhere leaves them,
    and Reset stands beside what was changed. Keys another command has are pressed twice: the first
    press says which command has them, since that one loses them. A key held down counts once
    (`kit::keys::repeats`). The page writes the file's `keys` and keeps nothing itself, so an
    agent's edit shows on the open page. Settings' two pages are named in the title's place, the one
    shown lit.
    - **Looked at as pictures and rejected:** one long list with a search field (VS Code's), four
      windows tall for what fits in little more than one; a drawn keyboard with the used keys lit,
      which shows one set of held keys at a time and has no place for the commands without any;
      setting them in search, which leaves nowhere to see what there is; a sidebar in Settings, a
      column for two names.
    - **Left out:** a button that opens the file, Reset all, and a search field, since the sheet is
      short.
  - **Not taken from herdr:** plugins, which run others' code with all the person can reach, and
    settings for the layout; a theme and the widgets already change how the app looks, and an agent
    makes both.
- The window has a button for the app's menu, on every system, at the end of the sidebar's foot
  (2026-12-28, moved there from the right of the title bar 2026-12-29, ADR-0018; `menus::app`,
  `Glyph::Menu`). It opens Settings…, Keyboard Shortcuts…, the other items of the app's own menu,
  then the File, View and Help menus, each a submenu, and last the update item and Quit. It is made
  from the menu bar's description, so an item is written once. **Why:** the owner: "How will users
  open settings on windows if the only way to open it is the titlebar." Only a Mac draws the menu
  bar; on Windows and Linux nothing in sight led to Settings, nor to New page, Rename or Change Icon
  but a right click, which ADR-0005 forbids. Chrome, Edge and Firefox have such a button. A Mac has
  it too, though its menu bar says the same: the systems look alike (ADR-0001), as those browsers
  do, and in full screen the menu bar is away. **Left out:** the Edit menu, which every text has
  under a right click and by keys everybody knows; the Window menu, which the window's own buttons
  are; and what only a Mac does (Services, Hide). **Rejected:** a gear that opens Settings alone,
  since the other items would still be out of sight; the button on Windows and Linux only, a
  difference between the systems; and a menu bar drawn in the window there, a second row over every
  screen.
- Its `agents` key lists what a new session can start with beside the known agents, each a command
  with its flags, and `agents_hidden` the known agents' commands taken off the menu (ADR-0005). The
  new-session menu writes it too. A command from it that is more than a known agent's name is asked
  about once before it first runs.
- **Why:** an agent can change settings by editing a file.
- **Rejected:**
  - A file per area: nobody knew where to look.
  - Applying a drive change at once: it kills the editing agent's terminal mid-turn.
