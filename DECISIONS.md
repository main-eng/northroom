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
- A space is a folder at the top of the drive shown alone, as Herdr's workspace is a project folder: the tree lists it in the drive's place, new sessions start in it, and each space has the tabs left open in it. Sessions of every space stay listed and none ends on a change of space. `view.json` keeps the space shown and `tabs.json` each space's tabs, by path. The switcher is in the title bar, as Zed's project picker is, since a space decides the tabs as well as the tree and it must work with the sidebar hidden; its keys are ⌘ with a digit, as Slack's are for workspaces, because Control with a digit types in a terminal. Separate drives as spaces were rejected: the core holds one open drive, and folders of one drive need nothing new stored.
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
- A session is what a person works in, not a file they manage (2026-11-29). ⌘N, the sessions list's New session row and a folder's New session start one in the folder on screen or the folder clicked, with what the person started last: the agent they last started in any session (its name and the flags that carry over, never its prompt), or the row they last chose. The shell runs it before its first prompt, after reading the person's profile, so the agent shows and not a prompt with a command typed at it; the shell is theirs again when the agent ends. A shell not known to run a command and stay (anything but zsh, bash, fish and PowerShell) has it typed and entered at its prompt. Nothing about it is kept with the session.
- A right click on the New session row lists what a session can start with, and so does a plain press before anything was started: the known agents installed on this computer (found on the search path the person's shell reports), each by its plain command, the person's own commands from the settings file's `agents` key (ADR-0014), and a plain terminal. An agent is the command that starts it (2026-11-30): each row shows its command as typed, and two rows are the same only when their commands are, so one agent can be listed with different flags, and an agent Northroom has never heard of, or one run on a local model, is used the day the person writes its command down. Choosing one starts it and makes it what the next plain press starts. The menu edits that key too: the X on a highlighted row takes its command off, and a known agent's plain command goes into `agents_hidden`, since it would list again by being installed; Add Agent… asks for a command and adds it as a row, showing a hidden one again. A command the person typed there runs without the question below.
- A command from the settings file runs only once the person has said so: the first start of one asks, naming its program and showing the command whole, and it is then kept as approved in the app's own folder, to the letter. The person's agent edits that file, so without the question an agent, or a page it read, could change what every later session runs.
- A session is not a file and nothing is written into the person's folders for one (2026-11-29). The open sessions are a list in the drive's app data (`sessions.json`): each has an id of its own and the folder its shell runs in. They come back at the next launch, each agent opening its conversation again. Only the person ends a session, by its X or End Session (2026-11-29): closing its tab, quitting, or its agent or shell exiting leaves it on the list, and only an ended session is off it. The `.nterm` files earlier versions wrote are read no longer and list as files like any other, for the person to delete.
- The sidebar has one sessions list under the tree (ADR-0018): every open session in the drive, the ones that need the person first, each row the mark and activity a tab shows and what the session is called. A session is called the same in its row, its tab and a notice: the task it reports, else the name the person gave its terminal file, else its agent's name, else the terminal word. The row under the pointer shows its terminal's last lines beside the list. A press shows the session beside the sidebar in the tab in use, in place of what that showed, which Back returns to; and the X on the row under the pointer ends it, asking first while it is working or waiting. A right click offers Open in New Tab and End Session. Command-click and Shift-click select several rows, as in the tree, and a right click on them offers End N Sessions, which asks once while any of them is working or waiting. With no session open there is no list.
- The sessions list holds everything about sessions, with nothing to open first (2026-12-03). Its first row, New session, starts one; then come the open sessions, then Recent, the last conversations that are not running, then each paired computer under its name. Choosing a recent one starts a session in its folder and resumes it; the row under the pointer shows beside the list where it ran and when it was last seen, and its X forgets it. A conversation that never named a task is not kept, since rows that all read as the agent's name cannot be told apart. The title bar has no session buttons: the sessions button, its menu and its "2 need you" pill are gone, and the new-session button is the list's first row. The list's order, each row's mark, the Dock's count and the notices already say which sessions wait, and a menu was one press between the person and their sessions. With the sidebar hidden, ⌘N still starts one. The command palette finds a running session by its task or folder.
- A notice of a session that needs the person says what it asks, and the row under the pointer shows beside the list what its agent said as its last turn ended, or the terminal's last lines while the agent works and for any other program. Northroom never answers an agent for the person.
- Known limits: the sessions list's Recent lists only conversations whose id the agent reported in a session here, which today is Claude Code through the plugin. What a session asks is known from the plugin or a notification; other agents show their folder as before.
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
- A view reads right: the same words, numbers, pictures and positions, not a copy of another program's line breaks.
- A view changes its file only where the change can be written back with everything else in the file as it was (amended 2026-12-03; before, a view never edited). The core makes the change, refuses it unless the file reads back with that one thing changed and the rest as it was, writes it at once (there is no Save), and takes it back exactly while the file is still as the change left it. Each kind keeps "as it was" in the strictest way its format allows:
  - Text is replaced in place, and every other byte stays (`splice`). Any file shown as its text is typed in as a plain text editor (`source`); a `.txt` file wraps its long lines to the view. A cell of delimited text is chosen and typed in the table view, keeping the file's delimiter, quoting and line breaks (`sheets::delimited`). A run of a rich text file or package (`.rtf`, `.rtfd`) is typed over where its text stands end to end in the file, written back in the file's own escapes (`deck::rtf`). A field of a contact or an event that is one line of its file (an email, a number, a title, a note, a summary, a place) is typed over in the table view, escaped and folded as the format asks (`sheets::directory`). A file that is text but has a view of its own (an HTML page, an SVG picture, a 3D model written as text, delimited text, contacts and events) is shown as its text to type in by View → Show Source (⌥⌘U), and in its own view again by the same key. A binary glTF model (`.glb`) shows the JSON it holds, written back around its binary data, which keeps its bytes (`mesh::glb_with_json`). A binary PLY model shows its header, where only the notes its maker left may change, and a binary STL its name of eighty bytes; the numbers after them keep their bytes (`mesh::ply_with_header`, `mesh::stl_with_name`). A font (TrueType or OpenType, unsigned) shows its family, style and full name, written to every record of its table of names, with the file's checks worked out anew and every other table as it was (`fontname`). A Matroska or WebM film shows its title, written over in the room the old one had, with the check of its part worked out anew (`filmtitle`). A Keynote, Pages or Numbers document shows its text, a line to each paragraph and to each thing its tables' cells say: typing in a line writes that run of text again and moves the places its styles and attachments start at, or writes the entry the cells share; a new or removed paragraph, a change across the start of a style, and an emptied cell are refused; and the picture of the document that Apple's application saved in the file is not made again, so the page drawn here shows the change only once that application saves. Keynote opens what is written; no change has been opened in Pages or Numbers themselves (`deck::iwa`). A sound file (MP3, FLAC, Ogg Vorbis and Opus, WAV, M4A) shows what it says of itself, a line each for its title, artist, album, album artist, composer, genre, year and track where its kind has a place for them, written back into its ID3v2 tag, comments or list alone: the sound and whatever else is said there keep their bytes, and the file its length when there is room. Where an M4A's sound follows its index and the index grows, the places its chunks are said to stand at move with it (`tags`). Undo there restores what the file says, and its bytes too unless the tag had to grow. A file in a zip archive is renamed by typing over its name in the table: every entry's data stays, and only the two headers that hold the name and the index's offsets are written (`package::with_entry_renamed`). A picture or a film is turned a quarter turn by View → Rotate Left (⌘L) and Rotate Right (⌥⌘L), which change only what the file says about which way up it is: the orientation in a JPEG's, PNG's, WebP's or TIFF's metadata, the turn a HEIC's index holds, the orientation of a camera's raw photo (DNG, CR2, CR3, NEF, ARW, RAF, ORF, RW2: in its first directory, in the TIFF a CR3 holds, or in the preview a RAF carries), whose preview is drawn the way up it says, the stored samples of a Photoshop document that is one flat picture (`deck::picture::photoshop_turned`), and the display matrix of an MP4 or QuickTime film's tracks (`turn`). Its pixels are never decoded or packed again. A BMP and a GIF say no such thing, but neither loses anything in how it stores its pixels: a BMP's are moved to their new places, and a GIF's pictures are unpacked, turned and packed again, every pixel the one it was. A JPEG, PNG or WebP with no metadata is given the few bytes that hold an orientation, and keeps them when it is turned back; the player shows a turned film the way its matrix says (`VideoSource::quarter_turns`); a TIFF without one, and a film whose matrix is not a quarter turn, are refused.
  - An Office 97–2003 file is written over in place: the file keeps its length and every other byte, because its structures count every character after a place (`compound::Patch`). A number of an Excel workbook with no formulas, charts or pivot tables is typed over (`sheets::xls`); a run of a Word document or a PowerPoint presentation is typed over with text of the same length (`deck::doc`, `deck::ppt`), and other text is refused with the text left open and marked.
  - A zip package keeps every other part's bytes, and the changed part is replaced in place. A cell of an Excel workbook that holds a plain value is typed in (`sheets::workbook_edit`). Where formulas read the cell (amended 2026-12-04; before, a workbook with any formula took no change), every formula that depends on it, on any sheet and through other formulas, is worked out again by the core's own calculator and its saved result replaced with the cell (`sheets::formula`, `sheets::recalc`), and the change is kept only if the file then reads back with each formula holding what it comes to. The calculator gives no answer where Excel's is uncertain (a function it does not know, a number at the edge of fifteen digits, text that might be a date), and a change that needs such an answer is refused with the reason said under the cell. A cell that holds a formula is not typed over. A workbook with a formula whose text cannot be read (a defined name, a table reference, an array formula) takes no change, since what that formula reads is unknown. A run of text of a Word, PowerPoint or OpenDocument text or presentation file is typed over, keeping its look and its place (`deck::edit`): a name, a number, a misspelt word. A cell of an OpenDocument spreadsheet that holds text is typed over, in a spreadsheet with no formulas; its numbers and dates are also written in the cell's attributes and are shown.
  - A PDF is appended to, as the format means it to be changed, so cutting the update off gives the file back. A form's text field of one line and its check boxes are filled in (`pdf::forms`); an open field is drawn as the page will draw it, on white, in the field's own text size and place.
  - A database is changed by the system's SQLite, the engine that owns the format: one column of one row by its row id, so indexes follow and constraints hold (`sheets::database::edit`).
- Text is typed where it stands (amended 2026-12-04): a run of a document or slide is typed on the page itself, set in its own face and wrapped as the page wraps it (`deck::layout::marks_typed`), and a table's cell in the cell. What a sound, a font or a film says of itself is shown as a form, a labelled field to each line (`source::fields`; View → Show Details). A value the file cannot hold is not dropped silently: its field or cell stays open, marked, with the reason beneath it.
- A file takes no change where the change would not be the whole of it: a workbook with a formula that cannot be read, a table with triggers or a primary-key column, a signed, protected or encrypted document, a PDF with calculated fields. Kinds that hold no text or value a person types stay views, pictures and film apart from their quarter turn, and sound apart from what a sound file says of itself: photographs and other pictures made of pixels, film, sound, and the Apple and Adobe files shown by the preview they carry. Changing one of those is a picture, film or sound editor's work, which Northroom is not. Each kind left as a view is left for a reason: a HEIC whose index holds no turn would have to have it rebuilt; a Photoshop document with layers would have each layer, mask and line of type turned; a Matroska or WebM film has no turn its players agree on, and a title longer than its room would move every place its index holds; and what an Apple iWork document shows beyond its words (a cell's number or date, a new paragraph, its layout) is written in a form Apple does not document. A run is typed over only where it reads as it is written: text shared by every slide (a master or layout), a field's result and a run broken by a tab are shown. In an Office 97–2003 file a text cell (held in a table of strings the workbook shares) and a contact's name (held again in parts) are shown. Rows, columns, paragraphs and slides are not added or removed here; that is an agent's turn.
- Nothing goes to Quick Look. It was a stopgap while formats gained views, and it was removed when the last one did. A new kind of file gets its own view or shows its details.
- PDF is drawn by the core's own renderer (`pdf`): it reads the file's objects, fonts and colour, and rasterizes each page's marks into layers off the UI thread. A plain JPEG on a page stays with the system's decoder, as other media does (ADR-0004), cut to a rectangular clip; a JPEG that is see-through, masked, turned or clipped to a shape, and every JPEG 2000, JBIG2 and CCITT fax picture (scanned pages), is decoded in the core, with the hayro project's JPEG 2000 and JBIG2 decoders and the `fax` crate's code tables, since not every system has decoders for them. A PDF's text can be selected, copied and found, its links followed (web and mail addresses, and pages), and a locked PDF asks for its password, kept in memory for the session only. Form fields show what was filled in and take typing as the bullet above says.
- A reader works from the format's specification or its reference implementation, and is checked against files another program wrote.
- **Why:** off the Mac a file without a view only shows its details, and on the Mac Quick Look draws a picture the app can't select from, search or keep the same across systems. A small fix (a wrong number, a misspelt name) should not need a turn with an agent or another application, and a fix that leaves every other byte alone cannot undo what an agent wrote.
- **Rejected:**
  - Quick Look for good: Mac only, read as a picture.
  - Opening the file in its own application: the person leaves Northroom, and needs that application.
  - Converting to HTML for the web view: ADR-0001 keeps web views to live pages.
  - PDFKit on the Mac and the web view elsewhere for PDF: two renderers that drew differently, neither of them ours.
  - A bundled PDF library (PDFium, MuPDF): a C dependency to build on three systems, and MuPDF's AGPL licence.
  - A bundled office suite: its size, its licence and its release cycle.
  - An editor that reads a file into Northroom's types and writes the whole file out again (a word processor, a spreadsheet that saves a workbook): whatever the reader does not model is lost on the first save, and matching Word or Excel is those programs' work, not ours.
  - Changing a workbook cell that formulas read without working them out again: the cells that depend on it would go on showing the old numbers. Marking the workbook to be calculated when Excel next opens it was rejected for the same reason: until then the file, and every other reader of it, shows them.
  - Locking every workbook that has a formula (the rule until 2026-12-04): most real workbooks have one, so the table took no typing where a person most expects it.
  - Writing a database's pages ourselves: SQLite is on every system and is the only writer that keeps its indexes and journals right.
  - A plain-text file as a read-only page of paragraphs (what `.txt` was until this amendment): a note that cannot be typed in is the first thing a person tries to change.

