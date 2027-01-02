# ADR-0020: A session whose agent the app runs shows as a conversation

- A session whose agent the app's bridge runs (ADR-0021) shows as a conversation, drawn in place of
  its terminal's grid: what the person said, what the agent said as formatted text, and what it did
  as short lines of steps that open into a list, where a step opens to what its tool was given and
  what came of it. Every other session is its terminal. There are not two faces of one session to
  turn between (2026-12-10): View ▸ Show Terminal is gone, and ⌥⌘U is only the command that shows a
  file as its source.
- The conversation is read from the log the bridge keeps (`sessions::history::bridged`), which is
  every message the app and the agent passed. One store holds the readings for the desktop and the
  phone link (`sessions::conversation::readings`), read in pieces of 4 MB. No file is found or read
  on the thread that draws: one thread catches the conversations on screen up, five times a second
  while their agent works and for two seconds after, and not at all otherwise. An answer shows as it
  is written, in the pieces that came since the last catch-up.
- The core lays the conversation out and the shell paints the marks (ADR-0001). What the agent said
  is Markdown set by the page's own layout (`page::layout`), so there is one Markdown drawer. Only
  the parts in view are laid out; the height of the rest is estimated, and the view is kept by its
  distance from the end, so it stays at the newest part while that grows.
- The agent's options and commands are called from the message box
  (`sessions::conversation::commands`). While what is typed is `/` and a name, what it could be is
  listed over the box: first the options the agent says it has (its model, effort, mode and the
  like, each with what it is set to now; one the agent turns on and off, as Claude's fast mode, has
  the values On and Off), then its commands. Up and Down light one, Return or a press picks it, Tab
  types it out to be given words, Escape puts the list away. The pointer works the list too, as it
  does the answers to what the agent asks and the files `@` lists, which are the same list
  (2026-12-21): the row under it lights as it moves and is pressed with the hand, so the row lit is
  always the one Return or a press would pick; as it leaves the list, the row the keys lit is lit
  again, so a pointer that crossed the list on its way elsewhere never leaves Return picking another
  answer. Past eight rows the list scrolls by trackpad or wheel, point by point under its top and
  bottom edges (`commands::Lead`), with the app's own scrollbar, which shows a moment as the list
  opens so that the person can tell there is more; a gesture begun on the list scrolls it alone,
  momentum too, and never the conversation under it, and the keys scroll it only as far as brings
  the row they light into view. Why: the owner, 2026-12-21, "I should be able to put my cursor over
  the options to click. There should also be a scrollable container. Right now I need to use the
  keyboard which is weird": a press picked a row, but nothing lit under the pointer, the wheel
  scrolled the conversation under the list, and the rows past eight could be reached only with the
  keys. Copied: the pointer moving the selection, as cmdk's command menus do; macOS's overlay
  scrollbar and the flash it gives as a scrolling view appears; a browser's scroll latching, which
  keeps a gesture with the view it began on. Picking an option lists its values, and picking a value
  sets it, which the agent is told as a setting and not as words. The agent supplies its commands
  and settings. The app can add the file picker, a fresh conversation and the list of earlier
  conversations (ADR-0021).
- A skill is called by its own mark, `$`, wherever it is typed, and not by the mark that begins a
  command (2026-12-20, `sessions::conversation::skills`). Codex's adapter lists each of Codex's
  skills among its commands with that mark in its name (`$agents-sdk`; 87 of its 98 rows on the
  owner's computer, adapter 2.16.1), which is how Codex's own program calls one, anywhere in what is
  said. Typed after `$` at the start of a word, the skills whose name it could be are listed over
  the box with what each is for, those that begin as typed first; picking one types its name out in
  place of what was typed of it, and the person goes on with what they say, as with a file named
  after `@`. It is said to the agent as words, mark and all. The list after `/` leaves the skills
  out. An agent that names nothing with the mark (Claude, whose skills are plain commands) lists
  nothing after it, and a word such as `$5` is a word. Why: listed as `/$agents-sdk`, a skill filled
  the command list eight rows at a time, and picked there it was said as `/$agents-sdk`, which
  Codex's adapter passes on as words that call nothing (its `classifyPrompt` takes a name that
  begins with `$` as no command). The owner's approval of
  `Northroom/Plans/2026-12-20-agent-controls-audit.html`, card 3. Copied: Codex's own program, where
  `$` opens its skills. Left out: a row for skills in the list the button at the box's left opens,
  since the agent's own `/skills` says what it has. Not checked with Codex itself: that it runs a
  skill named so in words sent through its adapter, which the stand-in cannot show.
