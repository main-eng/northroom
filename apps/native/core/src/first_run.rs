//! The first run (ADR-0034): what a person who has chosen no folder is asked as they first open the
//! app. The app's name comes up in a theme's painting, then they pick the theme, the AIs they use
//! and the folder their work lives in, and sign in to the AIs that want it. An agent they pick is
//! got ready while they answer the rest (`prepare`), so nothing is installed by them.
//!
//! This is what each step asks, what a press or a key does, and what is kept of the answers. The
//! shell draws it over the scene (`layout`, `scene::title`), and carries out what is said back
//! (`Does`). A person whose folder has gone is asked for a folder alone.

pub mod layout;
mod place;
pub mod prepare;

use crate::drive::selection::{self, Selection};
use crate::sessions::start::{self, Found, Listed};
use crate::settings::appearance;
use crate::skin::title::Title;
use crate::strings::{self, key, Key as Words};
use crate::terminal::agent::Agent;
use crate::Relock;
use northroom_bridge::prepare::Stands;
use prepare::{Place, Preparing};
use std::path::{Path, PathBuf};

/// The theme it opens in, and the one after it: the app's own plain colours.
const FIRST_THEME: &str = "glasshouse";
const PLAIN_THEME: &str = "northroom";
/// What the app is called, in the painting it opens on.
pub const NAME: &str = "Northroom";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The app's name comes up in the painting. Any press goes on.
    Open,
    Theme,
    Agents,
    Folder,
    SignIn,
}

/// A theme to pick.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub title: Title,
}

/// Something that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Anywhere else.
    World,
    /// A theme's round picture.
    Theme(usize),
    /// An answer.
    Row(usize),
    /// The button: Use this theme, or Continue.
    On,
    Back,
    /// Sign in later.
    Later,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Return,
    Space,
    Escape,
}

/// What the shell does after a press or a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    Nothing,
    /// Draw it again.
    Shows,
    /// Another step shows.
    Steps,
    /// Another theme is on.
    Wears,
    /// Ask for a folder in the platform's own window, and `choose` it.
    PicksFolder,
    /// Open this folder as the drive, away from the window's thread, and say how it went (`opened`).
    Opens(PathBuf),
    /// It is over.
    Ends,
}

/// An answer as it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub words: String,
    /// Small, after the words.
    pub note: String,
    /// Smaller still, after the note: this one is the default.
    pub also: String,
    /// The ring before the words, filled when it is picked or done. `None` for none.
    pub ring: Option<bool>,
    /// Whether it takes a press now.
    pub pressable: bool,
}

/// The step as it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub asks: String,
    pub about: String,
    pub rows: Vec<Row>,
    /// The row pointed at, or reached by the keys.
    pub on: Option<usize>,
    /// The keys are on the button under the rows, past the last of them.
    pub on_button: bool,
    /// Said under the rows: why a folder was refused, or what is wrong with one.
    pub warns: String,
    /// The button's words, and whether it can be pressed.
    pub goes_on: Option<(String, bool)>,
    pub back: Option<String>,
    pub later: Option<String>,
}

pub struct FirstRun {
    step: Step,
    /// The person has used the app: only their folder is missing.
    only_folder: bool,
    themes: Vec<Theme>,
    theme: usize,
    /// Those installed here, once they were looked for.
    installed: Option<Vec<Agent>>,
    /// In the order they were picked: the first is the default.
    picks: Vec<Agent>,
    /// The person picked or took back one, so none is picked for them.
    picked: bool,
    on: usize,
    /// What gets the agents ready; none where the app has no bridge.
    place: Option<Place>,
    preparing: Vec<Preparing>,
    /// The agents not ready as the folder was chosen: the rows of the last step.
    waited_for: Vec<Agent>,
    home: Option<PathBuf>,
    documents: Option<PathBuf>,
    /// The home folder, or one around it, that the person chose and was warned of.
    too_much: Option<PathBuf>,
    refusal: String,
    /// The folder is being opened, and nothing is pressed meanwhile.
    opening: bool,
    keeps: Keeps,
}

/// Where the agents picked are kept.
struct Keeps {
    settings_file: PathBuf,
    support: PathBuf,
}

