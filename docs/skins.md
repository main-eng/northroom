# Making a skin

A skin is the look of the whole of Northroom: its colours, a living picture behind the whole
window, the glyphs and the marks of a session's states, the faces its words are set in, and
two sounds. Where everything is, and how large, is
never a skin's: every skin works with every version. The rules are ADR-0027 in `DECISIONS.md`;
the code is `apps/native/core/src/skin/`. Anyone, or any agent, can make one: a skin is a folder
of plain files, and nothing in it runs, so a skin from a stranger is safe to open.

## Choosing a look

Open **Settings ▸ Appearance**. Every theme is in one grid that scrolls. Type to find a
theme by its name, its collection or what is in its picture: "castle", "rain", "space". The
row under the search field narrows the grid to one collection. **Yours** holds the theme you
have on, the ones you have used, newest first, and the skins you made.

Each tile is your own window as it would look in that theme: your files, your widgets, whatever
was open when you opened Settings. It stands on the theme's painting. Point at it and it fills
the tile. The picture of your window stays in memory and is never saved or sent.

Click a tile to keep its light and dark versions together. The arrow keys try the next tile
on, the whole window with it. Return keeps it. Escape puts back what was on, then clears
what you typed. The theme in use is named at the top of the page, and a tick marks its tile.

**Light**, **Dark**, **System** and **Daylight**, at the top right, say which version shows.
**System** follows the computer. **Daylight** follows the sun: the light version from sunrise,
the dark one from sunset. On a Mac an illustrated theme goes with it. Over the hour or so the
sun is low, the painting of the day passes into that of the night under a warm light, its rain,
mist and lamps with it. Words and panels change once, when you have typed nothing for a minute.

Northroom works out the sun from the date and your computer's time zone. It asks for no location
and sends nothing. At the edge of a wide time zone, sunset can come about an hour early or late.
Where the sun stays up or down for days, the day is that of a place at 59.5 degrees. In the
settings file it is `"theme": "system"` with `"followDay": true` under `appearance`.

The 24 illustrated themes come in six collections. Each is one place painted twice, by day and
by night, and each one moves.

| Collection | Themes                                                       |
| ---------- | ------------------------------------------------------------ |
| Heroes     | Sentinel, Rooftop Watch, Ronin, Noir                         |
| Nature     | Aurora Bay, Whale Song, Koi Pond, Riviera, Sakura Station    |
| Fantasy    | Kingdom, Dragon Roost, Spirit Forest, Sky Islands, Two Moons |
| Cozy       | Glasshouse, Lo-fi Study, Fox Den, Snow Cabin                 |
| Games      | Midnight Drive, Kaiju, Matchday                              |
| Future     | Neon District, Deep Space, Event Horizon                     |

A theme from an earlier version that is no longer here keeps its colours and shows no picture.

**Colors** holds 32 presets without pictures. Your window fills their tiles.

| Presets                                                                                   |
| ----------------------------------------------------------------------------------------- |
| Northroom, Terminal, Nord, Rosé Pine, Gruvbox, Solarized, GitHub, One Dark Pro            |
| Dracula, Ayu, Night Owl, Tokyo Night, SynthWave ’84, Cobalt2, Catppuccin, High Contrast   |
| Graphite, Newsprint, Espresso, Sage, Fog, Oyster, Fjord, Amethyst                         |
| Ultramarine, Tangerine, Black Cherry, Mint Chip, Amber CRT, Phosphor, Bubblegum, Electric |

Try High Contrast for stronger separation between panels, Graphite for a neutral workspace
or Newsprint for warmer paper.

**Customize**, beside the theme in use, opens the settings of that theme: how much of its
picture shows, how blurred it is behind the glass, the space round the panes, its sounds, and
the colours of the mode shown. Switch between
**Light** and **Dark** there to adjust the two modes independently. While a theme of colours is
on, each mode can have one of its own: Newsprint during the day and Graphite at night.
**Themes** goes back to the grid.

What you change stays yours and stays with that theme. Another theme starts as its maker made
it, and the first one has your changes again when you come back. A newer version of a theme keeps
them too: a colour you picked stays, and everything you left alone is the new version's.
**Reset** beside a setting puts the theme's own back. **Your changes** says how many there are,
with **Reset all** beside it. In the settings file they are under `changes` in `appearance`, by
the theme's id, and only what you changed is there.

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
choose a collection and a theme to borrow its heading face and sounds. Choose **None** to remove
the borrowed style. The style is your change, so the theme's own files stay as they are.
**Picture** adjusts how much of the image shows. **Motion** stills it. **Sounds**, off at
first, plays the theme's own when a session needs you or finishes.

