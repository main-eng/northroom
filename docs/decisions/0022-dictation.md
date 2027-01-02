# ADR-0022: What the person says is written down on their own computer, by a scribe the app starts

- A conversation's message box (ADR-0020) has a microphone near its right end, left of the button
  that says what is in the box. A press on it, or ⌥Space while the box has the keys
  (Control-Shift-Space off a Mac, where Alt-Space is the window's own menu), starts hearing the
  person; what they said is put in the box at the caret when they stop, with a space before it where
  words are before it.
- How they stop says what becomes of the words (2026-12-10). The microphone or its key: the words
  wait in the box, to be read, changed and sent as what is typed is. Return, or the button at the
  box's right: they are said to the agent as soon as they are written down, with what else is in the
  box, which is one step where there were two; Return while they are still being written down does
  the same. Nothing is ever said because the person went quiet: people stop to think in the middle
  of a sentence, and half an instruction said to an agent is work begun on the wrong thing.
- One key and one press work both ways. The second of two presses in a row only ends listening,
  never begins it (2026-12-28): the first may have been on the button that sends or stops, which
  goes as it is pressed and leaves its place to the microphone. Let go within 0.4 s and it stays on,
  until the next press, the key again, or Return. Held longer, it hears while it is held and stops
  when it is let go. Escape drops what was said. Held and let go before half a second has passed, it
  is dropped as a slip. It stops by itself once nothing as loud as speech has been heard for a
  minute, and after ten minutes; what was said until then is written down and waits in the box. One
  box is heard at a time.
- What is said at length is written down a piece at a time while the person goes on, since the
  model's memory grows with what it is given at once. Each time more is heard the recorder tells the
  core what it holds, from its own thread. Once that is 20 s long the core cuts it in the pause the
  person is in (0.4 s a quarter as loud as the piece, or less), or at 60 s with no pause, where they
  were quietest in the last 10 s; the scribe is given the piece and the recorder lets go of it. The
  pieces' words are joined in order when the last is written. So memory stays what one piece takes,
  most is written by the time the person stops, and the pieces and the two ends above go on while
  the window is covered and draws nothing. A piece that could not be heard loses no other, and when
  the scribe fails what it had written already is put in the box.
- A piece of 16 s or more is heard twice (2026-12-18; the scribe's `twice`). The model sometimes
  leaves out a run of words, and which it leaves out differs with where a piece begins and ends: of
  two pieces of 20 s measured, one came back as 14 words where about 48 were said. So the scribe
  hears a piece whole, and again as the two halves either side of the longest pause in its middle
  half, each half the same way if it is long enough; where the halves have a tenth more words and at
  least three more, they are kept, and otherwise the whole is, since its sentences are whole. A
  hearing costs about a tenth of a second however short, so a piece under 16 s is heard once:
  nothing was left out of pieces that short. What a pause is, is said once, in the scribe (`sound`),
  and the core cuts by the same. A half the engine fails to hear leaves the whole as it was heard
  (2026-12-19): the halves are a second hearing the whole can do without, and one that failed had
  lost every word of a piece of up to a minute.
- The sounds a person makes while they think are left out of what is put in the box (2026-12-18;
  `dictation::fillers`): "uh", "uhm", "hm" and "um", however long each was drawn out. A comma the
  sound had goes with it, and the comma before it too; what ended a sentence stays on the word
  before; and a sentence that began with one begins with a capital on its next word. "Um" is a word
  of German and of Portuguese, which the model also writes, so it is left out only where a word that
  is English and nothing else is said with it; "not" is not taken for one, since German "Not" is the
  same word in small letters. A word all in capitals is a name ("HMM", "UM") and stays: the model
  writes a sound with at most its first letter a capital (2026-12-19). Nothing else is changed: no
  word is added, swapped or moved, and a word said twice stays said twice, since "that that" and "no
  no" are meant as often as not. Why: one word in thirty of what the owner said to agents from
  2026-12-10 to 2026-12-18 was one of these (326 in 9,869), in two messages of every seven. Checked:
  the rule itself, run over 182 of his messages with only counts looked at, left out all 222 it
  found and put in no space before a comma or a full stop.
- While it hears, five bars stand where the microphone was, each as tall as the person is loud, the
  outer ones a moment behind the middle one; while the words are written they are low and muted. The
  empty box says Listening. Until the microphone gives its first sound the bars are low and muted
  too and the box says what it said before (2026-12-30): a wireless headset takes a second or two to
  open, and what is said meanwhile is lost. Nothing else is drawn: no words as they are said, no
  clock, no sound.
- The words are written by NVIDIA's Parakeet TDT 0.6B v3 (25 languages, CC-BY-4.0), in the 8-bit
  GGUF file `handy-computer/parakeet-tdt-0.6b-v3-gguf` at one named revision: one file, 740 MB.
  Until 2026-12-18 it was the 8-bit ONNX export `istupakov/parakeet-tdt-0.6b-v3-onnx`, four files,
  667 MB, moved that day to its export of 2026-12-17, which leaves out fewer of the words said than
  the export the scribe first shipped with; the GGUF file gets as many words right as that export,
  checked below. It is not in the app's download. The first press of a microphone gets it with
  `curl` over HTTPS into `<app support>/voice`, taken up where a broken download stopped, and it is
  checked against the size and SHA-256 written in the program before it is used. Meanwhile the empty
  box says how much has come and a line along its bottom shows it; the person presses again when it
  is there. Someone who had the earlier files downloads once more: the scribe deletes them before it
  fetches its own (2026-12-19; it deleted them once its own was loaded, so a disk with no room for
  both could never get the new file while the old one, never read again, held the room).
- The model is run by a program of its own, the scribe (`northroom-scribe`,
  `crates/northroom-scribe`), beside the app in its bundle. It holds the engine and the model. Since
  2026-12-18 the engine is transcribe.cpp (the `transcribe-cpp` crate at one exact version, which
  builds the engine from its source with CMake and links it in), run on the Mac's graphics processor
  through Metal with two threads: 0.2 GB of memory once the model is loaded and 0.3 GB after a piece
  of 90 s, beside the model's file, which the system maps and can give back. Before that it was ONNX
  Runtime on the processor with a decode of our own: 1 GB loaded and 2 GB after a piece of 60 s. A
  quarter of a second of silence is put in front of each piece, without which the engine leaves out
  more of a piece's first words. On Windows and Linux (2026-12-30) the same engine and model run
  through Vulkan, on the best graphics chip there is, and on the processor's cores, eight at most,
  where there is none, its driver is missing or the model does not fit in its memory. NVIDIA's own
  matrix programs are switched off there (`ENGINE_IS_TOLD`), and the model hears three lengths of
  silence before it says it is ready (`WARMED_BY`): a graphics driver compiles each of the engine's
  programs at its first use, and keeps them for the next start. Before both, the first sentence ever
  said took 17.9 s; after them it takes 0.1 s, and what is left of the wait is in the first
  preparing. The scribe names no library of Vulkan's, since no program starts where one it names is
  missing: the four functions the engine is linked to are its own and look for the driver's when
  they are first called (`northroom_scribe::vulkan`). The app starts the scribe at the first press
  and lets it go 90 s after it was last used, so nobody who is not talking pays for it; one that has
  not ended 20 s after that hangs, and is ended. A piece the engine fails to hear is heard once more
  by the model loaded afresh, which takes 0.1 s (2026-12-19): on the graphics processor one run the
  chip could not finish fails every run after it until the engine is made again (ggml's Metal
  backend keeps the fault), and the scribe would have written nothing more while the person kept
  trying. They speak in lines over the scribe's input and output: the app sends an order with the
  samples after it (`hear <count>`, then 32-bit floats at 16 kHz, one channel), and the scribe
  reports `fetching`, `ready`, `heard <words>` or `failed <why>`.
- The app records, not the scribe: the microphone is the app's to ask for (the system's question
  names Northroom, once), and the bars need how loud the person is as they speak. On a Mac it is an
  audio queue on the default input, on Windows WASAPI and on Linux GStreamer (2026-12-30,
  `kit::sound`), each on the default device whichever that is by then: a headset that is unplugged
  is silence until there is a microphone again, and what was said is kept. The microphone is opened,
  and the scribe started, on threads of their own (`sound::Running`, `dictation::scribe::run`):
  Windows looks through a program it has not run before for half a second, a wireless headset takes
  a second or two to open, and a window that waits for either takes a tap for a press that was held,
  and drops it. Windows asks nothing; where its privacy settings keep programs from the microphone
  the box says so, and a second press opens them. What is recorded is held in memory until it is
  written down and is never put in a file, unless the person made a folder for it (below); nothing
  said and nothing written leaves the computer.
- What a person says is kept only where they made the folder for it (2026-12-19; the scribe's
  `said`). While a folder named `said` is beside the model's (`<app support>/voice/said`), the
  scribe keeps each piece it hears there as a sound file (one channel, 16 bits, 16 kHz) with the
  words the model wrote for it, before the sounds of thinking are left out, in a text file of the
  same name; the names sort in the order said. No button makes the folder, nothing in the app says
  it is there, and deleting it ends it. Why: every number in this decision is a stranger's speech,
  read aloud or said in a meeting. Which model is best, where to cut and what to correct can only be
  judged on what the person who uses the app says to an agent, and that is in no test set unless it
  is kept. A piece that could not be kept is said on the scribe's error output and loses no words.
  Checked with the scribe itself: with no folder nothing is written; with it, two pieces were four
  files, the sound as long as what was given and the words those reported; and a folder that can't
  be written lost no words and said why.
- The model leans towards the person's own words (2026-12-19; the scribe's `terms`): the first 20
  plain words in `<app support>/voice/words.txt`, a file the person writes, or an agent they ask.
  Words are parted by spaces, lines, commas and semicolons, so a list is read however it is written
  (2026-12-19). Plain is letters and digits; anything else in the file is passed over a word at a
  time, a letter that is not UTF-8 included. With no file the model writes as it would. The file is
  read at each piece, so a word added is used at the next thing said, and no button or setting goes
  with it. Why: the model writes a name it has not met as words it knows ("GPY" for "GPUI", "div"
  for "diff"), and those are the words a person says most to an agent. Why so few and so plain:
  measured, that is what helps and harms nothing. Through the scribe, on 120 terms in 72 sentences
  said by the system's voices: 69 right with no file and 81 with 14 words (GPUI, ADR, clippy,
  Northroom, Parakeet, ONNX, ort, keeper, wgpu, FFI, HTML, diff, rebase, scribe), while one of 310
  ordinary sentences was written differently ("north-east" for "northeast") and none was cut short.
