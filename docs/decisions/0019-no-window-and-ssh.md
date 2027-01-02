# ADR-0019: A computer nobody sits at runs Northroom with no window, reached through SSH

- **Superseded in part by ADR-0032 (2026-12-23):** a machine's files and sessions show as its whole
  drive, in place of this computer's, and follow as they change. How a machine is reached, how the
  host is copied there and who serves its sessions stand as written here.
- `northroom-host` is the core linked with no shell (`remote::host`, `crates/northroom-host`),
  beside the app's program and the keeper. It opens the drive, runs the sessions under their keepers
  (ADR-0017) and answers devices by the rules the app answers them by (`remote::service`): one set
  of rules, as ADR-0001 says. It stays until it is told to stop, so sessions are read and their
  agents heard while nobody is connected. Stopping or replacing it ends no session: the next one
  joins the keepers.
- Another computer reaches it over a connection the person makes:
  `ssh <machine> northroom-host connect` joins that connection to a socket in the app's folder that
  only the person can open, starting the host when none runs. The messages are the phone link's,
  framed the same (`docs/phone-link.md`). SSH signs in, encrypts and proves which computer it is, so
  there is no pairing, no key of ours and no relay, and nothing listens to a network.
- Northroom > Connect Over SSH… takes what `ssh` takes (`user@host`, a Host from the SSH config, a
  port after a colon). The machine is kept with the paired computers, under the name the person
  reaches it by, and listed with them in the sidebar: its sessions open as terminals here, a new one
  starts there, and ending one here ends it there. A machine that can't be reached is tried again,
  and says why under its name in `ssh`'s own words. `ssh` runs with `BatchMode=yes` and asks
  nothing.
- A machine with no host gets this computer's copied to it, with the keeper, into
  `~/.local/share/northroom/host/`, when it is the same system and processor. `connect` is told
  which version asks (`--wants`); a copy older than that says so and is replaced, and the newer copy
  stops the older host that runs. A host that came inside the app there is left to that app's
  updates.
- One program serves a computer's sessions at a time and holds a lock in the app's folder
  (`serving.lock`): the app while its window is open, else the host. The app listens at the same
  socket, so a computer is reached the same way either way. An app that starts tells the host to
  stop and joins the sessions it leaves.
- The machine's drive is listed under its name in the sidebar, as one folder that opens in place
  (`remote::reach::files`). Only open folders are listed, again every 3 seconds, so the rows follow
  what an agent there writes. An open folder starts with the row that starts a session in that
  folder (`start` with `folder`), and a press on a file copies it here, under a folder named for the
  machine and the folders the file is in there, and opens the copy. A paired computer with its
  window open gets the same rows.
- The copy stays that file (`remote::reach::mirror`): saved here it is written there (`write`), and
  written there it is copied here again, within the 3 seconds. A write there is taken only while the
  file is still what the copy was made from (`was`), and a copy is replaced only while it is still
  what was last matched, so neither side's change is written over: a file that changed on both sides
  is named under the machine and left until the person takes the machine's by choosing it. A file is
  known by its folders' names and its own, since an id there lasts only one run of that Northroom. A
  copy deleted here, or whose file is gone there, is only forgotten.
- `welcome` now says the computer's version and which newer messages it takes (`can`), since the two
  ends are no longer one install: a computer is asked only what it lists. The first such messages
  are `end`, a `folder` on `start` (`start-in`) and `write`. A listed file now says when it was
  written (`changed`).
- **Why:** agents are left running for hours on machines that are not the laptop: a server, a
  desktop at home, a rented box. Until now the other computer had to have the app open in a window,
  so none of those could be one. Herdr's machines are the model (a core with no window on each
  machine, reached over SSH, installed for you); what is kept from ADR-0016 is the message set, so a
  phone and a computer speak to a host exactly as to the app.
- **Measured (2026-12-04, macOS, one Mac):** over a real `sshd` on this Mac with a separate home and
  app folder, the app added a machine from the dialog, copied the host (22 MB) and keeper there,
  started a session and typed into it, in about 12 s from launch. The host stopped and started again
  with the session's output and shell intact. The app opened on the served folder took the lock from
  the host, answered the same `ssh` line itself, and the host came back at the next connection after
  it quit. The host is one process with no window; a keeper is as in ADR-0017.
- **Measured, files (2026-12-04, macOS):** in the app, a page of the machine opened from its row;
  words typed into it here were in the file there within 8 s; a line an agent's shell appended there
  showed in the open tab here within 9 s, with the tab still on the page. The same held from the Mac
  app against the Ubuntu server below: the copy saved on the Mac was the file on the server within 8
  s, and a line added on the server was in the copy within 9 s.
- **Measured on Linux (2026-12-04):** the host and keeper build on Ubuntu 24.04 (arm64; host 25 MB).
  From the Mac app, a bare Ubuntu server in a container reached over `ssh` got the Linux host copied
  from `hosts/Linux-aarch64/`, said `libsqlite3.so.0` was missing, and once the libraries above were
  installed listed its home folder, started a session in a folder of it (`/home/ada/work`) and kept
  the session under its keeper after the app quit. The core's `remote` tests (91) and the link's (8)
  pass there; they need `nc`, which CI's Linux packages now include. x86_64 was not run.
- **Known limits:**
  - A machine of the same system and processor gets this computer's own host. One of another system
    gets the host kept for it in the app's folder, under `hosts/<system>-<processor>/` as
    `uname -sm` names it (`hosts/Linux-x86_64/`); no release puts one there yet, so until the Linux
    host ships as a signed download this app checks (ADR-0010), a person puts it there. Without it
    the machine says which it needs and where.
  - On Linux the host links what the app links, so a server needs SQLite, GStreamer and its base
    plugins' libraries
    (`libsqlite3-0 libgstreamer1.0-0 libgstreamer-plugins-base1.0-0 libunwind8 libdw1` on Ubuntu
    24.04) until media is left out of a host's build. A server without one says which to install,
    under its name.
  - A sign-in that needs a password or a code typed fails; keys or an SSH agent work.
  - A Windows computer is not reached through SSH: its host has no socket of its own, and few run a
    server for it. It is reached by its key, once paired (ADR-0032).
  - The host's drive is the folder chosen on that machine, else the home folder; it is changed
    there, in the settings file (ADR-0014) or with `serve --drive`.
  - A machine's file is still a copy in this drive that is kept in step, not the file itself shown
    from there: it takes room here, follows within 3 seconds and only while the machine is
    connected, and a file over 64 MB is not written back (over 512 MB, not copied). A file made,
    renamed or deleted here is not made, renamed or deleted there. A session there shows its agent's
    mark and what it is doing on its row in the sidebar, not yet on its tab here.
  - Where the system ends a person's programs when they sign out (systemd with `KillUserProcesses`),
    the host and its sessions end with the SSH session.
  - An app from before the lock (1.5.2 or earlier) that is open on the machine is seen by the host,
    which then refuses to start so it takes no session from that window.
- **Rejected:**
  - The app's own program started with no window: on Linux it loads the window system's libraries,
    which a server has none of.
  - A small host written apart from the core: the rules for sessions, agents and files would exist
    twice (ADR-0001).
  - A port of our own to listen at: sign-in, encryption and host keys to get right, where SSH
    already has the person's.
  - Downloading the host on the other machine from the internet: nothing there checks it is ours
    (ADR-0010).
  - A host that always runs on the person's own computer behind the app: the keepers already keep
    the sessions, and the app would have to reach its own sessions through it.
  - Asking before the host is copied: the person typed the machine to connect it, and the dialog
    says the copy is made.