fn say(words: Words) -> &'static str {
    strings::text(crate::ffi::interface_language(), words)
}

/// The name a person knows `agent` by: the company's own, where its program has another.
fn known_as(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "Claude",
        Agent::Codex => "ChatGPT",
        Agent::Antigravity => "Gemini",
        Agent::Cursor | Agent::OpenCode | Agent::Gemini | Agent::Grok | Agent::Copilot => {
            agent.label()
        }
    }
}

/// What `agent` asks of a person who is new to it, from its maker's own pages (2026-12-24), and
/// what the app calls it from then on, where that is another name.
fn asks_for(agent: Agent) -> String {
    let plan = match agent {
        Agent::Claude => key::FIRST_RUN_PAID,
        Agent::OpenCode => key::FIRST_RUN_NO_ACCOUNT,
        // Cursor's program and plans became Grok's on 2026-11-30.
        Agent::Grok => key::FIRST_RUN_GROK,
        Agent::Codex | Agent::Antigravity | Agent::Copilot | Agent::Cursor | Agent::Gemini => {
            key::FIRST_RUN_FREE_OR_PAID
        }
    };
    let runs = match agent {
        Agent::Codex | Agent::Antigravity => key::FIRST_RUN_RUNS,
        _ => return say(plan).to_owned(),
    };
    say(runs)
        .replace("{plan}", say(plan))
        .replace("{agent}", agent.label())
}

/// How `agent` stands, for its row.
fn stands_words(stands: &Stands, signs_in: bool, learns: bool) -> String {
    match stands {
        Stands::Getting(None) => say(key::FIRST_RUN_GETTING).to_owned(),
        Stands::Getting(Some(part)) => {
            say(key::FIRST_RUN_GETTING_PART).replace("{part}", &part.to_string())
        }
        Stands::SignedOut { why: None } => say(key::FIRST_RUN_OPENS_BROWSER).to_owned(),
        Stands::SignedOut { why: Some(_) } | Stands::Failed(_) => {
            say(key::FIRST_RUN_FAILED).to_owned()
        }
        Stands::SigningIn { .. } => say(key::FIRST_RUN_WAITING).to_owned(),
        Stands::Ready if learns => say(key::FIRST_RUN_READY_LEARNS).to_owned(),
        Stands::Ready if signs_in => say(key::FIRST_RUN_SIGNED_IN).to_owned(),
        Stands::Ready => say(key::FIRST_RUN_READY).to_owned(),
    }
}

/// The row of an agent the last step waits for, and what went wrong with it. One `alone` there says
/// itself what a press on it does.
fn sign_in_row(
    preparing: &mut Preparing,
    alone: bool,
    keeps_in: Option<&Path>,
) -> (Row, Option<String>) {
    let agent = preparing.agent;
    let stands = preparing.stands();
    let ready = stands == Stands::Ready;
    let learns = ready && keeps_in.is_some_and(|at| prepare::learns(agent, at));
    let words = match alone && preparing.signs_in {
        true => say(key::FIRST_RUN_SIGN_IN_TO).replace("{agent}", known_as(agent)),
        false => known_as(agent).to_owned(),
    };
    let row = Row {
        words,
        note: stands_words(&stands, preparing.signs_in, learns),
        also: String::new(),
        ring: Some(ready),
        pressable: !matches!(stands, Stands::Getting(_) | Stands::Ready),
    };
    let wrong = went_wrong(&stands).map(|why| format!("{}: {why}", known_as(agent)));
    (row, wrong)
}

/// Why the last try of an agent that `stands` so came to nothing, in its own words.
fn went_wrong(stands: &Stands) -> Option<&str> {
    match stands {
        Stands::SignedOut { why } => why.as_deref(),
        Stands::Failed(why) => Some(why),
        _ => None,
    }
}

/// Why a person who has used the app has no folder open now, as the settings file `file` has it:
/// they are asked for a folder alone, and their look stays as it is. `None` for one who is new here.
fn folder_is_missing(file: &Path) -> Option<String> {
    // One that can't be read may name a folder, and nothing can be kept in it until it is put right.
    if let Err(why) = crate::settings::file::read(file) {
        return Some(why);
    }
    match selection::read(file) {
        Selection::Unconfigured => None,
        // One that is there now was not as the app started, or could not be listed.
        Selection::Ready(folder) | Selection::Unavailable(folder) => {
            let folder = place::called(&folder);
            Some(say(key::FIRST_RUN_FOLDER_GONE).replace("{folder}", &folder))
        }
    }
}

