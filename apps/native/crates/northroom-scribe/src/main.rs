//! The scribe's program: `northroom-scribe --keeps-in <folder>` hears what the app gives it
//! on its input and reports the words on its output (`northroom_scribe`).

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some(keeps_in) = northroom_scribe::run::asked(&arguments) else {
        eprintln!(
            "usage: {} {} <folder>",
            northroom_scribe::PROGRAM,
            northroom_scribe::KEEPS_IN,
        );
        std::process::exit(2);
    };
    std::process::exit(northroom_scribe::run::run(&keeps_in));
}