## The app's icon

On a Mac the icon in the Dock can follow the theme. In **Customize**, choose **Theme** under
**App icon**. Northroom cuts the theme's picture round what it is of, so a skin you make has an
icon with nothing more to draw. A theme of colours gives the icon its background and its accent.
**Picture…** takes a picture of your own, and **Northroom** puts the black icon back. Northroom's
four corners are on every icon.

The icon stays while the app is closed. Finder keeps showing Northroom's own.

In the settings file it is `"icon": "theme"` under `appearance`, or the name of a picture beside
the settings file.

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
  "id": "5f0c6a52-6a3e-4d6b-9a57-0c1d2e3f4a5b",
  "version": 1,
  "name": "My Castle",
  "keywords": "castle bridge lake night",
  "picture": "scenes/night.svg",
  "strength": 90,
  "glass": { "blur": 100, "spacing": 8, "corners": 12, "solid": 0 },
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

- **`id`** is who the theme is, for good, whatever its name or folder is called. A person's
  changes are kept by it, and a newer version is known by it. Use a random one, up to 64 letters,
  digits and hyphens. A theme made by copying another needs an id of its own, or none.
- **`version`** is a whole number. **Share** raises it by itself when the theme has changed since
  it was last sent, so leave it alone.
- **Colours** are `#RRGGBB`: `background`, `foreground`, `accent`, `cta` (the filled buttons,
  the accent when left out), `contrast` (0 to 100, 50 the usual ladder), and a session's four
  states, `needsYou`, `finished`, `working` and `idle`. `terminal` may list the terminal's
  sixteen colours in ANSI order. Northroom aims for 7:1 contrast for body text, 4.5:1 for
  secondary text, button labels and named terminal colours on the page, and 3:1 for state marks.
  Programs still receive the exact terminal colours you picked.
- **`strength`** (0 to 100) controls how much of the picture shows in open areas. Moving the
  Picture slider overrides this value.
- **`glass`** is how the window's panes stand on the picture. Each value works by itself:
  - `blur` (0 to 100): 100 is frosted, 0 shows the picture sharp through the pane.
  - `spacing` (0 to 24): the points between two panes, and nearly as many to the window's edge.
    At 0 the panes touch and reach the edges.
  - `corners` (0 to 24): how far a pane's corners are rounded, in points.
  - `solid` (0 to 100): how much of the picture the glass hides beyond what its text needs. 100
    shows none of it.

  **Blur** and **Spacing** in Customize change the first two for you alone.

- **`keywords`** are words for what the picture shows, with spaces between them. Typing one
  in Settings ▸ Appearance finds the skin, as its name and its collection do.
- Every file is named from the skin's folder, and a name that leads out of it (`../x`, `/x`)
  names nothing.

## A living picture

The window is glass over one picture. The sidebar, the open file, the terminal, the
message box, menus and widgets are panes of frosted glass, each taking the light of what is
behind it. Between and beside them the picture is as sharp as it was painted.

`scene` in `skin.json` says what moves. It can be named at the top for both modes or inside
`light` and `dark`. Every part is optional, and a picture with no scene only follows the pointer.

```
"depth": "depth.webp",
"scene": {
  "rain":   { "amount": 1, "slant": 0.1, "speed": 1, "before": 0.6 },
  "mist":   { "amount": 0.4, "height": 0.5, "speed": 1, "color": "#8C9DB4" },
  "drift":  { "kind": "embers", "amount": 0.5, "size": 1.6, "speed": 1, "color": "#FFB257" },
  "sway":   { "amount": 1, "from": 0.65 },
  "parallax": 1,
  "atWork": 1,
  "lights": [{ "x": 0.7, "y": 0.6, "radius": 0.2, "strength": 0.5, "color": "#FFB44A", "flicker": 0.9 }]
}
```

- **`depth`** is a grey picture of the same place: white is near, black is far. What is near
  moves more than what is far as the pointer moves. Rain and mist fall behind what is near.
  960 by 540 is enough. Any depth model makes one from the painting.
- **`rain`** falls behind anything nearer than `before` (0 far, 1 near), so none falls indoors.
  Over 1, it falls in front of everything.
