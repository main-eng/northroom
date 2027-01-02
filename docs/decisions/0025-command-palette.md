# ADR-0025: The command palette finds anything by name, the drive's files and folders too

- ⌘K finds by name what the window can go to: the drive's commands, the running sessions, and, once
  something is typed, the drive's files and folders. Each row has the glyph its tree row or menu
  entry has, its title, and the folder it is in after it, fainter. Groups keep their rows together
  under one heading, the group with the best match first, so the first row is the best match. Return
  or a press opens a file in its tab or a new one beside it and opens a folder in the tree,
  selected, as `open -a Northroom <path>` does (ADR-0024).
- Nothing is kept for it (ADR-0002). Each time the palette opens, the drive is walked afresh on a
  thread of its own (`commands::files`), and the palette ranks what has arrived each time it is
  typed into, and again before a draw once what has arrived has doubled or the walk has ended. Until
  the person moves the selection, by a key or the pointer, the best match stays selected as more
  arrives; after, the row they chose stays selected.
- The walk leaves out what the .gitignore and .ignore files inside the drive and its git
  repositories' exclude files name, read even where a folder is no git repository. Ignore files
  above the drive and git's global one are not read: only what is in the drive decides what is found
  in it, so a home folder's .gitignore of `*` hides nothing. It leaves out git's own folder, hides
  the names the tree hides unless hidden files are shown, does not go inside an `.app` or a document
  package (the tree lists each as one file), finds a link to a folder as a folder without going into
  it, and leaves out a name that is not Unicode text, which could not be named again to open it. It
  stops at 200,000 files and folders.
- A file's name, or its title when that is better (a page's name without `.md`), ranks it: exact,
  prefix, word start, inside it, then its letters in order. A file whose name does not hold what is
  typed but whose path holds every word of it comes after those that do. On a tie those fewer
  folders down come first, then by path. Only the 50 best are sorted and listed.
- The menu bar's own items are found too, once something is typed (2026-12-28,
  `commands::menu_commands`): Connect Device…, Stay Reachable When Closed, Settings… and the rest,
  each under its menu's name. Only a Mac draws the menu bar, so on Windows and Linux nothing opened
  the pairing code: a PC could not be the computer the others reach. An item that is off is not
  found, nor one the palette has already, nor the File and Edit menus', which act on what is
  selected and are in its own menu. They are found by a word, not by letters in order, and are not
  in the list the palette opens with: some twenty rows would bury the three used daily.
  - **Rejected:** the same items in the icon by the clock: Linux has none. (A menu button in the
    title bar was turned down here too, as one more button for what is done once; reversed the same
    day, ADR-0014.)
- The list scrolls past 320 pt, by the wheel, and after a key just far enough to show the selected
  row, with its group's heading when it is the group's first. Only the rows that show are drawn and
  pressed.
- It is found two ways: ⌘K, and View ▸ Search…, the first entry of that menu (2026-12-18). Home
  named it too, "Search ⌘K", until 2026-12-23, last in the start box; the owner: "We don't need it.
  That could just stay behind a keybind". Until then the menu entry was hidden, its key working, and
  nothing on screen named it: the owner had never found it. The person's word for it is search, so
  the menu says Search, not Command Palette.
- The selected row is shaded with a control's 6 pt corners, as the tree's rows and the menus' are,
  and a shortcut's key cap has 4 pt corners (2026-12-18). Until then the row had 2 pt corners and
  the key caps none, and the owner saw the difference beside the tree.
- **Why:** the owner's ask, 2026-12-18, on learning the palette existed: "maybe it should be able to
  search folders or files also. Like a totally global search so I can search for anything." Opening
  a file by name was the one way of finding something the app lacked: the palette found sessions,
  `@` adds a session folder's files to what is said, a file dragged from the tree is attached, and
  ⌘F finds words in a conversation. Copied from VS Code's and Zed's file finders (letters in order,
  ignored files left out, the path after the name, fainter) and from Linear's and Raycast's one box
  for everything. Measured on the owner's drive: 750,434 files, 431,251 of them one dataset's minute
  files, which its folder's .gitignore names. Walked by these rules on one thread, the drive is
  7,899 files and folders in 92 ms the first time and 23 ms after, so a walk each time the palette
  opens costs less than an index would to keep true.
