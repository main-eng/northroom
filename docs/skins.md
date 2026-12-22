# Making a skin

A skin is the look of the whole of Northroom: its colours, a picture behind the window, the
materials and frames of the title bar and the sidebar, the glyphs and the marks of a session's
states, the faces its words are set in, and two sounds. Where everything is, and how large, is
never a skin's: every skin works with every version. The rules are ADR-0027 in `DECISIONS.md`;
the code is `apps/native/core/src/skin/`. Anyone, or any agent, can make one: a skin is a folder
of plain files, and nothing in it runs, so a skin from a stranger is safe to open.

## Choosing a look

Open **Settings ▸ Appearance**. Every theme is in one grid that scrolls. Type to find a
theme by its name, its collection or what is in its picture: "castle", "rain", "space". The
row under the search field narrows the grid to one collection. **Yours** holds the theme you
have on, the ones you have used, newest first, and the skins you made.

Click a tile to keep its light and dark versions together. The arrow keys try the next tile
on, the whole window with it. Return keeps it. Escape puts back what was on, then clears
what you typed. Switch modes to see each version or choose **System** to follow the
computer. The theme in use is named at the top of the page, and a tick marks its tile.

The 168 illustrated themes come in 15 collections. Travel, Animals, Games, Fantasy,
Sports and Abstract hold sixteen each, in two rows of this table.

| Collection   | Themes                                                                                                    |
| ------------ | --------------------------------------------------------------------------------------------------------- |
| Nature       | Aurora Bay, Koi Pond, Red Canyon, Whale Song, Ink Peaks, Maple Path, Savanna, Wildflower                  |
| Travel · 1   | Riviera, Sakura Station, Deco City, Cape Light, Desert Sky, Courtyard, Mountain Rail, Balloon Fair        |
| Travel · 2   | New York, London Fog, Paris Rooftops, Carnival, Floating Market, Santorini, Great Wall, Pink City         |
| Cozy         | Lo-fi Study, Bookshop Pup, Rainy Window, Snow Cabin, Window Cat, Vinyl Hour, Glasshouse, Café Crème       |
| Animals · 1  | Fox Den, Panda Grove, Coral Reef, Moon Owl, Ice Shelf, Bunny Garden, Axolotl, Wild Mustang                |
| Animals · 2  | Corgi Park, Shark Reef, Tiger Trail, Tree Frog, Highland Calf, Snow Leopard, Hummingbird, Tabby Twins     |
| Anime        | Sky Courier, Ronin, Moon Bakery, Night Runner, Star Weaver, Thunder Fist, Lantern Street, Moss Keeper     |
| Games · 1    | Arcade, Voxel Isles, Dungeon Key, Star Racer, Kart Club, Critters, Farm Life, Last Boss                   |
| Games · 2    | Battle Drop, Wasteland, Retro Future, Checkmate, Pinball, Dice Tower, Pocket Game, Rally Stage            |
| Fantasy · 1  | Kingdom, Dragon Roost, Spirit Forest, High Seas, Comic Hero, Spellbound, Pixel Quest, Lost Valley         |
| Fantasy · 2  | Viking Hall, Olympus, Desert Kings, Elven Glade, Phoenix, Sunken Palace, Gothic Spires, Dark Academia     |
| Heroes       | Solar Wing, Slipstream, Rooftop Watch, Tidecaller, Dark Matter, Jade Sentinel, Secret Agent, Paper Knight |
| Mystery      | Noir, Raven Hall, Clockwork, Deep Below, Night Shift, Specter, Crimson Mask, Kaiju                        |
| Sports · 1   | Matchday, Grand Prix, Hoops, Surf Break, Ballpark, Fresh Powder, Center Court, Fairway                    |
| Sports · 2   | Gridiron, Ice Rink, Wicket, Fight Night, Velodrome, Kickflip, Summit, Track Meet                          |
| Music        | Blue Note, Soundcheck, Concert Hall, After Hours, Pop Star, Block Party, Backstage, Bluegrass             |
| Seasons      | Snow Globe, Pumpkin Lane, Lantern Festival, Diwali, Marigold, Summer Cove, Spring Picnic, Midnight Bloom  |
| Future       | Neon District, Lunar Outpost, Deep Space, Steel Giant, Synthwave, Cloud Port, Circuit Lab, Star Sail      |
| Space        | Event Horizon, Red Planet, First Contact, Lift Off, Gravity, Star Bridge, Solar Wind, Alien Garden        |
| Abstract · 1 | Paper Hills, Prism, Contour, Ring Theory, Silk, Bauhaus, Blueprint, Frequency                             |
| Abstract · 2 | Chrome, Vaporwave, Tessera, Orbitals, Terrazzo, Opaline, Midcentury, Still Water                          |

