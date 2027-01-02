# ADR-0039: A drive's tabs are the same on every computer that shows it

- The owner, on their laptop with their PC's drive in the window (2027-01-01): "AIs run sessions on
  my PC and open tabs when they're done, which is good for me to view. But I can't see them open on
  my laptop because they're opening on my PC." ADR-0032 had left what is open to each computer, and
  passed on only the files an agent opened while the other computer was linked. What was opened
  while the laptop slept never came. They chose one row of tabs for both.
- **The row is the drive's** (`columns::shared`). The computer whose drive it is keeps it, and every
  computer that shows the drive shows the same tabs in the same order, with the same dots. A page
  read on one is read on both, and a tab closed on one is closed on both. That is the price, and
  what the owner was told before the yes.
- **Each computer's own:** which tab is in use, how far each is scrolled, and what Back goes back
  to. So are Settings, which is of the app and not of a drive, and web tabs, which Windows and Linux
  do not have (ADR-0028).
- **The state is told, not the event.** The computer whose drive it is says the whole row once the
  drive is looked at, and again when it changes, so there is nothing to miss. REVIEW.md has the kind
  of bug.
- **What each did is brought together** (`columns::merge`). A computer that shows the drive keeps
  the row as both last had it, beside its own, and asks for the difference. So tabs can be closed
  and opened with no link, and through a quit. The whole row of one is never written over the
  other's, as the look's is (ADR-0032): an agent opens a page at any moment, and it would go with a
  tab closed elsewhere just then. A tab closed here stays when it was opened there again since. When
  is told by one clock alone, that of the computer whose drive it is.
- **Only what a person closed is closed.** A tab also goes from the row when its file is away for a
  moment as it is written anew, or can't be shown here, or has not reached the other computer yet,
  or when it is a session's and the other computer, which is quitting, lists none just then. None of
  these is told as closing it. What a tab shows is read from the tab alone, never from the disk
  (`Columns::tab_shows`).
- **The tabs are kept as they change**, no longer only when the app quits (`keep_changed_tabs`). A
  computer that crashed, or that its system restarted, came back with the row of its last quit, and
  every tab opened since would have been closed on the other computer too.
- **Reopen Closed Tab** has what was closed in that window. A tab closed from the other computer is
  reopened there: each file looked at in one tab closes the one before it, and would push out what
  the person closed here.
- **A file is not copied for its tab**, only once the person goes to it.
- **The first time**, both keep all the tabs either had.
- **A computer up to 1.27.0** is told of files as before (`opened`), and its own tabs stay its own.
- **The phone** has no row of tabs: it shows one file at a time, so there is nothing there to keep
  the same. What an agent opened while the person was away is not listed on the phone.
- **Rejected:** keeping each computer's tabs and sending what it missed: every page an agent opens
  would have to be closed twice. A list of the other computer's tabs to pick from, as browsers have:
  one more thing on screen, for what the row already says.
- **Checked** on one Windows PC: by tests of the merge, of two windows through quits, crashes and
  lost links, and of two computers over a real link; and in two real windows, one showing the
  other's drive. A page opened while the second was closed waited there with its dot once it was
  back, and read and closed there, its dot and its tab went from both within a tenth of a second.
  **Not checked:** two real computers, and a Mac or Linux.