## ADR-0016: A paired phone reaches the sessions over a link that needs no server of ours

- A phone, or any device, pairs with this computer by reading a QR code off its screen, then lists the running sessions, watches one terminal and types into it, starts a terminal, and browses the drive and opens its files. The terminals, the files and the agents stay on this computer; the phone is a second screen and keyboard. The person still brings their own agent (ADR-0005), and nothing is stored anywhere else (ADR-0007).
- No account (ADR-0008): each side is known by a key it made itself. The pairing code works once, for five minutes. The computer's key and its paired devices are one file in the app's folder that only the person can read.
- The connection is the `northroom-link` crate, the one place that names the networking library (iroh), as `terminal::engine` is for the emulator. The messages are JSON and written down for other people's devices and hosts (`docs/phone-link.md`); the rules are the core's (`remote`), checked without a network.
- A watched terminal is fitted to the phone's grid, so its program lays its screen out for the phone, and takes its own size back when the phone leaves.
- A file opens on the phone as the computer reads it: for a kind shown as pages or as a table, the core says what each page draws (five kinds of mark) or sends a window of rows, so the phone has one drawer and one grid and reads none of the formats (ADR-0015 holds: the core still reads every file). A picture, a film, a sound, a page and other text are sent whole and shown with the phone's own decoders, as the desktop uses its system's (ADR-0004). The phone app carries the desktop's two font files, copied in at build.
- A file is changed from the phone by the computer (amended 2026-12-05; before, the phone only read): the phone asks for a cell, a run of text on a page, a field of a PDF's form, the text a file holds about itself or a quarter turn, and the core makes the change by the code its own views use (`remote::change`), under ADR-0015's rule and with its refusals, said to the phone as a reason. The phone still reads no format and holds none of the rules. A text file is read and written whole (`write`), only while it is as the phone read it. The phone takes a change back by setting what was there, so there is no undo message.
- The phone app is its own shell in Swift, in this repository. It is a device speaking the messages, not a second home for the core's rules, so ADR-0001's one shell for the three desktop systems stands.
- **Why:** sessions wait for the person while they are away from the computer. A link by key needs no sign-in and no database, and an open message set lets others build devices and hosts that work with Northroom.
- **Measured (2026-11-25, iroh 1.5):** two devices that knew only each other's key connected in 0.7 s through a public relay. The link adds 153 crates to the app's tree and changes no existing version; built alone it took 31 s and 15 MB.
- **Rejected:**
  - Our own relay protocol with everything passing through our server: every byte paid for, slower, and encryption of our own to get right.
  - Writing the direct connection (hole punching) ourselves: years of router and carrier cases.
  - Tailscale or a VPN the person installs: a second product to set up before the first use.
  - Syncing files to the phone: the sessions need this computer's terminals, not copies of its files.
  - The core built into the phone app to change a copy of the file there and write it back whole: a second home for every format's reader, a whole workbook or film over the link for one cell or one turn, and a database changed away from its journal.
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
  - One background Northroom with no window that holds every terminal, its activity and the phone link (as tmux's server does): it holds most of the app's rules, so most releases would have to restart it, which ends the sessions it was for. ADR-0019 adds a Northroom with no window that holds none of them: the keepers still do, so it restarts freely.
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
- `view.json` keeps hidden files, whether the sidebar is put away, the width its edge was dragged to (180 to 520 points, the open file always keeping 480) and the share of it the sessions list was dragged to. Until that line is dragged the list is as tall as its rows, up to two fifths of the sidebar; once dragged it keeps its share whatever its rows, taller than them or shorter, as Herdr's sidebar keeps its split. A double click on the line or the edge puts it back. An open session's row is one line, as tall as the tree's rows: its mark with its activity, then its task. Nothing shows beside a row on hover. `tabs.json` keeps each tab's file or session. Files kept by a version with folder views still load: what they say of a view, a sort or list columns is not read.
- **Why:** three views were three ways to learn, and three code paths for selection, keys, drags, menus and layout, each with its own faults. What Northroom is for is that every kind of file draws itself (ADR-0015) beside the agents working on it; how the folder is laid out is not it. A tree is the layout people know from every editor and from Finder's list.
- **Removed:** the board (cards, zoom, folder art, skimming), the list (header, sort, columns, widths, the file index's columns) and columns (Miller columns, each with its own sessions list), with the menu entries, keys, check steps and probe fields that served them. ⌘↑ does nothing in the tree.
- **Still to follow:** the website's demo (`Northroom/web/src/demo`) and the phone's file browser (ADR-0016) show the old views.
- **Rejected:**
  - Keeping the views behind a setting: the code paths stay, and nobody is served by a choice they must first understand.
  - A sidebar button in the title bar: one more control in a row kept for the tabs; the menu and ⌥⌘S are enough.
  - A tab that shows a folder: it would need a folder view again.

## ADR-0019: A computer nobody sits at runs Northroom with no window, reached through SSH

- `northroom-host` is the core linked with no shell (`remote::host`, `crates/northroom-host`), beside the app's program and the keeper. It opens the drive, runs the sessions under their keepers (ADR-0017) and answers devices by the rules the app answers them by (`remote::service`): one set of rules, as ADR-0001 says. It stays until it is told to stop, so sessions are read and their agents heard while nobody is connected. Stopping or replacing it ends no session: the next one joins the keepers.
- Another computer reaches it over a connection the person makes: `ssh <machine> northroom-host connect` joins that connection to a socket in the app's folder that only the person can open, starting the host when none runs. The messages are the phone link's, framed the same (`docs/phone-link.md`). SSH signs in, encrypts and proves which computer it is, so there is no pairing, no key of ours and no relay, and nothing listens to a network.
- Northroom > Connect Over SSH… takes what `ssh` takes (`user@host`, a Host from the SSH config, a port after a colon). The machine is kept with the paired computers, under the name the person reaches it by, and listed with them in the sidebar: its sessions open as terminals here, a new one starts there, and ending one here ends it there. A machine that can't be reached is tried again, and says why under its name in `ssh`'s own words. `ssh` runs with `BatchMode=yes` and asks nothing.
- A machine with no host gets this computer's copied to it, with the keeper, into `~/.local/share/northroom/host/`, when it is the same system and processor. `connect` is told which version asks (`--wants`); a copy older than that says so and is replaced, and the newer copy stops the older host that runs. A host that came inside the app there is left to that app's updates.
- One program serves a computer's sessions at a time and holds a lock in the app's folder (`serving.lock`): the app while its window is open, else the host. The app listens at the same socket, so a computer is reached the same way either way. An app that starts tells the host to stop and joins the sessions it leaves.
- The machine's drive is listed under its name in the sidebar, as one folder that opens in place (`remote::reach::files`). Only open folders are listed, again every 3 seconds, so the rows follow what an agent there writes. An open folder starts with the row that starts a session in that folder (`start` with `folder`), and a press on a file copies it here, under a folder named for the machine and the folders the file is in there, and opens the copy. A paired computer with its window open gets the same rows.
- The copy stays that file (`remote::reach::mirror`): saved here it is written there (`write`), and written there it is copied here again, within the 3 seconds. A write there is taken only while the file is still what the copy was made from (`was`), and a copy is replaced only while it is still what was last matched, so neither side's change is written over: a file that changed on both sides is named under the machine and left until the person takes the machine's by choosing it. A file is known by its folders' names and its own, since an id there lasts only one run of that Northroom. A copy deleted here, or whose file is gone there, is only forgotten.
- `welcome` now says the computer's version and which newer messages it takes (`can`), since the two ends are no longer one install: a computer is asked only what it lists. The first such messages are `end`, a `folder` on `start` (`start-in`) and `write`. A listed file now says when it was written (`changed`).
- **Why:** agents are left running for hours on machines that are not the laptop: a server, a desktop at home, a rented box. Until now the other computer had to have the app open in a window, so none of those could be one. Herdr's machines are the model (a core with no window on each machine, reached over SSH, installed for you); what is kept from ADR-0016 is the message set, so a phone and a computer speak to a host exactly as to the app.
- **Measured (2026-12-04, macOS, one Mac):** over a real `sshd` on this Mac with a separate home and app folder, the app added a machine from the dialog, copied the host (22 MB) and keeper there, started a session and typed into it, in about 12 s from launch. The host stopped and started again with the session's output and shell intact. The app opened on the served folder took the lock from the host, answered the same `ssh` line itself, and the host came back at the next connection after it quit. The host is one process with no window; a keeper is as in ADR-0017.
- **Measured, files (2026-12-04, macOS):** in the app, a page of the machine opened from its row; words typed into it here were in the file there within 8 s; a line an agent's shell appended there showed in the open tab here within 9 s, with the tab still on the page. The same held from the Mac app against the Ubuntu server below: the copy saved on the Mac was the file on the server within 8 s, and a line added on the server was in the copy within 9 s.
- **Measured on Linux (2026-12-04):** the host and keeper build on Ubuntu 24.04 (arm64; host 25 MB). From the Mac app, a bare Ubuntu server in a container reached over `ssh` got the Linux host copied from `hosts/Linux-aarch64/`, said `libsqlite3.so.0` was missing, and once the libraries above were installed listed its home folder, started a session in a folder of it (`/home/ada/work`) and kept the session under its keeper after the app quit. The core's `remote` tests (91) and the link's (8) pass there; they need `nc`, which CI's Linux packages now include. x86_64 was not run.
- **Known limits:**
  - A machine of the same system and processor gets this computer's own host. One of another system gets the host kept for it in the app's folder, under `hosts/<system>-<processor>/` as `uname -sm` names it (`hosts/Linux-x86_64/`); no release puts one there yet, so until the Linux host ships as a signed download this app checks (ADR-0010), a person puts it there. Without it the machine says which it needs and where.
  - On Linux the host links what the app links, so a server needs SQLite, GStreamer and its base plugins' libraries (`libsqlite3-0 libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 libunwind8 libdw1` on Ubuntu 24.04) until media is left out of a host's build. A server without one says which to install, under its name.
  - A sign-in that needs a password or a code typed fails; keys or an SSH agent work. Windows has no host, as it has no keepers.
  - The host's drive is the folder chosen on that machine, else the home folder; it is changed there, in the settings file (ADR-0014) or with `serve --drive`.
  - A machine's file is still a copy in this drive that is kept in step, not the file itself shown from there: it takes room here, follows within 3 seconds and only while the machine is connected, and a file over 64 MB is not written back (over 512 MB, not copied). A file made, renamed or deleted here is not made, renamed or deleted there. A session there shows its agent's mark and what it is doing on its row in the sidebar, not yet on its tab here.
  - Where the system ends a person's programs when they sign out (systemd with `KillUserProcesses`), the host and its sessions end with the SSH session.
  - An app from before the lock (1.5.2 or earlier) that is open on the machine is seen by the host, which then refuses to start so it takes no session from that window.
- **Rejected:**
  - The app's own program started with no window: on Linux it loads the window system's libraries, which a server has none of.
  - A small host written apart from the core: the rules for sessions, agents and files would exist twice (ADR-0001).
  - A port of our own to listen at: sign-in, encryption and host keys to get right, where SSH already has the person's.
  - Downloading the host on the other machine from the internet: nothing there checks it is ours (ADR-0010).
  - A host that always runs on the person's own computer behind the app: the keepers already keep the sessions, and the app would have to reach its own sessions through it.
  - Asking before the host is copied: the person typed the machine to connect it, and the dialog says the copy is made.

## Design rules

- Monochrome chrome: accents use the text colour. Hue only comes from the person's choice. Red means loss.
- No pure white or black. Borders are the text colour at 10%. Hover and press overlays are 8% and 12%.
- Three text tiers, never four. Meet contrast by moving the colour, not with a warning.
- Corners: chrome square, controls 6, surfaces 10 or 14, cards 12. Shadows only on floating things.
- The title bar is one 42 px row with an empty middle for dragging. A side pane takes at most an equal share of its row.
- Toolbars fold overflow into a More menu. No warning banners. Deleting a named thing asks first.
- `parse_x` decodes, `validate_x` checks, `normalize_x` maps a T to a T.

## Open

- **Phone link (ADR-0016).** Changing files (2026-12-05): the owner asked that a file be changed on the phone as on the computer. Built: a touch on a table's cell, on words of a document or slide, or on a text field of a PDF's form opens one field over the keyboard holding what is there, and Done sends it; a check box is ticked by its touch; a text file is typed in where it is shown and a page (Markdown) after Edit, as it is written, both saved a moment after the typing stops; the toolbar turns a picture or a film, opens what a sound, a font or a film says of itself as a form (and an Apple document's words or a model's notes as text), and takes the last change back. A file the computer cannot change that way says why under the field. Checked against a scratch copy of the app on the sample files: by `phone-link-check` for a cell of delimited text, a workbook and a database, a run of a Word, OpenDocument, rich text (file and package), Word 97–2003 and PowerPoint file, a sound's title, a picture's turn and a text file's write, with the Word and PowerPoint packages compared part by part; and in the simulator for the cell with its undo, the text file, the turn and the details form. Not yet checked: a PDF's form through the link with a real file (the sample PDF has none), on a phone, and against the installed app, which lacks `change` and `write` until a release has them (the phone then shows files as before). Left out: typing a page as it is laid out (it is typed as Markdown), Show Source for a file with a view of its own (an HTML page, an SVG, delimited text), the typed text drawn in its place on the page while it is typed, Rotate Left (three turns right), redo, colouring of code, and a view for 3D models and for kinds the phone's system cannot decode.
- **Sessions list: a heading for each state (2026-12-06).** The open sessions in the sidebar are under a heading that says what they are doing: Needs you, Finished, Working, Idle, in that order, a state with no session having none. The owner asked for it, as Recent has its heading. Before, the list was in the same order with only each row's mark to say why, and the marks had to be learned. Weighed (`Northroom/Plans/2026-12-06-session-states.html`): no headings; two headings (waiting for the person, and the rest); the state's word at the end of every row; the word only on rows that wait. Chosen because the rows were already sorted this way, so a heading costs a row and moves nothing that did not move before, and the list already had headings. A starting session is still listed with the idle ones.
- **Phone link (ADR-0016).** Lock (2026-12-06): a paired phone is a terminal on the computer, so the app asks the system for the owner's face, finger or passcode each time it is opened, and shows nothing and connects to nothing until it has it. It locks when it leaves the front. A phone with no passcode has nothing to ask with and opens; so does an unpaired one. A build made for testing passes with `-unlocked YES`, which a release does not read. Checked in the simulator: opened with nothing passed, the system's prompt is over a locked screen. Not yet checked with a face on a phone. Rejected: a time after leaving in which it stays open (a setting, and the minute after a phone is put down is when it is picked up by someone else).
- **Phone link (ADR-0016).** Post-quantum key exchange (2026-12-06): the owner asked that the link be safe from a quantum computer. The computer's side now builds iroh's TLS on aws-lc-rs in place of ring and prefers `X25519MLKEM768`, so two computers agree a link's keys with X25519 and ML-KEM-768 together, and a link recorded now is not read later; a test reads what a link agreed on, and another that a side with X25519 alone still connects. The phone does not have it yet: its networking library is iroh's own prebuilt Swift package, built on ring, which has no ML-KEM, so a phone's link is agreed with X25519 as before until that package is built on aws-lc-rs (by iroh, or by a build of our own). Who each side is, is still proved with Ed25519: there is no post-quantum signature in iroh's TLS, and forging one needs a quantum computer at work during the connection, not after. A link through SSH was post-quantum already where both ends run OpenSSH 9 or newer. Rejected: only the post-quantum exchange (every phone and every released computer would stop connecting); a second encryption of our own inside the link (cryptography of our own).
- **Phone link (ADR-0016).** Chat and one inbox (2026-12-05): the phone has two tabs, Inbox and Files. The inbox lists first the sessions that need the person, each with Yes (Enter), No (Escape) and Open on its row, then the sessions at work, then chats, notes of sessions and new files, newest first; every session is still reached from the inbox's menu. The pencil opens a chat, shown as messages. A turn is carried by the messages the link already has: the phone starts a terminal at the top of the drive and types one line that runs the agent once (`<agent> -p --session-id <chat>` for the first turn, `--resume <chat>` after), appends the question and the answer to `Chats/<day time first words>.md` between `<!-- reply … -->` and `<!-- end … -->`, and exits; the phone reads that page every two seconds for the answer. So a chat is a page on the computer too, the computer needs no new message, and a chat's terminal has no row. The agent run this way cannot ask before it acts, so it answers and reads but changes nothing; work that changes files is a session (New Session in the menu). It is Claude Code's flags that are typed; another agent set as the command gets them as they are. A file opened from the inbox has a field that starts a chat about it. A connection attempt that ends after a newer one began changes nothing: an old one failing had marked a newly paired computer unreachable. Rejected: a `messages` kind on the link read from each agent's own transcript (the right end, but a release of the computer's app and a reader per agent before one answer shows); drawing answers out of the terminal's screen (a guess at every agent's layout).
- **Phone link (ADR-0016).** Inbox (2026-12-05): the phone opens on an inbox laid out as a mailbox, kept on the phone: a row for each session that started for an ask, came to need the person or finished (one row a session, showing what it is at now and what was asked or what it says it is doing), and a row for each new file of the folders they follow with the star in Files, with the file's first words. A row has a dot until it is opened, orange while its session needs the person, and is cleared with a swipe. The owner chose this over one conversation thread, a feed and notifications alone (`Northroom/Plans/2026-12-05-phone-inbox-options.html`). A followed folder is known by the names that lead to it, since ids last only while the computer's Northroom runs; the first look tells only of its last file by name. The pencil's New Ask starts the person's agent on what is asked in a new terminal in a chosen top folder (the agent's command is the phone's setting, `claude` at first). A session is the system's own parts: its navigation bar, a menu of the keys a phone's keyboard lacks, and a field that sends a message then Enter, with Yes and No while the session needs the person. The inbox only gains what happens while the phone is connected or finds on connecting: nothing reaches a phone that is not open (no push yet). Checked in the simulator against a scratch copy of the app; not yet on a phone, and not against a real agent. Built: pairing by QR code, the sessions list (shells at their prompt too), a full-screen terminal typed into directly with scrolling, starting a terminal, browsing the drive, and opening files (pages, tables, pictures, film and sound, pages and text, SVG and HTML). Checked end to end in the simulator against the running app, and by the owner on an iPhone on the home network. Not yet tried: a connection from outside the home network, and on any phone the SVG and HTML view and the "can't play" message. Northroom > Forget Device lists what is paired and forgets one once confirmed. One computer also reaches another (2026-11-27): Connect Device… on each, the link copied from one and pasted into the other, then the other's sessions are in the sessions menu and open as terminals that follow them byte for byte (`remote::reach`, `docs/phone-link.md`). Checked with two copies of the app on one Mac; not yet tried with a Windows computer as either side, or across networks. Done in ADR-0019: ending a far session from here, reaching a computer with no window open through SSH, and the other computer's folders in the sidebar with sessions started in them and files copied here. A far file's copy is kept in step both ways. Left for it: a drive that is another computer's (no copy), making, renaming and deleting there, the Linux host in a release, a host built without media, its agent and activity on the tab, and a bound on output queued for a slow link. Still to build: selecting and finding text in a document; a password prompt for a locked PDF; film kinds the phone's system can't play (Matroska, WebM, Ogg, Opus) and playing a film before it has all arrived; 3D models. To decide: which relays ship as the default. iroh's public relays are not meant for production, and a relay of our own is a server (ADR-0006).
- **What a terminal's row could do (2026-11-29).** No file is a terminal now, so no row is one. Still in the code and reached by nothing: terminals selected together opening side by side in one tab (`Opened::together`, `window::tiles`, the shell's tiled screen), and files dropped on a terminal's row handed to its program as references (`NrDropPlace::Terminal`, `takes_references`). To decide for each: bring it back for a session's row in the sidebar's sessions list, or delete it. Dropping files on the terminal's own view still hands them over.
- **Cloud cleanup.** Done on 2026-11-21 except the download Worker (`northroom-server`), its container and its one secret, which go once GitHub releases serve downloads. Then apply `northroom-infra`; its first apply turns on the www redirect, firewall and rate limit.
- **Decide what makes Northroom 10x better** before the next release.
