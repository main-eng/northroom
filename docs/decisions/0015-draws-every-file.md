# ADR-0015: Northroom draws every file itself

- Every kind of file opens inside Northroom, drawn by its own code, the same on all three systems.
  Nothing is handed to another application.
- The core reads each format into Northroom's own types and the shell draws them (ADR-0001). Formats
  that share a container share its reader: `package` (zip and XML) serves Office and OpenDocument
  files, `compound` serves Office 97–2003. Documents and slides become a `deck` of pages,
  spreadsheets, contacts, events and zip archives (their contents, listed from the archive's index)
  a table, 3D files binary glTF the core's own renderer draws (`model`), and fonts a specimen drawn
  from their own outlines.
- A view reads right: the same words, numbers, pictures and positions, not a copy of another
  program's line breaks.
- A damaged file costs the person that file and nothing else (2026-12-26, `contained`). A reader
  that panicked on the thread that draws ended the app with every session in it, and one on a thread
  that draws stills or colours ended those until the app opened again. Each reader also bounds how
  deep it goes and how much it builds, which nothing can catch once it is too late. A test changes
  every fixture at random and reads it, with the files that once ended the app beside them.
- A save keeps what else a file is: who may read and run it, its access list and attributes, and a
  link to another file of the drive (2026-12-26, `drive::replace`). Its bytes are on the disk before
  they take the old ones' place.
- A view changes its file only where the change can be written back with everything else in the file
  as it was (amended 2026-12-03; before, a view never edited). The core makes the change, refuses it
  unless the file reads back with that one thing changed and the rest as it was, writes it at once
  (there is no Save), and takes it back exactly while the file is still as the change left it. Each
  kind keeps "as it was" in the strictest way its format allows:
  - Text is replaced in place, and every other byte stays (`splice`). Any file shown as its text is
    typed in as a plain text editor (`source`); a `.txt` file wraps its long lines to the view. A
    cell of delimited text is chosen and typed in the table view, keeping the file's delimiter,
    quoting and line breaks (`sheets::delimited`). A run of a rich text file or package (`.rtf`,
    `.rtfd`) is typed over where its text stands end to end in the file, written back in the file's
    own escapes (`deck::rtf`). A field of a contact or an event that is one line of its file (an
    email, a number, a title, a note, a summary, a place) is typed over in the table view, escaped
    and folded as the format asks (`sheets::directory`). A file that is text but has a view of its
    own (an HTML page, an SVG picture, a 3D model written as text, delimited text, contacts and
    events) is shown as its text to type in by View → Show Source (⌥⌘U), and in its own view again
    by the same key. A binary glTF model (`.glb`) shows the JSON it holds, written back around its
    binary data, which keeps its bytes (`mesh::glb_with_json`). A binary PLY model shows its header,
    where only the notes its maker left may change, and a binary STL its name of eighty bytes; the
    numbers after them keep their bytes (`mesh::ply_with_header`, `mesh::stl_with_name`). A font
    (TrueType or OpenType, unsigned) shows its family, style and full name, written to every record
    of its table of names, with the file's checks worked out anew and every other table as it was
    (`fontname`). A Matroska or WebM film shows its title, written over in the room the old one had,
    with the check of its part worked out anew (`filmtitle`). A Keynote, Pages or Numbers document
    shows its text, a line to each paragraph and to each thing its tables' cells say: typing in a
    line writes that run of text again and moves the places its styles and attachments start at, or
    writes the entry the cells share; a new or removed paragraph, a change across the start of a
    style, and an emptied cell are refused; and the picture of the document that Apple's application
    saved in the file is not made again, so the page drawn here shows the change only once that
    application saves. Keynote opens what is written; no change has been opened in Pages or Numbers
    themselves (`deck::iwa`). A sound file (MP3, FLAC, Ogg Vorbis and Opus, WAV, M4A) shows what it
    says of itself, a line each for its title, artist, album, album artist, composer, genre, year
    and track where its kind has a place for them, written back into its ID3v2 tag, comments or list
    alone: the sound and whatever else is said there keep their bytes, and the file its length when
    there is room. Where an M4A's sound follows its index and the index grows, the places its chunks
    are said to stand at move with it (`tags`). Undo there restores what the file says, and its
    bytes too unless the tag had to grow. A file in a zip archive is renamed by typing over its name
    in the table: every entry's data stays, and only the two headers that hold the name and the
    index's offsets are written (`package::with_entry_renamed`). A picture or a film is turned a
    quarter turn by View → Rotate Left (⌘L) and Rotate Right (⌥⌘L), which change only what the file
    says about which way up it is: the orientation in a JPEG's, PNG's, WebP's or TIFF's metadata,
    the turn a HEIC's index holds, the orientation of a camera's raw photo (DNG, CR2, CR3, NEF, ARW,
    RAF, ORF, RW2: in its first directory, in the TIFF a CR3 holds, or in the preview a RAF
    carries), whose preview is drawn the way up it says, the stored samples of a Photoshop document
    that is one flat picture (`deck::picture::photoshop_turned`), and the display matrix of an MP4
    or QuickTime film's tracks (`turn`). Its pixels are never decoded or packed again. A BMP and a
    GIF say no such thing, but neither loses anything in how it stores its pixels: a BMP's are moved
    to their new places, and a GIF's pictures are unpacked, turned and packed again, every pixel the
    one it was. A JPEG, PNG or WebP with no metadata is given the few bytes that hold an
    orientation, and keeps them when it is turned back; the player shows a turned film the way its
    matrix says (`VideoSource::quarter_turns`); a TIFF without one, and a film whose matrix is not a
    quarter turn, are refused.
  - An Office 97–2003 file is written over in place: the file keeps its length and every other byte,
    because its structures count every character after a place (`compound::Patch`). A number of an
    Excel workbook with no formulas, charts or pivot tables is typed over (`sheets::xls`); a run of
    a Word document or a PowerPoint presentation is typed over with text of the same length
    (`deck::doc`, `deck::ppt`), and other text is refused with the text left open and marked.
  - A zip package keeps every other part's bytes, and the changed part is replaced in place. A cell
    of an Excel workbook that holds a plain value is typed in (`sheets::workbook_edit`). Where
    formulas read the cell (amended 2026-12-04; before, a workbook with any formula took no change),
    every formula that depends on it, on any sheet and through other formulas, is worked out again
    by the core's own calculator and its saved result replaced with the cell (`sheets::formula`,
    `sheets::recalc`), and the change is kept only if the file then reads back with each formula
    holding what it comes to. The calculator gives no answer where Excel's is uncertain (a function
    it does not know, a number at the edge of fifteen digits, text that might be a date), and a
    change that needs such an answer is refused with the reason said under the cell. A cell that
    holds a formula is not typed over. A workbook with a formula whose text cannot be read (a
    defined name, a table reference, an array formula) takes no change, since what that formula
    reads is unknown. A run of text of a Word, PowerPoint or OpenDocument text or presentation file
    is typed over, keeping its look and its place (`deck::edit`): a name, a number, a misspelt word.
    A cell of an OpenDocument spreadsheet that holds text is typed over, in a spreadsheet with no
    formulas; its numbers and dates are also written in the cell's attributes and are shown.
  - A PDF is appended to, as the format means it to be changed, so cutting the update off gives the
    file back. A form's text field of one line and its check boxes are filled in (`pdf::forms`); an
    open field is drawn as the page will draw it, on white, in the field's own text size and place.
  - A database is changed by the system's SQLite, the engine that owns the format: one column of one
    row by its row id, so indexes follow and constraints hold (`sheets::database::edit`).
