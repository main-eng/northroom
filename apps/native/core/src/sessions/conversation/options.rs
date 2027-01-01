//! What a conversation's agent is set to, in its message box before the buttons at the right
//! (ADR-0020): its model, as the agent names it, and the menu a press on it opens, which has how
//! hard it thinks too. Beside the model is only what is set for this conversation alone (`alone`):
//! a mode a new one begun the same way would not open with, or the hardest thinking. The start
//! box says the model of the conversation it would start (`sessions::begin`), where the menu also
//! has the other agents.
//!
//! Until an agent is open, and set to what the person last picked, the box names what its next
//! conversation opens with (`history::opens_with`), which no press acts on yet. Shift-Tab sets
//! the mode to the next of its values. The same values are listed by typing an option's name
//! after the mark that begins a command (`commands`).

use super::footer::width_of;
use super::layout::BUTTON;
use crate::board::card::{Font, Mark, Measure};
use crate::board::Frame;
use crate::menus::{Check, Entry, Menu, Slide};
use crate::sessions::history::{Live, Role, Setting, Value};
use crate::strings::{self, key};
use crate::theme::Token;
use northroom_bridge::next::MOST;

/// The size of the words' type and its line.
const TYPE: (f64, f64) = (13.0, 20.0);
/// The room either side of a word that a press on it takes in, and between the model and the
/// effort, which one press acts on.
const PRESS_IN: f64 = 8.0;
const APART: f64 = 5.0;
/// The least room a model's name is cut to: with less the box says nothing.
const NAME_LEAST: f64 = 48.0;
/// The most models the menu lists before the rest go in a menu of their own, and the least it is
/// wide.
const MODELS_MOST: usize = 4;
const MENU_WIDE: f64 = 232.0;
/// What agents list among their models or their efforts for what they would pick themselves: a
/// second name of one listed beside it, and so not one of the first models or a step of the efforts.
const DEFAULT: &str = "default";
/// What Codex lists among its efforts that is not how hard it thinks but that it goes on by itself.
const PERSISTENT: &str = "persistent";
/// The room between the menu and what it opens over.
const MENU_OVER: f64 = 8.0;
/// What an entry of a menu here begins with, and what parts its option from the value it sets.
const ENTRY: &str = "option:";
const SETS: char = '\n';

/// One of the box's words, which a press lists the values of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// The model, whose menu has the effort too, and before a session the agent.
    Model,
    /// The mode, while it is named.
    Mode,
}

/// The names the box shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Names<'a> {
    /// The model; for an agent that has none, the effort; and before a session with an agent that
    /// never had one, its own name.
    pub model: Option<&'a str>,
    /// The effort beside the model, and the mode, while they are for this conversation alone. An
    /// agent with neither a model nor an effort has its mode named always: it has no other word.
    pub effort: Option<&'a str>,
    pub mode: Option<&'a str>,
}

/// The words as they are drawn, from the left end of their row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub marks: Vec<(Mark, Frame)>,
    /// Where a press on each lands.
    pub words: Vec<(Which, Frame)>,
    pub width: f64,
}

/// Whether the agent of `live` is still opening: an open one says what it is set to, what it
/// takes or which conversations it had. Which account it is signed in to it says before. One
/// open is still being set to what the person last picked for a moment (`Live::settles`).
pub fn opens(live: &Live) -> bool {
    let says_nothing =
        live.settings.is_empty() && live.commands.is_empty() && live.earlier.is_empty();
    says_nothing || live.settles
}