**Colors** holds 32 presets without pictures. Each tile previews a terminal in the
preset's own colours.

| Presets                                                                                   |
| ----------------------------------------------------------------------------------------- |
| Northroom, Terminal, Nord, Rosé Pine, Gruvbox, Solarized, GitHub, One Dark Pro            |
| Dracula, Ayu, Night Owl, Tokyo Night, SynthWave ’84, Cobalt2, Catppuccin, High Contrast   |
| Graphite, Newsprint, Espresso, Sage, Fog, Oyster, Fjord, Amethyst                         |
| Ultramarine, Tangerine, Black Cherry, Mint Chip, Amber CRT, Phosphor, Bubblegum, Electric |

Try High Contrast for stronger separation between panels, Graphite for a neutral workspace
or Newsprint for warmer paper.

**Customize**, beside the theme in use, opens the settings of that theme: how much of its
picture shows, its borders and sounds, and the colours of the mode shown. Switch between
**Light** and **Dark** there to adjust the two modes independently. For example, you can
choose Newsprint during the day and Graphite at night. **Themes** goes back to the grid.
Choosing another tile sets both modes again.

**New theme daily**, beside the theme in use, puts on a different theme each day. Choose the
collection of the theme you have on, which the menu names, to stay within it, or **All
themes** for any theme there is, your own skins among them. Every theme has its day
before any has a second. The change comes at four in the morning, or the first time Northroom
is open after that, and sets both modes as choosing a tile does. The day you turn it on keeps
its theme. A tile you choose yourself stays for the rest of that day and takes the turns to
its own collection. In the settings file it is `"rotate": "collection"` or `"rotate": "all"`
under `appearance`.

Choose **From a picture…**, beside the search field, to make a skin. Northroom copies the
picture into a new folder, writes a `skin.json` naming it and takes the colours from the
picture. Your own skins appear together under **Yours**. In **Customize**, under **Style**,
choose a collection and a theme to borrow its frames, materials, icons, marks, heading and
sounds. Choose **None** to remove the borrowed style. **Picture** adjusts how much of the
image shows. **Sounds** turns the notifications on or off.

## Where skins live

In the `skins` folder beside the settings file: `~/.config/northroom/skins` on a Mac. Each skin
is a folder named `<name>.nrskin`. When you choose, borrow or share a built-in skin, Northroom
writes a complete copy in `skins/.shipped`. To change one, copy its folder into
`skins` under another name. Northroom repairs its own copies. A skin's folder shows in Settings ▸ Appearance as a tile as soon as it is
there, even before its `skin.json` is finished.

```
My Castle.nrskin/
  skin.json
  scenes/day.svg, scenes/night.svg
  materials/stone.svg, materials/oak.svg
  frames/studs.svg, frames/rule.svg, frames/knot.svg
  marks/needs-you.svg, marks/working-1.svg … marks/working-4.svg, marks/finished.svg, marks/idle.svg
  icons/folder.svg, icons/file.svg, …
  fonts/Heading.ttf, fonts/OFL.txt
  sounds/horn.m4a, sounds/bell.m4a
```

## skin.json

Every key is optional. A colour left out is read from the picture, then taken from Northroom's
own look. What is named at the top is for both modes; `light` and `dark` name what differs in
each: their colours, and a picture, materials or frames of their own.

```json
{
  "name": "My Castle",
  "keywords": "castle bridge lake night",
  "picture": "scenes/night.svg",
  "strength": 90,
  "materials": { "titleBar": "materials/stone.svg", "sidebar": "materials/oak.svg" },
  "frames": {
    "titleBar": "frames/studs.svg",
    "sidebar": "frames/rule.svg",
    "divider": "frames/knot.svg"
  },
  "light": {
    "background": "#F7EED6",
    "foreground": "#2B1D10",
    "accent": "#9B2F2F",
    "cta": "#8F2D2A",
    "picture": "scenes/day.svg",
    "materials": { "sidebar": "materials/parchment.svg" }
  },
  "dark": {
    "background": "#130E0A",
    "foreground": "#F3E6C8",
    "accent": "#E2B44F",
    "needsYou": "#F2C35E",
    "finished": "#C9A66B",
    "working": "#F3E6C8",
    "idle": "#BBA985",
    "contrast": 50
  },
  "fonts": {
    "interface": "fonts/Body.ttf",
    "code": "fonts/Mono.ttf",
    "heading": "fonts/Heading.ttf"
  },
  "sounds": { "needsYou": "sounds/horn.m4a", "finished": "sounds/bell.m4a" }
}
```

