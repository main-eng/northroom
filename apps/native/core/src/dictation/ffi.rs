//! The app's one dictation, as the shell calls it: there is one microphone and one person
//! speaking, so one message box at a time is dictated into.
//!
//! The scribe is started when a microphone is pressed, so its model loads while the person
//! speaks, and is let go a while after it last had something to do: loaded, it holds about
//! 0.3 GB of memory beside the model's file.
//!
//! While the person speaks, the recorder says what it has each time more comes
//! (`dictation_recorded`), on its own thread: that is what cuts a piece for the scribe to
//! write down meanwhile and ends listening by itself, so both go on while no window draws.

use super::scribe::Scribe;
use super::{Dictation, Heard, Hears, State, Unrecorded};
use crate::Relock;
use northroom_scribe::model;
use northroom_scribe::wire::Report;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// How long a scribe with nothing to do is kept, so the next thing said soon after is
/// written down without loading the model again; and how often that is looked at.
const KEPT_AT_REST: Duration = Duration::from_secs(90);
const LOOKED_AT: Duration = Duration::from_secs(5);

pub(super) struct Kept {
    pub rules: Dictation,
    /// The scribe while one runs, and which start of one this is: a scribe let go still
    /// reports its end, which is not the next one's.
    scribe: Option<Scribe>,
    started: u64,
    /// When the scribe last had something to do.
    used: Instant,
    /// The scribe's program, where it keeps the model (the app's own folder for it, found
    /// when it is first needed, by when the shell has said where the app's folders are),
    /// and how long it is kept at rest.
    program: Option<PathBuf>,
    keeps_in: Option<PathBuf>,
    kept_at_rest: Duration,
    /// Whether the shell can record, and what it has called to draw the window again.
    records: bool,
    woken: Option<fn()>,
}

impl Kept {
    pub fn new(
        program: Option<PathBuf>,
        keeps_in: Option<PathBuf>,
        kept_at_rest: Duration,
    ) -> Self {
        Self {
            rules: Dictation::default(),
            scribe: None,
            started: 0,
            used: Instant::now(),
            program,
            keeps_in,
            kept_at_rest,
            records: false,
            woken: None,
        }
    }

    /// Where the scribe keeps the model.
    fn keeps_in(&mut self) -> PathBuf {
        self.keeps_in
            .get_or_insert_with(|| crate::paths::get().scribe())
            .clone()
    }

    /// Whether the model's files are all there.
    fn is_whole(&mut self) -> bool {
        model::is_whole(&model::folder(&self.keeps_in()))
    }
}

/// The scribe's program, when it is where the app's own is.
fn program() -> Option<PathBuf> {
    let name = format!(
        "{}{}",
        northroom_scribe::PROGRAM,
        std::env::consts::EXE_SUFFIX
    );
    let program = std::env::current_exe().ok()?.parent()?.join(name);
    program.is_file().then_some(program)
}

static KEPT: LazyLock<Arc<Mutex<Kept>>> =
    LazyLock::new(|| Arc::new(Mutex::new(Kept::new(program(), None, KEPT_AT_REST))));

/// Seconds on the dictation's own clock.
fn now() -> f64 {
    static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
    BEGAN.elapsed().as_secs_f64()
}

/// The scribe begun at start `started` reported `report`, `None` when it ended: the
/// dictation follows it and the window is drawn again. A scribe already let go reports to
/// nobody.
fn follow(shared: &Arc<Mutex<Kept>>, started: u64, report: Option<Report>) {
    let mut kept = shared.relock();
    if kept.started != started {
        return;
    }
    kept.rules.reported(report.as_ref());
    kept.used = Instant::now();
    if report.is_none() {
        kept.scribe = None;
    }
    let woken = kept.woken;
    drop(kept);
    if let Some(woken) = woken {
        woken();
    }
}

/// Lets the scribe begun at start `started` go once it has been at rest long enough. True
/// when there is no more of it to look at: it was let go, here or before.
fn let_go(shared: &Arc<Mutex<Kept>>, started: u64) -> bool {
    let mut kept = shared.relock();
    if kept.started != started || kept.scribe.is_none() {
        return true;
    }
    let rested = kept.rules.is_at_rest() && kept.used.elapsed() >= kept.kept_at_rest;
    if rested {
        kept.scribe = None;
    }
    rested
}