/// What a conversation begun as the one of `live` was opens with: what the agent's new ones do,
/// `next`, and over it what the command that began it asks for (`Live::asked`), which the person
/// asked for by starting it. An option `next` has not is taken from those of `live`, and a value
/// the agent does not list is passed over.
pub fn usual(next: &[Setting], live: &Live) -> Vec<Setting> {
    let mut usual = next.to_vec();
    for (id, value) in &live.asked {
        let lists = |setting: &Setting| {
            setting.id == *id && setting.values.iter().any(|one| one.id == *value)
        };
        if !usual.iter().any(|setting| setting.id == *id) {
            let listed = live.settings.iter().find(|setting| lists(setting));
            usual.extend(listed.cloned());
        }
        if let Some(setting) = usual.iter_mut().find(|setting| lists(setting)) {
            setting.current.clone_from(value);
        }
    }
    usual
}

/// The first of `settings` with `role`.
fn of(settings: &[Setting], role: Role) -> Option<&Setting> {
    settings.iter().find(|setting| setting.role == role)
}

fn name_of(value: &Value) -> &str {
    match value.name.as_str() {
        "" => value.id.as_str(),
        name => name,
    }
}

/// What the agent calls the value its option with `role` has now. `None` for a value it does not
/// list.
fn current(settings: &[Setting], role: Role) -> Option<&str> {
    let setting = of(settings, role)?;
    let value = setting
        .values
        .iter()
        .find(|value| value.id == setting.current)?;
    Some(name_of(value))
}

/// What `settings` have for `role` in this conversation alone, where a new one opens with
/// `usual`: another mode, or the hardest thinking. Any other effort is what the next one opens
/// with (`next::CARRIED`).
fn alone<'a>(settings: &'a [Setting], usual: &[Setting], role: Role) -> Option<&'a str> {
    let now = &of(settings, role)?.current;
    let is_usual = of(usual, role).is_some_and(|usual| usual.current == *now);
    let is_carried = role == Role::Effort && !MOST.contains(&now.as_str());
    match is_usual || is_carried {
        true => None,
        false => current(settings, role),
    }
}

impl<'a> Names<'a> {
    /// The names of what `settings` are set to, where a new conversation opens with `usual`.
    pub fn of(settings: &'a [Setting], usual: &[Setting]) -> Self {
        let model = current(settings, Role::Model);
        let named = model.or_else(|| current(settings, Role::Effort));
        Self {
            model: named,
            effort: model.and_then(|_| alone(settings, usual, Role::Effort)),
            mode: match named {
                Some(_) => alone(settings, usual, Role::Mode),
                None => current(settings, Role::Mode),
            },
        }
    }
}

/// All that `settings` are set to, for the pointer resting on the box's words: the model, the
/// effort and the mode.
pub fn said(settings: &[Setting]) -> String {
    let roles = [Role::Model, Role::Effort, Role::Mode];
    let names = roles.into_iter().filter_map(|role| current(settings, role));
    names.collect::<Vec<_>>().join(" · ")
}

/// What the pointer resting on the model in a conversation is told: all that `settings` are set to,
/// and what new sessions keep of it, or that the hardest thinking is not kept, where a new one opens
/// with `usual`.
pub fn hint(settings: &[Setting], usual: &[Setting], language: &str) -> String {
    let set = said(settings);
    match alone(settings, usual, Role::Effort) {
        Some(most) => strings::format(
            language,
            key::SESSIONS_OPTIONS_HINT_MOST,
            &[("set", &set), ("most", most)],
        ),
        None => strings::format(language, key::SESSIONS_OPTIONS_HINT, &[("set", &set)]),
    }
}

/// The agent's mode, when it has one: what Shift-Tab changes.
pub fn mode(live: &Live) -> Option<&Setting> {
    of(&live.settings, Role::Mode)
}

/// The value after the one `setting` has, around to its first: what Shift-Tab sets the mode
/// to. `None` for an option with one value, or whose value is not one it lists.
pub fn next_value(setting: &Setting) -> Option<&str> {
    let at = setting
        .values
        .iter()
        .position(|value| value.id == setting.current)?;
    let next = &setting.values[(at + 1) % setting.values.len()];
    (next.id != setting.current).then_some(next.id.as_str())
}

// MARK: In the box

