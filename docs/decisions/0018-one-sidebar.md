# ADR-0018: One sidebar shows the drive

- The window has one way to see the drive: a sidebar 240 pt wide with the drive as a tree and the
  sessions list under it (ADR-0005). A folder opens in place under its row and closes again. The one
  file selected shows beside the sidebar, and a tab is named for the file or session it shows. Back
  and Forward walk what the tab showed.
- A tab shows each file where it was scrolled (2026-12-08), as a browser's tab does: after another
  tab, Back or Forward, a tab closed and opened again, and the next launch. The core keeps the
  offset with what the tab shows, and the view that draws the file opens there (pages, text and
  code, tables, slides and PDFs, and HTML pages, which also come back there when their file changes
  and reloads). `tabs.json` keeps it with each tab.
- ⌥⌘S, View ▸ Hide Sidebar, or the first button of the title bar puts the sidebar away, kept for the
  next launch. The file shown then takes the whole window. Home with nothing pinned shows only the
  start box.
- The title bar starts with a button that hides and shows the sidebar (amended 2026-12-24,
  `window::ffi::sidebar_button`, `Glyph::Sidebar`). It is there whether the sidebar shows or not, so
  the press that hid it is made again in the same place, and it is faint and does nothing where
  there is no sidebar: in Settings and before a drive is chosen. While the sidebar is put away it
  has a dot when a session its list would show needs the person, other than the one the active tab
  shows (`sessions::list::needs_elsewhere`). **Why:** the owner asked whether the folders and
  sessions should be a widget that people can customize or remove, then "should we just add the
  sidebar icon?" Hiding the sidebar was there already, in a menu and on a key, and with it hidden a
  waiting session that no tab showed was told of by the Dock and a notice and nowhere in the window.
  This reverses the button turned down below: it costs the tabs 26 points. **Rejected:** the folders
  and sessions as a widget, since widgets show on Home alone and both are needed most beside an open
  file; a button only while the sidebar is hidden, which moves Back, Forward, Home and every tab as
  it comes and goes, and leaves hiding to a menu. **Not built:** putting away the tree alone, which
  nobody has asked for by name yet; the sessions list already goes down to one row.
- The sidebar ends in a foot (2026-12-29, `window::foot`): the name of the computer whose drive the
  window shows, and the button of the app's menu. It is one row in the columns of the rows above it,
  42 pt with its line, and the tree and the sessions list share the room over it. A press on the
  name lists the computers, and with no other computer opens the app's menu, as the button does;
  both menus stand on the foot and slide up (`menus::keys::Opens::Above`). A name too long for its
  room is cut before what stands in the way of its computer, so "Out of reach" always shows.
  **Why:** the owner: "moving the workspace switcher and maybe the hamburger menu or something into
  the bottom left of the sidebar. Kind of like how some apps have like their profile and stuff
  there." He chose this one of three designs. What is about the whole app is in one place that never
  moves, and the title bar is the way around the drive and its tabs, which get 34 points from the
  menu and, with a second computer, 109 to 186 from its name. The foot goes away with the sidebar:
  the sidebar's button then has its dot, for a session that waits on a computer not shown too, and
  its tooltip names the computer shown. **What is lost:** with the sidebar away the menu is a press
  further, and nothing in sight says which computer is shown; Settings has no sidebar and so no
  foot. **Rejected:** one menu for both, where going to another computer is a row in a list of
  fourteen; a row for each computer, 30 pt more every time; both back in the title bar while the
  sidebar is away, which moves every tab as it comes and goes; and a person's picture and name,
  since Northroom has no account.
- The tabs start 12 pt after Home (2026-12-27, `title_bar::TABS_PAST_BACK`; 4 before), so the bar
  reads as its buttons and then the tabs. The first tab's icon was 21 pt from the house, near the
  15.5 between the house and Forward's arrow, and a lit tab stood right against Home. The owner had
  asked whether to put a line there and whether the sidebar's button should look different while the
  sidebar is away. **Rejected:** the line, one more mark in a row kept for the tabs, where room does
  the same; and a second drawing of the button, since the sidebar shows that itself, the tooltip
  says what a press does, and a lit button would read as Home's does, as where the person is.
- The tree keeps the folders of the file a tab shows open, so the row and the tab agree. A new
  session starts in the folder selected in the tree, else the folder the selected files share, else
  the drive's own. A paste, or files dropped from another app, land in the folder the selected files
  share, else the drive's own.
