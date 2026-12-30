use super::prepare::tests::place;
use super::*;
use std::time::{Duration, Instant};

/// A bridge that has every agent ready at once.
const READY: &str = r#"echo '{"ready": true}'; read -r order"#;
/// One that signs the person in as they ask, and is ready at once for an agent with no account.
const SIGNS_IN: &str = r#"case "$2" in opencode) ;; *)
    echo '{"signed-out": null}'; read -r order ;; esac
    echo '{"ready": true}'; read -r order"#;

struct Computer {
    folder: tempfile::TempDir,
}

impl Computer {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("folder");
        std::fs::create_dir_all(folder.path().join("home/Documents")).expect("home");
        Self { folder }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn first(&self, script: &str, only_folder: bool) -> FirstRun {
        let keeps = Keeps {
            settings_file: self.at("settings.json"),
            support: self.at("support"),
        };
        let place = place(self.folder.path(), script);
        FirstRun::with(only_folder, Some(place), Some(self.at("home")), keeps)
    }

    /// One at the question of the agents, with `installed` found here.
    fn asking(&self, script: &str, installed: &[Agent]) -> FirstRun {
        let mut first = self.first(script, false);
        first.found(Found {
            installed: installed.to_vec(),
            environment: vec![("PATH".into(), "/usr/bin:/bin".into())],
        });
        assert_eq!(first.press(Part::World), Does::Steps);
        assert_eq!(first.press(Part::On), Does::Steps);
        assert_eq!(first.step(), Step::Agents);
        first
    }

    fn settings(&self) -> serde_json::Value {
        let text = std::fs::read_to_string(self.at("settings.json")).expect("settings");
        serde_json::from_str(&text).expect("json")
    }
}