/// Starts the scribe for `kept`, unless one runs: what it reports changes the dictation and
/// has the window drawn again, and it is let go once it has been at rest long enough.
fn start(shared: &Arc<Mutex<Kept>>, kept: &mut Kept) {
    if kept.scribe.is_some() {
        return;
    }
    kept.started += 1;
    kept.used = Instant::now();
    kept.rules.scribe_started();
    let started = kept.started;
    let (reports_to, rests_in) = (shared.clone(), shared.clone());
    let keeps_in = kept.keeps_in();
    let scribe = kept.program.as_ref().and_then(|program| {
        let reported = move |report| follow(&reports_to, started, report);
        Scribe::start(program, &keeps_in, reported).ok()
    });
    let Some(scribe) = scribe else {
        // No scribe to start is a scribe that ended.
        kept.rules.reported(None);
        return;
    };
    kept.scribe = Some(scribe);
    let looked_at = LOOKED_AT.min(kept.kept_at_rest);
    let resting = std::thread::Builder::new()
        .name("scribe rests".to_owned())
        .spawn(move || loop {
            std::thread::sleep(looked_at);
            if let_go(&rests_in, started) {
                return;
            }
        });
    // With no thread to let it go, the scribe is kept until the app ends.
    drop(resting);
}

pub(super) fn pressed_in(shared: &Arc<Mutex<Kept>>, number: u64, now: f64) {
    let mut kept = shared.relock();
    let whole = kept.is_whole();
    if kept.rules.pressed(number, now, whole) {
        if northroom_scribe::runs_here() {
            start(shared, &mut kept);
        } else {
            kept.rules.refused(number, Unrecorded::Unfit);
        }
    }
    kept.used = Instant::now();
}

pub(super) fn given_in(shared: &Arc<Mutex<Kept>>, number: u64, samples: &[f32]) {
    let mut kept = shared.relock();
    if kept.rules.hears(number) != Hears::Done || !kept.rules.given(samples.len()) {
        return;
    }
    kept.used = Instant::now();
    match &kept.scribe {
        Some(scribe) => scribe.hear(samples),
        // It ended while the person spoke.
        None => kept.rules.reported(None),
    }
}

/// What the recorder does with what it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// The scribe was given this many of its first samples, to write down meanwhile: the
    /// recorder lets go of them.
    Given(usize),
    /// Nothing more is listened for: the recorder takes no more in, and keeps what it has
    /// until the shell asks for it.
    Over,
}

/// Has the window drawn again, once `kept` is let go of.
fn wake(kept: std::sync::MutexGuard<'_, Kept>) {
    let woken = kept.woken;
    drop(kept);
    if let Some(woken) = woken {
        woken();
    }
}

pub(super) fn recorded_in(
    shared: &Arc<Mutex<Kept>>,
    number: u64,
    (recorded, loud): (&[f32], f32),
    now: f64,
) -> Recorded {
    let mut kept = shared.relock();
    if kept.rules.hears(number) != Hears::Now {
        return Recorded::Over;
    }
    kept.rules.sounded(now, loud);
    kept.rules.passed(now);
    if kept.rules.hears(number) != Hears::Now {
        // It ended by itself: the shell gives the rest when it next draws.
        wake(kept);
        return Recorded::Over;
    }
    let Some(piece) = super::cut(recorded) else {
        return Recorded::Given(0);
    };
    kept.used = Instant::now();
    match &kept.scribe {
        Some(scribe) => {
            scribe.hear(&recorded[..piece]);
            kept.rules.pieced();
        }
        // It ended while the person spoke.
        None => kept.rules.reported(None),
    }
    Recorded::Given(piece)
}

/// The shell says, once as it starts, whether it can record on this platform, and what to
/// call, from any thread, to have the window drawn again when the scribe reports.
pub fn dictation_offer(records: bool, woken: fn()) {
    let mut kept = KEPT.relock();
    kept.records = records;
    kept.woken = Some(woken);
}

/// Whether message boxes have a microphone: the shell can record, and the scribe's program
/// is beside the app's.
pub fn dictation_offered() -> bool {
    let kept = KEPT.relock();
    kept.records && kept.program.is_some()
}

/// The microphone of terminal `number`'s message box was pressed, by the pointer or the key.
pub fn dictation_pressed(number: u64) {
    pressed_in(&KEPT, number, now());
}

/// The pointer pressed there again at once (`Dictation::pressed_again`).
pub fn dictation_pressed_again(number: u64) {
    KEPT.relock().rules.pressed_again(number, now());
}

/// That press was let go.
pub fn dictation_released(number: u64) {
    KEPT.relock().rules.released(number, now());
}

/// Return in the message box of terminal `number`. True when it ended listening, and is not
/// the box's to say what is typed with.
pub fn dictation_ended(number: u64) -> bool {
    KEPT.relock().rules.ended(number, now())
}