/// The app's own environment, for an agent got ready before the person's shell has said what it
/// gives a program: it has less in it, but the home folder and the system's programs are found.
fn own_environment() -> Vec<(String, String)> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

impl FirstRun {
    /// Begins it on this computer.
    pub fn begin() -> Self {
        let paths = crate::paths::get();
        let missing = folder_is_missing(&paths.settings_file);
        let place = crate::sessions::bridge::program().map(|program| Place {
            program,
            keeps_in: paths.bridge(),
            environment: own_environment(),
        });
        let picks = kept_picks(&paths.settings_file);
        let home = std::env::home_dir().filter(|home| home.is_absolute());
        crate::sessions::ffi::find_installed_agents();
        let keeps = Keeps {
            settings_file: paths.settings_file,
            support: paths.support,
        };
        let mut first = Self::with(missing.is_some(), place, home, keeps);
        first.picked = !picks.is_empty();
        first.picks = picks;
        let worn = crate::ffi::with_appearance(|settings| settings.worn_tile().to_owned());
        first.themes = themes(&worn);
        match missing {
            Some(why) => first.refusal = why,
            None => first.wear(0),
        }
        first
    }

    fn with(only_folder: bool, place: Option<Place>, home: Option<PathBuf>, keeps: Keeps) -> Self {
        Self {
            step: if only_folder {
                Step::Folder
            } else {
                Step::Open
            },
            only_folder,
            themes: Vec::new(),
            theme: 0,
            installed: None,
            picks: Vec::new(),
            picked: false,
            on: 0,
            place,
            preparing: Vec::new(),
            waited_for: Vec::new(),
            documents: home.as_deref().and_then(place::documents),
            home,
            too_much: None,
            refusal: String::new(),
            opening: false,
            keeps,
        }
    }

    pub fn step(&self) -> Step {
        self.step
    }

    pub fn themes(&self) -> &[Theme] {
        &self.themes
    }

    /// The theme that is on, by its place in `themes`.
    pub fn theme(&self) -> usize {
        self.theme
    }

    /// Its name, and how that stands in its painting.
    pub fn worn(&self) -> (&str, Title) {
        let theme = self.themes.get(self.theme);
        theme.map_or((NAME, Title::default()), |theme| {
            (&theme.name, theme.title.clone())
        })
    }

    /// Takes in what came to be known since the last time: the agents installed here, and how
    /// those being got ready stand. Call it as the app says something changed.
    pub fn look(&mut self) {
        if self.installed.is_none() {
            let found = crate::app().found_agents.relock().clone();
            if let Some(found) = found {
                self.found(found);
            }
        }
    }

    /// The agents installed here are known: the first is picked for a person who picked none.
    fn found(&mut self, found: Found) {
        if let Some(place) = &mut self.place {
            place.environment = found.environment;
            for preparing in &mut self.preparing {
                preparing.tries_in(place);
            }
        }
        let known = Agent::PICKED_FROM.into_iter();
        let here: Vec<Agent> = known
            .filter(|agent| found.installed.contains(agent))
            .collect();
        if !self.picked {
            self.picks = here.first().copied().into_iter().collect();
        }
        self.installed = Some(here);
    }

    fn wear(&mut self, theme: usize) {
        self.theme = theme;
        self.act(appearance::themes::TRY_ACTION);
    }

    fn act(&self, action: &str) {
        let Some(theme) = self.themes.get(self.theme) else {
            return;
        };
        crate::ffi::first_appearance(|settings| settings.act(action, &theme.id));
    }

    // MARK: What shows

    /// The step's words and answers. None for the two that are the painting's.
    pub fn shown(&mut self) -> Shown {
        match self.step {
            Step::Open => Shown::default(),
            Step::Theme => Shown {
                goes_on: Some((say(key::FIRST_RUN_USE_THEME).to_owned(), true)),
                ..Shown::default()
            },
            Step::Agents => self.agents_shown(),
            Step::Folder => self.folder_shown(),
            Step::SignIn => self.sign_in_shown(),
        }
    }

