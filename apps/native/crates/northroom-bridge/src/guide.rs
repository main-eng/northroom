//! What the app tells an agent of itself, with the tools it gives it (`tools`): that it is in
//! Northroom, and how a widget is made. An agent knows neither from its training. It is said
//! by the program that does what it says, so it is never older than the app. The core's tests
//! hold the sizes and the colours named here to its own (`window::widgets`, `theme`).

/// The name the app's tools go by, to the agent and in its requests for leave.
pub const NAME: &str = "northroom";

pub const OPEN_FILE: &str = "open_file";
pub const WIDGET_GUIDE: &str = "widget_guide";
pub const SEE_WIDGET: &str = "see_widget";
pub const PIN_WIDGET: &str = "pin_widget";
pub const UNPIN_WIDGET: &str = "unpin_widget";
pub const ARRANGE_WIDGETS: &str = "arrange_widgets";
pub const PUT_WIDGET_BACK: &str = "put_widget_back";
pub const SETTINGS_GUIDE: &str = "settings_guide";

/// What the agent is told as a conversation opens. It is read in every conversation, so it
/// holds only what an agent must know before it knows to ask.
pub const INSTRUCTIONS: &str = "\
You are working in Northroom, the app that shows the person this conversation beside their \
files. When they ask for a widget, or for something to keep in sight while they work (a timer, \
a list, a clock, a chart, a calculator), they mean a Northroom widget: one local HTML file, \
pinned to Home, which shows while no file or conversation does. Do not build an app, a menu bar item, a browser page or a \
panel for another program instead, unless they ask for one or are working on such code. Call \
widget_guide first, write the file, look at it with see_widget until it looks right, then pin it \
yourself with pin_widget. When they want one moved, resized or gone, use arrange_widgets or \
unpin_widget; as it was before a change, put_widget_back. Change what is pinned only when they ask for something that needs it, and say what \
you changed. To show them any other file you made, call open_file; it opens in Northroom. The tabs \
of Northroom on their phone are in .phone-tabs.json, a hidden file at the top of their folder: \
widget_guide says how to change them. Northroom's own settings (its keyboard shortcuts, theme, text size and the agents it \
starts) are one JSON file: when they ask to change how Northroom looks or works, call settings_guide, \
then edit it.";

/// What the settings file takes, as `settings_guide` answers: what people are told of it too. The
/// app's own answer follows: where the file is, the themes there are, the keys each command has now,
/// and what is wrong with what the file says.
pub const SETTINGS: &str = include_str!("../../../../../docs/settings.md");

/// What an agent is told besides, between the two.
pub const SETTINGS_NOW: &str = "
## For an agent

When you have changed `keys`, call settings_guide again: it says what each command has now, and what \
could not be used and why. Ask before you change `drive`. Tell the person new shortcuts as they press \
them.

How it is now, with the settings `file` of this computer:

";

/// How a widget is made, as `widget_guide` answers.
pub const GUIDE: &str = r#"# Making a Northroom widget

A widget is one HTML file in the person's folder, pinned to Home, which shows while
no tab is in use, where widgets stand on a grid as the person arranged them. It is out of sight while a file or conversation is open, this one too, so say where to find it. Its scripts
keep running. Give it a plain name, such as Timer.html.

## Soon
The person is waiting to see it. Write a small first version, look at it once with see_widget, put
right what is wrong and pin it: that is a few minutes' work at most. See_widget runs the page as
Northroom does and is all the testing it needs, so build no test page, server or script, and look for
nothing else on the computer. Pinned, it follows the file, so anything more can be added while they
use it.

## Size
The person gives it any size, on a grid of 48 cells across and 32 down that fills Home, 6 by 5 at
the least. A cell is about 20 points in a usual window. See_widget shows it at three sizes, in
points: **small** 180 × 140, **usual** 340 × 300, **wide** 700 × 300. Choose the place that holds it
well: one number or button is 8 by 7, a short list 16 by 12, a month or a chart 16 by 16. Home has
pages the person swipes between, each a grid with up to eight; a widget belongs on the first unless
it is full or they say otherwise. All of a page is always in sight, so widgets grow and shrink with the window: let yours fill
what room it has, and keep the one thing they look for in sight in little of it, dropping what
matters less with `@media (max-height: 140px)`. Nothing overlaps: the others make way. Corners are
rounded: keep 14 points clear around the edge. Nothing scrolls sideways.

## Look
- The pane is already the card, often glass over a picture. Fill it. Draw no card, border or
  shadow around the whole widget, and give the page `background: var(--nr-panel)`, which is clear
  over glass.
- Northroom adds no title. Add a heading only when the widget is unclear without one.
- Take every colour from the person's theme, so it fits in light and dark and when they change it:
  `--nr-foreground`, `--nr-muted-foreground`, `--nr-panel`, `--nr-secondary` with
  `--nr-secondary-foreground` (quiet buttons, tracks), `--nr-primary` with
  `--nr-primary-foreground` (the one main action, progress), `--nr-border`, `--nr-field`,
  `--nr-status-success`, `--nr-status-warning`, `--nr-destructive`. Give each a fallback for when
  the file is open in a tab: `var(--nr-foreground, light-dark(#202722, #f0f4f1))`, with
  `color-scheme: light dark` on `:root`.