fn until(first: &mut FirstRun, what: impl Fn(&Shown) -> bool) -> Shown {
    let began = Instant::now();
    loop {
        let shown = first.shown();
        if what(&shown) {
            return shown;
        }
        assert!(began.elapsed() < Duration::from_secs(10), "{shown:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ringed(shown: &Shown) -> Vec<&str> {
    let rows = shown.rows.iter().filter(|row| row.ring == Some(true));
    rows.map(|row| row.words.as_str()).collect()
}

#[test]
fn an_agent_that_is_here_is_picked_until_the_person_picks() {
    let computer = Computer::new();
    let mut first = computer.asking(READY, &[Agent::Codex, Agent::Cursor]);
    let shown = first.shown();
    assert_eq!(shown.rows.len(), 6);
    assert_eq!(ringed(&shown), ["ChatGPT"]);
    assert_eq!(shown.rows[1].note, "already on this computer");
    assert_eq!(shown.rows[0].note, "paid plan");
    assert_eq!(shown.rows[2].note, "free or paid, runs Antigravity");
    // The keys begin on it, and the first of several is the default.
    assert_eq!(shown.on, Some(1));
    assert_eq!(first.press(Part::Row(0)), Does::Shows);
    let shown = first.shown();
    assert_eq!(ringed(&shown), ["Claude", "ChatGPT"]);
    let also: Vec<&str> = shown.rows.iter().map(|row| row.also.as_str()).collect();
    assert_eq!(also, ["", "default", "", "", "", ""]);
    // With none there is nothing to go on with.
    first.press(Part::Row(0));
    first.press(Part::Row(1));
    let shown = first.shown();
    assert!(ringed(&shown).is_empty());
    assert_eq!(shown.goes_on, Some(("Continue".into(), false)));
    assert_eq!(first.press(Part::On), Does::Nothing);
    assert_eq!(first.key(Key::Return), Does::Shows, "Return picks one");
    // What is found later changes nothing the person did.
    first.found(Found::default());
    assert_eq!(ringed(&first.shown()), ["ChatGPT"]);
}

#[test]
fn what_was_picked_is_what_new_sessions_offer_and_the_first_is_the_default() {
    let computer = Computer::new();
    let before = r#"{"agents": ["grok", "claude --model opus"], "agentsHidden": ["opencode"], "drive": "x"}"#;
    std::fs::write(computer.at("settings.json"), before).expect("settings");
    let mut first = computer.asking(READY, &[]);
    first.press(Part::Row(5));
    first.press(Part::Row(0));
    assert_eq!(first.press(Part::On), Does::Steps);
    let kept = computer.settings();
    let opencode = start::plain(Agent::OpenCode);
    let claude = start::plain(Agent::Claude);
    assert_eq!(
        kept["agents"],
        serde_json::json!(["claude --model opus", opencode, claude])
    );
    assert_eq!(kept["drive"], "x");
    let support = computer.at("support");
    let default = || crate::terminal::resume::kept_again(&support);
    assert_eq!(default().as_deref(), Some(opencode));
}

#[test]
fn a_folder_is_all_that_is_left_to_ask_when_every_agent_is_ready() {
    let computer = Computer::new();
    let mut first = computer.asking(READY, &[Agent::Claude]);
    first.press(Part::On);
    let shown = first.shown();
    let words: Vec<&str> = shown.rows.iter().map(|row| row.words.as_str()).collect();
    assert_eq!(words, ["Documents", "Another folder…"]);
    let began = Instant::now();
    while !first.preparing[0].is_ready() {
        assert!(began.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    let documents = computer.at("home/Documents");
    assert_eq!(first.key(Key::Return), Does::Opens(documents));
    // Nothing is pressed twice while it opens.
    assert_eq!(first.key(Key::Return), Does::Nothing);
    assert_eq!(first.opened("Not this one.".into()), Does::Shows);
    assert_eq!(first.shown().warns, "Not this one.");
    assert!(matches!(first.press(Part::Row(0)), Does::Opens(_)));
    assert_eq!(first.opened(String::new()), Does::Ends);
}

#[test]
fn the_whole_home_folder_is_asked_about_first() {
    let computer = Computer::new();
    let mut first = computer.asking(READY, &[Agent::Claude]);
    first.press(Part::On);
    assert_eq!(first.press(Part::Row(1)), Does::PicksFolder);
    let home = std::fs::canonicalize(computer.at("home")).expect("home");
    assert_eq!(first.choose(computer.at("home")), Does::Shows);
    let shown = first.shown();
    assert!(shown.warns.starts_with("That folder holds everything"));
    assert_eq!(shown.rows[2].words, "Use it anyway");
    // Return takes what is safer.
    assert!(matches!(first.key(Key::Return), Does::Opens(at) if at.ends_with("Documents")));
    first.opened("No.".into());
    assert_eq!(first.press(Part::Row(2)), Does::Opens(home));
    first.opened("No.".into());
    // A folder in it is only a folder.
    let work = std::fs::canonicalize(computer.at("home/Documents")).expect("work");
    assert_eq!(first.choose(work.clone()), Does::Opens(work));
}

#[test]
fn the_person_signs_in_to_those_that_ask_and_one_is_enough() {
    let computer = Computer::new();
    let mut first = computer.asking(SIGNS_IN, &[]);
    for at in [0, 1] {
        first.press(Part::Row(at));
    }
    first.press(Part::On);
    first.press(Part::Row(0));
    assert_eq!(first.opened(String::new()), Does::Steps);
    assert_eq!(first.step(), Step::SignIn);
    let shown = until(&mut first, |shown| {
        shown
            .rows
            .iter()
            .all(|row| row.note == "opens your browser")
    });
    assert_eq!(shown.goes_on, None);
    assert_eq!(shown.later.as_deref(), Some("Sign in later"));
    assert!(!first.is_settled());
    // The second alone: it goes on, and becomes the default the first one was.
    first.press(Part::Row(1));
    let shown = until(&mut first, |shown| shown.rows[1].note == "signed in");
    assert_eq!(ringed(&shown), ["ChatGPT"]);
    assert_eq!(shown.goes_on, Some(("Continue".into(), true)));
    assert_eq!(shown.later, None);
    assert_eq!(first.press(Part::On), Does::Ends);
    let support = computer.at("support");
    first.end();
    let default = crate::terminal::resume::kept_again(&support);
    assert_eq!(default.as_deref(), Some(start::plain(Agent::Codex)));
}

/// Goes to the last step with the first two agents picked, by the keys alone.
fn signing_in_by_keys(computer: &Computer, script: &str) -> FirstRun {
    let mut first = computer.asking(script, &[]);
    for key in [Key::Space, Key::Down, Key::Space, Key::Return] {
        first.key(key);
    }
    assert!(matches!(first.key(Key::Return), Does::Opens(_)));
    assert_eq!(first.key(Key::Escape), Does::Nothing, "it is being opened");
    assert_eq!(first.opened(String::new()), Does::Steps);
    first
}

#[test]
fn the_keys_reach_the_button_whether_an_agent_is_ready_or_none_is() {
    let computer = Computer::new();
    let mut first = signing_in_by_keys(&computer, SIGNS_IN);
    until(&mut first, |shown| {
        shown.rows.iter().all(|row| row.pressable)
    });
    first.key(Key::Down);
    assert_eq!(
        first.key(Key::Return),
        Does::Shows,
        "it signs in to the second"
    );
    let shown = until(&mut first, |shown| shown.goes_on.is_some());
    assert!(shown.rows[0].pressable && !shown.on_button);
    first.key(Key::Down);
    let shown = first.shown();
    assert_eq!((shown.on, shown.on_button), (None, true));
    assert_eq!(first.key(Key::Return), Does::Ends);

    // With none ready, and with none that takes a press.
    for script in [r#"echo '{"failed": "No network."}'"#, "read -r order"] {
        let computer = Computer::new();
        let mut first = signing_in_by_keys(&computer, script);
        until(&mut first, |shown| {
            script.starts_with("read") || shown.rows.iter().all(|row| row.pressable)
        });
        assert_eq!(first.key(Key::Up), Does::Shows);
        let shown = first.shown();
        assert!(shown.on_button && shown.later.is_some());
        assert_eq!(first.key(Key::Return), Does::Ends);
    }
}

#[test]
fn a_folder_picked_after_the_person_went_back_changes_nothing() {
    let computer = Computer::new();
    let mut first = computer.asking(READY, &[Agent::Claude]);
    first.press(Part::On);
    assert_eq!(first.press(Part::Row(1)), Does::PicksFolder);
    assert_eq!(first.key(Key::Escape), Does::Steps);
    assert_eq!(first.choose(computer.at("home/Documents")), Does::Nothing);
    assert_eq!(first.step(), Step::Agents);
}

#[test]
fn what_was_picked_is_found_by_a_person_who_quit_before_the_end() {
    let computer = Computer::new();
    let file = computer.at("settings.json");
    assert_eq!(kept_picks(&file), []);
    let mut first = computer.asking(READY, &[]);
    for at in [3, 0] {
        first.press(Part::Row(at));
    }
    first.press(Part::On);
    assert_eq!(kept_picks(&file), [Agent::Grok, Agent::Claude]);
}

#[test]
fn an_agent_alone_is_asked_for_by_name_and_settles_by_itself() {
    let computer = Computer::new();
    let mut first = computer.asking(SIGNS_IN, &[Agent::Claude]);
    first.press(Part::On);
    first.press(Part::Row(0));
    first.opened(String::new());
    let shown = until(&mut first, |shown| shown.rows[0].pressable);
    assert_eq!(shown.rows[0].words, "Sign in to Claude");
    assert!(shown.asks.starts_with("Your browser opens."));
    assert_eq!(first.key(Key::Return), Does::Shows);
    until(&mut first, |shown| shown.rows[0].ring == Some(true));
    assert!(first.is_settled());
    assert_eq!(first.key(Key::Return), Does::Ends);
}

#[test]
fn one_that_fails_says_why_and_is_tried_again_by_a_press() {
    let computer = Computer::new();
    let script = r#"if [ -e ../again ]; then echo '{"ready": true}'; read -r order; else
        touch ../again; echo '{"failed": "There is no network."}'; fi"#;
    let mut first = computer.asking(script, &[Agent::Grok]);
    first.press(Part::On);
    first.press(Part::Row(0));
    first.opened(String::new());
    let shown = until(&mut first, |shown| !shown.warns.is_empty());
    assert_eq!(shown.warns, "Grok: There is no network.");
    assert_eq!(shown.rows[0].note, "didn’t work, press to try again");
    first.press(Part::Row(0));
    let shown = until(&mut first, |shown| shown.rows[0].ring == Some(true));
    assert_eq!(shown.rows[0].note, "ready");
    assert!(shown.warns.is_empty());
}

#[test]
fn an_agent_taken_back_is_let_go_and_the_others_go_on() {
    let computer = Computer::new();
    let mut first = computer.asking(READY, &[]);
    first.press(Part::Row(0));
    first.press(Part::Row(3));
    first.press(Part::On);
    assert_eq!(first.key(Key::Escape), Does::Steps);
    first.press(Part::Row(0));
    first.press(Part::Row(5));
    first.press(Part::On);
    let kept: Vec<Agent> = first.preparing.iter().map(|one| one.agent).collect();
    assert_eq!(kept, [Agent::Grok, Agent::OpenCode]);
}

#[test]
fn escape_goes_back_a_step_and_arrows_go_through_the_answers() {
    let computer = Computer::new();
    let mut first = computer.asking(READY, &[Agent::Claude]);
    assert_eq!(first.key(Key::Up), Does::Shows);
    assert_eq!(first.shown().on, Some(5));
    assert_eq!(first.key(Key::Down), Does::Shows);
    assert_eq!(first.shown().on, Some(0));
    first.key(Key::Return);
    assert_eq!(first.step(), Step::Folder);
    first.key(Key::Escape);
    assert_eq!(first.step(), Step::Agents);
    first.press(Part::Back);
    assert_eq!(first.step(), Step::Theme);
    assert_eq!(first.key(Key::Escape), Does::Nothing);
}

#[test]
fn a_person_whose_folder_has_gone_is_asked_for_a_folder_alone() {
    let computer = Computer::new();
    let mut first = computer.first(READY, true);
    assert_eq!(first.step(), Step::Folder);
    assert_eq!(first.shown().back, None);
    assert_eq!(first.key(Key::Escape), Does::Nothing);
    assert!(matches!(first.key(Key::Return), Does::Opens(_)));
    assert_eq!(first.opened(String::new()), Does::Ends);
}

#[test]
fn only_a_person_who_never_chose_a_folder_is_new_here() {
    let computer = Computer::new();
    let file = computer.at("settings.json");
    let missing = |written: &str| {
        std::fs::write(&file, written).expect("written");
        folder_is_missing(&file)
    };
    assert_eq!(folder_is_missing(&file), None, "no settings");
    assert_eq!(missing(r#"{ "agents": ["claude"] }"#), None);
    // Gone, and there again since it could not be opened as the app started.
    let gone = missing(r#"{ "drive": "/no/such/Work" }"#).expect("gone");
    assert!(gone.contains("Work"), "{gone}");
    let there = std::fs::canonicalize(computer.at("home")).expect("home");
    let named = serde_json::json!({ "drive": there }).to_string();
    assert!(missing(&named).is_some_and(|why| why.contains("home")));
    // Written by hand, and broken.
    let broken = missing(r#"{ "drive": "/a", }"#).expect("broken");
    assert!(broken.contains("not valid JSON"), "{broken}");
}

#[test]
fn where_the_app_runs_no_agents_itself_it_asks_for_none() {
    let computer = Computer::new();
    let mut first = computer.first(READY, false);
    first.place = None;
    first.press(Part::World);
    first.press(Part::On);
    assert_eq!(first.step(), Step::Folder);
    first.press(Part::Back);
    assert_eq!(first.step(), Step::Theme);
    first.press(Part::On);
    assert!(matches!(first.press(Part::Row(0)), Does::Opens(_)));
    assert_eq!(first.opened(String::new()), Does::Ends);
}

#[test]
fn a_mood_is_pressed_or_reached_by_the_keys_and_shows_its_themes() {
    let computer = Computer::new();
    let mut first = computer.first(READY, false);
    first.themes = Themes::begin("");
    first.press(Part::World);
    assert_eq!(first.step(), Step::Theme);
    let on = |first: &mut FirstRun| -> (String, String) {
        let moods = first.shown().moods;
        let mood = moods.into_iter().find(|(_, on)| *on).expect("a mood");
        (mood.0, first.worn().0.to_owned())
    };
    let is = |mood: &str, theme: &str| (mood.to_owned(), theme.to_owned());
    assert_eq!(on(&mut first), is("Cozy", "Glasshouse"));
    assert_eq!(first.key(Key::Right), Does::Wears);
    assert_eq!(on(&mut first), is("Cozy", "Lo-fi Study"));
    assert_eq!(first.key(Key::Down), Does::Wears);
    assert_eq!(on(&mut first), is("Nature", "Aurora Bay"));
    assert_eq!(first.press(Part::Mood(1)), Does::Nothing, "it is on");
    assert_eq!(first.press(Part::Mood(6)), Does::Wears);
    assert_eq!(on(&mut first), is("Quiet", NAME));
    assert_eq!(first.press(Part::Mood(7)), Does::Nothing, "there is none");
    assert_eq!(first.key(Key::Down), Does::Wears);
    assert_eq!(on(&mut first), is("Cozy", "Lo-fi Study"), "as it was left");
    assert_eq!(first.shown().pictures, themes::EACH);
}
