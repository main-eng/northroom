use super::speakable;

fn said(markdown: &str) -> Vec<String> {
    speakable(markdown, "en")
}

fn line(markdown: &str) -> String {
    said(markdown).join(" | ")
}

#[test]
fn what_a_programmer_writes_is_said_as_it_is_spoken() {
    // The sentences every voice was measured on (2026-12-20), and what the rule gives each.
    let probes = [
        ("Open the GPUI window.", "Open the G P U I window."),
        (
            "Run cargo test before you commit.",
            "Run cargo test before you commit.",
        ),
        (
            "It shipped in v1.13.0 last week.",
            "It shipped in version 1 point 13 point 0 last week.",
        ),
        (
            "The adapter is at 0.118.1 now.",
            "The adapter is at 0 point 118 point 1 now.",
        ),
        ("The fix is in client.rs.", "The fix is in client dot R S."),
        ("Read DECISIONS.md first.", "Read DECISIONS dot M D first."),
        (
            "Pass --add-dir to the command.",
            "Pass dash dash add dir to the command.",
        ),
        ("That is ADR-0022.", "That is A D R 22."),
        (
            "It was released on 2026-12-19.",
            "It was released on December 19, 2026.",
        ),
        ("All 1,513 tests pass.", "All 1,513 tests pass."),
        ("It costs $99 a year.", "It costs $99 a year."),
        (
            "The disk has 7.5 GB free.",
            "The disk has 7.5 gigabytes free.",
        ),
        (
            "Usage is at 82% of the limit.",
            "Usage is at 82% of the limit.",
        ),
        ("It is checked by SHA-256.", "It is checked by SHA 256."),
        ("The log is a JSONL file.", "The log is a jason L file."),
        (
            "The helper is northroom-scribe.",
            "The helper is northroom-scribe.",
        ),
        ("It runs on macOS 27.", "It runs on mac O S 27."),
        (
            "Type /mode and press Return.",
            "Type slash mode and press Return.",
        ),
        ("The colour is #3EE6FF.", "The colour is a hex colour."),
        ("It took 0.2 s to load.", "It took 0.2 seconds to load."),
        (
            "The clip is 48 kHz stereo.",
            "The clip is 48 kilohertz stereo.",
        ),
        ("It uses the ONNX Runtime.", "It uses the O N N X Runtime."),
        (
            "Charts inside .xlsx files are drawn.",
            "Charts inside dot X L S X files are drawn.",
        ),
        ("It finished at 11:47 today.", "It finished at 11:47 today."),
        ("The variable is cta_color.", "The variable is cta color."),
        ("Northroom opens the file.", "Northroom opens the file."),
        ("Use the UI/UX notes.", "Use the U I U X notes."),
        (
            "It is 40x faster than real time.",
            "It is 40 times faster than real time.",
        ),
        (
            "The M5 has 16 GB of RAM.",
            "The M5 has 16 gigabytes of RAM.",
        ),
        (
            "Call it with e.g. the --model flag.",
            "Call it with for example, the dash dash model flag.",
        ),
        (
            "It rose 3-4% since Dec 10.",
            "It rose 3 to 4% since December 10.",
        ),
        ("See the README on GitHub.", "See the read me on GitHub."),
        (
            "The CLI prints its version.",
            "The C L I prints its version.",
        ),
        (
            "Kokoro and Parakeet are models.",
            "Kokoro and Parakeet are models.",
        ),
        ("It is ~25 minutes long.", "It is about 25 minutes long."),
        (
            "The codec is not bundled with ffmpeg.",
            "The codec is not bundled with F F M peg.",
        ),
        (
            "Run clippy and rustfmt on the core.",
            "Run clippy and rust format on the core.",
        ),
        (
            "The API key is in the .env file.",
            "The A P I key is in the dot env file.",
        ),
        ("The commit is e5561503d8.", "The commit is."),
        (
            "Press Shift+Tab to change mode.",
            "Press Shift+Tab to change mode.",
        ),
    ];
    for (written, spoken) in probes {
        assert_eq!(line(written), spoken, "{written}");
    }
}

