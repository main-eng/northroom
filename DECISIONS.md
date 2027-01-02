# Decisions

Decisions the code can't explain by itself, a file for each in [docs/decisions](docs/decisions).
Code cites them as `ADR-NNNN`, the file's number. A file says what holds now: the rule, why in a
line, and what was turned down. How it came about is in Git's history.

Change one only with evidence (a measurement, a failing case or a simpler design), and update its
file in the same change. Before trying something again, search the folder for it: a rejected option
needs evidence that answers the reason it was rejected. What is still to do is in
[open.md](docs/decisions/open.md).

- [ADR-0001](docs/decisions/0001-one-core-one-shell.md): One Rust core decides; one GPUI shell
  draws, on all three systems
- [ADR-0002](docs/decisions/0002-ordinary-files-in-one-folder.md): Work is ordinary files in one
  local folder
- [ADR-0003](docs/decisions/0003-no-format-of-our-own.md): No authoring format of our own; agents
  use their own tools
- [ADR-0004](docs/decisions/0004-system-codecs.md): Media goes through the system's codecs; nothing
  is bundled
- [ADR-0005](docs/decisions/0005-people-bring-their-agent.md): People bring their own agent
- [ADR-0006](docs/decisions/0006-static-site-and-releases.md): Production is a static site and
  GitHub releases
- [ADR-0007](docs/decisions/0007-no-data.md): Northroom keeps no data
- [ADR-0008](docs/decisions/0008-no-accounts.md): No accounts
- [ADR-0009](docs/decisions/0009-free-generates-nothing.md): Free, and generates nothing
- [ADR-0010](docs/decisions/0010-signed-updates.md): Updates install only what the app's own signer
  signed
- [ADR-0011](docs/decisions/0011-own-code-and-gates.md): Our own code, typed at the edges, held by
  gates without exceptions
- [ADR-0012](docs/decisions/0012-no-staff-tools.md): No staff tools
- [ADR-0013](docs/decisions/0013-icons.md): Glyphs are Lucide icons, drawn at the weight of Inter
- [ADR-0014](docs/decisions/0014-settings-file.md): Settings are one file people and their agents
  edit
- [ADR-0015](docs/decisions/0015-draws-every-file.md): Northroom draws every file itself
- [ADR-0016](docs/decisions/0016-paired-phone.md): A paired phone reaches the sessions over a link
  that needs no server of ours
- [ADR-0017](docs/decisions/0017-keeper.md): A session's shell runs under a keeper, so it outlives
  the app
- [ADR-0018](docs/decisions/0018-one-sidebar.md): One sidebar shows the drive
- [ADR-0019](docs/decisions/0019-no-window-and-ssh.md): A computer nobody sits at runs Northroom
  with no window, reached through SSH
- [ADR-0020](docs/decisions/0020-conversation.md): A session whose agent the app runs shows as a
  conversation
- [ADR-0021](docs/decisions/0021-bridge-and-protocol.md): The app runs a session's agent through a
  bridge that speaks the Agent Client Protocol
- [ADR-0022](docs/decisions/0022-dictation.md): What the person says is written down on their own
  computer, by a scribe the app starts
- [ADR-0023](docs/decisions/0023-agents-an-agent-starts.md): The agents an agent starts show where
  it started them, and each opens to its own log
- [ADR-0024](docs/decisions/0024-files-other-programs-open.md): A file another program opens waits
  in its tab until the person goes to it
- [ADR-0025](docs/decisions/0025-command-palette.md): The command palette finds anything by name,
  the drive's files and folders too
- [ADR-0026](docs/decisions/0026-tray-of-agents.md): The agents an agent starts work in a tray over
  the message box, and none of them opens
- [ADR-0027](docs/decisions/0027-skins.md): A skin changes everything the window shows and nothing
  of where it is
- [ADR-0028](docs/decisions/0028-web-tab.md): A web tab shows a page from the web, sealed from the
  drive and the app
- [ADR-0029](docs/decisions/0029-widgets-on-home.md): Pin a live page to the empty tab
- [ADR-0030](docs/decisions/0030-agents-know-northroom.md): An agent is told it is in Northroom, and
  shows, pins and arranges what it made
- [ADR-0031](docs/decisions/0031-text-of-any-size.md): A text file of any size opens, read a piece
  at a time
- [ADR-0032](docs/decisions/0032-another-computers-drive.md): The window shows another computer's
  drive as its own, drawn here from what that computer says
- [ADR-0033](docs/decisions/0033-pages-that-break.md): A page that breaks says so, with an agent to
  fix it, and nothing handed to the app is dropped
- [ADR-0034](docs/decisions/0034-first-run.md): The first run is a game's title screen: a theme, the
  AIs, a folder, and a first message
- [ADR-0035](docs/decisions/0035-voice-call.md): An agent is talked with by its maker's own voice,
  from the phone, where its maker lets another program use it
- [ADR-0036](docs/decisions/0036-one-set-of-devices.md): A person's devices are one set, paired once
- [ADR-0037](docs/decisions/0037-company-rules.md): Whoever runs a computer sets rules there that
  the person can't change
- [ADR-0038](docs/decisions/0038-widget-undo.md): A widget goes back to how it was
- [ADR-0039](docs/decisions/0039-shared-tabs.md): A drive's tabs are the same on every computer that
  shows it

## Design rules

- Monochrome chrome: accents use the text colour. Hue only comes from the person's choice, a
  session's state colours from the skin (ADR-0027), and a file's own: a chart's data (ADR-0015). Red
  means loss.
- No pure white or black. Borders are the text colour at 10%. Hover and press overlays are 8% and
  12%.
- Three text tiers, never four. Meet contrast by moving the colour, not with a warning.
- Corners: chrome square, controls 6, surfaces 10 or 14, cards 12. Shadows only on floating things.
- The title bar is one 42 px row with an empty middle for dragging. A side pane takes at most an
  equal share of its row.
- Toolbars fold overflow into a More menu. No warning banners. Deleting a named thing asks first.
- `parse_x` decodes, `validate_x` checks, `normalize_x` maps a T to a T.
