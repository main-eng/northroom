//! Getting the agents a person picked ready while they answer the rest: for each a bridge of its
//! own (`northroom_bridge::prepare`), which fetches what the agent needs, starts it and signs the
//! person in when they ask. They need nothing installed and no terminal.

use crate::terminal::agent::Agent;
use crate::Relock;
use northroom_bridge::prepare::{Stands, SIGN_IN};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

/// What the bridges are started with.
#[derive(Clone, Debug)]
pub struct Place {
    /// The bridge's program.
    pub program: PathBuf,
    /// The folder it keeps its files in.
    pub keeps_in: PathBuf,
    /// What the person's shell gives every program (`sessions::start::Found::environment`).
    pub environment: Vec<(String, String)>,
}

/// An agent being got ready. Dropped, its bridge ends, and with it everything the bridge started.
#[derive(Debug)]
pub struct Preparing {
    pub agent: Agent,
    place: Place,
    run: Run,
    /// It once stood signed out, so ready says the person signed in.
    pub signs_in: bool,
}

/// One start of the bridge. What it says goes into its own `State`, so an earlier start's last
/// words are never taken for a later one's.
#[derive(Debug)]
struct Run {
    state: Arc<Mutex<State>>,
}

#[derive(Debug)]
struct State {
    stands: Stands,
    /// How the bridge is told things: gone once it is told nothing more.
    orders: Option<ChildStdin>,
    /// The person asked to sign in before the agent stood ready to be asked.
    asked: bool,
    /// The first run is over (`Preparing::leave`): what is on its way arrives, and the bridge ends
    /// where it would wait for the person.
    left: bool,
}

impl Preparing {
    /// Starts getting `agent` ready.
    pub fn start(agent: Agent, place: &Place) -> Self {
        Self {
            agent,
            run: Run::start(agent, place, false),
            place: place.clone(),
            signs_in: false,
        }
    }

    /// How it stands now.
    pub fn stands(&mut self) -> Stands {
        let state = self.run.state.relock();
        let stands = state.stands.clone();
        self.signs_in |= matches!(stands, Stands::SignedOut { .. } | Stands::SigningIn { .. });
        stands
    }

    /// Has it started in `place` the next time it is: what the person's shell gives a program came
    /// to be known after it was first.
    pub fn tries_in(&mut self, place: &Place) {
        self.place = place.clone();
    }

    pub fn is_ready(&self) -> bool {
        self.run.state.relock().stands == Stands::Ready
    }

    /// The person pressed its row: they are signed in where it waits for that, and one that could
    /// not be got ready is tried again. Pressed once more while their browser is open, it opens
    /// anew: they may have closed the page, and the agent would go on waiting for it.
    pub fn press(&mut self) {
        let stands = self.stands();
        match stands {
            Stands::SignedOut { .. } => self.run.state.relock().sign_in(),
            Stands::SigningIn { .. } => self.run = Run::start(self.agent, &self.place, true),
            Stands::Failed(_) => {
                self.run = Run::start(self.agent, &self.place, self.signs_in);
            }
            Stands::Getting(_) | Stands::Ready => {}
        }
    }

    /// The first run is over. What is being fetched is, for the agent's first session to find, and
    /// a sign-in the person began is finished; one they left signed out ends here, and asks them
    /// in that session.
    pub fn leave(self) {
        let mut state = self.run.state.relock();
        state.left = true;
        state.ends_if_waiting();
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let mut state = self.state.relock();
        if !state.left {
            // Its input closed, the bridge ends with all it started.
            state.orders = None;
        }
    }
}

impl Run {
    fn start(agent: Agent, place: &Place, asked: bool) -> Self {
        let state = Arc::new(Mutex::new(State {
            stands: match asked {
                true => Stands::SigningIn { said: None },
                false => Stands::Getting(None),
            },
            orders: None,
            asked,
            left: false,
        }));
        match spawned(agent, place) {
            Ok(mut child) => {
                state.relock().orders = child.stdin.take();
                let heard = Arc::clone(&state);
                std::thread::spawn(move || listen(child, &heard));
            }
            Err(why) => state.relock().stands = Stands::Failed(why),
        }
        Self { state }
    }
}

