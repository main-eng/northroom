# ADR-0035: An agent is talked with by its maker's own voice, from the phone, where its maker lets another program use it

- The owner wants to talk with an agent from the phone, by the natural voice its maker gives it, and
  a button for that only where there is one (2026-12-28). A voice of ours for every agent, the
  phone's own reading out what the agent writes, was offered and turned down: "I dont think this is
  the same."
- **Codex has one to use.** `codex app-server` takes `thread/realtime/start` for a conversation that
  is open and gives the voice over WebRTC. What is asked aloud is done by the same agent, in the
  same conversation, with the same leave to ask for. Codex marks it experimental, takes only version
  `v3` over WebRTC from a person signed in with ChatGPT, and gives none to one signed in with a key
  (0.180.0). Claude has none: its Agent SDK (0.3.358) and its adapter have no call, and `/voice` in
  its terminal hears the computer's own microphone. The day an agent's adapter has a voice, its
  conversation says so and the button is there.
- **The bridge stands between Codex's adapter and Codex** (`northroom_bridge::voice`). The adapter
  has no way to ask for a call, but runs the program `CODEX_PATH` names. The bridge names itself,
  starts the real Codex and passes every line on as it came, with its own requests between them,
  numbered so that their answers are told apart. Nothing is patched, and a Codex whose answers are
  not what is read here has no voice and is otherwise the same.
- **The sound never passes through the computer.** It goes between the phone and the agent's maker.
  The computer passes on the offer and the answer the two connect by, so a call is as quick as in
  the maker's own app and Northroom has no recording of it. What is said is in the conversation as
  words, as it is said. Codex tells each few words within some hundredths of a second of the sound,
  and the whole once it is said, which can be twenty seconds later: shown only then, the words read
  as late and out of place (the owner's first call, 2026-12-28). The two may speak at once, so two
  parts can grow together. All of it is there as Codex tells it, unaltered, which is how Codex's own
  terminal app shows it (`codex-rs/tui/src/chatwidget/realtime.rs`): Northroom is the interface over
  what an agent's maker ships, and leaves out and corrects nothing (the owner, 2026-12-28). So an
  answer the agent writes and its voice then says is there both ways.
- **On the phone** a button stands where Send does while nothing is typed, and Stop stands there
  while the agent works. During a call the message box is the call: whether the person is heard, how
  long it has lasted, and its end. It goes on behind other screens and with the phone locked, so
  every other screen says it is on and ends it. The person is asked for the microphone at the first
  call, in words that say where the sound goes.
- **Not on the computer yet.** The button is for the phone, where typing is slow. The computer's
  message box has its microphone (ADR-0022).
- WebRTC is Google's, built for Swift packages by `stasel/WebRTC`, and adds about 12 MB to the
  phone's app. Apple has none of its own for an app.
