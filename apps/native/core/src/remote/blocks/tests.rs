use super::*;
use std::cell::RefCell;

/// A drive of page files in a folder of their own, each named by its id.
struct Drive {
    folder: tempfile::TempDir,
    writes: RefCell<usize>,
    full: bool,
}

impl Drive {
    fn with(name: &str, text: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(name), text).unwrap();
        Self {
            folder,
            writes: RefCell::new(0),
            full: false,
        }
    }

    fn text(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.path().join(name)).unwrap()
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.folder.path().join(name), text).unwrap();
    }
}

impl PageFiles for Drive {
    fn page_path(&self, file: &str) -> Option<PathBuf> {
        let path = self.folder.path().join(file);
        (path.extension()? == "md" && path.is_file()).then_some(path)
    }

    fn write_page(&self, file: &str, text: &str) -> bool {
        *self.writes.borrow_mut() += 1;
        !self.full && std::fs::write(self.folder.path().join(file), text).is_ok()
    }
}

const DEVICE: Key = [7; 32];

fn blocks(sent: &Sent) -> &[Shown] {
    sent.blocks.as_deref().expect("the blocks")
}

fn words(shown: &Shown) -> &Words {
    match &shown.kind {
        ShownKind::Paragraph { words }
        | ShownKind::Heading { words, .. }
        | ShownKind::Bullet { words, .. }
        | ShownKind::Numbered { words, .. }
        | ShownKind::Todo { words, .. }
        | ShownKind::Quote { words } => words,
        other => panic!("no words in {other:?}"),
    }
}

fn typed(block: &str, from: usize, to: usize, text: &str) -> Step {
    Step::Type {
        block: block.into(),
        cell: None,
        from,
        to,
        text: text.into(),
    }
}

#[test]
fn a_block_s_words_show_without_their_marks_and_the_marks_are_runs_over_them() {
    let words = words_of("Plain **bold** and [a link](https://example.com) `code` \\*");
    assert_eq!(words.text, "Plain bold and a link code *");
    let marked: Vec<(usize, usize, bool, Option<&str>, bool)> = words
        .marks
        .iter()
        .map(|mark| {
            (
                mark.from,
                mark.to,
                mark.bold,
                mark.link.as_deref(),
                mark.code,
            )
        })
        .collect();
    assert_eq!(
        marked,
        [
            (6, 10, true, None, false),
            (15, 21, false, Some("https://example.com"), false),
            (22, 26, false, None, true),
        ]
    );
    // A letter past the basic plane counts two, as a text view counts it.
    assert_eq!(words_of("**🙂**").marks[0].to, 2);
}

#[test]
fn shown_offsets_stand_in_the_markdown_inside_the_marks_of_the_letter_before() {
    let raw = "a **bold** b";
    // Typing after "bold" goes inside its marks; after "a " before them.
    assert_eq!(raw_range(raw, 6, 6), (8, 8));
    assert_eq!(raw_range(raw, 2, 2), (2, 2));
    assert_eq!(raw_range(raw, 0, 0), (0, 0));
    // A range covers its letters only.
    assert_eq!(raw_range(raw, 2, 6), (4, 8));
    assert_eq!(raw_range("", 0, 0), (0, 0));
    assert_eq!(shown_offset(raw, 8), 6);
    assert_eq!(shown_offset(raw, 10), 6);
    assert_eq!(shown_offset(raw, 12), 8);
}

#[test]
fn a_page_opens_as_its_blocks_and_typing_writes_only_the_block_typed_in() {
    let file = "# Plan\n\nIntro *as written*.\n\n- one\n-   two (spaced as typed)\n";
    let drive = Drive::with("Plan.md", file);
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Plan.md", None, None, &drive).unwrap();
    assert_eq!((sent.title.as_str(), sent.titled), ("Plan", true));
    let shown = blocks(&sent);
    assert_eq!(words(&shown[0]).text, "Intro as written.");
    assert!(matches!(shown[1].kind, ShownKind::Bullet { indent: 0, .. }));
    let first = shown[0].id.clone();
    let sent = pages
        .edit(
            DEVICE,
            "Plan.md",
            1,
            &[typed(&first, 5, 5, " today,")],
            &drive,
        )
        .unwrap();
    assert_eq!(words(&blocks(&sent)[0]).text, "Intro today, as written.");
    assert_eq!(
        drive.text("Plan.md"),
        "# Plan\n\nIntro today, *as written*.\n\n- one\n-   two (spaced as typed)\n"
    );
    assert_eq!(
        sent.landing,
        Some(Landed {
            block: first,
            at: 12
        })
    );
    assert!(sent.undo && !sent.redo);
}

