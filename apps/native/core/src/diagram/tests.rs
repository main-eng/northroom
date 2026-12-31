use super::*;
use crate::highlight::Look;

/// Colours a check draws in: a dark theme's, with its data colours.
fn dark() -> Colours {
    let ground = [0x1f, 0x1f, 0x22];
    Colours {
        look: Look::Dark,
        ground,
        surface: [0x16, 0x16, 0x18],
        ink: [0xe8, 0xe8, 0xea],
        muted: [0x9a, 0x9a, 0xa0],
        data: std::array::from_fn(|index| {
            crate::sheets::chart::data_colour(index, Mode::Dark, ground)
        }),
        faces: 0,
        narrow: false,
    }
}

fn light() -> Colours {
    let ground = [0xf2, 0xf2, 0xf3];
    Colours {
        look: Look::Light,
        ground,
        surface: [0xff, 0xff, 0xfe],
        ink: [0x1c, 0x1c, 0x1e],
        muted: [0x6b, 0x6b, 0x70],
        data: std::array::from_fn(|index| {
            crate::sheets::chart::data_colour(index, Mode::Light, ground)
        }),
        faces: 0,
        narrow: false,
    }
}

/// What `source` comes to in `colours` once it is made.
fn made(source: &str, colours: Colours) -> Drawn {
    let asked = drawn(source, colours);
    if asked != Drawn::Waiting {
        return asked;
    }
    settle();
    drawn(source, colours)
}

#[test]
fn a_fence_names_mermaid_by_its_first_word_and_a_file_by_its_extension() {
    assert!(names_mermaid("mermaid"));
    assert!(names_mermaid("mermaid title=\"Flow\""));
    assert!(names_mermaid("mermaid,ignore"));
    assert!(!names_mermaid("mermaidjs"));
    assert!(!names_mermaid("rust"));
    let file = |name: &str| is_diagram_file(std::path::Path::new(name));
    assert!(file("flow.mmd") && file("Flow.MERMAID"));
    assert!(!file("flow.md") && !file("mmd"));
}

#[test]
fn a_devices_ground_and_words_give_a_diagram_its_other_colours() {
    let ratio = |a, b| {
        crate::theme::contrast_ratio(
            crate::theme::srgb8_to_oklch(a),
            crate::theme::srgb8_to_oklch(b),
        )
    };
    let night = Colours::on([0x2c, 0x2c, 0x2e], [0xff; 3]);
    assert_eq!(night.look, Look::Dark);
    assert!(
        night.surface < night.ground,
        "a box is darker than its ground"
    );
    let day = Colours::on([0xf2, 0xf2, 0xf7], [0; 3]);
    assert_eq!(day.look, Look::Light);
    assert!(day.surface > day.ground, "a box is lighter than its ground");
    // Words that only just read keep their quieter ones readable.
    let faint = Colours::on([0xff; 3], [0x70, 0x70, 0x70]);
    for colours in [night, day, faint] {
        assert!(ratio(colours.muted, colours.ground) >= QUIET_CONTRAST);
        assert!(ratio(colours.ink, colours.surface) >= QUIET_CONTRAST);
    }
}

#[test]
fn the_reason_a_diagram_is_not_drawn_is_one_line_cut_to_a_whole_word() {
    assert_eq!(
        one_line("\n  Parse error on line 2:\nA-->\n---^"),
        "Parse error on line 2:"
    );
    let long = "word ".repeat(60);
    let line = one_line(&long);
    assert!(line.ends_with("word…"), "{line}");
    assert!(line.chars().count() <= WHY_MOST_CHARS + 1);
}

