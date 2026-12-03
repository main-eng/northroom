# Decisions

Decisions the code can't explain by itself. Code cites them as `ADR-NNNN`.
Change one only with evidence (a measurement, a failing case or a simpler design), and update
this file in the same change. Don't retry a rejected option without evidence that answers the
reason it was rejected.

## ADR-0001: One Rust core decides; one GPUI shell draws, on all three systems

- Every rule lives in the core. A rule found in the shell moves to the core.
- Web views are only for live HTML and 3D model stills. Never for the tree, settings, the editor, menus or the terminal.
- The terminal is drawn by the shell like every other view, in GPUI's frame: the core hands it a frame of what to draw (`terminal::frame`, in Northroom's own types) and the emulator library stays behind `terminal::engine`. The grid and the process are resized at most once a frame, and only when a whole cell is gained or lost.
- English only. A language ships complete or not at all.
- No screenshot-comparison tests. They cost more to keep than they caught.
- **Why:** native is faster, leaner and smoother than a browser shell. A shell with no logic keeps the toolkit replaceable.
- **Rejected:**
  - Electron: the largest start-up and memory cost.
  - A native shell per OS: every view built three times.
  - GPUI `surface` for video: a second GPU device, a per-frame UI wait, no HDR.
  - A GPUI fork or patched copies of its crates: every move to a newer GPUI meant re-applying them across three renderers. GPUI and the emulator library are used as published, and the interface changes to fit what they draw (a menu or dialog appears without a fade). The one exception is a proven bug with a fix of a few lines, kept as a copy of that one crate and not sent upstream: `gpui_wgpu`'s glyph offset at 2x on Linux.
  - A terminal renderer of its own behind a hole in GPUI's frame: the two fell out of step while resizing or moving, so text flickered.

## ADR-0002: Work is ordinary files in one local folder

- Store nothing about the drive's files: no catalog, tags, colours, manual order or usage. Ids come from device and inode, in memory only. Only view state is kept.
- List every file except `.DS_Store`. No allowlist, no conversion, no starter files. New abilities arrive as new file kinds.
- Nothing is overwritten or deleted for good. With no system trash, delete refuses.
- One person, one drive. No teams, no search index.
- **Why:** plain files work with every agent and tool. Anything stored beside them drifts when an agent changes them. Holding no content means nothing to sell, secure or delete.
- **Rejected:**
  - A catalog beside the drive: it drifts.
  - Hosted storage: quotas, deletion, and files leave the computer.
  - An app-owned store or custom formats: the folder stops being the truth, and models don't know the format.
  - A Changes tab that listed and diffed what the terminals changed, with a snapshot store in the app's data folder: built, then removed on 2026-11-26 because the owner found it wasn't needed.

## ADR-0003: No authoring format of our own; agents use their own tools

- Northroom is a workspace. It shows what agents make; it has no timeline, film or layer format.
- **Why:** agents can't use a format they never saw in training. Open tools (Remotion, FFmpeg, HTML) improve without us.
- **Rejected:**
  - A folder of timed HTML pages the app plays and exports: only agents taught the format could use it.
  - A native layer format: agents write it worse than code.
  - Timeline or keyframe controls: a second way to make the agent's edits.
  - Server rendering: media leaves the computer.

## ADR-0004: Media goes through the system's codecs; nothing is bundled

- No FFmpeg. One decode path per system, no fallback.
- **Why:** system decoders are hardware-accelerated, licensed and kept current. Direct use matched a library decode frame for frame and ran several times faster than FFmpeg's wrapper. Our own resampler makes sound identical on every system.
- **Rejected:**
  - Bundled FFmpeg: GPL and size. Linux FFmpeg has no stable interface.
  - FFmpeg wrapping platform decoders: several times slower.
  - The platform reader's decode and resample: on the Mac it fails on some H.264 and AV1 streams, and its audio lags.
  - A fallback decoder: it hides wrong frames.

## ADR-0005: People bring their own agent