#[test]
fn typing_at_the_end_of_bold_words_goes_on_in_bold() {
    let drive = Drive::with("Note.md", "Make it **bold**\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Note.md", None, None, &drive).unwrap();
    let id = blocks(&sent)[0].id.clone();
    pages
        .edit(DEVICE, "Note.md", 1, &[typed(&id, 12, 12, "er")], &drive)
        .unwrap();
    assert_eq!(drive.text("Note.md"), "Make it **bolder**\n");
    // Deleting a whole bold word takes its marks with it.
    pages
        .edit(DEVICE, "Note.md", 2, &[typed(&id, 7, 14, "")], &drive)
        .unwrap();
    assert_eq!(drive.text("Note.md"), "Make it\n");
}

#[test]
fn return_goes_on_with_a_list_and_names_the_new_item_as_the_device_did() {
    let drive = Drive::with("List.md", "- [ ] milk and eggs\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "List.md", None, None, &drive).unwrap();
    let id = blocks(&sent)[0].id.clone();
    let steps = [
        Step::Split {
            block: id.clone(),
            from: 4,
            to: 4,
            new: "phone-1".into(),
        },
        typed("phone-1", 0, 5, "bread"),
        Step::Tick {
            block: "phone-1".into(),
        },
    ];
    let sent = pages.edit(DEVICE, "List.md", 1, &steps, &drive).unwrap();
    let shown = blocks(&sent);
    assert_eq!(shown[1].id, "phone-1");
    assert!(matches!(
        &shown[1].kind,
        ShownKind::Todo { checked: true, words, .. } if words.text == "breadeggs"
    ));
    assert_eq!(drive.text("List.md"), "- [ ] milk\n- [x] breadeggs\n");
    // Backspace at an item's start takes it out of the list.
    let steps = [Step::Join {
        block: "phone-1".into(),
    }];
    let sent = pages.edit(DEVICE, "List.md", 2, &steps, &drive).unwrap();
    assert!(matches!(blocks(&sent)[1].kind, ShownKind::Paragraph { .. }));
}

#[test]
fn return_at_a_line_s_start_opens_a_line_above_named_as_the_device_did() {
    let drive = Drive::with("Line.md", "Words\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Line.md", None, None, &drive).unwrap();
    let id = blocks(&sent)[0].id.clone();
    let split = Step::Split {
        block: id.clone(),
        from: 0,
        to: 0,
        new: "phone-2".into(),
    };
    let sent = pages.edit(DEVICE, "Line.md", 1, &[split], &drive).unwrap();
    let ids: Vec<&str> = blocks(&sent)
        .iter()
        .map(|block| block.id.as_str())
        .collect();
    assert_eq!(ids, ["phone-2", id.as_str()]);
    assert_eq!(sent.landing, Some(Landed { block: id, at: 0 }));
}

#[test]
fn a_markdown_prefix_typed_at_a_line_s_start_turns_the_line_as_on_the_computer() {
    let drive = Drive::with("Turn.md", "Title words\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Turn.md", None, None, &drive).unwrap();
    let id = blocks(&sent)[0].id.clone();
    let sent = pages
        .edit(DEVICE, "Turn.md", 1, &[typed(&id, 0, 0, "## ")], &drive)
        .unwrap();
    assert!(matches!(
        &blocks(&sent)[0].kind,
        ShownKind::Heading { level: 2, words } if words.text == "Title words"
    ));
    assert_eq!(sent.landing, Some(Landed { block: id, at: 0 }));
    assert_eq!(drive.text("Turn.md"), "## Title words\n");
}

#[test]
fn a_table_s_cell_is_typed_in_where_it_stands() {
    let drive = Drive::with(
        "Table.md",
        "| Item | Cost |\n| --- | --- |\n| Tea | **3** |\n",
    );
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Table.md", None, None, &drive).unwrap();
    let id = blocks(&sent)[0].id.clone();
    let ShownKind::Table { rows } = &blocks(&sent)[0].kind else {
        panic!("a table");
    };
    assert_eq!(rows[1][1].text, "3");
    let step = Step::Type {
        block: id,
        cell: Some([1, 1]),
        from: 1,
        to: 1,
        text: ".50".into(),
    };
    pages.edit(DEVICE, "Table.md", 1, &[step], &drive).unwrap();
    assert!(drive.text("Table.md").contains("| Tea | **3.50** |"));
}

#[test]
fn what_someone_else_wrote_meanwhile_is_merged_in_and_the_blocks_keep_their_ids() {
    let drive = Drive::with("Work.md", "One\n\nTwo\n\nThree\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Work.md", None, None, &drive).unwrap();
    let ids: Vec<String> = blocks(&sent).iter().map(|block| block.id.clone()).collect();
    // An agent rewrites the last block while the person types in the first.
    drive.write("Work.md", "One\n\nTwo\n\nThree, by the agent\n");
    let sent = pages
        .edit(
            DEVICE,
            "Work.md",
            1,
            &[typed(&ids[0], 3, 3, " typed")],
            &drive,
        )
        .unwrap();
    assert_eq!(
        drive.text("Work.md"),
        "One typed\n\nTwo\n\nThree, by the agent\n"
    );
    let shown = blocks(&sent);
    assert_eq!(
        (shown[0].id.as_str(), shown[1].id.as_str()),
        (ids[0].as_str(), ids[1].as_str())
    );
    // Undo is not across someone else's change.
    assert!(sent.undo);
    let sent = pages
        .look(DEVICE, "Work.md", Some(sent.revision), None, &drive)
        .unwrap();
    assert_eq!(sent.blocks, None, "nothing changed since");
}

#[test]
fn a_change_by_someone_else_is_said_once_and_what_the_device_types_is_none() {
    let drive = Drive::with("Work.md", "One\n\nTwo\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Work.md", None, None, &drive).unwrap();
    let ids: Vec<String> = blocks(&sent).iter().map(|block| block.id.clone()).collect();
    assert!(pages.changed(&DEVICE).is_empty());
    pages
        .edit(DEVICE, "Work.md", 1, &[typed(&ids[0], 3, 3, "!")], &drive)
        .unwrap();
    assert!(pages.changed(&DEVICE).is_empty(), "the device typed it");
    // The agent rewrites the very block the person is typing in: until the device asks, the page
    // stays as it has it, so the words it sends still find their block.
    drive.write("Work.md", "Another beginning\n\nTwo\n");
    assert_eq!(pages.changed(&DEVICE), ["Work.md"]);
    assert!(pages.changed(&DEVICE).is_empty(), "said once");
    pages
        .edit(
            DEVICE,
            "Work.md",
            2,
            &[typed(&ids[0], 4, 4, " more")],
            &drive,
        )
        .unwrap();
    let text = drive.text("Work.md");
    assert!(
        text.contains("Another beginning") && text.contains("One! more"),
        "both are kept: {text}"
    );
    assert!(pages.changed(&DEVICE).is_empty());
    std::fs::remove_file(drive.folder.path().join("Work.md")).unwrap();
    assert_eq!(pages.changed(&DEVICE), ["Work.md"]);
    assert!(pages.changed(&[8; 32]).is_empty(), "another device's");
}

#[test]
fn a_batch_sent_again_after_the_link_came_back_is_not_made_twice() {
    let drive = Drive::with("Again.md", "Hi\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Again.md", None, None, &drive).unwrap();
    let id = blocks(&sent)[0].id.clone();
    let step = [typed(&id, 2, 2, "!")];
    pages.edit(DEVICE, "Again.md", 1, &step, &drive).unwrap();
    pages.edit(DEVICE, "Again.md", 1, &step, &drive).unwrap();
    assert_eq!(drive.text("Again.md"), "Hi!\n");
    assert_eq!(*drive.writes.borrow(), 1);
}

#[test]
fn undo_takes_back_a_batch_at_a_time_and_redo_makes_it_again() {
    let drive = Drive::with("Undo.md", "A\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Undo.md", None, None, &drive).unwrap();
    let id = blocks(&sent)[0].id.clone();
    for (batch, letter) in [(1, "b"), (2, "c"), (3, "d")] {
        let at = batch as usize;
        pages
            .edit(
                DEVICE,
                "Undo.md",
                batch,
                &[typed(&id, at, at, letter)],
                &drive,
            )
            .unwrap();
    }
    assert_eq!(drive.text("Undo.md"), "Abcd\n");
    for batch in 4..=6 {
        pages
            .edit(DEVICE, "Undo.md", batch, &[Step::Undo], &drive)
            .unwrap();
    }
    assert_eq!(drive.text("Undo.md"), "A\n");
    let sent = pages
        .edit(DEVICE, "Undo.md", 7, &[Step::Redo], &drive)
        .unwrap();
    assert_eq!(drive.text("Undo.md"), "Ab\n");
    assert!(sent.undo && sent.redo);
    assert_eq!(
        blocks(&sent)[0].id,
        id,
        "undo keeps the ids the device knows"
    );
}

#[test]
fn a_file_that_is_no_page_of_the_drive_opens_as_none() {
    let drive = Drive::with("notes.txt", "plain");
    let mut pages = Pages::default();
    assert!(matches!(
        pages.look(DEVICE, "notes.txt", None, None, &drive),
        Err(Unread::NoPage)
    ));
    assert!(matches!(
        pages.edit(DEVICE, "gone.md", 1, &[], &drive),
        Err(Unread::NoPage)
    ));
}

#[test]
fn a_device_keeps_a_few_pages_open_and_lets_the_one_left_longest_go() {
    let drive = Drive::with("0.md", "zero\n");
    let mut pages = Pages::default();
    for page in 0..=OPEN_MOST {
        let name = format!("{page}.md");
        drive.write(&name, "words\n");
        pages.look(DEVICE, &name, None, None, &drive).unwrap();
    }
    let open = &pages.open[&DEVICE];
    assert_eq!(open.len(), OPEN_MOST);
    assert!(open.iter().all(|page| page.file != "0.md"));
    pages.close(DEVICE, "1.md");
    assert_eq!(pages.open[&DEVICE].len(), OPEN_MOST - 1);
    pages.forget(&DEVICE);
    assert!(pages.open.is_empty());
}

#[test]
fn steps_and_blocks_read_and_write_as_docs_phone_link_md_says() {
    let steps: Vec<Step> = serde_json::from_str(
        r#"[{"do":"type","block":"a1","from":0,"to":2,"text":"x"},
            {"do":"type","block":"t","cell":[1,0],"from":0,"to":0,"text":"y"},
            {"do":"split","block":"a1","from":1,"to":1,"new":"p1"},
            {"do":"join","block":"p1"},{"do":"tick","block":"a1"},
            {"do":"turn","block":"a1","into":"heading-2"},
            {"do":"indent","block":"a1","out":true},
            {"do":"title","from":0,"to":0,"text":"T"},{"do":"undo"},{"do":"redo"}]"#,
    )
    .unwrap();
    assert_eq!(steps.len(), 10);
    assert_eq!(
        steps[5],
        Step::Turn {
            block: "a1".into(),
            into: Turned::HeadingTwo
        }
    );
    let page = read_page("Doc", "- [x] **Done** it\n\n```rust\nfn main() {}\n```\n");
    let json = serde_json::to_value(shown(&page)).unwrap();
    let id = &page.blocks[0].id;
    assert_eq!(
        json[0],
        serde_json::json!({"id": id, "kind": "todo", "indent": 0, "checked": true,
            "text": "Done it", "marks": [{"from": 0, "to": 4, "bold": true}]})
    );
    assert_eq!(json[1]["kind"], "code");
    assert_eq!(json[1]["language"], "rust");
    assert_eq!(json[1]["text"], "fn main() {}");
}

