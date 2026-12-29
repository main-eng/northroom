//! What a conversation's agent is set to, in its message box before the buttons at the right
//! (ADR-0020): its model, as the agent names it, and the menu a press on it opens, which has how
//! hard it thinks and its mode too. Beside the model is only what is set for this conversation
//! alone (`alone`): a mode a new one would not open with, or the hardest thinking. The start box
//! says the model of the conversation it would start (`sessions::begin`), where the menu also
//! lists the other agents.
//!
//! Until an agent is open, and set to what the person last picked, the box names what its next
//! conversation opens with (`history::opens_with`), which no press acts on yet. Shift-Tab sets
//! the mode to the next of its values. The same values are listed by typing an option's name
//! after the mark that begins a command (`commands`).

use super::footer::width_of;
use super::layout::BUTTON;
use crate::board::card::{Font, Mark, Measure};
use crate::board::Frame;
use crate::menus::{Entry, Menu};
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
/// The most models the menu lists before the rest go in a menu of their own, and how wide it is.
const MODELS_MOST: usize = 5;
const MENU_WIDE: f64 = 232.0;
/// The most letters the efforts have together where they are side by side in the menu. With more
/// each has a row.
const LETTERS_MOST: usize = 44;
/// The room between the menu and what it opens over.
const MENU_OVER: f64 = 8.0;
/// What an entry of a menu here begins with, and what parts its option from the value it sets.
const ENTRY: &str = "option:";
const SETS: char = '\n';

/// One of the box's words, which a press lists the values of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// The model, whose menu has the effort and the mode too; before a session, the agent.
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
    let is_carried = role == Role::Effort && now != MOST;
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

