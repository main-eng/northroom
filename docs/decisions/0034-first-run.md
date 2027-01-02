# ADR-0034: The first run is a game's title screen: a theme, the AIs, a folder, and a first message

- Until 1.17.0 a person who opened the app for the first time saw a line, "Welcome to Northroom",
  and a button that chose a folder. It showed none of what the app is, and left a person with no
  agent installed at a window with no box in it. The owner turned down two rounds of quieter screens
  and took the third (2026-12-24), modelled on how games open: a painting fills the window, one
  thing is asked at a time in words as large as titles, and what is chosen is seen at once. The
  board is `Northroom/Plans/2026-12-24-first-run`.
- **The steps** (`core/src/first_run.rs`). The app's name comes up in a theme's painting, a lamp
  first and then the day. Then the theme, by its mood and its picture (below): each is put on as it
  is looked at, in the window itself. Then "Which AIs do you use?", all six at once, any number of
  them. Then where the work lives. Then the signing in, for the picks that want it. Everything can
  be done with the arrow keys, Space, Return and Escape (at the last step they reach its button too,
  past the last row), and a screen reader is told the question, the answers, which are picked and
  the themes by name. Any press goes past the opening, and with less motion asked for every step is
  there at once. A person whose chosen folder has gone is asked for a folder alone, in their own
  theme, and is told which folder is missing.
- **The themes come in seven moods of eight** (`first_run::themes`, 2026-12-29). Seven words stand
  over eight pictures at the window's foot: Cozy, Nature, Fantasy, Heroes, Games, Future and Quiet,
  the last with the app's own plain colours first. A press on a mood, or ↑ and ↓, puts on the theme
  that was last on there, or its first; ← → and a swipe go through all 56 across the moods. It took
  the place of one row of a round picture for each theme, 25 of them, whose pictures were 38 points
  wide in a usual window and had room for 51 at the least size: the owner had 156 more themes made
  and asked for a step that can hold more. Eight is what goes across the smallest window with each
  picture still worth looking at, 110 by 66 points. A mood is the gallery's collection of that name,
  so nothing lists the themes a second time, and a ninth theme in one has to take another's place,
  which a test holds. The 31 that came with it add 30 MB to the app. They were picked from those 156
  for a painting whose day and night have one layout, since one depth map serves both, and for room
  for a name. **Rejected:** all of them in a grid that scrolls, a search field and names under the
  pictures: this is a first look, and Settings has the whole gallery with a search.
- **Nothing is installed by the person** (`northroom_bridge::prepare`, `first_run::prepare`). As a
  person goes on from the agents, a bridge for each pick fetches what that agent needs, starts it
  and asks whether it is signed in, while the person answers the rest. What an agent's package needs
  to run is fetched too where the computer has none (`northroom_bridge::node`), so a computer with
  no Node.js and no terminal habits is enough. Signing in is a press on the agent's row, which opens
  the person's browser as the agent itself has it done; an API key is not asked for here. One left
  signed out asks in its first session, as before (ADR-0021). The app never sees a password.
- **Which agents.** Claude, ChatGPT (Codex), Gemini (Antigravity), Grok, GitHub Copilot and
  OpenCode, by the company's name and then what runs. Cursor is not a row of its own: it is part of
  Grok since 2026-11-30, and Grok's row says so. One found on the computer says so, and the first of
  those is picked already. The first picked is the default, and says it is once there are two; where
  that one is left signed out, the first that is ready is. The picks are kept in the settings file's
  `agents`, which the new-session menu lists.
- **The folder.** Documents where there is one, or another, picked in the system's own window. Under
  the question it says that more can be moved in later by asking. On Windows it is where the system
  says Documents are, which OneDrive moves on most new PCs, and it is asked whether files can be
  added there: until 2026-12-27 its read-only mark was read as a no. Windows gives that mark to
  Documents, Desktop and Downloads on every PC, for their icons, so everyone who picked Documents
  there was told to choose another folder (`selection::takes_files`). Desktop is not offered: the
  owner saw it as a place things land, not one where work lives. The whole home folder is not
  offered either, though the owner asked whether it should be the only one: an agent works in all of
  the folder it is given, and that one holds the keys and passwords of everything else. A person who
  picks it, or one around it, is told so and can use it all the same.
- **The name stands in the painting** (`skin::title`, `scene::title`, `title.wgsl`). A skin's
  `title` says where in its painting its name goes, how large, in which weight, and how deep: what
  the painting's `depth` has nearer covers the letters and throws a shadow on them. The letters are
  drawn once for the window's size by the skin's heading face, and set in the scene on the GPU,
  which also runs the opening, one place arriving over another from its far end to its near one, the
  painting going out of focus behind a question, and the window's glass coming up at the end. This
  is a pipeline of its own, made as the first run begins and gone after it, so the everyday scene
  costs what it did. A skin with no `title` has its name set at the usual place, one with no picture
  stands on its own ground, and a computer that cannot draw scenes shows the name in plain type.
- **After it: one message, and no tour.** The start box holds "Make me a to-do list I can keep
  here", selected, so Return says it and typing puts other words in its place. The first widget
  shows itself: Home comes in place of the conversation that made it, if that is still what the
  person looks at (`sessions::tools::pin_first`). A person who has a widget knows where the next one
  goes, so this happens once.
- **Rejected:** a tour, tips and a checklist: people skip them, and the first message shows the same
  by doing it. Making one AI the choice, with the others behind it: people have what they pay for. A
  price beside each AI: it changes, and would be wrong in an app already installed. Asking for the
  AI first: what a person sees first should be what the app looks like.
- **Checked** by `scripts/first-run-check.py`, which takes five made-up people through it with
  stand-in agents, and in a scratch home with nothing installed with the agents themselves
  (2026-12-24): all six were fetched and started, OpenCode was ready with no account after 16
  seconds, and the other five came to where they want a person. OpenCode's free model then made the
  to-do list from the first message, which stood on Home after 4 minutes and 45 seconds. On Windows
  (2026-12-29) the theme step was gone through by keys and by pointer and all 56 themes were looked
  at by day and by night, up to the AIs and back; the answers there had stood in the system's own
  face, since DirectWrite took the style of a face the app makes for a part of its family's name
  (`kit::fonts::names`). **Not checked:** a sign-in finished with a real account, for any of them,
  the first run on Linux, and on Windows what comes after the AIs.
- **Only a person who never chose a folder is new.** One whose folder is gone, could not be opened
  or is named in a settings file with a mistake in it is asked for a folder alone, and their theme
  stays. The theme picked here has no age (`ffi::first_appearance`): once this computer is linked to
  one the person made their own, that look comes here and not this one there (ADR-0032). Two
  computers that both only have their first theme keep one each, until the look is changed on
  either.
