# ADR-0028: A web tab shows a page from the web, sealed from the drive and the app

- A tab can show a page from the web: a web tab. It opens from a link pressed in a conversation, on
  a page or in a PDF, a link ⌘-pressed in a terminal, a web location file (`.webloc`, `.url`, whose
  view is its page), an address typed in Search ⌘K (its first row, `commands::web_row`) or alone in
  the start box (the row over it, `begin::opens`, 2026-12-23), and Open Location… (⌘L), which gives
  the keys to the address field, turns a tab showing nothing into a web tab, or opens one beside any
  other. A link opens in the person's default browser (the entry below): when that is Northroom, in
  a web tab beside the tab in use, shown at once as a person's own press does (ADR-0024), and else
  in the system's browser; with ⌥ held it opens in the other of the two; a mail address opens in the
  mail app (`web::follow`). Help ▸ Northroom Help still opens the browser. View ▸ Open in Default
  Browser hands the page shown to the browser.
- **A link goes to the default browser** (amended 2026-12-31, `web::follow`,
  `platform::mac::is_default_browser`). As first built every link opened in a web tab on a Mac,
  whichever browser the person had chosen. The owner asked to "make my default browser chrome not
  this app", and agreed to this when told that a web tab shares none of the sign-ins, passwords and
  bookmarks a person has in their own browser. The system already holds which browser a person
  wants, so Northroom asks it at each press and has no setting of its own, and a Mac does as Windows
  and Linux did. Web tabs stay for who makes Northroom the default, for a press with ⌥, and for an
  address typed in Northroom. An address another program hands the app still opens in a web tab,
  since it was sent here. Price: with another browser as the default, a link an agent gives takes
  the person out of the window, which is what the web tab was first for (**Why**, below). The same
  day ⌥ began to work on a page's links, where a press with it had done nothing. Rejected: a setting
  in Northroom, which could say otherwise than the system's. Checked by the core's and the shell's
  tests; not yet pressed on a Mac.
- The engine is the system's web view, the one live pages already run in: WebKit on a Mac, patched
  with every system update. Northroom writes no engine and bundles none.
- **The seal.** A live page (ADR-0015) has no network and is served from its folder through the page
  host's scheme, with the bridge; a web tab is its opposite and shares none of its parts
  (`webhost::WebTab`). Its web view's configuration is its own, with no scheme handler (so `nr:`
  answers nothing in it, though every live page's configuration answers it), no script and no
  message handler (no `window.__nr`, no `__nrPost`, no `webkit.messageHandlers.nr`: nothing of the
  app runs in a page from the web). It follows only the web's schemes, `http`, `https`, a blank page
  and a page's own `blob:` data, with `data:` in a frame only; a press on a mail, phone or FaceTime
  link goes to the system's app, and every other scheme is refused, `file:` and `nr:` first
  (`web::go`). Typed `file:///…` is searched for, not loaded (`web::typed`). Its website data store
  is the one web tabs share (`web::STORE`, WebKit's `dataStoreForIdentifier:`): it persists, so a
  site stays signed in, and no live page has it, each of those having a store of its own that is
  thrown away; WebKit never runs two stores' pages in one web content process. A check's web tabs
  get a throwaway store, so a check never reads the person's sign-ins. A file a page uploads is one
  the person picks in the system's open panel. Proved by `gpui/shell/tests/web_seal.rs`, which
  builds both kinds of web view as the app does and runs on macOS CI with the shell's tests: a live
  page of a drive folder tries a server on this computer by a style sheet, a picture, a frame,
  `fetch`, a beacon, a WebSocket, an `XMLHttpRequest` and a navigation, and the server hears none of
  them while the page's log lists them as blocked; a web tab's page from that server, asking as its
  own scripts would (`webhost::SEAL_PROBE`), finds no bridge, no page data and no handler, and gets
  nothing from `nr://files/` or `file:///etc/hosts`; neither the app nor the page can take it to
  `file:` or `nr:`; its store persists and is the web tabs'; and a download lands in the downloads
  folder marked as one from the web. Each holds only with the seal: the probe reads what a page
  reads, so a scheme handler, a script or a looser rule in `web::go` fails it.
- **The address row.** One row over the page, 40 pt, its one field centred and at most 720 pt wide
  (`web::layout`), on the settings field's ground: a magnifying glass at its end says that it
  searches, and it shows the page's host, without `https://` and `www.` (an address sent in the
  clear keeps its `http://`), and its whole address to type over when pressed or at ⌘L, as Safari's
  does. Return opens what is typed: an address, else a search (`web::SEARCH`, Google's, as Safari
  and Chrome begin); a host with a dot is given `https://`, this computer and an IP address
  `http://`, where a server being built answers. A line under the row shows how far a page has
  loaded. The row's empty ends move the window, as the title bar's middle does (Design rules). At
  its left end are Back, Forward and Reload, which is Stop while a page loads (`web::Way`, amended
  2026-12-23, the entry below); ⌘[ and ⌘] walk the page's history first, then the tab's
  (`columns::web`). ⌘R reloads, ⌘F opens a find field at the row's right end (Return the next match,
  ⇧Return the one before, Escape closes it), and ⌘+ and ⌘− draw the page closer and farther by
  Safari's steps (`web::zoomed`), kept with the tab, and ⌘0 at its own size (2026-12-23); over
  anything else the three are the whole app's (ADR-0014). They are the View menu's Zoom In, Zoom Out
  and Actual Size. The others are menu items, hidden but for Open Location… and Open in Default
  Browser, so a key reaches them while the page holds the keys. ⌘L is Rotate Left too: only one is
  ever possible, since a web tab shows no picture to turn.
