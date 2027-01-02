# ADR-0029: Pin a live page to the empty tab

- Home has pages, up to five of eight widgets (2026-12-23, `Cells::page`, `Columns::turn_widgets`,
  `screens::widgets`). The owner: "I wonder if we should have multiple pages like a iphone. Like be
  able to swipe left and right", with "small little dots under the chat input to show the different
  pages". One page was full with five widgets, and each new one took room from another. A page is
  part of a widget's place, so what makes way is as it was, on each page alone. A swipe across turns
  one page and its momentum none; one that begins up or down is the widget's. The dots are in the
  middle of what is left under the message box, with two pages or more, and a press on one goes to
  it, for a mouse that can't swipe. While the widgets are edited an empty page follows the last, and
  one held at Home's side for 0.6 s goes to the page there. An empty page closes up. The app opens
  on the first page: which one was in sight is not kept. A new pin with no free place starts a page
  instead of halving another widget.
- Home itself is pulled across with the pointer, and ← and → turn its pages (2026-12-24, `Pull`,
  `Workspace::turns_home`). The owner: "if I click in an empty space, I should be able to like click
  and drag it to a new section. Or maybe if I use like the keyboard arrows". A mouse can't swipe,
  and a dot is small. A pull is a swipe held by the button: the pages go with it, the way it first
  goes is its way to the end, and a page comes once it went far or quickly enough. It begins
  anywhere in the tab that is not a widget or the message box, since widgets can fill all of Home
  and leave only the gaps between them. A drag that begins on a widget is the widget's: a page may
  select, slide or draw with it. While the widgets are edited a press on Home ends that when it is
  let go where it was, and no longer as it goes down, so Home can be pulled then too. The arrows are
  Home's when nobody else has the keys: not a widget the person works in, which may need them, and
  not the message box while it holds words. A press on Home itself takes the keys from a widget.
  **Rejected:** ← and → taken from a widget that does nothing with them, because a page that listens
  without saying so (a game) would lose its place.
- ⌘Z on Home takes back the newest change to the widgets, and ⇧⌘Z makes it again (2026-12-23,
  `Columns::undo_widgets`): one taken off, pinned, moved, sized or put on another background, and
  the space between them, whoever made it. The owner took his links off by accident: "I also think
  maybe ctrl z or something should be able to undo it". A widget's place and size were lost with it,
  and pinning the file again puts it in any free place. The window has the key, so it works while
  the widgets are edited, at rest, and from the message box once that has no typing of its own to
  take back; the Edit menu's Undo is lit by the same rule. A press on a widget takes the keys from
  the tree, whose ⌘Z is for files: the two histories stay apart, so nothing on Home ever moves a
  file. It turns to the page the change was on, does nothing while the widgets are out of sight, and
  is forgotten when the app closes, as the files' is. **Rejected:** asking before one is taken off,
  as an iPhone does, which is a question each time for what one key puts right.
- Each widget has the background the person gives it (2026-12-23, `window::widgets::Background`,
  `skin_script`). The owner: "they should be able to have glass, they should be able to have a solid
  background, they should be able to have No background, they can do really whatever they want". It
  was the theme's glass or panel for all. It is one string kept with the pin: `theme` (at first),
  `glass`, `solid`, `none`, or any CSS background. A widget's menu has the four with names; an agent
  sets any of them (`arrange_widgets`). It is the pin's and not the file's, so the same page in a
  tab keeps its own. The app lays it with a sheet of its own over the root's background and clears
  the body's; a box the page draws inside is the page's. **Rejected:** a switch for glass alone,
  which the owner turned down, and a setting for each of colour, gradient and picture, which CSS
  already has words for. **Not done:** where the theme's picture is behind a veil and not a scene (a
  GIF), None is the window's plain ground, since a hosted page can't be seen through there.
- A widget that slides out of Home is cut at its edge (`HostedView::stand_cut`), its page keeping
  its size: under a skin's glass the sidebar is clear, and a page would show through it.
