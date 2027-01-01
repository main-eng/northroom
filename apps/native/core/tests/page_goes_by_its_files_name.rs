//! A page whose file states no title goes by the file's name. Renamed while it was open, in the
//! tree or by another program, it kept the old name as its heading, and gave the file that name
//! back as soon as the person had pressed the heading and gone on to write.
//!
//! Alone in its file, since it starts the app's own state.

use northroom_core::ffi::{
    nr_app_start, nr_columns_refresh, nr_opened_path, nr_page_load, nr_selection_choose,
    page_end_typing, page_name, NrText,
};
use northroom_core::menus::ffi::{
    menu_folder, nr_drive_work_take, nr_menu_run, NrEffect, NrMenu, NrMenuEffect,
};
use northroom_core::page::editor::{Effect, Typing};
use std::ffi::CString;
use std::path::Path;

fn named(text: &str) -> CString {
    CString::new(text).expect("no NUL")
}

fn said(text: &NrText) -> String {
    // SAFETY: the core's text, read before the next call to what gave it.
    let text = unsafe { std::slice::from_raw_parts(text.bytes, text.length) };
    std::str::from_utf8(text).expect("UTF-8").to_owned()
}

/// Chooses `entry` in the menu of the tree's empty space.
fn choose(entry: &str) -> NrMenuEffect {
    menu_folder(NrMenu::Background, "", &[]);
    // SAFETY: a NUL-terminated string.
    unsafe { nr_menu_run(NrMenu::Background, named(entry).as_ptr()) }
}

/// Opens the page's title to type in, as a press on it does, and returns what it holds.
fn title_opened() -> String {
    let opened = page_name()
        .effects
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Begin { text, .. } => Some(text),
            _ => None,
        });
    opened.expect("the title opens")
}

/// Leaves the title's field, which holds `text`.
fn leave_title(text: &str) {
    page_end_typing(&Typing {
        text,
        start: 0,
        end: 0,
    });
}

/// The name of the file the tab shows.
fn file() -> String {
    let path = said(&nr_opened_path());
    let name = Path::new(&path).file_name().expect("a file is open");
    name.to_string_lossy().into_owned()
}

#[test]
fn a_page_renamed_outside_it_shows_that_name_and_keeps_it() {
    let folder = tempfile::tempdir().expect("a folder");
    std::env::set_var("NR_SUPPORT", folder.path());
    let work = folder.path().join("Work");
    std::fs::create_dir_all(&work).expect("the folder worked in");
    std::fs::write(work.join("Taken.md"), "").expect("another page");
    nr_app_start();
    let [support, chosen] = [folder.path(), &work].map(|path| named(path.to_str().expect("UTF-8")));
    // SAFETY: NUL-terminated paths.
    let refused = said(&unsafe { nr_selection_choose(support.as_ptr(), chosen.as_ptr()) });
    assert_eq!(refused, "");

    assert_eq!(choose("new-page").effect, NrEffect::NamePage);
    nr_page_load();
    assert_eq!(title_opened(), "Untitled");
    leave_title("Spring");
    assert_eq!(file(), "Spring.md", "named on the page");

    std::fs::rename(work.join("Spring.md"), work.join("Summer.md")).expect("renamed");
    nr_columns_refresh();
    nr_page_load();
    let title = title_opened();
    assert_eq!(title, "Summer", "the heading says what the tree does");
    leave_title(&title);
    assert_eq!(file(), "Summer.md", "pressing the heading renames nothing");

    title_opened();
    leave_title("Taken");
    assert_eq!(file(), "Summer.md");
    let notice = nr_drive_work_take();
    assert_eq!(notice.effect, NrEffect::Toast);
    assert!(said(&notice.detail).contains("Taken"), "it says why");
}
