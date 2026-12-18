//! Opt-in release measurement of the core work behind the sidebar. The drive is disposable.
//! Run separately from the ordinary checks, as described in apps/native/README.md.

use northroom_core::{columns::Columns, workspace::Workspace};
use std::fs;
use std::time::Instant;

#[test]
#[ignore = "times a large folder and a batch of editor saves"]
fn large_folder() {
    let root = tempfile::tempdir().expect("drive");
    let metadata = tempfile::tempdir().expect("metadata");
    let folder = root.path().join("Files");
    fs::create_dir(&folder).expect("folder");
    for i in 0..2000 {
        fs::write(folder.join(format!("{i:04}.txt")), "first").expect("file");
    }
    let drive = Workspace::open(root.path(), metadata.path()).expect("open");
    let mut columns = Columns::open(drive).expect("columns");
    let files = columns.list_rows()[0].entry.id.clone();
    columns.toggle_expanded(&files);
    let rows = columns.list_rows();
    columns.show_list(&rows);
    assert_eq!(rows.len(), 2001);

    let start = Instant::now();
    for (row, expected) in rows.iter().enumerate().take(21).skip(1) {
        columns.set_rows(&[row]).expect("select");
        assert_eq!(columns.opened().expect("opened").id, expected.entry.id);
    }
    println!("20 selections: {:?}", start.elapsed());
    let start = Instant::now();
    for _ in 0..5 {
        columns.refresh().expect("refresh");
        let fresh = columns.list_rows();
        columns.show_list(&fresh);
    }
    println!("5 refreshes and redraws: {:?}", start.elapsed());

    for i in 0..40 {
        let staged = folder.join("staged");
        fs::write(&staged, "second").expect("stage");
        fs::rename(staged, folder.join(format!("{i:04}.txt"))).expect("replace");
    }
    let start = Instant::now();
    columns.refresh().expect("refresh");
    let after = columns.list_rows();
    columns.show_list(&after);
    println!(
        "refresh and redraw after 40 replacements: {:?}",
        start.elapsed()
    );
    assert_eq!(after.len(), rows.len());
    for (before, now) in rows.iter().zip(after.iter()) {
        assert_eq!(before.entry.id, now.entry.id);
    }
}