/// Escape in the message box of terminal `number`, or the box going away. True when it
/// dropped what was being said, and is not the box's.
pub fn dictation_cancelled(number: u64) -> bool {
    KEPT.relock().rules.cancelled(number)
}

/// The shell could not record for terminal `number`'s box, and `why`.
pub fn dictation_refused(number: u64, why: Unrecorded) {
    KEPT.relock().rules.refused(number, why);
}

/// What the shell recorded for terminal `number`'s box, when it was told to give it
/// (`Hears::Done`): one channel at 16,000 samples a second.
pub fn dictation_given(number: u64, samples: &[f32]) {
    given_in(&KEPT, number, samples);
}

/// The recorder for terminal `number`'s box holds `recorded`, all it has heard that the
/// scribe was not given yet, and the person is as `loud` now as `dictation_loudness` says
/// of its newest stretch. Called from the recorder's thread each time more is heard.
pub fn dictation_recorded(number: u64, recorded: &[f32], loud: f32) -> Recorded {
    recorded_in(&KEPT, number, (recorded, loud), now())
}

/// What the dictation does for terminal `number`'s box now.
pub(crate) fn state(number: u64) -> State {
    KEPT.relock().rules.state(number)
}

/// What the dictation does for terminal `number`'s box now, and what was heard for it that
/// it has not had yet.
pub(crate) fn shown(number: u64) -> (State, Hears, Option<Heard>) {
    let mut kept = KEPT.relock();
    kept.rules.passed(now());
    (
        kept.rules.state(number),
        kept.rules.hears(number),
        kept.rules.take_heard(number),
    )
}

/// How loud a stretch of sound is, from 0 to 1, given the root of the mean of its samples'
/// squares (`super::loudness`).
pub fn dictation_loudness(root_mean_square: f32) -> f32 {
    super::loudness(root_mean_square)
}

