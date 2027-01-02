# ADR-0027: A skin changes everything the window shows and nothing of where it is

- A skin is the person's look for the whole app: every colour, a picture behind the window, the
  glyphs, the marks of a session's states and the faces. The layout is not a skin's: where
  everything is, and its size, are the same in every skin, so every skin works with every version
  and every picture of the app in its documentation stays true.
- A session's state colours are the skin's (`theme::Statuses`). A skin may name each of the four
  (`appearance.<light|dark>.needsYou`, `finished`, `working`, `idle`); one it leaves out is derived.
  Needs-you takes the accent, so it is of the skin, unless the accent has no hue of its own (chroma
  under 0.04, as Northroom's monochrome) or is within 20° of the destructive red, which means a
  loss: then amber, as before. Finished is the same colour, calmer: 40% of the way to the muted text
  at 42% of its chroma. Working is the text and idle the muted text. Each, named or derived, is
  moved until it stands out at 3:1 from the page, the sidebar and the title bar, as text is moved to
  its own floors. A line a change adds keeps its green (`Token::Added`) and one it takes away its
  red, in every skin: every diff says them so. Settings ▸ Appearance ▸ Customize has a row for each
  state, in the colour it shows; one the person changes has the way back to the theme's own beside
  it (2026-12-23).
- A skin is a preset the app ships or a folder `<name>.nrskin` in `skins/` beside the settings file
  (`skin`), with a `skin.json` that may name a picture in the folder, how much of it shows (0 to
  100, 45 when it does not say), and either theme's colours and state colours. Every key is
  optional; a colour it leaves out is taken from its picture, then from Northroom's own look. Its
  call to action (`cta`, Primary in Settings) is its accent unless it names one, so the hue it was
  made for goes on the filled buttons (the one that sends, the first run's); a preset names its text
  colour and stays monochrome (2026-12-19). A name that leads out of the folder is no picture. A
  folder whose `skin.json` is missing or broken is still listed, named for its folder, so one an
  agent is still writing shows. The settings file says which skin is on (`appearance.skin`) and how
  much of its picture the person lets show (`appearance.picture`); a skin written there by hand or
  by an agent is put on as the file is read, except on a theme whose colours the person made their
  own. A theme picked by name in its dropdown takes the skin off (2026-12-19): the skin was put on
  again as the file was next read, so the pick undid itself.
- The picture is a picture file or a scene in vectors (an SVG, held to a glyph's rules with room for
  4 MB: `skin::art::scene_svg`), and either theme may name its own
  (`"light": { "picture": "day.svg" }`), so a scene can have a day and a night. The shell reads it
  off the window's thread (`kit::backdrop`) twice: 640 pixels on its long side for its colours, a
  picture file with the system's codecs (ADR-0004) and a scene with resvg, and as many pixels as the
  window has on its long side (in steps of 512, 1,024 to 4,096, read again once the window grows a
  quarter past it) to show. The core reads the small one (`skin::picture`): the accent is its most
  vivid hue, a hue weighing by its chroma squared so a small vivid patch outweighs a wide dull sky,
  as Material You scores colours; the grounds and text lean toward its overall hue; a picture
  without colour gives a monochrome skin, so needs-you is amber. For each theme it finds the spot
  text is worst over, in cells about a word's size (80 by 50): its brightest fiftieth under
  dark-theme text, its darkest fiftieth under light-theme text, since a peak alone (a star, the
  moon) would hide the picture behind every line.
- A skin's picture is a living scene, and the whole window is glass over it (2026-12-22, `scene`,
  `skin::scene`, kit `scene`; on Windows and Linux since 2026-12-27, below). The core draws one
  painting on a thread of its own, on a Mac into a `CAMetalLayer` under the window, which GPUI
  leaves clear: what is near moves more than what is far as the pointer moves (by the skin's
  `depth`), with rain, mist, snow, embers, petals or dust, leaves that sway and lamps that flicker,
  as `scene` in `skin.json` says in numbers and colours. The title bar, the sidebar, the open file,
  a session, the message box, menus and widgets are panes in the same picture: each says its frame
  as it draws (`kit::scene::pane`), and the scene shows a blurred, tinted copy of itself there, with
  a rim that catches the light. So the words are GPUI's and everything under them is one picture.
  The title bar is one strip of glass from edge to edge of the window, its foot the only edge in
  sight, and the panes under it are what floats; it was a pane of its own until the owner,
  2026-12-22: "Im not sure if I like the header here". What scrolls in a conversation ends at its
  glass, not in the gap round it. A screen that lays no glass of its own is placed on a pane
  (`screens::on_glass`), so what scrolls ends at the pane. A conversation is in the middle of glass
  that fills the tab, as without a skin (`conversation::layout`). Until later on 2026-12-22 it
  leaned left, on glass as wide as its words, to leave the scene in sight beside it; the owner read
  that as a fault: "Why is there this massive gap on the right when chatting". The glass thickens
  until body text keeps 7:1 over the worst spot, and shows no more of the picture than that; the
  Picture slider is a share of it. (Until 2026-12-27 it was a share of 46% at most, which most looks
  sat on whatever their text allowed.) The frosted copy has fuller colour than the painting, less
  the more it has already, and its light is held to that worst spot (2026-12-27, `as_glass` in
  `scene.wgsl`, `Theme::glass_holds`): text was checked over the painting alone, and the lamps and
  mist the shader adds took it under 7:1 in 47 of the 48 shipped looks, grey text to 2.1:1; measured
  in drawn frames it is now 7:1 and 4.5:1 in all of them, at full, half and no blur. Two colours as
  light as each other are not so under a tint, so the glass itself is held too, which is what text
  stands on (Noir's red scarf took it to 6.8:1). The rim is a hair of light, no longer a line.
  **Copied:** Apple's own glass (macOS 27), measured over the same paintings. The outline of what is
  near is grown and sloped in the depth, so nothing tears where near meets far. It draws at 30
  frames a second, 60 while it follows the pointer, and none while the window is not the active one,
  with Reduce Motion on, or with Motion off. If the GPU refuses it, the veil comes back.
  **Measured** on the owner's Mac: about 3% of one core with rain, 0.3% for a plain theme. **Why:**
  the owner, 2026-12-22: "right now the image is just like behind the chat box. Like what happens to
  other like sections of the app", with "videos or or GIFs or maybe even shaders", and "Really work
  on that UI UX because that's our main advantage here." **Copied:** Wallpaper Engine's 2.5D scenes
  (one painting, its depth, weather in front of it), and Apple's materials (panes that take the
  light of what is behind them). **Rejected:** a looped film for each skin, which is ten times the
  size, seams at its loop and can't rain behind a pane; the window server's own blur
  (`NSVisualEffectView`), which can't tell a pane from the gap beside it, takes the desktop's
  colours and can't be held to a contrast; a skin that brings its own shader, which is code from a
  stranger.
- The message box shows that its agent works (2026-12-23, kit `at_work`): a light in the accent runs
  round its edge in every theme, and over a scene the scene's own rain or drift falls in the box's
  glass (`scene.atWork`, 1 unless a skin says). It took the place of the line "Working" over the
  box; the owner: the button that stops the agent already shows it. The line stays for what is said
  nowhere else: a context nearly full, and what was left running. With reduced motion the edge is
  lit and still. What was said fades out over the box's top as it scrolls under it, by its own
  opacity, since over a scene there is no ground to fade it into; at the conversation's end nothing
  fades.
- **The scene is the same on Windows and Linux** (2026-12-27). It was the painting still behind a
  veil there, since GPUI has a place under its frame for another layer on a Mac only. The same
  shader now draws off screen, the frame is read back (`View::take`), and the shell paints it first
  in its own frame (kit `scene`, `Host::Painted`), so a pane, its rim, its shadow and what falls are
  the same pixels. The next frame is not begun until the shell took the last, so a window nobody
  sees costs nothing. A live page is a picture there too, and is clear where it paints nothing
  (`HtmlPage::set_clear`), so a widget stands on glass. Where a processor stands in for the GPU, the
  scene is still. **Measured** on the owner's Mac made to do the same (`NR_SCENE=painted`), a window
  of 1280 by 800 points at two pixels a point: 24% of one core while it moves, 5% into a layer, and
  none in either while it is still. So a frame that moves has at most those 4 million pixels, drawn
  larger in a larger window, and the pointer is followed at 30 frames a second and not 60.
  `scripts/glass-check.py` starts the installed app on both systems and holds the painting to show
  through the title bar and a widget, blurred and clear. A painting is a WebP file, which Windows
  reads only with an extension some computers lack, so what Windows can't read is read by the
  `image` crate, as on Linux. **Rejected:** a patched GPUI with a layer under its frame (ADR-0001);
  a second window behind the app's, which the two systems move and stack apart from it; and the
  still painting, which the owner turned down: "there shouldnt be any difference between the OS". A
  paired iPhone draws the scene too (2026-12-24, below).
- **A theme's glass is four values** (2026-12-27, `skin::glass`): `blur` (0 shows the painting
  sharp, 100 is as frosted as it gets), `spacing` (the points between two panes, 0 to 24; at 0 they
  touch, run past the window's edge and have no corners, rim or shadow there), `corners` (0 to 24)
  and `solid` (how much of the picture it hides beyond what text needs). A theme names them in
  `skin.json`, a person changes them by theme (`changes.<theme>.glass`), and each goes back by
  itself. The owner: "what if they dont want the outer padding or I dont want a glass and would like
  to see the wallpaper a little better", then "What gives the user the most freedom?". Customize has
  a slider for Blur and one for Spacing beside Picture, which took the place of Borders and Edge
  light, a wave and a moving line along two edges that a pane of glass has already; the other two
  are the file's, for a theme's maker and the person's agent. The copy behind the glass is drawn as
  small as its blur allows, down to an eighth, and at full size when it is clear, where rain and
  flakes are seen through it as well. A paired phone blurs as the computer does; one whose app is
  older keeps the least blur its small copy can show. **Copied:** the separate opacity, blur and
  padding of Ghostty, Kitty and Windows Terminal. **Rejected:** one switch for glass, which ties
  blur, padding and corners together, and a theme's own shader or style sheet, which is code from a
  stranger.
- Where no scene is drawn (for a GIF, and where there is no GPU that takes the picture), the picture
  shows sharp behind a veil (2026-12-20). The Picture slider sets the strength of the scene
  (`Token::Scene`) on an empty tab, below and beside a terminal's output and between a conversation
  and its working line or message box. Behind words the window's ground (`Token::Ground`) admits at
  most a fifth of that strength. It thickens further if the text could otherwise fall short of 7:1
  over the worst spot. The terminal measures text in cells and fills in pixels, counting the
  blinking cursor even when it is off. A soft edge beyond the last cell keeps the scene still as the
  cursor blinks (`kit::backdrop::open`). A conversation fades into its ground at both ends of the
  gap (`kit::backdrop::between`). The dots of Home's pages sit on their own panel. Open files and
  sessions let the window's ground show through (`Sheet`, `PanelSheet` and a terminal's ground). The
  title bar keeps a light veil of its own. Without a picture these surfaces keep their plain
  colours. Hosted native views such as a live page, a PDF or a film are opaque.