    fn agents_shown(&self) -> Shown {
        let here = |agent: Agent| {
            let installed = self.installed.as_ref();
            installed.is_some_and(|installed| installed.contains(&agent))
        };
        let several = self.picks.len() > 1;
        let rows = Agent::PICKED_FROM.map(|agent| Row {
            words: known_as(agent).to_owned(),
            note: if here(agent) {
                say(key::FIRST_RUN_HERE).to_owned()
            } else {
                asks_for(agent)
            },
            also: if several && self.picks[0] == agent {
                say(key::FIRST_RUN_DEFAULT).to_owned()
            } else {
                String::new()
            },
            ring: Some(self.picks.contains(&agent)),
            pressable: true,
        });
        Shown {
            asks: say(key::FIRST_RUN_AGENTS).to_owned(),
            rows: rows.to_vec(),
            on: Some(self.on),
            goes_on: Some((
                say(key::FIRST_RUN_CONTINUE).to_owned(),
                !self.picks.is_empty(),
            )),
            back: Some(say(key::FIRST_RUN_BACK).to_owned()),
            ..Shown::default()
        }
    }

    fn folder_shown(&self) -> Shown {
        let row = |words: &str| Row {
            words: words.to_owned(),
            pressable: !self.opening,
            ..Row::default()
        };
        let rows: Vec<Row> = self
            .folders()
            .into_iter()
            .map(|folder| match folder {
                Folder::Documents(at) => row(&place::called(&at)),
                Folder::Another => row(say(key::FIRST_RUN_ANOTHER_FOLDER)),
                Folder::TooMuch(_) => row(say(key::FIRST_RUN_HOME_ANYWAY)),
            })
            .collect();
        let warns = if !self.refusal.is_empty() {
            self.refusal.clone()
        } else if self.too_much.is_some() {
            say(key::FIRST_RUN_HOME_FOLDER).to_owned()
        } else {
            String::new()
        };
        Shown {
            asks: say(key::FIRST_RUN_FOLDER).to_owned(),
            about: say(key::FIRST_RUN_FOLDER_ABOUT).to_owned(),
            on: Some(self.on.min(rows.len() - 1)),
            rows,
            warns,
            back: (!self.only_folder).then(|| say(key::FIRST_RUN_BACK).to_owned()),
            ..Shown::default()
        }
    }

    fn sign_in_shown(&mut self) -> Shown {
        let alone = self.waited_for.len() == 1;
        let keeps_in = self.place.as_ref().map(|place| place.keeps_in.as_path());
        let waited_for = &self.waited_for;
        let asked: Vec<&mut Preparing> = self
            .preparing
            .iter_mut()
            .filter(|one| waited_for.contains(&one.agent))
            .collect();
        let (rows, wrong): (Vec<Row>, Vec<Option<String>>) = asked
            .into_iter()
            .map(|one| sign_in_row(one, alone, keeps_in))
            .unzip();
        let signs_in_any = self
            .preparing
            .iter()
            .any(|one| one.signs_in && self.waited_for.contains(&one.agent));
        let ready = self.preparing.iter().any(Preparing::is_ready);
        Shown {
            asks: say(match (alone, signs_in_any) {
                (true, true) => key::FIRST_RUN_SIGN_IN_ONE,
                (true, false) => key::FIRST_RUN_GETTING_READY,
                (false, _) => key::FIRST_RUN_SIGN_IN,
            })
            .to_owned(),
            on: rows.get(self.on).map(|_| self.on),
            on_button: self.on >= rows.len(),
            rows,
            warns: wrong.into_iter().flatten().next().unwrap_or_default(),
            goes_on: ready.then(|| (say(key::FIRST_RUN_CONTINUE).to_owned(), true)),
            back: Some(say(key::FIRST_RUN_BACK).to_owned()),
            later: (!ready).then(|| say(key::FIRST_RUN_LATER).to_owned()),
            ..Shown::default()
        }
    }

    // MARK: What a press does

