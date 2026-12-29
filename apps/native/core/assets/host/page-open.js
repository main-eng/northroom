// Opens a file of the person's drive in a tab, in front, as a press on a link does, or from a widget
// on Home a website in the person's browser.
// window.__nr.open(path): `path` is from the page's folder, or from the drive's top when it starts
// with "/", or an https address. It answers only to a press or a key in the page the person is in: a page can't open
// tabs by itself. This check is for the page's own sake: the app keeps its own count of presses
// (the shell's `Html::acted`), and a file outside the drive or one it can't show opens nothing.
(function () {
  var nr = window.__nr || (window.__nr = {});
  nr.open = function (path) {
    var active = navigator.userActivation;
    if (active && !active.isActive) throw new Error("open answers only to a press or a key");
    window.__nrPost({ type: "open", path: String(path) });
  };
})();
