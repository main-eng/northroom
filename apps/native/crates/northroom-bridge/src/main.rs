//! The bridge's program: `northroom-bridge <agent> --keeps-in <folder>` begins a conversation
//! with an agent of the registry's, `northroom-bridge --resumes <id> --keeps-in <folder>`
//! takes one up again, `--sets <option>=<value>` after either starts it with an option of the
//! agent's set, and `--adds <folder>` has the agent work in that folder too (`northroom_bridge`).
//! `northroom-bridge --prepares <agent> --keeps-in <folder>` gets an agent ready with no
//! conversation (`northroom_bridge::prepare`).
//! The agent starts it too, as `northroom-bridge --tools <socket>`, for the app's own tools, and
//! npm as the shell it runs an agent's package through (`northroom_bridge::start::as_npm_shell`),
//! and Codex's adapter as Codex's own program (`northroom_bridge::voice::as_codex`).

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(unix)]
    if let Some(why) = northroom_bridge::start::as_npm_shell(&arguments) {
        eprintln!("the agent could not be started in its folder: {why}");
        std::process::exit(126);
    }
    northroom_bridge::whole_path();
    if let Some(status) = northroom_bridge::voice::as_codex(&arguments) {
        std::process::exit(status);
    }
    if let [flag, socket] = arguments.as_slice() {
        if flag == northroom_bridge::TOOLS {
            std::process::exit(northroom_bridge::tools::serve(socket.as_ref()));
        }
    }
    if let [flag, agent, keeps, folder] = arguments.as_slice() {
        if flag == northroom_bridge::PREPARES && keeps == northroom_bridge::KEEPS_IN {
            let folder = std::path::Path::new(folder);
            std::process::exit(northroom_bridge::preparing::prepare(agent, folder));
        }
    }
    let Some(asked) = northroom_bridge::run::asked(&arguments) else {
        eprintln!(
            "usage: {program} <agent> {keeps} <folder> [{sets} <option>=<value>]... \
             [{adds} <folder>]... | {program} {resumes} <id> {keeps} <folder> \
             [{sets} <option>=<value>]... [{adds} <folder>]... | \
             {program} {prepares} <agent> {keeps} <folder>",
            program = northroom_bridge::PROGRAM,
            keeps = northroom_bridge::KEEPS_IN,
            resumes = northroom_bridge::RESUMES,
            sets = northroom_bridge::SETS,
            adds = northroom_bridge::ADDS,
            prepares = northroom_bridge::PREPARES,
        );
        std::process::exit(2);
    };
    std::process::exit(northroom_bridge::run::run(&asked));
}