- A skin may lay a material under the title bar and the sidebar
  (`"materials": { "titleBar": "stone.svg", "sidebar": "oak.svg" }`, at its top or in either theme's
  own, 2026-12-19): a tile, a picture file drawn two of its pixels to a point or an SVG whose units
  are points, repeated from the surface's top left corner (`kit::materials`). The shell reads it as
  it reads the picture and hands its pixels to the core, which finds its worst spot the same way and
  lays the surface's colour over it (`Token::TitleBar`, and `Token::Sidebar`, nothing without a
  material) just thick enough for the theme's text, muted text and state colours to keep their
  floors there (`Theme::over_materials`): the text keeps its colours and the veil does the work, so
  a stranger's bright material can't make the sidebar unreadable. A material hides the picture under
  its surface.
- A skin may draw frames
  (`"frames": { "titleBar": "studs.svg", "sidebar": "rule.svg", "divider": "knot.svg" }`, at its top
  or in either theme's own, 2026-12-19, `kit::frames`): art in the room each part already has, where
  no words are, so nothing moves. Along the title bar's foot and down the sidebar's right edge a
  frame repeats, as tall or as wide as its SVG says up to 12 points; on the line above the sessions
  list it is drawn once, centred, up to 160 by 16. A frame that names colours of its own is drawn in
  them; one drawn in black takes the accent, so a club's colour picked as the accent runs along the
  edges. Corners in what shows beside the sidebar were weighed and left out: a terminal's first line
  starts at that edge, and frames never cover words.
- A skin may take a style (`"style": "kingdom"`, 2026-12-19): a skin the app ships whose materials,
  frames, glyphs, marks and faces it takes wherever it names none of its own, keeping its own
  colours and picture. Settings ▸ Appearance has a Style row, None or one of the shipped skins by
  name, for any skin that is not one the app ships, so a picture made a skin with From a picture…
  becomes a theme in one more choice: an anime still in Kingdom's oak, stone and gold. The choice is
  one of the person's changes to the theme (`appearance.changes.<theme>.style`, 2026-12-23) and not
  written into its files, so it stays through an update, Reset takes it back, and somebody else's
  theme sent on in another style is a theme of its own. Only a shipped skin can be a style, so no
  skin takes its style from one that takes its own from it; the style is read from the app's own
  copy in `skins/.shipped`, so a later version's art reaches a styled skin too, and a styled skin
  sent to another person needs only the app.
- Settings ▸ Appearance is the themes, and the settings of the one in use are behind Customize
  (2026-12-21, `settings::appearance::themes`, `settings::page::find`, kit `controls::skins`). From
  2026-12-20 the tiles were paged eight at a time by collection, over twenty-five rows of settings.
  The page now names the theme in use, with New theme daily and Customize beside it, then a search
  field, a row of collections (Yours, All, then each collection) and one grid of every theme that
  scrolls with the page. The field and the collections stay at the top of the pane while the tiles
  pass under them. All shows a tile of each collection in turn, so the first screen is a spread and
  not sixteen of one kind. Typing finds a theme among all of them, whichever collection shows: every
  word typed must start a word of its name, its collection or its keywords (`"keywords"` in
  `skin.json`), accents and capitals aside. Yours holds the theme in use, the ones kept before,
  newest first and at most 24, and the person's own skins; the list of those kept is the app's
  (`themes-used` in its own folder), since it is no choice of the person's (ADR-0014). A press keeps
  a theme. The arrow keys try the next tile on, the whole window with it; Return, or the keys going
  elsewhere, keeps it; Escape takes back the last thing done, first the theme tried, exactly as it
  was (colours changed by hand and the picture's strength with it), then the words typed. A theme
  tried is written to the settings file as one kept is, so the window, a paired phone and an agent
  reading the file see one look. Customize shows that theme's Picture, Blur, Spacing, Motion and
  Style and the colours of the mode shown only, under the theme's name, with Themes to go back to
  the grid where it was left. Only the rows of tiles in view are drawn and have their pictures asked
  for, and the grid's arithmetic is tested at a million tiles. **Why:** the owner, 2026-12-21:
  "Cleaner UI SImpilier. UI/UX that works for millions of themes". **Copied:** VS Code's theme list
  (the arrows try a theme on the whole editor, Enter keeps it, Escape goes back), Chrome's new-tab
  themes (daily refresh sits with the theme in use), Wallpaper Engine (what is yours apart from the
  catalogue, one search over everything) and macOS's wallpaper settings (the one in use at the top,
  one grid under it). **Rejected:** pages of tiles, which hide all but eight and have no place for
  search; a heart to mark favourites, since Yours fills itself with what was kept; filters beside
  the collections (light or dark, colour), which every theme here answers the same way, having both
  modes; a catalogue fetched from the web (the owner's decision 4, left to the agent, 2026-12-21:
  not now, there are no themes waiting for one, it needs hosting and someone reading what people
  send, and the picker need not change when it comes). **Known limits:** the core describes every
  tile each time the page changes: 6.7 ms for an arrow key over the 200 themes (measured 2026-12-21,
  an optimised build on the owner's Mac), and it grows with their number, so it suits a few thousand
  themes and not millions; past that the tiles must be asked for a range at a time. Keywords are
  English. Each tile shows the person's own window in that theme (below). A ring and a tick mark the
  selection. Labels on the accent, call to action and needs-you colour switch between paper and ink
  to keep 4.5:1 contrast, using pure white or black when both fall short. From a picture… makes a
  skin in any collection. It copies the selected image, writes a `skin.json` naming it and applies
  it. Each mode's dropdown names the skin that coloured it. The Picture slider controls the strength
  of its backdrop.
- The theme can change by itself, a new one each day (2026-12-21, `settings::appearance::rotation`).
  Settings ▸ Appearance has New theme daily beside the theme in use: Off, the collection of the
  theme in use by its name, or All themes (`"rotate": "collection"` or `"all"` in the settings
  file's `appearance`). The day decides the theme: the pool's tiles are shuffled once for each time
  round, so every tile has its day before any has a second, and nothing is remembered but the day of
  the last turn, which the app keeps in its own folder (`theme-day`), since it is no choice of the
  person's (ADR-0014). A day starts at four in the morning, so the look does not change on someone
  working at midnight. An app left open looks at the clock once a minute, on a thread that sleeps
  while nothing rotates; an app opened on a new day opens in that day's theme. The day it is turned
  on keeps its theme, and a tile picked by hand stays for the rest of its day and takes the turns to
  its own collection. A turn puts the theme on as its tile would: both modes, with what the person
  changed of that theme. A paired phone is told as for any change of theme. **Why:** the owner,
  2026-12-21: "the ability for themes to rotate every day automatically kind of like wallpapers".
  **Copied:** macOS's wallpaper Shuffle, which stays within the collection it is chosen in, and
  iOS's Photo Shuffle, whose slowest pace is Daily. **Rejected:** other paces (an hour, a week),
  which change the look under the work in hand or too seldom to notice, for a second row; a pick by
  hand that turns it off, as choosing a wallpaper ends macOS's shuffle, since there Shuffle is a
  tile among the tiles and here a row apart that would go off unseen; a random pick each day, which
  shows a theme twice while others wait unless a history is kept. **Left out:** a list of favourites
  to take turns. **Later:** `rotate` names which tiles take turns and nothing else, so a pace other
  than a day would be a key of its own; a name a version does not know reads as off and the rest of
  the appearance is still read; `theme-day` is the app's own, one number, removed when nothing
  rotates. **Checked** (2026-12-21): the core's tests of the turns, and a scratch copy of the app
  whose day lasts a few seconds (`NR_DAY`).
- Nine developer colour themes join the presets (2026-12-19): GitHub, One Dark Pro, Dracula, Ayu,
  Night Owl, Tokyo Night, SynthWave ’84, Cobalt2 and Catppuccin, the colour themes Northroom's
  people already run (VS Code's most installed: GitHub's 20.9 million, One Dark Pro's 13.0 million,
  Dracula's 11.2 million). Each brings its background, text and signature accent for each mode, and
  its terminal's sixteen colours, copied from its own VS Code theme (GitHub's v6.7.0 package;
  Dracula's light Alucard from its Cursor port; Catppuccin's v3.19.0 package; Ayu's text, published
  translucent, laid over its ground), all under the MIT licence. One Dark Pro, SynthWave ’84 and
  Cobalt2 publish no light theme: in a light theme they keep Northroom's light grounds with their
  accent, and their light terminal is derived; SynthWave ’84 publishes no terminal black or white,
  so its terminal is derived too. Shades of Purple was left out: its licence adds that anything
  built with it be MIT-licensed, which Northroom is not.
- The terminal's sixteen named colours are the skin's (`theme::TerminalColors`, a theme's `terminal`
  in the settings file and in `skin.json`): sixteen `#RRGGBB` in the ANSI order, or derived from the
  theme's own. Nord, Rosé Pine, Gruvbox and Solarized bring the palettes their makers publish,
  exactly (from Nord's and Rosé Pine's Alacritty themes, Solarized's README and Gruvbox's Vim
  colours; Nord publishes no light theme, so its light one derives them). Northroom and Terminal
  keep xterm's, as before. A skin of the person's brings its own sixteen, or derives them: black a
  shade off the ground, bright black the muted text, white and bright white the text, and the six
  hues kept where they are (red stays red, so a program's errors still read as errors) at the
  accent's vividness, each moved until it stands out from the ground at 3:1. A published palette is
  kept as its makers made it, even where an entry is as dark as its ground. Text drawn in one of the
  sixteen on the terminal's own ground is moved, by its lightness alone, until it reads at 4.5:1 on
  the plain ground and over the veiled picture (2026-12-20, `Palette::text_on_ground`), in every
  palette, the makers' too. The palette itself stays as given, for a cell's background and for a
  program that asks for a colour, and text over a ground the program chose keeps the pair it chose,
  as its 24-bit colours and the 240 indexed ones past the sixteen do. Before, xterm's read on the
  dark ground at 1.49 (black), 2.58 (bright black, the grey git, npm and agents write secondary text
  in), 2.87 (magenta), 3.19 (blue) and 3.21 (red), and the makers' as low as 1.0: Solarized's bright
  black is its ground, Gruvbox's black is its, and twelve of Rosé Pine Dawn's sixteen were under
  4.5. Moving only the derived ones was weighed and rejected: a person picks Nord for its hues,
  which stay, not for words they can't read, and the Design rules meet contrast by moving the
  colour. VS Code's terminal does the same by default, and Warp for the named colours alone.
- A skin's own glyphs and marks are SVG files in its folder (`skin::art`): `icons/<name>.svg`
  replaces the glyph or media glyph of that name, any of those `docs/skins.md` lists;
  `marks/working.svg`, `needs-you.svg`, `finished.svg` and `idle.svg` replace a session's marks, and
  numbered files (`working-1.svg`, `working-2.svg`, …, at most 24) are the frames of a short
  animation shown at 8 a second. One drawn only in black (or `currentColor`) is drawn in one colour
  as the app's own are, the glyphs in the colour the view asks for and a mark in its state's colour;
  one that names colours of its own, anything but black, a gradient or a pattern, is drawn in them
  (2026-12-19, `kit::colour_art`), at the size it shows, so a football is black and white and a
  torch burns. A mark keeps its motion, so what a session is doing reads whatever the art: needs-you
  hops, and working turns, except art that moves by its own frames, since a turning torch reads as a
  fault. A turn is drawn in 48 steps. With reduced motion a mark stands still on its first frame. A
  file over 256 KB, one that is not a plain file (a link to a device or a pipe), one that does not
  say it is an SVG, one that draws a picture (`<image>`, `<feImage>`) or declares an entity, one
  named for no glyph, or one that will not draw, gives way to the app's own. They are read as the
  skin is put on. A picture in an SVG is refused because the renderer reads whatever file it names,
  however large, on the thread that draws (usvg's own resolver, which GPUI keeps), so a skin from a
  stranger could hang the app at every start; a glyph drawn in one colour has no use for one
  (2026-12-19, found by the review before release). Every file a skin names is read so: only a plain
  file, and no more of it than its limit (`skin::file_at_most`).
- A skin may name its faces (`"fonts": { "interface": "fonts/X.ttf", "code": "fonts/Y.ttf" }`, files
  in its folder, at most 32 MB): the interface face takes Inter's place for every word, the code
  face Geist Mono's for code in pages and conversations; the terminal keeps its own. They take
  effect as the skin is put on (2026-12-23; before, at the next start): every layout the app keeps
  also remembers the faces it was measured in (`typeface::epoch`) and is made again when they
  change. A face may be OpenType, a face of a collection or WOFF2, with TrueType or PostScript
  outlines (CFF), fixed or varying on any axes: the kit reads its outlines at each weight the
  screens use and writes each as a static TrueType face, and a slanted italic of each, in a family
  of its own (`kit::fonts::outlines`), and the core sets text from the same file only once it has
  set a proof line at every weight without fault (`typeface::prove`). A broken file, or one that
  fails either step, is left out, Inter or Geist Mono is used, and Settings says the face can't be
  drawn. So is one that asks for more than a font needs (2026-12-23, `kit::fonts::bounds`): a few
  kilobytes can nest glyphs or subroutines until drawing one takes years, name one glyph or one
  table thousands of times until the memory is full, or map more letters than there are. What a
  glyph asks for is added up before it is drawn, with limits far above the fonts of a Mac, and what
  takes longer than ten seconds is given up. Underlines and strikethroughs are part of the proof: a
  font whose `OS/2` table holds no x-height, as Trebuchet MS and Optima, or that has none, as
  Courier, is struck through at the height of its own x. A WOFF2 face's tables are decompressed only
  as far as its directory says they reach, and one that says they come to more than 128 MB is
  refused unread (2026-12-19): a few kilobytes of Brotli can say gigabytes, and running out of
  memory, which no caught fault stops, would happen again at every start. A static face draws every
  weight at its own. The glyphs' stroke follows the interface face: `GLYPH_STROKE` times its
  lowercase l's stem over Inter's, from 1 to 2.4 (ADR-0013). A skin may also name a face for
  headings alone (`"heading"`, 2026-12-19): the names of the session list's groups are drawn in it,
  at 14 points since a display face reads small at the list's 11, and every other word keeps the
  interface face, since a medieval face on code can't be read. The platform measures and draws each
  heading as it paints (`text::PlatformFace`), clipping it to the row. Since no document layout
  depends on it, a bundled heading switches with the skin or its borrowed style (2026-12-20). The
  kit registers one upright weight on first use in a distinct family for each bundled heading face.
  A file of the person's own is registered once, as it is first shown (2026-12-23). A face's file is
  known by its size and time as well as its path, so one put in its place is read when the skin is
  put on again. A plain preset restores the interface face immediately. A page's title in it waits
  for the core to set it.
- The person may set the app's words and its code in fonts of their computer, whatever the skin
  (`appearance.font` and `appearance.codeFont`, a family's name each, 2026-12-23). Settings ▸
  Appearance ▸ Customize lists the families that hold the letters and digits (for code, those whose
  letters are all as wide), and one the computer no longer has stays chosen, is said, and gives way
  to the skin's face or the app's own until it is back. The fonts are read on a thread of their own
  once a font of the computer is chosen or Customize lists them, and again as one is installed,
  replaced or taken away (`kit::fonts::installed`), so nothing has to be opened anew. Reading them
  means opening hundreds of files, so the window never waits for it: a start reads only the files
  the chosen family was last found in (`Fonts.json` in the app's caches), and what the full reading
  finds takes over if it is different. Code's font is the terminal's too, as it is the person's own
  word for how code reads; a skin's code face still leaves the terminal alone. A family without a
  real weight draws the nearest it has, and italics are slanted, as for every face here. A skin's
  heading face stays, since it is the skin's look and not text to read.
  - **Rejected:** a font for each part of the app (three choices to keep in tune); a size for each
    font (the text size covers it, ADR-0014).
- The app's icon is the person's too (2026-12-24, `settings::appearance::icon`, `skin::icon`, kit
  `app_icon`). Tanner: "have the icon change based on the theme". Settings ▸ Appearance ▸ Customize
  has App icon: Northroom (its own black one, and what everyone has until they pick another, since
  an icon that changes with an update is hard to find in the Dock), Theme, or a picture of theirs,
  copied beside the settings file. The settings file has `appearance.icon` (`"theme"`, or the name
  of a picture beside it).
  - Northroom's four corners are on every icon and can't be taken off (Tanner, 2026-12-24: "Make the
    logo required. That will be my one bit of branding").
  - Theme follows the theme and its mode as they change. A painting is cut round what it is of,
    which the core finds (`skin::icon::subject`: where detail and unusual colour stand closest), so
    a theme anyone makes has an icon with nothing to draw. The place is found in the dark theme's
    painting for both. The corners have the size and place they have in Northroom's own icon on
    every ground (Tanner, 2026-12-24, after seeing them moved out to frame a picture: "Keep it the
    same size as default"), white on a picture and in the accent on a theme of colours. A picture
    cut out already, as a downloaded icon is, is taken whole.
  - The app draws the icon once, as a file (`Dock icon.png` in its own folder), shows it while it
    runs, and tells the Dock. While the app is closed the Dock shows it through a plug-in in the
    bundle (`gpui/shell/dock/NorthroomDock.m`, an `NSDockTilePlugIn`), the one way Apple gives. The
    plug-in is in Objective-C, since the Dock loads a class by its name, and only reads the file.
    macOS neither rounds such a picture nor leaves room round it (27.0, tried), so the core draws
    both.
  - **Known limits:** a Mac only. While the app is closed the icon stays as it was when it quit,
    whatever the light does. A picture of the person's own does not go with the look to their other
    computers, which show Northroom's icon until one is picked there.
  - **Rejected:** a switch that takes the logo off (built, then removed the same day); Finder's icon
    (`NSWorkspace setIcon:` writes into the bundle, and `codesign --verify --strict`, which the
    release and update checks ask, then refuses the app); the iPhone's (it takes only icons built
    into the app, and iOS says so with an alert at each change); an `icon.png` in a theme (none has
    needed one).
- **A theme has no sounds** (2026-12-27). From 2026-12-19 one could bring two, played as a session
  came to need the person and as one finished. The owner: "We should have the ability to turn off
  sounds for agents finishing etc. They should also be off by default", and then, asked whether to
  take them out on every system, yes. They played on a Mac alone while every system showed their
  switch, and off by default few would have found them. The system's own notice says the same, in
  silence: on a Mac and on Windows Northroom asks for no sound with it, and on Linux the desktop
  decides. A theme that names `sounds` still opens, and they are passed over.
- Northroom ships 55 illustrated themes in seven collections (24 in six until 2026-12-29), and 32
  colour presets (2026-12-22). Each illustrated theme is one place painted by day and by night at
  3840 pixels wide, its depth, its weather and lamps, and a heading face. They took the place of 168
  smaller pictures, each with icons, marks, trim and materials of its own: the owner asked for "all
  skins to be really cool and high quality" and redesigned, and trim and patterned bars fight with
  glass. A theme taken out keeps its colours in the settings that name it and shows no picture.
  Every character in them is Northroom's own. The paintings were made with Nano Banana 3 and their
  depths with Iris Z, both on fal. A skin of the person's own may still bring icons, marks, frames
  and materials. A preset keeps its interface and terminal colours in the same entry
  (`settings/appearance/presets.rs`).
- **A theme's tile is the person's own window in that theme** (2026-12-24, kit `miniature`,
  `controls::skins::tile`). It was the theme's painting alone, or a small drawn window for a preset.
  A theme moves nothing in the window, so one look at it serves every tile: as Settings opens, the
  window draws one frame without menus (since 2026-12-28: opened from a menu or from search, that
  was in every tile) and it is read back once (some 4 ms), before Settings covers it, and each of
  its pixels is sorted into how much of the text, the accent, a filled button or a state's colour it
  holds, or that it is a colour of its own. A tile lays the window's panes over its theme's
  painting, tinted as the window would be (`theme::Veil`), and gives those shares its own colours.
  Widgets and pages are WebKit's and not in that frame: their pictures are asked for at the same
  moment and laid in when they come. At rest the window stands on the painting, so what the theme is
  of still shows; under the pointer it grows to fill the tile. A theme without a painting has the
  window over the whole tile. Tiles are as wide for their height as the window is and at least 200
  points across. The picture is kept in memory only: what is on the person's screen is never written
  down or sent. `scripts/themes-check.py` holds the tile of the theme in use against the window
  itself.
  - **Known limits:** in a theme whose accent is its text colour, as Northroom's own is, an accent
    can't be told from text, so with that theme on the other tiles show accents in their text
    colour. A colour of a widget's own stays as it is in every tile. Where a frame can't be read
    back (Linux), and where Settings was already open as the app started, a tile is the painting
    alone, or the small drawn window, as before.
  - **Rejected:** laying the window out again for each theme (56 windows, each with its pages loaded
    again); a made-up window, the same for everyone, which shows nothing of how the person's own
    would look.
- **The tiles are there as the grid opens** (2026-12-24). The owner could "see them load in as I
  scroll" and asked whether it came from a server. Nothing did: each tile read the whole 3840-pixel
  painting, some 113 ms, one at a time, and forgot it once it was scrolled away. The app now carries
  each painting at 640 pixels too (`skins/shared/small`, 1.4 MB for all 48), four threads make the
  tiles, and those a screen above and below are made before they are scrolled to. A test holds each
  small painting against the whole one, so a painting that changes can't leave its small copy
  behind.
- The gallery reads built-in descriptions from the app. Choosing, borrowing or sharing an
  illustration writes an independent folder in `skins/.shipped`. The static catalogue
  (`skin/shipped/catalog.rs`) names the files each folder gets, including the heading face and its
  SIL Open Font License. Skins using the same face share one registration. Missing or outdated files
  are repaired. A link where a file belongs is replaced without following it. The app takes out
  folders of retired themes only in its own cache. Personal copies live beside that cache under
  names of their own.
- **A paired phone wears the whole theme** (2026-12-24, `remote::dress`, `PhoneScreens/Skin.swift`,
  `Painting.swift`, `Glass.swift`). Until then it took the accent and the four state colours and
  kept the system's own grounds. The owner: "the full theme should carry over". Home stands on the
  theme's painting, alive as on the computer, with each widget a pane of its glass; the inbox, a
  conversation, the files, a file and Settings are glass over all of it; words, lines, rows and code
  take the theme's colours, a page's title and Settings' headings its heading face, and a widget's
  page the `--nr-` colours it has here.
  - The computer's theme is the one source. It tells the phone both modes' looks (`look`,
    docs/phone-link.md) before the first `sessions` and whenever they change, and the phone keeps
    the last, so the theme is there as the app opens, before any link. A mode chosen here holds
    there; left to the system, each follows its own.
  - The scene is drawn by the computer's own shader and numbers, translated for the phone's Metal
    (`scene::sent`, as a model's is), so what moves in a theme is written once. The glass is as
    thick as the computer works out that text on it needs, over the whole picture, since a phone
    shows a tall cut of it that the computer never does.
  - Its files (the paintings, the depth, the heading face, the shader) go apart from the words, each
    named by what it holds (`art`), so the phone asks for one once and throws away one that came
    damaged. A theme changes whole, once its files are there: some 2 MB for one of ours.
  - The phone draws the scene 30 times a second only while Home is in sight, and not in Low Power
    Mode, with Reduce Motion or with Motion off here. The frosted copy behind text is one still
    picture, blurred once. Moving Home costs a simulator's app some 2% of one core; still, or out of
    sight, nothing is drawn.
  - Home's widgets begin at the top (2026-12-26). The first fifth of it had shown the painting
    alone; the owner took that for a fault: "for some reason there's a large gap at the top". The
    painting shows between the cards, under the last of them and round all of them while one is
    moved.
  - A phone linked to an older computer looks as it did, and an older phone takes the colours it
    knows from `look` and passes over the rest. A phone that forgets a computer forgets its theme
    with it.
  - **Rejected:** a picture of the scene made here and sent (a still one, or a film: megabytes for
    each phone's shape, and no tilt); themes chosen on the phone (a second source for one fact).
- **Known limits** (2026-12-20). Animated marks still copy their frames as they draw. Rebuilding
  Appearance still reads personal folders on the window thread. It reuses the gallery descriptions
  for the active skin. Bundled descriptions are read from memory.
- A skin is shared as one file (2026-12-19): the app declares `.nrskin` a package
  (`$identifier.skin`, conforming to `com.apple.package`), so Finder shows a skin's folder as one
  file and AirDrop or Mail sends it whole. Opened from outside, by a double click or `open`, a skin
  folder is taken in: copied into the skins folder under a free name, plain files and folders only,
  a link left behind, at most 2,000 files, 64 MB and six folders deep, beside it and moved into
  place, then put on (`skin::share::unpack`, `app_ffi::open_skin`); one already among the person's
  skins is put on as it is, and one that is itself a link is refused. Since 2026-12-23 a skin is
  sent as a `.nrtheme` file (below), which Share and a press of its tile with the secondary button
  both make. A skin is safe to receive because it holds no code.
- The format is written up for people and agents in `docs/skins.md` (2026-12-19): every file a skin
  may hold, every glyph's name, the limits and what is refused, and how to ask an agent for one. A
  test reads its example `skin.json` and its glyph names, so a key no skin has, or a glyph the app
  has none of, fails the build.
- **Not built:** a gallery page on the website. Decision 6 put it later: the site is one page, the
  app drawn in it, and the skins worth showing ship in the app.
- **Why:** the owner, 2026-12-18: "I think everything should be customizable… this is supposed to be
  their workspace", with "really advanced skins", "like an anime theme", and the state colours
  "maybe a different shade of one of our theme colors". The state colours were the only hues the app
  chose itself, against the rule that hue comes only from the person's choice. Weighed on
  `Northroom/Plans/2026-12-18-skins.html`, drawn for all six presets in both modes: fixed amber and
  green (as before), shades of the accent alone, and shades of the accent that must stand out. He
  approved the last with the rest of the page ("Let's do exactly what you picked"). Shades of the
  accent alone were rejected because the monochrome look has no accent hue, so needs-you would be
  the text and a session waiting on the person, the costliest thing to miss, would look like any
  other.
- Decided with it, to be built in this order: a skin is a folder of files with no code in it (a JSON
  file, a picture, SVG glyphs and marks, faces), so a skin from a stranger is safe to open and an
  agent can write one; one picture alone makes a whole skin, its colours taken from it and the
  picture shown behind the window dimmed only as far as text needs; the terminal's sixteen colours
  follow the skin; a skin may replace any glyph by name and the marks of the four states, which keep
  their motion; a skin may name the faces; the phone shows the skin; skins are shared as files, and
  the website may list some.
- **Copied:** Zed, whose every theme names its own status colours; Android's Material You and pywal,
  which make a whole scheme from one picture; Winamp's classic skins, which keep the layout and
  change every picture; VS Code's separate colour, file-glyph and product-glyph themes; Warp and
  Windows Terminal, which dim a picture behind the text.
- **Rejected:**
  - Skins that move or resize what the window shows: themes that do (Obsidian's and BetterDiscord's
    CSS) break whenever the app changes.
  - Code in a skin (CSS, scripts): a skin from a stranger could then do anything the app can.
  - A store, or skins that cost money (as CS:GO's): they are worth money because others see them and
    few exist; nobody else sees a person's workspace, and a store needs the accounts, server and
    payments ADR-0006 to ADR-0009 reject.
  - Characters from other people's works in the skins Northroom ships: what a person puts in their
    own skin is their own.
- **Built** (2026-12-18): the state colours and their Settings rows; skin folders, a picture's
  colours and its veil, and the tiles; the terminal's colours; the glyphs and marks; the faces; the
  shipped picture skins and the phone's colours.
- **Real themes** (2026-12-19): the owner on the three shipped: "I dont like our themes they dont
  look like the cool ones that I wanted", a medieval one, a Spider-Man one, a soccer one; then "like
  100 for all sorts of people and characters". A shipped skin was three colours a theme and one
  picture, blurred, so every skin came out a colour and a blur. Weighed on
  `Northroom/Plans/2026-12-19-real-themes.html`: Kingdom, Matchday and Comic Hero drawn in full,
  what people pick (Wallpaper Engine's 200 most subscribed, VS Code's themes by installs), 110
  ideas, and 19 decisions; the owner: "ok you decide. do what is best". What every theme that did
  this well changed (Plus! 98, Winamp, Galaxy Themes, game menus) was art and sound, not colour, so
  the engine grows by what a skin may draw: the picture sharp below the words, materials,
  full-colour glyphs and marks, frames, a heading face, two sounds (taken out again on 2026-12-27).
  Built so far: the picture sharp, materials, glyphs and marks in their own colours, frames, a
  heading face, two sounds, twelve themes in place of the old three, a style a picture's skin can
  take, sharing as one file, and a guide. Checked in a scratch copy of the app with a test skin, the
  Kingdom scene by night: the castle shows sharp under a terminal's last line and the words keep
  their veil; oak tiles the sidebar and stone the title bar, and their words read; the folders are
  wooden chests, a session that needs the person rings a gold bell, one at work burns a torch that
  flickers by its frames and doesn't turn, and idle ones are candles; gold studs run along the title
  bar's foot and a gold rule down the sidebar's edge, a knot sits on the line above the sessions
  list, and the groups' names are in Cinzel's capitals.
- The open picture is all in sight at 45 of 100, what a skin has unless it says, and fades to the
  page's own colour from there (2026-12-22). It showed whole at every place of the Picture slider,
  none included. A skin whose picture can't be read shows no picture, not the one before it.
- Known and left: a skin's lights and mist are not in the measure of what text stands over
  (`skin::picture`), so four bright steady lights in one place bring white text to some 3.6:1. The
  lights of the skins the app ships are weaker (0.75 at most, few of them over each other), but the
  text over them was judged by eye and not measured.
- **A theme and the person's changes to it are kept apart** (2026-12-23, the owner's yes to
  `Northroom/Plans/In progress/2026-12-23-theme-architecture`). A look is the theme as its maker
  made it (read, never written), then the person's changes to that theme, then the app's own rules
  (`theme::derive`, the contrast floors). The settings file holds the changes alone, by theme
  (`appearance.changes`, `settings::appearance::changes`), where it held a full copy of each mode's
  colours, so one edit froze them all. Now an update brings every colour the person left alone, a
  changed row in Customize has the way back to the theme's own, Reset takes all of them away, and a
  theme put back on has its changes still. A file from 1.15 or before is read once, as the app first
  opens it: what differs from the theme it names becomes changes, and it is written as this version
  keeps it, or, where a value in it does not read, only once the person changes something. What
  reads it (`changes::Copied`) goes in 1.18, two versions after the format changed, an exception to
  ADR-0011 so nobody's colours are lost. A change that only comes to equal a new version's colour
  stays the person's. A value of the wrong kind, as a hand may write one, is left out alone and not
  with the whole section. An older app that reads a new file shows the right theme without the
  changes.
- **A theme has an `id` and a `version`** in its `skin.json`. The id never changes and the folder's
  name is a label. The version is a whole number that rises, with nothing more to it, since nothing
  depends on a theme. Keys are only added to `skin.json`, never renamed or given another meaning.
- **Sharing is a file and has no server** (`skin::share`): Share beside the theme in use makes one
  `.nrtheme`, a zip, since a `.nrskin` is a folder a chat may refuse, and hands it to the system's
  share sheet. It holds what the person sees, their changes written in. Their own theme keeps its
  id, so the next file they send updates it wherever it went; anybody else's that they changed, in
  Settings or by hand in its folder, goes out as a theme of its own with `basedOn`. Where a picture
  was taken is blanked in the copy (`skin::place`). A file inside whose name Windows can't hold goes
  under one it can, and `skin.json` names it so. A theme is unpacked off the thread that draws and
  with no lock held, and what a file makes the app read for nothing is limited as well as what it
  unpacks to, so one made to be unpacked for ever is refused. An update takes the theme's place in
  one move and keeps the version before, to go back to; if any part of that fails, the version in
  use is put back. A version is taken away only when `skins/.shares.json`, which remembers them,
  says nothing goes back to it, so that file damaged costs nobody a theme. Links that open the app
  are left for when the site can carry their page.
- **Daylight** is the fourth choice beside System, Light and Dark (`appearance.followDay`,
  `skin::daylight`): the sun's height where the computer's time zone is, from the system's own
  `zone.tab`, or on Windows, which has none, from a table made of Unicode's list of its zones
  (`skin/daylight/windows.tab`), so nothing is asked and nothing sent; off by up to an hour in a
  wide zone. For a zone neither table has, the clock gives how far east it is and, by when it has
  summer time, which half of the earth. The picture of the day passes into that of the night while
  the sun is low, with a warm light at its height as it sets, and the theme turns once, when nobody
  has typed for a minute. The veil is measured over both pictures at the amount they are mixed. Past
  59.5° north or south the sun of 59.5° is taken, so every day has a light part and a dark one. It
  has a key of its own because an older app that met an unknown `theme` would drop the whole
  appearance. Off a Mac there is no scene, so the picture changes as the theme turns.
- **A library online** (`skin::library`), built and closed: it asks for nothing until `KEY` holds a
  key. One list signed with minisign, by a key of its own and not the app's release key, and files
  named by their SHA-256, all on a static site at `themes.northroom.com` (ADR-0006, ADR-0007). The
  picker shows a tile from the list and a small picture; a theme is downloaded when it is picked,
  checked against the list, and put on by the same path as a file from a friend. The list is asked
  for at most once a day, however often the app is started, only as Settings ▸ Appearance opens or
  while a theme from it is on this computer, and the request says nothing of who asks. An update
  waits until nobody has typed for a minute; one the person went back from is not brought again. A
  list older than the one here is refused. A theme in the list with the id of one the app ships is
  passed over, so both can be live while the shipped ones move out.
  `cargo run --release --example theme-library` makes the files; signing and publishing are the
  owner's.
- Rejected here (2026-12-23): writing the changes into a copy of the theme (an update would then
  undo them or never arrive); semantic versions; a manifest for each file so an update downloads
  only what changed (a theme is 1.3 MB); accounts, uploads and private links on our servers, which
  would need the first server that holds other people's files.