    /// The pointer is over `part`, or the keys reached it.
    pub fn point(&mut self, part: Part) -> bool {
        match part {
            Part::Row(at) if at != self.on => {
                self.on = at;
                true
            }
            _ => false,
        }
    }

    pub fn press(&mut self, part: Part) -> Does {
        if self.opening {
            return Does::Nothing;
        }
        match (self.step, part) {
            (Step::Open, _) => self.goes(Step::Theme),
            (Step::Theme, Part::Theme(at)) if at < self.themes.len() && at != self.theme => {
                self.wear(at);
                Does::Wears
            }
            (Step::Theme, Part::On) => {
                self.act(appearance::SKIN_ACTION);
                self.goes(match self.place {
                    Some(_) => Step::Agents,
                    None => Step::Folder,
                })
            }
            (Step::Agents, Part::Row(at)) => self.pick(at),
            (Step::Agents, Part::On) if !self.picks.is_empty() => {
                self.gets_ready();
                self.goes(Step::Folder)
            }
            (Step::Folder, Part::Row(at)) => self.press_folder(at),
            (Step::SignIn, Part::Row(at)) => self.press_sign_in(at),
            (Step::SignIn, Part::On | Part::Later) => Does::Ends,
            (_, Part::Back) => self.back(),
            _ => Does::Nothing,
        }
    }

    pub fn key(&mut self, pressed: Key) -> Does {
        if self.opening {
            return Does::Nothing;
        }
        match (self.step, pressed) {
            (Step::Open, _) => self.press(Part::World),
            (Step::Theme, Key::Left | Key::Right) => {
                let count = self.themes.len().max(1);
                let by = if pressed == Key::Right { 1 } else { count - 1 };
                self.press(Part::Theme((self.theme + by) % count))
            }
            (Step::Theme, Key::Return | Key::Space) => self.press(Part::On),
            (Step::Theme, _) => Does::Nothing,
            (_, Key::Escape) => self.back(),
            (_, Key::Up | Key::Down) => self.step_rows(pressed == Key::Down),
            // Return goes on once there is something to go on with; the space bar picks.
            (Step::Agents, Key::Return) if !self.picks.is_empty() => self.press(Part::On),
            (Step::SignIn, Key::Return | Key::Space) => self.press_reached(pressed),
            (_, Key::Return | Key::Space) => self.press(Part::Row(self.on)),
            (_, Key::Left | Key::Right) => Does::Nothing,
        }
    }

    /// Presses what the keys are on at the last step: a row, or the button past the last of them,
    /// so a person with no pointer can go on whatever became of the agents. Return goes on from a
    /// row with nothing left to ask, too.
    fn press_reached(&mut self, pressed: Key) -> Does {
        let shown = self.shown();
        let goes_on = shown.goes_on.is_some();
        match shown.rows.get(self.on).map(|row| row.pressable) {
            Some(true) => self.press(Part::Row(self.on)),
            Some(false) if goes_on && pressed == Key::Return => self.press(Part::On),
            Some(false) => Does::Nothing,
            None if goes_on => self.press(Part::On),
            None => self.press(Part::Later),
        }
    }

    fn step_rows(&mut self, down: bool) -> Does {
        let rows = self.shown().rows;
        let mut stops: Vec<bool> = rows.iter().map(|row| row.pressable).collect();
        if self.step == Step::SignIn {
            stops.push(true);
        }
        let count = stops.len();
        let by = if down { 1 } else { count.saturating_sub(1) };
        let next = (1..=count)
            .map(|steps| (self.on + by * steps) % count)
            .find(|&at| stops[at]);
        match next {
            Some(at) if self.point(Part::Row(at)) => Does::Shows,
            _ => Does::Nothing,
        }
    }

    fn goes(&mut self, step: Step) -> Does {
        self.step = step;
        self.refusal.clear();
        self.too_much = None;
        self.on = match step {
            Step::Agents => {
                let first = self.picks.first();
                let at = |pick: &Agent| Agent::PICKED_FROM.iter().position(|agent| agent == pick);
                first.and_then(at).unwrap_or(0)
            }
            _ => 0,
        };
        Does::Steps
    }