/// `words` as they are put in a box after `before`, the character before the caret.
pub fn dictation_placed(before: Option<char>, words: &str) -> String {
    super::placed(before, words)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::dictation::scribe::tests::stand_in;
    use std::path::Path;

    /// A dictation of its own whose scribe is the stand-in in `folder`, saying `opens` as it
    /// starts, kept `at_rest` with nothing to do.
    fn kept(folder: &Path, opens: &str, at_rest: Duration) -> Arc<Mutex<Kept>> {
        let program = stand_in(folder, opens);
        Arc::new(Mutex::new(Kept::new(
            Some(program),
            Some(folder.to_owned()),
            at_rest,
        )))
    }

    /// The model's files in the folder `keeps_in` holds them in, each as long as it should be.
    fn whole(keeps_in: &Path) {
        let folder = model::folder(keeps_in);
        std::fs::create_dir_all(&folder).expect("made");
        for file in &model::FILES {
            let made = std::fs::File::create(folder.join(file.name)).expect("made");
            made.set_len(file.bytes).expect("sized");
        }
    }

    /// Waits until `is` holds of the dictation.
    fn until(shared: &Arc<Mutex<Kept>>, what: &str, is: impl Fn(&Kept) -> bool) {
        let began = Instant::now();
        while !is(&shared.relock()) {
            let state = shared.relock().rules.state(3);
            assert!(
                began.elapsed() < Duration::from_secs(20),
                "never {what}, but {state:?}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn what_is_said_is_heard_by_the_scribe_and_given_to_the_box() {
        let folder = tempfile::tempdir().expect("a folder");
        whole(folder.path());
        let shared = kept(folder.path(), "echo ready", Duration::from_secs(60));
        pressed_in(&shared, 3, 10.0);
        assert_eq!(shared.relock().rules.hears(3), Hears::Now);
        assert!(
            shared.relock().scribe.is_some(),
            "it loads while they speak"
        );
        shared.relock().rules.released(3, 12.0);
        assert_eq!(shared.relock().rules.hears(3), Hears::Done);
        given_in(&shared, 3, &[0.0; 32_000]);
        until(&shared, "heard", |kept| kept.rules.state(3) == State::Idle);
        let heard = shared.relock().rules.take_heard(3);
        assert_eq!(
            heard.map(|heard| heard.words).as_deref(),
            Some("32000 samples")
        );
        // What another box records, or what is given twice, is not heard.
        given_in(&shared, 4, &[0.0; 8]);
        given_in(&shared, 3, &[0.0; 8]);
        assert_eq!(shared.relock().rules.state(3), State::Idle);
    }

    #[test]
    fn what_is_said_at_length_is_given_to_the_scribe_in_pieces_as_it_is_said() {
        let folder = tempfile::tempdir().expect("a folder");
        whole(folder.path());
        let shared = kept(folder.path(), "echo ready", Duration::from_secs(60));
        pressed_in(&shared, 3, 10.0);
        let said = |seconds: usize, loud: f32| vec![loud; seconds * 16_000];
        // Another box's recorder, and one with too little to cut, give nothing.
        let other = recorded_in(&shared, 4, (&said(30, 0.0), 0.0), 11.0);
        assert_eq!(other, Recorded::Over);
        let short = recorded_in(&shared, 3, (&said(5, 0.1), 0.6), 15.0);
        assert_eq!(short, Recorded::Given(0));
        // Twenty seconds that end in a pause are a piece, heard while the person goes on.
        let mut recorded = said(20, 0.1);
        recorded.extend(vec![0.0; 6_400]);
        let cut = recorded_in(&shared, 3, (&recorded, 0.0), 30.4);
        assert_eq!(cut, Recorded::Given(323_200));
        assert_eq!(shared.relock().rules.hears(3), Hears::Now);
        shared.relock().rules.pressed(3, 33.0, true);
        given_in(&shared, 3, &said(2, 0.1));
        until(&shared, "heard", |kept| kept.rules.state(3) == State::Idle);
        let heard = shared.relock().rules.take_heard(3);
        assert_eq!(
            heard.map(|heard| heard.words).as_deref(),
            Some("323200 samples 32000 samples")
        );
    }

    #[test]
    fn a_recorder_left_on_is_told_when_listening_ends_by_itself() {
        let folder = tempfile::tempdir().expect("a folder");
        whole(folder.path());
        let shared = kept(folder.path(), "echo ready", Duration::from_secs(60));
        pressed_in(&shared, 3, 10.0);
        let quiet = [0.0; 320];
        let on = recorded_in(&shared, 3, (&quiet, 0.0), 69.0);
        assert_eq!(on, Recorded::Given(0));
        let over = recorded_in(&shared, 3, (&quiet, 0.0), 70.0);
        assert_eq!(over, Recorded::Over);
        assert_eq!(shared.relock().rules.hears(3), Hears::Done);
    }

    #[test]
    fn the_first_press_has_the_scribe_fetch_the_model() {
        let folder = tempfile::tempdir().expect("a folder");
        let shared = kept(
            folder.path(),
            "echo 'fetching 1 4'\nuntil [ -e \"${0%/*}/fetched\" ]; do sleep 0.02; done\necho ready",
            Duration::from_secs(60),
        );
        pressed_in(&shared, 3, 10.0);
        assert_eq!(shared.relock().rules.hears(3), Hears::Nothing);
        until(&shared, "fetching", |kept| {
            kept.rules.state(3) == State::Fetching { got: 1, of: 4 }
        });
        std::fs::write(folder.path().join("fetched"), "").expect("written");
        until(&shared, "ready", |kept| kept.rules.state(3) == State::Idle);
    }

    #[test]
    fn a_scribe_at_rest_is_let_go_and_the_next_press_starts_another() {
        let folder = tempfile::tempdir().expect("a folder");
        whole(folder.path());
        let shared = kept(folder.path(), "echo ready", Duration::from_millis(50));
        pressed_in(&shared, 3, 10.0);
        // It is kept while the person speaks, however long.
        std::thread::sleep(Duration::from_millis(200));
        assert!(shared.relock().scribe.is_some());
        assert!(shared.relock().rules.cancelled(3));
        until(&shared, "let go", |kept| kept.scribe.is_none());
        // Its end is not a failure, and is not the next one's.
        assert_eq!(shared.relock().rules.state(3), State::Idle);
        pressed_in(&shared, 3, 20.0);
        assert!(shared.relock().scribe.is_some());
        assert_eq!(shared.relock().rules.hears(3), Hears::Now);
    }

    #[test]
    fn a_scribe_that_can_t_start_or_ends_at_work_is_a_failure() {
        let folder = tempfile::tempdir().expect("a folder");
        whole(folder.path());
        let none = Arc::new(Mutex::new(Kept::new(
            None,
            Some(folder.path().to_owned()),
            Duration::from_secs(60),
        )));
        pressed_in(&none, 3, 10.0);
        assert_eq!(none.relock().rules.state(3), State::Failed);
        let ends = kept(
            folder.path(),
            "echo 'failed model the vocabulary has no blank'\nexit 1",
            Duration::from_secs(60),
        );
        pressed_in(&ends, 3, 10.0);
        until(&ends, "failed", |kept| kept.rules.state(3) == State::Failed);
        until(&ends, "ended", |kept| kept.scribe.is_none());
    }
}
