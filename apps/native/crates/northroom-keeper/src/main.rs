//! `northroom-keeper <socket> <columns> <lines> <folder> <program> [arguments…]` starts a
//! keeper that runs the program on a terminal of that size and listens at the socket, and
//! returns once it does (`northroom_keeper`). The app starts it; nobody types it.

use std::process::ExitCode;

fn main() -> ExitCode {
    match northroom_keeper::order::Order::read(std::env::args_os().skip(1)) {
        Some(order) => northroom_keeper::keep::run(&order),
        None => {
            eprintln!(
                "northroom-keeper <socket> <columns> <lines> <folder> <program> [arguments…]"
            );
            ExitCode::from(2)
        }
    }
}