- Text is typed where it stands (amended 2026-12-04): a run of a document or slide is typed on the
  page itself, set in its own face and wrapped as the page wraps it (`deck::layout::marks_typed`),
  and a table's cell in the cell. What a sound, a font or a film says of itself is shown as a form,
  a labelled field to each line (`source::fields`; View → Show Details). A value the file cannot
  hold is not dropped silently: its field or cell stays open, marked, with the reason beneath it.
- A file takes no change where the change would not be the whole of it: a workbook with a formula
  that cannot be read, a table with triggers or a primary-key column, a signed, protected or
  encrypted document, a PDF with calculated fields. Kinds that hold no text or value a person types
  stay views, pictures and film apart from their quarter turn, and sound apart from what a sound
  file says of itself: photographs and other pictures made of pixels, film, sound, and the Apple and
  Adobe files shown by the preview they carry. Changing one of those is a picture, film or sound
  editor's work, which Northroom is not. Each kind left as a view is left for a reason: a HEIC whose
  index holds no turn would have to have it rebuilt; a Photoshop document with layers would have
  each layer, mask and line of type turned; a Matroska or WebM film has no turn its players agree
  on, and a title longer than its room would move every place its index holds; and what an Apple
  iWork document shows beyond its words (a cell's number or date, a new paragraph, its layout) is
  written in a form Apple does not document. A run is typed over only where it reads as it is
  written: text shared by every slide (a master or layout), a field's result and a run broken by a
  tab are shown. In an Office 97–2003 file a text cell (held in a table of strings the workbook
  shares) and a contact's name (held again in parts) are shown. Rows, columns, paragraphs and slides
  are not added or removed here; that is an agent's turn.
- Nothing goes to Quick Look. It was a stopgap while formats gained views, and it was removed when
  the last one did. A new kind of file gets its own view or shows its details.
- **A file with no view has a button that opens it in its own application** (2026-12-30,
  `preview::details::button`): an application or a shortcut to one, an installer, an e-book, a RAR
  archive, a document too large to draw. It stands under the file's name, kind and size and does
  what a double click on the row did already, which nothing on the screen said. The owner: "maybe
  they should be able to click applications and it just opens the app". It starts nothing by itself:
  a press on the row shows the file, since an agent or a download may have put a program there, and
  the system makes its own checks before one runs. It is for files the window can show nothing of,
  so a file with a view never gets one. A press never ends in nothing (ADR-0033): Windows asks which
  application to use, and elsewhere a notice says that none took the file, also when the system
  hands it straight back because Northroom is the only one (`columns::HandedOn`). Two presses within
  half a second open it once. **Rejected:** running another application inside the window, for which
  a Mac has no supported way as far as we know (not looked up); a list of applications of our own,
  which the Dock, the Start menu and their search are; and opening a program with one press on its
  row. **Left:** what starts an application but is written as text (a Linux `.desktop` file, a
  `.url` or `.webloc` to a game's or another app's address, and any `.url` where there are no web
  tabs) is still shown as its text.
- A file a terminal's program names opens here too (2026-12-19). With ⌘ held (Control elsewhere),
  the path under the pointer (`src/main.rs:12`, read as `terminal::paths` reads one, when it names a
  file or folder that exists) or a `file://` link the program wrote around its text (OSC 8, as
  `ls --hyperlink` and compilers write them) is underlined, and a press opens it in a tab of its
  own, as a path another program asks for. A web or mail address, in the text or written as a link,
  is underlined the same way and opens as a conversation's links do (ADR-0020): a web address in a
  web tab, or with ⌥ also held in the system's browser (ADR-0028), and a mail address in the mail
  app; a link of any other scheme opens nothing, since what a terminal prints can come from anyone.
  Links are underlined only while the keys are held, as iTerm2, VS Code and Ghostty do: underlined
  always, every path in a build's output would be dressed as a link the person did not ask about. A
  cell a tab started in is drawn blank (it drew what followed it a cell to the left, found while
  marking what a find matched).
- PDF is drawn by the core's own renderer (`pdf`): it reads the file's objects, fonts and colour,
  and rasterizes each page's marks into layers off the UI thread. A plain JPEG on a page stays with
  the system's decoder, as other media does (ADR-0004), cut to a rectangular clip; a JPEG that is
  see-through, masked, turned, clipped to a shape or in the four inks of print, and every JPEG 2000,
  JBIG2 and CCITT fax picture (scanned pages), is decoded in the core, with the hayro project's JPEG
  2000 and JBIG2 decoders and the `fax` crate's code tables, since not every system has decoders for
  them, and a system's decoder takes a page's ink for a photo's, which is the other way round
  (2027-01-01). A PDF's text can be selected, copied and found, its links followed (web and mail
  addresses, and pages), and a locked PDF asks for its password, kept in memory for the session
  only. Form fields show what was filled in and take typing as the bullet above says.