/// Lays `names` out in at most `room`: the mode, then the model with the effort. Where they do
/// not all fit the effort is left out, then the model: a mode that is named is not the usual one,
/// and stays. The one left is cut last.
pub fn lay_out(names: Names, room: f64, measure: &mut Measure) -> Options {
    let quieter = Names {
        effort: None,
        ..names
    };
    let least = Names {
        model: names.model.filter(|_| names.mode.is_none()),
        ..quieter
    };
    [names, quieter, least]
        .into_iter()
        .map(|names| laid(names, f64::INFINITY, measure))
        .find(|laid| laid.width <= room)
        .unwrap_or_else(|| laid(least, room, measure))
}

/// Lays all of `names` out, cut to fit `room`. The model is as quiet as what the empty box says;
/// what is for this conversation alone is not.
fn laid(names: Names, room: f64, measure: &mut Measure) -> Options {
    let mut options = Options::default();
    if room < NAME_LEAST {
        return options;
    }
    let font = Font::sans(TYPE.0, Font::REGULAR);
    let apart = |name| (name, Token::Foreground);
    let mode = names.mode.map(|mode| (Which::Mode, apart(mode), None));
    let model = names.model.map(|model| {
        let model = (model, Token::MutedForeground);
        (Which::Model, model, names.effort.map(apart))
    });
    for (which, name, beside) in mode.into_iter().chain(model) {
        let from = options.width;
        let mut x = from + PRESS_IN;
        for (text, color) in [name].into_iter().chain(beside) {
            let wide = width_of(text, font, measure).min(room - x - PRESS_IN);
            options.marks.push(line(text, font, color, x, wide));
            x += wide + APART;
        }
        options.width = x - APART + PRESS_IN;
        let square = Frame {
            x: from,
            y: 0.0,
            width: options.width - from,
            height: BUTTON,
        };
        options.words.push((which, square));
    }
    options
}

/// `text` in `color`, `wide` across, its left at `x`.
fn line(text: &str, font: Font, color: Token, x: f64, wide: f64) -> (Mark, Frame) {
    let within = Frame {
        x,
        y: (BUTTON - TYPE.1) / 2.0,
        width: wide,
        height: TYPE.1,
    };
    let mark = Mark::Line {
        text: text.to_owned(),
        font,
        color: color.into(),
        x,
        top: within.y,
        line_height: TYPE.1,
        // A little room past the width measured, so the line is never cut for a rounding.
        max_width: wide + 1.0,
    };
    (mark, within)
}

impl Options {
    /// The words with the left end of their row at the corner of `row`.
    pub fn at(mut self, row: Frame) -> Self {
        let moved = |frame: &mut Frame| {
            frame.x += row.x;
            frame.y += row.y;
        };
        for (mark, within) in &mut self.marks {
            moved(within);
            if let Mark::Line { x, top, .. } = mark {
                (*x, *top) = (within.x, within.y);
            }
        }
        self.words.iter_mut().for_each(|(_, square)| moved(square));
        self
    }
}

// MARK: The menus

/// The id of what sets `setting` to `value` (`picked`).
fn id_of(setting: &Setting, value: &Value) -> String {
    format!("{ENTRY}{}{SETS}{}", setting.id, value.id)
}

/// The entry that sets `setting` to `value`, ticked while it is set to it.
fn entry(setting: &Setting, value: &Value) -> Entry {
    Entry::item(id_of(setting, value), name_of(value)).ticked(value.id == setting.current)
}

/// The option and the value the entry `id` of a menu here sets it to.
pub fn picked(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix(ENTRY)?.split_once(SETS)
}

/// The top of a menu `height` tall that opens over a message box whose top, or that of what is
/// over it, is `top`.
pub fn menu_top(top: f64, height: f64) -> f64 {
    (top - MENU_OVER - height).max(0.0)
}