fn spawned(agent: Agent, place: &Place) -> Result<Child, String> {
    let failed = || format!("{} can’t be started here.", agent.label());
    let named = agent.bridged().ok_or_else(failed)?;
    std::fs::create_dir_all(&place.keeps_in).map_err(|error| error.to_string())?;
    let mut bridge = Command::new(&place.program);
    // It draws nothing. Windows would open a window for a program of a terminal, and what the
    // bridge starts goes into the one it has.
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut bridge, CREATE_NO_WINDOW);
    }
    bridge
        .args([
            northroom_bridge::PREPARES,
            named,
            northroom_bridge::KEEPS_IN,
        ])
        .arg(&place.keeps_in)
        .env_clear()
        .envs(place.environment.iter().cloned())
        .current_dir(&place.keeps_in)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("{} ({error})", failed()))
}

/// Takes what the bridge says until it has said its last, then waits for it to end.
fn listen(mut child: Child, state: &Mutex<State>) {
    if let Some(said) = child.stdout.take() {
        for line in BufReader::new(said).lines().map_while(Result::ok) {
            if let Some(stands) = Stands::read(&line) {
                state.relock().hears(stands);
                crate::notify_changed();
            }
        }
    }
    let _ = child.wait();
    let mut state = state.relock();
    state.orders = None;
    if !state.stands.is_last() {
        state.stands = Stands::Failed("It ended before it was ready.".to_owned());
        drop(state);
        crate::notify_changed();
    }
}

impl State {
    /// Takes how the bridge says the agent `stands`. A sign-in asked for already is begun as soon
    /// as it can be, and until then nothing else is said of it.
    fn hears(&mut self, stands: Stands) {
        if !self.asked {
            self.stands = stands;
            self.ends_if_waiting();
            return;
        }
        match stands {
            Stands::Getting(_) => {}
            Stands::SignedOut { why: None } => self.sign_in(),
            stands => {
                self.asked = false;
                self.stands = stands;
            }
        }
    }

    fn ends_if_waiting(&mut self) {
        if self.left && matches!(self.stands, Stands::SignedOut { .. }) {
            self.orders = None;
        }
    }

    fn sign_in(&mut self) {
        self.stands = Stands::SigningIn { said: None };
        self.asked = false;
        if let Some(orders) = &mut self.orders {
            // A bridge that has gone says so by ending.
            let _ = writeln!(orders, "{SIGN_IN}").and_then(|()| orders.flush());
        }
    }
}

