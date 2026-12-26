//! Keeps a reader's failure to the file it was reading. A panic that crosses into the shell, or
//! ends a thread that draws for every file, costs the person every session in the app or that
//! kind of drawing until it opens again. It does not catch a full stack or endless work, so a
//! reader still bounds how deep and how long it goes.

use std::panic::{catch_unwind, AssertUnwindSafe};

/// What `read` makes of a file; `None` when it panicked, which the log has
/// (`diagnostics`). What `read` changed is thrown away with it: it must hold nothing that
/// others read half changed.
pub fn contained<T>(read: impl FnOnce() -> T) -> Option<T> {
    let made = catch_unwind(AssertUnwindSafe(read)).ok();
    #[cfg(test)]
    if made.is_none() {
        STOPPED.set(STOPPED.get() + 1);
    }
    made
}

#[cfg(test)]
thread_local! {
    /// How many readers panicked on this thread, which `contained` hides from their callers.
    static STOPPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;