/// The menu a press on the model opens: the models of `settings`, then how hard it thinks and,
/// before a session, the `agents` one can start with, each on one row. `None` for them in one.
/// It has no headings: a model is known by its name, and the other two rows say what they are.
/// The mode is not in it: the plus lists it and Shift-Tab changes it, and one that is unusual is
/// named in the box, where a press lists the others.
pub fn menu(settings: &[Setting], agents: Option<Vec<Entry>>, language: &str) -> Menu {
    let mut menu = Menu::new("", Vec::new()).wide(MENU_WIDE);
    let says = |key| strings::text(language, key);
    if let Some(model) = of(settings, Role::Model) {
        models(&mut menu, model, says(key::SESSIONS_OPTIONS_MORE));
    }
    let effort = of(settings, Role::Effort).and_then(|effort| scale(effort, agents.is_some()));
    let effort = effort.map(|scale| Entry::sliding(says(key::SESSIONS_OPTIONS_EFFORT), scale));
    let agents = agents.unwrap_or_default();
    if menu.entries.is_empty() && effort.is_none() {
        menu.entries = agents;
        return menu;
    }
    let agent = (!agents.is_empty()).then(|| {
        let now = agents.iter().find(|agent| agent.check == Check::On);
        let now = now.map(|agent| agent.title.clone()).unwrap_or_default();
        let agents = Menu::new("", agents);
        Entry::submenu(says(key::SESSIONS_OPTIONS_AGENT), agents).at(now)
    });
    let under: Vec<Entry> = effort.into_iter().chain(agent).collect();
    if !menu.entries.is_empty() && !under.is_empty() {
        menu.entries.push(Entry::separator());
    }
    menu.entries.extend(under);
    menu
}

/// The menu of the mode, which a press on its name opens: its values, each with what the
/// agent says of it.
pub fn mode_menu(mode: &Setting) -> Menu {
    let row = |value: &Value| entry(mode, value).detail(value.about.clone());
    Menu::new("", mode.values.iter().map(row).collect()).wide(MENU_WIDE)
}

/// Adds the values of `model` to `menu`: the first few the agent lists and the one it is set to,
/// then the others in a menu titled `more`.
fn models(menu: &mut Menu, model: &Setting, more: &str) {
    let named = model.values.iter().filter(|value| value.id != DEFAULT);
    let first: Vec<&str> = named
        .take(MODELS_MOST)
        .map(|value| value.id.as_str())
        .collect();
    let is_shown = |value: &&Value| first.contains(&value.id.as_str()) || value.id == model.current;
    let (shown, rest): (Vec<&Value>, Vec<&Value>) = model.values.iter().partition(is_shown);
    let rows = |values: Vec<&Value>| -> Vec<Entry> {
        let row = |value| entry(model, value);
        values.into_iter().map(row).collect()
    };
    // One more row is no longer than the row that would list it.
    if rest.len() < 2 {
        menu.entries.extend(rows(model.values.iter().collect()));
        return;
    }
    menu.entries.extend(rows(shown));
    let rest = Menu::new(more, rows(rest));
    menu.entries.push(Entry::submenu(more, rest));
}