- Each widget has a place and a shape the person gives it (amended again 2026-12-22,
  `window::widgets::Grid`). They filled rows in order, in Apple's three sizes, in Home's middle. The
  owner: "there should be more customizable in the size of the widgets. I feel like it should take
  the full available width. I also think there should be like a 100x100 grid or more. Maybe the user
  should be able to customize how much padding is between the grids", with a short list and a square
  calendar at the right and a larger one at the left, and "decide what you think is best". So Home
  over the message box is one grid of 48 cells by 32, and a widget has any of them from 6 by 5 up.
  Not 100 by 100: a cell would be 10 points by 6, and two widgets a cell apart would look like a
  mistake. At some 21 points a side they line up when put side by side, and halves, thirds, quarters
  and sixths come out whole across. The grid has as many cells in every window, so an arrangement
  keeps its shape and is always in sight, where a window that changes size had been the reason
  against it.
- Nothing overlaps (`window::widgets::make_way`). One that is moved onto another changes places with
  it where both fit; where the other's size has no room it gives up cells or takes the place that
  was left, whichever is larger. One that grows pushes the next on or takes cells from it, whichever
  moves it less. Every step is worked out from how they were when the hand took hold, so what is
  passed over on the way goes back, and where there is no room for all of them the last arrangement
  that had room stays. An outline shows where the one in the hand will land. Empty places stay
  empty.
- The space between them is one number for all, 0 to 48 points by fours, 8 at first: what is between
  the window's own panes in a theme that says nothing of it (amended 2026-12-22; it was 16, and the
  owner: "reduce the padding for the widgets so it matches the sidebar and everything else"). It is
  round all of them too, to the sidebar, the title bar, the window's edge and the message box
  (amended 2027-01-01, `Grid::laid`, kit `scene::free_in`). The edge had what the theme has between
  its panes, so with that at 0 the widgets stood apart from each other and touched everything else.
  The owner: "there is padding inbetween the widgets but for some reason not on the outside. It
  should be the same thing". In a small window the most is less, so the least widget can still be
  picked up. Its buttons are on a bar where the message box is, only while the widgets are edited,
  with the tick that ends it: at Home's top right the tick would now cover a widget. What was being
  written in the box is there again after. The sizes and Move Earlier and Move Later are gone from
  the widget's menu. Pins kept in the old sizes share Home evenly, once.
- While the message box has more than one line the grid is that much shorter, and all of it stays in
  sight. The box stood over the widgets at first, and on a skin its glass is under them, so its
  words ran through theirs.