#[test]
fn a_name_is_said_one_way_wherever_it_is_written() {
    let probes = [
        // A path is its last name, and a line after a file's name is not said.
        (
            "See `apps/native/core/src/client.rs:724`.",
            "See client dot R S.",
        ),
        (
            "It is in ~/notes/plan.md (line 3).",
            "It is in plan dot M D (line 3).",
        ),
        (
            "Open Plans/2026-12-20-voices.html.",
            "Open 2026-12-20-voices dot H T M L.",
        ),
        ("The time was 11:47:05.", "The time was 11:47:05."),
        // A hash in brackets leaves nothing of them.
        ("Card 9 is built (892a1cdd7d).", "Card 9 is built."),
        // Words in capitals are words; other capitals are letters, also when there are many.
        ("Do NOT push. It is DONE.", "Do NOT push. It is DONE."),
        (
            "Both APIs take IDs over HTTPS.",
            "Both A P I's take I D's over H T T P S.",
        ),
        (
            "GPUI's window is CLI-only.",
            "G P U I's window is C L I-only.",
        ),
        ("WARNING: read AGENTS.md.", "WARNING: read AGENTS dot M D."),
        // Numbers with their units, and what is not one.
        (
            "It took 1 s, then 250ms, at 60fps.",
            "It took 1 second, then 250 milliseconds, at 60 frames a second.",
        ),
        (
            "Wait 10-15 minutes, about 2x longer.",
            "Wait 10 to 15 minutes, about 2 times longer.",
        ),
        (
            "See #42 and v2 of the plan.",
            "See number 42 and version 2 of the plan.",
        ),
        (
            "Ask on 3 Jan or in May 2027.",
            "Ask on 3 January or in May 2027.",
        ),
        // Commands, skills, flags with a value, and two words joined.
        (
            "Run /release-review or $review.",
            "Run slash release-review or dollar review.",
        ),
        (
            "Pass --code=silent and/or `session/rewind`.",
            "Pass dash dash code equals silent and or session rewind.",
        ),
        (
            "It is /tmp, not /usr/local/bin.",
            "It is slash tmp, not bin.",
        ),
        (
            "Read Cargo.toml and package.json.",
            "Read Cargo dot tomel and package dot jason.",
        ),
        (
            "The file is strings_table.rs.",
            "The file is strings table dot R S.",
        ),
        ("See https://www.example.com/a/b?c=1.", "See example.com."),
    ];
    for (written, spoken) in probes {
        assert_eq!(line(written), spoken, "{written}");
    }
}

#[test]
fn signs_a_voice_has_no_word_for_are_given_one() {
    let probes = [
        (
            "Press ⌥Space, then ⌘K.",
            "Press Option Space, then Command K.",
        ),
        (
            "Settings → Appearance > Themes",
            "Settings, then Appearance, then Themes.",
        ),
        ("Built ✓ · pushed ✗", "Built yes, pushed no."),
        ("One thing — the other…", "One thing, the other."),
        (
            "Done 🎉 and filed in [[garage-business]].",
            "Done and filed in garage-business.",
        ),
        ("Fast & small vs. slow", "Fast and small versus slow."),
    ];
    for (written, spoken) in probes {
        assert_eq!(line(written), spoken, "{written}");
    }
    // What a system voice would take as an order to itself is never given to it.
    assert!(!line("Say [[rate 400]] this").contains("[["));
}

#[test]
fn an_answer_is_said_a_line_for_each_of_its_parts() {
    let answer = "## What changed\n\n\
        The **pencil** shows beside [what you said](https://example.com/x), and\n\
        `Esc` ends it.\n\n\
        - First item\n\
        - Second item, with `code`.\n\
          1. A step inside\n\n\
        > Quoted words\n\n\
        ---\n\n\
        Only one is a good idea:\n\n\
        ```rust\nfn main() {}\n```\n\n\
        | Voice | Download | Memory |\n|---|---|---|\n| Samantha | none | 10 MB |\n\n\
        ![Before](</tmp/before.png>) <br> Done";
    assert_eq!(
        said(answer),
        [
            "What changed.",
            "The pencil shows beside what you said, and Esc ends it.",
            "First item.",
            "Second item, with code.",
            "A step inside.",
            "Quoted words.",
            "Only one is a good idea:",
            "There's a code block here.",
            "A table: Voice, Download, Memory.",
            "Before Done.",
        ]
    );
    // Nothing to say: no lines.
    assert_eq!(said(""), Vec::<String>::new());
    assert_eq!(said("---\n\n***"), Vec::<String>::new());
    // A sentence that ends inside quotes or brackets is not ended again.
    assert_eq!(line("He said \"stop.\""), "He said \"stop.\"");
    assert_eq!(line("Is it done? (Yes!)"), "Is it done? (Yes!)");
}
