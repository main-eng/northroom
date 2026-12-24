//! A theme double-clicked while the app is closed starts it: the system names the file before the
//! app has read its settings, which say where themes are kept (ADR-0027). The files named with it
//! wait for the folder they are in.
//!
//! Alone in its file, since it starts the app's own state.

use northroom_core::ffi::{
    nr_app_start, nr_appearance_start, nr_open_path, nr_opened_path, nr_selection_choose,
    nr_tab_title, nr_tabs_count, NrText,
};
use std::ffi::CString;
use std::path::Path;
use std::time::{Duration, Instant};

fn named(path: &Path) -> CString {
    CString::new(path.to_str().expect("UTF-8")).expect("no NUL")
}

fn said(text: NrText) -> String {
    // SAFETY: the core's text, read before the next call to what gave it.
    let text = unsafe { std::slice::from_raw_parts(text.bytes, text.length) };
    std::str::from_utf8(text).expect("UTF-8").to_owned()
}

fn opened(path: &Path) -> String {
    // SAFETY: a NUL-terminated path.
    said(unsafe { nr_open_path(named(path).as_ptr()) })
}

#[test]
fn all_that_starts_the_app_is_opened_once_it_can_be() {
    let folder = tempfile::tempdir().expect("a folder");
    let settings = folder.path().join("settings.json");
    std::env::set_var("NR_SUPPORT", folder.path());
    std::fs::write(&settings, r#"{"appearance": {"theme": "dark"}}"#).expect("the settings");
    let theme = folder.path().join("Downloads/Sent.nrskin");
    std::fs::create_dir_all(&theme).expect("the theme's folder");
    let described = r##"{"name": "Sent", "dark": {"accent": "#FF8800"}}"##;
    std::fs::write(theme.join("skin.json"), described).expect("the theme");
    let work = folder.path().join("Work");
    std::fs::create_dir_all(&work).expect("the folder worked in");
    let [plan, notes] = ["plan.md", "notes.md"].map(|name| work.join(name));
    for page in [&plan, &notes] {
        std::fs::write(page, "# Work\n").expect("a page");
    }

    nr_app_start();
    for path in [&plan, &theme, &notes] {
        assert_eq!(opened(path), "", "it waits");
    }
    nr_appearance_start(true);

    // It is unpacked away from the thread that draws.
    let kept = || {
        let kept = std::fs::read(&settings).ok()?;
        let kept: serde_json::Value = serde_json::from_slice(&kept).ok()?;
        (kept["appearance"]["skin"] == "Sent.nrskin").then_some(kept)
    };
    let until = Instant::now() + Duration::from_secs(20);
    while kept().is_none() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let kept = kept().expect("the theme is put on");
    assert_eq!(kept["appearance"]["theme"], "dark", "what was chosen stays");
    assert!(folder.path().join("skins/Sent.nrskin/skin.json").is_file());

    // SAFETY: NUL-terminated paths.
    let refused =
        said(unsafe { nr_selection_choose(named(folder.path()).as_ptr(), named(&work).as_ptr()) });
    assert_eq!(refused, "");
    let tabs: Vec<String> = (0..nr_tabs_count())
        .map(|index| said(nr_tab_title(index)))
        .collect();
    for name in ["plan", "notes"] {
        assert!(tabs.iter().any(|tab| tab == name), "{name} in {tabs:?}");
    }
    assert!(said(nr_opened_path()).ends_with("notes.md"), "the last one");
}