- A folder is the tree's alone: no tab shows one, and a folder's menu has no Open in New Tab.
- A new page is named on the page (2027-01-01, `page::editor::Editor::name`). New Page opens it with
  its title selected, so what is typed first is its name, and Return goes on to the first line.
  Until then the other keys do what they do in the tree's rename field: Escape drops what was typed,
  leaves the page "Untitled" and gives the keys back to the tree, Tab does nothing, and undo puts
  "Untitled" back without naming the file. Escape in the heading at any other time still keeps what
  was typed, as in every field of a page. Lines pasted into a heading are joined into one, as in a
  caption. It was named in its row of the tree, as a new folder still is, and the page stood beside
  it with "Untitled" as its heading. Three things went wrong there, each seen in a scratch copy of
  the app. After Return the keys stayed in the tree, so what was typed next went to whichever file
  begins with those letters. The heading went on saying "Untitled". And a press on that heading,
  then on the page below it, named the file "Untitled" again, without a word. A page whose file
  states no title now takes its file's name whenever that changes, in the tree or by another
  program, and a title nobody typed in names nothing. A name the drive refuses is told of in a
  notice, as in the tree, where the title only beeped. Rename still names a page in its row. The
  phone makes no pages, and reads a page's name with its file, so nothing changes there.
  **Rejected:** both fields, one after the other, which is the same name asked for twice; and the
  tree's field with the keys given to the page after it, where the name is typed away from where it
  is read.
- A folder's icon says whether it is open, and no row keeps room for a caret (2026-12-23,
  `Glyph::folder_svg`, `list::folder_sign`). Each row had begun with 16 pt for a folder's caret,
  which files, sessions and headings left empty. The owner: "I really like this UI UX, how all the
  icons and everything is aligned vertically. But the only thing that kind of bothers me is how
  things are shifted to the right." The caret was no button: a press anywhere on a folder's row
  opens it. So icons start 8 pt in and names 38, in the tree and the sessions list alike
  (`list_row_layout`, now one layout for both), and a closed folder is drawn shut and an open one
  open. Its body is filled at 20% of the row's ink, in the tree and in ⌘K, since files are drawn in
  the same lines; in a menu, where the open folder stands for Open, it stays in lines. What is lost:
  an open folder is a quieter sign than a caret, though its files step in under it as well. A folder
  whose icon has no open drawing, one the person chose or a skin's own `folder` with no
  `folderOpen`, has a caret at its row's right end, in the column of New session's arrow. Zed ships
  its tree this way (`folder_indicator`: `icon`) and offers a caret with it since some of its people
  missed one or found that "folders just blend with file icons" (zed issue 8661), which the fill is
  for. Rejected: a caret in the icon's place under the pointer, as Notion has it, where icons change
  as the pointer goes down the list and hint at a button that is not there; carets in place of
  folder icons, as VS Code has them, which gives up the icons; a caret at every folder's right end,
  far from the name and taking back the room; and files moved left under the carets, as in Zed with
  both on, which breaks the one column.
- Home is a place and not a tab (amended 2026-12-23, `Columns::at_home`, `open_home`). It was a tab
  that shows nothing, named after the drive, and from 2026-12-22 there was only ever one. The house
  at the right of Back and Forward goes to it, lit while it shows, and ⌘T does the same (Home in the
  File menu). It is never in the tab row, so every tab there shows something. A file or session
  opened from Home takes a tab of its own beside the one used last, and Home stays as it was; from
  any other tab it opens as before. Closing the last tab shows Home, and so does closing one the
  person came to from Home, opened there or gone to (2026-12-26, `Columns::close_tab`); come to from
  another tab, it closes to its neighbour, so ⌘W again and again still closes tab after tab. It
  always went to the neighbour before, so a new session begun on Home and closed showed the Settings
  left open beside it. On Home ⌘W does nothing while tabs are open, and closes the window with none.
  A tab whose file has gone leaves the row. `tabs.json` keeps whether Home showed (`home`), and an
  earlier version's Home tab becomes Home. The owner, 2026-12-23: "Im wondering if the workspace tab
  should even be a thing. E.g, I click home itcreates the tab then I click away and it goes away."
  He tried both on a mock-up first. Turned down: the tab kept and no Home, which leaves the widgets
  nowhere to live; and a Home tab pinned first in the row, which is a second way to the same place
  beside the house. The "+" after the tabs went on 2026-12-22, since it could do nothing but what
  the house does.
- A live page can open a file of the drive in a tab in front (2026-12-23, `window.__nr.open`,
  `Columns::open_from_page`). The owner: "when I click on the icons on my workspace I would like it
  to open directly to the new tab." His links widget wrote what was pressed to a database, a
  scheduled job read it and ran `open`, and since another program's file waits behind (ADR-0024)
  each press left a tab with a dot. The app opens it itself now, by the path from the page's folder
  or, after a slash, from the drive's top. Only the page the person is in may ask, a widget on Home
  or the page the active tab shows, and only on a press or a key in it, which the app counts itself
  (`Html::acted`), since a page's scripts can post what they like. It opens a file of the drive,
  never one outside it, and never one handed to another application. A plain link still moves within
  the page.