/// Whether the agent is known by `keeps_in` to begin with a free model that learns from what it is
/// sent (`northroom_bridge::next::Next::learns`).
pub fn learns(agent: Agent, keeps_in: &Path) -> bool {
    let named = agent.bridged();
    named.is_some_and(|named| northroom_bridge::next::read(keeps_in, named).learns())
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A bridge that runs `script`, started in a folder of its own.
    pub(in crate::first_run) fn place(folder: &Path, script: &str) -> Place {
        let program = folder.join("bridge");
        // Written by a program of its own. Were it open here, what another test starts at that
        // moment would hold it too, and Linux runs no file that is held to be written.
        let written = Command::new("/bin/sh")
            .args([
                "-c",
                r#"printf '#!/bin/sh\n%s\n' "$1" > "$0" && chmod 755 "$0""#,
            ])
            .arg(&program)
            .arg(script)
            .status()
            .expect("a shell");
        assert!(written.success(), "the bridge");
        Place {
            program,
            keeps_in: folder.join("kept"),
            environment: vec![
                ("PATH".to_owned(), "/usr/bin:/bin".to_owned()),
                ("THEIRS".to_owned(), "a proxy".to_owned()),
            ],
        }
    }

    fn until(preparing: &mut Preparing, stands: &Stands) {
        let began = Instant::now();
        while preparing.stands() != *stands {
            let now = preparing.stands();
            assert!(began.elapsed() < Duration::from_secs(10), "{now:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_person_is_signed_in_as_they_ask_and_the_bridge_ends_with_them() {
        let folder = tempfile::tempdir().expect("folder");
        let place = place(
            folder.path(),
            r#"echo "$1 $2 $3 $THEIRS" > ../said
            echo '{"getting": 40}'
            echo 'what a profile prints'
            echo '{"signed-out": null}'
            read -r order; echo "$order" >> ../said
            echo '{"ready": true}'"#,
        );
        let mut preparing = Preparing::start(Agent::Codex, &place);
        until(&mut preparing, &Stands::SignedOut { why: None });
        assert!(!preparing.is_ready());
        preparing.press();
        until(&mut preparing, &Stands::Ready);
        assert!(preparing.is_ready() && preparing.signs_in);
        let said = std::fs::read_to_string(folder.path().join("said")).expect("said");
        assert_eq!(said, "--prepares codex-acp --keeps-in a proxy\nsign-in\n");
        // Ready, a press changes nothing.
        preparing.press();
        assert!(preparing.is_ready());
    }

    #[test]
    fn a_browser_closed_too_soon_is_opened_again() {
        let folder = tempfile::tempdir().expect("folder");
        // The first start waits for a page nobody answers; the second is answered.
        let place = place(
            folder.path(),
            r#"echo '{"getting": null}'; echo '{"signed-out": null}'
            read -r order; echo '{"signing-in": null}'
            if test -e ../again; then echo '{"ready": true}'; else touch ../again; read -r wait; fi"#,
        );
        let mut preparing = Preparing::start(Agent::Claude, &place);
        until(&mut preparing, &Stands::SignedOut { why: None });
        preparing.press();
        let began = Instant::now();
        while !folder.path().join("again").exists() {
            assert!(began.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        preparing.press();
        // It is asked for once: the row never says again that the person is signed out.
        assert_eq!(preparing.stands(), Stands::SigningIn { said: None });
        until(&mut preparing, &Stands::Ready);
    }

    #[test]
    fn one_left_on_its_way_goes_on_and_ends_where_it_would_wait_for_the_person() {
        let folder = tempfile::tempdir().expect("folder");
        let place = place(
            folder.path(),
            r#"echo '{"getting": null}'
            while [ ! -e ../fetched ]; do sleep 0.02; done
            echo '{"signed-out": null}'
            read -r order || touch ../ended"#,
        );
        let mut preparing = Preparing::start(Agent::Codex, &place);
        until(&mut preparing, &Stands::Getting(None));
        let state = Arc::clone(&preparing.run.state);
        preparing.leave();
        assert!(state.relock().orders.is_some());
        std::fs::write(folder.path().join("fetched"), "").expect("fetched");
        let began = Instant::now();
        while !folder.path().join("ended").exists() {
            assert!(began.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn one_started_before_the_shell_answered_is_tried_again_with_what_it_said() {
        let folder = tempfile::tempdir().expect("folder");
        let known = place(
            folder.path(),
            r#"test -n "$THEIRS" && echo '{"ready": true}' && exit 0
            echo '{"failed": "No network."}'; exit 1"#,
        );
        let bare = Place {
            environment: Vec::new(),
            ..known.clone()
        };
        let mut preparing = Preparing::start(Agent::Codex, &bare);
        until(&mut preparing, &Stands::Failed("No network.".to_owned()));
        preparing.tries_in(&known);
        preparing.press();
        until(&mut preparing, &Stands::Ready);
    }

    #[test]
    fn one_that_can_t_be_got_ready_says_so_and_is_tried_again() {
        let folder = tempfile::tempdir().expect("folder");
        let place = place(
            folder.path(),
            r#"test -e ../again && echo '{"ready": true}' && exit 0
            touch ../again; echo '{"failed": "No network."}'; exit 1"#,
        );
        let mut preparing = Preparing::start(Agent::Grok, &place);
        until(&mut preparing, &Stands::Failed("No network.".to_owned()));
        preparing.press();
        until(&mut preparing, &Stands::Ready);
        assert!(!preparing.signs_in);
        // One that says nothing and is gone, and one that isn't there, are failures too.
        let mut gone = Preparing::start(Agent::Grok, &self::place(folder.path(), "exit 0"));
        until(
            &mut gone,
            &Stands::Failed("It ended before it was ready.".to_owned()),
        );
        let missing = Place {
            program: folder.path().join("nothing"),
            ..place
        };
        let mut missing = Preparing::start(Agent::Grok, &missing);
        assert!(matches!(missing.stands(), Stands::Failed(_)));
    }
}
