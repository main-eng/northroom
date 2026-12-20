# Making a skin

A skin is the look of the whole of Northroom: its colours, a picture behind the window, the
materials and frames of the title bar and the sidebar, the glyphs and the marks of a session's
states, the faces its words are set in, and two sounds. Where everything is, and how large, is
never a skin's: every skin works with every version. The rules are ADR-0027 in `DECISIONS.md`;
the code is `apps/native/core/src/skin/`. Anyone, or any agent, can make one: a skin is a folder
of plain files, and nothing in it runs, so a skin from a stranger is safe to open.

## The quickest skin

Settings ▸ Appearance ▸ **From a picture…** makes a skin of any picture: a folder holding a copy
of it and a `skin.json` naming it. Its colours are read from the picture, which shows sharp
below the last words of a terminal or a conversation. Everything below makes more of it.

## Where skins live

In the `skins` folder beside the settings file: `~/.config/northroom/skins` on a Mac. Each skin
is a folder named `<name>.nrskin`. The skins Northroom ships are written out in
`skins/.shipped`; to change one, copy its folder into `skins` under another name, since the app
writes its own again. A skin's folder shows in Settings ▸ Appearance as a tile as soon as it is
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
  sixteen colours in the ANSI order. Northroom moves any colour that would not read: text to
  7:1, muted text to 4.5:1, a state's colour to 3:1 against what it is drawn on. Pick the
  colours you mean; you can't make an unreadable skin.
- **`strength`** (0 to 100) is how much of the picture shows below the words; the person's
  Picture slider takes its place once they move it.
- Every file is named from the skin's folder, and a name that leads out of it (`../x`, `/x`)
  names nothing.

## The picture

A picture file (anything the system reads: PNG, JPEG, HEIC, WebP) or a scene in vectors, an SVG
of at most 4 MB, drawn at the window's size so it is sharp on any screen. It covers the window,
cut to fill it, centred. Where there are words the veil over it is as thick as the words need;
below the last of them it is as thin as `strength` asks. Keep what matters in the lower half and
toward the right: a terminal's words start at the top left.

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
PostScript outlines can't be drawn), and each takes effect at the app's next start, since every
word on screen was measured in the face it was laid out in. Settings says when one waits for the
next start or can't be drawn. A face you didn't make needs a licence that lets you pass it on:
put it beside the face, as `fonts/OFL.txt`.

## Sounds

`sounds.needsYou` plays when a notice says a session came to need the person, and
`sounds.finished` when one finished: never for the session on screen while the person is at the
window, and once for any number told together. Any file the system plays (M4A, WAV, AIFF, MP3);
keep each under a second and a half, and quiet at its start. The person turns them off in
Settings ▸ Appearance ▸ Sounds. Only a Mac plays them yet.

## Sharing

A skin's folder is one file to Finder, AirDrop and Mail. Press its tile in Settings ▸ Appearance
with the secondary button (Control-click) to open the share sheet. Whoever receives it
double-clicks it: Northroom copies it into their skins folder and puts it on.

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
see new glyphs and marks; new faces show at the next start. An agent can draw a scene, glyphs and
marks in vectors; a painted scene needs a picture you bring.
