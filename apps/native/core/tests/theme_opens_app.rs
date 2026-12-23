//! A theme double-clicked while the app is closed starts it: the system names the file before the
//! app has read its settings, which say where themes are kept (ADR-0027).
//!
//! Alone in its file, since it starts the app's own state.

use northroom_core::ffi::{nr_app_start, nr_appearance_start, nr_open_path};
use std::ffi::CString;
use std::path::Path;
use std::time::{Duration, Instant};

fn opened(path: &Path) -> String {
    let path = CString::new(path.to_str().expect("UTF-8")).expect("no NUL");
    // SAFETY: a NUL-terminated path, and the refusal is read before the next call.
    let refusal = unsafe {
        let refusal = nr_open_path(path.as_ptr());
        std::slice::from_raw_parts(refusal.bytes, refusal.length)
    };
    std::str::from_utf8(refusal).expect("UTF-8").to_owned()
}

#[test]
fn a_theme_that_starts_the_app_is_put_on_once_the_settings_are_read() {
    let folder = tempfile::tempdir().expect("a folder");
    let settings = folder.path().join("settings.json");
    std::env::set_var("NR_SUPPORT", folder.path());
    std::fs::write(&settings, r#"{"appearance": {"theme": "dark"}}"#).expect("the settings");
    let theme = folder.path().join("Downloads/Sent.nrskin");
    std::fs::create_dir_all(&theme).expect("the theme's folder");
    let described = r##"{"name": "Sent", "dark": {"accent": "#FF8800"}}"##;
    std::fs::write(theme.join("skin.json"), described).expect("the theme");

    nr_app_start();
    assert_eq!(opened(&theme), "", "it waits");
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
}
