# Widgets

Keep a small page beside your work as you move between tabs. A widget can be a timer,
a list of tasks, a chart or any other local HTML page that works in Northroom.

## Pin a page

1. Copy [Focus.html](widgets/Focus.html) into your drive, or choose an existing `.html` or `.htm` file.
2. Right-click the file in the sidebar or its tab and choose **Pin as Widget**.
   With the file open, you can also choose **View → Pin as Widget**.
3. Switch tabs. The page stays in sight and you can use its controls directly.

Each space has its own stack of up to four widgets. Northroom remembers the layout when
you reopen your drive. Removing a widget leaves its file and any open tabs alone.

| To do this                 | Use this control                                                                                                            |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Change the order           | Drag a header over another widget. The line shows where it will land.                                                       |
| Move the stack             | Drag a header across the open file to the opposite edge. Release over the highlight.                                        |
| Resize                     | Drag the edge beside the open file or the line between widgets. Double-click to restore the default width or equal heights. |
| Hide or show the stack     | Choose **View → Hide Widgets** or **View → Show Widgets**. On a Mac, press **⌥⌘B**.                                         |
| Open the file in a new tab | Click the arrow in the header.                                                                                              |
| Remove a widget            | Click **×** in the header or choose **Remove Widget** on the file or its tab.                                               |

## Make a page work in a small space

Start with a normal HTML file. A widget uses the same local page host, folder access
and database changes as its tab. Its network access stays closed. A website in a web
tab cannot be pinned.

The default stack is 320 points wide. Let the page reflow down to 223 points across
and 100 points high. Put the most important information and controls first. The header
already says the file's name.

Only a pinned view gets `data-nr-widget` on its root element. To follow the active
[skin](skins.md), use the colour names with a `--nr-` prefix. The colours update
without reloading the page. Existing pages can keep their own colours.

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
Resizing, reordering or hiding the stack keeps the running page. Switching spaces,
changing the HTML file or restarting Northroom can load a fresh page. Keep anything
that needs to survive a reload in the page's own data.
