# Widgets

Keep small pages on the empty tab, the one with no file or session open. A widget can be a timer,
a list of tasks, a chart or any other local HTML page that works in Northroom.

## Pin a page

1. Copy [Focus.html](widgets/Focus.html) into your drive, or choose an existing `.html` or `.htm` file.
2. Right-click the file in the sidebar or its tab and choose **Pin as Widget**.
   With the file open, you can also choose **View → Pin as Widget**.
3. Go to an empty tab. The page is there and you can use its controls directly.

A file or session you open takes the whole tab, and the widgets go out of sight. They keep
running, and are as you left them when you are back on an empty tab.

A drive has one stack of up to four widgets. Northroom remembers the layout when
you reopen your drive. Removing a widget leaves its file and any open tabs alone.

## Ask for one

Ask the agent in a conversation, such as "Make me a timer widget". It knows how a widget is made,
looks at its own work in your theme, and pins it for you. Ask it to change one, move the stack to
the other side, make one taller or take one out, and it does. Taking one out keeps its file. An
agent you run in a plain terminal does not know about widgets; send it this page.

## Arrange widgets

Right-click a widget to open its file in a tab, move it, or remove it. Hold Option
(Alt on a PC) when you right-click to use the page’s own menu.

| To do this             | Use this control                                                                                                            |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Change the order       | Choose **Move Up** or **Move Down**, or hold Option and drag over another widget.                                           |
| Move the stack         | Choose **Move Widgets Left** or **Move Widgets Right**, or hold Option and drag to the opposite edge.                       |
| Resize                 | Drag the edge beside the empty tab or the line between widgets. Double-click to restore the default width or equal heights. |
| Hide or show the stack | Choose **View → Hide Widgets** or **View → Show Widgets**. On a Mac, press **⌥⌘B**.                                         |

## Make a page work in a small space

Start with a normal HTML file. A widget uses the same local page host, folder access
and database changes as its tab. Its network access stays closed. A website in a web
tab cannot be pinned.

The default stack is 320 points wide. Let the page reflow down to 223 points across
and 131 points high. Northroom adds no header or filename. If your widget needs a
title, put it in the HTML. A heading, image or control can be the first thing on the page.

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
Resizing, reordering or hiding the stack keeps the running page. Changing the HTML
file or restarting Northroom can load a fresh page. Keep anything
that needs to survive a reload in the page's own data.