- The rules are the core's (`dictation`: what a press, a key and each report do, where the words go,
  the bars' heights); the shell records, draws and puts the words in (`kit/microphone.rs`, the
  conversation's screen).
- Another program does not take the box from someone mid-sentence (2026-12-17). A file another
  program or an agent opened (`open -a Northroom <path>`) showed in a new tab that became the one in
  use, which took the conversation off screen, dropped what was being said and took the keys from
  the box. The owner's report: another session opened a page while he dictated, it filled the
  window, and he had to say his sentence again. The fix of that day held such a tab behind while a
  box was heard or held words not yet said. Since 2026-12-18 it waits whenever the person is in the
  window (ADR-0024), which covers this and typing, so the check on what is being said is kept only
  for a file fetched from another computer, which shows when the fetch ends.
- What a later version may change: the app and the scribe are one download and always the same
  version, so what they say to each other is free to change, and nothing else reads it. The model is
  the app's own data in a folder named for it (`voice/parakeet-tdt-0.6b-v3-q8`): a version that
  hears with another model keeps that in a folder of its own and deletes this one, as this version
  deletes `voice/parakeet-tdt-0.6b-v3-int8` (`model::EARLIER_FOLDERS`). Nothing is written into the
  person's folders or settings.
- **Why:** the owner's ask, 2026-12-10 ("so i dont need to type all the time"): what is said to an
  agent is long, and saying it is about three times as fast as typing it. On the computer, because a
  message box takes what people would not send to a third company, and because it then costs nothing
  a word and works with no network. Copied (`Northroom/Plans/2026-12-10-voice-input.html`): the low
  bars that rise with the voice, the words landing whole, Escape and the half-second slip from Wispr
  Flow; the microphone inside the message box and the words coming back to be read before they are
  sent from ChatGPT; the one key held or tapped from Claude Code and Handy; and the engine from
  Handy, which runs this model through its author's `transcribe-rs`.