- What the agent is set to is in the message box, left of the microphone: its model, as the agent
  names it, in the quiet colour of what the empty box says ("Opus 5.6"; 2026-12-28,
  `sessions::conversation::options`). Beside it is only what is set for this conversation alone, in
  the text's own colour: a mode other than the one a new conversation opens with ("Plan Opus 5.6"),
  and the hardest thinking (Max, and Codex's Ultra). The effort is in the menu, the usual mode in
  the plus's list, and the pointer resting on the word is told all of it ("Opus 5.6 · Xhigh ·
  Auto"). The start box says the model a session would start with in the same place. **Why:** the
  owner, 2026-12-28: "too much is happening … there's like five options on the right side", of the
  mode, the model, the effort, the microphone and the button that sends. In 327 of their Claude
  sessions from 2026-12-10 on, the model changed after the first words in 3, the effort in 8 and the
  mode in 8, always from Auto to Bypass permissions; in 59 of Codex's since November, never, in 2
  and never. A word nobody acts on is noise, and one that shows only when something is unusual is
  read. **Learned from:** Amp, which hid the model behind one dial in July 2026 and named it again
  that November ("we decided to stop hiding the model"), so the model stays. **Rejected:** no word
  at all, with the settings behind the plus (what Amp went back on); an icon for each (as many
  things as before, and none says what it is); the microphone and the button that sends in one place
  (rejected on 2026-12-10, below, for what still holds: a person who typed could not say a second
  sentence). **Limits:** where what a new conversation opens with is not known, the mode is named.
  **What the command that began it asks for is not named** (2026-12-31, `options::usual`): in a
  conversation begun by `claude --dangerously-skip-permissions`, "Bypass permissions" is as usual as
  Auto is in one begun by `claude`, and it is Auto that is named there, once Shift-Tab sets it. The
  same holds for an effort the command asks for. The bridge writes what the command asks for in the
  first line of its log (`opened`, `sets`), so the box has it before the agent is there, on another
  computer too, and no word comes up late; a model the command names is there from the start as
  well. The pointer resting on the model still says the mode. **Why:** the owner, 2026-12-31, whose
  every session begins with that command: "this is showing up in that chat input when the normal one
  doesnt. Also it sometimes takes a little to load. I dont really want that to show up here." Until
  then such a mode was named, as that conversation's alone; the word came up 2.9 seconds after the
  conversation did on their PC, and it was one they had asked for by picking the row. **Rejected:**
  carrying the mode to new sessions as the model is (still no, for the reason in the next point);
  hiding Bypass permissions always (switched on midway, it is the word most worth reading). From
  2026-12-23 until then the box said all three ("Manual", "Opus 5.6 High"), the model and effort as
  one word to press and the mode as one before it; what follows is of that day where it is not
  amended. A press opens one menu over the box, its right edge at the word's, with no headings
  (amended later on 2026-12-28, `options::menu`): the first four models and the one in use, and the
  rest behind "More models" (five of them all show, since a fifth row is no longer than the one that
  would list it); then one row for the effort, slid along a scale from the least to the hardest
  (`menus::Slide`, drawn as below); and in the start box one row for the agent, with the others
  behind it. The scale is dragged, pressed, or stepped with ← and →, the menu stays open, and the
  agent is told once: as the pointer lets the handle go, or as the menu closes after the keys (else
  an effort gone through on the way to Max was set, and kept for every new session). The efforts are
  the agent's own list but for what is not how hard it thinks: Claude's "Default", which is another
  name of one of them, and Codex's "Persistent". Max and Codex's Ultra are not on the start box's
  scale: they are for one session alone, so a press on one there would do nothing. "Default
  (recommended)" is behind "More models" for the same reason, until it is the one in use. What is
  not in the menu is still in the list `/` and the plus open. The mode is not in it: Shift-Tab sets
  the next, and one named in the box opens the list of them. Resting on the word says that Max or
  Ultra is for this session only while it is set, unless new ones open with it too. **Why:** the
  owner, 2026-12-28, of the menu built that morning, which had a heading over each part, six efforts
  side by side and the mode under them: "I dont really like the UI/UX of the menu". Three headings
  named what was plain without them, and six words on one line had to be read to find an order the
  eye sees on a scale. **Copied:** Codex, which slides from Light to Max in a menu and keeps
  Persistent off its scale, Replit, whose slider is under the list of models with the level's name
  beside it, and Claude, whose menu is the models, "More models" and one row for the effort.
  **Rejected:** a row that opens a list of the efforts, as Claude's (a second menu for five words in
  a fixed order); a heading for each part. **How the scale looks** (later on 2026-12-28,
  `menus::glide`, kit `menu::slide`): a pill 28 points thick, as wide as the menu, under a line that
  says "Effort" and the name of the step in the theme's accent. A white handle a little taller than
  the pill goes on it, with a dot for each step; the part behind the handle is filled with the
  accent, and what falls or floats in the theme's own scene drifts in it (petals, rain, snow,
  embers, dust), more of it and faster the harder the agent thinks. The handle follows the pointer
  between the steps and springs to the nearest as it is let go, the step's name rolls in from the
  side it lies on, and the last step glows and throws a few sparks. A theme whose accent is its
  text's colour fills with grey, or the white handle would not be seen, and only a light passes over
  it. **Why:** the owner, 2026-12-28, of the thin line and dot the menu had that afternoon: "The
  slider is really uglt I want something lke openai's maybe like a theme based slider thats thick
  with animations". They tried it on a page before it was built and said yes. **Copied:** OpenAI's
  in Codex: the thick pill, the dots in it, the white handle and the name in colour over it; what
  drifts in it is the theme's (`Moves::falls`). **Rejected:** one blue in every theme, as theirs (it
  would be the only blue in most of the 24); movement for as long as the app is open (the menu is up
  for seconds, and what is closed draws nothing). **Limits:** it moves by itself only while its menu
  is open, the window is in front and the theme may move; with Reduce Motion it stands still and the
  handle is at once where it is put. Typing `/model` lists the same values in the list over the box.
  With more than one line typed, the words go across the box and its buttons in a row under them
  (`layout::Lines`): beside the words they would leave a long message two thirds of the width. Which
  of the two it is, is decided at the narrower width always, so a box does not go back and forth as
  a word is typed and taken out. In a narrow pane the effort goes first, then the model, and a mode
  that is named stays, since it is named for being unusual (2026-12-28; the mode went before the
  model), so that what is typed keeps 200 points. An option of any other kind is only in the list
  over the box, as before. **Why:** the owner, 2026-12-23, of the words under the start box over a
  skin's picture, on a dark ground of their own: "Is this my theme that has this background on these
  icons? … it just looks odd". Under the box they were on nothing: a session's pane is glass and
  could carry them, and Home's picture could not, so they got a ground there that no other screen
  has. In the box they stand on the box's own. **Copied:** Cursor, Factory, opencode, Conductor and
  Antigravity, which have the model in the box beside the button that sends. **Rejected:** no
  ground, with a shadow under the letters (hard to read over a bright picture); a ground of glass (a
  second box under the box); the row over the box (where files, the gap check and the tray go). It
  replaces the "row of the agent's options" rejected on 2026-12-10 (below): that was a dropdown for
  each option under every conversation, and this is one or two words. **Until the agent has opened**
  they name what its next conversation opens with (`history::opens_with`, from the bridge's `next`,
  below): an agent takes 0.36 to 0.92 seconds to say it (the owner's eight sessions that day), and
  the words came up blank and filled in late. They take no press until the agent is open and set,
  and none show while it asks to be signed in to. Before an agent's first conversation there are
  none until it says. Which option is which is what the protocol's category says (`model`,
  `thought_level`, `mode`), never its name.
- Under the message box, while a limit of the person's plan is nearly used up, is one line that says
  how it stands (2026-12-20, `sessions::conversation::footer`): from `history::LIMIT_NEAR_PERCENT`
  (80) of it used or the agent's own warning, which limit, how much of it is used and when it starts
  over, in the person's time ("Weekly limit 81% used · resets Tue 1:00 PM", in the warning colour),
  and one used up in the colour of what failed ("5-hour limit reached · resets 3:00 PM"). Of several
  it tells the one used up, then the one most used; one whose time to start over has passed is not
  told, since how it stands since is not known. The limits are what the agent last pushed
  (`quota/status_update`, which Claude's and Codex's adapters send), read from the log like
  everything else of the conversation, so nothing of Northroom's own is kept (ADR-0007). The box is
  16 points over the window's foot, and higher only while the line shows (2026-12-23; it kept the
  line's room always while the line also said what the agent is set to, which is in the box now).
  Why: a limit could be seen only when a turn failed for it; the owner's approval of
  `Northroom/Plans/2026-12-20-agent-controls-audit.html`, card 1. Left out: how full the agent's
  context is and what a turn cost, which the card did not ask for; a limit's bar; the phone (Open).
  Not checked with a real agent: the stand-in sends the limits in the shape Claude's adapter was
  seen to send them.
- A new session starts with the model and the effort the person last picked in any session of that
  agent's (2026-12-23, `northroom_bridge::next`). The bridge sets them as a conversation opens,
  before anything is said in it, over what the agent's own settings say; one the agent no longer
  lists or refuses is passed over, and the conversation goes on. The mode is not carried: it is what
  the agent does without asking, and Bypass permissions picked for one job would leave every later
  session asking nothing. Max is not carried either: it is the costliest, picked for one hard task,
  and the list says "This session only" beside it. Nor, since 2026-12-28, is Codex's Ultra, which is
  Max with parts of the work handed to more agents: it is one step past Max on the menu's scale, so
  a slide too far would have stayed for every later session. Sessions already open stay as they are,
  and so does one taken up again. What a command names (`claude --model opus`) is that session's,
  over what is carried, and is not carried itself. The words in the box say it while the pointer
  rests on them. The bridge keeps it, with what the last conversation opened with, in a small file
  for each agent beside its logs (`agents/next/claude-acp.json`), as `last-agent-command` keeps
  which agent to start; it sees every pick, the phone's too. While a bridge that stopped holds that
  file's lock, what is picked is noted in a file beside it, which every program reads with it and
  the next to have the lock puts in. **Why:** a pick lasted one session, and the only way to change
  what new ones start with was the agent's own settings file, which few would find (the owner: "How
  would they change defaults?", then "decide what is best"). **Copied:** Claude Code, whose `/model`
  picker saves the model and the effort as the default for new sessions, but not Max
  (code.claude.com/docs/en/model-config, read 2026-12-23); Cursor's "Last Used" default model, whose
  users complain when a new chat ignores it. **Learned from:** a report that Claude Code's `/effort`
  changes a permanent setting without saying so (anthropics/claude-code#64693, its title only), so
  here it is said. **Rejected:** a settings page or a "make default" button (one more thing to find,
  for what the last pick already says); writing the agent's own settings (its program in a terminal
  would change unasked); an effort for each model, as Claude Code keeps (the last session changed is
  easier to foresee); a prompt after each pick. **Limits:** a model or an effort changed later in
  the agent's own settings file does not show in new sessions once one was picked here; an agent
  that offers no model or effort as options has nothing carried; the phone does not say it.
