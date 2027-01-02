# ADR-0017: A session's shell runs under a keeper, so it outlives the app

- Each session's shell runs under a keeper: a small program of its own (`northroom-keeper`, beside
  the app's) that opens the terminal, starts the shell on it and passes bytes between the two and
  the app. The app quitting, updating or crashing ends none of them: the shell and the agent in it
  run on, and the app that starts next joins the keepers still running and shows each session as it
  is, with its screen, its scrollback, what its agent is doing and asks, and its shell taking what
  is typed.
- Only the person ends a session (ADR-0005), and now that holds for the program too. Quitting asks
  nothing for a session a keeper holds, since nothing is interrupted. Ending a session ends its
  shell as closing its terminal does, and its keeper goes with it.
- The keeper knows nothing of Northroom: no emulator, no agents, no files. What it says and hears is
  a handful of lines written down in its crate (`crates/northroom-keeper/src/lib.rs`) and is an
  outside contract: a keeper started by one version is joined by the next, so nothing in it changes
  meaning. That is why an update never has to restart one.
- The app gets the terminal itself from the keeper, so it sets its size and sees which program holds
  it as for a shell it runs. A Windows console can't be handed on: there the app tells the keeper
  the size, and knows the program by the shell's process, which the keeper names. Agents report
  through the terminal they run in (ADR-0005), so an agent that outlived the app keeps reporting
  with nothing changed.
- The keeper keeps the shell's last output for the next app to join. While an app is joined it
  writes the keeper a head now and then, and as it quits: the emulator's state as bytes, with the
  program's last reports about itself. A joining app is shown the head, then what the shell wrote
  since.
- Each session's socket is in the app's folder, named from its drive and its id, and only the person
  can open it. A check's sessions end with it unless it names a folder for keepers (`NR_KEEPERS`).
- A session whose keeper is gone at the next launch, as after the computer restarts, comes back as
  before: a new shell that shows its last output and opens its agent's conversation again. What it
  needs for that stays on disk until the next quit replaces it or the person ends the session
  (2026-12-26): Windows ends the host with no window without a word as it restarts, and no program
  is told of a power cut. An agent the person left before such an end so opens again, until the next
  quit.
- On Windows (2026-12-26) a keeper, and the bridge of an agent in its session, run from copies of
  their programs in the folder of the keepers' sockets, one for each version, since Windows replaces
  no program that runs and an update must end no session (`sessions::kept`). The copies of other
  versions go once nothing runs them. An app that runs as an administrator starts no keepers: its
  shells would take what any program of the person's types, long after it closed.
- Known limits: with the app quit nobody reads what an agent reports, so there are no notices and a
  paired phone reaches nothing until the app runs again. A shell that writes more than the keeper
  keeps (4 MB) with no app joined loses the oldest of it. A turn that finished before the app left
  shows as finished again when it returns, until it is looked at. Taking the app away ends no
  session: they run until they are done, or the person signs out. Where the app's folder is so deep
  that a socket's path would not fit (103 bytes), sessions run without keepers.
- **Why:** an update, a crash or a quit cut every agent off mid-turn, and the conversation it
  resumed was not the work it was doing. People leave agents running for hours; an app that ends
  them to update itself is one they stop trusting with long work.
- **Measured (2026-12-02):** a keeper is one process of about 1 MB with one dependency (`libc`).
  Leaving and rejoining a session with a shell at work lost nothing in the tests (`terminal::tests`,
  `crates/northroom-keeper/tests`).
- **Rejected:**
  - One background Northroom with no window that holds every terminal, its activity and the phone
    link (as tmux's server does): it holds most of the app's rules, so most releases would have to
    restart it, which ends the sessions it was for. ADR-0019 adds a Northroom with no window that
    holds none of them: the keepers still do, so it restarts freely.
  - A keeper that only holds the terminal open while the app reads it (as iTerm2's does): with the
    app gone nobody reads, so an agent that writes stops until the app returns, and a crash leaves
    no screen to show.
  - An emulator in the keeper: the screen would be exact with no head from the app, but the keeper
    would change whenever the emulator did.
  - A command for people or agents to list, read or type into sessions: a Northroom-only tool
    (ADR-0005).
  - Asking on quit whether agents should keep running: a question on every quit, for the answer the
    rule already gives.
  - Sockets in the system's temporary folder: it is cleaned of what has not been used lately, and a
    keeper nobody can reach is an agent nobody can end.