- **Checked** (2026-12-10, an Apple M5): the scribe alone, given sentences recorded with the
  system's voice, wrote each as the reference engine did, a 6 to 10 s sentence in about 0.2 s and 96
  s in 2.5 s once loaded (a second to load), including "GPUI", "decisions.md" and "conversation.rs",
  with one word wrong in four sentences ("div" for "diff"). It got the model whole from its address
  into an empty folder and checked it. In a scratch copy of the app that hears a file in the
  microphone's place (`NR_MICROPHONE_HEARS`), with a stand-in agent: the microphone in the box; a
  press, the bars, Return and the sentence in the box; ⌥Space on and ⌥Space off after typed words,
  with a space between; a press held and let go, which wrote what was said until then; Escape, which
  left the box empty; the first press with no model, the count and the line, then a second press
  that heard; and no microphone, with the struck-through microphone and the box's words. The core's
  rules and the scribe's lines and words have their own tests.
- **Checked the same way (2026-12-10, later)**, after the box got its buttons and the words their
  two ways to stop: the empty box with the plus, its words, the microphone and the faint disc; typed
  words and the disc lit; the plus and its list over the box with `attach` first, an option picked
  and its values listed, a value picked and set while the typed words stayed, then sent with the
  disc; a press, a sentence and Return, which sent it; typed words, a press, a sentence and the
  disc, which sent both; the same stopped with the microphone, which left both in the box; 42 s of
  five sentences, all five in the box in order within a second of the stop; a sentence and then a
  minute of nothing, which left it in the box with the microphone at rest; an agent at work with the
  disc as a square, and a press on it that stopped the agent; and each button's words over it. Not
  seen: the system's file picker, which a scratch copy cannot answer, and any of it with a real
  microphone, so where the line between a voice and a room falls (`dictation::VOICED`) is a guess
  until the owner has spoken into it.