/// The scale `effort` is slid along: the efforts the agent lists, which are from the least up.
/// Before a session (`begins`) without the hardest, which is for one conversation alone and would
/// not be kept for the next (`northroom_bridge::next::pick`). `None` with nothing to choose. What is
/// not on it is set by typing the option's name (`commands`).
fn scale(effort: &Setting, begins: bool) -> Option<Slide> {
    let is_step = |value: &&Value| match value.id.as_str() {
        DEFAULT | PERSISTENT => false,
        id => !begins || !MOST.contains(&id) || effort.current == id,
    };
    let steps: Vec<&Value> = effort.values.iter().filter(is_step).collect();
    if steps.len() < 2 {
        return None;
    }
    let now = effort
        .values
        .iter()
        .find(|value| value.id == effort.current);
    Some(Slide {
        at: steps.iter().position(|value| value.id == effort.current),
        steps: steps
            .into_iter()
            .map(|value| (id_of(effort, value), name_of(value).to_owned()))
            .collect(),
        off: now.map(name_of).unwrap_or_default().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::Kind as Row;
    use crate::sessions::history::Kind;
    use crate::text::typeset::measure;

    fn setting(id: &str, role: Role, current: &str, values: &[(&str, &str)]) -> Setting {
        Setting {
            id: id.to_owned(),
            name: String::new(),
            current: current.to_owned(),
            values: values
                .iter()
                .map(|(id, name)| Value {
                    id: (*id).to_owned(),
                    name: (*name).to_owned(),
                    about: String::new(),
                })
                .collect(),
            kind: Kind::Choice,
            role,
        }
    }

    /// An agent as Claude's adapter says it is set: its options in the adapter's order.
    fn live() -> Live {
        Live {
            settings: vec![
                setting(
                    "model",
                    Role::Model,
                    "fable",
                    &[("opus", "Opus 5.5"), ("fable", "Fable 5.2")],
                ),
                setting(
                    "effort",
                    Role::Effort,
                    "high",
                    &[("low", "Low"), ("high", "High")],
                ),
                setting("fast", Role::Other, "off", &[("off", "Off"), ("on", "On")]),
                setting(
                    "mode",
                    Role::Mode,
                    "auto",
                    &[("default", "Manual"), ("plan", "Plan"), ("auto", "Auto")],
                ),
            ],
            ..Live::default()
        }
    }

    fn texts(options: &Options) -> Vec<&str> {
        fn text((mark, _): &(Mark, Frame)) -> &str {
            let Mark::Line { text, .. } = mark else {
                panic!("a line of words");
            };
            text
        }
        options.marks.iter().map(text).collect()
    }

    /// Those settings as a conversation has them where a new one opens in Manual.
    fn laid(settings: &[Setting], room: f64) -> Options {
        let mut usual = live().settings;
        usual[3].current = "default".to_owned();
        lay_out(Names::of(settings, &usual), room, &mut measure)
    }

    /// `live` with the hardest thinking picked.
    fn hardest() -> Live {
        let mut live = live();
        live.settings[1] = setting(
            "effort",
            Role::Effort,
            "max",
            &[("high", "High"), ("max", "Max")],
        );
        live
    }

    #[test]
    fn the_box_names_the_model_and_beside_it_only_what_is_for_this_conversation_alone() {
        let live = live();
        let named = |settings: &[Setting], usual: &[Setting]| {
            let options = lay_out(Names::of(settings, usual), 400.0, &mut measure);
            texts(&options)
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        // As a new one opens: the model alone, whatever the mode and the effort are.
        assert_eq!(named(&live.settings, &live.settings), ["Fable 5.2"]);
        // So is Codex's step past the hardest.
        let ultra = [live.settings[0].clone(), efforts("ultra")];
        assert_eq!(named(&ultra, &live.settings), ["Fable 5.2", "Ultra"]);
        // An effort picked here is what the next one opens with, so it is not said.
        let mut picked = live.settings.clone();
        picked[1].current = "low".to_owned();
        assert_eq!(named(&picked, &live.settings), ["Fable 5.2"]);
        // Another mode is, until it is the usual one again, and so is the hardest thinking.
        picked[3].current = "plan".to_owned();
        assert_eq!(named(&picked, &live.settings), ["Plan", "Fable 5.2"]);
        let hardest = hardest().settings;
        assert_eq!(named(&hardest, &live.settings), ["Fable 5.2", "Max"]);
        // Where the agent's own settings have that, a new one has it too.
        assert_eq!(named(&hardest, &hardest), ["Fable 5.2"]);
        // What a new one opens with is not known: the mode is said.
        assert_eq!(named(&live.settings, &[]), ["Auto", "Fable 5.2"]);
        // The pointer resting on the words is told all of it.
        assert_eq!(said(&live.settings), "Fable 5.2 · High · Auto");
        assert_eq!(
            hint(&hardest, &live.settings, "en"),
            "Fable 5.2 · Max · Auto. Max is for this session only."
        );
        let kept = "the model and effort you pick.";
        assert!(hint(&live.settings, &live.settings, "en").ends_with(kept));
        // Where a new session has it too, it is not for this one only.
        assert!(hint(&hardest, &hardest, "en").ends_with(kept));
        assert_eq!(said(&live.settings[2..3]), "");
    }

    #[test]
    fn the_mode_the_model_and_the_effort_are_in_that_order_as_the_agent_names_them() {
        let live = hardest();
        let options = laid(&live.settings, 400.0);
        assert_eq!(texts(&options), ["Auto", "Fable 5.2", "Max"]);
        // What is for this conversation alone stands out, and the model does not.
        let colors: Vec<_> = options
            .marks
            .iter()
            .map(|(mark, _)| match mark {
                Mark::Line { color, .. } => *color,
                _ => panic!("a line of words"),
            })
            .collect();
        let (out, quiet) = (Token::Foreground.into(), Token::MutedForeground.into());
        assert!(colors == [out, quiet, Token::Foreground.into()]);
        // The model and the effort are one press, the mode another, side by side.
        let [(Which::Mode, mode), (Which::Model, model)] = options.words[..] else {
            panic!("{:?}", options.words);
        };
        assert_eq!((mode.x, mode.x + mode.width), (0.0, model.x));
        assert_eq!(model.x + model.width, options.width);
        assert!(options.width < 200.0, "{}", options.width);
        // Put in their row, marks and presses go together.
        let row = Frame {
            x: 500.0,
            y: 700.0,
            width: options.width,
            height: BUTTON,
        };
        let there = options.clone().at(row);
        assert_eq!(there.words[1].1.x, 500.0 + model.x);
        for ((mark, within), (_, was)) in there.marks.iter().zip(&options.marks) {
            let Mark::Line { x, top, .. } = mark else {
                panic!("a line of words");
            };
            assert_eq!((*x, *top), (within.x, within.y));
            assert_eq!((within.x, within.y), (was.x + 500.0, was.y + 700.0));
        }

        // A value the agent does not list is not named.
        let mut unlisted = live.clone();
        unlisted.settings[3].current = "ultra".to_owned();
        assert_eq!(
            texts(&laid(&unlisted.settings, 400.0)),
            ["Fable 5.2", "Max"]
        );
        // One with an effort and no model names that; one with a mode alone, that, though it is
        // the usual one; none, nothing.
        assert_eq!(texts(&laid(&live.settings[1..3], 400.0)), ["Max"]);
        let mut usual = live.settings[3].clone();
        usual.current = "default".to_owned();
        assert_eq!(texts(&laid(&[usual], 400.0)), ["Manual"]);
        assert_eq!(laid(&[], 400.0), Options::default());
    }

    #[test]
    fn with_little_room_the_effort_goes_first_then_the_model_and_an_unusual_mode_stays() {
        let live = hardest();
        let all = laid(&live.settings, f64::INFINITY);
        // The same words come of the room they were found to take.
        assert_eq!(laid(&live.settings, all.width), all);
        let fewer = laid(&live.settings, all.width - 1.0);
        assert_eq!(texts(&fewer), ["Auto", "Fable 5.2"]);
        let fewest = laid(&live.settings, fewer.width - 1.0);
        assert_eq!(texts(&fewest), ["Auto"]);
        // With the usual mode the model is the one that stays, cut to the room.
        let mut usual = live.settings.clone();
        usual[3].current = "default".to_owned();
        let whole = laid(&usual[..1], f64::INFINITY);
        let cut = laid(&usual, whole.width - 10.0);
        assert_eq!(texts(&cut), ["Fable 5.2"]);
        assert_eq!(cut.width, whole.width - 10.0);
        assert_eq!(laid(&live.settings, 20.0), Options::default());
        assert_eq!(laid(&live.settings, 0.0), Options::default());
    }

    #[test]
    fn an_agent_opens_until_it_says_what_it_is_set_to_or_takes() {
        let mut opening = Live::default();
        assert!(opens(&opening));
        // Who is signed in is said first.
        opening.signs_out = true;
        assert!(opens(&opening));
        let settling = Live {
            settles: true,
            ..live()
        };
        assert!(opens(&settling) && !opens(&live()));
        opening.commands.push(crate::sessions::history::Command {
            name: "review".to_owned(),
            input: false,
            about: String::new(),
        });
        assert!(!opens(&opening));
    }

    fn titles(menu: &Menu) -> Vec<&str> {
        fn title(entry: &Entry) -> &str {
            match entry.kind {
                Row::Separator => "-",
                _ => &entry.title,
            }
        }
        menu.entries.iter().map(title).collect()
    }

    /// An effort set to `current`, of those Claude's adapter and Codex's list between them.
    fn efforts(current: &str) -> Setting {
        let names = [
            ("default", "Default"),
            ("low", "Low"),
            ("high", "High"),
            ("max", "Max"),
            ("ultra", "Ultra"),
            ("persistent", "Persistent"),
        ];
        setting("effort", Role::Effort, current, &names)
    }

    #[test]
    fn the_menu_is_the_models_then_one_row_for_the_effort_and_one_for_the_agent() {
        let live = live();
        // In a session: no headings, no agent to choose, and no mode, which the plus lists.
        let menu = super::menu(&live.settings, None, "en");
        assert_eq!(titles(&menu), ["Opus 5.5", "Fable 5.2", "-", "Effort"]);
        assert_eq!(menu.entries[1].check, Check::On);
        assert_eq!(picked(&menu.entries[0].id), Some(("model", "opus")));
        let scale = menu.entries[3].slide.as_ref().expect("a scale");
        assert_eq!((scale.at, scale.now()), (Some(1), "High"));
        assert_eq!(picked(&scale.steps[0].0), Some(("effort", "low")));

        // Before one, the agent it starts with, and the others behind it.
        let agents = || {
            vec![
                Entry::item("begin:claude", "claude").ticked(true),
                Entry::item("begin:codex", "codex"),
            ]
        };
        let menu = super::menu(&live.settings, Some(agents()), "en");
        assert_eq!(titles(&menu)[2..], ["-", "Effort", "Agent"]);
        assert_eq!(menu.entries[4].shortcut, "claude");
        let others = menu.entries[4].submenu.as_ref().expect("the agents");
        assert_eq!(titles(others), ["claude", "codex"]);
        assert_eq!(picked("begin:claude"), None);
        // With nothing else to choose they are the menu, and with no other there is none of them.
        let alone = super::menu(&[], Some(agents()), "en");
        assert_eq!(titles(&alone), ["claude", "codex"]);
        let one = super::menu(&live.settings, Some(Vec::new()), "en");
        assert_eq!(titles(&one).last(), Some(&"Effort"));
        // An agent with an effort and no model has that row alone.
        assert_eq!(
            titles(&super::menu(&live.settings[1..2], None, "en")),
            ["Effort"]
        );
    }

    #[test]
    fn the_effort_s_scale_has_what_is_harder_than_the_last_and_nothing_else() {
        let steps = |scale: &Slide| -> Vec<String> {
            scale.steps.iter().map(|(_, name)| name.clone()).collect()
        };
        let session = scale(&efforts("high"), false).expect("a scale");
        assert_eq!(steps(&session), ["Low", "High", "Max", "Ultra"]);
        assert_eq!(session.now(), "High");
        // Before a session the hardest would not be kept, so it is not offered, unless the
        // agent's own settings have it.
        let begins = scale(&efforts("high"), true).expect("a scale");
        assert_eq!(steps(&begins), ["Low", "High"]);
        let theirs = scale(&efforts("max"), true).expect("a scale");
        assert_eq!((theirs.at, theirs.now()), (Some(2), "Max"));
        // At what is not on it, it is at no step and says what it is at.
        for (current, name) in [("default", "Default"), ("persistent", "Persistent")] {
            let off = scale(&efforts(current), false).expect("a scale");
            assert_eq!((off.at, off.now()), (None, name));
        }
        // One effort is nothing to choose.
        let one = [("default", "Default"), ("low", "Low")];
        assert_eq!(
            scale(&setting("effort", Role::Effort, "low", &one), false),
            None
        );
    }

    #[test]
    fn the_models_past_the_first_few_are_in_a_menu_of_their_own_but_for_the_one_in_use() {
        let names: Vec<String> = (1..=9).map(|at| format!("Model {at}")).collect();
        let mut values = vec![("default", "Default (recommended)")];
        values.extend(names.iter().map(|name| (name.as_str(), name.as_str())));
        let of = |current: &str, values: &[(&str, &str)]| {
            menu(
                &[setting("model", Role::Model, current, values)],
                None,
                "en",
            )
        };
        let more = |menu: &Menu| -> Vec<String> {
            let more = menu.entries.last().and_then(|entry| entry.submenu.clone());
            let more = more.expect("the others");
            titles(&more).into_iter().map(str::to_owned).collect()
        };
        // Five are no longer than four and the row that would list the fifth.
        assert_eq!(titles(&of("Model 1", &values[1..6])).len(), 5);
        assert_eq!(titles(&of("Model 1", &values[..5])).len(), 5);
        let menu = of("Model 8", &values);
        let first = ["Model 1", "Model 2", "Model 3", "Model 4"];
        assert_eq!(titles(&menu)[..4], first);
        assert_eq!(titles(&menu)[4..], ["Model 8", "More models"]);
        // The agent's own pick is another name of one of them, and is with the others.
        let rest = [
            "Default (recommended)",
            "Model 5",
            "Model 6",
            "Model 7",
            "Model 9",
        ];
        assert_eq!(more(&menu), rest);
        // Until it is the one in use.
        let default = of("default", &values);
        assert_eq!(titles(&default)[0], "Default (recommended)");
        assert_eq!(titles(&default)[1..5], first);
        assert_eq!(more(&default).len(), 5);
    }

    #[test]
    fn the_mode_s_menu_says_what_each_does() {
        let mut live = live();
        live.settings[3].values[1].about = "Plans before it edits".to_owned();
        let menu = mode_menu(mode(&live).expect("a mode"));
        assert_eq!(titles(&menu), ["Manual", "Plan", "Auto"]);
        assert_eq!(menu.entries[1].detail, "Plans before it edits");
        assert_eq!(menu.entries[2].check, Check::On);
        assert_eq!(picked(&menu.entries[1].id), Some(("mode", "plan")));
    }

    #[test]
    fn shift_tab_sets_the_mode_to_the_next_of_its_values_and_around() {
        let mut live = live();
        let next = |live: &Live| mode(live).and_then(next_value).map(str::to_owned);
        assert_eq!(mode(&live).map(|mode| mode.id.as_str()), Some("mode"));
        // Auto is the last: around to the first.
        assert_eq!(next(&live).as_deref(), Some("default"));
        live.settings[3].current = "default".to_owned();
        assert_eq!(next(&live).as_deref(), Some("plan"));
        // One value, or a value it does not list, is set to nothing else.
        live.settings[3].current = "other".to_owned();
        assert_eq!(next(&live), None);
        live.settings[3] = setting("mode", Role::Mode, "plan", &[("plan", "Plan")]);
        assert_eq!(next(&live), None);
        live.settings.pop();
        assert_eq!(next(&live), None);
    }
}