- **Colours** are `#RRGGBB`: `background`, `foreground`, `accent`, `cta` (the filled buttons,
  the accent when left out), `contrast` (0 to 100, 50 the usual ladder), and a session's four
  states, `needsYou`, `finished`, `working` and `idle`. `terminal` may list the terminal's
  sixteen colours in ANSI order. Northroom aims for 7:1 contrast for body text, 4.5:1 for
  secondary text, button labels and named terminal colours on the page, and 3:1 for state marks.
  Programs still receive the exact terminal colours you picked.
- **`strength`** (0 to 100) controls how much of the picture shows in open areas. Moving the
  Picture slider overrides this value.
- **`keywords`** are words for what the picture shows, with spaces between them. Typing one
  in Settings ▸ Appearance finds the skin, as its name and its collection do.
- Every file is named from the skin's folder, and a name that leads out of it (`../x`, `/x`)
  names nothing.

## Motion and borders

Choose **From a picture…** and select a GIF to make a looping wallpaper. **Play GIF** appears
when either mode uses a GIF. Turn it off to keep the first frame. The desktop app plays the
loop in open areas, keeping the first frame behind text. It stops when the window is inactive,
the picture is hidden or the system asks for reduced motion. The picker shows a still thumbnail.

The player reads one frame ahead. For animation, keep the GIF within 32 MiB, 4096 pixels on
either side and 8,847,360 pixels in total. A larger GIF can still supply a static picture.
The loop repeats for as long as it is visible, with a minimum frame delay of 33 ms.

**Borders** controls the bottom of the title bar and the right edge of the sidebar.
**From the theme** keeps the artwork, fitting the panel to the waves on water themes.
**Fitted wave** and **Moving wave** give any theme the same curved edge. **Off** hides the
two edges and leaves the divider above sessions alone. **Edge light** adds a moving highlight.
Reduce Motion keeps the wave and highlight still.

These choices stay with the person across themes. Sharing a skin includes its GIF and leaves
the recipient's motion and border preferences in place.

## The picture

A picture file (anything the system reads: PNG, JPEG, HEIC, WebP, GIF) or a scene in vectors, an SVG
of at most 4 MB, drawn at the window's size so it is sharp on any screen. It covers the window,
centred and cropped to fill it. An empty tab shows it at the chosen strength. So does the space
below and beside terminal output and between a conversation and its message box. Behind words
the picture fades to at most one fifth of that strength. A setting of 90 shows up to 18 percent
of the picture behind text.

For a day and night pair, set `light.picture` and `dark.picture` separately. Put the subject a
little right of centre and below the middle. This keeps it clear of the sidebar and the first
few lines of a terminal. Leave room at the edges for narrow windows.

## Materials