/// The entry that sets `setting` to `value`, ticked while it is set to it.
fn entry(setting: &Setting, value: &Value) -> Entry {
    let id = format!("{ENTRY}{}{SETS}{}", setting.id, value.id);
    Entry::item(id, name_of(value)).ticked(value.id == setting.current)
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

/// The menu a press on the model opens: the models of `settings`, the efforts, the mode with the
/// others in a menu of their own, and before a session the `agents` one can start with.
pub fn menu(settings: &[Setting], agents: Vec<Entry>, language: &str) -> Menu {
    let mut menu = Menu::new("", Vec::new()).wide(MENU_WIDE);
    menu.quiet_labels = true;
    let says = |key| strings::text(language, key);
    if let Some(model) = of(settings, Role::Model) {
        headed(&mut menu, says(key::SESSIONS_OPTIONS_MODEL));
        models(&mut menu, model, says(key::SESSIONS_OPTIONS_MORE));
    }
    if let Some(effort) = of(settings, Role::Effort) {
        headed(&mut menu, &effort_heading(effort, language));
        efforts(&mut menu, effort);
    }
    if let Some(mode) = of(settings, Role::Mode) {
        headed(&mut menu, says(key::SESSIONS_OPTIONS_MODES));
        let now = current(settings, Role::Mode).unwrap_or(&mode.current);
        menu.entries.push(Entry::submenu(now, mode_menu(mode)));
    }
    if !agents.is_empty() {
        headed(&mut menu, says(key::SESSIONS_OPTIONS_AGENT));
        menu.entries.extend(agents);
    }
    menu
}

/// The menu of the mode, which a press on its name opens too: its values, each with what the
/// agent says of it.
pub fn mode_menu(mode: &Setting) -> Menu {
    let row = |value: &Value| entry(mode, value).detail(value.about.clone());
    Menu::new("", mode.values.iter().map(row).collect()).wide(MENU_WIDE)
}

/// Begins a part of `menu` under `heading`.
fn headed(menu: &mut Menu, heading: &str) {
    if !menu.entries.is_empty() {
        menu.entries.push(Entry::separator());
    }
    menu.entries.push(Entry::label(heading));
}

/// Adds the values of `model` to `menu`: the first the agent lists and the one it is set to, then
/// the others in a menu titled `more`.
fn models(menu: &mut Menu, model: &Setting, more: &str) {
    // One more row is no longer than the row that would list it.
    let most = match model.values.len() {
        count if count <= MODELS_MOST + 1 => count,
        _ => MODELS_MOST,
    };
    let (shown, rest): (Vec<_>, Vec<_>) = model
        .values
        .iter()
        .enumerate()
        .partition(|(at, value)| *at < most || value.id == model.current);
    let rows = |values: Vec<(usize, &Value)>| -> Vec<Entry> {
        values
            .into_iter()
            .map(|(_, value)| entry(model, value))
            .collect()
    };
    menu.entries.extend(rows(shown));
    if !rest.is_empty() {
        let rest = Menu::new(more, rows(rest));
        menu.entries.push(Entry::submenu(more, rest));
    }
}

/// Adds the values of `effort` to `menu`, side by side where there is room.
fn efforts(menu: &mut Menu, effort: &Setting) {
    let letters: usize = effort
        .values
        .iter()
        .map(|value| name_of(value).chars().count())
        .sum();
    let first = menu.entries.len();
    let rows = effort.values.iter().map(|value| entry(effort, value));
    menu.entries.extend(rows);
    if letters <= LETTERS_MOST {
        menu.beside.extend(first + 1..menu.entries.len());
    }
}

/// What the efforts are listed under, which says of the hardest that new sessions do not start
/// with it once it is picked.
fn effort_heading(effort: &Setting, language: &str) -> String {
    let heading = strings::text(language, key::SESSIONS_OPTIONS_EFFORT);
    let most = effort.values.iter().find(|value| value.id == MOST);
    match most {
        Some(most) => strings::format(
            language,
            key::SESSIONS_OPTIONS_EFFORT_MOST,
            &[("effort", heading), ("most", name_of(most))],
        ),
        None => heading.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::{Check, Kind as Row};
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
            MOST,
            &[("high", "High"), (MOST, "Max")],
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

    #[test]
    fn the_menu_lists_models_efforts_side_by_side_and_the_agents_to_start() {
        let live = live();
        let agents = vec![Entry::item("begin:claude", "claude").ticked(true)];
        // The box a session begins in has no mode to set.
        let menu = menu(&live.settings[..3], agents, "en");
        assert_eq!(
            titles(&menu),
            [
                "Model",
                "Opus 5.5",
                "Fable 5.2",
                "-",
                "Effort",
                "Low",
                "High",
                "-",
                "Agent",
                "claude"
            ]
        );
        let ticked: Vec<&str> = menu
            .entries
            .iter()
            .filter(|entry| entry.check == Check::On)
            .map(|entry| entry.title.as_str())
            .collect();
        assert_eq!(ticked, ["Fable 5.2", "High", "claude"]);
        // Each effort after the first is on the first one's line.
        assert_eq!(menu.beside, [6]);
        assert_eq!(picked(&menu.entries[1].id), Some(("model", "opus")));
        assert_eq!(picked(&menu.entries[5].id), Some(("effort", "low")));
        assert_eq!(picked("begin:claude"), None);

        // In a session there is no agent to choose, the mode it is in lists the others, and the
        // hardest effort is that session's.
        let mut settings = live.settings.clone();
        let most = setting(
            "effort",
            Role::Effort,
            "max",
            &[("low", "Low"), ("max", "Max")],
        );
        settings[1] = most;
        let menu = super::menu(&settings, Vec::new(), "en");
        assert_eq!(titles(&menu)[4], "Effort · Max is for this session only");
        assert_eq!(titles(&menu)[6..], ["Max", "-", "Mode · Shift-Tab", "Auto"]);
        let modes = menu.entries[9].submenu.as_ref();
        assert_eq!(modes, Some(&mode_menu(&settings[3])));
        // Efforts with long names have a row each.
        let long = [
            "As little as it can",
            "As much as it takes",
            "Without an end",
        ];
        let long: Vec<(&str, &str)> = long.iter().map(|name| (*name, *name)).collect();
        let effort = setting("effort", Role::Effort, long[0].0, &long);
        assert!(super::menu(&[effort], Vec::new(), "en").beside.is_empty());
    }

    #[test]
    fn the_models_past_the_first_few_are_in_a_menu_of_their_own_but_for_the_one_in_use() {
        let names: Vec<String> = (1..=9).map(|at| format!("Model {at}")).collect();
        let values: Vec<(&str, &str)> = names
            .iter()
            .map(|name| (name.as_str(), name.as_str()))
            .collect();
        let of = |current: &str, count: usize| {
            let model = setting("model", Role::Model, current, &values[..count]);
            menu(&[model], Vec::new(), "en")
        };
        // Six are no longer than five and the row that would list the sixth.
        assert_eq!(titles(&of("Model 1", 6)).len(), 7);
        let menu = of("Model 8", 9);
        assert_eq!(
            titles(&menu),
            [
                "Model",
                "Model 1",
                "Model 2",
                "Model 3",
                "Model 4",
                "Model 5",
                "Model 8",
                "More models"
            ]
        );
        let more = menu.entries.last().and_then(|entry| entry.submenu.as_ref());
        assert_eq!(
            titles(more.expect("the others")),
            ["Model 6", "Model 7", "Model 9"]
        );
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
