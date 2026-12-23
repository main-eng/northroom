// Opens a file of the person's drive in a tab, in front, as a press on a link does.
// window.__nr.open(path): `path` is from the page's folder, or from the drive's top when it starts
// with "/". It answers only to a press or a key in the page the person is in: a page can't open
// tabs by itself. The app decides again (`Columns::open_from_page`), and a file outside the drive
// or one it can't show opens nothing.
(function () {
  var nr = window.__nr || (window.__nr = {});
  nr.open = function (path) {
    var active = navigator.userActivation;
    if (active && !active.isActive) throw new Error("open answers only to a press or a key");
    window.__nrPost({ type: "open", path: String(path) });
  };
})();