#[test]
fn a_drawing_is_the_size_its_view_box_says() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-8 -8 120.5 64" width="100%">"#;
    assert_eq!(size_of(svg), Some((120.5, 64.0)));
    assert_eq!(size_of(r#"<svg viewBox="0 0 0 10">"#), None);
    assert_eq!(size_of("<svg width=\"10\">"), None);
}

#[test]
fn a_flowchart_is_drawn_off_the_thread_that_asks_in_the_themes_colours() {
    let source = "flowchart LR\n  Ask[Ask for it] --> Made[Made on its own thread]\n";
    let before = done();
    let asked = made(source, dark());
    let Drawn::Whole(drawing) = asked else {
        panic!("not drawn: {asked:?}");
    };
    assert!(done() > before);
    assert!(drawing.svg.starts_with("<svg"), "{}", &drawing.svg[..80]);
    assert!(drawing.width > drawing.height && drawing.height > 0.0);
    // Its words are there, wrapped as Mermaid wraps them.
    assert!(drawing.svg.contains("Made") && drawing.svg.contains("thread"));
    // Its words are the theme's text colour, and its faces the ones the shell gives the app's.
    assert!(drawing.svg.to_uppercase().contains("#E8E8EA"));
    assert!(drawing.svg.contains("sans-serif"));
    // Asked again, it is the same drawing, which the shell finds by its key.
    assert_eq!(drawn(source, dark()), Drawn::Whole(drawing.clone()));
    assert_eq!(picture(drawing.key), Some(drawing.clone()));
    // In another theme it is another drawing.
    let asked = made(source, light());
    let Drawn::Whole(lit) = asked else {
        panic!("not drawn in light: {asked:?}");
    };
    assert_ne!(lit.key, drawing.key);
    assert!(lit.svg.to_uppercase().contains("#1C1C1E"));
}

#[test]
fn a_diagram_for_a_narrow_screen_is_laid_out_narrower_with_the_same_words() {
    let source =
        "flowchart LR\n  Ask[Ask for the drawing] --> Made[Made here] --> Shown[Shown there]\n";
    let narrow = Colours {
        narrow: true,
        ..dark()
    };
    let (Drawn::Whole(wide), Drawn::Whole(drawn)) = (made(source, dark()), made(source, narrow))
    else {
        panic!("not drawn");
    };
    assert!(
        drawn.width < wide.width * 0.8,
        "{} of {}",
        drawn.width,
        wide.width
    );
    assert!(drawn.svg.contains("Shown") && drawn.svg.contains("drawing"));
}

#[test]
fn a_sequence_diagram_and_the_common_kinds_are_drawn() {
    let sources = [
        "sequenceDiagram\n  Alice->>John: Hello John\n  John-->>Alice: Great!\n  Alice-)John: See you later!\n",
        "classDiagram\n  class Shape {\n    <<interface>>\n    draw()\n  }\n",
        "stateDiagram-v2\n  [*] --> Still\n  Still --> [*]\n",
        "erDiagram\n  CUSTOMER ||--o{ ORDER : places\n",
        "gantt\n  dateFormat YYYY-MM-DD\n  section A\n  Task :a1, 2026-01-01, 3d\n",
        "pie title Pets\n  \"Dogs\" : 3\n  \"Cats\" : 1\n",
        "mindmap\n  root((Idea))\n    One\n    Two\n",
        "timeline\n  2025 : Beta\n  2026 : Launch\n",
    ];
    for source in sources {
        let asked = made(source, light());
        assert!(matches!(asked, Drawn::Whole(_)), "{source}: {asked:?}");
    }
    let Drawn::Whole(sequence) = made(sources[0], light()) else {
        panic!("not drawn");
    };
    assert!(sequence.svg.contains("See you later!"));
}

#[test]
fn a_diagram_that_names_a_mermaid_theme_keeps_the_apps_colours() {
    let source = "%%{init: {'theme':'forest'}}%%\nflowchart TD\n  A[Forest] --> B[Still ours]\n";
    let asked = made(source, dark());
    let Drawn::Whole(drawing) = asked else {
        panic!("not drawn: {asked:?}");
    };
    assert!(drawing.svg.to_uppercase().contains("#E8E8EA"));
}

#[test]
fn a_diagram_that_cannot_be_read_says_why_in_one_line() {
    let refused = made("flowchart TD\n  A --> \n  B -->-->-- C(((\n", dark());
    let Drawn::Refused(why) = refused else {
        panic!("drawn: {refused:?}");
    };
    assert!(!why.is_empty() && !why.contains('\n'), "{why}");
    let long = format!(
        "flowchart TD\n{}",
        "  A --> B\n".repeat(SOURCE_MOST_BYTES / 9)
    );
    assert_eq!(
        drawn(&long, dark()),
        Drawn::Refused(Arc::from(super::drawings::TOO_LONG))
    );
}

#[cfg(unix)]
#[test]
fn a_pipe_named_as_a_diagram_file_is_not_opened() {
    let folder = tempfile::tempdir().expect("a folder");
    let pipe = folder.path().join("waits.mmd");
    let named = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).expect("a path");
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(named.as_ptr(), 0o600) }, 0);
    // Opened, it would wait for a writer that never comes.
    assert!(is_diagram_file(&pipe));
    assert_eq!(file_picture(&pipe), None);
}
