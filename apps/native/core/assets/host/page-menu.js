// Tells the host what a right click in a live page was on, where the page is drawn from pictures
// of a web view offscreen (Windows and Linux): the engine's own menu would open out of place, so
// the shell opens the one every text has (`menus::text`). A page that answers the click itself
// (preventDefault) keeps it. On a Mac the menu is WebKit's own, and this isn't injected.
//
// The shell opens a menu only after a right press of the person's, whatever the page posts, and
// does what is chosen with window.__nrMenu (`host::menu_script`), in the document clicked.
(function () {
  function words(target, field) {
    if (!field) return String(getSelection());
    if (field.type === "password") return "";
    try {
      var from = field.selectionStart;
      if (from !== null) return field.value.slice(from, field.selectionEnd);
    } catch (error) {
      // A field with no selection of its own to read, such as a number's.
    }
    return String(getSelection());
  }

  function clicked(event, target) {
    if (event.defaultPrevented || !(target instanceof Element)) return;
    var field = target.closest(
      "textarea, input:not([type=button], [type=submit], [type=reset], [type=checkbox], [type=radio], [type=range], [type=color], [type=file], [type=image])",
    );
    var link = target.closest("a[href]");
    window.top.__nrMenu = function (does, text) {
      document.execCommand(does, false, text);
    };
    window.__nrPost({
      type: "menu",
      selected: words(target, field),
      typed: field ? !field.readOnly && !field.disabled : target.isContentEditable === true,
      link: link ? link.href : null,
    });
  }

  addEventListener(
    "contextmenu",
    function (event) {
      var target = event.composedPath()[0];
      if (target instanceof Text) target = target.parentElement;
      // Once the page's own listeners have had it.
      setTimeout(function () {
        clicked(event, target);
      }, 0);
    },
    true,
  );
})();