- What the person said is edited from a pencil at its left, which shows while the pointer is level
  with those words (2026-12-20, `sessions::conversation::screen`, `history::bridged::back`). A press
  puts the words in the message box and a line over the box says "Editing an earlier message.
  Sending it removes what came after; files stay as they are.", with the key that ends it, Esc, at
  its right; nothing of the conversation changes until the words are sent. Sent, the agent first
  goes back to before them and forgets what was said from there on, the conversation shows a step
  where it went back ("Went back to here. Changes to files were kept."), and the words are said from
  there. Every file stays as it is: only the conversation goes back. The bridge asks by the
  protocol's own request (`session/rewind` with the place the agent named, a `cursor_update` with
  `rewind` among what it can do; a draft of the protocol that Claude's adapter 0.118.1 takes), notes
  each place with the request that said the words it is before, and holds what is said meanwhile
  until the agent has answered. Before the first thing said the agent names no place: there a new
  conversation begins, as `/clear` begins one, which is what there was before it, so that much works
  with every agent. The pencil shows only where one of the two is so, while the agent rests and asks
  nothing and the box holds no draft or attached files, and never before a compaction, which Claude
  does not go back past. An agent that refuses says why in its own words, the conversation stays as
  it was and the words are said at its end. Why: a wrong turn could only be talked out of, or the
  whole conversation cleared; the owner's approval of
  `Northroom/Plans/2026-12-20-agent-controls-audit.html`, card 9. Copied: the pencil beside a
  message and the cut on sending, not on the press, as ChatGPT and Cursor have it; the conversation
  alone going back, the first of the two ways Claude's own program offers. Rejected: saying the app
  is JetBrains AIR, the only client Codex's adapter 2.16.1 goes back for (`_session/rewind`, behind
  `clientCapabilities._meta.jetbrains.air`): it also changes how that adapter and Claude's report
  steps and the agents an agent starts, which the conversation reads in the protocol's own form, so
  with Codex only the first thing said is edited until its adapter takes the protocol's request;
  cutting the conversation on the press (one slip would lose it); putting the files back too (the
  agents' checkpoints are their own, and a file changed since would be lost). The pictures that went
  with the words are attached again (2026-12-26), and go with the words when the editing is given
  up. Left out: other files that went with them, which stay as their names; the phone (Open). Not
  checked with a real agent: the stand-in names places and goes back as Claude's adapter's code was
  read to.
- An answer is read aloud from a speaker beside the button that copies it, under what the agent said
  last in a turn, shown while the pointer is on the turn (2026-12-20, `aloud`,
  `sessions::conversation::screen`, the kit's `platform::mac::speech`). A press has the voice read
  the answer; while it reads, the button is a square, and a press on that stops it at once. The
  voice reads one thing at a time: a press on another answer's speaker reads that one in the first
  one's place. Which answer is being read is the app's and not a view's, so a tab shown again still
  shows the square, and the voice goes on while another tab is looked at; it stops when the
  conversation's session ends. **What is said is the app's rule, not the voice's**
  (`aloud::speakable`): one line a heading, paragraph, list item, table and code block. A code block
  is not read ("There's a code block here." is said in its place), a table is named by its columns,
  a link is its words, a path is its last name, a commit's hash is not read, and what a programmer
  writes one way and says another is written as it is said: "v1.13.0" is "version 1 point 13 point
  0", "--add-dir" is "dash dash add dir", "client.rs" is "client dot R S", "GPUI" is "G P U I",
  "40x" is "40 times", "2026-12-19" is "December 19, 2026". The measured test (2026-12-20,
  `Northroom/Research/research_notes/Read aloud/notes.md`: three voices on ten real answers and
  forty probe sentences, written back by the app's own scribe) found every voice misreads these
  ("adhere" for `--add-dir`, "forty bucks" for `40x`) and that the rule mattered more than the
  voice; the forty sentences are the rule's test. Short words in capitals that are words ("NOT",
  "RAM") come from a list in the rule; any other of up to four capitals is spelt. The words are
  English, as the app is (ADR-0001). **The voice is the system's**, the one the person chose (System
  Settings ▸ Accessibility ▸ Read & Speak; Samantha as shipped), through the one
  `NSSpeechSynthesizer` the app already had for Edit ▸ Speech: no download, no helper, nothing to
  license, sound in about a hundredth of a second (measured on `AVSpeechSynthesizer`, which gives
  the same voices). Apple marked that class deprecated in macOS 14 in favour of
  `AVSpeechSynthesizer`; it works on macOS 27, the voice is behind four functions in one file
  (`start_speaking`, `stop_speaking`, `speaks`, `has_voice`), and the day it goes that file changes
  and nothing else. That voice takes words between two pairs of square brackets as orders to itself,
  so the rule never gives it any. A check hears nothing: with `NR_VOICE_MUTE` the voice speaks at no
  volume. Since 2026-12-30 Windows and Linux read aloud too, behind the same four functions. On
  Windows it is SAPI with the voice chosen in Settings ▸ Time & language ▸ Speech: SAPI by itself
  knows only the voices of the old Control Panel, so the app gives it the chosen one. On Linux it is
  Speech Dispatcher, the service desktops and their screen readers speak through, spoken with over
  its own socket (SSIP); a system without it shows no speaker. Rejected: a hands-free call and the
  agents' own voice modes (the owner, 2026-12-20: no to both); reading while the agent still writes
  (an answer is read once it is whole); a neural voice now (Phonon 31m-en, the measured pick among
  them: a 65 MB download and 200 to 290 MB of memory for a voice the scribe heard no better, 4.7
  words wrong of 100 against Samantha's 4.3; Kokoro: 1 GB of memory, ONNX Runtime again, a GPL
  fallback). Phonon replaces the system's voice behind the same four functions if the owner's ears
  prefer it (`Northroom/Plans/2026-12-20-read-aloud-voices.html`, two answers waiting: which voice,
  and whether a code block is named or passed in silence). Not checked: how it sounds; any speaking
  through a real speaker (every check ran at no volume); that the voice stops when a conversation is
  ended.
- What the agent asks the person is listed over the message box in the same list, under what it
  asks, set in the lines it takes, with the choices the agent gave (allow, always allow, deny).
  Return or a press answers with the choice lit. With words in the box, Return, the button that
  sends and dictation give no leave unless the person went to a choice with the arrow keys
  (2026-12-26, `OnScreen::returned`), which move in the words first and go to the choices from their
  first or last line: until then "no, stop" and Return allowed the command it was about, as did
  Return at the end of a message when the agent asked while it was typed. No choice is lit
  meanwhile. A question that takes words is answered with them, where Return gave the first answer
  offered. It can't be put away: Escape stops the agent, which takes the question back. What is
  typed in the box stays there meanwhile. While leave is asked for a step, that step shows what it
  holds without a press: the command it would run, or the change it would make to a file.
- The questions an agent asks together (Claude Code's AskUserQuestion, any agent's form) are asked
  in that list one at a time, each under its own words (`sessions::conversation::questions`). A
  question is answered by the answer lit, or in the person's own words: what is typed in the message
  box is a row of its own to pick, and the box is emptied when it is picked. A question that takes
  any number of answers ticks each as it is picked and ends with its last row, Done. A question with
  words only and nothing typed can be passed over. The answers go to the agent together once the
  last question has one, and show in the conversation as what the person said. A form's fields are
  read as the protocol gives them (text, a number, yes or no, one of a list, any of a list); a field
  that can be answered in none of those ways is left out.
- A step opens with a press on its line, and shuts with another
  (`sessions::history::bridged::steps`): what the tool was given (a command as a command, anything
  else as the agent wrote it), then what came of it, a change to a file as its lines with those
  taken out and put in marked. What a step holds is kept to 2,000 and 6,000 letters. A change to a
  file shows the lines it takes out and puts in with three unchanged lines on each side, as git and
  GitHub show a change, and the rest of each stretch of unchanged lines as one muted line that says
  how many (`@@ 196 unchanged lines @@`); the lines are compared as git compares them, by
  imara-diff's Histogram (2026-12-19). A change is given at least 2,500 of the 6,000 letters, is cut
  at a whole line with a last line that says how many lines are left, and shows no more than 500
  letters of one line, so its first change always shows. Why: every unchanged line was kept and the
  step then cut at 6,000 letters, so a change past the first hundred or so lines of a file showed as
  no change at all, and the comparison gave up past 250,000 lines compared and marked every line of
  a rewritten file changed. Of 1,004 changes to whole files in this repository's history (an agent's
  Write sends the whole file before and after), 415 showed no changed line and 211 had every line
  marked; now none and none. Histogram took as long in all (33 ms for the 1,004) and less at worst
  (0.25 ms against 0.36 ms); on the owner's 305 logged edits, each a few lines, both took under 32
  µs (the owner's approval of `Plans/2026-12-18-what-to-borrow.html`, card f4). Copied: git's three
  lines of context, its Histogram, and its hunk header for the folded line, muted as GitHub draws
  it. What the agent thinks is a step called Thought that opens to the thoughts. What it lists as to
  do is one part of ticked and unticked lines, the one in hand in bold, changed in place as the
  agent ticks them off. A plan it writes out (Claude's plan mode's once the person approves it,
  Codex's as it writes it) is a part of its own, Markdown set as what the agent says is, changed in
  place as the agent changes it; each plan the agent names is one part for the turn, and one it
  takes back stays where it was said (2026-12-19). A notice the agent gives the person (an MCP
  server that failed to start, a warning) is a step by its title that opens to what more it says,
  and each time the agent compacts its context a step says so ("Compacting the conversation…", then
  "Conversation compacted", or that it failed or stopped) and opens to the summary the agent kept,
  or to why it failed. Why: without them Claude's adapter put a notice into the middle of its answer
  as a quote, told of a compaction as a step with nothing to open, and gave its approved plan no
  part of its own (the owner's approval of `Plans/2026-12-18-what-to-borrow.html`, card c2). When
  the conversation fills 80% and 90% of what the agent can hold, a step says so, and the line at the
  bottom of the conversation, where "Working" shows while the agent works, says how full it is
  ("Context 86% full", "Working · Context 91% full") until the agent compacts it or it is under 80%
  again (2026-12-19, `Log::context_full`). Why: as a step alone it folded away with the steps around
  it, so a turn later nothing in view said the agent would soon compact or forget. Copied: Claude
  Code's and Codex's own programs, which keep how much context is left under their input while it
  runs low. Rejected: a banner (the Design rules have none), and a line over the message box, whose
  room the gap check's line takes. What the agent calls the conversation is the session's name, in
  its tab and in the sessions list.
- A file is named in the message box after `@` (`sessions::conversation::mentions`): the list offers
  the files and folders of the session's folder that what is typed could be, those that begin so
  first. Picking a folder types it out and lists what is in it; picking a file types its path out,
  in quotes when it has a space. The path goes to the agent as words, which is how agents' own
  programs take a file by name. While the agent asks something, a file's name being typed lists the
  files in place of its answers, as a command being typed lists the commands, and the answers are
  back once nothing is listed for it: the name typed out, nothing like it, or the list put away with
  Escape (2026-12-19). Before, `@` listed nothing while a question was over the box, and Escape on
  the commands listed then took the question away with them until something more was typed.
- `/export` saves the conversation as a Markdown file in the session's folder and opens it in a tab
  of its own (2026-12-19, `conversation::export`): a plain file the person owns, kept after the
  session ends and its log is deleted (ADR-0002, ADR-0021), named for the session and the minute
  ("Fix the login 2026-12-19 1840.md", "… 2.md" beside one taken, never written over). It holds what
  the conversation shows: what the person said under "You" and what the agent said under its name,
  as written (a picture it named stays the link it was), each step and each agent it started as one
  line of a list, and nothing of the log itself: no ids, no tool's input or output, no thoughts. It
  is a row the app adds to the list over the message box, as `/clear` is, unless the agent has a
  command of that name (ADR-0021), and the agent is not told of it. Why: a conversation's log goes
  with its session, so a good answer could not be kept (the owner's approval of
  `Plans/2026-12-18-what-to-borrow.html`, card c7). Copied: Claude Code's own `/export`, its name;
  Zed's and T3 Code's saving a thread as Markdown. Left out: an item in a menu (the menu bar has no
  File menu, and its items act on the window, not a session in it), and copying it to the clipboard.
- Files are attached to the next thing said: files dropped on a conversation, the drive's files
  dragged onto it, and files or a picture pasted into the message box. Each is a tile over the
  message box, in rows: a picture shows itself, any other file its name, and the × in a tile's top
  right corner takes that file off alone (2026-12-17). Why: one row named them all and a press on it
  took them all off, so of two screenshots the owner could not drop one, and two screenshots' names
  differ only in their minutes. Copied from ChatGPT's, Claude's and Slack's message boxes, which all
  give each file its own tile and ×. Left out: a × that shows only under the pointer (nothing to
  find), opening a tile to look at it, and Backspace taking off the last file. A pasted picture is
  kept as a file in the app's caches, which is what is attached. What is attached goes to the agent
  with the words: a picture of 5 MB or less as the picture itself, anything else as a link to the
  file, which the agent opens with its own tools.
- The pictures the person sent show in what they said, over its bubble at the right (2026-12-26,
  `layout::sent`, `history::Picture`): one alone at most 320 points wide and 200 tall, several in
  rows 120 tall that stand on one line, at their own shapes and never enlarged or cropped, but for
  one so long that it would be a sliver, which shows its middle. They were 320 and 160 tall, as in
  Claude's app, until the owner found them "a little too big": a phone's screenshot alone was the
  largest thing in the conversation and pushed the answer down, and a press shows it large anyway. A
  press opens one large over the window, on a dark veil (`Pressed::Looks`, kit `look`), and a press
  anywhere, Escape or Space puts it away; one that is a file of the drive opens in a tab, as any
  file named there does. Pictures sent with no words have no bubble. The owner asked for it. Why:
  two screenshots' names differ only in their minutes, so a name said nothing about what was sent.
  Copied: Claude's app, which sets several in rows of one height, whole, over the words, and opens
  one large in its window. Rejected, on the same three screenshots
  (`Northroom/Plans/In progress/2026-12-26-pictures-in-chat`): squares, as ChatGPT and Signal set
  several, and one even block, as Telegram does, which crop, and what is wrong in a screenshot is
  often at its edge; each at full size, one under another, as Open WebUI does, which puts the words
  off the screen; and the system's own viewer, which takes the person out of the window and would be
  handed a file an agent names. Left out: going from one large picture to the next by the arrow
  keys. Every picture and film in a conversation has a faint line inside its edge, since a
  screenshot is often as white, or as dark, as the page it stands on. The bridge keeps its own copy
  beside the log (ADR-0021), because a screenshot dragged from its corner thumbnail is in a
  temporary folder macOS clears. A picture that can't be read, or that an earlier version kept no
  copy of and is gone, is its name under the words, as every file was before. The phone sets them
  the same, but one alone at most 240 wide, and a tap opens one over the conversation. It is sent
  each one's path, name and size with what was asked, so its place is kept until it is there, and
  reads it by that path, which a paired device may already do with any file: small first
  (`remote::pictures`, a PNG at a whole share of its size once the file is over 256 KB, since a
  screenshot can be 5 MB and stands no larger than a stamp), and the whole file on a tap. A phone
  from before still reads their names among the words.
- Files dragged in from another application count as the pointer moving (2026-12-26, kit
  `zoom::moved_in`). After a key is typed GPUI finds nothing under the pointer until it moves, and
  such a drag was no move to it, so a screenshot dropped on a message just typed went nowhere, with
  nothing said. The window tells GPUI the pointer moved to where the files came in, before it tells
  it of the files.
- A picture a step gave the agent, such as a screenshot it took or a file it read, shows where the
  step opens (2026-12-26), and a press opens it as one the person sent. A step that failed says so
  before what it is called, "Failed: npm test". Why: on the logs of 2026-12-26 the agent looked at
  pictures of which only the path showed, and a step that failed read as one that worked. A step the
  person refused leave for says the same, and why shows as it opens.
- A session's conversation is kept when its view goes (a tab left, a file shown in its place) and is
  on screen again as it was when the session is shown next: read as far as it was, at the place
  scrolled to, with what was typed in the message box and not said. It is not caught up while no
  view shows it.
- What the person said at more length than 1,600 bytes shows its first 800, to a whole word, over a
  line that shows all of it with a press and how it begins again with another
  (`conversation::layout`). Something pasted in can be a hundred screens long, and all of it was set
  and drawn to show the first: on the owner's own log five such messages, about 30,000 letters each,
  took 24 to 37 ms each to set, a frame dropped as each scrolled into view.
- What the agent said is drawn as a browser draws it, in two places where it was not (2026-12-17). A
  table's cells show their Markdown as a paragraph does, bold, slanted, code and links that open,
  and not the marks that make it: `**Total**` read as itself. A code block keeps its lines whole and
  cuts them at its ground; a move more across than down on it (a trackpad's, or a wheel's with
  Shift) scrolls its lines across as far as they reach, with a bar along its bottom while they reach
  past it, and the block stays scrolled so while its part is laid out again (`View::scroll_code`). A
  diagram drawn in text keeps its shape only while no line of it wraps: wrapped, the end of each
  line went under the line and the boxes ran into each other (the owner, 2026-12-17, saw both).
  GitHub, ChatGPT and Claude show a `<pre>` so. A page being edited still wraps its code blocks:
  there the block is typed in, and a caret off the side of it is worse than a wrapped line.
- A table the agent said is set as a browser sets one (2026-12-20, `page::layout::table`). Each
  column is as wide as what it holds, and a table whose cells fit on a line each is only that wide,
  not stretched across: the columns had shared the width equally, so a column of "1", "2", "3" took
  a quarter of it while a file's name beside it broke over three lines. Columns that do not fit give
  up room by how much each has to wrap, none going under its longest word and a column of sentences
  not under 96 pt. A table that does not fit even so keeps columns that read easily (170 pt) and
  scrolls across as a code block does, with the same bar: its cells move together and are cut at its
  edges, and the lines under its rows stay. No word is broken to make a table fit: ten columns had
  been 72 pt each, with "Memory" on two lines. A column sits on the side the row under its header
  says (`---:`), which had been read and thrown away; one that says nothing and holds only numbers
  sits on the right, its header with it, in digits of one width, so figures line up to be compared.
  Only the rows are ruled, the line under the header darker: no lines between columns and no ground
  behind the header. With the pointer on a table, the button that copies a code block copies the
  table as rows of cells with a tab between two, which Numbers, Excel and Sheets take as cells. The
  button beside it opens the table as a sheet (2026-12-22, `as_sheet`), as said below; 64 pt is kept
  at the table's right for the two, so neither covers the last header. The side a column sits on is
  kept with a page's table as well and written back (`page::Align`): saving a page had rewritten
  `---:` as `---`. Why: the owner asked whether ours was the best design
  (`Plans/2026-12-20-conversation-tables.html`); it was the weakest of those compared. The page's
  five cards came back unanswered, and this is built on the picks it gives. Copied: the automatic
  table layout every browser has (CSS 2.1, 17.5.2.2), which gives GitHub's, ChatGPT's and Claude's
  tables their widths; ChatGPT's and Claude's rows ruled alone; Matthew Ström-Awn's "Design better
  data tables" for numbers on the right in tabular figures, a header on its data's side and light
  lines; Gemini's Export to Sheets and Streamdown's copy for taking a table out. Left out: the first
  column kept in view while the rest scroll (the cells would no longer be read, selected and copied
  in their order); the right or the middle for a cell of several lines, which starts each line from
  the left; stripes; sorting. A table edited on a page keeps equal columns and its grid: a column
  that changed its width under the caret would move what is being typed. The phone's conversation
  still draws a table its own way.
- A table the agent said opens as a sheet (2026-12-22, `sessions::conversation::as_sheet`): the
  small table beside its copy button saves it as a `.csv` in the session's folder and opens that in
  a tab. Tanner decided where it goes. It is a plain file of the person's (ADR-0002), saved on the
  press and theirs to change, move or throw away. It is called by the table's first heading that has
  a letter or a number in it ("#" over a column of numbers says nothing), in letters every system
  takes, with " 2" after it when a file has that name already: no file is written over. Each cell is
  its words without the marks that set them, as the copy has them. A folder that is gone or takes no
  files is said in a notice with the reason, and nothing is made elsewhere in its place.
- A code block that names `mermaid` is drawn as its diagram (2026-12-19, ADR-0015), on the code
  block's muted ground and fitted to the column: its source while the diagram is made, and while the
  agent is still writing it, its fence not closed yet, so a diagram does not grow and jump with each
  piece of the answer. With the pointer on it, a button beside the one that copies shows its source
  (`</>`; `layout::source_button`, `View::show_other`), and the same button, a picture then, shows
  the diagram again; what is copied is always the source. The choice is kept by the diagram's source
  for as long as the view is (`View::sources`). One that cannot be drawn shows its source with one
  muted line why under it. Why: Mermaid is how agents draw a plan or a flow, and its source reads as
  code (the owner's approval of `Plans/2026-12-18-what-to-borrow.html`, card d3). Copied: ChatGPT's
  and Claude's apps, which draw a diagram where it is said and show its code a press away. Left out:
  a menu or a setting for it, and drawing a diagram while it is written.
- A paragraph of what the agent said that holds only pictures, each named by a path on this
  computer, is drawn as those pictures where it was said, at their own shapes (2026-12-18), as a
  board takes a paragraph that is only a picture for a picture: `![words](/path)`, `~/…` or a
  `file://` address, written plainly, between `<` and `>` or escaped, that the platform reads as a
  picture. They stand two to a row, so a picture from before a change is beside the one from after
  it, each on a ground with its words under it (`sessions::conversation::layout::pieces`). A picture
  with words beside it, in a list or a table, at an address on the web, at a path to no picture or
  at one to what is not a plain file stays its words: nothing is fetched for a conversation, and a
  pipe is not opened, since on Linux opening one waits on the thread that draws for a writer that
  may never come (2026-12-19, `media::PerFile`). On Windows a path is read as Markdown reads it, so
  a `\` before punctuation (`\.claude`) is taken for an escape and that picture stays its words;
  written with `/`, which Windows also reads, it shows. Why: the owner checks a change by seeing it,
  not by picturing it from a diff, and an agent that changed something on screen can show it; a
  picture before beside one after is the quickest such check (Codex's Capture pairs them,
  Chromatic's review flips between them). It is the first part of a receipt for a finished change:
  what it is, how it looks before and after, what was checked and what was not
  (`Northroom/Plans/2026-12-18-twenty-agents.html`).
- A film among them (`.mp4`, `.mov`, any the platform plays by its name and its stream) plays where
  it is drawn, without its sound, from its start again at its end, and only while it shows
  (2026-12-19, `kit::lists::clips`): each on a thread of its own, its frames read in order by the
  decoder stills and films use (`media::Pictures`, ADR-0004), several at once, so a film from before
  a change runs beside the one from after it, two to a row as pictures are. A film the computer
  can't draw in time loses frames and not its pace (2026-12-30, `VideoSource::next_due`), or a
  change would look slower than it is; and it is read no larger than it is drawn, the frame it has
  shown until one is read at a new size. On Windows and Linux, where the core makes the pictures
  itself, the colour curves are read from tables (`PixelConverter`) and a row whose samples are
  those of the frame before is kept: with each pixel worked out, two films of 1280 by 720 played at
  a sixth of their pace. Its first frame stands for it until it plays. A press on a picture or a
  film opens it in a tab of its own, as a press on its name does, when it is one of the drive's;
  there a film plays with its sound and the player's controls. Why: a film shows what a picture
  can't, a move, a fade or an order of things, and it plays by itself because a receipt is for
  judging without a press, which leaves the press for opening it. A check records one of the app's
  own window (`ev:record:<name>:<seconds>`, at most 10 s): the window is drawn and taken as a
  picture fifteen times a second, as a check's picture is, halved to its points and written by the
  system's encoder (ADR-0004), about 100 KB to 2 MB for ten seconds. Rejected: playing on a press (a
  press on it would have no way left to open it); the app's preview player in the film's place (it
  plays one file at a time, so a film before could not run beside the one after, and it draws under
  the window through a hole, which the box, the tray and the lists over a film would have to be cut
  out of); the system's screen recording (it asks the person for leave to record the screen, and
  records what covers the window too).
- Under a receipt the agent hands in last are two buttons in a row: Approve, filled with the theme's
  call to action as the button that sends is, and Send back, outlined, each with the key that
  presses it beside its words, "↩" and "esc" (2026-12-19, `layout::Verdict`). They show while what
  the agent said holds such a paragraph, it is the conversation's last part, its turn is over and it
  asks nothing. Approve says "Approved. Commit it." to the agent, which shows as what the person
  said, with nothing attached and what is typed left in the box; the buttons go at once, so a second
  press says nothing twice. Send back puts "Sent back: " at the start of the box, which keeps the
  keys, for the person to type or say why, and what they say goes as anything said does; the
  `receipt` skill has the agent commit what was approved and fix what was sent back, with a new
  receipt. While the buttons show whole in the view and the box is empty with nothing attached,
  Return approves and Escape sends back; Escape again takes "Sent back: " out, and "Sent back: "
  with nothing after it is not said. Why: the owner checks a change by its receipt and decides with
  one key (`Northroom/Plans/2026-12-18-twenty-agents.html`, "a short clip instead of still pictures,
  and Approve / Send back buttons"). Copied: Return and Escape as a Mac dialog's default button and
  Cancel (Apple's guidelines for alerts); approving with one bare key, as Linear's triage does with
  1, Chromatic's review with a and Graphite with R then Y; sending back with words, which Linear
  offers when declining and GitHub asks for with Request changes; the key shown beside each, as a
  menu and Superhuman's command list show theirs. What was decided is the words said, read back from
  the log like anything said, so nothing of Northroom's own is kept (ADR-0007). Rejected: letter
  keys (A, D) while the box has the keys, where a sentence that begins with an A would approve; a
  mark on a receipt once it is judged (what the person said under it says so); a second press for
  kinds of change no film shows (deleting, secrets, signing, releases), which waits for the queue
  (the page's card 11).
- A message box is under the conversation. Return sends, Shift-Return starts a line, the box grows
  to eight lines and then scrolls, and Escape stops what the agent is doing. Something said while
  the agent works goes into its turn, and the agent takes it at its next step, as Claude Code's own
  program takes a correction typed while it works (2026-12-19): the bridge sends it as the agent's
  adapter offers (`_session/steering`, ADR-0021). An agent that does not offer that, or whose turn
  ended as it was sent, is given it as a turn of its own once the turn ends, before anything said
  after it. Either way it shows where it was said. Why: held until the turn ended, a correction
  reached the agent only after it had finished the wrong thing, which made the conversation worse
  than the agent's own terminal at it (the owner's approval of
  `Plans/2026-12-18-what-to-borrow.html`, card c1). No control was added: Return while the agent
  works says it. Rejected: stopping the turn and saying it again with what was said (Warp's way for
  an agent without the request), which throws away the work in hand.
- The box has a button at each end, at its last line, and says what it takes while it is empty:
  "Message, / for commands, @ for files" (2026-12-10). The one at its left, a plus, opens the list
  that `/` opens, for a person who would rather not type the mark or does not know it is there. Its
  rows are stepped through and picked with the keys or the pointer, and what is typed in the box
  stays as it is: an option picked there lists its values, a value picked is set, a command picked
  is said. The list's first row is the box's own, `attach` ("Attach files…"), typed or picked: the
  system's file picker asks which files, and they are attached as dropped ones are. An agent with a
  command of its own by that name keeps it. The button at its right is a filled square with an arrow
  that says what is in the box, as Return does. It fills its whole square with the corners of every
  control (`kit::theme::CONTROL_RADIUS`), the size and shape the plus and the microphone take as
  they light, and those corners keep an even gap to the box's own, which are 14 with the button 8
  inside them (2026-12-18). It was a disc until the owner asked whether it should be round or match
  the other buttons: it was the one round thing in the box, plainest beside the lit microphone; the
  best chat boxes keep one shape (a pill with round buttons, or a rounded box with rounded square
  ones), and the go-to-end button, which floats over the conversation and is not in the box, stays a
  disc (`Northroom/Plans/2026-12-18-send-button-shape.html`). Lit, it is filled with the theme's
  call to action (`Token::Cta`, Primary in Settings ▸ Appearance), as the first run's button is: the
  text colour in a monochrome theme, a skin's accent in a skin (2026-12-19). It was the text colour,
  so neither a Primary the person picked nor a skin's hue reached the one filled button in the box;
  the owner asked why it was white under Neon Rain. It is there only while there is something to say
  or an agent to stop (amended 2026-12-28, `sessions::conversation::sending`); until then the
  microphone is the last thing in the box. It fades in as the microphone and the model glide over to
  make room, in 150 ms, and not at all where the system asks for less motion. While the person is
  heard the box keeps the buttons it had, so the microphone stays under the pointer that will press
  it again; from an empty box Return says the words at once, and the button comes with them. Between
  what was said and the agent's first sign of work, for up to 2 seconds, it is the square that
  stops, so it does not go and come back. It had been there always, faint while there was nothing to
  say, so that nothing moved as the person typed. The owner, 2026-12-28: "I like how in claude and
  codex the submit button doesnt even show until they type or something"; the phone's box already
  did so. While the agent works and nothing is typed or attached it is a square that stops the
  agent, as Escape does. Each button says what it does when the pointer rests on it, over the button
  since the box is at the window's bottom: a tooltip that has no room under its control is drawn
  over it, anywhere in the app (`motion::place_tooltip`). Setting an option leaves what is attached
  in place: it goes with the next words said. Why: the owner asked whether the box should have a
  plus and a button to send, after the first day of dictating
  (`Northroom/Plans/2026-12-10-message-box-and-dictation.html`): a person with a hand on the pointer
  and the microphone could start to talk but not send, stopping the agent was a key nobody is told
  of, and nothing on screen said the list exists. Rejected: the microphone turning into the button
  that sends once something is typed (the person could then not say a second sentence, and the same
  place would mean hear and send a moment apart); a row of the agent's options under the box (a row
  of dropdowns under every conversation, of a different shape for each agent); a button that shows
  only when it has something to do (the microphone beside it would move under the pointer as it came
  and went; built 2026-12-28, above, with the box held still while the person is heard, which is
  when that matters).
- Over the box is the gap check's line while what is typed asks for a change to code and names no
  way to check it, in a folder that has tests or a benchmark (2026-12-19,
  `sessions::conversation::gap`): "Add a check: `cargo test`", the folder's own command in the code
  face, with "+ tests" after a benchmark's, a ticked box at its left where the box has its plus and
  a Tab key cap at its right. It shows once the person has stopped typing for 0.6 s, at once for
  words heard (ADR-0022), and typing on keeps it. A press on it, or Tab, adds one sentence on a line
  of its own after all that is typed, which stays as it is: for a change, "Check: run `cargo test`,
  keep going until it passes, and show me the output."; for more speed where there is a benchmark,
  "Check: measure with `python3 bench.py` before and after, keep `python3 -m pytest` passing, and
  compare old and new output on random inputs. Show me the numbers." A benchmark alone checks no
  change, and offers nothing for one. Nothing is said, run or sent for the person, and Return says
  what is typed as before. **How it reads an ask:** plain rules on the box's words, with no model
  and no network: a word that asks for a change (fix, add, make, rename, speed up, …), three words
  at least, not a command, and not a question (why, how, explain, review, …) unless it says "can
  you" or "please"; it names a check where it says test, bench, passing, verify, measure, lint or
  CI, or the folder's command; one that asks for speed (faster, slow, latency, …) gets the
  benchmark's sentence. **How it finds the checks:** on the conversations' reading thread, never the
  one that draws, once a draft first reads as a change ask, and again after each thing said; nothing
  is kept (ADR-0002, ADR-0007). From the session's folder up to the nearest project (a file that
  builds it or runs its tests, or a file of tests or a benchmark), and on to its repository's top
  for its guide (`AGENTS.md`, `CLAUDE.md`), it lists at most six folders and reads at most four
  plain files, 64 KB of each, never above the drive's folder; a session's folder outside the drive
  is looked in alone. The guide's own words win: under a heading that says check, test or verify,
  the first one-line command of 60 letters or fewer that says test (or bench), as
  `cargo test --release --locked --lib` in this repository, whose `package.json` tests only its
  scripts; else what the project's files say (`cargo test` and `cargo bench`, a package's scripts
  run by its lockfile's runner, `bun run test` since `bun test` runs bun's own runner and not the
  script, `make test`, `just test`, `python3 -m pytest`, `go test ./...`, `swift test`,
  `python3 bench.py`); else the guide's command that says check or lint. **It backs off:** said
  three times in a row while it showed, it stays away for that conversation; taken, it counts from
  nothing again. **What wins the room over the box:** a list over the box (commands, files, what the
  agent asks, the list the plus opened) puts the line away while it shows; the tiles of what is
  attached and the agents' tray stand over the line, so from the bottom: the box, the line, the
  tiles, the tray, and the conversation ends over them all; a receipt's Approve and Send back are in
  the conversation and act only on an empty box, where the line never shows; a receipt being sent
  back ("Sent back: …") gets no line, since its next receipt says what was checked; Tab is a list's
  while one shows, else the line's. **Why:** the prompt lab
  (`Northroom/Plans/2026-12-18-prompt-lab.html`): on the same task, five runs each, a brief that
  named the check, with a line that rethinking the approach was fair game, found the deep rewrite
  five times in five and the plain ask none; and 7% of the owner's 2,528 asks to change code in 2026
  named a check. Anthropic's advice is to give Claude a check to run, keep going until it passes,
  and ask for evidence: the sentence is that advice in the folder's own commands. The owner approved
  the page (`Northroom/Plans/2026-12-19-gap-check.html`: option A and its six cards). **Copied:**
  Claude Code's prompt suggestions (Tab places the words and never sends, the key shown, fewer once
  passed over) and its one note over the input; Gmail's check for a forgotten attachment (the
  person's own words, read on the computer, no model); Linear's possible duplicates (shown while
  drafting, never in the way of sending). **Rejected:** the words as faint text in the box (they
  read as the person's own, and the box grows and shrinks under the eyes); a line after sending (too
  late to shape the work, and a second message; its one strength is the ask dictated and said at
  once); a list over the box (Return would pick its row, not send); a model to judge the ask;
  leaving it to a repository's guide (it can't say a speed ask needs the benchmark, and most folders
  have none); Escape to put it away (Escape stops the agent). **Checked** (2026-12-19) in a scratch
  copy of the app with the stand-in agent, on a drive holding the lab's word counter (its tests and
  `bench.py`): "Make the word count in wordfreq.py faster." showed "Add a check:
  `python3 bench.py` + tests" 0.60 s after the words (in a film of the window, frames 0.53 s and
  1.13 s); a press, and Tab in another run, put the sentence on the next line with the caret at its
  end, and the bridge's log shows the agent got the words and the sentence as one message; "why is
  it slow?", an ask that named the tests and the same ask in a drive of notes showed no line; passed
  over three times it stayed away the fourth; with a file attached and agents at work it stood under
  the tile and the tray, and gave way to an agent's question. Unit tests cover the rules on 63 asks
  labelled for them (the page's, the lab's prompts and more, about half each), the finder for each
  kind of project, the guide beating `package.json`, never above the drive, six folders, a folder
  that can't be read, a pipe named as the guide, 64 KB, four files and the commands a guide may
  offer, the pause and the back-off on a held clock, the line's place and marks, and the files
  listed while the agent asks.
- A link opens in a web tab beside the conversation (ADR-0028), or with ⌥ held in the system's
  browser, a mail address in the mail app, and a file's name opens the file in a tab, when it is one
  of the drive's. What is said is selected by dragging across parts, by word and by block, and
  copied: a part selected whole as it was written, a part selected in part as the letters drawn. A
  selection dragged past the conversation's top or bottom scrolls it that way, the faster the
  further past, as text does everywhere on the Mac. A code block shows a copy button in its top
  right corner while the pointer is on it, which copies the block's source and shows a tick for a
  moment: the one thing a reader copies most, without selecting it (the owner, 2026-12-11, asked
  whether text should have a copy button that shows on highlight; Copy already copies a selection,
  so the button went on code blocks, where the agent apps that are liked put it). With the pointer
  anywhere in the agent's turn, a copy button shows under the last it said in that turn and copies
  all it said in the turn as written, its steps left out: what the agent said last in a turn has a
  row under it for that button. A link on a page opens the same way (in the block being typed in,
  with ⌘).
- While the view is far from the conversation's end (more than 120 pt from it), a round button with
  an arrow down over the conversation's bottom goes there, to stay there as it grows. Up in an empty
  message box puts in what the person last said, Up again what they said before that, and Down goes
  forward again to an empty box; typing over what Up put in ends that, and while the agent asks
  something Up and Down are its list's. ⌘F opens a find field over the conversation's top right, as
  a deck's: what is typed there is found whatever its case wherever it is drawn, every match marked
  in amber and the one shown stronger, brought a third of the way down the view when it is not in
  view. The first shown is the last at or above the view's bottom; Return (or Up) shows the one
  before it and ⇧Return (or Down) the one after, going round at the ends; the field has the warning
  border while nothing is found, and Escape closes it. What is found is what is drawn: a word in a
  link's address or in steps folded away is not found until it shows, and only parts written with
  the words in them are laid out to be searched. (The owner, 2026-12-11, "do everything we should",
  after a page of my picks: jump to the end, Up for the last message, copy a whole answer, find.) A
  plain terminal has the same find (2026-12-19): what is typed is found whatever its case in its
  text, the scrollback included, with the emulator's own search (`terminal::engine`, alacritty's
  `RegexSearch` given the letters as they are typed); every match in view is marked and the newest
  shown first, brought into view.
- Rejected for now (2026-12-11): a copy button that shows over any selection (Copy copies it, and
  the apps that are liked show "quote this in a reply" there, not copy); rewinding to an earlier
  message (Claude's adapter has a rewind of its own, `_session/rewind`, offered to a client that
  says it speaks JetBrains' extension, which cuts the conversation back and leaves the agent's
  changes to files in place, so the agent would forget changes that stay; no other agent has one).
- **Why:** the owner's point, 2026-12-09: a real interface over the agent, with answers that read as
  documents and links that open, is something a terminal multiplexer such as Herdr cannot draw, and
  it is what the desktop apps for agents are liked for. The view draws three kinds of part (you
  said, it said, it did) from one feed, so the feed could be swapped, and on 2026-12-10 it was
  (ADR-0021): the layout, the view, the selection and the message box stayed.
- **Measured (2026-12-09, macOS, release build, the core's work only, on Claude Code's own history
  files, which were the feed then):** a conversation of 1,660 parts is first laid out for the screen
  in 3.6 ms; the worst of 300 frames while scrolling it took 1.3 ms; a frame in which nothing moved
  took 0.003 ms. A new part costs one read of the new bytes and one layout. Reading the bridge's log
  and painting were not timed.
- **Measured again (2026-12-10, the same way, on the bridge's log of the owner's longest session:
  35.4 MB, 371 parts, 1,075 steps):** the log is read in 59 ms on its own thread, and read again
  with nothing new in 0.06 ms; the conversation is first laid out in 4.4 ms; the worst of 400 frames
  while scrolling all of it took 1.6 ms and the mean 0.09 ms; a frame in which nothing moved took
  0.001 ms. Before long messages folded the worst frame was 36.6 ms and the mean 0.40 ms. The timing
  is a test that runs only when asked (`conversation::timed`, with the log's path in
  `NR_TIMED_LOG`). Painting was not timed.
- **Checked in a scratch copy of the app (2026-12-10), with a stand-in agent that speaks the
  protocol (`crates/northroom-bridge/examples/stand-in-agent.rs`) in the place the bridge looks for
  Claude's:** New session's `claude` row showed a conversation; what was typed, the agent's step and
  its answer showed, and the sessions list said Finished; `/` listed Model and Effort with their
  values and the agent's two commands; `/model` listed its values and Return set one, which the next
  answer used; a picture dropped on the conversation was named over the box and went to the agent as
  a picture; the agent's question showed its three choices and the one lit was the answer it got;
  Escape stopped a turn. Not checked against Claude Code, Codex or Grok themselves: that is the
  owner's first run in the installed app.
- **Checked the same way (2026-12-11):** the stand-in's `code` answer (twelve steps, a code block
  each, longer than the window): the pointer on a block showed its button, lit under the pointer; a
  press put exactly that block's source on the check's clipboard and showed a tick, gone 1.5 s
  later. A selection pressed in the last step and dragged above the conversation scrolled it up nine
  steps with the button held still, the selection running to the line at the top, and Copy took
  every step from there to the press. On the same answer: the pointer on it showed the answer's
  button under its last words beside the code block's; a press put both of the agent's parts of the
  turn on the check's clipboard, one blank line between and the step left out; scrolled to the top,
  the button to the end showed over the box and a press on it showed the end again; Up in the empty
  box put in `code` and Down emptied it; ⌘F put the keys in the find field, `part 1` marked part 10,
  11 and 12 and showed 12, Return showed 11 then 10, `part 1zzz` gave the warning border and no
  marks, and Escape closed the field and gave the keys back to the box.
- **Checked the same way (2026-12-10, later):** the stand-in asked two questions as Claude Code's
  adapter sends them; they were asked one at a time under their own words, the second ticked an
  answer and ended with Done, the agent got both answers, they showed as what the person said, and
  the tab and the sessions list took the name the agent gave the conversation. A request for leave
  showed its step open with the command and the change to a file over the choices; after the answer
  the steps folded, a press on their line listed them, a press on the step opened it and another
  shut it. The to-do list showed with one line ticked and one in bold, thinking as a step called
  Thought, and a line said the conversation was 85% full. `@no` listed the folder Notes, Tab typed
  it out and listed what is in it, and Return twice said `see @Notes/Plan.md` to the agent.
- **Measured (2026-12-17, macOS, release build, on two of the bridge's logs of the owner's own, the
  core's work only):** opening every step of one turn of fifteen steps (814 lines once code is not
  wrapped) laid it out in 36 ms, and setting its words to draw took 29 ms, which the shell did again
  on every frame the turn was in view. Setting a line looked for its break among all the text's
  breaks from the first, and asked the face whether it had each letter by reading its tables anew;
  now the breaks are halved to (`typeset::line_end`) and what a face covers is read once
  (`typeface::Covered`): 22 ms to lay the turn out and 17 ms to set it. The shell keeps the lines it
  set from frame to frame (`kit::text::kept_set`, two generations as GPUI keeps its line layouts, at
  most 2^18 glyphs in the newer) and draws only the lines and glyphs that show, so a frame sets
  nothing it set before. In the app, scrolling through a step of 174 lines of a log at 30 pt a frame
  for 8 s, the conversation was drawn in 2.3 ms a frame against 2.8 to 3.0 ms with the old drawing,
  and its worst frame in 4.3 ms against 9.2 ms. GPUI's frame duration, which includes presenting,
  could not tell the two apart: it moved between 0.7 and 3.5 ms from one run to the next with the
  same build.
- **Checked the same way (2026-12-17):** the stand-in's `render` answer (a step that reads a log of
  400 lines, a table with `**Total**`, `` `done` ``, `*checked*` and a link in its cells, and a
  diagram of five boxes wider than the column): in Northroom 1.7.0 the cells showed their marks and
  the diagram's lines wrapped into each other; with this change the cells were bold, code, slanted
  and a link, and the diagram's lines stayed whole with the bar under them. A move across on it
  scrolled the boxes left until the last showed whole, and back. The step opened to its log as a
  code block.
- **Checked the same way (2026-12-19):** a film recorded with `ev:record:after:7` while the stand-in
  answered `render` came to 94 frames of 1280 by 800 in 7.04 s, H.264 tagged Display P3, 107 KB, and
  showed the real window. Named as the stand-in's receipt beside a picture from before, it played
  where it was said (in two pictures of the window taken two seconds apart, 42,893 of 296,700 of its
  points had changed and none of the picture's), and Approve and Send back stood under it with their
  keys. Escape put "Sent back: " in the box and Escape again took it out; a press on Send back and
  "the fade is too short" said "Sent back: the fade is too short"; a second receipt and Return said
  "Approved. Commit it." and the buttons went. A press on the film opened `after.mp4` in a tab of
  its own with the player. Unit tests cover a film written and read back frame by frame, the
  buttons' place and presses, which part waits, and the halving of the window's picture.
- **Known limits:**
  - Questions, a step's holdings, the to-do list, thinking, the line for a full conversation, the
    session's name and `@` were built and checked with the stand-in agent only (2026-12-10). The
    questions are sent as Claude Code's adapter sends them, read from its source (0.116.0); none of
    this has been seen with a real agent yet.
  - A form that sends the person to an address to fill in (the protocol's `url` mode) is refused, so
    the agent goes on without it. A form's limits on an answer (a pattern, a least and a most) are
    not checked here: the agent is.
  - A notice and a compaction are steps, so each folds away with the steps around it.
  - What a running command prints shows when it ends, not as it comes. Claude's thinking does not
    arrive: its adapter sends none unless the agent is started to give summaries of it, which is not
    tried. A picture or a film said by an address on the web is shown by name, not drawn. A film
    outside the drive does not open on a press, since the drive opens only its own files. Films play
    in place on every system since 2026-12-30. Off a Mac a check records no film (`ev:record`). The
    phone shows neither films nor a receipt's buttons: it would need a film's file over the link to
    play with its own player, to be told which part waits on the person, and the two buttons on its
    conversation, whose Send back opens its field with what is said by voice. Code in a block is
    coloured in the fourteen languages the core has grammars for (ADR-0015), and plain in any other,
    or with a carriage return in it; a change to a file keeps its own colours, its lines taken out
    red, those put in green and a hunk's header (`@@ … @@`, as the line a conversation folds
    unchanged lines into) muted, in a page as in a conversation (`page::layout`).
  - A diagram in what the agent said was checked with the stand-in agent's `mermaid` answer only
    (2026-12-19), a flowchart written a line every half second, a sequence diagram and one that
    cannot be drawn, in a scratch copy of the app, dark and light
    (`Northroom/Plans/2026-12-19-mermaid-*.png`).
  - The first time a session is shown after the app starts, the conversation is empty for a moment,
    until its log is read.
  - The gap check's line (2026-12-19) never shows for words dictated and said at once with Return:
    they are said before there is a pause to show it in. It shows when dictation stops with the
    microphone or its key and the words wait in the box. A session on another computer, a plain
    terminal and the phone have no line. Its word rules were tried on asks written for them, not on
    the owner's own typing: an ask to change words in a code folder ("make a page about pricing")
    shows it, and one in other words ("the parser drops the last line") is missed, silently. Whether
    the sentence alone brings the deep rewrite is not measured yet: the lab's word counter run five
    times each with the plain ask, with the sentence added, and with that and "rethinking the
    approach is fair game" (about fifteen runs of a real agent) is the owner's to start, and decides
    which sentence a speed ask gets.
- **Still to follow:** the website's demo (`Northroom/web/src/demo`) plays a session as its
  terminal. It follows the release that carries this, so the site shows what the download does.
- **Rejected:**
  - Reading the conversation from the history file the agent's own terminal program writes, with the
    message box typing into that program hidden underneath (built 2026-12-09, deleted 2026-12-10):
    see ADR-0021.
  - Reading the conversation off the terminal's screen: the grid has lost the structure, and a
    full-screen agent redraws it.
  - GPUI's own list and text elements: scrolling and staying at the end come free, but it is a
    second Markdown drawer with its rules in the shell (ADR-0001).
  - The conversation as another tab or pane beside the terminal: two views of one session to find
    and keep in step.
  - A setting for whether an agent's session is a conversation or a terminal: the command says it
    (ADR-0021), and a choice to understand first serves nobody (ADR-0018).
  - Handing a command's flags to Claude Code underneath its adapter, as they were typed (the agent
    SDK's extra arguments), so that no flag need be known (2026-12-20): the adapter would go on
    saying the mode it set itself, so the conversation would show Manual while nothing was asked,
    and it is Claude's alone. A mode the person remembers per agent (Zed's `default_mode`) was
    rejected too: it is a setting, and the person had typed a command that says it.
