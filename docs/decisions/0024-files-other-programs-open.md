# ADR-0024: A file another program opens waits in its tab until the person goes to it

- What the window shows is the person's to change. A file another program or an agent opens
  (`open -a Northroom <path>`, `northroom <path>`) shows in a new tab beside the one in use, and the
  tab in use stays in use. The waiting tab has a still dot at the corner of its icon, in the text
  colour, where a terminal's tab has its session's dot, until the person goes to it; one already
  open that is asked for again is marked again, since the agent has something new in it. The tab in
  use never shows a dot (`Columns::open_from_outside`, `Opening::Behind`, `Columns::tab_unseen`).
  What is selected in the tree stays as the person left it: the tree selects the row of what the tab
  in use shows, and switching to the new tab and back chose the opened file's row instead, so a ⌘⌫
  after an agent's open would have trashed a file the person had not chosen (found by the review
  before 1.10.0).
- A file the person opens themselves shows at once: a ⌘-press on a name in a terminal, a row in the
  sidebar, a file fetched from another computer at a press on its row, and a file opened from
  another app (a double-click in the Finder, an attachment in Mail). Northroom is the system's app
  for HTML pages, so that last one arrives just as an agent's does. The window's coming forward
  tells them apart: such an open brings the window forward, and an open within a second of the
  window coming forward, on either side of it, shows at once (`columns::Arrivals`; the system sends
  the two separately, in either order). An agent that opens with `open -g` leaves the window where
  it is, so its file waits whether the person is in the window or in another app. A path asked for
  as the app starts shows at once, as before. A file fetched from another computer is the one of
  these that ends in its own time: it waits instead when, by then, the person is saying something to
  a session, by voice or with words not yet sent in the box of the one that has the keys (the check
  of 2026-12-17, kept for this alone).
- **A second start hands over to the window that is open, and ends** (2026-12-29,
  `core::second_start`). A Mac's system gives a file to the app that runs; Windows and Linux start
  the program again, and each file another program opened there was a second Northroom window on the
  same drive, both writing the same tabs. An agent opening a page on the owner's PC found it. The
  open window now listens at a door only the person's programs can enter (`northroom_bridge::door`,
  a socket, or a pipe on Windows; a start enters none that another account of the computer made
  under that name), and a start says in a line of JSON what it was given, whole paths, before it
  touches the drive. The file then opens as one from a Mac's system does, by the rules above. The
  start ends only once the window has taken it: it waits 12 s for a window that hangs, and opens one
  itself then, as it does when the window is closing, so nothing a person opens is lost. A window
  that closes holds the door until its tabs are saved, since the next one reads them, and saves them
  before it puts an update in, which may take longer than a start waits. The door is named for the
  program's file (the AppImage on Linux) and the app's folder, so a build of one's own, and a check,
  open beside the installed app as before. The line only grows, since the two starts may be of
  different versions.
  - **Who asked, on Windows.** It was the person when the program that started this one is the one
    they are in: its window is in front, or it is the system's own (`explorer.exe`), which draws the
    desktop, the taskbar and the folders. A start says which it is, so a file pressed in File
    Explorer brings the window forward and shows, and one an agent or a scheduled job opens waits in
    its tab, as with `open -g`. A file an app hands over by way of another program waits too. A
    start with nothing to open always brings the window forward: it is the icon being pressed.
    GPUI's own way to come forward presses Alt for the person, so Windows never refuses it; without
    this every agent's file would take the screen. On Linux nothing says who asked, and the app is
    offered for no file there, so a file waits.
  - **Rejected:** asking Windows whether the start may bring a window forward
    (`AllowSetForegroundWindow`), the first way: seen by hand on Windows, a file opened by a hidden
    program came up over the Notepad in use, since that right passes to what a program starts, and
    everyone has it once the person has touched nothing for a while; closing the second window from
    the first, which has drawn and read the tabs by then; the lock the app holds while open
    (`app-open.lock`), which says that a window is there but takes no file; and a file left in the
    app's folder for the window to find, which nobody would take when it hangs.
- The shell tells the core when the window comes forward and goes back (`nr_window_came_forward`,
  `nr_window_went_back`); the core decides. The dots are kept for the next launch since 2027-01-01
  (ADR-0039): the person may be at another computer while this one restarts. A later version may
  change the second with nothing to carry over.
- **Why:** the owner's ask, 2026-12-17: "Sometimes AI will automatically open the html or new tab
  for me automatically but sometimes I dont want it to." Agents had opened 23 pages in the seven
  days before, from several sessions at once, each taking the window from whatever the owner was
  doing; the day's earlier fix (ADR-0022) covered only a box being spoken or typed into. Weighed
  (`Northroom/Plans/2026-12-17-pages-that-open-themselves.html`): leaving it, a toast with a button
  to open, and the waiting tab; the owner chose the waiting tab. Copied: browsers, where a page
  opens a tab only at a press and ⌘-press opens one behind; macOS since Sonoma, where an app may no
  longer bring itself forward at will; Slack's dot on a channel with something new; and VS Code's
  task output, which comes forward only when asked.
- **Checked** (2026-12-18) in a scratch copy of the app with the `outside:<path>` check step and
  screenshots: a page opened from outside waited beside the tab in use, marked; a press on its tab
  showed it and the dot went; back in the first tab it stayed unmarked; opened from outside again it
  waited, marked again. The rule for an open that brought the window forward has its tests in both
  orders; it was not seen in the app, which would have taken the window forward over the owner's own
  work.
- **Known limits:**
  - A file the person asks an agent to open waits too, a press away: the app cannot tell an agent
    asked by the person from one acting on its own.
  - A file opened by another program in the second before the person brings the window forward by
    hand shows at once.
  - An agent that opens without `-g` while the person is in another app still brings the window
    forward, and then its file shows.
- **Rejected:**
  - A toast with a button to open: toasts sit at the window's lower right, over the message box's
    microphone and send button; one is gone in seconds; and the waiting tab already says the file is
    there.
  - A setting for it: one good default serves better than a choice to understand first.
  - Showing the file when the person seems idle: the app cannot tell which session asked, and a
    guess fires just as they pause to think.
  - Every file from outside waiting, which was the plan as shown: a page the person double-clicks in
    the Finder would then bring the window forward without showing it.
