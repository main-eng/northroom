// What a device's web view runs first in every frame of a live page shown over the phone link
// (`remote::live`). This computer's web views switch WebRTC off, since its peer connections reach
// the network through ICE, which the block list does not cover. A phone's web view has no such
// switch, so each window of the page loses the constructors instead.
//
// WebKit runs this in a new frame before the page can reach it, but for one case: a frame made
// with an address to load (`src`, `srcdoc`) is on a first, empty window until its document
// comes, and WebKit runs nothing there, so that window keeps the constructors, and one made
// from it works. So every window of the page is stripped before the page can reach it: where
// it reaches into a frame (`contentWindow`, `contentDocument`, `getSVGDocument`), as each call
// that puts nodes into a document returns (the frame is made during the call, and the parent's
// numbered and named frames reach it at once), and when the parser puts one in (an observer,
// whose records are taken before the parser runs the next script). Code the page runs inside
// such a call, after the frame is made and before the call returns (a script or a custom
// element put in with it), is not reached: nothing a script can do runs there.
//
// The page runs between this script's start and a frame's stripping, and may replace what the
// page's own window holds, so what this uses is taken at the start and never looked up again.
(function () {
  var apply = Reflect.apply;
  var create = Object.create;
  var define = Object.defineProperty;
  var describe = Object.getOwnPropertyDescriptor;
  var hasOwn = Object.prototype.hasOwnProperty;
  var defaultView = describe(Document.prototype, "defaultView").get;
  var Observer = MutationObserver;
  var observe = MutationObserver.prototype.observe;
  var log = console.error;
  var done = Symbol.for("northroom.no-peers");
  var constructors = ["RTCPeerConnection", "webkitRTCPeerConnection"];

  // The calls that put nodes into a document: the page's windows are stripped as each returns,
  // whatever it threw. A member the engine lacks is passed by.
  var inserting = [
    ["Node", "appendChild"],
    ["Node", "insertBefore"],
    ["Node", "replaceChild"],
    ["Element", "append"],
    ["Element", "prepend"],
    ["Element", "replaceChildren"],
    ["Element", "moveBefore"],
    ["Element", "before"],
    ["Element", "after"],
    ["Element", "replaceWith"],
    ["Element", "insertAdjacentElement"],
    ["Element", "insertAdjacentHTML"],
    ["Element", "setHTMLUnsafe"],
    ["CharacterData", "before"],
    ["CharacterData", "after"],
    ["CharacterData", "replaceWith"],
    ["DocumentType", "before"],
    ["DocumentType", "after"],
    ["DocumentType", "replaceWith"],
    ["DocumentFragment", "append"],
    ["DocumentFragment", "prepend"],
    ["DocumentFragment", "replaceChildren"],
    ["DocumentFragment", "moveBefore"],
    ["Document", "append"],
    ["Document", "prepend"],
    ["Document", "replaceChildren"],
    ["Document", "moveBefore"],
    ["Document", "write"],
    ["Document", "writeln"],
    ["Document", "execCommand"],
    ["ShadowRoot", "setHTMLUnsafe"],
    ["Range", "insertNode"],
    ["Range", "surroundContents"],
  ];
  var setting = [
    ["Element", "innerHTML"],
    ["Element", "outerHTML"],
    ["ShadowRoot", "innerHTML"],
    ["Document", "body"],
    ["HTMLTableElement", "caption"],
    ["HTMLTableElement", "tHead"],
    ["HTMLTableElement", "tFoot"],
  ];
  // Where the page reaches into a frame, given its window or its document.
  var givingWindows = [
    ["HTMLIFrameElement", "contentWindow"],
    ["HTMLFrameElement", "contentWindow"],
    ["HTMLObjectElement", "contentWindow"],
  ];
  var givingDocuments = [
    ["HTMLIFrameElement", "contentDocument"],
    ["HTMLFrameElement", "contentDocument"],
    ["HTMLObjectElement", "contentDocument"],
  ];
  var callsGivingDocuments = [
    ["HTMLIFrameElement", "getSVGDocument"],
    ["HTMLFrameElement", "getSVGDocument"],
    ["HTMLObjectElement", "getSVGDocument"],
    ["HTMLEmbedElement", "getSVGDocument"],
  ];

  // Strips `win` if it is not yet, then each frame in it. A window of another origin is passed
  // by: the page can't reach into it either.
  function strip(win) {
    if (!win) return;
    try {
      if (!apply(hasOwn, win, [done])) {
        define(win, done, fixed(true));
        takeConstructors(win);
        guard(win);
        watch(win.document);
      }
    } catch (error) {
      return;
    }
    for (var index = 0; win[index]; index += 1) strip(win[index]);
  }

  function takeConstructors(win) {
    for (var index = 0; index < constructors.length; index += 1) {
      try {
        define(win, constructors[index], fixed(undefined));
      } catch (error) {
        apply(log, console, ["WebRTC could not be taken from the page", error]);
      }
    }
  }

  // Strips every window of the page this one can reach: its own and its frames, and the top's.
  function stripAll() {
    strip(window);
    if (window.top !== window) strip(window.top);
  }

  // Strips the window of `document`, a frame's.
  function stripDocument(document) {
    if (document) strip(apply(defaultView, document, []));
  }

  // Makes the calls of `win` that put in frames or reach into them strip the page's windows.
  function guard(win) {
    wrapAll(win, inserting, "value", function (original) {
      return function () {
        try {
          return apply(original, this, arguments);
        } finally {
          stripAll();
        }
      };
    });
    wrapAll(win, setting, "set", function (original) {
      return function (value) {
        try {
          apply(original, this, [value]);
        } finally {
          stripAll();
        }
      };
    });
    wrapAll(win, givingWindows, "get", function (original) {
      return function () {
        var given = apply(original, this, []);
        strip(given);
        return given;
      };
    });
    wrapAll(win, givingDocuments, "get", function (original) {
      return function () {
        var given = apply(original, this, []);
        stripDocument(given);
        return given;
      };
    });
    wrapAll(win, callsGivingDocuments, "value", function (original) {
      return function () {
        var given = apply(original, this, arguments);
        stripDocument(given);
        return given;
      };
    });
  }

  // Puts `make(original)` in the place of `part` ("value", "get" or "set") of each member of
  // `members` ([interface, name]) in `win`.
  function wrapAll(win, members, part, make) {
    for (var index = 0; index < members.length; index += 1) {
      var face = win[members[index][0]];
      var name = members[index][1];
      var found = face && describe(face.prototype, name);
      if (!found || !apply(hasOwn, found, [part]) || typeof found[part] !== "function") continue;
      define(face.prototype, name, replaced(found, part, make(found[part])));
    }
  }

  // A property that holds `value` for good. Its descriptor, as every one here, has no
  // prototype, so nothing the page put on objects' can add to it.
  function fixed(value) {
    var descriptor = create(null);
    descriptor.value = value;
    descriptor.configurable = false;
    descriptor.writable = false;
    return descriptor;
  }

  // A descriptor as `found`, with `by` in place of its `part`.
  function replaced(found, part, by) {
    var descriptor = create(null);
    descriptor.configurable = found.configurable;
    descriptor.enumerable = found.enumerable;
    if (part === "value") {
      descriptor.value = by;
      descriptor.writable = found.writable;
    } else {
      descriptor.get = part === "get" ? by : found.get;
      descriptor.set = part === "set" ? by : found.set;
    }
    return descriptor;
  }

  // Strips the frames the parser puts into `document` before the parser runs its next script.
  function watch(document) {
    if (!document) return;
    var options = create(null);
    options.childList = true;
    options.subtree = true;
    apply(observe, new Observer(stripAll), [document, options]);
  }

  var fresh = !apply(hasOwn, window, [done]);
  strip(window);
  // A window kept for a document after its first has the new document watched.
  if (!fresh) watch(document);
})();