- No built-in assistant, skills, models or MCP server.
- Never pass on the app's environment (on Windows the emulator library adds the app's variables the fresh environment does not name, as other terminals do), read agent credentials, edit agent settings, or write into PATH or folders.
- A session is what a person works in, not a file they manage (2026-11-29). ⌘N, the title bar's new-session button and a folder's New session start one in the folder on screen or the folder clicked, with what the person started last: the agent they last started in any session (its name and the flags that carry over, never its prompt), or the row they last chose. The shell runs it before its first prompt, after reading the person's profile, so the agent shows and not a prompt with a command typed at it; the shell is theirs again when the agent ends. A shell not known to run a command and stay (anything but zsh, bash, fish and PowerShell) has it typed and entered at its prompt. Nothing about it is kept with the session.
- A right click on the new-session button lists what a session can start with, and so does a plain press before anything was started: the known agents installed on this computer (found on the search path the person's shell reports), each by its plain command, the person's own commands from the settings file's `agents` key (ADR-0014), and a plain terminal. An agent is the command that starts it (2026-11-30): each row shows its command as typed, and two rows are the same only when their commands are, so one agent can be listed with different flags, and an agent Northroom has never heard of, or one run on a local model, is used the day the person writes its command down. Choosing one starts it and makes it what the next plain press starts. The menu edits that key too: the X on a highlighted row takes its command off, and a known agent's plain command goes into `agents_hidden`, since it would list again by being installed; Add Agent… asks for a command and adds it as a row, showing a hidden one again. A command the person typed there runs without the question below.
- A command from the settings file runs only once the person has said so: the first start of one asks, naming its program and showing the command whole, and it is then kept as approved in the app's own folder, to the letter. The person's agent edits that file, so without the question an agent, or a page it read, could change what every later session runs.
- A session is not a file and nothing is written into the person's folders for one (2026-11-29). The open sessions are a list in the drive's app data (`sessions.json`): each has an id of its own and the folder its shell runs in. They come back at the next launch, each agent opening its conversation again. Only the person ends a session, by its X or End Session (2026-11-29): closing its tab, quitting, or its agent or shell exiting leaves it on the list, and only an ended session is off it. The `.nterm` files earlier versions wrote are read no longer and list as files like any other, for the person to delete.
- The sidebar has one sessions list under the tree (ADR-0018): every open session in the drive, the ones that need the person first, each row the mark and activity a tab shows and what the session is called. A session is called the same in its row, its tab, the sessions menu and a notice: the task it reports, else the name the person gave its terminal file, else its agent's name, else the terminal word. The row under the pointer shows its terminal's last lines beside the list, as a row of the sessions menu does. A press shows the session beside the sidebar in the tab in use, in place of what that showed, which Back returns to; and the X on the row under the pointer ends it, asking first while it is working or waiting. A right click offers Open in New Tab and End Session. Command-click and Shift-click select several rows, as in the tree, and a right click on them offers End N Sessions, which asks once while any of them is working or waiting. With no session open there is no list.
- The sessions menu lists the running agents by what they need, then Recent, the last conversations that are not running. Choosing a recent one starts a session in its folder and resumes it. A conversation that never named a task is not kept, since rows that all read as the agent's name cannot be told apart. A row's X leaves the menu open, read again without the row. It has no entry that starts a session: the button beside it does that. The command palette finds a running session by its task or folder.
- A session that needs the person shows what it asks on its row, and a highlighted row shows beside the menu what its agent said as its last turn ended, or the terminal's last lines while the agent works and for any other program. Northroom never answers an agent for the person.
- Known limits: the sessions menu's Recent lists only conversations whose id the agent reported in a session here, which today is Claude Code through the plugin. What a session asks is known from the plugin or a notification; other agents show their folder as before.
- Known limits: Claude Code older than 2.1.280 ignores the plugin. Codex shows approvals only through OSC 9. Codex can't be hooked without editing its config (no environment-only hooks or `notify`), so what it is doing is read from its title and notifications only. Agents inside tmux or ssh aren't seen.
- **Why:** people already pay for their agent. The terminal works for every vendor; not every agent speaks MCP. Bundled models freeze at release.
- **Rejected:**
  - A built-in assistant or vendor-SDK chat: our cost, plus vendor approval.
  - Bundled models: a runtime, a download and a licence per platform.
  - Skills or instruction files in folders: copies that go stale.
  - Northroom-only command-line tools or a local MCP server: they drift from the files.
  - Split panes and side panels: layouts to maintain. A sessions sidebar was rejected here too, for hiding waiting sessions; that was reversed on 2026-11-29, since a list that puts the waiting ones first and is always in view hides them less than a menu behind a button, and a file to make, name and find is a worse handle on a session than its row.
  - Bringing one agent's conversation into another agent: converting one vendor's undocumented format into another's breaks whenever either changes.
  - Listing a folder's past conversations under its sessions, read from each agent's own store (removed 2026-11-29): muted rows read as broken sessions, a press on one started a session where the person expected one to show, and the list grew with conversations they had not kept. A session now stays until the person ends it, so the list holds what they chose to keep.
  - Ending a session when its tab closed with only its shell left: the person lost a session they had not ended.
  - Typing the agent's command and leaving Return to the person: a second step every time, to run the command they ran last.
  - A box that takes the task and starts the agent with it: a chat window under another name.
  - No list of agents to pick from, only the one started last (the rule until 2026-11-29): a person who uses two agents had to type the other's name, and a new person whose agent was not the last one started got a bare shell.
  - A screen for adding an agent or setting its flags: the settings file already is one, and the person's agent can write it. Add Agent… is one field in a dialog, not a screen.
  - A name for each agent beside its command (the rule until 2026-11-30): a second thing to type, and since a row was known by its name, adding a known agent with new flags replaced its row without saying so, and one agent could not be listed twice.
  - Each row showing the command under its name: the name says what it starts, and two lines a row doubled the menu.
  - Running the settings file's commands unasked, or asking every time: the first lets a file edit run anything, the second is a click on every session.
  - Allow and Deny buttons on a waiting row: keys pressed in the person's agent for a command they have not read, and each agent draws its questions differently.
  - Keeping every ended terminal as a file named by its task: folders fill with terminal files.
  - A file under each session, hidden from the folder's list: Finder, git and agents still see it, an ended one fills the Trash, and a crash leaves it behind.

## ADR-0006: Production is a static site and GitHub releases

- The website is static files on Cloudflare, in the private repo `main-eng/northroom-web`. The private repo `main-eng/northroom-infra` declares its DNS in Terraform.
- The app's installers and update files are this repository's GitHub releases. The download page asks GitHub's API for the latest release.
- The app reads its update feed at `api.northroom.com/api/download/update`, which a Cloudflare rule redirects to `releases/latest/download`. Every address built into the app is on `northroom.com`: an installed app can't be changed, a redirect can.
- Nothing runs on push. Releases go out by hand from `master`.
- Dashboards are read-only. Secret values never enter Terraform state.
- **Why:** a public repository has nothing to guard, so nothing needs to stand between people and the release files. No backend is cheaper and safer than a small one.
- **Rejected:**
  - A download server: only needed when releases are private.
  - GitHub's address built into the app (1.3.0 only): moving or closing the repository would end updates for every installed copy.
  - Serverless functions: queues, a pooler and cron, and their limits shape the code.
  - A staging environment: nothing to stage.

## ADR-0007: Northroom keeps no data

- No database and no backend.
- **Why:** a database is the costliest part to run and secure.
- **Rejected:**
  - A database for feedback or counts: email and download counts cover it.

## ADR-0008: No accounts

- **Why:** sign-in is where people leave, and data never collected can't leak.
- **Rejected:**
  - Email or Google sign-in: nothing to protect.
  - Accounts to meter free generation: unbounded cost, and it invites duplicate accounts.
  - An install id: it tracks people who never agreed to it.

## ADR-0009: Free, and generates nothing

- **Why:** usage costs grow with users and nobody pays them. The agent already picks the model. Billing code is the hardest to keep correct.
- **Rejected:**
  - A prepaid balance: needs accounts and a database.
  - Free hosted generation: anyone can spend it.
  - People's API keys in the app: that rebuilds the agent.
  - Subscriptions: they charge loyal users most, and their rules breed bugs.

## ADR-0010: Updates install only what the app's own signer signed

- Install only if three checks pass: the SHA-512 matches the feed, the signing key matches the running app's (the key, not the certificate name), and the signed version equals the offered version.
- Publishing is the owner's manual step. Scripts never upload.
- The app takes only the newest `v<version>` release, so a release holds every platform's files. Each version must be higher than the last.
- Never open a release build from its output folder: it has the installed app's bundle id.
- Mac: always sign with the same Apple team. A notarytool 403 "required agreement is missing" means accepting the Developer Program agreement, not replacing the certificate.
- Windows: a renewed certificate needs a dual-signed release before the old one expires. An unsigned release needs the owner's explicit request, passing CI install and SHA checks, a download labelled "unsigned, manual updates", and no published channel file.
- Linux: keep an offline backup of the minisign key, or installed apps can never update in place.
- **Why:** each check closes a gap. A certificate with the same name and a new key is a different signer. The version check stops older builds being replayed. A manual publish prevents accidental releases.
- **Rejected:**
  - MSIX: needs a trusted certificate, and its virtual filesystem breaks terminals.
  - Per-user MSI: can't update in place.
  - NSIS: Inno has a per-user mode and signing built in.
  - A `.deb` with no repository: can't update itself.
  - Publishing from CI: one wrong tag reaches everyone.

## ADR-0011: Our own code, typed at the edges, held by gates without exceptions

- One path: delete a replaced part in the same change. No readers for old formats. Old saved work may break; preferences fall back field by field.
- Outside contracts aren't legacy.
- Every dependency states its reason. Crypto and codecs stay dependencies.
- Every Rust function stays at cognitive complexity 10 or below (`tools/cognitive-complexity`).
- No lint baseline. A new lint rule means fixing every finding first.
- **Why:** a dependency is code nobody here chose. Two paths drift apart. Baselines only grow. Timing tests are noise.
- **Rejected:**
  - Patching modules in tests: that tests the patch.
  - `develop` and `staging` branches: they drift.
  - Split repositories: a change across programs stops being one commit.

## ADR-0012: No staff tools

- **Why:** a privileged production tool is only worth its risk when there is something to operate.
- **Rejected:**
  - A staff portal: a privileged surface for one operator.

## ADR-0013: Glyphs are Lucide icons, drawn at the weight of Inter

- **Why:** a 1.5/24 stroke at 14–16 pt matches Inter's stems at 13 pt. Filled variants are a second icon to learn. Changing the typeface means re-checking the weight.
- **Rejected:**
  - Phosphor: too faint.
  - Solar: too heavy.
  - SF Symbols: Apple-only licence.

## ADR-0014: Settings are one file people and their agents edit

- A `drive` change applies at the next start.
- Its `agents` key lists what a new session can start with beside the known agents, each a command with its flags, and `agents_hidden` the known agents' commands taken off the menu (ADR-0005). The new-session menu writes it too. A command from it is asked about once before it first runs.
- **Why:** an agent can change settings by editing a file.
- **Rejected:**
  - A file per area: nobody knew where to look.
  - Applying a drive change at once: it kills the editing agent's terminal mid-turn.

## ADR-0015: Northroom draws every file itself

- Every kind of file opens inside Northroom, drawn by its own code, the same on all three systems. Nothing is handed to another application.
- The core reads each format into Northroom's own types and the shell draws them (ADR-0001). Formats that share a container share its reader: `package` (zip and XML) serves Office and OpenDocument files, `compound` serves Office 97–2003. Documents and slides become a `deck` of pages, spreadsheets, contacts, events and zip archives (their contents, listed from the archive's index) a table, 3D files a `.glb` the still renderer draws, and fonts a specimen drawn from their own outlines.
- A view shows a file; it does not edit it. It reads right: the same words, numbers, pictures and positions, not a copy of another program's line breaks.
- Nothing goes to Quick Look. It was a stopgap while formats gained views, and it was removed when the last one did. A new kind of file gets its own view or shows its details.
- PDF is drawn by the core's own renderer (`pdf`): it reads the file's objects, fonts and colour, and rasterizes each page's marks into layers off the UI thread. A plain JPEG on a page stays with the system's decoder, as other media does (ADR-0004), cut to a rectangular clip; a JPEG that is see-through, masked, turned or clipped to a shape, and every JPEG 2000, JBIG2 and CCITT fax picture (scanned pages), is decoded in the core, with the hayro project's JPEG 2000 and JBIG2 decoders and the `fax` crate's code tables, since not every system has decoders for them. A PDF's text can be selected, copied and found, its links followed (web and mail addresses, and pages), and a locked PDF asks for its password, kept in memory for the session only. Form fields show what was filled in but take no typing: a view does not edit.
- A reader works from the format's specification or its reference implementation, and is checked against files another program wrote.
- **Why:** off the Mac a file without a view only shows its details, and on the Mac Quick Look draws a picture the app can't select from, search or keep the same across systems.
- **Rejected:**
  - Quick Look for good: Mac only, read as a picture.
  - Opening the file in its own application: the person leaves Northroom, and needs that application.
  - Converting to HTML for the web view: ADR-0001 keeps web views to live pages.
  - PDFKit on the Mac and the web view elsewhere for PDF: two renderers that drew differently, neither of them ours.
  - A bundled PDF library (PDFium, MuPDF): a C dependency to build on three systems, and MuPDF's AGPL licence.
  - A bundled office suite: its size, its licence and its release cycle.