- **Buttons, and a way in** (amended 2026-12-23). The row has Back, Forward and Reload, and the
  title bar's Back and Forward are again only for what the tab showed before (`Columns::tab_back`).
  The owner, seeing a web tab for the first time, four days after it was built: "should we add a you
  know a search box, a back and forth arrow, or anything else that someone might need". All of it
  was there: the arrows a row up beside the tabs, the search in a field that shows only a host, and
  Reload behind ⌘R. As first built the row had none, since the title bar had two of them; a person
  looks for them beside the address, where every browser has them. Two things made it worse. The
  field took its presses 42 pt under and a sidebar's width beside where it is drawn, so a press on
  it did nothing and only ⌘L worked (`at_window_frames`; `scripts/web-tab-check.py`). And no way in
  was in sight: the start box now takes a web address alone, with a row over it that says so, which
  Escape puts away for an address meant for the agent. Words in it are the agent's, and never
  searched for.
- **What a page asks** (`alert`, `confirm`, `prompt`; 2026-12-23, `web::question`,
  `screens::web::question`) is drawn over the page, with the host that asks as its title, so that a
  page can't pass for the app. They showed nothing and were answered as cancelled, so a site's
  "Delete?" did nothing at all. It holds the page and not the window: agents go on, the other tabs
  are used meanwhile, and a page that asks without end holds only itself, until its tab is closed or
  taken elsewhere, which cancels what it asks. In a tab behind it waits until the tab shows, and
  what was typed in it waits too. A page asks when it likes, so a question takes the keys the page
  had and never those of a field, a menu or the sidebar: words being typed, and their Return, are
  not for the page. What is left of the press or the key that answered the question before, a double
  click's second press or a Return still held down, answers nothing. A host too long for the title
  loses its start, since its end says whose it is, and a page's words are cut at 4,000 letters,
  since they are drawn on the thread that draws the window. Rejected: the system's alert as a sheet,
  which holds the whole window for one page.
- **Told, not asked** (2026-12-23). The web view tells each change of its address, title, history
  and loading as it makes it (key-value observing, `webhost::WATCHED`), a page's own script among
  them, and a tab behind takes its page's new title too. As first built the shell read all of it
  four times a second while a page showed, and a tab behind stayed as it was left.
- **Tabs.** A web tab is named by its page's title, else its host, with a globe for its glyph; no
  file is one (`EntryKind::Web`). Its web view is kept while any tab shows it, in every space, so
  another tab and back finds the page as it was left: signed in, playing, typed into. `tabs.json`
  keeps its address for the next launch, and Reopen Closed Tab brings it back. A link ⌘-pressed or
  pressed with the middle button in a page opens a tab behind, as in a browser; a page that opens a
  window (a link to a new window, `window.open` at a press) opens a tab whose web view is made from
  the configuration WebKit gives, so it keeps its opener, as a sign-in's window needs; one that
  closes itself closes its tab.
- **Downloads.** A response the web view can't show, or that its server sends as an attachment, in
  the page's main frame or from a link, is downloaded to the person's Downloads folder, as Safari's
  are, named as the server suggests with nothing a name can't hold and a number after it when the
  name is taken, as Finder numbers a copy (`web::download_path`), and marked as a download from the
  web (`com.apple.quarantine`), so the system checks it before it first opens. A notice says it
  landed. A frame's response is not downloaded: a page can't drop files the person never asked for.
