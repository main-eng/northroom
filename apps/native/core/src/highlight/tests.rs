use super::*;
use serde::Deserialize;

/// shiki's answers for each sample, recorded in JavaScriptCore by the highlighter the app ran
/// before this one, as `{ extension, code, answer }`. `answer` is null where the file stayed
/// plain.
const FIXTURES: &str = include_str!("../highlight_fixtures.json");

/// shiki's answers for more samples in both looks, recorded by `scripts/syntax/record.ts`, as
/// `{ language, look, code, answer }`.
const RECORDED: &str = include_str!("recorded.json");

#[derive(Deserialize)]
struct Fixture {
    extension: String,
    code: String,
    answer: Option<String>,
}

#[derive(Deserialize)]
struct Recorded {
    language: String,
    look: String,
    code: String,
    answer: String,
}

/// shiki's answer: the theme's text colour and each line's tokens as `[text, colour, style]`.
#[derive(Deserialize)]
struct Answer {
    fg: String,
    lines: Vec<Vec<(String, String, u32)>>,
}

/// shiki's answer as runs, as the app read it: each token in its colour, or the theme's text
/// colour where it gives none, with its style bits.
fn answer_runs(answer: &str) -> Vec<Run> {
    let answer: Answer = serde_json::from_str(answer).expect("shiki's answer");
    let foreground = rgba(&answer.fg);
    let mut runs = Vec::new();
    for (index, line) in answer.lines.iter().enumerate() {
        if index > 0 {
            runs.push(Run::line_break());
        }
        runs.extend(line.iter().map(|(text, color, style)| Run {
            text: text.clone(),
            color: rgba(color).or(foreground),
            italic: style & 1 != 0,
            bold: style & 2 != 0,
            underline: style & 4 != 0,
            strikethrough: style & 8 != 0,
        }));
    }
    runs
}

fn fixtures() -> Vec<Fixture> {
    serde_json::from_str(FIXTURES).expect("fixtures")
}

fn recorded() -> Vec<Recorded> {
    serde_json::from_str(RECORDED).expect("recorded answers")
}

/// Where `ours` and `theirs` first part, for a failure's message.
fn first_difference(ours: &[Run], theirs: &[Run]) -> String {
    let at = ours
        .iter()
        .zip(theirs)
        .position(|(one, other)| one != other);
    let at = at.unwrap_or(ours.len().min(theirs.len()));
    format!(
        "run {at}: ours {:?}, shiki's {:?} ({} runs against {})",
        ours.get(at),
        theirs.get(at),
        ours.len(),
        theirs.len()
    )
}

#[test]
fn every_fixture_is_coloured_as_shiki_coloured_it_letter_for_letter() {
    let fixtures = fixtures();
    assert!(fixtures.len() >= 10);
    for fixture in fixtures {
        let ours =
            language(&fixture.extension).and_then(|name| colour(&fixture.code, name, Look::Dark));
        match fixture.answer {
            None => assert_eq!(ours, None, "{} stays plain", fixture.extension),
            Some(answer) => {
                let theirs = answer_runs(&answer);
                let ours = ours.expect("coloured");
                assert!(
                    ours == theirs,
                    "{}: {}",
                    fixture.extension,
                    first_difference(&ours, &theirs)
                );
            }
        }
    }
}

#[test]
fn every_recorded_sample_is_coloured_as_shiki_coloured_it_in_both_looks() {
    let samples = recorded();
    assert!(samples.len() >= 28);
    for sample in samples {
        let look = match sample.look.as_str() {
            "dark" => Look::Dark,
            _ => Look::Light,
        };
        let name = language(&sample.language).expect("a grammar");
        let ours = colour(&sample.code, name, look).expect("coloured");
        let theirs = answer_runs(&sample.answer);
        assert!(
            ours == theirs,
            "{} ({}): {}",
            sample.language,
            sample.look,
            first_difference(&ours, &theirs)
        );
    }
}

#[test]
fn a_file_takes_the_grammar_its_extension_or_a_code_block_names() {
    assert_eq!(language("rs"), Some("rust"));
    assert_eq!(language("ts"), Some("typescript"));
    assert_eq!(language("tsx"), Some("tsx"));
    assert_eq!(language("yml"), Some("yaml"));
    assert_eq!(language("golang"), Some("go"));
    assert_eq!(language("jsonc"), Some("json"));
    assert_eq!(language(" TS "), Some("typescript"));
    assert_eq!(language("Markdown"), Some("markdown"));
    assert_eq!(language("sh"), Some("bash"));
    assert_eq!(language("console"), Some("bash"));
    for (name, _, _) in GRAMMARS {
        assert_eq!(language(name), Some(name));
    }
    assert_eq!(language("txt"), None);
    assert_eq!(language("diff"), None);
    assert_eq!(language(""), None);
}

