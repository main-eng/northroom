# Widgets

Keep small pages on Home, the tab with no file or session open. They stand on a grid, as on a
phone's home screen. A widget can be a timer,
a list of tasks, a chart or any other local HTML page that works in Northroom.

## Pin a page

1. Copy [Focus.html](widgets/Focus.html) into your drive, or choose an existing `.html` or `.htm` file.
2. Right-click the file in the sidebar or its tab and choose **Pin as Widget**.
   With the file open, you can also choose **View → Pin as Widget**.
3. Go to Home, with the house beside Back and Forward. The page is there and you can use its controls directly.

A file or session you open takes the whole tab, and the widgets go out of sight. They keep
running, and are as you left them when you are back on Home.

A drive has up to eight widgets. Northroom remembers them when you reopen your drive. Removing a
widget leaves its file and any open tabs alone.

## Ask for one

Ask the agent in a conversation, such as "Make me a timer widget". It knows how a widget is made,
looks at its own work in your theme, and pins it for you. Ask it to change one, move it,
make it larger or smaller, or take it out, and it does. Taking one out keeps its file. An
agent you run in a plain terminal does not know about widgets; send it this page.

## Arrange widgets

Hold a widget down for a moment, as on a phone's home screen. You can also choose
**View → Edit Widgets**. The widgets shake while you can move them.

| To do this        | Do this                                                                             |
| ----------------- | ----------------------------------------------------------------------------------- |
| Move one          | Drag it. The others make way as you go.                                             |
| Change its size   | Drag its bottom right corner. It becomes small, medium or large.                    |
| Take one off      | Press the **−** at its top left. Its file stays.                                    |
| Finish            | Press the **✓** at the top right, press Escape, or click beside them.               |
| Hide or show them | Choose **View → Hide Widgets** or **View → Show Widgets**. On a Mac, press **⌥⌘B**. |

Right-click a widget to open its file in a tab, or to choose its size and place from a menu. Hold
Option (Alt on a PC) when you right-click to use the page’s own menu. Hold Option and drag to move
one straight away.

Widgets fill each row in order, and a small one fills a gap a larger one left. All of them are
always in sight: in a small window, or beside many others, they get smaller together.

## Make a page work in a small space

Start with a normal HTML file. A widget uses the same local page host, folder access
and database changes as its tab. Its network access stays closed. A website in a web
tab cannot be pinned.

| Size   | Points    | Good for                       |
| ------ | --------- | ------------------------------ |
| Small  | 170 × 170 | One number, a clock, a button  |
| Medium | 356 × 170 | A short row or list; a new pin |
| Large  | 356 × 356 | A long list, a month, a chart  |

Let the page use what room it has, down to about two thirds of its size. Northroom adds no header
or filename. If your widget needs a title, put it in the HTML. Corners are rounded, so keep a
little room around the edge.

Only a pinned view gets `data-nr-widget` on its root element. To follow the active
[skin](skins.md), use the colour names with a `--nr-` prefix. The colours update
without reloading the page. Existing pages can keep their own colours.

Under a skin with a picture on a Mac, a widget is a pane of glass over it. `--nr-background` and
`--nr-panel` are clear there, so a widget that paints its ground with them shows the glass, and
one with a colour of its own stays solid.

```css
:root[data-nr-widget] {
  background: var(--nr-panel);
  color: var(--nr-foreground);
}

:root[data-nr-widget] .details {
  display: none;
}
```

A widget and its tab are independent views. Each keeps its own scroll and input.
Resizing, moving or hiding a widget keeps the running page. Changing the HTML
file or restarting Northroom can load a fresh page. Keep anything
that needs to survive a reload in the page's own data.
