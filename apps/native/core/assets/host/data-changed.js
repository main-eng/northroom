// What a shell runs in a live page's top window when something else changed a database the page
// asked (`Host::data_changed`): every window of the page hears "nr:change", the top's and each
// frame's at any depth, so a page shown in a frame (a tab of a page that frames its others)
// asks again as the top does. The shell runs it in the top window alone, and it reaches the
// frames itself, the same way in every shell and on a device.
//
// A frame's window is reached by its number, which a page can't hide as it can its `length`,
// and hears an event its own window made, so its listeners see an event of their own. A window
// of another origin (a `data:` frame) can't be told, as the page can't reach into it either,
// but its frames are still walked: one of them may be the page's own again.
(function () {
  // The frame numbered `index` in `win`, or nothing past its last. A window of another origin
  // refuses a number past its last frame, where one of the page's own answers nothing.
  function frame(win, index) {
    try {
      return win[index];
    } catch (error) {
      return undefined;
    }
  }

  function tell(win) {
    try {
      win.dispatchEvent(new win.Event("nr:change"));
    } catch (error) {
      // Another origin's window: nothing of it can be reached, and nothing is wrong.
    }
    for (var index = 0; frame(win, index); index += 1) tell(frame(win, index));
  }

  tell(window);
})();
undefined;