#[test]
fn each_grammar_reads_and_is_the_scope_it_is_listed_as() {
    for (name, scope, json) in GRAMMARS {
        let read = raw::parse_grammar(json).expect(name);
        assert_eq!(read.scope_name, scope, "{name}");
        assert!(raw_grammar(scope).is_some(), "{name}");
    }
    for look in [Look::Dark, Look::Light] {
        theme::parse_theme(look.json()).expect("a theme");
    }
}

#[test]
fn text_past_100000_characters_stays_plain() {
    assert!(colour(&"a".repeat(100_000), "typescript", Look::Dark).is_some());
    assert!(colour(&"a".repeat(100_001), "typescript", Look::Dark).is_none());
    // Counted in UTF-16 units: a character outside the BMP counts as two.
    assert!(colour(&"😀".repeat(50_000), "typescript", Look::Dark).is_some());
    assert!(colour(
        &format!("{}a", "😀".repeat(50_000)),
        "typescript",
        Look::Dark
    )
    .is_none());
}

#[test]
fn an_empty_text_is_no_runs_and_lines_are_joined_by_their_own_runs() {
    assert_eq!(colour("", "rust", Look::Dark), Some(vec![]));
    let runs = colour("a\r\n\nb", "rust", Look::Dark).expect("coloured");
    let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(texts, ["a", "\n", "\n", "b"]);
    assert!(runs[1].color.is_none() && runs[0].color.is_some());
}

#[test]
fn a_colour_that_reads_on_its_ground_stays_and_one_that_does_not_is_moved() {
    // github-dark-default's comment on its own ground reads as it is.
    assert_eq!(
        on_ground([0x8B, 0x94, 0x9E, 0xFF], [0x0D, 0x11, 0x17]),
        [0x8B, 0x94, 0x9E]
    );
    // The same grey on a light ground is darkened until it reads at 4.5:1.
    let moved = on_ground([0x8B, 0x94, 0x9E, 0xFF], [0xFF, 0xFF, 0xFF]);
    let ratio = |one: [u8; 3], other: [u8; 3]| {
        crate::theme::contrast_ratio(
            crate::theme::srgb8_to_oklch(one),
            crate::theme::srgb8_to_oklch(other),
        )
    };
    assert!(ratio(moved, [0xFF, 0xFF, 0xFF]) >= 4.5);
    assert!(moved[0] < 0x8B);
    // A colour half seen is laid over its ground first.
    assert_eq!(
        on_ground([0xFF, 0xFF, 0xFF, 0x80], [0x00, 0x00, 0x00]),
        [0x80, 0x80, 0x80]
    );
}

#[test]
fn colours_are_three_four_six_or_eight_hex_digits() {
    assert_eq!(rgba("#E6EDF3"), Some([0xE6, 0xED, 0xF3, 0xFF]));
    assert_eq!(rgba("e6edf3"), Some([0xE6, 0xED, 0xF3, 0xFF]));
    assert_eq!(rgba("#e6edf380"), Some([0xE6, 0xED, 0xF3, 0x80]));
    assert_eq!(rgba("#fff"), Some([0xFF, 0xFF, 0xFF, 0xFF]));
    assert_eq!(rgba("#f008"), Some([0xFF, 0x00, 0x00, 0x88]));
    assert_eq!(rgba("#e6edf3f"), None);
    assert_eq!(rgba("#+6edf3"), None);
    assert_eq!(rgba("#éédf3"), None);
    assert_eq!(rgba(""), None);
}

/// A wider comparison, run by hand: every file `scripts/syntax/record.ts --files … --out <path>`
/// recorded, coloured here and compared with shiki's answer. Prints each file that differs and
/// fails if any does.
#[test]
#[ignore = "run by hand with NR_HIGHLIGHT_RECORDED"]
fn recorded_files() {
    #[derive(Deserialize)]
    struct File {
        path: String,
        #[serde(flatten)]
        recorded: Recorded,
    }
    let path = std::env::var("NR_HIGHLIGHT_RECORDED").expect("NR_HIGHLIGHT_RECORDED");
    let files: Vec<File> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("files");
    let mut differ = 0;
    let (mut spent, mut bytes) = (std::time::Duration::ZERO, 0);
    for file in &files {
        let look = if file.recorded.look == "dark" {
            Look::Dark
        } else {
            Look::Light
        };
        let name = language(&file.recorded.language).expect("a grammar");
        let started = Instant::now();
        let ours = colour(&file.recorded.code, name, look).unwrap_or_default();
        spent += started.elapsed();
        bytes += file.recorded.code.len();
        let theirs = answer_runs(&file.recorded.answer);
        if ours != theirs {
            differ += 1;
            println!(
                "{} ({}): {}",
                file.path,
                file.recorded.look,
                first_difference(&ours, &theirs)
            );
        }
    }
    println!("{differ} of {} differ", files.len());
    let rate = bytes as f64 / spent.as_secs_f64() / 1e6;
    println!("coloured {bytes} bytes in {spent:?}: {rate:.1} MB a second");
    assert_eq!(differ, 0);
}
