//! The bridge's program: `northroom-bridge <agent> --keeps-in <folder>` begins a conversation
//! with an agent of the registry's, `northroom-bridge --resumes <id> --keeps-in <folder>`
//! takes one up again, and `--sets <option>=<value>` after either starts it with an option of
//! the agent's set (`northroom_bridge`).

#[cfg(unix)]
fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some(asked) = northroom_bridge::run::asked(&arguments) else {
        eprintln!(
            "usage: {program} <agent> {keeps} <folder> [{sets} <option>=<value>]... | \
             {program} {resumes} <id> {keeps} <folder> [{sets} <option>=<value>]...",
            program = northroom_bridge::PROGRAM,
            keeps = northroom_bridge::KEEPS_IN,
            resumes = northroom_bridge::RESUMES,
            sets = northroom_bridge::SETS,
        );
        std::process::exit(2);
    };
    std::process::exit(northroom_bridge::run::run(&asked));
}

#[cfg(not(unix))]
fn main() {
    eprintln!(
        "{} runs on macOS and Linux only.",
        northroom_bridge::PROGRAM
    );
    std::process::exit(2);
}