    fn back(&mut self) -> Does {
        match self.step {
            Step::Agents => self.goes(Step::Theme),
            Step::Folder if self.only_folder => Does::Nothing,
            Step::Folder if self.place.is_none() => self.goes(Step::Theme),
            Step::Folder => self.goes(Step::Agents),
            Step::SignIn => self.goes(Step::Folder),
            Step::Open | Step::Theme => Does::Nothing,
        }
    }

    // MARK: The agents

    fn pick(&mut self, at: usize) -> Does {
        let Some(&agent) = Agent::PICKED_FROM.get(at) else {
            return Does::Nothing;
        };
        self.picked = true;
        self.on = at;
        if self.picks.contains(&agent) {
            self.picks.retain(|pick| *pick != agent);
        } else {
            self.picks.push(agent);
        }
        Does::Shows
    }

    /// Starts getting each pick ready, the default first, and lets go of any taken back. What was
    /// picked is kept now: a person who quits before the end finds it.
    fn gets_ready(&mut self) {
        self.preparing
            .retain(|preparing| self.picks.contains(&preparing.agent));
        if let Some(place) = &self.place {
            for &agent in &self.picks {
                let begun = self.preparing.iter().any(|one| one.agent == agent);
                if !begun {
                    self.preparing.push(Preparing::start(agent, place));
                }
            }
        }
        let order = |one: &Preparing| self.picks.iter().position(|pick| *pick == one.agent);
        self.preparing.sort_by_key(order);
        if let Err(error) = keep_picks(&self.keeps.settings_file, &self.picks) {
            eprintln!("the agents picked were not kept: {error}");
        }
        self.keep_default(self.picks[0]);
    }

    /// Has the next session start with `agent`, as one the person started last.
    fn keep_default(&self, agent: Agent) {
        let command = start::plain(agent);
        crate::terminal::resume::chose(command);
        if let Err(error) = crate::terminal::resume::keep_again(&self.keeps.support, command) {
            eprintln!("the default agent was not kept: {error}");
        }
    }

    fn press_sign_in(&mut self, at: usize) -> Does {
        let Some(agent) = self.waited_for.get(at) else {
            return Does::Nothing;
        };
        self.on = at;
        let waited_for = self.preparing.iter_mut().find(|one| one.agent == *agent);
        waited_for.into_iter().for_each(Preparing::press);
        Does::Shows
    }

    /// Whether the last step has nothing left to ask, so the shell ends it in a moment.
    pub fn is_settled(&self) -> bool {
        self.step == Step::SignIn && self.preparing.iter().all(Preparing::is_ready)
    }

    /// It is over: the first message goes to the default, or to the first agent that is ready
    /// where that one was left signed out. An agent still on its way arrives by itself.
    pub fn end(self) {
        let ready = self.preparing.iter().find(|one| one.is_ready());
        if let Some(ready) = ready {
            self.keep_default(ready.agent);
        }
        self.preparing.into_iter().for_each(Preparing::leave);
    }

    /// What the start box holds for a person who has just begun, all of it selected: Return
    /// says it, and typing puts their own words in its place. `None` for one whose folder had gone.
    pub fn first_message(&self) -> Option<&'static str> {
        (!self.only_folder).then(|| say(key::FIRST_RUN_FIRST_MESSAGE))
    }

    // MARK: The folder

    /// The answers to where the work lives, a row each.
    fn folders(&self) -> Vec<Folder> {
        let documents = self.documents.clone().map(Folder::Documents);
        let too_much = self.too_much.clone().map(Folder::TooMuch);
        let mut rows: Vec<Folder> = documents.into_iter().collect();
        rows.push(Folder::Another);
        rows.extend(too_much);
        rows
    }

    fn press_folder(&mut self, at: usize) -> Does {
        self.on = at;
        match self.folders().into_iter().nth(at) {
            Some(Folder::Documents(folder)) => self.opens(folder),
            Some(Folder::TooMuch(folder)) => self.opens(folder),
            Some(Folder::Another) => Does::PicksFolder,
            None => Does::Nothing,
        }
    }

    /// The person picked `folder` in the platform's window. Their whole home folder is asked about
    /// first: it holds the keys and settings of everything they use, and an agent works in all of
    /// the folder it is given.
    pub fn choose(&mut self, folder: PathBuf) -> Does {
        // The person went back while the platform's window was open.
        if self.step != Step::Folder || self.opening {
            return Does::Nothing;
        }
        let resolved = std::fs::canonicalize(&folder).unwrap_or(folder);
        let home = self.home.as_deref();
        if home.is_some_and(|home| place::holds(&resolved, home)) {
            self.refusal.clear();
            self.too_much = Some(resolved);
            // What it says to do instead is the row the keys are on.
            self.on = 0;
            return Does::Shows;
        }
        self.opens(resolved)
    }

    fn opens(&mut self, folder: PathBuf) -> Does {
        self.opening = true;
        self.refusal.clear();
        Does::Opens(folder)
    }

    /// The folder was opened as the drive, or the reason it was refused.
    pub fn opened(&mut self, refusal: String) -> Does {
        self.opening = false;
        if !refusal.is_empty() {
            self.refusal = refusal;
            return Does::Shows;
        }
        let waits = self.preparing.iter().filter(|one| !one.is_ready());
        self.waited_for = waits.map(|one| one.agent).collect();
        if self.waited_for.is_empty() {
            return Does::Ends;
        }
        self.goes(Step::SignIn)
    }
}

