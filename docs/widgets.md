# Widgets

Keep small pages on Home, which shows while no file or session does. You put them where you like, at
any size, and they can fill it. A widget can be a timer, a list of tasks, a chart or any other local
HTML page that works in Northroom.

## Pin a page

1. Copy [Focus.html](widgets/Focus.html) into your drive, or choose an existing `.html` or `.htm`
   file.
2. Right-click the file in the sidebar or its tab and choose **Pin as Widget**. With the file open,
   you can also choose **View → Pin as Widget**.
3. Go to Home, with the house beside Back and Forward. The page is there and you can use its
   controls directly.

A file or session you open has a tab of its own, and the widgets go out of sight. They keep running,
and are as you left them when you are back on Home.

A page of Home has up to eight widgets, and there are up to five pages. Northroom remembers them
when you reopen your drive. Removing a widget leaves its file and any open tabs alone.

## Ask for one

Ask the agent in a conversation, such as "Make me a timer widget". It knows how a widget is made,
looks at its own work in your theme, and pins it for you. Ask it to change one, move it, make it
larger or smaller, or take it out, and it does. Taking one out keeps its file. An agent you run in a
plain terminal does not know about widgets; send it this page.

## Pages

Home can have more than one page, as a phone's home screen does. With two or more there is a dot for
each under the message box, and the full one is the page you see.

- **Go to another page**: press its dot, or swipe left or right with two fingers on the trackpad.
  With a mouse, press an empty place, such as beside the message box, and drag it left or right.
- **With the keyboard**: press **←** or **→**. While you write in the message box or use a widget,
  the arrows stay there. Click an empty place to have them turn pages again.
- **Make a page**: hold a widget to edit, then drag it to Home's right edge and wait a moment. An
  empty page follows the last one while you edit. A new pin that has no room also starts one.
- **Take a page away**: move or remove its last widget. Northroom opens on the first page.

## Arrange widgets

Hold a widget down for a moment, as on a phone's home screen. You can also choose **View → Edit
Widgets**. The widgets shake while you can move them.

| To do this        | Do this                                                                                       |
| ----------------- | --------------------------------------------------------------------------------------------- |
| Move one          | Drag it. The others make way as you go.                                                       |
| Move it to a page | Hold it at Home's left or right edge until that page comes. **←** and **→** turn pages too.   |
| Change its size   | Drag its bottom right corner, to any shape. The others give it room.                          |
| Space them        | Press **−** or **+** at the bottom, from 0 to 48 points between them, less in a small window. |
| Take one off      | Press the **−** at its top left. Its file stays.                                              |
| Finish            | Press the **✓** at the bottom, press Escape, or click beside them.                            |
| Undo a change     | On Home, press **⌘Z** (Ctrl+Z on a PC). One you took off comes back where it was.             |
| Hide or show them | Choose **View → Hide Widgets** or **View → Show Widgets**. On a Mac, press **⌥⌘B**.           |

Right-click a widget to open its file in a tab, to edit the widgets or to take it off. Hold Option
(Alt on a PC) when you right-click to use the page’s own menu. Hold Option and drag to move one
straight away.

Undo works for a widget you took off, moved, sized or pinned and for the space between them, and
**⇧⌘Z** makes the change again. It goes back to when you opened Northroom. The message box undoes
its own typing first, and with the sidebar's files selected ⌘Z undoes what you did to files.

Home is a fine grid, 48 cells across and 32 down, and a widget takes any of them. That is fine
enough for any shape, and two side by side still line up. The grid is the same in every window, so
your layout keeps its shape: in a small window everything gets smaller together, and all of a page
stays in sight. Widgets never overlap. One you drop on another changes places with it, or takes some
of its room, and empty places stay empty.

## Change what is behind a widget

Right-click a widget and choose **Background**:

| Choice         | What is behind the widget                                              |
| -------------- | ---------------------------------------------------------------------- |
| From the Theme | What the theme and the page say: glass over a living picture, at first |
| Glass          | The theme's glass, over any background the page has                    |
| Solid          | The theme's panel colour                                               |
| None           | Nothing. The widget's words stand on Home itself.                      |