#[test]
fn a_code_block_comes_in_its_colours_once_the_device_says_what_it_draws_code_on() {
    let drive = Drive::with(
        "Code.md",
        "Run:\n\n```rust,ignore\nfn main() {}\n```\n\n```\nplain\n```\n",
    );
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Code.md", None, None, &drive).unwrap();
    let colours = |sent: &Sent| -> Vec<bool> {
        blocks(sent)
            .iter()
            .filter_map(|block| match &block.kind {
                ShownKind::Code { colours, .. } => Some(colours.is_some()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        colours(&sent),
        [false, false],
        "a device from before is sent none"
    );
    let grounds = crate::remote::colours::Grounds {
        light: "#f2f2f7".to_owned(),
        dark: "#1c1c1e".to_owned(),
    };
    // Grounds it did not say before send every block again, though the page is as it was.
    let sent = pages
        .look(
            DEVICE,
            "Code.md",
            Some(sent.revision),
            Some(grounds.clone()),
            &drive,
        )
        .unwrap();
    assert_eq!(
        colours(&sent),
        [true, false],
        "a fence that names no grammar stays plain"
    );
    let again = pages
        .look(
            DEVICE,
            "Code.md",
            Some(sent.revision),
            Some(grounds),
            &drive,
        )
        .unwrap();
    assert_eq!(again.blocks, None);
}

#[test]
fn typing_in_a_block_someone_else_rewrote_keeps_both_changes() {
    let drive = Drive::with("Work.md", "One\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Work.md", None, None, &drive).unwrap();
    let id = &blocks(&sent)[0].id;
    drive.write("Work.md", "Agent\n");
    let steps = [typed(id, 3, 3, " typed")];
    let sent = pages.edit(DEVICE, "Work.md", 1, &steps, &drive).unwrap();
    assert_eq!(drive.text("Work.md"), "Agent\n\nOne typed\n");
    assert_eq!(&blocks(&sent)[1].id, id);
}

#[test]
fn a_failed_save_leaves_the_batch_to_be_retried_once() {
    let mut drive = Drive::with("Work.md", "Hi\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Work.md", None, None, &drive).unwrap();
    let steps = [typed(&blocks(&sent)[0].id, 2, 2, "!")];
    drive.full = true;
    assert!(pages.edit(DEVICE, "Work.md", 1, &steps, &drive).is_err());
    drive.full = false;
    pages.edit(DEVICE, "Work.md", 1, &steps, &drive).unwrap();
    assert_eq!(drive.text("Work.md"), "Hi!\n");
}

#[test]
fn a_batch_naming_a_block_from_before_a_restart_is_not_acknowledged() {
    let drive = Drive::with("Work.md", "Hi\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Work.md", None, None, &drive).unwrap();
    let steps = [typed(&blocks(&sent)[0].id, 2, 2, "!")];
    let mut restarted = Pages::default();
    assert!(restarted
        .edit(DEVICE, "Work.md", 1, &steps, &drive)
        .is_err());
}

#[test]
fn a_fresh_page_accepts_the_phones_next_batch_after_a_restart() {
    let mut drive = Drive::with("Work.md", "Hi\n");
    let mut pages = Pages::default();
    let sent = pages.look(DEVICE, "Work.md", None, None, &drive).unwrap();
    let steps = [typed(&blocks(&sent)[0].id, 2, 2, "!")];
    drive.full = true;
    assert!(pages.edit(DEVICE, "Work.md", 2, &steps, &drive).is_err());
    drive.full = false;
    assert!(pages.edit(DEVICE, "Work.md", 3, &steps, &drive).is_err());
    pages.edit(DEVICE, "Work.md", 2, &steps, &drive).unwrap();
    assert_eq!(drive.text("Work.md"), "Hi!\n");
}

#[test]
fn replaying_a_title_change_after_a_restart_does_not_insert_it_twice() {
    let drive = Drive::with("Work.md", "# Hi\n\nBody\n");
    let mut pages = Pages::default();
    pages.look(DEVICE, "Work.md", None, None, &drive).unwrap();
    let steps = [Step::Title {
        from: 2,
        to: 2,
        text: "!".into(),
    }];
    pages.edit(DEVICE, "Work.md", 2, &steps, &drive).unwrap();
    let mut restarted = Pages::default();
    let replay = restarted.edit(DEVICE, "Work.md", 2, &steps, &drive);
    assert_eq!(drive.text("Work.md"), "# Hi!\n\nBody\n");
    assert!(replay.is_err());
}
