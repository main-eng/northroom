# ADR-0002: Work is ordinary files in one local folder

- Store nothing about the drive's files: no catalog, tags, colours, manual order or usage. Ids come
  from device and inode, in memory only. Only view state is kept.
- List every file except `.DS_Store`. No allowlist, no conversion, no starter files. New abilities
  arrive as new file kinds.
- Nothing is overwritten or deleted for good. With no system trash, delete refuses.
- One person, one drive. No teams, no search index (ADR-0025 says what would change that).
- A page saves what is typed a second after the typing stops, and as its view closes or the app
  quits, not only when editing ends (2026-12-19, `page::editor::TYPING_SAVED_AFTER`): words left in
  a block for 25 s were never written, so a crash lost them
  (`Northroom/Plans/2026-12-17-many-items.html`). Obsidian saves two seconds after typing stops. A
  page writes its file only while the file still holds what the page last read or wrote. When
  another program (an agent, a phone, an editor) changed it meanwhile, the page follows the file by
  a three-way merge of blocks (`page::merge`), as `diff3` merges lines: each side's changes are
  kept, a block both changed is kept twice, theirs first, and the field being typed in moves with
  its block. Checked in a scratch copy of the app: words left for a second were on disk after a
  SIGKILL, and an agent's write between a keystroke and the save, a quit before the pause, a switch
  to another file and a rewrite of the very block being typed lost nothing of either side. Known
  limits: a title that is the file's name renames the file only when typing ends, or as the page is
  left; a file that can no longer be read as a page (removed, over 1 MiB) is not written, and what
  was typed stays only in the open page. Rejected: a save at every key (a write per key wakes every
  agent watching the file); reloading the file over what is typed, or writing the page over the
  file, either of which loses one side's work; and asking which to keep, when both can be kept.
- The window shows the whole drive, always (2026-12-21). From 2026-12-08 a folder at the top of the
  drive could be shown alone as a space, picked from a switcher at the left of the title bar or by ⌘
  with a digit: the tree listed that folder in the drive's place, new sessions started in it, the
  sessions list listed only its sessions, and it had tabs and pinned pages of its own. The owner
  asked for it gone: he did not use it (110 of his 151 agent sessions in the fortnight before
  started at the drive's top, and the window had been left on the whole drive) and saw no difference
  in what an agent did. There was little to see: the folder a session starts in was all a space
  changed for an agent, and a folder's own New session starts one there without it. What it did
  change was hidden: the tabs and sessions of every other space, behind a mode, and with an agent
  whose memory goes by the folder it starts in, which memory a new session had. The unit of work is
  the session, not the folder. Should one list of every session grow too long, the remedy is a
  filter on that list, not a mode of the whole window. `tabs.json` kept by a version with spaces
  still loads: the tabs each space had put away open after the open ones, less those that showed
  nothing or show what an earlier tab shows, and are kept from then on in the one row
  (`columns::KeptTabs::with_put_away`); `view.json`'s `space` is not read. ⌘0 to ⌘9 are no space's
  keys now: ⌘1 to ⌘9 pick a computer (ADR-0032), and ⌘0 is Actual Size (ADR-0014). Separate drives
  as spaces had been rejected before: the core holds one open drive.
- **Why:** plain files work with every agent and tool. Anything stored beside them drifts when an
  agent changes them. Holding no content means nothing to sell, secure or delete.
- **Rejected:**
  - A catalog beside the drive: it drifts.
  - Hosted storage: quotas, deletion, and files leave the computer.
  - An app-owned store or custom formats: the folder stops being the truth, and models don't know
    the format.
  - A Changes tab that listed and diffed what the terminals changed, with a snapshot store in the
    app's data folder: built, then removed on 2026-11-26 because the owner found it wasn't needed.
    Going back a widget's change (ADR-0038) keeps copies there too, and is less: of widgets' pages
    alone, with no list and no differences to read.