/// One answer to where the work lives.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Folder {
    Documents(PathBuf),
    /// One picked in the platform's own window.
    Another,
    /// The home folder all the same.
    TooMuch(PathBuf),
}

/// Whether the app may read `folder`, or why not. The first look into a person's Documents has a
/// Mac ask them, and waits for their answer, so this is not for the window's thread.
pub fn reads(folder: &Path) -> Result<(), String> {
    let read = std::fs::read_dir(folder).and_then(|mut listed| listed.next().transpose());
    match read {
        Err(cause) if cfg!(target_os = "macos") && is_refusal(&cause) => {
            Err(say(key::FIRST_RUN_DOCUMENTS_REFUSED).to_owned())
        }
        // Anything else is found, and said, as the folder is opened.
        _ => Ok(()),
    }
}

fn is_refusal(cause: &std::io::Error) -> bool {
    cause.kind() == std::io::ErrorKind::PermissionDenied
}

/// The themes to pick from: the ones with a painting, and after the first of them the app's own
/// plain colours. A person who chose one before, `worn`, begins with it.
fn themes(worn: &str) -> Vec<Theme> {
    let theme = |id: &str, name: &str, title: Title| Theme {
        id: id.to_owned(),
        name: name.to_owned(),
        title,
    };
    let mut themes: Vec<Theme> = crate::skin::shipped::titles()
        .map(|(id, name, title)| theme(id, name, title.clone()))
        .collect();
    themes.sort_by_key(|theme| theme.id != FIRST_THEME);
    let plain = theme(PLAIN_THEME, NAME, Title::default());
    themes.insert(themes.len().min(1), plain);
    if worn != PLAIN_THEME {
        themes.sort_by_key(|theme| theme.id != worn);
    }
    themes
}

/// The agents picked before in the settings file `file` (`keep_picks`), by a person who quit before
/// the end.
fn kept_picks(file: &Path) -> Vec<Agent> {
    let settings = crate::settings::file::read(file).unwrap_or_default();
    let picked = |command: &String| {
        let mut offered = Agent::PICKED_FROM.into_iter();
        offered.find(|&agent| start::plain(agent) == command)
    };
    let listed = Listed::read(&settings);
    listed.commands.iter().filter_map(picked).collect()
}

/// Keeps `picks` in the settings file `file` as commands the new-session menu lists, in place of
/// those of them it had. What else is listed there stays.
fn keep_picks(file: &Path, picks: &[Agent]) -> std::io::Result<()> {
    let settings = crate::settings::file::read(file).map_err(std::io::Error::other)?;
    let mut listed = Listed::read(&settings);
    let offered = Agent::PICKED_FROM.map(start::plain);
    listed
        .commands
        .retain(|command| !offered.contains(&command.as_str()));
    for command in picks.iter().map(|&agent| start::plain(agent)) {
        if let Some((with, _)) = listed.clone().added(command) {
            listed = with;
        }
    }
    crate::settings::file::write_keys(file, listed.values())
}

#[cfg(all(test, unix))]
mod tests;