- What is said below of sizes, order, rows and the tick's place is how it was before.
- Widgets stand on a grid in the middle of Home, over the message box (amended 2026-12-22). They
  were one stack down a side of the tab, made to stay beside an open file, and that reason went when
  they became Home's alone. Tanner: "I thought the widgets were supposed to be similar to like apple
  widgets on the home screen? Right now they are all just on the right hand side". Each is small
  (one square cell), medium (two across, what a new pin is) or large (two by two),
  [Apple's three](https://support.apple.com/en-us/118610), with round corners. The person gives the
  order and the sizes; the core lays the grid with the largest cells that show every widget, up to
  170 points, then the fewest holes and rows, in Home's middle (`window::widgets::tiles`). Nothing
  scrolls and no pin is refused for room: the cells shrink. There are up to eight.
- Gone with the stack: its side, its width, each widget's share of the height and the dividers. A
  pin kept from the stack is large, the nearest to what it was. What is said below of the stack is
  how it was before.
- They are moved and sized by hand as on an iPhone (2026-12-22, `screens::widgets`,
  `Columns::edit_widgets`). The owner: "There should be like a grid where I can change the size of
  the widgets and move them around", with "a similar UI/UX to the apple iphone". A widget, or Home
  beside them, held down for 0.45 s begins it, and so does Edit Widgets in the View menu and a
  widget's own menu, since nothing on screen says that a hold does. All of them shake; one dragged
  is lifted and follows the hand, and the others make way at once, so what shows is what letting go
  leaves. The place it takes is the one that brings it nearest to the hand (`widgets::place_at`),
  found from the hand alone, so it can't flicker between two. Its bottom right corner is dragged to
  size it, to the nearest of the three sizes, as from iOS 18. The − at its top left takes it off and
  leaves the file. A tick on glass at Home's top right, Escape, Return, a press on Home beside them,
  or leaving Home ends it. The tick, the − and the thick handle round the corner are as in Apple's
  own pictures of iOS 27 (support.apple.com/en-us/118610). A solid "Done" was there first: the owner
  asked whether it was needed and to do as Apple does, and Apple has both the tick and the press
  beside them. All of it is in the theme's own colours (the owner: "Nothing should be hardcoded"),
  where Apple's is a fixed pale grey. Each widget shakes at a pace of its own, about four times a
  second, its edge by a point and a half with a small bounce; Apple gives no figures, so these are
  from what others measured, judged by eye. While it lasts the pages get no presses, and the page
  under the hold is told to let go of its press, so picking up a list ticks nothing. Reduce Motion
  stops the shaking and the sliding. A page shakes only on a Mac, where it is a view of its own.
  Option-drag still moves one without any of this.
- Not taken: a stack of widgets that turns by itself.
- Widgets show only on a tab with nothing open (amended 2026-12-22). As first built they stayed
  beside every file and session. Tanner: "I wanted it only on the 'home page'". An open file or
  session has all the room, and the stack, its order and its running pages are kept for the next
  empty tab. The sidebar keeps the same width in both, so nothing shifts as a file opens. What is
  said below of a widget beside an open file is how it was before.

- Tanner wants to keep a small tool or task list in sight while working in another file or session.
  A widget is a second view of a local HTML file (ADR-0015). An agent can make one with the same
  tools it already uses. The file stays an ordinary page on disk.
- The file menu, tab menu and View menu offer Pin as Widget on one HTML file. Removing it leaves the
  file, its data and its tabs alone. Right-click a widget to open its file, move it or remove it.
  Option-drag moves a widget directly. Option-right-click passes through to the page. A space
  without pins gives all the room back to the file.
- One stack sits to the left or right of the open tab. The drive's view choices keep its file paths,
  order, shares of the height, side, width and visibility. Up to four pages fit at the minimum
  window height. A one-point divider separates neighbours. A full stack keeps every pin.
- The core owns file identity and placement. Each pin uses the same local page host and file and
  database watches as a tab. Remote web tabs cannot be pinned. Moving, resizing, hiding and changing
  skins keep the running page. Restarting can recreate it. Only the main tab owns its saved scroll
  position.
- Tanner wants a header only when the author includes one in the page. Northroom leaves the whole
  area between dividers to the file. A page can choose a compact layout with `:root[data-nr-widget]`
  and read the skin through `--nr-` colour properties. The host sets them on the live document and
  leaves the file untouched. See [Widgets](../widgets.md).
- [Apple](https://support.apple.com/en-gb/guide/mac-help/mchl52be5da5/27/mac/27) informed direct
  interaction and removal, [Herdr](https://herdr.dev/tui/docs/quick-start/) the context menus and
  draggable dividers, and [Obsidian](https://obsidian.md/help/tabs) the highlighted drop positions.
  Keeping this to one stack avoids a second system of tabs, nested panels and layout settings.
- **The phone opens on Home too** (2026-12-24, `PhoneScreens/Home.swift`), which replaces "On a
  phone the space goes to the open file". Tanner asked for "quick links and like widgets" on his
  phone, "if I want to see my to-do list". The pages pinned on the computer run there live, one
  under another, each as any HTML file runs on the phone (ADR-0016). The phone asks how Home is with
  the message another computer uses (`folders`, naming none), so a computer from 1.16.0 on needs
  nothing new. The shortest come first, so the first screen holds the most: the grid's own order put
  one tall page over the rest. A card is as tall as on the computer, or as all its page holds, so a
  finger on it moves Home and not the card. Until 2026-12-29 it stopped at 900 points and scrolled
  inside from there: one of the owner's pages holds 1,232, so a finger moved the page first and Home
  for the rest, and its second half was hard to get to. It stops at 5,000 now, and a page that would
  grow with any room it is given stays as it is (`LiveWeb.widgetScript`). Price: what stands under a
  long page on Home is further down. A list that scrolls in its page moves first and hands Home the
  finger at its end. The cards stand in a plain stack and each page starts as its card comes near
  (fixed the same day): a lazy one, scrolled to where a card was about to leave, laid itself out
  without end and kept a core of the phone at work. A press in a page opens a file of the drive over
  Home.
- **A pinned page may open a website on the phone** (`window.__nr.open("https://…")`), in the site's
  own app when there is one. Only a pinned page may, and only for a press, once each, which the
  phone counts itself. The page still reaches no network; but the address it opens can carry what it
  read, so this is for pages the person chose to keep and no others.
- **And on a computer** (2026-12-29, `Columns::site_from_page`), by the same rules: a widget on
  Home, an `https` address with a host, one for each press. Until then a widget of the owner's links
  wrote the address to a database that a job on the computer read, which opened it there and not
  where it was pressed once Home was another computer's. It opens in the person's browser on every
  system, and not in a web tab where there are web tabs (ADR-0028): a page of links to a person's
  bank and mail is for where they are signed in, as the site's own app is on the phone, and the
  owner turned web tabs down for exactly these ("I really want AI agents to be able to use my
  Chrome"). Rejected: a page in a tab opening one too, since any HTML file a person opens to look at
  could then send what it read at the first press.
- **Each page of Home after the first is a tab of the phone's** (2026-12-24,
  `PhoneScreens/Tabs.swift`). Tanner: "maybe I want different pages for like trading", "a separate
  tab or second separate icon for you know, my to-do list", and "should it just be a view of their
  desktop app but on mobile or something?". It is the same pages, not a picture of the computer's
  window: a page made for trading on the computer is a tab for trading here, with nothing to set up.
  This replaces "a page of the phone to each page of Home", rejected that morning as more swipes to
  the same pages: a tab is one press, and has a name and a symbol.
  - What the bar holds, in what order and under what names is said in one file of the drive,
    `.phone-tabs.json` at its top (`PhoneScreens/TabsFile.swift`). The phone follows it as it
    changes, whoever wrote it, and Settings, at the end of Home, writes what the person changes
    there into it. What they change before the file is read is made again on what it says, so
    neither is lost. Any file of the drive can be a tab too. While there is no such file the bar
    follows Home: Home, the pages in order, Inbox, Files.
  - **Why a file (amended the same day; as first built the phone kept the bar to itself).** Tanner:
    "there's one source of truth for the styling and everything and that's the local computer", and
    "if I am connected to my phone and I ask AI to change something, it should automatically
    change". A bar kept on the phone was out of every agent's reach. An agent changes a file with
    what it has, the person can open it, and it goes where the drive goes. The computer already
    lists a folder to a device each time what it holds changes (`folders`), so this needs no message
    of its own and works with a computer from 1.16.0 on. Agents are told of it as a conversation
    opens (`northroom_bridge::guide`).
  - **The file is hidden** (2026-12-31). It was `Phone tabs.json`, in sight at the top of the
    person's folder. The owner, who wanted less there, asked whether it needs to "be in the the
    root". Settings on the phone and the agents change it, so nobody has to see it. Its name begins
    with a dot, which every system's tree here leaves out, and a listing to a device does not. The
    old name is not read (ADR-0011): a phone app with this change beside a file of that name follows
    Home until the file is renamed. The phone and the computer's app are to be updated together,
    since the computer's tells agents the name. Rejected: a folder of Northroom's own, one more
    thing in theirs to hold one file, and the phone would have to follow a second folder; reading
    both names, which leaves two files that can disagree; Windows' hidden mark, which the other
    systems do not know and a write from the phone takes off.
  - The phone writes over the file only as it last read it: when an agent wrote it meanwhile, the
    agent's stays and is shown. A file that can't be read leaves the bar as it was, and Settings
    says so.
  - **A widget is moved on the phone too** (2026-12-26, `PhoneScreens/Moving.swift`). The owner: "is
    it possible to move like widgets on my phone like on the home screen". One held for 0.45 s, as
    on the computer, is lifted, and all of them draw back until they fit the screen: a widget can be
    as tall as the phone, so at their own size a move past three of them was a long scroll. Its
    place is the one nearest to the finger, found from the finger alone. Let go, the cards are their
    own size again and Home is scrolled no further than for the one moved to show. The order is
    `order` in `.phone-tabs.json`, by the widgets' paths; one it does not name comes after, so what
    is pinned later stands at the end. It is the phone's alone: a column has no place on the
    computer's grid of 48 by 32. A hold that moves nothing writes nothing. The page under the finger
    is let go of as the hold begins, else it took the finger's lift for a press. Rejected: moving at
    full size with Home scrolling at the edges; a list of names in Settings, where nobody looks for
    it; the phone moving the widget on the computer's grid.
  - A page of Home has no name or number that lasts, so the phone knows one again by the widgets it
    shares with what it was. A page that has no tab shows its widgets on Home: nothing pinned is out
    of reach unless the file leaves it out.
  - **The phone can leave a widget out** (2026-12-28). The owner: "on my phone I kind of just wanna
    have the icons on the main screen", each opening its widget "full screen". `without` in
    `.phone-tabs.json`, on home or on a page, is the widgets the phone does not show there; the
    computer's Home keeps them, and a widget of links opens them. It names what is left out, not
    what is shown, so one pinned later shows until someone says otherwise. No button for it on the
    phone: an agent writes it. Rejected: the phone drawing every widget as an icon itself, a second
    set of icons beside the person's own links.
  - The bar holds five, the most an iPhone shows before it puts the rest behind More. Files makes
    room first, since Home opens it. Home stays: it has what is in no other tab, and is where the
    bar is changed.
  - **The inbox stays too** (amended 2026-12-26). Until then it could go, and Home had a button in
    its place. Tanner: "If someone removes it, how do they add it back?" The way was Settings at the
    end of Home, closed while five tabs were in the bar; and an agent that wrote the file without it
    took it out unasked. It is the one place that lists the sessions, says which wait and starts one
    about anything. Files can still go: Home opens it, and with it fixed two of the five would be
    left for the person's own pages. The ChatGPT app, redesigned in November 2026, does the same:
    what a person unpins from its bar
    [can still be opened from More](https://help.openai.com/en/articles/20001723-using-the-new-experience-in-the-chatgpt-mobile-app).
  - Rejected: the bar in what the computer keeps of Home's look (`drive-look`: a new version of the
    message and of the computer's app, and a tool for agents to change it with, where a file needs
    none); a page builder on the phone (the computer's Home is one, and an agent can use it).
- **Rejected for the phone:** the grid drawn small (nothing in it could be read or pressed); a
  second list of links kept on the phone (the drive has one already); widgets on iOS's own home
  screen, for now: iOS runs no web page in them, so each would be drawn a second time in Swift.
- **On Windows a page has its input through the browser's own protocol** (2026-12-27,
  `webhost::elsewhere::protocol`: `Input.dispatchMouseEvent`, `dispatchKeyEvent`,
  `dispatchDragEvent`). It was posted as messages to the browser's window. That window is another
  process's inside ours, so the two share their input, and a press made it take the pointer and the
  keys: the app heard neither the drag nor the release, so a widget that was held was picked up and
  never moved, and Escape did not reach the app either. The protocol touches no window. Each call
  waits for the one before, since the browser may take them out of order, and moves made meanwhile
  are one. What a page lets be dragged (`draggable`) is handed over by the browser and given back to
  the page as the pointer goes, since the system would drag it by the pointer of a window nobody
  sees. **Rejected:** taking the pointer back after each press, which ends the page's own hold on a
  drag; a web view in the window (WebView2's visual hosting), which GPUI has no place for. Checked
  with a real page (`webhost/tests/used_page.rs`), which on Linux tries a drag and typing but
  nothing `draggable`.
- **On Windows a page is seen as it draws** (2026-12-29, `webhost::elsewhere::frames`). The owner,
  on their Windows PC (i9-12900K, RTX 3070): "Why is my PC so laggy but mac is good". Each picture
  of a page was a preview: a PNG the browser wrote and the app read on its main thread, every 33 ms
  while the person used the page and four times a second otherwise, for each widget of Home, in
  sight or not. One took 63 ms at 1200 × 760 there and 98 ms at 1900 × 1000, so a page moved at 7 to
  10 pictures a second, and nine widgets at rest kept the app busy. The browser now draws into a
  visual of the system's compositor that no window shows (WebView2's visual hosting), and
  Windows.Graphics.Capture hands over each frame of it on the graphics card, clear where the page
  paints nothing. The same page has 107 frames a second, 2.7 ms to read each, away from the main
  thread, and one that is still has none.
  - The next picture of a page is taken only once the last one was drawn in the window
    (`Shown::in_sight`), on Linux too: a widget on another page of Home, or behind a file, costs
    nothing until it is in sight.
  - A graphics card can go while the app runs (its driver is updated or begins again), and its
    frames then stop without a word. The app is told (`RegisterDeviceRemovedEvent`) and begins again
    on the card there is. Without one that hands over frames, a page is shown by previews as before.
  - A page's scrollbars are Windows' thin ones, over the page and there only while it scrolls
    (`SCROLLBAR_STYLE_FLUENT_OVERLAY`), as on the Mac and in GTK. They were the browser's old wide
    ones, black on a light page where Windows was dark.
  - **Not done:** on Linux a page is still asked for its pictures, about 30 a second while it is
    used. WebKitGTK does not say when a page drew.