- **Checked on people's speech (2026-12-18, an Apple M5)**, which the system's voice had stood in
  for until then: the scribe itself, given 150 sentences read aloud (LibriSpeech test-other), 150
  said in meetings (AMI), ten stretches of 90 s cut every 20 s as the core may cut them, and 40 of
  three sentences with gaps between, over its own `hear` order, once with the export it shipped with
  and once with the export of 2026-12-17 and nothing else changed. Words wrong of a hundred, earlier
  then later: 4.49 and 3.69 read aloud, 13.06 and 11.07 in meetings, 24.5 and 15.2 over the 90 s
  stretches, where the words left out went from 437 to 161; the differences read aloud and over the
  stretches are outside what chance gives, the one in meetings on its edge. A sentence of 8 s takes
  0.20 s where it took 0.16 s, and the scribe holds 0.2 to 0.3 GB more. The full-precision files,
  the system's Core ML through ONNX Runtime, the MLX port, Whisper large-v3-turbo and a beam search
  were each measured on the same speech and were no better, slower, or both. None of it is the
  owner's voice or what is said to an agent. The speech, the scripts and every number:
  `Northroom/Research/research_notes/Local dictation accuracy upgrade/`; the page:
  `Northroom/Plans/2026-12-18-dictation-upgrade.html`.
- **Checked the engine (2026-12-18, later, the same Mac and the same speech)**: the scribe with
  transcribe.cpp against the scribe with ONNX Runtime and the export of 2026-12-17, each over its
  own `hear` order. Words wrong of a hundred, ONNX Runtime then transcribe.cpp: 3.69 and 3.72 read
  aloud, 11.07 and 10.31 in meetings, 15.2 and 15.8 over the 90 s stretches cut every 20 s, 3.69 and
  3.49, and 3.59 and 3.59, over the two sets with gaps; none of the differences is outside what
  chance gives. A sentence of about 4 s said after 3 s of nothing, as a person dictates, on a Mac
  busy with other work: 0.09 s in the middle and 0.16 s at the slowest, where it was 0.11 s and 0.21
  s; a sentence of 8 s straight after another, 0.09 s where it was 0.22 s. Ready 0.1 s after it
  starts where it took a second. Memory, loaded and after a piece of 90 s: 0.20 and 0.29 GB where it
  was 1.02 and 2.70 GB. Two things were found by measuring and are in the program for that reason:
  without the quarter second of silence in front the 90 s stretches came to 17.4 wrong of a hundred,
  outside chance; and with the engine's own count of threads a sentence said after a pause took up
  to 1.2 s, with two it does not. Given a folder that held the earlier files, it downloaded its own,
  checked it, heard a sentence and deleted the earlier folder. Silence and hiss of 0.5 to 20 s are
  written as nothing. The same notes and page.