`materials.titleBar` and `materials.sidebar` are tiles repeated from the surface's top left
corner: an SVG whose units are points, or a picture file drawn two of its pixels to a point.
Make the tile repeat without a seam (an SVG's `feTurbulence` with `stitchTiles="stitch"` does).
The surface's own colour is laid over the tile just thickly enough for its words to read, so a
bright material comes out paler; a dark one under dark-theme words shows almost as drawn. A
title bar is 42 points tall: a tile that tall lines up with it.

## Frames

SVGs drawn where no words are, so they never cover any:

- `frames.titleBar` repeats along the title bar's foot, up to 12 points tall.
- `frames.sidebar` repeats down the sidebar's right edge, up to 12 points wide.
- `frames.divider` is drawn once, centred on the line above the sessions list, up to 160 by
  16 points.

A frame drawn only in black takes the accent colour, so it follows whatever colour the person
picks; one in colours of its own is drawn in them.

## Marks and glyphs

SVGs in `marks/` replace a session's state marks: `needs-you.svg`, `working.svg`, `finished.svg`
and `idle.svg`. Numbered frames (`working-1.svg`, `working-2.svg`, …, at most 24) make a short
animation at 8 frames a second. A mark keeps the app's motion so a session's state reads whatever
the art: needs-you hops, and working turns, unless it moves by frames of its own in colour (a
torch flickers; it doesn't spin).

SVGs in `icons/` replace a glyph by its name. The names: `arrowLeft` `arrowRight` `house`
`folder` `eyedropper` `slidersHorizontal` `plus` `file` `close` `caretUp` `caretDown`
`caretRight` `filePlus` `folderPlus` `chartLine` `creditCard` `gamepad` `squaresFour`
`terminalWindow` `terminalPlus` `copyPlus` `clipboardPaste` `arrowUpDown` `import` `microphone`
`microphoneOff` `arrowUp` `arrowDown` `eye` `folderOpen` `pencilSimple` `trash` `fileText`
`fileCode` `check` `gear` `filmStrip` `musicNote` `image` `cube` `sun` `moon` `monitor` `play`
`playFill` `pause` `dotsSixVertical` `copy` `fileZip` `arrowSquareOut` `export` `textT`
`textHOne` `textHTwo` `textHThree` `listBullets` `listNumbers` `checkSquare` `quotes` `code`
`minus` `table` `circleNotch` `magnifyingGlass` `arrowCircleUp`, and the media player's:
`mediaPlay` `mediaPause` `mediaSound` `mediaMuted` `mediaFullscreen` `mediaLeaveFullscreen`
`mediaMore` `mediaDownload` `mediaCaptions` `mediaSpeed` `mediaPictureInPicture` `mediaTick`
`mediaBack` `mediaPillPlay` `mediaPillPause` `mediaPillSound` `mediaPillMuted` `mediaPillMore`.

Draw on a 20 by 20 or 24 by 24 view box. A mark or glyph drawn only in black (or
`currentColor`) is a mask, drawn in the colour the view gives it, as the app's own are; one that
names any other colour, a gradient or a pattern is drawn in its own colours. Glyphs are small:
give them strong shapes and an outline.

## Faces

`fonts.interface` takes Inter's place for every word, `fonts.code` Geist Mono's for code in
pages and conversations, and `fonts.heading` is for the names of the session list's groups
alone. Each is a TrueType or WOFF2 file of at most 32 MB with TrueType outlines (a face of
PostScript outlines can't be drawn). The heading face of a built-in skin or style switches
immediately. Your own font files take effect the next time Northroom starts. Settings says when
a face is waiting or can't be drawn. For a face you didn't make, include a licence that lets
you pass it on. Put it beside the face as `fonts/OFL.txt`.

## Sounds

`sounds.needsYou` plays when a notice says a session came to need the person, and
`sounds.finished` when one finished: never for the session on screen while the person is at the
window, and once for any number told together. Any file the system plays (M4A, WAV, AIFF, MP3);
keep each under a second and a half, and quiet at its start. The person turns them off in
Settings ▸ Appearance ▸ Sounds. Only a Mac plays them yet.

## Sharing

On a Mac, Control-click an illustrated or personal skin in **Settings ▸ Appearance** to
open the share sheet. Finder, AirDrop and Mail treat the folder as one file. A built-in
illustration can be shared before you select it. Its pictures, fonts, licence and sounds
travel with it. When the recipient double-clicks the file, Northroom makes its own copy
and applies it. Colour presets have no folder to send.

## What is refused

So a skin from anyone stays safe and quick, a file is left out, and Northroom's own used in its
place, when it is not a plain file (a link to a device or a pipe), when it is larger than its
limit (a glyph or mark 256 KB, a scene 4 MB, `skin.json` 1 MB, a face 32 MB), or when an SVG
draws a picture from somewhere (`<image>`, `<feImage>`) or declares an entity. A skin holds no
code: no CSS, no scripts.

## Making one with an agent

Ask an agent in a Northroom session, giving it this page: "Make me a skin called Night Market:
lantern-lit stalls by night, a wooden sidebar, a paper lantern for needs-you." It writes the
folder in the skins folder, and the tile shows as it works. Choose the skin again in Settings to
see new glyphs and marks; new faces show at the next start. An agent can draw scenes, glyphs and
marks in vectors or use pictures you supply or create.