- **Passwords (the board's card 2).** No vault: the person's passwords stay in Apple Passwords, on
  this Mac, encrypted. A web tab names itself as the Safari on this computer (`web::agent`, WebKit's
  `applicationNameForUserAgent`), as Orion does, so sites that refuse an app's web view by its name
  (Google's sign-in among them) serve it as Safari. Passkeys in a browser's web view need
  `com.apple.developer.web-browser.public-key-credential`, which only the developer account's
  Account Holder can request, by its own form; it is not requested here. Password AutoFill for any
  site has no entitlement an app can ask for: associated domains (`webcredentials:`) cover only
  sites whose owners list the app. Until the owner tries it, a password is pasted once from
  Passwords and the store's cookies keep the site signed in.
- **Camera, microphone, location.** A site that asks for the camera or the microphone is asked about
  by WebKit for each site, then by the system once for the app (`NSCameraUsageDescription`, the
  camera entitlement, and the microphone's, which dictation already has). Location is not given: a
  Mac app's web view has no public way to grant it, so a page asking is refused.
- **Mac only.** On Windows and Linux a live page is a web view offscreen, drawn as pictures about 30
  a second with input passed to it: enough for an agent's page, not for browsing (scrolling, film,
  text input). (Since 2026-12-29 Windows has a page's own frames, `webhost::elsewhere::frames`, so
  there it is no longer the pace that is missing.) There a link still opens in the system's browser
  and nothing of a web tab shows (`web::TABS`). A web tab there needs its web view in the window:
  WebView2 as a child window, and WebKitGTK as a widget, which GPUI has no place for yet. The seal
  is the same three parts: a WebView2 environment with a user data folder of its own and a WebKitGTK
  `WebsiteDataManager` with folders of their own; no host object, web message handler or user
  script; and `NavigationStarting` and `decide-policy` asking `web::go`.
- **The phone** shows no web tab. It would need a web view of its own (iOS's WebKit), the same rules
  from the computer as a live page's come (ADR-0016), and the address row in Swift; the store would
  be the phone's, since sign-ins can't cross the link.
- **Why:** the owner's question, 2026-12-18: whether Northroom could be a browser with every
  password kept locally. Weighed on `Northroom/Plans/2026-12-18-web-tab.html`: an engine of our own,
  a bundled Chromium, or the system's web view; a vault of our own or Apple Passwords; links in a
  web tab or in Chrome. The owner approved the system's web view, no vault, and links in the web tab
  (2026-12-19). A link an agent gave him opened in Chrome and took him out of the window; in a tab
  beside the conversation it stays where the work is.
- **Copied:** Orion, a browser on the system's WebKit, and its name as Safari's; Safari's address
  field (the host centred, the whole address to type over), its zoom steps, its ⌘L, ⌘F, ⌘= and ⌘-,
  and its downloads' folder and mark; every browser's ⌘-press that opens a tab behind and its window
  that keeps its opener; Finder's numbering of a name taken.
- **Checked** (2026-12-19): the seal's test, run on this Mac, which fails, naming what the page
  reached, once a bridge script is put into the web tab's configuration; the core's tests of the
  rules, the tabs and the menus; and a scratch copy of the app (`web:<address>` and `webprobe` check
  steps): Wikipedia's page on WebKit with its host in the address row, ⌘L giving the field its whole
  address to type over, an address typed into a tab that showed nothing, and the stand-in agent's
  link opening example.com in a web tab beside the conversation, each page reaching no bridge, no
  page data, nothing at `nr:` and nothing at `file:` (`Northroom/Plans/2026-12-19-web-tab-*.png`).
  That check found two bugs, fixed with the link handoff: a web tab closed whenever the drive was
  listed again, and the address field took the keys without showing the whole address. Not yet in
  the signed app.
- **Known limits:** a page that asks before it is left (`beforeunload`) is left; a site's own
  sign-in box (HTTP authentication) is not asked; no favicons, history, bookmarks or private window;
  schemes other than mail, phone and FaceTime are refused, where Safari asks; WebKit's own ad
  blocking is not on. For the owner to try: Google's sign-in, Apple Passwords' AutoFill and
  passkeys, and copy-protected film (Netflix, Spotify) in a web tab.
- **Quit rule:** two weeks after a release carries it, if the owner still opens Chrome more than a
  web tab for everyday browsing, the web tab stays a viewer for links. The two weeks begin with the
  build that has the row's buttons (2026-12-23): before it the owner had not found the web tab.
  Agents reading the page, downloads into the drive and passkeys come only if he lives in it.
- **Rejected:**
  - An engine of our own: Ladybird's first test version came after four years, with sites that don't
    work.
  - Chromium in the app: weekly security fixes to keep up with, and the size and memory ADR-0001
    refused Electron for.
  - A password vault of our own: the most valuable thing on the computer to attack, for nothing
    Apple Passwords lacks, and stored data ADR-0002 and ADR-0007 refuse.
  - A web tab on a live page's web view or configuration: one switch from the drive and the bridge.
  - The system's default website data store: shared by anything else in the process that asks for
    it.
  - Downloads into the drive: a site would write into the folder agents read. Kept for after the
    quit rule.
  - A setting for the search engine: one good default; a person who wants another types its address.