For anything else, ask the agent in a conversation: "Put a blue gradient behind my clock", or "Use
beach.jpg as the background of my to-do list". It can use any
[CSS background](https://developer.mozilla.org/en-US/docs/Web/CSS/background): a colour, a gradient,
or a picture in the widget's folder. Each widget has its own, and the page's file is not changed. A
page that paints a box of its own inside keeps the box; ask the agent to change the page.

## Open files and websites from a widget

A widget can hold links to your files. `window.__nr.open(path)` opens a file of your drive in a tab,
in front. The path is from the widget's folder, or from the top of your drive when it starts with
`/`. Call it from a press or a key; a page can't open tabs by itself.

```js
button.onclick = () => window.__nr.open("/Plans/Board.html");
```

A widget on Home can open a website too: `window.__nr.open("https://example.com/")`. On a computer
it opens in your browser, and on your phone in that site's app or in the browser. The address must
start with `https`, and it opens nothing from a page in a tab. It can carry anything the page read,
so pin only pages you trust.

Both open where you press: on your phone when you press there, not on your computer.

## On your phone

Northroom on a [paired phone](phone-link.md) opens on **Home**: the same widgets, running live, one
under another. The short ones come first. You pin them and take them off on your computer, and the
phone follows at once. It needs your computer on, with Northroom 1.16.0 or later open.

To move a widget, hold it for a moment. All of them draw back until they fit the screen. Drag it to
its place and let go. This changes the phone only: your computer's Home stays as you arranged it
there.

Each page of Home after the first is a tab of its own at the foot of the phone. Put your trading
widgets on the second page and the phone has a tab for trading. To change the tabs, press
**Settings** at the end of the phone's Home:

- Press a tab to give it another name or icon. Hold it and drag to move it.
- Press the red minus to take a tab out. The widgets of a page without a tab stand on Home.
- Press **Choose a File…** to give any file a tab, such as a page your agent keeps up to date.

There can be five tabs. Home and Inbox always stay: Inbox is where you talk to your agents. When
Files has no tab, open it at the end of Home.

Or ask your agent: "Put my to-do list in a tab on my phone", or "Leave my finances off the phone's
Home." The tabs are in one file at the top of your drive, `.phone-tabs.json`, and the phone follows
it as it changes. Settings writes the same file, and so does moving a widget. It is hidden, since
its name begins with a dot: **Show or Hide Hidden Files** in the menu shows it. Until you change
something there is no such file.

```json
{
  "tabs": [
    {
      "show": "home",
      "order": ["Tasks/Next up.html", "Links.html"],
      "without": ["Finances/Finances.html"]
    },
    { "show": ["Trading/Brief.html", "Trading/Today.html"], "name": "Trading", "icon": "bolt" },
    { "show": "Tasks/To do.html", "name": "To do", "icon": "checklist" },
    { "show": "inbox" },
    { "show": "files", "hidden": true }
  ]
}
```

`show` is `home`, `inbox`, `files`, the path of a file, or the widgets of a page of Home. `icon` is
the name of one of Apple's [SF Symbols](https://developer.apple.com/sf-symbols/). `order` is the
widgets of `home` or of a page from the top down; those it leaves out come after, the short ones
first. `without` is the widgets the phone leaves out there; they stay on your computer's Home, and a
page of links can still open them. A tab with `hidden` is kept but not shown, unless it is `home` or
`inbox`. When you delete the file, the tabs follow Home again.

- A widget is as wide as the phone and about as tall as on your computer. When its page holds more,
  it grows to show all of it, and your finger moves Home alone. Past 5,000 points, about seven
  screens, it scrolls inside. A page that is always a little taller than the room it gets, as
  `height: 100vh` with a margin is, scrolls inside too: leave the margin out.
- The page gets `data-nr-widget` and the `--nr-` colours there too, and stands on the theme's glass
  or on the background you chose for it. With a computer on 1.16.0 there are no `--nr-` colours, so
  give each one a fallback: `var(--nr-foreground, light-dark(#202722, #f0f4f1))`.
- To tell a phone from a computer, ask `matchMedia("(hover: none)").matches`.

## Put a widget back as it was

Northroom keeps the last versions of each widget's page as it shows them on Home. When you don't
like what a change made of one, ask your agent: "Put my habits widget back as it was", or "as it was
this morning". How it is now is kept too, so you can change your mind.

Only the page goes back. What you wrote in the widget stays as it is. Up to 20 versions of each are
kept on your computer, fewer the longer ago, and none of a page larger than 1 MB.

## When a widget breaks

A widget whose script fails says **Something went wrong** at its foot. Rest the pointer on that to
read what the page said.

- **Fix** starts a session that asks your agent to put it right. It is told which page it is, what
  went wrong and what you had pressed. Nothing is sent until you press it.
- **Go Back** puts the widget back as it was before it last changed. It is there when Northroom has
  an earlier version.
- **×** puts it away. The same error is not shown again until you reopen Northroom.

An HTML file open in a tab says so too, but only when the error follows something you pressed or
typed in it.

If you write a widget yourself, hand on what you catch with `reportError(error)`, and it is shown
the same way. Do that when a button asks another program for something and no answer comes:
otherwise the press ends in nothing and nobody is told.

## Say how old its figures are

When a job or another program writes the file a widget reads, old figures look like new ones once it
stops. Your agent has a widget say when they are from, and that they are late. In a page you write
yourself, the file tells you when it was written:

```js
const said = await fetch("sales.csv");
const written = new Date(said.headers.get("last-modified"));
```

## Make a page work in a small space

Start with a normal HTML file. A widget uses the same local page host, folder access and database
changes as its tab. Its network access stays closed. A website in a web tab cannot be pinned.

A widget can have any size, so let the page use what room it has, wide or tall. A new pin takes a
third of Home by a half, about 325 × 317 points in the first window. Try it at three sizes:

| Points    | As                             |
| --------- | ------------------------------ |
| 180 × 140 | A small one beside many others |
| 340 × 300 | A new pin                      |
| 700 × 300 | One across most of Home        |

Northroom adds no header or filename. If your widget needs a title, put it in the HTML. Corners are
rounded, so keep a little room around the edge.

Only a pinned view gets `data-nr-widget` on its root element. To follow the active [skin](skins.md),
use the colour names with a `--nr-` prefix. The colours update without reloading the page. Existing
pages can keep their own colours.

Under a skin with a picture, a widget is a pane of glass over it. `--nr-background` and `--nr-panel`
are clear there, so a widget that paints its ground with them shows the glass, and one with a colour
of its own stays solid.

```css
:root[data-nr-widget] {
  background: var(--nr-panel);
  color: var(--nr-foreground);
}

:root[data-nr-widget] .details {
  display: none;
}
```

A widget and its tab are independent views. Each keeps its own scroll and input. Resizing, moving or
hiding a widget keeps the running page. Changing the HTML file or restarting Northroom can load a
fresh page. Keep anything that needs to survive a reload in the page's own data.
