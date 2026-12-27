//! What the person changed of a theme, kept apart from the theme itself (ADR-0027).
//!
//! A look is the theme as its maker made it (`Given`), then the person's changes to that theme
//! (`Changes`), then the app's own rules (`theme::derive`). The settings file holds the changes
//! alone, by theme: a theme that is updated brings everything the person left alone, a change
//! taken away shows the theme's own again, and a theme put back on has its changes still.
//!
//! ```json
//! { "skin": "ronin",
//!   "changes": { "ronin": { "dark": { "accent": "#B79BFF" }, "picture": 60 } } }
//! ```

use super::{accent_color, accent_for_color, well_formed, ThemeChoice, NEUTRAL};
use crate::skin::glass;
use crate::theme::Mode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Every theme's changes, by `Skin::key`.
pub type ByTheme = BTreeMap<String, Changes>;

/// What a person can change of one mode of a theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Accent,
    Cta,
    Background,
    Foreground,
    Contrast,
    NeedsYou,
    Finished,
    Working,
    Idle,
    /// The terminal's sixteen colours: only the settings file changes them.
    Terminal,
}

impl Field {
    pub const ALL: [Self; 10] = [
        Self::Accent,
        Self::Cta,
        Self::Background,
        Self::Foreground,
        Self::Contrast,
        Self::NeedsYou,
        Self::Finished,
        Self::Working,
        Self::Idle,
        Self::Terminal,
    ];

    /// Its name in a control's action, `appearance.<mode>.<name>`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Accent => "accent-color",
            Self::Cta => "cta",
            Self::Background => "background",
            Self::Foreground => "foreground",
            Self::Contrast => "contrast",
            Self::NeedsYou => "needs-you",
            Self::Finished => "finished",
            Self::Working => "working",
            Self::Idle => "idle",
            Self::Terminal => "terminal",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.name() == name)
    }
}