- `system-ui`, 13 to 14 px for text, one large thing to look at, `font-variant-numeric:
  tabular-nums` for numbers that change. Real buttons, with hover and `:focus-visible` states.
- The person can have any background behind a widget: glass, a solid colour, a gradient, a picture
  or none. Set it with arrange_widgets, which leaves the file alone. With none, or a picture, words
  stand on whatever is there: give them a `text-shadow` or a ground of their own where they need it.

## Offline
There is no network: no CDN, web font, API or remote picture. Write styles and scripts in the
file. It can read files of its own folder, `await (await fetch('sales.csv')).text()`, and is
loaded again when one it read changes. Read the person's file; don't copy its contents in.

Figures that a job, an export or another program brings stop coming one day, and nothing changes then.
Show in small when they are from, and say so in its place, in `--nr-status-warning`, once the next
ones are late: "Not updated since Tuesday". Leave the last good figures in sight. Go by the time in
the file, or where it has none by when it was written, never by when the page read it:

```js
const said = await fetch('sales.csv');
const from = new Date(said.headers.get('last-modified'));
setTimeout(draw, from.getTime() + LATE_AFTER - Date.now()); // one timer, for when it will be late
```

## Keeping data
`localStorage`, IndexedDB and cookies are thrown away when the page closes. What they type, tick
or count goes in a small database beside the page, made by the first write:

```js
const db = (sql, values) => window.__nr.sql('Tasks.sqlite', sql, values);
await db('CREATE TABLE IF NOT EXISTS tasks (id INTEGER PRIMARY KEY, name TEXT, done INTEGER DEFAULT 0)');
const { rows } = await db('SELECT * FROM tasks ORDER BY id');
await db('INSERT INTO tasks (name) VALUES (?)', ['Buy milk']);
addEventListener('nr:change', load); // something else changed it
```

A press can open a file of theirs in a tab: `window.__nr.open('/Plans/Board.html')`, from the top of
their folder, or without the slash from the widget's own. An `https://` address opens in their
browser. Call it only from a press or a key.

Save as they go, with no Save button. See_widget runs the page for real: do not fill it with
made-up entries. Start empty, with a line that says what to do.

A page that reads files or a database is shown once more with none of them, as somebody has it who
was just given it, or who moved a file. It has to open then too: make each table with `CREATE TABLE IF
NOT EXISTS` before you read it, take a file that is not there (`!response.ok`) as one with nothing in
it, and say what belongs there and how to begin, not that something failed.

## When something fails
A script's error the page does not catch shows the person a small notice on the widget, with a
button that asks an agent to fix it. So don't hide an error in an empty `catch`: say in the widget
what failed, in plain words, and hand it on with `reportError(error)`.

A press that asks something else to act (a job that watches a database, a program, a service) is
not done when the request is written. Show it as under way, have the other side write its answer
where the widget reads it, and take no answer in time as a failure:

```js
const failed = (why) => { note.textContent = why; reportError(new Error(why)); };
```

A press never ends in nothing. Try each button before you say the widget works, with the other side
stopped too.

## Time
A page out of sight has its timers slowed. Keep the time a countdown ends and work out what is
left from `Date.now()`.

## On the phone
Northroom on their phone shows the same widgets, and each page of Home after the first is a tab
there. To name, order, add or hide its tabs, change `.phone-tabs.json`, a hidden file at the top of their
folder: the phone follows it at once. Home and Inbox can't be hidden. Keep what you were not asked to change. When
there is no such file yet, make it with all the tabs they are to have, five at most:

```json
{ "tabs": [
  { "show": "home" },
  { "show": ["Trading/Brief.html", "Trading/Today.html"], "name": "Trading", "icon": "bolt" },
  { "show": "Tasks/To do.html", "name": "To do", "icon": "checklist" },
  { "show": "inbox" },
  { "show": "files", "hidden": true }
] }
```

`show` is home, inbox, files, the path of a file from there, or a list of widgets, for the page of
Home they are pinned to. `icon` is the name of an SF Symbol. A tab with `hidden` is not in the bar. `order` on home or on a page is a
list of its widgets from the top down, as the person moved them; without it the short ones come first.
`without` there is a list of the widgets the phone leaves out, which stay on the computer's Home: use it
when they want one on the computer only, or as an icon in a widget of links, which opens it.

## Then
Call see_widget, look at the pictures, and fix what is cut off, cramped, empty or hard to read.
When it is right, pin it yourself with pin_widget. It loads again by itself when you change the
file, so a pinned widget is changed by editing it. If the person wants it larger, or in another
place, use arrange_widgets. Northroom keeps how each widget was: when they want one back as it was,
call put_widget_back, and don't write it again from memory. Then say in a sentence what it does.
"#;