- Dragging selects in every file with words or cells, as it does in a conversation (2026-12-22,
  `screens::drag_edge`). In a page it selects words across its blocks, the title and a table's cells
  too, and Copy, Cut, Delete, typing over and Paste act on them (`page::words`): what was selected
  is taken out and the lines at either end join, a table keeps its cells, and Copy takes the
  Markdown, so a heading pastes as a heading. In a PDF, a deck and a document it goes on from page
  to page, letter by letter, in a file's own words as laid out (`deck::layout::letters`), so ⌘F
  finds in a Word or RTF file as well. In a table it takes a block of cells, copied as rows with
  tabs between them (`sheets::block`); a change is still to one cell, which Delete says of a block.
  A workbook with a formula that cannot be read takes no change, as before, but its cells are now
  chosen and copied too. Held past an edge, the pointer scrolls the view at a conversation's pace. A
  link opens when the button comes up, so a drag may start on one. The owner's ask: "It works for
  the ai chat session but I think it should work for other file types… Also I should be able to
  select the heading also". Replaced: a drag from one block into another selecting whole blocks
  (2026-12-21, as Notion does), which could not take part of a paragraph with the next, nor the
  title.
- Code is coloured by the core itself, the same on every system (2026-12-19, `highlight`): a source
  file shown as its text, and every code block of a page and of a conversation that names a language
  the core has a grammar for (JavaScript, TypeScript, TSX, JSX, JSON, shell, CSS, HTML, Python,
  Rust, Go, YAML, Markdown and SQL; a block names it by the first word after its fence,
  `rust,ignore` and `ts twoslash` too). The grammars and themes are shiki's, as its packages ship
  them (`core/assets/generated/syntax`, written by `scripts/syntax/grammars.ts`); the tokenizer is
  vscode-textmate's, the one shiki runs, written again in Rust; and the patterns are matched by
  Oniguruma, the engine shiki compiles to WebAssembly (the `onig` crate), so a file is coloured here
  token for token as shiki colours it. The answers shiki gave in JavaScriptCore are the tests'
  (`highlight_fixtures.json`, recorded by the highlighter this one replaced, and `recorded.json` by
  `scripts/syntax/record.ts`), and on 517 files of this repository, its packages and the system's,
  in both looks, every run was the same. The dark theme colours with github-dark-default and the
  light theme with github-light-default, as GitHub pairs them; each colour is then moved, by its
  lightness alone, until it reads at 4.5:1 on the ground it is drawn on (a code block's muted
  ground, a source file's panel), as a terminal's colours are (ADR-0027), which in Northroom's own
  themes moves none of github-dark-default's. A file is coloured on a thread of the shell's pool and
  a code block on the core's colouring thread (`highlight::blocks`), so neither holds the window
  still: a block is drawn plain until its colours are made, a few milliseconds after it is first
  laid out, the newest asked for first, and a block the agent is still writing keeps the colours of
  its lines that were whole while its newest are coloured, so nothing flickers as it streams.
  Colours are kept by a block's text, the last 4 to 8 MB of it. Measured (2026-12-19, release build,
  the core's work only): the stand-in's `code` answer, twelve blocks, is first laid out in 1.6 ms as
  before and its colours are made 1.1 to 1.7 ms later off the window's thread; on forty answers each
  holding 20 to 80 lines of this repository's Rust or TypeScript, the worst of 400 frames scrolled
  through them in colour took 1.5 ms (0.55 ms plain), and laying out and setting all 80 parts in
  colour took 30 and 23 ms against 15 and 13 plain. Colouring is about as fast as shiki in
  JavaScriptCore: TypeScript 0.85 MB a second against 0.81, Rust 2.1 against 1.5, CSS 0.26 against
  0.35, Markdown 1.2 against 4.5. Why: the highlighter ran shiki in the shell's JavaScript engine,
  which only the Mac has, on the window's thread a few milliseconds at a time, and only for files:
  Windows and Linux showed no colours, the light theme drew source in the dark theme's colours, and
  no code block had any (the owner's approval of `Plans/2026-12-18-what-to-borrow.html`, card d1,
  and ADR-0020's known gap). Copied: shiki's grammars, themes and answers; vscode-textmate's
  tokenizer and vscode-oniguruma's way of keeping each pattern's last search on a line. Rejected:
  giallo, a Rust highlighter with shiki's grammars, whose EUPL-1.2 licence is the owner's to decide;
  syntect and tree-sitter, whose grammars and themes colour otherwise than shiki and the site; the
  JavaScript highlighter run for blocks as well, off the window's thread (JavaScriptCore is a Mac's
  alone, and elsewhere it needs an engine with WebAssembly bundled); and a block coloured on the
  window's thread as it is laid out (a TypeScript file of 16 KB took 20 to 70 ms). Left out:
  grammars past the fourteen (each is about 50 KB of JSON and a fixture). A paired phone is sent the
  same colours for its own grounds (ADR-0016).
- A Mermaid diagram is drawn by the core (2026-12-19, `diagram`): a code block whose fence names
  `mermaid` (its first word, as GitHub reads it), in a page and in what an agent says, and a `.mmd`
  or `.mermaid` file, which is a picture as an SVG file is: its card, its row and its view show the
  diagram, and View ▸ Show Source shows its text to type in. Merman, Mermaid's own parsers and
  layouts written again in Rust against pinned Mermaid releases (MIT or Apache-2.0; the backend Zed
  draws its diagrams with), lays a diagram out and writes it as SVG, and the shell draws that SVG
  with resvg, as it draws an SVG file, as many pixels wide as the diagram is on the screen. While
  that changes, as when the sidebar is dragged, the picture it has is drawn at the new size until
  the sharp one is ready (2026-12-31, `thumbs::read_to_fill`; before, the block was empty
  meanwhile). Its colours are the theme's (Design rules): boxes in the page's colour on the block's
  muted ground, their outlines, lines and words in the text's colours, and only what tells data
  apart (a pie's slices, a timeline's sections, a mindmap's branches) in the app's colours for
  charts, each moved until it stands 3:1 from the ground, as a workbook's charts' are; a diagram
  that names one of Mermaid's themes keeps its shapes and takes the app's colours. Its words are
  measured as the core sets them (`typeface`) and drawn in the faces measured, the interface face
  and the code face, a skin's when it brings them. A diagram is made on a thread of its own
  (`diagram::drawings`), the newest asked for first, so neither a page nor a conversation waits on
  it: its block shows its source until it is made, a few milliseconds after it is first laid out,
  and is laid out again then. Drawings are kept by their source and colours, the last 8 to 16 MB of
  them, and a diagram Merman stops on is refused alone. A block shows its source, not its diagram,
  while it is typed in on a page (a press on a diagram types in its source, as on any code block),
  while an agent is still writing it (its fence not closed yet, so a diagram does not grow and jump
  with each piece; `page::ends_in_open_fence`), and in a conversation once the person asks with the
  button beside the one that copies it (`</>`, and the picture's button shows the diagram again,
  ADR-0020). One that cannot be drawn shows its source with one muted line under it: "Not drawn:"
  and Merman's reason ("Diagram parse error (flowchart-v2): Unterminated node label (missing `}`)");
  one of over 256 KB is not drawn. A diagram wider than its column is drawn smaller to fit it, in
  the middle of its ground. Measured (2026-12-19, release builds, on this Mac): Merman lays out and
  writes the owner's agents' five flowcharts in 0.1 to 4.8 ms, and 287 diagrams in 0.07 ms at the
  median and 1.7 ms at the most; drawing one's SVG at twice its size took 3 to 17 ms, on the shell's
  threads. Why: agents put Mermaid diagrams in plans and READMEs, and Northroom showed their source
  (the owner's approval of `Plans/2026-12-18-what-to-borrow.html`, card d3). Checked first against
  Mermaid's own renderer, mermaid.js 12.4.1 in Chrome
  (`Northroom/Plans/2026-12-19-mermaid-comparison.html`): of 289 diagrams (the five the owner's
  agents wrote, twelve written as agents write them, and the 272 examples of Mermaid's documentation
  for flowchart, sequence, class, state, ER, gantt, pie, mindmap and timeline), Merman drew 287, one
  that Mermaid itself refuses and one that asks for ELK's layout aside, and of 60 looked at side by
  side, 57 read as Mermaid's and 3 had a word broken where Mermaid's is not; mermaid-rs-renderer,
  the card's pick, drew 26 of the 60 right, 8 with boxes, lines and labels over each other, and 26
  wrong: it refused `<<interface>>` in a class and `->>+` in a sequence diagram, dropped a sequence
  diagram's async arrow and a chained flowchart node without a word, put a gantt's tasks decades
  apart, and took 14 to 118 ms on the owner's own flowcharts; it also writes copies of the system's
  fonts into `~/.cache/mmdr`. Copied: Mermaid's syntax and layouts, through Merman; Zed's choice of
  Merman over mermaid-rs-renderer (zed-industries/zed#57644, for the same reasons); GitHub's reading
  of a fence's first word; Obsidian's and Typora's source shown while a diagram is typed in.
  Rejected: mermaid-rs-renderer (above); Mermaid itself in a web view or a JavaScript engine
  (ADR-0001 keeps web views to live pages, JavaScriptCore is a Mac's alone, and the highlighter that
  ran there was replaced, ADR-0015's code colouring); a layout of our own for flowcharts and
  sequence diagrams first (Merman follows Mermaid's own code and releases across 35 kinds, with
  Mermaid's output as its tests; ours would trail what agents write, such as `@{ shape: … }` and the
  kinds past those two, for years); and Merman's draw list drawn as the app's own marks for now
  (sharper at any zoom, its words GPUI's own, but resvg already draws every SVG the app shows,
  markers, dashes and clips included; a step to take with a path mark in the shell). On the phone
  (2026-12-31, `remote::diagrams`, `Diagrams.swift`) a diagram is drawn in the same three places:
  the phone asks for it by its source, keeps it, and draws the SVG in a web view that runs no script
  and goes nowhere. It is laid out there closer than here (`NARROW`), and always whole: tried first
  at no less than 0.7 of its size and dragged sideways, one of three branches of a flowchart was
  past the edge with nothing to say so. Asked for by its source, not sent with what was said,
  because what an agent is saying is sent again with each word. Until then the phone showed the
  source, and the owner was sent two flowcharts there ("UI changes or new features most likely need
  to be on every device"). Left out: a diagram's links and tooltips (Mermaid's `click`); zooming
  into a diagram in a block; a diagram's thumbnail drawn again when the theme changes (it is drawn
  again when its file changes); and ELK's layout, which is EPL-2.0.
- 3D models are drawn by the core itself (2026-12-19, `model`), on the GPU device the video preview
  shares (wgpu on Metal, Direct3D 12 and Vulkan). Every 3D kind reaches it as binary glTF: a `.glb`
  as it is, a `.gltf` with the buffers and pictures it names gathered in from its own folder or one
  inside it (`model::pack`: a name that leaves the folder by `..`, an absolute path, a link that
  leads out or another scheme such as `http:` is refused, and no more than 1 GB is read), and the
  other kinds read as meshes (`mesh`). Its pictures decode through the system (ADR-0004). One
  renderer draws a model's still (its card, row and thumbnail, kept by `model_still`, which the core
  now draws on a thread of its own) and the opened model, lit and framed as three.js drew the stills
  until this change: three.js's physical material ported to WGSL (`model/shade.wgsl`), the same
  studio, three lights and soft light from all round, the same angle, scale and crop, checked side
  by side against three.js's stills of the sample models. So an opened model at rest is its still,
  and the still stands in its place until the first frame is up.
  - The opened model turns on a turntable: a drag across turns it about its own up, a drag down tips
    it towards or away from the camera, never past upright; let go during a drag it spins on and
    slows. A scroll or a pinch zooms about the pointer, a drag with Shift (or with the right or
    middle button) moves it, and a double click brings it back to the still's view. Zoom and move
    are of the picture, in its own plane, so the camera never goes inside the model. The studio's
    lights stay where they are as it turns, as a product photographer's do, so each side is lit as
    the still's front is. It stays on the still's square of studio grey, cut at its edges. On a Mac
    the core presents to a layer under the window (`kit::hosted`), as the video preview does;
    elsewhere it draws into a picture the shell draws in its own frame. Drawn: metallic and rough
    surfaces with their maps, normal and occlusion maps, emission and its strength, cut-out and
    see-through surfaces (the latter drawn last, back faces first), vertex colours, texture
    transforms, unlit materials, IOR, specular, clearcoat and sheen factors, skins where their
    joints' nodes put them and morph targets at their default weights. Left out, drawn without:
    transmission, volume, iridescence, anisotropy and dispersion, clearcoat and sheen maps, a file's
    own lights and cameras, animation, points and lines. A model that requires Draco, meshopt or
    KTX2 is refused, as it was. A paired phone shows the still at once and turns the model itself,
    with this renderer's shader and numbers (ADR-0016).
  - **Why the core, not a web view:** turning is motion, and drawn here it is smooth on all three
    systems: input reaches the drawing thread without crossing a process, and on Windows and Linux
    it is drawn at the screen's pace where a live page is shown as snapshots, about 30 a second. No
    web content process is held for each open model, and the GPU device is the one video already
    holds. The still and the view are one drawing, the same on every system instead of WebKit's,
    WebView2's and WebKitGTK's WebGL, and the hidden web view and window that drew the stills are
    gone. Measured on the owner's Mac: a still takes 10 to 15 ms once the studio's reflections are
    worked out, which takes about a second, once a run; three.js took a web view's start and a
    hidden window.
  - **Rejected:** a live sealed web view running three.js with orbit controls (three.js was already
    drawing the stills): a web content process for each open model, input forwarded across
    processes, and off a Mac the snapshots a live page is shown as. GPUI drawing the model in its
    own frame: GPUI has no outside texture on Windows or Linux, and on a Mac its `CVPixelBuffer`
    surface is what ADR-0001 rejected for video. Three.js for stills beside a view of our own: two
    renderers that drift apart, so the still would jump when the model began to draw.
- A workbook's charts are drawn by the core (`sheets::chart`, 2026-12-19) where its drawing anchors
  them over the cells, so a chart covers the cells it covers in Excel and grows with them, and the
  sheet reaches as far as its charts. A series is what the cells it names hold now, as Excel draws
  it on opening, so a cell typed over shows in its charts; a reference that names no range of the
  workbook falls back to what the chart part keeps of it (`c:numCache`, `c:strCache`). No formula is
  worked out: a cell's saved value is drawn, as the grid shows it. Drawn: bar and column, line,
  area, pie and doughnut, and scatter charts, side by side, stacked and stacked to 100%, with their
  title, axes, gridlines and legend; a 3D chart is drawn flat. Its title, labels, legend and rules
  are the theme's words and lines, so it reads in light and dark as the grid does. Its data are in
  the chart's own colours (a colour it names, or one of its workbook's theme), else in the app's
  eight colours for charts, a light and a dark step of each in an order that keeps neighbours apart
  for colour-blind eyes; either is moved in lightness, its hue kept, until it stands 3:1 from the
  ground, as the terminal's colours are. Text is never turned: an axis' title stands over or under
  its labels. Rejected: drawing what the chart part keeps alone (a cell typed here would not reach
  its charts, and openpyxl keeps nothing), and a chart at its size in Excel's points (Excel's rows
  are 15 points to the grid's 26, so it would stand over other cells than in Excel). Left: charts in
  PowerPoint and OpenDocument files, chart sheets, radar, bubble, stock and surface charts and Excel
  2016's own kinds (waterfall, treemap), every kind but the first of a chart that combines them, a
  second value axis, data labels, trend lines and error bars, and a 3D chart's depth. A paired phone
  draws them too, laid out by this layout at the size they stand at there (ADR-0016).
- A reader works from the format's specification or its reference implementation, and is checked
  against files another program wrote.
- **Why:** off the Mac a file without a view only shows its details, and on the Mac Quick Look draws
  a picture the app can't select from, search or keep the same across systems. A small fix (a wrong
  number, a misspelt name) should not need a turn with an agent or another application, and a fix
  that leaves every other byte alone cannot undo what an agent wrote.
- **Rejected:**
  - Quick Look for good: Mac only, read as a picture.
  - Opening the file in its own application: the person leaves Northroom, and needs that
    application.
  - Converting to HTML for the web view: ADR-0001 keeps web views to live pages.
  - PDFKit on the Mac and the web view elsewhere for PDF: two renderers that drew differently,
    neither of them ours.
  - A bundled PDF library (PDFium, MuPDF): a C dependency to build on three systems, and MuPDF's
    AGPL licence.
  - hayro, a PDF renderer in Rust, in place of ours at once (2027-01-01). Its interface changes from
    version to version, and nothing is promised on the time or memory a file made to do harm may
    take: one of 997 ended it. It is the second reader ours is checked against each night instead
    (`pdf::beside`, `slow-checks.yml`): a part of a public document that hayro shows and ours
    doesn't is a failure. For five weeks every PDF test passed while tax forms had lost their
    digits, what a Mac or LibreOffice had saved its words, and photos for print were negatives: the
    tests drew only files they had written themselves. On 697 hard files out of pdf.js ours lost
    half a page or more in 84, hayro in 50. If it still loses less after a month of changes to ours,
    hayro draws the page and ours goes; selecting, finding, forms and links stay ours.
  - A bundled office suite: its size, its licence and its release cycle.
  - An editor that reads a file into Northroom's types and writes the whole file out again (a word
    processor, a spreadsheet that saves a workbook): whatever the reader does not model is lost on
    the first save, and matching Word or Excel is those programs' work, not ours.
  - Changing a workbook cell that formulas read without working them out again: the cells that
    depend on it would go on showing the old numbers. Marking the workbook to be calculated when
    Excel next opens it was rejected for the same reason: until then the file, and every other
    reader of it, shows them.
  - Locking every workbook that has a formula (the rule until 2026-12-04): most real workbooks have
    one, so the table took no typing where a person most expects it.
  - Writing a database's pages ourselves: SQLite is on every system and is the only writer that
    keeps its indexes and journals right.
  - A plain-text file as a read-only page of paragraphs (what `.txt` was until this amendment): a
    note that cannot be typed in is the first thing a person tries to change.