/// One mode's changes. A key a later version wrote is kept as it is (`other`), so an older app
/// that saves its own change loses none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModeChanges {
    /// `#RRGGBB`, or the id of a named accent (`ACCENTS`). `neutral`, here and in `cta`, is the
    /// text's colour, whatever that is changed to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foreground: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contrast: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needs_you: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<Vec<String>>,
    /// These are every colour of a file from 1.15 or before (`Copied`), the theme's own among
    /// them until the theme has its colours to tell them by.
    #[serde(skip_serializing_if = "super::is_off")]
    pub copied: bool,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl ModeChanges {
    /// The colour changes, each beside the field it changes.
    fn colour(&mut self, field: Field) -> Option<&mut Option<String>> {
        Some(match field {
            Field::Accent => &mut self.accent,
            Field::Cta => &mut self.cta,
            Field::Background => &mut self.background,
            Field::Foreground => &mut self.foreground,
            Field::NeedsYou => &mut self.needs_you,
            Field::Finished => &mut self.finished,
            Field::Working => &mut self.working,
            Field::Idle => &mut self.idle,
            Field::Contrast | Field::Terminal => return None,
        })
    }

    pub fn has(&self, field: Field) -> bool {
        match field {
            Field::Accent => self.accent.is_some(),
            Field::Cta => self.cta.is_some(),
            Field::Background => self.background.is_some(),
            Field::Foreground => self.foreground.is_some(),
            Field::Contrast => self.contrast.is_some(),
            Field::NeedsYou => self.needs_you.is_some(),
            Field::Finished => self.finished.is_some(),
            Field::Working => self.working.is_some(),
            Field::Idle => self.idle.is_some(),
            Field::Terminal => self.terminal.is_some(),
        }
    }

    pub fn clear(&mut self, field: Field) {
        match field {
            Field::Contrast => self.contrast = None,
            Field::Terminal => self.terminal = None,
            colour => {
                if let Some(slot) = self.colour(colour) {
                    *slot = None;
                }
            }
        }
    }

    /// Changes `field` to `value` as a control hands it over: a colour, or a contrast. Whether
    /// it is one. `now` is the look the person sees: an accent or a call to action picked in the
    /// text's colour is monochrome, and follows the text from then on.
    pub fn set(&mut self, field: Field, value: &str, now: &ThemeChoice) -> bool {
        if field == Field::Contrast {
            let read = value.parse::<f64>().ok().filter(|read| read.is_finite());
            self.contrast = read
                .map(|contrast| contrast.clamp(0.0, 100.0).round())
                .or(self.contrast);
            return read.is_some();
        }
        if !well_formed(value) {
            return false;
        }
        let follows = matches!(field, Field::Accent | Field::Cta)
            && value.eq_ignore_ascii_case(&now.foreground);
        let Some(slot) = self.colour(field) else {
            return false;
        };
        *slot = Some(if follows { NEUTRAL } else { value }.to_owned());
        true
    }

    /// The look these changes make of what the theme gives. A value that is no colour, as a
    /// hand may write one, changes nothing.
    pub fn over(&self, given: &ThemeChoice) -> ThemeChoice {
        let mut look = given.clone();
        let colour = |named: &Option<String>| named.clone().filter(|named| well_formed(named));
        if let Some(foreground) = colour(&self.foreground) {
            write_in(&mut look, foreground);
        }
        let ink = |named: &Option<String>| {
            colour(named).or_else(|| accent_color(named.as_deref()?, &look.foreground))
        };
        if let Some(accent) = ink(&self.accent) {
            look.accent_color = accent;
        }
        if let Some(cta) = ink(&self.cta) {
            look.cta_color = cta;
        }
        for (changed, shown) in [
            (&self.background, &mut look.background),
            (&self.needs_you, &mut look.needs_you),
            (&self.finished, &mut look.finished),
            (&self.working, &mut look.working),
            (&self.idle, &mut look.idle),
        ] {
            if let Some(colour) = colour(changed) {
                *shown = colour;
            }
        }
        if let Some(contrast) = self.contrast.filter(|contrast| contrast.is_finite()) {
            look.contrast = contrast.clamp(0.0, 100.0);
        }
        if let Some(terminal) = &self.terminal {
            look.terminal.clone_from(terminal);
        }
        look.accent_preset = accent_for_color(&look.accent_color, &look.foreground).to_owned();
        look
    }

    /// Lets go of the change to `field` when it changes nothing of `given`: the person set it back
    /// by hand. One that only comes to be the same, as a new version of the theme takes the
    /// person's colour, stays theirs for the version after it.
    pub fn settle(&mut self, field: Field, given: &ThemeChoice) {
        if self.has(field) {
            let mut without = self.clone();
            without.clear(field);
            if without.over(given).same(&self.over(given)) {
                *self = without;
            }
        }
    }

    /// Lets go of what a copy of every colour has of the theme's own.
    fn settle_copy(&mut self, given: &ThemeChoice) {
        for field in Field::ALL {
            self.settle(field, given);
        }
        self.copied = false;
    }

    fn count(&self) -> usize {
        Field::ALL.iter().filter(|field| self.has(**field)).count()
    }
}

/// Gives `look` text in the colour `foreground`. What the theme gives in its text's colour is
/// monochrome, and follows the text.
fn write_in(look: &mut ThemeChoice, foreground: String) {
    let was = std::mem::replace(&mut look.foreground, foreground);
    for follows in [&mut look.accent_color, &mut look.cta_color] {
        if follows.eq_ignore_ascii_case(&was) {
            look.foreground.clone_into(follows);
        }
    }
}