## ADR-0016: A paired phone reaches the sessions over a link that needs no server of ours

- A phone, or any device, pairs with this computer by reading a QR code off its screen, then lists the running sessions, watches one terminal and types into it, starts a terminal, and browses the drive and opens its files. The terminals, the files and the agents stay on this computer; the phone is a second screen and keyboard. The person still brings their own agent (ADR-0005), and nothing is stored anywhere else (ADR-0007).
- No account (ADR-0008): each side is known by a key it made itself. The pairing code works once, for five minutes. The computer's key and its paired devices are one file in the app's folder that only the person can read.
- The connection is the `northroom-link` crate, the one place that names the networking library (iroh), as `terminal::engine` is for the emulator. The messages are JSON and written down for other people's devices and hosts (`docs/phone-link.md`); the rules are the core's (`remote`), checked without a network.
- A watched terminal is fitted to the phone's grid, so its program lays its screen out for the phone, and takes its own size back when the phone leaves.
- A file opens on the phone as the computer reads it: for a kind shown as pages or as a table, the core says what each page draws (five kinds of mark) or sends a window of rows, so the phone has one drawer and one grid and reads none of the formats (ADR-0015 holds: the core still reads every file). A picture, a film, a sound, a page and other text are sent whole and shown with the phone's own decoders, as the desktop uses its system's (ADR-0004). The phone app carries the desktop's two font files, copied in at build.
- The phone app is its own shell in Swift, in this repository. It is a device speaking the messages, not a second home for the core's rules, so ADR-0001's one shell for the three desktop systems stands.
- **Why:** sessions wait for the person while they are away from the computer. A link by key needs no sign-in and no database, and an open message set lets others build devices and hosts that work with Northroom.
- **Measured (2026-11-25, iroh 1.5):** two devices that knew only each other's key connected in 0.7 s through a public relay. The link adds 153 crates to the app's tree and changes no existing version; built alone it took 31 s and 15 MB.
- **Rejected:**
  - Our own relay protocol with everything passing through our server: every byte paid for, slower, and encryption of our own to get right.
  - Writing the direct connection (hole punching) ourselves: years of router and carrier cases.
  - Tailscale or a VPN the person installs: a second product to set up before the first use.
  - Syncing files to the phone: the sessions need this computer's terminals, not copies of its files.
  - A chat view built on one vendor's SDK: only that vendor's agent would work (ADR-0005).
  - Addresses published to a lookup service: a third party would learn which keys are online. The pairing link carries the address.

