# ADR-0032: The window shows another computer's drive as its own, drawn here from what that computer says

- The owner: their files, sessions and agents on a computer at home that is always on, used from a
  laptop anywhere, with "the UI and everything … exactly the same" (2026-12-23). This supersedes how
  ADR-0019 showed a machine's files and sessions: a folder under its name in the sidebar, terminals
  alone, and a copy looked at every 3 seconds.
- What crosses the link is state, not pictures of a screen: what a folder holds, a conversation's
  log, a terminal's bytes, a file's contents. The window here draws them with the code that draws
  this computer's own, so text is as sharp and a scroll or a caret waits for no network. Only what
  the other computer must do waits for it: a key typed in a terminal is drawn after one round trip.
- The sidebar's foot names the computer the window shows, and while another is paired a press there
  lists them all (`window::foot`, `menus::computers`, ⌘1 to ⌘9; at the left of the title bar until
  2026-12-29). That changes the drive the window shows: tree, tabs, Home and sessions (`places`).
  Each computer's is a drive of its own (`Columns`) that is put aside as it was left, so going to it
  and back asks nothing of anybody. A session that needs the person on a computer that is not shown
  puts a dot on the foot's screen, and on the sidebar's button while the sidebar is away. With no
  other computer the name opens the app's menu.
- The other drive is a folder here, in the app's own folder (`support/elsewhere/<key>/drive`), so
  every view, menu and page reads it as it reads this drive. A file that was not opened yet is a
  stand-in: it has the right name, size and date, holds nothing, and can't be read (mode 000), so
  that nothing takes it for empty. Opening it copies it. The folders in view are watched there and
  told as they change, and those here are watched for what is saved in them. Only while the system
  will not watch one of them, or one is not there, are they looked at on a timer, every 3 seconds
  (`remote::folders::UNWATCHED_EVERY`).
- What the person does here is done there: a file saved, made, renamed, moved, copied, compressed or
  put in the trash, a widget placed, an icon chosen, a model picked for the next session. Each
  change has a token, so one asked for again after the link went is done once, and one made with no
  link waits. A file changed on both sides since they last matched is kept twice, the one from here
  under its own name, and nothing is written over. What waits is kept through a quit, in the order
  it was done, and goes there with the next link: a file is not written while a move or a deletion
  before it has not been answered, so neither is done to the wrong one. Forget Computer puts what
  that computer does not have yet in the trash here.
- **The look follows the person** (`remote::alike`, `settings::appearance::following`). Each
  computer tells the other how Northroom looks there (the `appearance` of the settings file) once
  they are linked and at each change, and both show what was changed last. The app remembers when
  that was, beside what the settings file said then, so an edit of the file with no app open counts.
  A change is always later than the one before it, whatever the clocks say. A theme that is a folder
  of the person's own goes along, asked for part by part by the computer that has it not or has it
  otherwise; the one it takes the place of is kept until the next does. The daily theme is not told:
  every computer takes the same turn by the date. The size of the window stays each computer's own;
  what is open did too until 2027-01-01 (ADR-0039).
