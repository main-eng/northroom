//! The real host, in folders of its own: it serves while the app is not open, gives way when told,
//! and is back once the app has gone, which on Windows it sees to itself (`remote::host::stay`).

use northroom_core::remote::host::{stop_host, Holder, Serving, Who};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// A computer's folders, which are gone with what runs in them once this is.
struct Computer(PathBuf);

impl Computer {
    fn new(name: &str) -> Self {
        // Short, since a socket's path has little room.
        let folder = match cfg!(windows) {
            true => std::env::temp_dir(),
            false => PathBuf::from("/tmp"),
        };
        let folder = folder.join(format!("nrh-{name}-{}", std::process::id()));
        for inner in ["drive", "support", "metadata"] {
            std::fs::create_dir_all(folder.join(inner)).expect("a folder");
        }
        Self(folder)
    }

    fn support(&self) -> PathBuf {
        self.0.join("support")
    }

    fn host(&self, word: &str) -> Child {
        Command::new(env!("CARGO_BIN_EXE_northroom-host"))
            .arg(word)
            .env("NR_WORKSPACE", self.0.join("drive"))
            .env("NR_SUPPORT", self.support())
            .env("NR_METADATA", self.0.join("metadata"))
            .stdin(Stdio::null())
            .spawn()
            .expect("the host starts")
    }

    /// The host that serves, once one does.
    fn served(&self) -> Holder {
        until("a host serves", || Serving::holder(&self.support()))
    }

    /// Says the app is open, as it does (`app_is_open`), until this is dropped.
    fn app_opens(&self) -> File {
        let mut options = File::options();
        options.read(true).write(true).create(true).truncate(false);
        let app = options.open(self.support().join("app-open.lock"));
        let app = app.expect("the app's lock");
        app.try_lock_shared().expect("nobody else has it");
        app
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = self.host("stop").wait();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn until<T>(what: &str, seen: impl Fn() -> Option<T>) -> T {
    let began = Instant::now();
    loop {
        if let Some(seen) = seen() {
            return seen;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ends(mut program: Child) -> ExitStatus {
    let program = std::cell::RefCell::new(&mut program);
    until("it ends", || {
        program.borrow_mut().try_wait().expect("asked")
    })
}

fn serves(support: &Path) -> bool {
    Serving::holder(support).is_some()
}

#[test]
fn a_host_serves_until_it_is_told_to_stop_and_a_second_leaves_it_to_the_first() {
    let computer = Computer::new("one");
    let host = computer.host("serve");
    let served = computer.served();
    assert_eq!(served.who, Who::Host);
    assert_eq!(served.process, host.id().cast_signed());
    assert!(ends(computer.host("serve")).success());
    assert_eq!(computer.served(), served);
    assert!(ends(computer.host("stop")).success());
    assert!(ends(host).success());
    assert!(!serves(&computer.support()));
}

#[test]
fn a_host_that_stays_serves_whenever_the_app_is_not_open() {
    let computer = Computer::new("stay");
    let support = computer.support();
    let app = computer.app_opens();
    let mut stays = computer.host("stay");
    std::thread::sleep(Duration::from_secs(1));
    assert!(!serves(&support), "the app is open");
    drop(app);
    let first = computer.served();
    assert_eq!(first.who, Who::Host);
    // The app opens again, and has the host stop (`app_takes_over`).
    let app = computer.app_opens();
    assert!(stop_host(&support));
    std::thread::sleep(Duration::from_secs(1));
    assert!(!serves(&support), "the app is open");
    drop(app);
    if cfg!(unix) {
        // It was the host itself by then, and the system starts it again.
        assert!(ends(stays).success());
        stays = computer.host("stay");
    }
    assert_ne!(computer.served().process, first.process);
    // Told to stop, it leaves nothing behind that would hold its files.
    assert!(ends(computer.host("stop")).success());
    assert!(ends(stays).success());
    assert!(!serves(&support));
}