/// What a person changed of one theme.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Changes {
    #[serde(skip_serializing_if = "is_default")]
    pub light: ModeChanges,
    #[serde(skip_serializing_if = "is_default")]
    pub dark: ModeChanges,
    /// How much of the theme's picture shows, 0 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<f64>,
    /// What the person changed of its glass.
    #[serde(
        deserialize_with = "glass::read",
        skip_serializing_if = "glass::Named::is_empty"
    )]
    pub glass: glass::Named,
    /// The shipped skin whose style it wears in place of its own (`skin::Described::style`), or
    /// empty for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl Changes {
    pub fn of(&self, mode: Mode) -> &ModeChanges {
        match mode {
            Mode::Light => &self.light,
            Mode::Dark => &self.dark,
        }
    }

    pub fn of_mut(&mut self, mode: Mode) -> &mut ModeChanges {
        match mode {
            Mode::Light => &mut self.light,
            Mode::Dark => &mut self.dark,
        }
    }

    pub fn is_empty(&self) -> bool {
        is_default(self)
    }

    /// How many things of `mode` are changed.
    pub fn count_of(&self, mode: Mode) -> usize {
        self.of(mode).count()
    }

    pub fn count(&self) -> usize {
        let whole = [self.picture.is_some(), self.style.is_some()];
        let whole = whole.into_iter().filter(|changed| *changed).count();
        self.light.count() + self.dark.count() + self.glass.count() + whole
    }
}

/// What the theme in use gives one mode, before the person's changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    /// Whose changes apply (`Skin::key`).
    pub key: String,
    pub look: ThemeChoice,
    /// Whether these are the theme's colours for good. A theme that leaves some to its picture
    /// gives Northroom's until the picture is read.
    pub settled: bool,
}

impl Given {
    pub fn shipped(mode: Mode) -> Self {
        Self {
            key: super::NORTHROOM.to_owned(),
            look: ThemeChoice::shipped(mode),
            settled: true,
        }
    }

    /// The look `changes` make of it.
    pub fn changed_by(&self, changes: &mut ByTheme, mode: Mode) -> ThemeChoice {
        let Some(mine) = changes.get_mut(&self.key) else {
            return self.look.clone();
        };
        if self.settled && mine.of(mode).copied {
            mine.of_mut(mode).settle_copy(&self.look);
        }
        let look = mine.of(mode).over(&self.look);
        if mine.is_empty() {
            changes.remove(&self.key);
        }
        look
    }
}

/// One mode as the settings file kept it up to 1.15: a copy of every colour of the theme, which
/// `preset` names, or `custom` once the person had changed any of them. Read once, as the app
/// first opens such a file and writes it as this version does (`Settings::open`). Version 1.18
/// reads it no more: what reads it goes then, with `ModeChanges::copied`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Copied {
    pub preset: String,
    accent_color: Option<String>,
    cta_color: Option<String>,
    background: Option<String>,
    foreground: Option<String>,
    contrast: Option<f64>,
    needs_you: Option<String>,
    finished: Option<String>,
    working: Option<String>,
    idle: Option<String>,
    /// The file left xterm's out, so none at all are those. `null` is the theme's own.
    #[serde(default = "Copied::xterm_s")]
    terminal: Option<Vec<String>>,
}

impl Copied {
    fn xterm_s() -> Option<Vec<String>> {
        Some(Vec::new())
    }

    /// Every colour of the copy as a change; `Given::changed_by` then lets go of those that are
    /// the theme's own.
    pub fn changes(self) -> ModeChanges {
        let ink = |colour: Option<String>, text: &Option<String>| {
            let follows = colour.is_some()
                && colour.as_ref().map(|c| c.to_lowercase())
                    == text.as_ref().map(|c| c.to_lowercase());
            colour.map(|colour| if follows { NEUTRAL.to_owned() } else { colour })
        };
        let state = |colour: Option<String>| colour.filter(|colour| !colour.is_empty());
        ModeChanges {
            accent: ink(self.accent_color, &self.foreground),
            cta: ink(self.cta_color, &self.foreground),
            background: self.background,
            foreground: self.foreground,
            contrast: self.contrast,
            needs_you: state(self.needs_you),
            finished: state(self.finished),
            working: state(self.working),
            idle: state(self.idle),
            // A copy that is not whole says nothing by naming none.
            terminal: self
                .terminal
                .filter(|sixteen| !self.preset.is_empty() || !sixteen.is_empty()),
            copied: true,
            other: Map::new(),
        }
    }
}