- **`drift`** is what floats: `snow`, `embers`, `petals` or `dust`. `size` is in points.
- **`sway`** moves what is nearer than `from`, as leaves in a light wind.
- **`atWork`** is how much of the rain and drift falls inside the message box while its agent
  works: 0 is none, 1 the usual, 1.5 the most. A light in the accent runs round the box as well,
  in every theme.
- **`lights`** are up to four lamps, flames or screens in the painting. `x` and `y` are shares of
  the picture from its top left, `radius` a share of its height. `flicker` is 0 for a steady
  lamp and 1 for a flame.

Numbers out of range are held to what still draws well. A scene is numbers and colours, never
code. The picture stops moving when the window is not the active one, when the system asks for
reduced motion and when **Motion** is off in **Customize**. It is the same on a Mac, Windows and
Linux; a computer without a graphics processor shows it still. A paired iPhone shows the scene on
its Home, and the skin's glass, colours and heading face everywhere.

The glass gives the picture behind it fuller colour, most where it is nearly grey, since its tint
takes colour away again. It thickens until body text keeps 7:1 against the brightest or the darkest
fiftieth of the picture, and grey text 4.5:1, however blurred or clear it is. What `scene` adds to the picture, a lamp's glow or
mist, is never brighter or darker than that behind a pane. A picture without blown-out whites in
the dark theme, or deep blacks in the light one, keeps the glass clearer.

### Its name in the painting

A person who opens Northroom for the first time picks a theme from full-window paintings, each with
its name standing in it. `title` in `skin.json` says where. Only the themes that come with Northroom
are offered there, so one of your own needs none.

```
"title": { "words": "AURORA\nBAY", "from": 0.04, "to": 0.8, "middle": 0.34, "tall": 0.5,
           "depth": 0.7, "weight": 800, "light": "#1E3A4C", "dark": "#FCF8E8" }
```

- **`words`** is what it says, a line each, when that is not the theme's `name` as written.
- **`from`** and **`to`** are where it begins and ends across the picture, and **`middle`** how far
  down it is, all from 0 to 1. It is as large as fits, up to **`tall`** of the window's height.
- **`depth`** is how near it stands: what the picture's `depth` shows as nearer covers it. More
  than 1 is in front of everything.
- **`weight`** is the weight of the heading face. **`light`** and **`dark`** are its colours, where
  the theme's own do not read well there.

## GIFs

Choose **From a picture…** and select a GIF to make a looping wallpaper. Turn **Motion** off to
keep the first frame. The desktop app plays the loop in open areas, keeping the first frame
behind text. It stops when the window is inactive, the picture is hidden or the system asks for
reduced motion. The picker shows a still thumbnail.

The player reads one frame ahead. For animation, keep the GIF within 32 MiB, 4096 pixels on
either side and 8,847,360 pixels in total. A larger GIF can still supply a static picture.
The loop repeats for as long as it is visible, with a minimum frame delay of 33 ms.

**Motion** stays with the person across themes. Sharing a skin includes its GIF and leaves the
recipient's choice in place.

## The picture

A picture file (anything the system reads: PNG, JPEG, HEIC, WebP, GIF) or a scene in vectors, an SVG
of at most 4 MB, drawn at the window's size so it is sharp on any screen. It covers the window,
centred and cropped to fill it. A painting 3840 pixels wide is sharp on every Mac's screen.

For a day and night pair, set `light.picture` and `dark.picture` separately and keep the place
the same in both, so one `depth` serves them and **Daylight** can pass one into the other. Put the subject right of centre: the sidebar and
the open file cover the left. Leave room at the edges for narrow windows.

A GIF shows behind a plain veil: at the chosen strength
on an empty tab and beside words, and at a fifth of it or less behind them.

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

SVGs in `icons/` replace a glyph by its name. The names: `arrowLeft` `arrowRight` `house` `folder`
`eyedropper` `slidersHorizontal` `plus` `file` `close` `caretUp` `caretDown` `caretRight` `filePlus`
`folderPlus` `chartLine` `creditCard` `gamepad` `squaresFour` `terminalWindow` `terminalPlus`
`copyPlus` `clipboardPaste` `arrowUpDown` `import` `microphone` `microphoneOff` `speakerHigh` `stop`
`arrowUp` `arrowDown` `eye` `globe` `reload` `sidebar` `folderOpen` `pencilSimple` `trash`
`fileText` `fileCode` `check` `gear` `filmStrip` `musicNote` `image` `cube` `sun` `sunset` `moon` `monitor`
`play` `playFill` `pause` `dotsSixVertical` `copy` `fileZip` `arrowSquareOut` `export` `textT`
`textHOne` `textHTwo` `textHThree` `listBullets` `listNumbers` `checkSquare` `quotes` `code` `minus`
`table` `circleNotch` `magnifyingGlass` `arrowCircleUp`, and the media player's: `mediaPlay`
`mediaPause` `mediaSound` `mediaMuted` `mediaFullscreen` `mediaLeaveFullscreen` `mediaMore`
`mediaDownload` `mediaCaptions` `mediaSpeed` `mediaPictureInPicture` `mediaTick` `mediaBack`
`mediaPillPlay` `mediaPillPause` `mediaPillSound` `mediaPillMuted` `mediaPillMore`.