- What a page asks of a database (`window.__nr.sql`), the computer the database is on answers
  (2026-12-29, `remote::reach::pages`): the page runs there as a live page as well, as one on a
  phone does (ADR-0016), and only its questions cross. Before, the question ran on the stand-in,
  which is empty, so every widget that keeps its data in a database said it could not read it; the
  owner found it on the first day with two computers, since the check of two windows had a widget
  that read a text file alone. That computer may be off, so each page of its drive is read for on a
  thread of its own (`webhost`'s `reader`), one request at a time, and no page of this computer
  waits for it. A link that has been away for 15 s is not waited for: the page hears at once that
  the computer is out of reach, and asks again when it is back. **Rejected:** copying the database
  whole before the question: it lacks the log beside it that a program with the database open writes
  to, a widget's tick would send the whole file back over what was written there meanwhile, and each
  change there would copy all of it again (5 MB for the owner's finances). A message of its own for
  a question: `live` and `fetch` say the same, and a computer that was not updated takes them
  already.
- A conversation reads its log from a copy that is added to as it is written there, and starts again
  at the byte it had reached after a link was lost. What it is told goes there as an order with a
  token. A terminal gets its bytes, as ADR-0019 has it.
- Search, copying, archives and the trash are the other computer's to do: it has all of the files,
  and only names or answers cross. A new session offers that computer's agents, models and efforts
  (`sessions::starts`), and a file an agent there opens in Northroom opens here too, in a tab that
  waits (ADR-0024): it is among that drive's tabs, which are the same on both (ADR-0039).
- Large messages have lanes of their own in the link (`northroom_link::lanes`), so a film on its way
  does not hold up a key. A sender keeps no more on its way than the road holds: it sees from how
  long pieces take when a line forms, and sends less. What terminals write has one too (2026-12-29,
  `Lane::Output`), ahead of the logs and files, for what it can do there: be taken back. A program
  that wrote more than the road takes was shown from its first line to its last, seconds late, since
  up to 1 MiB waited here and as much again in the networking library's own buffer, and each time it
  caught up it was given 10,000 lines of scrollback. Now what has waited 60 ms is not sent, and the
  screen as it is goes in its place (`remote::service`). A session is given as its screen first when
  it is opened too. Its scrollback, a hundred times as much, follows once the link has kept up and
  nothing was typed for a second, makes way for a key, and is shown all at once (synchronized
  output); one that had to be taken back waits twice as long, up to 8 s. A computer that was not
  updated has output in the live lane and the 1 MiB, as before.
- **The computer is there with no window.** Northroom > Stay Reachable When Closed installs a
  program of the system's (`remote::stay`: a launch agent on a Mac, a systemd user unit on Linux, a
  line in the registry on Windows) that starts `northroom-host stay` as the person signs in. On
  Linux that program is in the AppImage, which is mounted elsewhere at each start, so the unit names
  the AppImage, whose `AppRun` starts it. It waits while the app is open, serves once it is closed,
  and gives way when it opens again: the app and the host hold the same locks as before. Windows
  starts nothing again that ended, so there `stay` runs the host as a program of its own, again and
  again, and the app starts `stay` as it opens should it be gone; the setup has both stop before an
  update and starts them after. A Mac or a Windows computer that is plugged in is kept awake while
  it serves. After a restart, a Mac and a Windows computer are reached once somebody signed in at
  them. A paired computer reaches it by its key, through a relay where the networks allow nothing
  else (ADR-0016), so no port is opened and nothing is set up. Forget Device says when each was last
  connected and cuts it off at once.
- A link is tried again the moment the network changes or the computer wakes
  (`northroom_link::Networks`), not at the end of a wait, and a try begun before that is given up
  unless it is answered at once.
- What a conversation's log gained is looked for on a timer while another computer follows it
  (`remote::logs`, every 25 to 100 ms): the bridge that writes it tells nobody that it did. Nothing
  is looked for while no other computer shows a conversation.
- **Why not video:** a remote desktop (Parsec, Moonlight, Chrome Remote Desktop) was weighed first
  (`Northroom/Plans/In progress/2026-12-23-remote-sessions/`). It sends every frame, needs a screen
  or a stand-in for one on the computer at home, shows that computer's window size and fonts, and
  every scroll waits for the network. It is the right tool for a program that is only pictures, and
  Northroom knows what it draws.
- **Measured (2026-12-23, macOS, one Mac, the link through a stand-in for a road of 20 Mbit/s):** a
  key's echo while a file was copied, in the middle and at the 99th of 100 (ms), before the lanes
  and with them: 637 and 853, 18 and 27 at a round trip of 1 ms; 634 and 850, 36 and 51 at 20; 643
  and 854, 73 and 81 at 60; 643 and 854, 130 and 141 at 120. The copy kept 18.2 to 19.6 Mbit/s. With
  1 packet in 100 lost at 60 ms: 72 and 176, and the copy fell to 1.4 Mbit/s.
  `scripts/computers-check.py` opens the same conversation, files and Home on both sides and
  compares the pictures: at most 1 pixel in 1,900 differs, by the smoothing of letters. Showing the
  other computer, its window drawn, takes 3 to 24 ms. After the program that serves was stopped for
  5 and for 40 seconds, as sleep stops it, the link was back 8 to 39 ms after it went on (no relay,
  the same Mac). Not measured: a real sleep, and two networks with a relay between them.
- **Measured (2026-12-29, Windows, one computer, the link through a stand-in for a road of 40 ms
  there and back that drops what waits over 100 ms, a made-up session of 10,000 lines):** how old
  what a far terminal shows is while a program writes 8 MB/s for 6 s, in the middle and at the 99th
  of 100, then how long after its end the last line shows, before a lane for output and with it: 1.1
  and 1.6 s, 1.2 s; 0.10 and 0.16 s, 0.10 s at 20 Mbit/s; 3.4 and 5.8 s, 16.4 s; 0.14 and 0.26 s,
  0.22 s at 2. Opening a session shows its screen after 0.06 s, before 0.54 (20 Mbit/s), and after
  0.08, before 3.6 (2). A key with nothing else on the road takes 42 to 43 ms both ways. 60 whole
  screens a second, which 20 Mbit/s carries, are 42 ms old and were 33: the price of leaving no line
  on the road. Not measured: two real networks.
- **Known limits:**
  - A folder shows the first 50,000 of its names. On Windows, a file with a name Windows can't have
    (`notes 10:30.md`) is not shown.
  - A file is copied whole before it opens: a long film waits for all of it. Over 512 MB it is not
    copied, and over 64 MB what is saved here is not written there.
  - A folder goes to another drive or program only as an archive (Compress), since what was not
    opened of it is not here.
  - A widget an agent there asks to see (`see_widget`, ADR-0030) is drawn by the app there, so with
    no window open there it is not seen.
  - A live page reads the files it was given and those beside it that are here; one that was never
    opened is asked for when the page asks for it. Each file a page reads is followed from then on,
    there as here, whenever the page reads it (2026-12-30; before, only those read by the end of its
    load were, so a widget that read its file a moment later went on showing the copy from before).
  - A database opened in a tab is copied as the one file it is: what a program that has it open
    keeps in the log beside it is not shown, and a change made here is refused there meanwhile
    (`remote::run::is_database_in_use`).
  - A terminal that writes faster than the link carries skips: it is given as it is by then, as far
    back as its scrollback goes. While it goes on writing so, and in the first second it is open, it
    has no scrollback here.
  - Windows' firewall may ask once whether `northroom-host.exe` may be reached. Refused, the
    computer calls out itself and is reached by the road that opens, or through a relay. Worked out
    from how the link is made (ADR-0016), not seen yet.
  - After a restart the person signs in at that computer once (a Mac with FileVault has nothing open
    before that). A laptop at home on its battery sleeps as its settings say, and so does a Linux
    computer.
  - What an agent changes inside a theme's own folder goes along with the next change of the look,
    not by itself. A theme only a later version of Northroom has is not put on by an older one.
  - Two files there whose names differ only in capitals or accents show as one on a Mac, whose disk
    holds one name for both.
  - The phone does none of this: it lists one drive at a time by its own messages, and has no need
    of a copy.
- **Rejected:** a server of ours that keeps the files or the sessions (ADR-0007); a relay of our own
  before the public ones are too slow for someone; a file system the system mounts (a kernel
  extension or a permission to ask for, and every program on the computer could stall on the link);
  a copy of the whole drive (Syncthing, a shared folder): it takes the room and the time of all of
  it to see one file.
