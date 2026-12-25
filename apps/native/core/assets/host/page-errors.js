// What an HTML file of the drive run as a live page (HtmlPageHost) reports to the host: that a
// new page begins, its script errors, and files that would not load, in its own words. A script
// error says what the person pressed just before it, and where in the page it came from: the app
// offers to have it put right (`page::faults`). A page reports what it caught itself with
// reportError(error). The shell defines window.__nrPost(message).
(function () {
  // As long as a page waits for an answer to a press before it calls it a failure.
  var FOLLOWS_MS = 30000;
  var NAME_MOST = 60;
  var STACK_LINES = 4;
  var pressed = null;

  function post(message) {
    try {
      window.__nrPost(message);
    } catch (error) {
      console.error("The page error could not be sent to its host", error);
    }
  }

  // The control pressed, as the person reads it. What else is on the page, and what is typed in a
  // field, is not told.
  function named(target) {
    var control =
      target instanceof Element &&
      target.closest("button, a, summary, input, select, textarea, [role=button]");
    if (!control) return "";
    var field = control.matches("input:not([type=button], [type=submit]), select, textarea");
    var words =
      control.getAttribute("aria-label") ||
      (field ? control.placeholder || control.name : control.textContent.trim() || control.value) ||
      control.title;
    return String(words || "").slice(0, NAME_MOST);
  }

  function press(event) {
    pressed = { name: named(event.target), at: performance.now() };
  }

  function wrong(text, error) {
    var message = { type: "error", kind: "script", text: text };
    if (pressed && performance.now() - pressed.at < FOLLOWS_MS) message.pressed = pressed.name;
    var stack = error && typeof error.stack === "string" ? error.stack : "";
    if (stack) message.stack = stack.split("\n").slice(0, STACK_LINES).join("\n");
    post(message);
  }

  if (window === window.top) post({ type: "begins" });
  addEventListener("pointerdown", press, true);
  addEventListener("keydown", press, true);
  addEventListener(
    "error",
    function (e) {
      // A picture, script or stylesheet that did not load has no message.
      if (!e.message) return post({ type: "error", text: "a file did not load" });
      var place = e.filename ? " (" + e.filename + ":" + e.lineno + ")" : "";
      wrong(String(e.message) + place, e.error);
    },
    true,
  );
  addEventListener("unhandledrejection", function (e) {
    wrong("unhandled rejection: " + String(e.reason), e.reason);
  });
})();