The sidebar shows whether a folder is open by its icon: `folder` closed, `folderOpen` open. Bring
both. With `folder` alone, a folder's row has a small caret at its right end instead.

Draw on a 20 by 20 or 24 by 24 view box. A mark or glyph drawn only in black (or
`currentColor`) is a mask, drawn in the colour the view gives it, as the app's own are; one that
names any other colour, a gradient or a pattern is drawn in its own colours. Glyphs are small:
give them strong shapes and an outline.

## Faces

`fonts.interface` takes Inter's place for every word, `fonts.code` Geist Mono's for code in
pages and conversations, and `fonts.heading` is for the names of the session list's groups
alone. Each is a TrueType, OpenType or WOFF2 file of at most 32 MB, and is used as soon as the
skin is. Settings says when a face can't be drawn. A font the person chose for themselves in
Settings ▸ Appearance ▸ Customize comes before the skin's. For a face you didn't make, include a
licence that lets you pass it on. Put it beside the face as `fonts/OFL.txt`.

## Sounds

`sounds.needsYou` plays when a notice says a session came to need the person, and
`sounds.finished` when one finished: never for the session on screen while the person is at the
window, and once for any number told together. Any file the system plays (M4A, WAV, AIFF, MP3);
keep each under a second and a half, and quiet at its start. They are off until the
person turns them on in Settings ▸ Appearance ▸ Customize ▸ Sounds. Only a Mac plays them yet.

## Sharing

Choose **Share** beside the theme in use, or Control-click any tile. Northroom makes one file,
`<name>.nrtheme`, and opens the system's share sheet: send it by AirDrop, Messages, Mail, Slack,
Teams or a shared folder. On Linux it shows the file in its folder. Only the people
you send it to have it. Nothing goes to Northroom, and there is no account and no public page.

- The file holds the theme as you see it, with your changes in it: pictures, faces and their
  licence, sounds and colours. Your settings and other files stay out. The place a photo was
  taken is blanked in the copy that goes.
- Colour themes can be shared too, and a different one for each mode goes as one theme.
- A theme of someone else's, or one of Northroom's, that you changed goes out as a theme of your
  own: "Ronin Remix". A borrowed style counts as a change.

Whoever gets the file double-clicks it on a Mac. Or, on any system, they put it in their
Northroom folder, open it there and choose **Use theme**. The theme is added under **Yours** and
put on. Nothing in it runs.

**Updating it.** Change your theme and send it again. For whoever has it, opening the new file
updates the one they have and keeps their own changes to it. In **Customize**, **Version** then
has the way back to the one before. A file older than what they have changes nothing.

**Themes online.** Northroom can also show themes from a library of its own, once that opens.
A tile with an arrow is not on this computer yet: choose it and it is downloaded and put on. Then
it is under **Yours** and is brought up to date by itself, with your changes kept. After **Go
back**, that version stays until there is a newer one.

A theme's folder still opens too: `<name>.nrskin`, as earlier versions sent it. The file is a
zip of that folder.

## What is refused

So a skin from anyone stays safe and quick, a file is left out, and Northroom's own used in its
place, when it is not a plain file (a link to a device or a pipe), when it is larger than its
limit (a glyph or mark 256 KB, a scene 4 MB, `skin.json` 1 MB, a face 32 MB), or when an SVG
draws a picture from somewhere (`<image>`, `<feImage>`) or declares an entity. So is a face that
takes far more drawing than a font needs. A skin holds no code: no CSS, no scripts.

## Making one with an agent

Ask an agent in a Northroom session, giving it this page: "Make me a skin called Night Market:
lantern-lit stalls by night, a wooden sidebar, a paper lantern for needs-you." It writes the
folder in the skins folder, and the tile shows as it works. Choose the skin again in Settings to
see new glyphs, marks and faces. An agent can draw scenes, glyphs and
marks in vectors or use pictures you supply or create.