- `view.json` keeps whether hidden files show (names with a dot, and on Windows what the system
  marks hidden too, since 2026-12-27: Documents there holds a `desktop.ini` and links that nobody
  may open), whether the sidebar is put away, the width its edge was dragged to (180 to 520 points,
  the open file always keeping 480) and the share of it the sessions list was dragged to. Until that
  line is dragged the list has half of the sidebar (amended 2026-12-27; it was as tall as its rows,
  up to two fifths). The owner asked for half when there are no sessions on 2026-12-21, was given
  the message box on Home in its place, and on a new Windows PC asked again: "I thought that was
  supposed to be half/half not at the very bottom by default". It is half with sessions too, so New
  session is always in the same place: as tall as its rows, it would fall to the foot as the first
  session began. The list keeps its share whatever its rows, taller than them or shorter, as Herdr's
  sidebar keeps its split. A double click on the line or the edge puts it back. An open session's
  row is one line, as tall as the tree's rows: its mark with its activity, then its task, in the
  columns of a tree row's icon and name, and a heading over the sessions starts where their marks
  start (2026-12-18): the owner saw three columns of words and two of icons down one sidebar, and
  one grid reads as one list. Its mark is a 20 pt tile, as large as a folder's glyph, with its
  state's dot at the corner and no ring in the state's colour: the dot and the heading already say
  the state, and the ring boxed in every row and crowded its bar. Nothing shows beside a row on
  hover. `tabs.json` keeps each tab's file or session. Files kept by a version with folder views
  still load: what they say of a view, a sort or list columns is not read.
- A tab's name that does not fit fades out over its end, as a browser's does. One that starts as
  another open tab's does, so far that the fade would show only that start, is cut in the middle
  instead, as Finder cuts a long name, keeping the word it first differs in: "root…059" (2026-12-19,
  `title_bar::own_parts`, `Short::Cut`, `kit::text::cut_keeping`). With 63 tabs of "root file 000"
  to "root file 059" every tab read "root" (`Northroom/Plans/2026-12-17-many-items.html`). A word is
  a run of letters or of digits, so "IMG_0042" keeps "0042"; a name the same as another's, or
  differing within its first word, fades as before. At a tab's least width, 64 pt, a name has 28 pt,
  which holds "…59" but not "root…059". Rejected: cutting every long name in the middle, which hides
  where a name differs when that is near its start and gives up the browser's fade; and a list of
  all tabs, turned down on the same plan.
- The tree lists names as Finder does (2026-12-19, `workspace::compare_names`): by the Unicode
  Collation Algorithm with no language's changes to it, through ICU4X's collator, with a run of
  digits read as its number ("file 2" before "file 10"), and case and accents counted only between
  names otherwise the same. Of those, the one with fewer zeros before its number comes first, as in
  Finder ("1", "01"). The sessions list orders its folders and names the same way. Checked against
  Finder's own compare (`localizedStandardCompare`, en_US): the same order for 5,827 names, the
  stress run's drive and a list of hard cases; of 20,000 made-up names in mixed scripts, 58 fell
  elsewhere, each with a `ß` or a digit against an accented letter. Windows and Linux get this order
  too, not Explorer's or Nautilus's, so a folder reads the same on every system and on a paired
  phone. A language the app comes to speak would give the collator its own changes. Before, names
  sorted by UTF-16 code unit: "file 10" before "file 2", every lowercase name after every
  capitalised one, and "Ünïcödé" after "x" (`Northroom/Plans/2026-12-17-many-items.html`). Rejected:
  each system's own compare (CFString on the Mac, `CompareStringEx` on Windows), three orders that a
  phone and the website could not match and tests that differ by system; and digits compared by
  hand, which gets accents and other scripts wrong.
- **Why:** three views were three ways to learn, and three code paths for selection, keys, drags,
  menus and layout, each with its own faults. What Northroom is for is that every kind of file draws
  itself (ADR-0015) beside the agents working on it; how the folder is laid out is not it. A tree is
  the layout people know from every editor and from Finder's list.
- **Removed:** the board (cards, zoom, folder art, skimming), the list (header, sort, columns,
  widths, the file index's columns) and columns (Miller columns, each with its own sessions list),
  with the menu entries, keys, check steps and probe fields that served them. ⌘↑ does nothing in the
  tree.
- **Still to follow:** the website's demo (`Northroom/web/src/demo`) and the phone's file browser
  (ADR-0016) show the old views. The demo's copy of the tree's order still sorts by UTF-16 code
  unit; `Intl.Collator` with `numeric` and case aside is this order.
- **Rejected:**
  - Keeping the views behind a setting: the code paths stay, and nobody is served by a choice they
    must first understand.
  - A sidebar button in the title bar: one more control in a row kept for the tabs; the menu and ⌥⌘S
    are enough. (Reversed 2026-12-24, above.)
  - A tab that shows a folder: it would need a folder view again.