## ADR-0017: A session's shell runs under a keeper, so it outlives the app

- On macOS and Linux each session's shell runs under a keeper: a small program of its own (`northroom-keeper`, beside the app's) that opens the terminal, starts the shell on it and passes bytes between the two and the app. The app quitting, updating or crashing ends none of them: the shell and the agent in it run on, and the app that starts next joins the keepers still running and shows each session as it is, with its screen, its scrollback, what its agent is doing and asks, and its shell taking what is typed.
- Only the person ends a session (ADR-0005), and now that holds for the program too. Quitting asks nothing for a session a keeper holds, since nothing is interrupted. Ending a session ends its shell as closing its terminal does, and its keeper goes with it.
- The keeper knows nothing of Northroom: no emulator, no agents, no files. What it says and hears is a handful of lines written down in its crate (`crates/northroom-keeper/src/lib.rs`) and is an outside contract: a keeper started by one version is joined by the next, so nothing in it changes meaning. That is why an update never has to restart one.
- The app gets the terminal itself from the keeper, so it sets its size and sees which program holds it as for a shell it runs. Agents report through the terminal they run in (ADR-0005), so an agent that outlived the app keeps reporting with nothing changed.
- The keeper keeps the shell's last output for the next app to join. While an app is joined it writes the keeper a head now and then, and as it quits: the emulator's state as bytes, with the program's last reports about itself. A joining app is shown the head, then what the shell wrote since.
- Each session's socket is in the app's folder, named from its drive and its id, and only the person can open it. A check's sessions end with it unless it names a folder for keepers (`NR_KEEPERS`).
- A session whose keeper is gone at the next launch, as after the computer restarts, comes back as before: a new shell that shows its last output and opens its agent's conversation again.
- Known limits: Windows has no keepers, and its sessions end with the app. With the app quit nobody reads what an agent reports, so there are no notices and a paired phone reaches nothing until the app runs again. A shell that writes more than the keeper keeps (4 MB) with no app joined loses the oldest of it. A turn that finished before the app left shows as finished again when it returns, until it is looked at. Where the app's folder is so deep that a socket's path would not fit (103 bytes), sessions run without keepers.
- **Why:** an update, a crash or a quit cut every agent off mid-turn, and the conversation it resumed was not the work it was doing. People leave agents running for hours; an app that ends them to update itself is one they stop trusting with long work.
- **Measured (2026-12-02):** a keeper is one process of about 1 MB with one dependency (`libc`). Leaving and rejoining a session with a shell at work lost nothing in the tests (`terminal::tests`, `crates/northroom-keeper/tests`).
- **Rejected:**
  - One background Northroom with no window that runs every terminal, its activity and the phone link (as Herdr's core and tmux's server do): it holds most of the app's rules, so most releases would have to restart it, which ends the sessions it was for.
  - A keeper that only holds the terminal open while the app reads it (as iTerm2's does): with the app gone nobody reads, so an agent that writes stops until the app returns, and a crash leaves no screen to show.
  - An emulator in the keeper: the screen would be exact with no head from the app, but the keeper would change whenever the emulator did.
  - A command for people or agents to list, read or type into sessions: a Northroom-only tool (ADR-0005).
  - Asking on quit whether agents should keep running: a question on every quit, for the answer the rule already gives.
  - Sockets in the system's temporary folder: it is cleaned of what has not been used lately, and a keeper nobody can reach is an agent nobody can end.

## ADR-0018: One sidebar shows the drive

- The window has one way to see the drive: a sidebar 240 pt wide with the drive as a tree and the sessions list under it (ADR-0005). A folder opens in place under its row and closes again. The one file selected shows beside the sidebar, and a tab is named for the file or session it shows. Back and Forward walk what the tab showed.
- ⌥⌘S, or View ▸ Hide Sidebar, puts the sidebar away, kept for the next launch. The file shown then takes the whole window. With nothing shown, the window is empty.
- The tree keeps the folders of the file a tab shows open, so the row and the tab agree. A new session starts in the folder selected in the tree, else the folder the selected files share, else the drive's own. A paste, or files dropped from another app, land in the folder the selected files share, else the drive's own.
- A folder is the tree's alone: no tab shows one, and a folder's menu has no Open in New Tab.
- `view.json` keeps hidden files, the sidebar and the sessions list's share; `tabs.json` keeps each tab's file or session. Files kept by a version with folder views still load: what they say of a view, a sort or list columns is not read.
- **Why:** three views were three ways to learn, and three code paths for selection, keys, drags, menus and layout, each with its own faults. What Northroom is for is that every kind of file draws itself (ADR-0015) beside the agents working on it; how the folder is laid out is not it. A tree is the layout people know from every editor and from Finder's list.
- **Removed:** the board (cards, zoom, folder art, skimming), the list (header, sort, columns, widths, the file index's columns) and columns (Miller columns, each with its own sessions list), with the menu entries, keys, check steps and probe fields that served them. ⌘↑ does nothing in the tree.
- **Still to follow:** the website's demo (`Northroom/web/src/demo`) and the phone's file browser (ADR-0016) show the old views.
- **Rejected:**
  - Keeping the views behind a setting: the code paths stay, and nobody is served by a choice they must first understand.
  - A sidebar button in the title bar: one more control in a row kept for the tabs; the menu and ⌥⌘S are enough.
  - A tab that shows a folder: it would need a folder view again.

## Design rules

- Monochrome chrome: accents use the text colour. Hue only comes from the person's choice. Red means loss.
- No pure white or black. Borders are the text colour at 10%. Hover and press overlays are 8% and 12%.
- Three text tiers, never four. Meet contrast by moving the colour, not with a warning.
- Corners: chrome square, controls 6, surfaces 10 or 14, cards 12. Shadows only on floating things.
- The title bar is one 42 px row with an empty middle for dragging. A side pane takes at most an equal share of its row.
- Toolbars fold overflow into a More menu. No warning banners. Deleting a named thing asks first.
- `parse_x` decodes, `validate_x` checks, `normalize_x` maps a T to a T.

## Open

- **Phone link (ADR-0016).** Built: pairing by QR code, the sessions list (shells at their prompt too), a full-screen terminal typed into directly with scrolling, starting a terminal, browsing the drive, and opening files (pages, tables, pictures, film and sound, pages and text, SVG and HTML). Checked end to end in the simulator against the running app, and by the owner on an iPhone on the home network. Not yet tried: a connection from outside the home network, and on any phone the SVG and HTML view and the "can't play" message. Northroom > Forget Device lists what is paired and forgets one once confirmed. One computer also reaches another (2026-11-27): Connect Device… on each, the link copied from one and pasted into the other, then the other's sessions are in the sessions menu and open as terminals that follow them byte for byte (`remote::reach`, `docs/phone-link.md`). Checked with two copies of the app on one Mac; not yet tried with a Windows computer as either side, or across networks. Left for it: the other computer's folders and files in the window, ending a far session from here, its agent and activity on the tab, and a bound on output queued for a slow link. Still to build: selecting and finding text in a document; a password prompt for a locked PDF; film kinds the phone's system can't play (Matroska, WebM, Ogg, Opus) and playing a film before it has all arrived; 3D models. To decide: which relays ship as the default. iroh's public relays are not meant for production, and a relay of our own is a server (ADR-0006).
- **What a terminal's row could do (2026-11-29).** No file is a terminal now, so no row is one. Still in the code and reached by nothing: terminals selected together opening side by side in one tab (`Opened::together`, `window::tiles`, the shell's tiled screen), and files dropped on a terminal's row handed to its program as references (`NrDropPlace::Terminal`, `takes_references`). To decide for each: bring it back for a session's row in the sidebar's sessions list, or delete it. Dropping files on the terminal's own view still hands them over.
- **Cloud cleanup.** Done on 2026-11-21 except the download Worker (`northroom-server`), its container and its one secret, which go once GitHub releases serve downloads. Then apply `northroom-infra`; its first apply turns on the www redirect, firewall and rate limit.
- **Decide what makes Northroom 10x better** before the next release.