- **Checked** (2026-12-18) in a scratch copy of the app with screenshots: ⌘K listed the drive's
  commands with their glyphs and round corners; `plan` listed files and folders with their folders,
  without 300 files a .gitignore names; ↓ ↓ Return opened the third in a new tab with its folder
  open in the tree; with 47 matches ↑ from the first showed the last, scrolled, and the wheel
  scrolled; in one space `series` found a page in another, and Return showed that space and the
  page; a folder chosen opened in the tree; `srpl` and `garage plan` found what they should.
- **Known limits:** each key scores every name that has arrived, so a drive near the 200,000 cap
  pays for that at each key; no word inside a file is found.
- **An index (the owner's question, 2026-12-18, whether to give up ADR-0002's rule, since agents
  might index or a local model could):** not now. Claude Code began with a local vector database and
  dropped it for searching with grep and glob as it goes, which found code better and is never
  stale; Codex's instructions send it to `rg`; VS Code's file and word search run ripgrep at each
  search. Cursor indexes, as embeddings made on its servers and kept in step by a Merkle tree: a
  backend (ADR-0006). For names, the walk takes 23 ms. Words inside files need no index at this size
  either: they can be read at each search, as VS Code does, should the palette ever find them.
  Finding by meaning would take a local embedding model (EmbeddingGemma: 308M parameters, under 200
  MB of memory) reading every file again as agents change them, for what the person's agent already
  does by reading. What would change this: a local AI of the person's own that must search a drive
  too big to read at each search, or agents shown to miss files the person knows are there. The
  index would then be kept in the app's caches, never beside the drive's files, and rebuilt from
  them at will.
- **Rejected** (the options compared: `Northroom/Plans/2026-12-18-global-search.html`, outside this
  repository):
  - Two boxes, ⌘P for files and ⇧⌘P for commands, as VS Code and Zed have: made for hundreds of
    commands, and the drive offers three; one more key to learn, when the owner had not found the
    first.
  - Modes typed into the box (`>` for commands): to be known before they help; the groups do the
    same with nothing to learn.
  - A box above the tree that filters it: a lasting field in the sidebar, and a deep drive filters
    into a long tree.
  - A larger panel with a preview of the selected file: a file opens at once, so its tab is the
    preview.
  - A key that attaches the chosen file to the conversation in view: no one would find the key, `@`
    lists a session's own folder and a file from elsewhere is dragged in from the tree. Worth
    building when files from other folders are wanted in conversations often.
  - A magnifier in the title bar: a lasting control in the row kept for tabs (ADR-0018 turned down a
    sidebar button there for the same reason, until 2026-12-24).
  - A list of the drive kept in memory and followed by watching the whole drive, as Zed keeps its
    worktree: memory held all the time and Linux's limit on watched folders, for a walk that takes
    23 ms. Worth it if drives grow to where the walk is slow.
  - The system's index (Spotlight): a Mac's only, blind to what it skips, and not the same on
    Windows and Linux (ADR-0015).
  - Finding words inside files now: the person's agent answers "where did I write about pricing"
    better than a list of matches, and the owner was not sure it is needed; it would need no index
    (above).
  - Finding ended sessions: a session's log goes when it ends, and `/resume` lists an agent's
    earlier conversations.
  - The last walk kept between openings, to list at once: it would be the drive as it was, and the
    walk is quick enough not to need it.
  - `@` in the message box reaching the whole drive: a session runs in its project's folder, and a
    file from elsewhere is dragged in from the tree.
