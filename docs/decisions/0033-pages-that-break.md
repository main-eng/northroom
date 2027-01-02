# ADR-0033: A page that breaks says so, with an agent to fix it, and nothing handed to the app is dropped

- The owner pressed Connect in a widget and nothing happened, and asked whether "AI [will] get
  notified to automatically fix it", and for "a way to prevent this from ever happening"
  (2026-12-23). The page had no error at all. Its press went to a job, which had the system open a
  web address, which macOS gave to Northroom as the default browser, which dropped it. Each part did
  its own work and none said what came of it. So this decision has three parts, one for each way a
  press can end in nothing.
- **An error is said where it happened** (`page::faults`, `screens::fault_notice`). A live page
  tells the app of its scripts' errors, as it did for the agent that makes a widget (ADR-0030). Now
  the person is told too: a notice at the page's foot with Fix and a mark that puts it away. In a
  widget, which the person chose to keep, any error counts. In a tab only one that follows a press
  or a key in that page by at most 30 seconds, which the app counts itself from when the page began,
  and that the page did not also throw by itself: a page saved from the web throws errors that never
  mattered to anyone. A file that did not load, a late `ResizeObserver` and work the page called off
  itself are never said.
- **Fix starts a session**, as the start box would, whose first words name the page, what it said
  and what was pressed. A page's words are a stranger's, and so may its file's name be: they are cut
  short, quoted line by line and named as the page's. Neither Fix nor the mark takes a press for the
  0.7 seconds after the notice comes: the second of two presses, or one a page has the person make
  where the notice will be, was not meant for it. The page loads again when its file is changed
  (ADR-0029), which takes the notice away, and the same error brings it back. What was put away is
  not said again while the page is open.
- **Rejected:** an agent that starts by itself. It would cost the person money and change their
  files, unasked, because of what a page said, and a page can say anything, over and over. A list of
  errors in a panel of its own: it is one more place to look, and the person is at the page. A
  banner (design rules).
- **A page can report what it caught** with the web's own `reportError(error)`, so there is no call
  of ours to learn or to keep. The widget guide has agents use it, and has a press that asks
  something else to act wait for its answer and take silence for a failure. This is the part that
  would have caught the owner's button, and no app can do it for a page.
- **What a page hands on keeps its words** (2027-01-01, `page-errors.js`). WebKit, which draws pages
  on a Mac, on Linux and on a phone, blanks an error made in a script that is not the page's own,
  and every refusal of a database is made in ours (`page-data.js`): the notice's agent was told
  "Script error." and nothing else. The script now keeps what `reportError` is given for the event
  that follows.
- **A web address another program hands the app opens in a web tab** (`ffi::open_address_here`), in
  front or waiting as a file does (ADR-0024). macOS makes an app the default browser when a person
  has it open all their HTML files, so this happens to people who never chose a browser. A link
  opened with ⌥, or by a page that asks for the system's app, goes to another browser then, the one
  that is open before one that is not (`platform::open_in_another_browser`): the system would hand
  it back. What is neither a file nor a web address is said in the log.
- **A later version** may add fields to what a page posts and to what is told of it. The messages
  are between a page and the app that serves it, so they are never older or newer than each other.
- **Go Back beside Fix** (2026-12-31, ADR-0038), on a widget that has an earlier version. It asks no
  agent and costs nothing, and what broke a widget is most often the last change to it.
- **Not done:** the phone shows a page's errors nowhere (Open).