- **Checked the second hearing and where pieces are cut (2026-12-18 and 19, the same Mac)**, by a
  program that gives the core's own rule what a recorder would, 20 ms at a time, over 21 stretches
  of about 90 s (the ten from meetings, and eleven made of sentences read aloud by different people
  with 0.3 to 1 s between them), and has the scribe write each piece. Heard once and then twice,
  words wrong of a hundred: 7.26 and 3.86 read aloud, where the words left out went from 103 to 12
  of 2,563, the difference on the edge of what chance gives since a few lost runs carry it; 15.32
  and 15.49 in meetings, no gain. Of the 340 short sentences and stretches with gaps, not one was
  written differently. What a person waits after they stop, each said after 2 s of nothing: 0.15 s
  for 10 to 15 s said, either way; 0.32 s where it was 0.18 s for 16 to 20 s; 0.41 s where it was
  0.21 s for 24 s. Other places to cut were measured with the second hearing on and none wrote more
  words right than the rule there is (the first pause after 20 s): nothing cut before 40 s and then
  the longest pause, the same from 20, 25 and 30 s, and a pause of 0.6 or 0.8 s in place of 0.4 s.
  Cutting at the longest pause fell inside a sentence for none to 2 of a hundred cuts where the rule
  there is does for 41, on the made stretches, whose gaps are ours; and the person waited 0.4 to 0.9
  s after stopping where they wait 0.14 s, since the cut is further back and more is left to write.
  So the rule stays, until the owner's own speech (the folder `said`) says otherwise. The program
  and every number: the same notes, `bench/cuts/`.
- **Checked in the app (2026-12-19)**: a scratch copy built from the commit that has all of the
  above, with the scribe beside it, a stand-in agent, the model already in its folder and an earlier
  scribe's folder next to it, hearing a file in the microphone's place (`NR_MICROPHONE_HEARS`) in
  which the system's voice says "Um, can you open the GPUI window and, uh, run clippy on the core
  before you commit?". A press, the sentence, a press: the box held "Can you open the GPUI window
  and run Clippy on the core before you commit?"; the earlier folder was gone; and with the folder
  `said` made, it held the sound and the words as the model wrote them, "Um" and "uh" included. Not
  seen: a real microphone, the owner's voice, and the model's download counted in the box at its new
  size.
- **Checked on Windows (2026-12-30, an i9-12900K with an RTX 3070)**: the scribe alone, over its own
  `hear` order, given the same 150 sentences read aloud and 150 said in meetings. Words wrong of a
  hundred: 3.96 and 11.28, by a simpler count than the Mac's 3.72 and 10.31 were made with. A
  sentence of 7 to 13 s takes 0.18 s on the RTX 3070, 0.93 s on the processor's own graphics
  (UHD 770) and 0.75 s on eight of its cores with no chip; with Vulkan's library missing, and with
  it there and no driver, it hears on the cores. In a scratch copy of the app hearing a file in the
  microphone's place, on a desktop nobody sees: a press, the sentence, a press, and the words were
  in the box.
- **Known limits:**
  - **The real microphone has not been heard.** The recording through the audio queue, the system's
    question and the entitlement can only be seen in the signed bundle with the owner's yes, since
    the system asks him; a test that records for a second exists and does nothing without that
    leave. Everything after the samples is checked.
  - On a Mac a build that is not the bundle shows no microphone, since the system ends an app that
    asks without the bundle's words.
  - The model comes from Hugging Face, at a revision named in the program, so a file changed there
    is refused; a file removed there stops new downloads until the address is changed in a release.
    A copy at an address of ours would be surer.
  - Off a Mac the engine is built with AVX2, FMA, F16C and BMI2, which Intel's processors have had
    since 2013 and AMD's since 2015, but for Intel's cheapest (Celeron and Pentium Silver). There
    the microphone's press says the processor can't run dictation, and downloads nothing
    (`northroom_scribe::runs_here`). An engine that picks its instructions as it starts would remove
    this; the crate builds one only as libraries beside the program.
  - The engine is young and is built from its source. transcribe.cpp was eight months old on
    2026-12-18 and its crate calls itself in development; it is held at one version. Every machine
    that builds the scribe needs CMake and a C++ compiler, and off a Mac the Vulkan SDK, which
    `scripts/with-speech-engine.sh` gets at one version, checked, and puts nowhere but the build's
    folder; the first build takes a few minutes. Vulkan's programs make the scribe 50 MB on Windows,
    where it is 5 MB without them.
  - A newly built scribe takes about 5 s to be ready the first time it is started, and 0.1 s after
    that; why was not looked into. A tenth of a second of pure silence is written as "Yeah."; the
    app drops a press that short, and no longer silence did it.
  - The words come only after the person stops. Each piece is written without the one before it, so
    a sentence cut at a pause can get a full stop and a capital in its middle. Names and terms of
    the person's own are written as the model hears them ("div" for "diff"); nothing corrects them
    but the person's own list of words (above), which nothing fills for them: a list made from the
    workspace's files or the conversation, words learnt from what the person corrects in the box,
    and "conversation RS" joined into a file's name are not built. The reader is an agent, which
    reads those rightly, and each waits on the owner's own speech (the folder `said`) to say what is
    misheard. Measured 2026-12-18 with the engine's own program on 120 terms said by the system's
    voices: 72 right with no list, 83 with a list of 14 plain words, which changed none of 310
    ordinary sentences; a list of 444 words forced a wrong word into 7 of the 310, and a file's name
    with a dot in it cut sentences short where it was said. Nobody's speech joins "conversation RS"
    into a file's name, so that is a rule after the words are written, not a list.
  - Whether someone speaks is told by loudness alone, set low (a tenth of the way from a quiet room
    to a raised voice) so that a soft voice is not cut off: a loud room never counts as quiet and is
    heard for the whole ten minutes. Neither has been tried with a real microphone.
  - What the box says of the microphone (no leave, none found, the download's count) shows only
    while the box is empty. With words in it there is the line while the model comes and the
    struck-through microphone when it cannot hear.
  - While an input source that composes characters is on (Japanese, Chinese, Korean), ⌥Space may go
    to it first; the press on the microphone still works.
  - Only the message box of a conversation and the start box. A terminal, a page and the other
    fields have no microphone, and nothing reads the microphone's state to assistive technology.
- **Rejected:**
  - Saying what was said by itself once the person goes quiet. None of the eight programs read on
    2026-12-10 does it for dictation (Claude Code, the Claude apps, Codex, ChatGPT, Grok Build, Muse
    Code, VS Code, Wispr Flow; `Northroom/Plans/2026-12-10-message-box-and-dictation.html`): each
    puts the words in its box to be sent by hand, or sends on a key or a second press. A word said
    to send ("press enter") is an experiment where it exists.
  - The system's own dictation (the microphone key on a Mac) as the whole answer: it is there only
    where the system has it, differs on each, and puts no microphone in the box. Whether it types
    into the box was not checked.
  - A service (OpenAI's, Deepgram's, the agent's own): a cost a word, an account, and what people
    say leaving the computer.
  - Whisper large-v3-turbo: more than twice the download for more words wrong in English, by the
    published scores. Moonshine and the streaming models: words as they are said, for more of them
    wrong, and a box whose words change under the person.
  - The model inside the app's download: every download fifteen times as large for something many
    will never press.
  - The runtime inside the app: 1.6 GB in the app's own memory with no way to give it back, and a
    fault in it would end the app and its windows. With the engine of 2026-12-18 the memory is 0.3
    GB and the fault is still the reason.
  - `transcribe-rs` as a dependency (2026-12-10): it did not build against the `ort` the app could
    link, and brought array and audio crates for a decode of 150 lines, which was ported here with
    its licence. Neither is here since 2026-12-18: the engine is the same author's transcribe.cpp,
    which has the decode in it, and the ported decode and ONNX Runtime are deleted.
  - Other models on the same engine (2026-12-18), until the owner's own speech can judge them:
    Cohere Transcribe 2.0 Nano got the most words right (3.21 read aloud and 8.50 in meetings) and
    writes every "uh"; Parakeet Ultra 9.61 in meetings and no better read aloud. Both are a change
    of one file and its name.
  - Words shown as they are said, a clock, a full-width wave, a start sound, a floating bubble,
    settings for the model or the key: each is one more thing to read, and the page weighing them is
    linked above.
  - Cleaning the words up with a language model before they land: a second model or a service, and
    words the person did not say. The agent that reads them is a language model already.
