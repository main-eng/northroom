//! Appearance settings: whether the light or dark theme applies, the theme in use, and what the
//! person changed of it, mode by mode (`changes`). Saved in the settings file and fed to the
//! theme kernel.

use crate::settings::page::{Control, Page, Row, Section, SkinPicture, SkinTile};
use crate::skin::glass::{Glass, Part};
use crate::skin::{self, daylight::Light, picture::Palette, Skin};
use crate::strings::{self, key, Key};
use crate::theme::{
    hex_to_oklch, oklch_to_srgb8, Appearance, Backdrop, Mode, Oklch, Status, TerminalColors,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Which theme applies: light, dark, or follow the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    Light,
    Dark,
    /// Also what a name this version does not know reads as, one a later version wrote, so the
    /// rest of the appearance is still read.
    #[serde(other)]
    System,
}

/// The choice an accent of no name shows as, and what files up to 1.15 called a mode whose
/// colours the person had changed.
pub const CUSTOM: &str = "custom";
/// Northroom's own look: the theme in use until one is chosen.
pub const NORTHROOM: &str = "northroom";
/// Id of the accent that uses the theme's text colour.
pub const NEUTRAL: &str = "neutral";

/// Accents in dropdown order: id, name key and colour. `neutral` has no fixed colour; it uses
/// the theme's text colour.
pub const ACCENTS: [(&str, Key, Option<&str>); 9] = [
    (NEUTRAL, key::APPEARANCE_ACCENT_NEUTRAL, None),
    ("violet", key::APPEARANCE_ACCENT_VIOLET, Some("#4382F2")),
    ("blue", key::APPEARANCE_ACCENT_BLUE, Some("#0090D4")),
    ("teal", key::APPEARANCE_ACCENT_TEAL, Some("#009B9B")),
    ("green", key::APPEARANCE_ACCENT_GREEN, Some("#30A054")),
    ("amber", key::APPEARANCE_ACCENT_AMBER, Some("#AA8000")),
    ("orange", key::APPEARANCE_ACCENT_ORANGE, Some("#CC6900")),
    ("red", key::APPEARANCE_ACCENT_RED, Some("#E34A49")),
    ("pink", key::APPEARANCE_ACCENT_PINK, Some("#D64B97")),
];

pub mod changes;
pub mod following;
pub mod hands;
pub mod icon;
mod online;
mod presets;
pub mod sharing;
use changes::{ByTheme, Changes, Copied, Field, Given};
use hands::Rest;
pub use presets::PRESETS;
pub mod rotation;
pub use rotation::Rotate;
pub mod text;
pub mod themes;

/// A theme's `terminal` that derives its colours from the theme's own.
pub const THEME_TERMINAL: &str = "theme";

/// The terminal colours `terminal` names: none (xterm's), the word `theme`, or sixteen colours.
/// Anything else is xterm's.
fn terminal_colors(terminal: &[String]) -> TerminalColors {
    match terminal {
        [word] if word == THEME_TERMINAL => TerminalColors::Theme,
        named if named.len() == 16 => {
            let mut colours = [[0u8; 3]; 16];
            for (slot, hex) in colours.iter_mut().zip(named) {
                let Some(colour) = hex_to_oklch(hex).filter(|_| well_formed(hex)) else {
                    return TerminalColors::Xterm;
                };
                *slot = oklch_to_srgb8(colour);
            }
            TerminalColors::Named(colours)
        }
        _ => TerminalColors::Xterm,
    }
}

/// An accent's colour in a theme whose text colour is `foreground`.
pub fn accent_color(accent: &str, foreground: &str) -> Option<String> {
    ACCENTS
        .iter()
        .find(|(id, _, _)| *id == accent)
        .map(|(_, _, color)| color.unwrap_or(foreground).to_owned())
}

/// The named accent matching `color`, so a typed hex still shows its name, or `custom`.
pub fn accent_for_color(color: &str, foreground: &str) -> &'static str {
    ACCENTS
        .iter()
        .find(|(_, _, fixed)| fixed.unwrap_or(foreground).eq_ignore_ascii_case(color))
        .map_or(CUSTOM, |(id, _, _)| id)
}

/// One mode's look: the colours the theme in use gives it, with the person's changes.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeChoice {
    /// The theme it is of.
    pub preset: String,
    pub accent_preset: String,
    pub accent_color: String,
    pub cta_color: String,
    pub background: String,
    pub foreground: String,
    pub contrast: f64,
    /// A session's four state colours, each `#RRGGBB` or empty for the theme's own
    /// (`theme::Status`).
    pub needs_you: String,
    pub finished: String,
    pub working: String,
    pub idle: String,
    /// The terminal's sixteen named colours: none for xterm's, `["theme"]` to derive them from
    /// the theme's own, or sixteen `#RRGGBB` in the ANSI order (`terminal_colors`).
    pub terminal: Vec<String>,
}

impl ThemeChoice {
    pub fn shipped(mode: Mode) -> Self {
        let mut theme = Self {
            preset: String::new(),
            accent_preset: String::new(),
            accent_color: String::new(),
            cta_color: String::new(),
            background: String::new(),
            foreground: String::new(),
            contrast: 50.0,
            needs_you: String::new(),
            finished: String::new(),
            working: String::new(),
            idle: String::new(),
            terminal: Vec::new(),
        };
        theme.apply_preset(NORTHROOM, mode);
        theme
    }

    /// Applies a preset's colours and name. Every shipped preset uses a monochrome call to
    /// action in its text colour, and the state colours its theme gives.
    pub fn apply_preset(&mut self, preset: &str, mode: Mode) -> bool {
        let Some(preset) = PRESETS.iter().find(|each| each.id == preset) else {
            return false;
        };
        let (colors, terminal) = match mode {
            Mode::Light => (preset.light, preset.terminal.0),
            Mode::Dark => (preset.dark, preset.terminal.1),
        };
        self.terminal = match terminal {
            None => Vec::new(),
            Some([]) => vec![THEME_TERMINAL.to_owned()],
            Some(named) => named.iter().map(|hex| (*hex).to_owned()).collect(),
        };
        let (background, foreground, accent, contrast) = colors;
        self.background = background.to_owned();
        self.foreground = foreground.to_owned();
        self.accent_color = accent.to_owned();
        self.cta_color = foreground.to_owned();
        self.contrast = contrast;
        self.set_status(&Status::default());
        self.preset = preset.id.to_owned();
        self.accent_preset = accent_for_color(accent, foreground).to_owned();
        true
    }

    /// Whether `other` looks the same, however its colours are spelled.
    fn same(&self, other: &Self) -> bool {
        let colours = |look: &Self| {
            [
                &look.accent_color,
                &look.cta_color,
                &look.background,
                &look.foreground,
                &look.needs_you,
                &look.finished,
                &look.working,
                &look.idle,
            ]
            .map(|colour| colour.to_lowercase())
        };
        colours(self) == colours(other)
            && self.contrast == other.contrast
            && self.terminal == other.terminal
    }

    /// The input the theme kernel derives every colour from.
    pub fn appearance(&self) -> Appearance {
        Appearance {
            background: self.background.clone(),
            foreground: self.foreground.clone(),
            accent_color: self.accent_color.clone(),
            cta_color: self.cta_color.clone(),
            contrast: self.contrast,
            status: self.status(),
            picture: None,
            terminal: terminal_colors(&self.terminal),
        }
    }

    /// The four state colours as chosen, empty where the theme's own apply.
    pub fn status(&self) -> Status {
        Status {
            needs_you: self.needs_you.clone(),
            finished: self.finished.clone(),
            working: self.working.clone(),
            idle: self.idle.clone(),
        }
    }

    fn set_status(&mut self, status: &Status) {
        self.needs_you = status.needs_you.clone();
        self.finished = status.finished.clone();
        self.working = status.working.clone();
        self.idle = status.idle.clone();
    }

    /// Takes `chosen`'s colours for `mode`: each the skin names, else its picture's (`palette`),
    /// else Northroom's own.
    fn apply_skin(&mut self, chosen: &Skin, mode: Mode, palette: Option<&Palette>) {
        let colors = chosen.colors(mode);
        let shipped = Self::shipped(mode);
        let own = |named: &str| well_formed(named).then(|| named.to_owned());
        let from_picture = |take: fn(&Palette) -> &String| palette.map(|p| take(p).clone());
        self.background = own(&colors.background)
            .or_else(|| from_picture(|p| &p.background))
            .unwrap_or(shipped.background);
        self.foreground = own(&colors.foreground)
            .or_else(|| from_picture(|p| &p.foreground))
            .unwrap_or(shipped.foreground);
        self.accent_color = own(&colors.accent)
            .or_else(|| from_picture(|p| &p.accent))
            .unwrap_or_else(|| self.foreground.clone());
        // A skin's call to action is its accent unless it names one: the hue it was chosen for
        // goes on the one filled button. A preset names its text colour, so it stays monochrome.
        self.cta_color = own(&colors.cta).unwrap_or_else(|| self.accent_color.clone());
        self.contrast = colors
            .contrast
            .filter(|contrast| contrast.is_finite())
            .unwrap_or(50.0)
            .clamp(0.0, 100.0);
        let state = |named: &str| own(named).unwrap_or_default();
        self.set_status(&Status {
            needs_you: state(&colors.needs_you),
            finished: state(&colors.finished),
            working: state(&colors.working),
            idle: state(&colors.idle),
        });
        // The skin's own sixteen, or the theme's.
        let named = &colors.terminal;
        self.terminal = if matches!(terminal_colors(named), TerminalColors::Named(_)) {
            named.clone()
        } else {
            vec![THEME_TERMINAL.to_owned()]
        };
        self.preset = chosen.id.clone();
        self.accent_preset = accent_for_color(&self.accent_color, &self.foreground).to_owned();
    }

    /// The state colours the theme gives for these choices, as `#RRGGBB`.
    fn derived_status(&self, mode: Mode) -> Status {
        let Some(theme) = crate::theme::derive(&self.appearance(), mode) else {
            return Status::default();
        };
        let hex = |color| {
            let [red, green, blue] = oklch_to_srgb8(color);
            format!("#{red:02X}{green:02X}{blue:02X}")
        };
        let statuses = theme.statuses;
        Status {
            needs_you: hex(statuses.needs_you),
            finished: hex(statuses.finished),
            working: hex(statuses.working),
            idle: hex(statuses.idle),
        }
    }
}

/// The colour theme each mode is in, by id, where the two differ.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    pub light: String,
    pub dark: String,
}

impl Pair {
    fn of(&self, mode: Mode) -> &str {
        match mode {
            Mode::Light => &self.light,
            Mode::Dark => &self.dark,
        }
    }
}

/// The light a theme that follows the day is under.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sky {
    light: Light,
    /// Whether the dark theme is on. It goes on and off as the sun sets and rises, but not under
    /// the person's hands (`Settings::look_up`).
    dark: bool,
}

const MODES: [Mode; 2] = [Mode::Light, Mode::Dark];

/// The settings file's `appearance` section. Missing fields take their defaults, so a person
/// or agent only writes what they change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Choice,
    /// Whether, with the theme left to the system, the sun has it instead: light by day and dark
    /// by night. A key of its own, so a version that does not know it still reads the rest.
    #[serde(rename = "followDay", skip_serializing_if = "is_off")]
    pub follow_day: bool,
    /// What the sky gives a theme that follows the day, once it was looked at (`look_up`).
    #[serde(skip)]
    sky: Option<Sky>,
    /// The look of each mode, worked out from the theme in use and the person's changes to it
    /// (`wear`). Neither is kept in the file.
    #[serde(skip)]
    pub light: ThemeChoice,
    #[serde(skip)]
    pub dark: ThemeChoice,
    #[serde(skip)]
    given: [Given; 2],
    /// The skin in use (`skin::Skin::id`); empty before one is chosen, and while each mode has a
    /// colour theme of its own (`pair`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skin: String,
    /// The colour theme of each mode, when the person gave them different ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pair: Option<Pair>,
    /// What the person changed, theme by theme (`changes`).
    #[serde(skip_serializing_if = "ByTheme::is_empty")]
    pub changes: ByTheme,
    /// Which tiles take turns as the theme, a new one each day (`rotation`).
    #[serde(skip_serializing_if = "Rotate::is_off")]
    pub rotate: Rotate,
    /// The day the theme last had its turn (`Settings::turn`), which the app remembers on
    /// its own; none while nothing rotates, or before the first day is seen.
    #[serde(skip)]
    pub rotated: Option<i64>,
    /// Whether a skin's sounds play as a session comes to need the person or finishes
    /// (`skin::Sounds`): on until the person turns them off.
    #[serde(default = "sounds_on", skip_serializing_if = "is_on")]
    pub sounds: bool,
    /// Whether a skin's picture moves: its scene, or its GIF. Named for the GIFs that came first.
    #[serde(rename = "playGif", skip_serializing_if = "is_on")]
    pub motion: bool,
    /// How large the app is drawn, in per cent (`window::text_size`), whatever the theme.
    #[serde(
        rename = "textSize",
        deserialize_with = "text::size_read",
        skip_serializing_if = "text::is_actual"
    )]
    pub text_size: u32,
    /// The families of this computer the app's words and its code are set in, over any a theme
    /// names (`skin::fonts`); empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font: String,
    #[serde(rename = "codeFont", skip_serializing_if = "String::is_empty")]
    pub code_font: String,
    /// The app's icon: empty for Northroom's own, `icon::THEME` for the theme in use, or the name
    /// of a picture beside the settings file (`icon`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// When the person last changed any of it, on this computer or another of theirs, in
    /// milliseconds since 1970 (`following`): 0 when they never did. The app remembers it on its
    /// own.
    #[serde(skip)]
    pub since: u64,
    /// What a later version wrote, kept as it is.
    #[serde(flatten)]
    other: serde_json::Map<String, serde_json::Value>,
    /// Whether the theme shown is the dark one, for the tiles' colours.
    #[serde(skip)]
    pub showing_dark: bool,
    #[serde(skip)]
    path: Option<PathBuf>,
    /// A check's `NR_THEME`, shown as selected in Settings until the user picks a theme, so
    /// the check's reference image shows it selected.
    #[serde(skip)]
    check_choice: Option<Choice>,
    /// The themes the person put on, newest first, which Yours shows (`themes`). The app
    /// remembers them on its own, as it does the day of the last turn.
    #[serde(skip)]
    pub used: Vec<String>,
    /// Whether the page shows the settings of the theme in use rather than the themes.
    #[serde(skip)]
    customizing: bool,
    /// What was on before the person began trying themes on (`themes::TRY_ACTION`).
    #[serde(skip)]
    tried_from: Option<Box<themes::Worn>>,
    /// The theme of the library's the person picked, until it is here (`online`).
    #[serde(skip)]
    coming: Option<online::Coming>,
    /// How many themes were picked since the app started, so one that took a while to come is not
    /// put on over one picked after it (`sharing`).
    #[serde(skip)]
    picks: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Choice::System,
            follow_day: false,
            sky: None,
            light: ThemeChoice::shipped(Mode::Light),
            dark: ThemeChoice::shipped(Mode::Dark),
            given: MODES.map(Given::shipped),
            skin: String::new(),
            pair: None,
            changes: ByTheme::new(),
            rotate: Rotate::Off,
            rotated: None,
            sounds: true,
            motion: true,
            text_size: crate::window::text_size::ACTUAL,
            font: String::new(),
            code_font: String::new(),
            icon: String::new(),
            since: 0,
            other: serde_json::Map::new(),
            showing_dark: false,
            path: None,
            check_choice: None,
            used: Vec::new(),
            customizing: false,
            tried_from: None,
            coming: None,
            picks: 0,
        }
    }
}

impl Settings {
    /// Loads the appearance section of `file` (`settings::file::APPEARANCE`), falling back to
    /// defaults if it is missing or invalid. A file from 1.15 or before is written as this version
    /// keeps it, unless a value in it did not read: then it stays as it is, to be put right, until
    /// the person changes something.
    pub fn open(file: &Path) -> Self {
        let Ok((settings, moves_over)) = Self::read_with_copy(file) else {
            return Self {
                path: Some(file.to_path_buf()),
                ..Self::default()
            };
        };
        if moves_over {
            if let Err(error) = settings.save() {
                eprintln!("the appearance was not written as this version keeps it: {error}");
            }
        }
        settings
    }

    /// Like `open`, but fails if `file` is not a valid settings file at all (say, a bad hand
    /// edit), so the caller can keep its current choices. Writes nothing.
    pub fn read(file: &Path) -> Result<Self, String> {
        Self::read_with_copy(file).map(|(settings, _)| settings)
    }

    /// The settings in `file`, and whether they are those of 1.15 or before, every value of which
    /// read.
    fn read_with_copy(file: &Path) -> Result<(Self, bool), String> {
        let mut kept = crate::settings::file::read(file)?.remove(crate::settings::file::APPEARANCE);
        let (copy, copy_reads) = kept.as_mut().map(Copy::taken_from).unwrap_or_default();
        let (read, reads) = kept.map_or((None, true), |kept| {
            as_far_as_it_reads::<Self>("appearance", kept)
        });
        let mut settings = Self {
            path: Some(file.to_path_buf()),
            ..read.unwrap_or_default()
        };
        let moves_over = copy.holds_any() && copy_reads && reads;
        settings.take_copy(copy);
        settings.follow_the_folders();
        settings.wear();
        Ok((settings, moves_over))
    }

    /// Goes on from the folder of each theme here whose newer version took its place in another,
    /// as when it came with these settings not told. Whether there was one.
    fn follow_the_folders(&mut self) -> bool {
        let Some(skins) = self.skins_folder() else {
            return false;
        };
        let tried_from = self.tried_from.as_mut().map(|worn| &mut worn.skin);
        let named = [&mut self.skin].into_iter().chain(tried_from);
        let mut followed = false;
        for id in named.chain(&mut self.used) {
            if skins.join(&*id).exists() {
                continue;
            }
            if let Some(now) = skin::share::now(&skins, id) {
                *id = now;
                followed = true;
            }
        }
        followed
    }

    /// Takes a file from 1.15 or before, which kept a copy of the theme's colours for each mode:
    /// what the person had changed becomes a change to the theme, once `wear` lets go of what is
    /// the theme's own.
    fn take_copy(&mut self, copied: Copy) {
        if self.skin.is_empty() && self.pair.is_none() {
            self.take_themes_of(&copied);
        }
        let known = skin::is_named_by_the_app;
        let gone =
            !self.skin.is_empty() && !skin::is_shipped(&self.skin) && self.folder_skin().is_none();
        for (mode, copied) in MODES.into_iter().zip(copied.modes) {
            let Some(copied) = copied else { continue };
            let base = self.base(mode).to_owned();
            // A mode in the theme's own colours changed nothing. The colours of a theme that is
            // no longer here are the last there is of it, so they stay.
            if known(&copied.preset) || (copied.preset == base && !gone) {
                continue;
            }
            let key = self.key(&base);
            *self.changes.entry(key).or_default().of_mut(mode) = copied.changes();
        }
        if let Some(picture) = copied.picture.filter(|_| !self.skin.is_empty()) {
            let key = self.key(&self.skin);
            self.changes.entry(key).or_default().picture = Some(picture);
        }
    }

    /// The colour theme each mode of a file from 1.15 or before was in, where it named no skin.
    fn take_themes_of(&mut self, copied: &Copy) {
        if copied.modes.iter().all(Option::is_none) {
            return;
        }
        let [light, dark] = [&copied.modes[0], &copied.modes[1]].map(|mode| {
            let preset = mode.as_ref().map_or("", |copied| copied.preset.as_str());
            let known = skin::is_named_by_the_app(preset);
            if known { preset } else { NORTHROOM }.to_owned()
        });
        if light == dark {
            self.skin = light;
        } else {
            self.pair = Some(Pair { light, dark });
        }
    }

    /// The theme `mode` is in, by id.
    fn base(&self, mode: Mode) -> &str {
        match &self.pair {
            _ if !self.skin.is_empty() => &self.skin,
            Some(pair) => pair.of(mode),
            None => NORTHROOM,
        }
    }

    /// The name the changes to the theme `id` are kept by.
    fn key(&self, id: &str) -> String {
        self.folder_skin_of(id)
            .map_or_else(|| id.to_owned(), |skin| skin.key().to_owned())
    }

    /// Reads what the theme in use gives each mode and lays the person's changes over it: as the
    /// file is read, a theme is put on or brought up to date, and a picture that gives its theme
    /// its colours has been read.
    fn wear(&mut self) {
        self.given = MODES.map(|mode| self.give(self.base(mode), mode));
        self.dress();
    }

    /// What the theme `id` gives `mode`.
    fn give(&self, id: &str, mode: Mode) -> Given {
        let mut given = Given::shipped(mode);
        if given.look.apply_preset(id, mode) {
            id.clone_into(&mut given.key);
            return given;
        }
        let Some(chosen) = self.folder_skin_of(id) else {
            // Its folder is gone: Northroom's own colours, under what the person changed.
            id.clone_into(&mut given.key);
            id.clone_into(&mut given.look.preset);
            return given;
        };
        let picture = chosen.picture(mode);
        let reading = picture.as_deref().and_then(skin::reading);
        let palette = reading.as_ref().map(|reading| reading.palette(mode));
        given.look.apply_skin(&chosen, mode, palette);
        given.settled = picture.is_none() || reading.is_some() || chosen.names_its_colours(mode);
        chosen.key().clone_into(&mut given.key);
        given
    }

    /// Lays the person's changes over what the theme gives.
    fn dress(&mut self) {
        for (mode, given) in MODES.into_iter().zip(self.given.clone()) {
            *self.theme_mut(mode) = given.changed_by(&mut self.changes, mode);
        }
    }

    fn given(&self, mode: Mode) -> &Given {
        &self.given[usize::from(mode == Mode::Dark)]
    }

    /// The person's changes to the theme `mode` is in.
    fn changes_of(&self, mode: Mode) -> Option<&Changes> {
        self.changes.get(&self.given(mode).key)
    }

    /// How much of the skin's picture shows, 0 to 100, once the person has moved it.
    pub fn picture(&self) -> Option<f64> {
        let shown = self.changes_of(Mode::Light)?.picture?;
        (!self.skin.is_empty() && shown.is_finite()).then(|| shown.clamp(0.0, 100.0))
    }

    /// How many things the person changed of what is in use, both modes together.
    pub fn changed(&self) -> usize {
        let [light, dark] = &self.given;
        let count = |key: &String| self.changes.get(key).map_or(0, Changes::count);
        if light.key == dark.key {
            return count(&light.key);
        }
        MODES
            .into_iter()
            .filter_map(|mode| self.changes_of(mode).map(|mine| mine.count_of(mode)))
            .sum()
    }

    /// Shows a check's theme (`dark` or light) as selected; `None` shows the saved one.
    pub fn check_choice(&mut self, dark: Option<bool>) {
        self.check_choice = dark.map(|dark| if dark { Choice::Dark } else { Choice::Light });
    }

    /// The theme Settings shows as selected.
    pub fn shown_choice(&self) -> Choice {
        self.check_choice.unwrap_or(self.theme)
    }

    /// Sets the theme and drops any check override.
    pub fn choose(&mut self, choice: Choice) {
        self.theme = choice;
        self.follow_day = false;
        self.sky = None;
        self.check_choice = None;
    }

    /// Whether the sun has the theme.
    pub fn follows_the_day(&self) -> bool {
        self.follow_day && self.theme == Choice::System
    }

    /// Takes the sky as it is now, for a theme that follows the day. Its pictures go with the
    /// `light` at once; what everything is written in turns light or dark only while the person's
    /// `hands` rest, or when the sky was not looked at before. Whether anything looks different for
    /// it.
    pub fn look_up(&mut self, light: Light, hands: Rest) -> bool {
        if !self.follows_the_day() {
            return self.sky.take().is_some();
        }
        let dark = match self.sky {
            Some(sky) if hands == Rest::Typing => sky.dark,
            _ => light.is_dark(),
        };
        let now = Some(Sky { light, dark });
        std::mem::replace(&mut self.sky, now) != now
    }

    /// The light the theme's pictures are under, when it follows the day.
    pub fn sky(&self) -> Option<Light> {
        self.sky
            .filter(|_| self.follows_the_day())
            .map(|sky| sky.light)
    }

    pub fn theme_mut(&mut self, mode: Mode) -> &mut ThemeChoice {
        if mode == Mode::Light {
            &mut self.light
        } else {
            &mut self.dark
        }
    }

    pub fn theme_of(&self, mode: Mode) -> &ThemeChoice {
        if mode == Mode::Light {
            &self.light
        } else {
            &self.dark
        }
    }

    /// The active mode, given the system's appearance.
    pub fn mode(&self, system_is_dark: bool) -> Mode {
        if let Some(sky) = self.sky.filter(|_| self.follows_the_day()) {
            return if sky.dark { Mode::Dark } else { Mode::Light };
        }
        match self.theme {
            Choice::Light => Mode::Light,
            Choice::Dark => Mode::Dark,
            Choice::System if system_is_dark => Mode::Dark,
            Choice::System => Mode::Light,
        }
    }

    /// Writes the choices to the settings file under their own key.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let value = serde_json::to_value(self).map_err(std::io::Error::other)?;
        crate::settings::file::write(path, crate::settings::file::APPEARANCE, value)
    }

    /// The skins folder beside the settings file.
    pub fn skins_folder(&self) -> Option<PathBuf> {
        self.path.as_deref().and_then(skin::folder_beside)
    }

    /// The skin in use when it is a folder; a preset has nothing but its colours.
    pub fn folder_skin(&self) -> Option<Skin> {
        self.folder_skin_of(&self.skin)
    }

    /// The skin `id` when it is a folder: one the app ships with a picture (`skin::shipped`), or
    /// the person's own.
    pub(crate) fn folder_skin_of(&self, id: &str) -> Option<Skin> {
        if id.is_empty() || skin::is_shipped(id) {
            return None;
        }
        let folder = self.skins_folder()?;
        if skin::shipped::is_shipped(id) {
            return skin::shipped::skin(&folder, id);
        }
        // A personal id is a single folder name, just as it appears in the gallery.
        if Path::new(id).file_name()?.to_str()? != id {
            return None;
        }
        Some(self.in_their_style(skin::read(&folder.join(id))?))
    }

    /// `skin`, one of the person's folders, in the style they chose for it.
    fn in_their_style(&self, skin: Skin) -> Skin {
        let mine = self.changes.get(skin.key());
        match mine.and_then(|mine| mine.style.clone()) {
            Some(style) if skin.folder.is_some() => skin.in_style(&style),
            _ => skin,
        }
    }

    /// Puts the skin `id` on: its colours for both themes, its picture behind the window.
    /// Whether it is one.
    pub fn choose_skin(&mut self, id: &str) -> bool {
        if !skin::is_shipped(id) && self.folder_skin_of(id).is_none() {
            return false;
        }
        id.clone_into(&mut self.skin);
        self.pair = None;
        self.coming = None;
        self.picks += 1;
        self.wear();
        true
    }

    /// The picture at `path` has been read: a skin that was waiting for it takes its colours.
    /// Whether the choices changed.
    pub fn picture_read(&mut self, path: &std::path::Path) -> bool {
        if self.given.iter().all(|given| given.settled) {
            return false;
        }
        let named = self.folder_skin().is_some_and(|chosen| {
            MODES
                .into_iter()
                .any(|mode| chosen.picture(mode).as_deref() == Some(path))
        });
        if named {
            self.wear();
        }
        named
    }

    /// Where the words on each of the skin's materials read worst in `mode`, for each one that
    /// has been read (`theme::Theme::over_materials`).
    pub fn materials(&self, mode: Mode) -> crate::theme::Materials {
        let chosen = self.folder_skin();
        let worst = |surface: skin::Surface| {
            let path = chosen.as_ref()?.material(mode, surface)?;
            Some(skin::reading(&path)?.worst(mode))
        };
        crate::theme::Materials {
            title_bar: worst(skin::Surface::TitleBar),
            sidebar: worst(skin::Surface::Sidebar),
        }
    }

    /// The picture behind the window and how much of it shows, once it has been read.
    pub fn backdrop(&self, mode: Mode) -> Option<Backdrop> {
        let chosen = self.folder_skin()?;
        let scene = chosen.shown_scene(mode, self.sky());
        let glass = skin::is_scene(scene.painted.picture.as_deref()?);
        self.behind(&chosen, &scene, mode, glass)
    }

    /// The picture of `scene`, which is `chosen`'s, as text in `mode` stands on it, through
    /// `glass` or on the picture as it is; `None` until it has been read.
    pub(crate) fn behind(
        &self,
        chosen: &Skin,
        scene: &skin::ShownScene,
        mode: Mode,
        glass: bool,
    ) -> Option<Backdrop> {
        let reading = skin::reading(scene.painted.picture.as_deref()?)?;
        let made = self.glass_of(chosen);
        let blur = if glass { made.blur as f32 / 100.0 } else { 0.0 };
        // Two pictures at once are measured as they show, one through the other.
        let night = scene.painted.night.as_deref().and_then(skin::reading);
        let worst = match night {
            Some(night) => reading.passing(&night, scene.light, mode, blur),
            None => reading.blurred(mode, blur),
        };
        Some(Backdrop {
            worst,
            strength: self.picture().unwrap_or_else(|| chosen.strength()),
            glass,
            solid: made.solid,
        })
    }
}

/// Action ids for the Appearance page's controls (`Settings::act`). Per-mode controls are
/// `appearance.<light|dark>.<preset|accent|accent-color|cta|background|foreground|contrast>`.
pub const THEME_ACTION: &str = "appearance.theme";
/// The skins' tiles: a skin's id (`Settings::choose_skin`).
pub const SKIN_ACTION: &str = "appearance.skin";
/// How much of the skin's picture shows, 0 to 100.
pub const PICTURE_ACTION: &str = "appearance.picture";
/// The style of a skin that is not the app's (`Changes::style`): a shipped skin's id, or empty for
/// none.
pub const STYLE_ACTION: &str = "appearance.style";
/// Whether a skin's sounds play: `SWITCH_ON` or `SWITCH_OFF`.
pub const SOUNDS_ACTION: &str = "appearance.sounds";
/// One of the values of the glass, 0 to its most: this and `glass::Part::name`.
const GLASS_ACTION: &str = "appearance.glass.";
const MOTION_ACTION: &str = "appearance.playGif";
/// Takes back something the person changed of the theme in use (`Settings::reset`):
/// `<mode>.<field>`, `RESET_PICTURE`, `RESET_GLASS` and a part, `RESET_STYLE` or `RESET_ALL`.
pub const RESET_ACTION: &str = "appearance.reset";
const RESET_PICTURE: &str = "picture";
const RESET_STYLE: &str = "style";
/// This and `glass::Part::name`.
const RESET_GLASS: &str = "glass.";
const RESET_ALL: &str = "all";
const SWITCH_ON: &str = "on";
const SWITCH_OFF: &str = "off";

fn sounds_on() -> bool {
    true
}

fn is_on(value: &bool) -> bool {
    *value
}

fn is_off(value: &bool) -> bool {
    !value
}
/// The preset and accent dropdowns are narrower than the page default (`SELECT_WIDTH`).
const PRESET_SELECT_WIDTH: f64 = 160.0;
const ACCENT_SELECT_WIDTH: f64 = 144.0;
/// Options of the theme control, in order: the choice, and whether the sun has it.
const CHOICES: [(Choice, bool, Key); 4] = [
    (Choice::Light, false, key::ACCOUNT_THEME_LIGHT),
    (Choice::Dark, false, key::ACCOUNT_THEME_DARK),
    (Choice::System, false, key::ACCOUNT_THEME_SYSTEM),
    (Choice::System, true, key::ACCOUNT_THEME_DAYLIGHT),
];

/// A personal skin can borrow any illustrated theme's style. Keep the same collection
/// order as the gallery and mark the chosen style at both levels of the menu.
pub(crate) fn group_styles(menu: &mut crate::menus::Menu, language: &str) {
    use crate::menus::{Check, Entry, Menu};
    let options = std::mem::take(&mut menu.entries);
    let group = |entry: &Entry| skin::shipped::collection(&entry.id);
    for styles in options.chunk_by(|a, b| group(a) == group(b)) {
        let Some(key) = group(&styles[0]) else {
            // None, or a style the app no longer ships.
            menu.entries.extend_from_slice(styles);
            continue;
        };
        let title = strings::text(language, key);
        let mut collection = Entry::submenu(title, Menu::new(title, styles.to_vec()));
        if styles.iter().any(|entry| entry.check == Check::On) {
            collection.check = Check::On;
        }
        menu.entries.push(collection);
    }
}

/// Whether `value` is a valid theme colour: `#` and six hex digits.
pub(crate) fn well_formed(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Settings {
    /// The Appearance tab's page in `language`: the themes to pick from, or, behind
    /// Customize, the settings of the one in use (`themes`).
    pub fn page(&self, language: &str) -> Page {
        if self.is_customizing() {
            self.customize_page(language)
        } else {
            self.themes_page(language)
        }
    }

    /// What the theme in use (`selected`, when it is a folder) lets the person set besides
    /// its colours: how much of its picture shows, its style, its effects and its sounds, and
    /// how its fonts stand.
    fn theme_rows(&self, selected: Option<&Skin>, language: &str) -> Section {
        let say = |key: Key| strings::text(language, key);
        let mut theme = Section::new("");
        if let Some(chosen) = selected.filter(|chosen| chosen.has_picture()) {
            let mut row = Row::new(say(key::APPEARANCE_PICTURE));
            if self.picture().is_some() {
                row = row.with(reset(
                    RESET_PICTURE.to_owned(),
                    key::APPEARANCE_RESET,
                    language,
                ));
            }
            theme.rows.push(row.with(Control::Slider {
                action: PICTURE_ACTION.to_owned(),
                value: self.picture().unwrap_or_else(|| chosen.strength()),
                most: 100.0,
            }));
        }
        if let Some(chosen) = selected.filter(|chosen| chosen.has_glass()) {
            theme.rows.extend(self.glass_rows(chosen, language));
        }
        if let Some(chosen) = selected.filter(|chosen| !skin::shipped::is_shipped(&chosen.id)) {
            theme.rows.extend(self.version_row(chosen, language));
            let mut row = Row::new(say(key::APPEARANCE_STYLE));
            let mine = self.changes.get(chosen.key());
            if mine.is_some_and(|mine| mine.style.is_some()) {
                row = row.with(reset(
                    RESET_STYLE.to_owned(),
                    key::APPEARANCE_RESET,
                    language,
                ));
            }
            theme
                .rows
                .push(row.with(Self::style_control(chosen, language)));
        }
        self.add_effects(&mut theme, selected, language);
        if selected.is_some_and(Skin::has_sounds) {
            theme
                .rows
                .push(Row::new(say(key::APPEARANCE_SOUNDS)).with(Self::switch(
                    language,
                    SOUNDS_ACTION,
                    self.sounds,
                )));
        }
        if skin::fonts::any_refused(selected) {
            let words = Control::words(say(key::APPEARANCE_FONTS_REFUSED));
            theme
                .rows
                .push(Row::new(say(key::APPEARANCE_FONTS)).with(words));
        }
        theme
    }

    /// One mode's section: the accent (a named one, with the colour each stands for, beside the
    /// colour itself), the call to action, the background, the text, the contrast and a
    /// session's four states. What the person changed has Reset beside it. While colours alone
    /// are in use, the heading has the mode's own colour theme, so day and night can differ.
    fn mode_section(&self, mode: Mode, label: &str, language: &str) -> Section {
        let say = |key: Key| strings::text(language, key);
        let theme = self.theme_of(mode);
        let mine = self.changes_of(mode).map(|changes| changes.of(mode));
        let side = if mode == Mode::Light { "light" } else { "dark" };
        let action = |field: &str| format!("appearance.{side}.{field}");
        let row = |label: Key, field: Field| {
            let row = Row::new(say(label));
            if !mine.is_some_and(|mine| mine.has(field)) {
                return row;
            }
            let taken = format!("{side}.{}", field.name());
            row.with(reset(taken, key::APPEARANCE_RESET, language))
        };
        let color = |field: Field, hex: &str| Control::Color {
            action: action(field.name()),
            hex: hex.to_owned(),
        };
        let mut section = Section::new(label);
        if self.skin.is_empty() || skin::is_shipped(&self.skin) {
            let presets = PRESETS
                .iter()
                .map(|preset| crate::settings::page::Choice {
                    id: preset.id.to_owned(),
                    name: say(preset.name).to_owned(),
                    swatch: None,
                })
                .collect();
            section.action = Some(Control::select(
                &action("preset"),
                true,
                presets,
                &theme.preset,
                PRESET_SELECT_WIDTH,
            ));
        }
        section.rows = vec![
            row(key::APPEARANCE_ACCENT, Field::Accent)
                .with(accent_control(theme, &action("accent"), language))
                .with(color(Field::Accent, &theme.accent_color)),
            row(key::APPEARANCE_CTA, Field::Cta).with(color(Field::Cta, &theme.cta_color)),
            row(key::APPEARANCE_BACKGROUND, Field::Background)
                .with(color(Field::Background, &theme.background)),
            row(key::APPEARANCE_FOREGROUND, Field::Foreground)
                .with(color(Field::Foreground, &theme.foreground)),
            row(key::APPEARANCE_CONTRAST, Field::Contrast).with(Control::Slider {
                action: action(Field::Contrast.name()),
                value: theme.contrast,
                most: 100.0,
            }),
        ];
        // A state no one named a colour for shows the one worked out for it.
        let worked_out = theme.derived_status(mode);
        for (label, field, named, otherwise) in [
            (
                key::TERMINAL_ACTIVITY_NEEDS_YOU,
                Field::NeedsYou,
                &theme.needs_you,
                &worked_out.needs_you,
            ),
            (
                key::TERMINAL_ACTIVITY_FINISHED,
                Field::Finished,
                &theme.finished,
                &worked_out.finished,
            ),
            (
                key::TERMINAL_ACTIVITY_WORKING,
                Field::Working,
                &theme.working,
                &worked_out.working,
            ),
            (
                key::TERMINAL_ACTIVITY_IDLE,
                Field::Idle,
                &theme.idle,
                &worked_out.idle,
            ),
        ] {
            let shown = if named.is_empty() { otherwise } else { named };
            section
                .rows
                .push(row(label, field).with(color(field, shown)));
        }
        section
    }

    /// How much the person changed of what is in use, with the way back to all of it as its
    /// maker made it; none while there is nothing to take back.
    fn changes_row(&self, language: &str) -> Option<Row> {
        let count = self.changed();
        if count == 0 {
            return None;
        }
        let label = strings::text(language, key::APPEARANCE_CHANGES);
        Some(
            Row::new(label)
                .with(Control::words(&count.to_string()))
                .with(reset(
                    RESET_ALL.to_owned(),
                    key::APPEARANCE_RESET_ALL,
                    language,
                )),
        )
    }

    /// A person used a control of the Appearance page: `action` is the control's
    /// (`THEME_ACTION` or a mode's own), `value` what it now holds: the
    /// theme's index as `CHOICES` lists them, a preset's or an accent's id, a `#rrggbb`
    /// colour, a contrast. Returns whether the choices changed; a malformed colour or an id
    /// that is no preset or accent changes nothing.
    pub fn act(&mut self, action: &str, value: &str) -> bool {
        // Anything but a theme tried on or kept, or the mode, ends the trying (`themes`).
        if !matches!(action, themes::TRY_ACTION | SKIN_ACTION | THEME_ACTION) {
            self.tried_from = None;
        }
        match action {
            THEME_ACTION => self.choose_listed(value),
            SKIN_ACTION => self.keep_skin(value),
            themes::TRY_ACTION => self.try_skin(value),
            themes::VIEW_ACTION => self.show_view(value),
            rotation::ACTION => self.choose_rotation(value),
            PICTURE_ACTION => self.show_picture(value),
            SOUNDS_ACTION => Self::toggle(&mut self.sounds, value),
            MOTION_ACTION => Self::toggle(&mut self.motion, value),
            text::SIZE_ACTION => self.choose_text_size(value),
            text::FONT_ACTION => text::choose(&mut self.font, value),
            text::CODE_FONT_ACTION => text::choose(&mut self.code_font, value),
            icon::ACTION => self.choose_icon(value),
            STYLE_ACTION => self.style_own_skin(value),
            RESET_ACTION => self.reset(value),
            _ if action.starts_with(GLASS_ACTION) => {
                self.shape_glass(&action[GLASS_ACTION.len()..], value)
            }
            sharing::VERSION_ACTION => self.swap_version(),
            _ => self.set_theme_field(action, value),
        }
    }

    /// Sets how much of the skin's picture shows, from the slider's 0 to 100.
    fn show_picture(&mut self, value: &str) -> bool {
        match value.parse::<f64>() {
            Ok(strength) if strength.is_finite() => {
                if self.skin.is_empty() {
                    return false;
                }
                let key = self.given(Mode::Light).key.clone();
                self.changes.entry(key).or_default().picture =
                    Some(strength.clamp(0.0, 100.0).round());
                true
            }
            _ => false,
        }
    }

    /// The glass of the theme in use, as its maker made it and the person changed it.
    pub fn glass(&self) -> Glass {
        let chosen = self.folder_skin();
        chosen.map_or(Glass::PLAIN, |chosen| self.glass_of(&chosen))
    }

    /// `glass`, of the theme `chosen`.
    pub(crate) fn glass_of(&self, chosen: &Skin) -> Glass {
        let given = chosen.glass();
        let mine = self.changes.get(chosen.key());
        mine.map_or(given, |mine| mine.glass.over(given))
    }

    /// Sets the value of the glass named `part`, from its slider. Whether it is one.
    fn shape_glass(&mut self, part: &str, value: &str) -> bool {
        let (Some(part), Some(value)) = (Part::named(part), value.parse::<f64>().ok()) else {
            return false;
        };
        let Some(chosen) = self.folder_skin().filter(|_| value.is_finite()) else {
            return false;
        };
        let value = value.clamp(0.0, part.most()).round();
        // Set back by hand to what the theme has, it is no change.
        let changed = (value != chosen.glass().part(part)).then_some(value);
        let mine = self.changes.entry(chosen.key().to_owned()).or_default();
        mine.glass.set(part, changed);
        self.changes.retain(|_, mine| !mine.is_empty());
        true
    }

    /// Gives the skin in use the style of the shipped skin `value`, or none for an empty one, when
    /// it is not one the app ships. It is the person's change, as a colour is: the skin's own files
    /// stay as they came. Whether it did.
    fn style_own_skin(&mut self, value: &str) -> bool {
        if !value.is_empty() && !skin::shipped::is_shipped(value) {
            return false;
        }
        let made = self
            .own_skin()
            .and_then(|chosen| skin::read(&chosen.folder?));
        let Some(made) = made else {
            return false;
        };
        let style = (made.described.style != value).then(|| value.to_owned());
        self.changes.entry(made.key().to_owned()).or_default().style = style;
        self.changes.retain(|_, mine| !mine.is_empty());
        self.wear();
        true
    }

    /// The skin in use when it is the person's own, not one the app ships.
    fn own_skin(&self) -> Option<Skin> {
        self.folder_skin()
            .filter(|chosen| !skin::shipped::is_shipped(&chosen.id))
    }

    /// The Style row's choice: none, or one of the skins the app ships.
    fn style_control(chosen: &Skin, language: &str) -> Control {
        let mut choices = vec![crate::settings::page::Choice {
            id: String::new(),
            name: strings::text(language, key::APPEARANCE_STYLE_NONE).to_owned(),
            swatch: None,
        }];
        choices.extend(skin::shipped::ids().filter_map(|id| {
            Some(crate::settings::page::Choice {
                id: id.to_owned(),
                name: skin::shipped::name(id)?.to_owned(),
                swatch: None,
            })
        }));
        Control::select(
            STYLE_ACTION,
            true,
            choices,
            &chosen.described.style,
            PRESET_SELECT_WIDTH,
        )
    }

    /// Blur and Spacing, for a theme whose picture has the window's panes over it. The settings
    /// file and a theme have the other values of the glass too (`skin::glass`).
    fn glass_rows(&self, chosen: &Skin, language: &str) -> [Row; 2] {
        let mine = self.changes.get(chosen.key()).map(|mine| &mine.glass);
        let shown = mine.map_or(chosen.glass(), |mine| mine.over(chosen.glass()));
        [
            (key::APPEARANCE_BLUR, Part::Blur),
            (key::APPEARANCE_SPACING, Part::Spacing),
        ]
        .map(|(label, part)| {
            let mut row = Row::new(strings::text(language, label));
            if mine.is_some_and(|mine| mine.part(part).is_some()) {
                let what = format!("{RESET_GLASS}{}", part.name());
                row = row.with(reset(what, key::APPEARANCE_RESET, language));
            }
            row.with(Control::Slider {
                action: format!("{GLASS_ACTION}{}", part.name()),
                value: shown.part(part),
                most: part.most(),
            })
        })
    }

    fn add_effects(&self, section: &mut Section, chosen: Option<&Skin>, language: &str) {
        let say = |name| strings::text(language, name);
        if chosen.is_some_and(Skin::has_motion) {
            section
                .rows
                .push(Row::new(say(key::APPEARANCE_MOTION)).with(Self::switch(
                    language,
                    MOTION_ACTION,
                    self.motion,
                )));
        }
    }

    fn switch(language: &str, action: &str, on: bool) -> Control {
        let choice = |id: &str, key: Key| crate::settings::page::Choice {
            id: id.to_owned(),
            name: strings::text(language, key).to_owned(),
            swatch: None,
        };
        Control::select(
            action,
            true,
            vec![
                choice(SWITCH_ON, key::APPEARANCE_SOUNDS_ON),
                choice(SWITCH_OFF, key::APPEARANCE_SOUNDS_OFF),
            ],
            if on { SWITCH_ON } else { SWITCH_OFF },
            PRESET_SELECT_WIDTH,
        )
    }

    fn toggle(setting: &mut bool, value: &str) -> bool {
        let plays = match value {
            SWITCH_ON => true,
            SWITCH_OFF => false,
            _ => return false,
        };
        std::mem::replace(setting, plays) != plays
    }

    /// The sound the skin in use plays at `moment`, when the person lets sounds play.
    pub fn sound(&self, moment: skin::Moment) -> Option<PathBuf> {
        if !self.sounds {
            return None;
        }
        self.folder_skin()?.sound(moment)
    }

    /// Chooses the theme at the index `value` names, as `CHOICES` lists them.
    fn choose_listed(&mut self, value: &str) -> bool {
        let Some((choice, follow_day, _)) = value
            .parse::<usize>()
            .ok()
            .and_then(|index| CHOICES.get(index))
        else {
            return false;
        };
        self.choose(*choice);
        self.follow_day = *follow_day;
        true
    }

    /// A mode's own control, `appearance.<mode>.<field>`, changes that field of what the mode's
    /// theme gives, or, for `preset`, the colour theme the mode is in.
    fn set_theme_field(&mut self, action: &str, value: &str) -> bool {
        let Some((mode, field)) = action
            .strip_prefix("appearance.")
            .and_then(|rest| rest.split_once('.'))
            .and_then(|(mode, field)| Some((mode_named(mode)?, field)))
        else {
            return false;
        };
        if field == "preset" {
            return self.choose_preset(mode, value);
        }
        // An accent picked by name is kept by it.
        let by_name = field == "accent" && ACCENTS.iter().any(|(id, ..)| *id == value);
        let Some(field) = (if by_name {
            Some(Field::Accent)
        } else {
            Field::named(field)
        }) else {
            return false;
        };
        let given = self.given(mode).clone();
        let now = self.theme_of(mode).clone();
        let mine = self.changes.entry(given.key).or_default().of_mut(mode);
        let changed = if by_name {
            mine.accent = Some(value.to_owned());
            true
        } else {
            mine.set(field, value, &now)
        };
        if given.settled {
            mine.settle(field, &given.look);
        }
        self.dress();
        changed
    }

    /// Puts `mode` alone in the colour theme `id`. Whether it is one.
    fn choose_preset(&mut self, mode: Mode, id: &str) -> bool {
        if !skin::is_shipped(id) {
            return false;
        }
        let [mut light, mut dark] = MODES.map(|mode| self.base(mode).to_owned());
        match mode {
            Mode::Light => id.clone_into(&mut light),
            Mode::Dark => id.clone_into(&mut dark),
        }
        if light == dark {
            return self.choose_skin(id);
        }
        // The skin comes off: a picture goes with the colours of both its modes.
        self.skin.clear();
        self.pair = Some(Pair { light, dark });
        self.picks += 1;
        self.wear();
        true
    }

    /// Takes back what the person changed of what is in use, so the theme's own shows: one field
    /// of a mode, how much of the picture shows, a value of its glass, its style, or everything. Whether there was such a
    /// change.
    fn reset(&mut self, what: &str) -> bool {
        let before = self.changes.clone();
        let [light, dark] = self.given.clone().map(|given| given.key);
        match what {
            RESET_ALL if light == dark => {
                self.changes.remove(&light);
            }
            RESET_ALL => {
                self.take_back(&light, |mine| mine.light = Default::default());
                self.take_back(&dark, |mine| mine.dark = Default::default());
            }
            RESET_PICTURE => self.take_back(&light, |mine| mine.picture = None),
            RESET_STYLE => self.take_back(&light, |mine| mine.style = None),
            _ if what.starts_with(RESET_GLASS) => {
                let Some(part) = Part::named(&what[RESET_GLASS.len()..]) else {
                    return false;
                };
                self.take_back(&light, |mine| mine.glass.set(part, None));
            }
            _ => {
                let Some((mode, field)) = what
                    .split_once('.')
                    .and_then(|(mode, field)| Some((mode_named(mode)?, Field::named(field)?)))
                else {
                    return false;
                };
                let key = if mode == Mode::Light { light } else { dark };
                self.take_back(&key, |mine| mine.of_mut(mode).clear(field));
            }
        }
        self.changes.retain(|_, mine| !mine.is_empty());
        // A style may have lent the picture the theme's colours are taken from.
        self.wear();
        self.changes != before
    }

    /// Takes something back of what the person changed of the theme kept as `key`.
    fn take_back(&mut self, key: &str, what: impl FnOnce(&mut Changes)) {
        if let Some(mine) = self.changes.get_mut(key) {
            what(mine);
        }
    }

    /// Takes the appearance of `read`, the settings file as it is now on disk, where it differs
    /// from this one. Whether it did.
    pub fn adopt(&mut self, read: Self) -> bool {
        let differs = self.theme != read.theme
            || self.follow_day != read.follow_day
            || self.light != read.light
            || self.dark != read.dark
            || self.skin != read.skin
            || self.pair != read.pair
            || self.changes != read.changes
            || self.sounds != read.sounds
            || self.rotate != read.rotate
            || self.motion != read.motion
            || self.text_size != read.text_size
            || self.font != read.font
            || self.code_font != read.code_font
            || self.icon != read.icon;
        if differs {
            self.tried_from = None;
            if self.skin != read.skin || self.pair != read.pair {
                // Picked in the file, after any theme that is still on its way.
                self.picks += 1;
                self.coming = None;
            }
            self.theme = read.theme;
            self.follow_day = read.follow_day;
            self.light = read.light;
            self.dark = read.dark;
            self.given = read.given;
            self.skin = read.skin;
            self.pair = read.pair;
            self.changes = read.changes;
            self.sounds = read.sounds;
            self.motion = read.motion;
            self.text_size = read.text_size;
            self.font = read.font;
            self.code_font = read.code_font;
            self.icon = read.icon;
            self.rotate_as(read.rotate);
        }
        self.other = read.other;
        differs
    }
}

/// The collection `each` is a tile of: an illustrated theme's own, Colors for a preset, the one
/// the library has it in, and Yours for any other folder of the person's.
fn collection_of(each: &Skin, language: &str) -> std::borrow::Cow<'static, str> {
    let say = |key| strings::text(language, key).into();
    match skin::shipped::collection(&each.id) {
        Some(key) => say(key),
        None if each.folder.is_none() => say(key::APPEARANCE_COLLECTION_COLORS),
        None => skin::library::entry(&each.described.id).map_or_else(
            || say(key::APPEARANCE_COLLECTION_YOURS),
            |entry| online::collection(&entry.collection, language),
        ),
    }
}

/// `each` as its tile shows it in `mode`: the colours its theme derives, over its picture.
fn tile(each: &Skin, mode: Mode, language: &str) -> SkinTile {
    if let Some(group) = skin::shipped::collection(&each.id) {
        // Both modes of a bundled skin name their own colours. Only the backdrop and
        // outline show while the picture loads. No terminal miniature is needed.
        let colors = each.colors(mode);
        return SkinTile {
            collection: strings::text(language, group).into(),
            id: each.id.clone(),
            name: each.name.clone(),
            keywords: each.described.keywords.clone(),
            background: colors.background.clone(),
            foreground: colors.foreground.clone(),
            accent: colors.accent.clone(),
            cta: named_or(&colors.cta, &colors.accent),
            needs_you: colors.needs_you.clone(),
            terminal: Default::default(),
            picture: Some(SkinPicture::Bundled(mode)),
            strength: each.strength(),
            glass: each.glass(),
            coming: false,
        };
    }
    let mut theme = ThemeChoice::shipped(mode);
    if each.folder.is_none() {
        theme.apply_preset(&each.id, mode);
    } else {
        let reading = each.picture(mode).and_then(|path| skin::reading(&path));
        theme.apply_skin(
            each,
            mode,
            reading.as_ref().map(|reading| reading.palette(mode)),
        );
    }
    let derived = crate::theme::derive(&theme.appearance(), mode);
    let hex = |pick: fn(&crate::theme::Theme) -> Oklch, otherwise: &str| {
        derived.as_ref().map_or_else(
            || otherwise.to_owned(),
            |derived| {
                let [red, green, blue] = oklch_to_srgb8(pick(derived));
                format!("#{red:02x}{green:02x}{blue:02x}")
            },
        )
    };
    let picture = each.picture(mode);
    let terminal = derived
        .as_ref()
        .filter(|_| picture.is_none())
        .map(crate::terminal::Palette::from_theme);
    SkinTile {
        collection: collection_of(each, language),
        id: each.id.clone(),
        name: each.name.clone(),
        keywords: each.described.keywords.clone(),
        background: hex(|t| t.background, &theme.background),
        foreground: hex(|t| t.foreground, &theme.foreground),
        accent: hex(|t| t.primary, &theme.accent_color),
        cta: hex(|t| t.cta, &theme.accent_color),
        needs_you: hex(|t| t.statuses.needs_you, &theme.foreground),
        terminal: [2, 3, 4, 5].map(|index| {
            let ink = crate::terminal::cells::Colour::Indexed(index);
            terminal
                .and_then(|palette| palette.text_on_ground(ink, false))
                .map(|c| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b))
                .unwrap_or_else(|| theme.foreground.clone())
        }),
        picture: picture.map(|path| SkinPicture::File(path.to_string_lossy().into_owned())),
        strength: each.strength(),
        glass: each.glass(),
        coming: false,
    }
}

/// The colour a skin names, or `otherwise` where it leaves it out.
fn named_or(named: &str, otherwise: &str) -> String {
    if named.is_empty() { otherwise } else { named }.to_owned()
}

fn mode_named(name: &str) -> Option<Mode> {
    match name {
        "light" => Some(Mode::Light),
        "dark" => Some(Mode::Dark),
        _ => None,
    }
}

/// The button that takes back what the person changed (`RESET_ACTION`).
fn reset(what: String, title: Key, language: &str) -> Control {
    Control::Button {
        action: RESET_ACTION.to_owned(),
        value: what,
        title: strings::text(language, title).to_owned(),
        glyph: None,
    }
}

/// The accents by name; a colour that is none of them shows as custom, last.
fn accent_control(theme: &ThemeChoice, action: &str, language: &str) -> Control {
    let mut accents: Vec<_> = ACCENTS
        .iter()
        .map(|(id, name, fixed)| crate::settings::page::Choice {
            id: (*id).to_owned(),
            name: strings::text(language, *name).to_owned(),
            swatch: Some(fixed.unwrap_or(&theme.foreground).to_owned()),
        })
        .collect();
    if !accents.iter().any(|named| named.id == theme.accent_preset) {
        accents.push(crate::settings::page::Choice {
            id: CUSTOM.to_owned(),
            name: strings::text(language, key::APPEARANCE_ACCENT_CUSTOM).to_owned(),
            swatch: None,
        });
    }
    Control::select(
        action,
        true,
        accents,
        &theme.accent_preset,
        ACCENT_SELECT_WIDTH,
    )
}

/// What a settings file from 1.15 or before kept beside the theme's name (`Copied`), taken out
/// of its section so the section reads as this version's.
#[derive(Default)]
struct Copy {
    modes: [Option<Copied>; 2],
    picture: Option<f64>,
}

impl Copy {
    /// Takes it out of `section`, as far as it reads, and says whether all of it did.
    fn taken_from(section: &mut serde_json::Value) -> (Self, bool) {
        let Some(section) = section.as_object_mut() else {
            return Default::default();
        };
        let mut all = true;
        let mut mode = |name| {
            let (read, reads) = as_far_as_it_reads(name, section.remove(name)?);
            all &= reads;
            read
        };
        let modes = [mode("light"), mode("dark")];
        let picture = section.remove("picture").and_then(|kept| {
            let (read, reads) = as_far_as_it_reads("picture", kept);
            all &= reads;
            read
        });
        (Self { modes, picture }, all)
    }

    fn holds_any(&self) -> bool {
        self.modes.iter().any(Option::is_some) || self.picture.is_some()
    }
}

/// What `name` in the settings holds, without what does not read (`sound`), and whether all of it
/// did.
fn as_far_as_it_reads<T: serde::de::DeserializeOwned>(
    name: &str,
    kept: serde_json::Value,
) -> (Option<T>, bool) {
    let read = |value| serde_json::from_value::<T>(value).ok();
    let sound = sound(name, kept.clone(), &|value| read(value).is_some());
    let all = sound.as_ref() == Some(&kept);
    (sound.and_then(read), all)
}

/// `value` without what does not read, as `reads` tells: a value of the wrong kind, as a hand may
/// write one, is left out by itself, or `null` where that reads, and not with everything beside
/// it. `None` when nothing of it reads. `name` is what the file calls it.
fn sound(
    name: &str,
    value: serde_json::Value,
    reads: &dyn Fn(serde_json::Value) -> bool,
) -> Option<serde_json::Value> {
    use serde_json::Value;
    if reads(value.clone()) {
        return Some(value);
    }
    let Value::Object(kept) = value else {
        eprintln!("\"{name}\" in the settings is not what it takes, and was left out");
        // Which tells it from one that was never written.
        return reads(Value::Null).then_some(Value::Null);
    };
    let kept = kept.into_iter().filter_map(|(key, value)| {
        let alone = |value| reads(Value::Object([(key.clone(), value)].into_iter().collect()));
        let value = sound(&key, value, &alone)?;
        Some((key, value))
    });
    let kept = Value::Object(kept.collect());
    reads(kept.clone()).then_some(kept)
}

/// The value at `share` (0 to 1) along a slider that ends at `most`, in whole steps.
pub fn slider_at(share: f64, most: f64) -> f64 {
    (share.clamp(0.0, 1.0) * most).round()
}

/// The slider's label: its value truncated to a whole number.
pub fn slider_words(value: f64) -> String {
    (value.trunc() as i64).to_string()
}

/// `hex` (six digits) with `channel` (0 red, 1 green, 2 blue) set from text typed in an RGB
/// field. Parses leading spaces, an optional sign and digits, ignores the rest, and clamps to
/// 0 to 255. `None` if no number was typed.
pub fn with_channel(hex: &str, channel: usize, typed: &str) -> Option<String> {
    let digits = hex.trim_start_matches('#');
    if digits.len() != 6 || channel > 2 {
        return None;
    }
    let mut channels = [0u8; 3];
    for (index, value) in channels.iter_mut().enumerate() {
        *value = u8::from_str_radix(digits.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    let text = typed.trim_start();
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let count = rest.chars().take_while(char::is_ascii_digit).count();
    if count == 0 {
        return None;
    }
    // More digits than fit a number are far past 255 already.
    let value = rest[..count].parse::<u64>().unwrap_or(u64::MAX);
    channels[channel] = if negative { 0 } else { value.min(255) as u8 };
    Some(format!(
        "{:02X}{:02X}{:02X}",
        channels[0], channels[1], channels[2]
    ))
}

/// Colour model for the swatch picker: saturation/brightness square, hue bar, hex and RGB
/// fields, and presets. A hex round-trips unchanged.
pub mod picker {
    use super::with_channel;

    /// The words on the button that turns the fields between the hex and the three channels.
    pub const HEX_MODE: &str = "HEX";
    pub const CHANNELS_MODE: &str = "RGB";
    /// Gap between the picker and its swatch, and the minimum margin to the window's edges.
    pub const GAP: f64 = 8.0;
    pub const MARGIN: f64 = 12.0;

    /// Preset colours, eight per row.
    pub const PRESETS: [&str; 56] = [
        "FFFFFF", "E0E0E0", "BDBDBD", "9E9E9E", "757575", "616161", "424242", "000000", //
        "FFCDD2", "F8BBD0", "E1BEE7", "D1C4E9", "C5CAE9", "BBDEFB", "B3E5FC", "B2EBF2", //
        "B2DFDB", "C8E6C9", "DCEDC8", "F0F4C3", "FFF9C4", "FFECB3", "FFE0B2", "FFCCBC", //
        "F44336", "E91E63", "9C27B0", "673AB7", "3F51B5", "2196F3", "03A9F4", "00BCD4", //
        "009688", "4CAF50", "8BC34A", "CDDC39", "FFEB3B", "FFC107", "FF9800", "FF5722", //
        "B71C1C", "880E4F", "4A148C", "311B92", "1A237E", "0D47A1", "01579B", "006064", //
        "FF6F61", "FF8A80", "EA80FC", "B388FF", "82B1FF", "80D8FF", "A7FFEB", "CCFF90",
    ];
    /// Maximum hue. 360 wraps to red (0), so the bar stops short of it.
    const LAST_HUE: f64 = 359.999;
    const HEX_DIGITS: usize = 6;

    /// Channels of `hex` (with or without `#`), 0 to 255. Missing or invalid channels are 0.
    pub fn rgb(hex: &str) -> [u8; 3] {
        let digits = hex.replace('#', "");
        let channel = |at: usize| {
            digits
                .get(at..at + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .unwrap_or(0)
        };
        [channel(0), channel(2), channel(4)]
    }

    /// Hue in degrees, saturation and brightness from 0 to 1.
    pub fn hsv(hex: &str) -> (f64, f64, f64) {
        let [r, g, b] = rgb(hex).map(|channel| f64::from(channel) / 255.0);
        let high = r.max(g).max(b);
        let diff = high - r.min(g).min(b);
        let mut hue = 0.0;
        if diff != 0.0 {
            hue = if high == r {
                ((g - b) / diff) % 6.0
            } else if high == g {
                (b - r) / diff + 2.0
            } else {
                (r - g) / diff + 4.0
            };
        }
        hue = (hue * 60.0 + 360.0) % 360.0;
        (
            if hue.is_nan() { 0.0 } else { hue },
            if high == 0.0 { 0.0 } else { diff / high },
            high,
        )
    }

    /// Six upper-case hex digits, no `#`.
    pub fn hex(hue: f64, saturation: f64, brightness: f64) -> String {
        let chroma = brightness * saturation;
        let x = chroma * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
        let m = brightness - chroma;
        let (r, g, b) = match hue {
            h if (0.0..60.0).contains(&h) => (chroma, x, 0.0),
            h if (60.0..120.0).contains(&h) => (x, chroma, 0.0),
            h if (120.0..180.0).contains(&h) => (0.0, chroma, x),
            h if (180.0..240.0).contains(&h) => (0.0, x, chroma),
            h if (240.0..300.0).contains(&h) => (x, 0.0, chroma),
            h if (300.0..360.0).contains(&h) => (chroma, 0.0, x),
            _ => (0.0, 0.0, 0.0),
        };
        let channel = |value: f64| ((value + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        format!("{:02X}{:02X}{:02X}", channel(r), channel(g), channel(b))
    }

    /// The picker's colour, plus the hue to keep while the colour is a grey (which has none).
    #[derive(Clone, Debug, PartialEq)]
    pub struct Picker {
        hex: String,
        hue: f64,
    }

    impl Picker {
        pub fn open(hex: &str) -> Self {
            let hex = hex.replace('#', "").to_uppercase();
            Self {
                hue: hsv(&hex).0,
                hex,
            }
        }

        pub fn hex(&self) -> &str {
            &self.hex
        }

        pub fn hue(&self) -> f64 {
            self.hue
        }

        /// Sets the colour. The hue updates only if `next` is not a grey.
        pub fn set(&mut self, next: &str) {
            self.hex = next.to_uppercase();
            let (hue, saturation, _) = hsv(&self.hex);
            if saturation > 0.0 {
                self.hue = hue;
            }
        }

        /// Sets saturation and brightness from a point in the square (0 to 1 on each axis).
        pub fn drag_square(&mut self, across: f64, down: f64) {
            let next = hex(
                self.hue,
                across.clamp(0.0, 1.0),
                (1.0 - down).clamp(0.0, 1.0),
            );
            self.set(&next);
        }

        /// Sets the hue from a point `across` the bar (0 to 1).
        pub fn drag_hue(&mut self, across: f64) {
            self.hue = (across * 360.0).clamp(0.0, LAST_HUE);
            let (_, saturation, brightness) = hsv(&self.hex);
            let next = hex(self.hue, saturation, brightness);
            self.set(&next);
        }

        /// Applies each keystroke in a channel field (0 red, 1 green, 2 blue) immediately if it
        /// parses as a number. Returns whether the colour changed.
        pub fn type_channel(&mut self, channel: usize, typed: &str) -> bool {
            let Some(next) = with_channel(&self.hex, channel, typed) else {
                return false;
            };
            self.set(&next);
            true
        }

        /// On leaving the hex field, takes the first six hex digits typed, dropping other
        /// characters. Fewer than six leaves the colour. Returns whether it was taken.
        pub fn commit_hex(&mut self, typed: &str) -> bool {
            let clean: String = typed
                .chars()
                .filter(char::is_ascii_hexdigit)
                .take(HEX_DIGITS)
                .collect();
            if clean.len() != HEX_DIGITS {
                return false;
            }
            self.set(&clean);
            true
        }

        /// Sets a colour from the eyedropper, channels 0 to 1.
        pub fn sampled(&mut self, red: f64, green: f64, blue: f64) {
            let channel = |value: f64| (value * 255.0).round() as i64;
            let next = format!(
                "{:02X}{:02X}{:02X}",
                channel(red),
                channel(green),
                channel(blue)
            );
            self.set(&next);
        }
    }

    /// Hex field text while typing: upper case, at most six characters.
    pub fn typed_hex(typed: &str) -> String {
        typed.to_uppercase().chars().take(HEX_DIGITS).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::changes::ModeChanges;
    use super::*;

    #[test]
    fn the_developer_themes_bring_their_makers_colours_and_terminal_palettes() {
        let index = |id: &str| PRESETS.iter().position(|each| each.id == id).expect(id);
        let dracula = index("dracula");
        assert_eq!(
            PRESETS[dracula].dark,
            ("#282A36", "#F8F8F2", "#BD93F9", 50.0)
        );
        let (light, dark) = PRESETS[dracula].terminal;
        assert_eq!(dark.expect("Dracula's")[1], "#FF5555");
        assert_eq!(light.expect("Alucard's").len(), 16);
        // A theme with no light one of its own, or no whole palette, derives what it lacks.
        let synthwave = index("synthwave-84");
        assert_eq!(PRESETS[synthwave].terminal, (Some(&[][..]), Some(&[][..])));
        assert!(
            PRESETS.iter().all(|preset| preset.id != "shades-of-purple"),
            "its licence"
        );
        let mut settings = Settings::default();
        assert!(settings.act("appearance.dark.preset", "catppuccin"));
        assert_eq!(settings.dark.background, "#1E1E2E");
    }

    #[test]
    fn borrowed_styles_keep_gallery_order_and_a_tick_at_both_levels() {
        use crate::menus::{Check, Entry, Menu};
        let plain = Entry::item("", "None");
        let mut entries = vec![plain.clone()];
        for id in skin::shipped::ids() {
            let mut child = Entry::item(id, skin::shipped::name(id).expect("theme"));
            if id == "koi-pond" {
                child.check = Check::On;
            }
            entries.push(child);
        }
        let mut menu = Menu::new("", entries);
        group_styles(&mut menu, "en");
        assert_eq!(menu.entries[0], plain);
        let ticked: Vec<_> = menu
            .entries
            .iter()
            .filter(|entry| entry.check == Check::On)
            .map(|entry| entry.title.as_str())
            .collect();
        assert_eq!(ticked, ["Nature"]);
        let children: Vec<_> = menu
            .entries
            .iter()
            .filter_map(|e| e.submenu.as_ref())
            .flat_map(|m| &m.entries)
            .collect();
        assert!(children
            .iter()
            .map(|e| e.id.as_str())
            .eq(skin::shipped::ids()));
        let active: Vec<_> = children
            .iter()
            .filter(|e| e.check == Check::On)
            .map(|e| e.title.as_str())
            .collect();
        assert_eq!(active, ["Koi Pond"]);
    }

    #[test]
    fn the_person_s_own_skin_takes_a_shipped_skin_s_style_and_lets_it_go() {
        let folder = tempfile::tempdir().expect("folder");
        let settings_file = folder.path().join("settings.json");
        let skin = folder.path().join(skin::FOLDER).join("Beach.nrskin");
        std::fs::create_dir_all(&skin).expect("skin");
        std::fs::write(
            skin.join(skin::FILE),
            r#"{ "name": "Beach", "picture": "beach.jpg" }"#,
        )
        .expect("skin.json");
        let mut settings = Settings::open(&settings_file);
        assert!(settings.choose_skin("Beach.nrskin"));
        assert!(settings.act(STYLE_ACTION, "matchday"));
        let styled = settings.folder_skin().expect("its folder");
        assert_eq!(
            styled.style.map(|style| style.name),
            Some("Matchday".to_owned())
        );
        assert!(
            !settings.act(STYLE_ACTION, "Beach.nrskin"),
            "no shipped skin"
        );
        assert!(settings.act(STYLE_ACTION, ""));
        assert!(settings.folder_skin().expect("its folder").style.is_none());
        assert!(settings.changes.is_empty());
        let file = std::fs::read_to_string(skin.join(skin::FILE)).expect("skin.json");
        assert!(!file.contains("style"), "the skin's own file is as it was");
        // A skin the app ships takes no style.
        assert!(settings.choose_skin("kingdom"));
        assert!(!settings.act(STYLE_ACTION, "matchday"));
    }

    #[test]
    fn a_skin_s_sounds_play_until_the_person_turns_them_off() {
        let folder = tempfile::tempdir().expect("folder");
        let settings_file = folder.path().join("settings.json");
        let skin = folder.path().join(skin::FOLDER).join("Horn.nrskin");
        std::fs::create_dir_all(&skin).expect("skin");
        std::fs::write(
            skin.join(skin::FILE),
            r#"{ "name": "Horn", "sounds": { "needsYou": "horn.wav" } }"#,
        )
        .expect("skin.json");
        let mut settings = Settings::open(&settings_file);
        assert!(settings.choose_skin("Horn.nrskin"));
        assert_eq!(
            settings.sound(skin::Moment::NeedsYou),
            Some(skin.join("horn.wav"))
        );
        assert_eq!(settings.sound(skin::Moment::Finished), None);
        assert!(settings.act(SOUNDS_ACTION, SWITCH_OFF));
        assert!(!settings.act(SOUNDS_ACTION, SWITCH_OFF), "already off");
        assert!(!settings.act(SOUNDS_ACTION, "loud"));
        assert_eq!(settings.sound(skin::Moment::NeedsYou), None);
        // Kept in the file only once turned off, and read back so.
        settings.save().expect("saved");
        let written = std::fs::read_to_string(&settings_file).expect("written");
        assert!(written.contains("\"sounds\": false"), "{written}");
        assert!(!Settings::open(&settings_file).sounds);
        assert!(Settings::default().sounds);
    }

    /// The page behind Customize while the theme of `mode` shows, and that mode's colours on
    /// it: its last section, under what the theme in use lets the person set.
    fn customized(settings: &Settings, mode: Mode) -> (Page, Section) {
        let mut shown = settings.clone();
        shown.showing_dark = mode == Mode::Dark;
        shown.act(themes::VIEW_ACTION, themes::CUSTOMIZE);
        let page = shown.page("en");
        let colours = page.sections.last().expect("the mode's colours").clone();
        (page, colours)
    }

    #[test]
    fn customize_offers_the_mode_then_the_colours_of_the_theme_shown() {
        use crate::settings::page::Choice as Named;
        let mut settings = Settings::default();
        let (page, dark) = customized(&settings, Mode::Dark);
        let (_, light) = customized(&settings, Mode::Light);
        assert_eq!(
            (dark.label.as_str(), light.label.as_str()),
            ("Dark theme", "Light theme")
        );
        assert_eq!(
            page.action,
            Some(Control::Theme {
                action: THEME_ACTION.into(),
                labels: ["Light", "Dark", "System", "Daylight"]
                    .map(String::from)
                    .into(),
                selected: 2
            })
        );
        let Some(Control::Select {
            action,
            choices,
            selected,
            width,
            ..
        }) = &dark.action
        else {
            panic!("the preset's dropdown")
        };
        assert_eq!(
            (
                action.as_str(),
                choices.len(),
                choices[*selected].id.as_str(),
                *width
            ),
            ("appearance.dark.preset", PRESETS.len(), "northroom", 160.0)
        );
        let accent = &dark.rows[0];
        let Control::Select {
            choices,
            selected,
            width,
            ..
        } = &accent.controls[0]
        else {
            panic!("the accent's dropdown")
        };
        // A monochrome accent uses the theme's text colour.
        assert_eq!(
            choices[0],
            Named {
                id: "neutral".into(),
                name: "Monochrome".into(),
                swatch: Some("#EEEEF0".into())
            }
        );
        assert_eq!((choices[*selected].id.as_str(), *width), ("neutral", 144.0));
        assert_eq!(
            accent.controls[1],
            Control::Color {
                action: "appearance.dark.accent-color".into(),
                hex: "#EEEEF0".into()
            }
        );
        assert_eq!(
            light.rows[4].controls,
            [Control::Slider {
                action: "appearance.light.contrast".into(),
                value: 50.0,
                most: 100.0
            }]
        );

        // A colour changed by hand leaves the theme on, with the way back beside the colour.
        assert!(settings.act("appearance.dark.accent-color", "#123456"));
        let (_, dark) = customized(&settings, Mode::Dark);
        let Some(Control::Select {
            choices, selected, ..
        }) = &dark.action
        else {
            panic!("the preset's dropdown")
        };
        assert_eq!(
            (
                choices.len(),
                choices[*selected].id.as_str(),
                choices[*selected].name.as_str()
            ),
            (PRESETS.len(), "northroom", "Northroom")
        );
        assert_eq!(
            dark.rows[0].controls[0],
            Control::Button {
                action: RESET_ACTION.into(),
                value: "dark.accent-color".into(),
                title: "Reset".into(),
                glyph: None,
            }
        );
        let Control::Select {
            choices, selected, ..
        } = &dark.rows[0].controls[1]
        else {
            panic!("the accent's dropdown")
        };
        assert_eq!(
            (
                choices[*selected].id.as_str(),
                choices[*selected].swatch.as_ref()
            ),
            ("custom", None)
        );
        let english = choices_named(&customized(&settings, Mode::Light).1);
        let names: Vec<&str> = english.iter().map(|choice| choice.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Northroom",
                "Terminal",
                "Nord",
                "Rosé Pine",
                "Gruvbox",
                "Solarized",
                "GitHub",
                "One Dark Pro",
                "Dracula",
                "Ayu",
                "Night Owl",
                "Tokyo Night",
                "SynthWave ’84",
                "Cobalt2",
                "Catppuccin",
                "High Contrast",
                "Graphite",
                "Newsprint",
                "Espresso",
                "Sage",
                "Fog",
                "Oyster",
                "Fjord",
                "Amethyst",
                "Ultramarine",
                "Tangerine",
                "Black Cherry",
                "Mint Chip",
                "Amber CRT",
                "Phosphor",
                "Bubblegum",
                "Electric",
            ]
        );
    }

    /// The choices of the preset dropdown at the heading of a mode's `colours`.
    fn choices_named(colours: &Section) -> Vec<crate::settings::page::Choice> {
        let Some(Control::Select { choices, .. }) = &colours.action else {
            panic!("the preset's dropdown")
        };
        choices.clone()
    }

    #[test]
    fn the_appearance_page_acts_on_the_mode_its_control_names() {
        let mut settings = Settings::default();
        assert!(settings.act(THEME_ACTION, "1"));
        assert_eq!(
            (settings.theme, settings.shown_choice()),
            (Choice::Dark, Choice::Dark)
        );
        assert!(!settings.act(THEME_ACTION, "4"), "no fifth choice");
        assert!(settings.act("appearance.light.preset", "nord"));
        assert_eq!(
            (
                settings.light.preset.as_str(),
                settings.dark.preset.as_str()
            ),
            ("nord", "northroom")
        );
        assert!(!settings.act("appearance.light.preset", "sepia"));
        assert!(settings.act("appearance.dark.accent", "teal"));
        assert_eq!(settings.dark.accent_color, "#009B9B");
        assert!(
            !settings.act("appearance.dark.background", "#12345"),
            "a malformed colour changes nothing"
        );
        assert!(!settings.act("appearance.dark.cta", "red"));
        assert!(settings.act("appearance.dark.background", "#0A0B0C"));
        assert!(settings.act("appearance.dark.foreground", "#FAFAFA"));
        assert!(settings.act("appearance.dark.cta", "#FF0000"));
        assert!(settings.act("appearance.light.contrast", "62.4"));
        assert_eq!(settings.light.contrast, 62.0);
        assert!(!settings.act("appearance.light.contrast", "loud"));
        assert!(!settings.act("appearance.sepia.background", "#000000"));
    }

    #[test]
    fn the_slider_writes_its_contrast_as_a_whole_number() {
        assert_eq!(
            (slider_words(50.0), slider_words(0.0), slider_words(99.6)),
            ("50".into(), "0".into(), "99".into())
        );
        assert_eq!(slider_words(slider_at(0.624, 100.0)), "62");
    }

    #[test]
    fn a_preset_sets_the_colours_and_names_its_accent() {
        let mut theme = ThemeChoice::shipped(Mode::Dark);
        assert_eq!(
            (theme.background.as_str(), theme.accent_preset.as_str()),
            ("#111111", "neutral")
        );
        assert!(theme.apply_preset("terminal", Mode::Dark));
        assert_eq!(theme.background, "#0B110D");
        assert_eq!(
            (theme.accent_color.as_str(), theme.accent_preset.as_str()),
            ("#30A054", "green")
        );
        assert_eq!(
            theme.cta_color, "#DFECE1",
            "the call to action stays the text colour"
        );
        assert!(theme.apply_preset("gruvbox", Mode::Light));
        assert_eq!(
            (theme.accent_color.as_str(), theme.accent_preset.as_str()),
            ("#D65D0E", "custom"),
            "a palette's own accent has no name"
        );
        assert!(!theme.apply_preset("custom", Mode::Light));
    }

    #[test]
    fn an_edit_by_hand_stays_a_change_and_monochrome_follows_the_text() {
        let mut settings = Settings::default();
        let light = |settings: &Settings| {
            let look = &settings.light;
            (
                look.accent_color.clone(),
                look.cta_color.clone(),
                look.accent_preset.clone(),
            )
        };
        assert!(settings.act("appearance.light.foreground", "#202020"));
        assert_eq!(settings.light.preset, NORTHROOM, "the theme is still on");
        assert_eq!(
            light(&settings),
            ("#202020".into(), "#202020".into(), "neutral".into())
        );
        assert!(settings.act("appearance.light.accent-color", "#e34a49"));
        assert_eq!(
            settings.light.accent_preset, "red",
            "a typed hex shows as its name in any case"
        );
        assert!(settings.act("appearance.light.foreground", "#101010"));
        assert_eq!(settings.light.accent_color, "#e34a49", "a colour stays");
        assert_eq!(settings.light.cta_color, "#101010");
        assert!(settings.act("appearance.light.accent-color", "#123456"));
        assert_eq!(settings.light.accent_preset, CUSTOM);
        // Picked by its name, or as the colour the text has now, the accent follows the text.
        for (field, value) in [("accent", "neutral"), ("accent-color", "#101010")] {
            assert!(settings.act(&format!("appearance.light.{field}"), value));
            assert!(settings.act("appearance.light.foreground", "#303030"));
            assert_eq!(settings.light.accent_color, "#303030", "{field}");
            assert!(settings.act("appearance.light.foreground", "#101010"));
        }
        assert!(settings.act("appearance.light.contrast", "140"));
        assert_eq!(settings.light.contrast, 100.0);
    }

    #[test]
    fn choices_are_kept_and_read_back() {
        let directory = tempfile::tempdir().expect("directory");
        let file = directory.path().join("settings.json");
        std::fs::write(&file, "{ \"drive\": \"/a\" }").expect("another key");
        let mut settings = Settings::open(&file);
        assert_eq!(settings.theme, Choice::System);
        assert_eq!(settings.dark, ThemeChoice::shipped(Mode::Dark));
        assert_eq!(settings.mode(true), Mode::Dark);
        settings.theme = Choice::Light;
        assert!(settings.act("appearance.dark.preset", "nord"));
        settings.save().expect("save");

        let again = Settings::open(&file);
        assert_eq!(again.theme, Choice::Light);
        assert_eq!(again.dark.preset, "nord");
        assert_eq!(again.mode(true), Mode::Light);
        let kept = crate::settings::file::read(&file).expect("settings");
        assert_eq!(kept["drive"], "/a", "the other keys are left as they were");
        assert_eq!(
            kept["appearance"],
            serde_json::json!({
                "theme": "light",
                "pair": { "light": "northroom", "dark": "nord" }
            }),
            "no colour of a theme is copied into the file"
        );
    }

    #[test]
    fn state_colours_are_the_theme_s_until_the_person_changes_one() {
        let mut settings = Settings::default();
        let shown = |settings: &Settings, field: &str| {
            let page = customized(settings, Mode::Dark).0;
            match page.control(&format!("appearance.dark.{field}")) {
                Some(Control::Color { hex, .. }) => hex.clone(),
                other => panic!("a colour, not {other:?}"),
            }
        };
        let derived = settings.dark.derived_status(Mode::Dark);
        // Each shows what the theme gives it, and says nothing of it in the file.
        assert_eq!(shown(&settings, "needs-you"), derived.needs_you);
        assert_eq!(shown(&settings, "idle"), derived.idle);
        assert!(settings.dark.status().needs_you.is_empty());
        assert!(settings.act("appearance.dark.needs-you", "#FF8FB1"));
        assert_eq!(settings.dark.appearance().status.needs_you, "#FF8FB1");
        assert_eq!(shown(&settings, "needs-you"), "#FF8FB1");
        assert_eq!(shown(&settings, "idle"), derived.idle);
        assert!(!settings.act("appearance.dark.needs-you", "pink"));
        assert!(
            settings.light.status().needs_you.is_empty(),
            "each mode has its own"
        );
        assert!(settings.act(RESET_ACTION, "dark.needs-you"));
        assert_eq!(shown(&settings, "needs-you"), derived.needs_you);
    }

    /// Settings kept in `folder`, with a skins folder beside them holding `skins` (folder name,
    /// `skin.json`).
    fn with_skins(folder: &std::path::Path, skins: &[(&str, &str)]) -> Settings {
        for (name, json) in skins {
            let skin = folder.join(crate::skin::FOLDER).join(name);
            std::fs::create_dir_all(&skin).expect("a skin folder");
            std::fs::write(skin.join(crate::skin::FILE), json).expect("skin.json");
        }
        Settings::open(&folder.join("settings.json"))
    }

    fn skins_of(page: &Page) -> (Vec<SkinTile>, Option<usize>) {
        page.sections[0]
            .rows
            .iter()
            .flat_map(|row| &row.controls)
            .find_map(|control| match control {
                Control::Skins {
                    tiles, selected, ..
                } => Some((tiles.clone(), *selected)),
                _ => None,
            })
            .expect("the skins' tiles")
    }

    #[test]
    fn a_skin_puts_its_colours_on_both_themes_and_northroom_s_where_it_names_none() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(
            folder.path(),
            &[(
                "Ink.nrskin",
                r##"{ "name": "Ink", "dark": { "background": "#101820", "accent": "#5E81AC",
                     "needsYou": "#FFB347", "contrast": 70 } }"##,
            )],
        );
        assert!(settings.act(SKIN_ACTION, "Ink.nrskin"));
        assert_eq!(settings.skin, "Ink.nrskin");
        assert_eq!(settings.dark.background, "#101820");
        assert_eq!(settings.dark.accent_color, "#5E81AC");
        assert_eq!(settings.dark.needs_you, "#FFB347");
        assert_eq!(settings.dark.contrast, 70.0);
        assert_eq!(settings.dark.preset, "Ink.nrskin");
        // Its call to action is its accent, since it names none.
        assert_eq!(settings.dark.cta_color, "#5E81AC");
        // What it leaves out is Northroom's, the call to action monochrome with it.
        let shipped = ThemeChoice::shipped(Mode::Dark);
        assert_eq!(settings.dark.foreground, shipped.foreground);
        let light = ThemeChoice::shipped(Mode::Light);
        assert_eq!(settings.light.background, light.background);
        assert_eq!(settings.light.cta_color, light.foreground);
        assert!(!settings.act(SKIN_ACTION, "Gone.nrskin"));
        // A preset is a skin too, and its colours are the preset's: its call to action is its
        // text colour, whatever its accent.
        assert!(settings.act(SKIN_ACTION, "nord"));
        assert_eq!(settings.dark.preset, "nord");
        assert_eq!(settings.skin, "nord");
        assert_eq!(settings.backdrop(Mode::Dark), None);
        assert_ne!(settings.dark.accent_color, settings.dark.foreground);
        assert_eq!(settings.dark.cta_color, settings.dark.foreground);
    }

    #[test]
    fn a_skin_that_names_its_call_to_action_keeps_it_over_its_accent() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(
            folder.path(),
            &[(
                "Ink.nrskin",
                r##"{ "dark": { "accent": "#5E81AC", "cta": "#EBCB8B" } }"##,
            )],
        );
        assert!(settings.act(SKIN_ACTION, "Ink.nrskin"));
        assert_eq!(settings.dark.accent_color, "#5E81AC");
        assert_eq!(settings.dark.cta_color, "#EBCB8B");
    }

    #[test]
    fn whether_a_picture_moves_persists_across_skins() {
        let folder = tempfile::tempdir().expect("folder");
        let mut s = with_skins(
            folder.path(),
            &[("Lake.nrskin", r#"{ "dark":{"picture":"stars.GIF"} }"#)],
        );
        assert!(s.motion && s.choose_skin("Lake.nrskin"));
        let has = |s: &Settings, id: &str| customized(s, Mode::Light).0.control(id).is_some();
        assert!(has(&s, MOTION_ACTION));
        assert!(!has(&s, "appearance.glass.blur"), "no pane stands on a GIF");
        assert!(s.act(MOTION_ACTION, "off"));
        assert!(s.choose_skin("nord"));
        assert!(!has(&s, MOTION_ACTION));
        let saved = serde_json::to_value(&s).expect("json");
        let read: Settings = serde_json::from_value(saved).expect("settings");
        assert!(!read.motion);
    }

    #[test]
    fn the_glass_is_the_theme_s_until_the_person_changes_a_value_and_stays_with_that_theme() {
        let folder = tempfile::tempdir().expect("folder");
        let mut s = with_skins(
            folder.path(),
            &[
                (
                    "Pond.nrskin",
                    r#"{ "picture": "a.png", "glass": { "blur": 40, "corners": 4 } }"#,
                ),
                ("Hill.nrskin", r#"{ "picture": "b.png" }"#),
            ],
        );
        assert!(s.choose_skin("Pond.nrskin"));
        let pond = Glass {
            blur: 40.0,
            corners: 4.0,
            ..Glass::PLAIN
        };
        assert_eq!(s.glass(), pond);
        assert!(s.act("appearance.glass.spacing", "0"));
        assert!(!s.act("appearance.glass.colour", "0"));
        assert!(!s.act("appearance.glass.blur", "NaN"));
        let touching = Glass {
            spacing: 0.0,
            ..pond
        };
        assert_eq!((s.glass(), s.changed()), (touching, 1));

        assert!(s.choose_skin("Hill.nrskin"));
        assert_eq!(s.glass(), Glass::PLAIN);
        assert!(s.choose_skin("Pond.nrskin"));
        assert_eq!(s.glass(), touching, "the changes wait with the theme");

        let (page, _) = customized(&s, Mode::Light);
        assert!(page.control("appearance.glass.blur").is_some());
        assert!(s.act(RESET_ACTION, "glass.spacing"));
        assert_eq!((s.glass(), s.changed()), (pond, 0));
        // Dragged back to where the theme has it, it is no change either.
        assert!(s.act("appearance.glass.blur", "70") && s.act("appearance.glass.blur", "40"));
        assert_eq!(s.changed(), 0);
    }

    #[test]
    fn glass_written_into_the_file_is_taken_up() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        let mut current = Settings::default();
        std::fs::write(
            &file,
            r#"{ "appearance": { "playGif": false, "changes": { "a": { "glass": { "solid": 60 } } } } }"#,
        )
        .expect("written");
        assert!(current.adopt(Settings::read(&file).expect("read")));
        assert!(!current.motion);
        assert_eq!(current.changes["a"].glass.solid, Some(60.0));
        assert!(!current.adopt(Settings::read(&file).expect("read")), "once");
    }

    #[test]
    fn a_picture_skin_takes_its_colours_once_its_picture_is_read() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(
            folder.path(),
            &[("Dusk.nrskin", r#"{ "picture": "sky.png", "strength": 60 }"#)],
        );
        let picture = folder
            .path()
            .join(crate::skin::FOLDER)
            .join("Dusk.nrskin")
            .join("sky.png");
        assert!(settings.choose_skin("Dusk.nrskin"));
        // Until it is read: Northroom's colours and no picture behind the window.
        assert_eq!(
            settings.dark.background,
            ThemeChoice::shipped(Mode::Dark).background
        );
        assert_eq!(settings.backdrop(Mode::Dark), None);
        let pink: Vec<u8> = (0..64).flat_map(|_| [170, 120, 255, 255]).collect();
        let reading = crate::skin::picture::read(&crate::skin::picture::Pixels {
            width: 8,
            height: 8,
            bgra: &pink,
        })
        .expect("a reading");
        crate::skin::keep_reading(&picture, reading.clone());
        assert!(!settings.picture_read(&folder.path().join("other.png")));
        assert!(settings.picture_read(&picture));
        assert_eq!(settings.dark.background, reading.dark.background);
        assert_eq!(settings.dark.accent_color, reading.dark.accent);
        assert_eq!(settings.dark.cta_color, reading.dark.accent);
        assert!(!settings.picture_read(&picture), "read once is enough");
        let backdrop = settings.backdrop(Mode::Dark).expect("a picture");
        assert_eq!(backdrop.strength, 60.0);
        assert_eq!(backdrop.worst, reading.worst_dark);
        // The person's own amount outlasts the skin's.
        assert!(settings.act(PICTURE_ACTION, "25.4"));
        assert_eq!(
            settings.backdrop(Mode::Dark).expect("a picture").strength,
            25.0
        );
        assert!(!settings.act(PICTURE_ACTION, "lots"));
    }

    #[test]
    fn high_contrast_uses_the_full_text_range_in_both_modes() {
        use crate::theme::{contrast_ratio, derive};
        for mode in [Mode::Light, Mode::Dark] {
            let mut colors = ThemeChoice::shipped(mode);
            assert!(colors.apply_preset("high-contrast", mode));
            let theme = derive(&colors.appearance(), mode).expect("theme");
            let ratio = contrast_ratio(theme.foreground, theme.background);
            assert!(ratio >= 18.0, "{mode:?} {ratio:.2}");
        }
    }

    #[test]
    fn every_shipped_look_keeps_its_labels_and_terminal_inks_legible_in_both_modes() {
        use crate::terminal::{cells::Colour, Palette};
        use crate::theme::{contrast_ratio, derive, srgb8_to_oklch};
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        for each in skin::list(settings.skins_folder().as_deref(), "en") {
            assert!(settings.choose_skin(&each.id));
            for (mode, worst) in [(Mode::Light, [0; 3]), (Mode::Dark, [255; 3])] {
                let mut look = settings.theme_of(mode).appearance();
                // More severe than even the brightest lamp or darkest patch in a scene.
                look.picture = each.picture(mode).map(|picture| Backdrop {
                    worst,
                    strength: 100.0,
                    glass: skin::is_scene(&picture),
                    solid: 0.0,
                });
                let theme = derive(&look, mode).expect("theme");
                let ground = theme.veil.map_or(theme.background, |veil| veil.ground);
                let check = |ink, base, floor, part| {
                    let ratio = contrast_ratio(ink, base);
                    assert!(ratio >= floor, "{} {mode:?} {part} {ratio:.2}", each.id);
                };
                check(theme.foreground, ground, 7.0, "text");
                check(theme.muted_foreground, ground, 4.5, "muted");
                check(theme.cta_foreground, theme.cta, 4.5, "button");
                check(theme.primary_foreground, theme.primary, 4.5, "accent label");
                check(
                    theme.statuses.needs_you_foreground,
                    theme.statuses.needs_you,
                    4.5,
                    "status label",
                );
                let palette = Palette::from_theme(&theme);
                for index in 0..16 {
                    let ink = palette
                        .text_on_ground(Colour::Indexed(index), false)
                        .expect("ink");
                    check(
                        srgb8_to_oklch([ink.r, ink.g, ink.b]),
                        ground,
                        4.5,
                        "terminal",
                    );
                }
            }
        }
    }

    #[test]
    fn the_gallery_reuses_the_active_description_and_shares_only_a_named_skin() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[("Ink.nrskin", "{}")]);
        let personal = settings.skins_folder().expect("skins").join("Ink.nrskin");
        assert!(settings.folder_skin_of("Ink.nrskin").is_some());
        assert!(settings
            .folder_skin_of(personal.to_str().expect("path"))
            .is_none());
        assert!(settings.folder_skin_of("./Ink.nrskin").is_none());
        assert!(settings.folder_skin_of("northroom").is_none());

        assert!(settings.choose_skin("koi-pond"));
        let chosen = settings.folder_skin().expect("Koi Pond");
        let file = chosen.picture(Mode::Light).expect("day scene");
        std::fs::remove_file(&file).expect("simulate a lost picture");
        let page = settings.page("en");
        let (tiles, active) = skins_of(&page);
        assert_eq!(tiles[active.expect("active")].id, "koi-pond");
        let (page, _) = customized(&settings, Mode::Light);
        assert!(page.controls().any(|c| c.action() == PICTURE_ACTION));
        assert!(page.controls().any(|c| c.action() == SOUNDS_ACTION));
        assert!(!file.exists(), "a refresh never needs to unpack scenes");
        assert!(settings.folder_skin_of("koi-pond").is_some());
        assert!(file.exists(), "a share gets a complete folder");
    }

    #[test]
    fn the_tiles_list_every_skin_in_the_colours_it_gives_with_the_one_in_use_ringed() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(
            folder.path(),
            &[(
                "Ink.nrskin",
                r##"{ "name": "Ink", "picture": "p.png", "dark": { "background": "#101820" } }"##,
            )],
        );
        settings.showing_dark = true;
        let (tiles, selected) = skins_of(&settings.page("en"));
        let shipped = crate::skin::shipped::ids().count();
        assert_eq!(tiles.len(), PRESETS.len() + shipped + 1);
        assert_eq!(
            selected,
            Some(shipped),
            "Northroom's own until another is chosen"
        );
        assert_eq!(tiles[shipped].id, "northroom");
        assert!(tiles[..shipped].iter().all(|tile| tile.picture.is_some()));
        let nord = tiles.iter().find(|tile| tile.id == "nord").expect("Nord");
        assert_eq!(nord.terminal[0], "#a3be8c", "Nord's own terminal green");
        let ink = tiles.last().expect("the person's skin");
        assert_eq!(ink.name, "Ink");
        assert_eq!(ink.background, "#101820");
        assert_eq!(ink.collection, "Yours");
        assert!(matches!(&ink.picture,Some(SkinPicture::File(path)) if path.ends_with("p.png")));
        assert!(tiles[shipped].picture.is_none());
        assert!(settings.choose_skin("Ink.nrskin"));
        let page = settings.page("en");
        assert_eq!(skins_of(&page).1, Some(PRESETS.len() + shipped));
        // A colour theme for one mode is offered beside colours alone: a picture theme is both.
        let (page, dark) = customized(&settings, Mode::Dark);
        assert_eq!((page.title.as_str(), &dark.action), ("Ink", &None));
        // A skin with a picture has a row for how much of it shows.
        assert!(page.control(PICTURE_ACTION).is_some());
        assert!(settings.choose_skin("solarized"));
        let page = settings.page("en");
        let (tiles, active) = skins_of(&page);
        assert_eq!(tiles[active.expect("selected preset")].id, "solarized");
        let (page, dark) = customized(&settings, Mode::Dark);
        assert!(page.control(PICTURE_ACTION).is_none());
        assert!(matches!(&dark.action, Some(Control::Select { .. })));
    }

    #[test]
    fn a_state_the_theme_names_no_colour_for_shows_the_one_worked_out() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        // Kingdom names the colours of two states and leaves the others.
        assert!(settings.choose_skin("kingdom"));
        assert!(!settings.dark.needs_you.is_empty() && settings.dark.working.is_empty());
        let given = settings.dark.derived_status(Mode::Dark);
        let (page, _) = customized(&settings, Mode::Dark);
        let shown = |field: &str| match page.control(&format!("appearance.dark.{field}")) {
            Some(Control::Color { hex, .. }) => hex.clone(),
            other => panic!("a colour, not {other:?}"),
        };
        assert_eq!(shown("needs-you"), settings.dark.needs_you);
        assert_eq!(shown("working"), given.working);
        assert_eq!(shown("idle"), given.idle);
        assert!(well_formed(&shown("working")), "{}", shown("working"));
    }

    #[test]
    fn a_skin_written_into_the_file_is_put_on_with_the_person_s_changes() {
        let folder = tempfile::tempdir().expect("folder");
        with_skins(
            folder.path(),
            &[(
                "Ink.nrskin",
                r##"{ "dark": { "background": "#101820" }, "light": { "background": "#F0F4F8" } }"##,
            )],
        );
        let file = folder.path().join("settings.json");
        let read = |written: serde_json::Value| {
            std::fs::write(&file, written.to_string()).expect("written");
            Settings::open(&file)
        };
        let settings = read(serde_json::json!({ "appearance": {
            "skin": "Ink.nrskin",
            "changes": {
                "Ink.nrskin": { "light": { "background": "#FFFFFF", "accent": "teal" } }
            }
        } }));
        assert_eq!(settings.dark.background, "#101820");
        assert_eq!(settings.dark.preset, "Ink.nrskin");
        assert_eq!(settings.light.background, "#FFFFFF");
        assert_eq!(settings.light.accent_color, "#009B9B", "an accent by name");
        // A preset named so is put on too.
        let settings = read(serde_json::json!({ "appearance": { "skin": "nord" } }));
        assert_eq!(settings.dark.preset, "nord");
    }

    /// One mode as versions up to 1.15 wrote it, every colour of `look` spelled out.
    fn copied(look: &ThemeChoice, preset: &str) -> serde_json::Value {
        let mut written = serde_json::json!({
            "preset": preset,
            "accentPreset": look.accent_preset,
            "accentColor": look.accent_color,
            "ctaColor": look.cta_color,
            "background": look.background,
            "foreground": look.foreground,
            "contrast": look.contrast,
        });
        for (state, colour) in [
            ("needsYou", &look.needs_you),
            ("finished", &look.finished),
            ("working", &look.working),
            ("idle", &look.idle),
        ] {
            if !colour.is_empty() {
                written[state] = serde_json::json!(colour);
            }
        }
        if !look.terminal.is_empty() {
            written["terminal"] = serde_json::json!(look.terminal);
        }
        written
    }

    /// `appearance` read from a file of an earlier version in `folder`, and what this one then
    /// keeps in its place.
    fn moved_over(folder: &Path, appearance: serde_json::Value) -> (Settings, serde_json::Value) {
        let file = folder.join("settings.json");
        let written = serde_json::json!({ "drive": "/a", "appearance": appearance });
        std::fs::write(&file, written.to_string()).expect("written");
        let settings = Settings::open(&file);
        settings.save().expect("save");
        let kept = crate::settings::file::read(&file).expect("settings");
        assert_eq!(kept["drive"], "/a");
        let again = Settings::open(&file);
        assert_eq!(
            (&again.light, &again.dark, again.picture()),
            (&settings.light, &settings.dark, settings.picture()),
            "it reads back as it was"
        );
        (settings, kept["appearance"].clone())
    }

    #[test]
    fn a_file_of_an_earlier_version_keeps_its_look_and_only_what_the_person_changed() {
        let folder = tempfile::tempdir().expect("folder");
        let mut worn = with_skins(folder.path(), &[]);
        assert!(worn.choose_skin("ronin"));
        let (light, dark) = (worn.light.clone(), worn.dark.clone());

        // Nothing changed: the theme's name is all there is to keep.
        let (settings, kept) = moved_over(
            folder.path(),
            serde_json::json!({
                "theme": "system", "skin": "ronin",
                "light": copied(&light, "ronin"), "dark": copied(&dark, "ronin"),
            }),
        );
        assert_eq!((&settings.light, &settings.dark), (&light, &dark));
        assert_eq!(
            kept,
            serde_json::json!({ "theme": "system", "skin": "ronin" })
        );

        // One colour of one mode, and how much of the picture shows.
        let mut mine = dark.clone();
        mine.background = "#0A0B0C".into();
        let (settings, kept) = moved_over(
            folder.path(),
            serde_json::json!({
                "theme": "dark", "skin": "ronin", "picture": 40.0,
                "light": copied(&light, "ronin"), "dark": copied(&mine, CUSTOM),
            }),
        );
        assert!(settings.dark.same(&mine));
        assert_eq!(settings.light, light);
        assert_eq!(settings.picture(), Some(40.0));
        assert_eq!(
            kept,
            serde_json::json!({
                "theme": "dark", "skin": "ronin",
                "changes": {
                    "ronin": { "dark": { "background": "#0A0B0C" }, "picture": 40.0 }
                }
            })
        );
    }

    #[test]
    fn colours_of_an_earlier_version_with_no_theme_beside_them_are_northroom_s_changed() {
        let folder = tempfile::tempdir().expect("folder");
        let shipped = MODES.map(ThemeChoice::shipped);
        let mut mine = shipped[1].clone();
        mine.foreground = "#FAFAFA".into();
        mine.accent_color = "#FAFAFA".into();
        mine.cta_color = "#FF0000".into();
        mine.contrast = 62.0;
        let (settings, kept) = moved_over(
            folder.path(),
            serde_json::json!({
                "theme": "dark",
                "light": copied(&shipped[0], "northroom"), "dark": copied(&mine, CUSTOM),
            }),
        );
        assert!(settings.dark.same(&mine));
        assert_eq!(
            kept,
            serde_json::json!({
                "theme": "dark", "skin": "northroom",
                "changes": {
                    "northroom": {
                        "dark": { "foreground": "#FAFAFA", "cta": "#FF0000", "contrast": 62.0 }
                    }
                }
            }),
            "an accent in the text's colour is no change: it follows the text"
        );
    }

    #[test]
    fn each_mode_s_own_colour_theme_moves_over_as_a_pair() {
        let folder = tempfile::tempdir().expect("folder");
        let look = |id: &str, mode| {
            let mut look = ThemeChoice::shipped(mode);
            assert!(look.apply_preset(id, mode));
            look
        };
        let (light, dark) = (look("github", Mode::Light), look("dracula", Mode::Dark));
        let (settings, kept) = moved_over(
            folder.path(),
            serde_json::json!({
                "theme": "system",
                "light": copied(&light, "github"), "dark": copied(&dark, "dracula"),
            }),
        );
        assert_eq!((&settings.light, &settings.dark), (&light, &dark));
        assert_eq!(
            kept,
            serde_json::json!({
                "theme": "system", "pair": { "light": "github", "dark": "dracula" }
            })
        );
    }

    #[test]
    fn a_theme_no_longer_here_leaves_the_colours_an_earlier_version_copied() {
        let folder = tempfile::tempdir().expect("folder");
        let mut mine = ThemeChoice::shipped(Mode::Dark);
        mine.background = "#201030".into();
        let light = ThemeChoice::shipped(Mode::Light);
        let (settings, kept) = moved_over(
            folder.path(),
            serde_json::json!({
                "theme": "dark", "skin": "Gone.nrskin",
                "light": copied(&light, "Gone.nrskin"), "dark": copied(&mine, "Gone.nrskin"),
            }),
        );
        assert!(settings.dark.same(&mine));
        assert_eq!(
            kept["changes"]["Gone.nrskin"]["dark"]["background"],
            "#201030"
        );
    }

    #[test]
    fn what_a_later_version_wrote_is_left_in_the_file() {
        let folder = tempfile::tempdir().expect("folder");
        let later = serde_json::json!({
            "theme": "sunset", "skin": "nord", "seasons": { "winter": "aurora-bay" },
            "changes": {
                "nord": { "dark": { "idle": "#777777", "glow": 3 }, "weather": "rain" }
            }
        });
        let (settings, kept) = moved_over(folder.path(), later.clone());
        assert_eq!(settings.theme, Choice::System, "a name not known yet");
        assert_eq!(
            settings.dark.preset, "nord",
            "the rest is read all the same"
        );
        assert_eq!(settings.dark.idle, "#777777");
        assert_eq!(kept["seasons"], later["seasons"]);
        assert_eq!(kept["changes"], later["changes"]);
    }

    #[test]
    fn a_preset_brings_its_makers_terminal_colours_and_a_skin_its_own_or_the_theme_s() {
        let mut settings = Settings::default();
        let named = |theme: &ThemeChoice| match theme.appearance().terminal {
            TerminalColors::Named(colours) => Some(colours[1]),
            _ => None,
        };
        assert!(settings.choose_skin("gruvbox"));
        assert_eq!(named(&settings.dark), Some([0xCC, 0x24, 0x1D]));
        assert_eq!(named(&settings.light), Some([0xCC, 0x24, 0x1D]));
        assert!(settings.choose_skin("nord"));
        assert_eq!(named(&settings.dark), Some([0xBF, 0x61, 0x6A]));
        assert_eq!(settings.light.appearance().terminal, TerminalColors::Theme);
        // Northroom keeps xterm's, as before skins.
        assert!(settings.choose_skin("northroom"));
        assert_eq!(settings.dark.appearance().terminal, TerminalColors::Xterm);
        let folder = tempfile::tempdir().expect("folder");
        let sixteen: Vec<String> = (0..16).map(|n| format!("#{n:02X}{n:02X}{n:02X}")).collect();
        let json = serde_json::json!({ "dark": { "terminal": sixteen } }).to_string();
        let mut settings = with_skins(
            folder.path(),
            &[("Own.nrskin", &json), ("Bare.nrskin", "{}")],
        );
        assert!(settings.choose_skin("Own.nrskin"));
        assert_eq!(named(&settings.dark), Some([1, 1, 1]));
        assert_eq!(settings.light.appearance().terminal, TerminalColors::Theme);
        assert!(settings.choose_skin("Bare.nrskin"));
        assert_eq!(settings.dark.appearance().terminal, TerminalColors::Theme);
        // A list that is not sixteen colours is xterm's.
        assert_eq!(
            terminal_colors(&["#FFFFFF".to_owned()]),
            TerminalColors::Xterm
        );
        let mut broken = sixteen.clone();
        broken[3] = "red".to_owned();
        assert_eq!(terminal_colors(&broken), TerminalColors::Xterm);
    }

    #[test]
    fn a_skin_the_app_ships_with_a_picture_is_put_on_as_any_folder_is() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        assert!(settings.choose_skin("matchday"));
        assert_eq!(settings.skin, "matchday");
        assert_eq!(settings.dark.background, "#0A1A16");
        assert_eq!(settings.dark.accent_color, "#8FD6A0");
        assert_eq!(settings.dark.preset, "matchday");
        let chosen = settings.folder_skin().expect("its folder");
        assert!(chosen.picture(Mode::Dark).is_some_and(|path| path.exists()));
        assert_eq!(
            Settings::open(&folder.path().join("settings.json")).skin,
            "",
            "nothing is kept until saved"
        );
    }

    #[test]
    fn the_skin_in_use_is_kept_and_read_back() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[("Ink.nrskin", "{}")]);
        assert!(settings.choose_skin("Ink.nrskin"));
        assert!(settings.act(PICTURE_ACTION, "30"));
        settings.save().expect("save");
        let again = Settings::open(&folder.path().join("settings.json"));
        assert_eq!(again.skin, "Ink.nrskin");
        assert_eq!(again.picture(), Some(30.0));
        let written = serde_json::to_value(Settings::default()).expect("json");
        assert!(
            written.get("skin").is_none(),
            "nothing chosen, nothing written"
        );
    }

    #[test]
    fn a_theme_picked_by_name_takes_the_skin_off_and_stays_picked_as_the_file_is_read() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        let mut settings = with_skins(folder.path(), &[("Ink.nrskin", "{}")]);
        for skin in ["nord", "Ink.nrskin"] {
            assert!(settings.choose_skin(skin));
            assert!(settings.act("appearance.dark.preset", "gruvbox"));
            settings.save().expect("save");
            let again = Settings::open(&file);
            assert_eq!(again.dark.preset, "gruvbox", "{skin}");
            assert_eq!(again.skin, "", "{skin}");
            assert_eq!(settings.backdrop(Mode::Dark), None, "{skin}");
        }
        // Picking the skin's own theme by name leaves it on.
        assert!(settings.choose_skin("nord"));
        assert!(settings.act("appearance.dark.preset", "nord"));
        assert_eq!(settings.skin, "nord");
    }

    #[test]
    fn a_picture_skin_an_agent_writes_into_the_file_takes_its_colours_once_its_picture_is_read() {
        let folder = tempfile::tempdir().expect("folder");
        let mut current = with_skins(
            folder.path(),
            &[("Glow.nrskin", r#"{ "picture": "glow.png" }"#)],
        );
        let file = folder.path().join("settings.json");
        std::fs::write(&file, r#"{ "appearance": { "skin": "Glow.nrskin" } }"#).expect("written");
        assert!(current.adopt(Settings::read(&file).expect("read")));
        assert!(!current.adopt(Settings::read(&file).expect("read")), "once");
        let picture = folder
            .path()
            .join(crate::skin::FOLDER)
            .join("Glow.nrskin")
            .join("glow.png");
        let green: Vec<u8> = (0..64).flat_map(|_| [90, 220, 60, 255]).collect();
        let reading = crate::skin::picture::read(&crate::skin::picture::Pixels {
            width: 8,
            height: 8,
            bgra: &green,
        })
        .expect("a reading");
        crate::skin::keep_reading(&picture, reading.clone());
        assert!(current.picture_read(&picture));
        assert_eq!(current.dark.background, reading.dark.background);
    }

    /// Writes `Ink.nrskin` in `folder`'s skins as its maker has it now.
    fn made(folder: &Path, skin: serde_json::Value) {
        let ink = folder.join(crate::skin::FOLDER).join("Ink.nrskin");
        std::fs::create_dir_all(&ink).expect("skin");
        std::fs::write(ink.join(crate::skin::FILE), skin.to_string()).expect("skin.json");
    }

    #[test]
    fn a_theme_brought_up_to_date_brings_all_but_what_the_person_changed() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        made(
            folder.path(),
            serde_json::json!({ "id": "ink", "version": 1, "dark": {
                "background": "#101820", "foreground": "#F0F0F0", "accent": "#3366FF"
            } }),
        );
        assert!(settings.choose_skin("Ink.nrskin"));
        assert!(settings.act("appearance.dark.accent-color", "#FF8800"));
        settings.save().expect("save");
        made(
            folder.path(),
            serde_json::json!({ "id": "ink", "version": 2, "dark": {
                "background": "#1A1030", "foreground": "#FFF0E0", "accent": "#22AA66"
            } }),
        );
        let mut settings = Settings::open(&folder.path().join("settings.json"));
        assert_eq!(
            (
                settings.dark.background.as_str(),
                settings.dark.foreground.as_str(),
                settings.dark.accent_color.as_str()
            ),
            ("#1A1030", "#FFF0E0", "#FF8800"),
            "the new colours, with the person's own accent"
        );
        assert!(settings.act(RESET_ACTION, "dark.accent-color"));
        assert_eq!(settings.dark.accent_color, "#22AA66", "the new theme's");
        assert_eq!(settings.changed(), 0);
        assert!(settings.changes.is_empty(), "nothing is left in the file");
    }

    #[test]
    fn a_copy_of_a_theme_the_app_ships_has_changes_of_its_own() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        made(
            folder.path(),
            serde_json::json!({ "id": "ronin", "version": 1 }),
        );
        assert!(settings.choose_skin("ronin"));
        assert!(settings.act("appearance.dark.background", "#0A0B0C"));
        assert!(settings.choose_skin("Ink.nrskin"));
        assert_eq!(settings.changed(), 0);
    }

    #[test]
    fn a_theme_put_back_on_has_the_person_s_changes_still() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        assert!(settings.choose_skin("ronin"));
        assert!(settings.act("appearance.dark.background", "#0A0B0C"));
        assert!(settings.act(PICTURE_ACTION, "30"));
        assert!(settings.choose_skin("nord"));
        assert_eq!((settings.changed(), settings.picture()), (0, None));
        assert_ne!(settings.dark.background, "#0A0B0C");
        assert!(settings.choose_skin("ronin"));
        assert_eq!(settings.dark.background, "#0A0B0C");
        assert_eq!((settings.changed(), settings.picture()), (2, Some(30.0)));
    }

    #[test]
    fn reset_takes_back_one_change_or_all_of_this_theme_s() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        assert!(settings.choose_skin("nord"));
        assert!(settings.act("appearance.dark.idle", "#777777"));
        assert!(settings.choose_skin("ronin"));
        let theirs = (settings.light.clone(), settings.dark.clone());
        let resets = |settings: &Settings| -> Vec<String> {
            let mut customizing = settings.clone();
            customizing.showing_dark = true;
            customizing.act(themes::VIEW_ACTION, themes::CUSTOMIZE);
            let page = customizing.page("en");
            let rows = page.sections.iter().flat_map(|section| &section.rows);
            rows.flat_map(|row| &row.controls)
                .filter_map(|control| match control {
                    Control::Button { action, value, .. } if action == RESET_ACTION => {
                        Some(value.clone())
                    }
                    _ => None,
                })
                .collect()
        };
        assert!(resets(&settings).is_empty(), "nothing to take back");
        assert!(settings.act("appearance.dark.background", "#0A0B0C"));
        assert!(settings.act("appearance.dark.contrast", "71"));
        assert!(settings.act("appearance.light.cta", "#FF0000"));
        assert!(settings.act(PICTURE_ACTION, "30"));
        assert_eq!(settings.changed(), 4);
        assert_eq!(
            resets(&settings),
            ["picture", "all", "dark.background", "dark.contrast"],
            "beside what was changed of the mode shown"
        );
        assert!(settings.act(RESET_ACTION, "dark.background"));
        assert_eq!(settings.dark.background, theirs.1.background);
        assert_eq!(settings.dark.contrast, 71.0, "the rest stays");
        assert!(!settings.act(RESET_ACTION, "dark.background"), "once");
        assert!(settings.act(RESET_ACTION, "picture"));
        assert_eq!(settings.picture(), None);
        assert!(settings.act(RESET_ACTION, "all"));
        assert_eq!((settings.light.clone(), settings.dark.clone()), theirs);
        assert_eq!(settings.changed(), 0);
        for nothing in ["all", "", "dark", "dark.mood", "dusk.background"] {
            assert!(!settings.act(RESET_ACTION, nothing), "{nothing:?}");
        }
        assert!(settings.choose_skin("nord"));
        assert_eq!(
            settings.dark.idle, "#777777",
            "another theme's changes stay"
        );
    }

    #[test]
    fn a_colour_an_update_happens_to_bring_stays_the_person_s() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        let made_in = |accent: &str| {
            made(
                folder.path(),
                serde_json::json!({ "id": "ink", "dark": {
                    "foreground": "#F0F0F0", "accent": accent, "cta": "#111111"
                } }),
            );
        };
        made_in("#3366FF");
        assert!(settings.choose_skin("Ink.nrskin"));
        assert!(settings.act("appearance.dark.accent-color", "#22AA66"));
        for accent in ["#22AA66", "#FF8800"] {
            made_in(accent);
            assert!(settings.choose_skin("Ink.nrskin"));
            // Another colour changed meanwhile says nothing of this one.
            assert!(settings.act("appearance.dark.idle", "#777777"));
            assert_eq!(settings.dark.accent_color, "#22AA66");
        }
    }

    #[test]
    fn one_value_of_the_wrong_kind_loses_only_itself() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        let written = serde_json::json!({ "appearance": {
            "theme": "dark", "skin": "nord", "sounds": "loud", "later": 1,
            "changes": {
                "nord": {
                    "dark": { "background": "#101010", "contrast": "60", "terminal": "theme" },
                    "picture": "half"
                },
                "dracula": { "dark": { "background": "#202020" }, "light": 7 }
            }
        } });
        std::fs::write(&file, written.to_string()).expect("written");
        let mut settings = Settings::open(&file);
        assert_eq!(
            (settings.theme, settings.skin.as_str()),
            (Choice::Dark, "nord")
        );
        assert_eq!(settings.dark.background, "#101010");
        assert!(settings.sounds, "what the app gives where nothing reads");
        settings.choose(Choice::Light);
        settings.save().expect("saved");
        let kept = crate::settings::file::read(&file).expect("settings");
        assert_eq!(
            kept["appearance"],
            serde_json::json!({
                "theme": "light", "skin": "nord", "later": 1,
                "changes": {
                    "nord": { "dark": { "background": "#101010" } },
                    "dracula": { "dark": { "background": "#202020" } }
                }
            })
        );
        // A section that is nothing of the kind is as none.
        std::fs::write(&file, r#"{ "appearance": [1] }"#).expect("written");
        assert_eq!(Settings::open(&file).theme, Choice::System);
    }

    #[test]
    fn a_file_of_an_earlier_version_is_read_once() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        let mut mine = ThemeChoice::shipped(Mode::Dark);
        mine.background = "#0A0B0C".into();
        let light = ThemeChoice::shipped(Mode::Light);
        let written = serde_json::json!({ "appearance": {
            "theme": "dark", "light": copied(&light, "northroom"), "dark": copied(&mine, CUSTOM)
        } });
        std::fs::write(&file, written.to_string()).expect("written");
        assert!(Settings::read(&file).expect("read").dark.same(&mine));
        let text = || std::fs::read_to_string(&file).expect("text");
        assert_eq!(text(), written.to_string(), "reading alone writes nothing");
        let settings = Settings::open(&file);
        assert!(settings.dark.same(&mine));
        let kept = crate::settings::file::read(&file).expect("settings");
        assert_eq!(
            kept["appearance"],
            serde_json::json!({
                "theme": "dark", "skin": "northroom",
                "changes": { "northroom": { "dark": { "background": "#0A0B0C" } } }
            })
        );
        let now = text();
        Settings::open(&file);
        assert_eq!(text(), now);
    }

    #[test]
    fn one_value_of_the_wrong_kind_in_an_earlier_version_s_file_loses_only_itself() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        let mut mine = ThemeChoice::shipped(Mode::Dark);
        assert!(mine.apply_preset("dracula", Mode::Dark));
        let light = ThemeChoice::shipped(Mode::Light);
        mine.background = "#123456".into();
        let mut dark = copied(&mine, CUSTOM);
        dark["contrast"] = "60".into();
        dark["terminal"] = "theme".into();
        let written = serde_json::json!({ "appearance": {
            "theme": "dark", "skin": "dracula", "picture": "half",
            "light": copied(&light, "northroom"), "dark": dark
        } });
        std::fs::write(&file, written.to_string()).expect("written");
        let text = || std::fs::read_to_string(&file).expect("text");
        let mut settings = Settings::open(&file);
        assert!(settings.dark.same(&mine), "{:?}", settings.dark);
        assert_eq!(text(), written.to_string(), "it can still be put right");
        settings.choose(Choice::Light);
        settings.save().expect("saved");
        assert!(Settings::open(&file).dark.same(&mine));
        let kept = crate::settings::file::read(&file).expect("settings");
        assert_eq!(
            kept["appearance"],
            serde_json::json!({
                "theme": "light", "skin": "dracula",
                "changes": { "dracula": { "dark": { "background": "#123456" } } }
            })
        );
    }

    #[test]
    fn a_change_set_back_by_hand_to_the_theme_s_own_is_no_change() {
        let mut settings = Settings::default();
        assert!(settings.act("appearance.dark.contrast", "71"));
        assert_eq!(settings.changed(), 1);
        assert!(settings.act("appearance.dark.contrast", "50"));
        assert_eq!(settings.changed(), 0);
        assert!(settings.changes.is_empty());
    }

    #[test]
    fn each_of_a_pair_of_colour_themes_has_its_own_changes() {
        let mut settings = Settings::default();
        assert!(settings.act("appearance.light.preset", "github"));
        assert!(settings.act("appearance.dark.preset", "dracula"));
        assert!(settings.act("appearance.light.idle", "#777777"));
        assert!(settings.act("appearance.dark.idle", "#888888"));
        assert_eq!(settings.changed(), 2);
        assert_eq!(settings.changes["github"].dark, ModeChanges::default());
        assert!(settings.act("appearance.light.preset", "dracula"));
        assert_eq!((settings.skin.as_str(), &settings.pair), ("dracula", &None));
        assert_eq!(settings.changed(), 1, "Dracula's alone");
        assert!(settings.act("appearance.light.preset", "github"));
        assert_eq!(settings.light.idle, "#777777");
        assert!(settings.act(RESET_ACTION, "all"));
        assert!(settings.light.idle.is_empty() && settings.dark.idle.is_empty());
        assert!(settings.changes.is_empty());
    }

    #[test]
    fn a_file_that_names_only_the_theme_keeps_the_shipped_colours() {
        let directory = tempfile::tempdir().expect("directory");
        let file = directory.path().join("settings.json");
        std::fs::write(&file, "{ \"appearance\": { \"theme\": \"light\" } }").expect("written");
        let settings = Settings::read(&file).expect("settings");
        assert_eq!(settings.theme, Choice::Light);
        assert_eq!(settings.dark, ThemeChoice::shipped(Mode::Dark));
    }

    #[test]
    fn a_broken_settings_file_gives_the_shipped_look_and_is_left_alone() {
        let directory = tempfile::tempdir().expect("directory");
        let file = directory.path().join("settings.json");
        std::fs::write(&file, "{ broken").expect("broken");
        assert!(Settings::read(&file).is_err());
        let mut settings = Settings::open(&file);
        assert_eq!(settings.theme, Choice::System);
        settings.theme = Choice::Dark;
        assert!(
            settings.save().is_err(),
            "a broken file is not written over"
        );
        assert_eq!(std::fs::read_to_string(&file).expect("text"), "{ broken");
    }
    #[test]
    fn the_contrast_slider_steps_in_whole_numbers_within_its_track() {
        assert_eq!(slider_at(0.504, 100.0), 50.0);
        assert_eq!(slider_at(0.506, 100.0), 51.0);
        assert_eq!(slider_at(-0.2, 100.0), 0.0);
        assert_eq!(slider_at(1.4, 24.0), 24.0);
    }

    #[test]
    fn a_switch_thumb_follows_the_theme_and_the_switch() {
        use crate::theme::{switch_thumb, Token};
        assert_eq!(switch_thumb(false, true), Token::Background);
        assert_eq!(switch_thumb(false, false), Token::Background);
        assert_eq!(switch_thumb(true, true), Token::PrimaryForeground);
        assert_eq!(switch_thumb(true, false), Token::Foreground);
    }

    #[test]
    fn a_theme_that_follows_the_day_goes_with_the_sun_but_never_under_the_person_s_hands() {
        let directory = tempfile::tempdir().expect("directory");
        let file = directory.path().join("settings.json");
        let mut settings = Settings::open(&file);
        assert!(
            !settings.look_up(Light::by(1.0), Rest::Resting),
            "the system has it"
        );
        assert!(settings.act(THEME_ACTION, "3"));
        assert_eq!(
            settings.mode(true),
            Mode::Dark,
            "the system's, until it is looked at"
        );
        // Its first look needs no pause.
        assert!(settings.look_up(Light::by(0.2), Rest::Typing));
        assert_eq!(settings.mode(true), Mode::Light);
        assert!(
            !settings.look_up(Light::by(0.2), Rest::Resting),
            "nothing moved"
        );
        // The sun sets while the person types: the picture goes with it and the theme waits.
        assert!(settings.look_up(Light::by(0.6), Rest::Typing));
        assert_eq!(
            (settings.mode(true), settings.sky()),
            (Mode::Light, Some(Light::by(0.6)))
        );
        assert!(settings.look_up(Light::by(0.6), Rest::Resting));
        assert_eq!(settings.mode(false), Mode::Dark);

        settings.save().expect("save");
        let kept = crate::settings::file::read(&file).expect("settings");
        assert_eq!(
            kept["appearance"],
            serde_json::json!({ "theme": "system", "followDay": true })
        );
        let mut again = Settings::default();
        assert!(again.adopt(Settings::open(&file)));
        assert!(again.follows_the_day() && !again.adopt(Settings::open(&file)));
        let Some(Control::Theme { selected, .. }) = settings.page("en").action else {
            panic!("the theme's control")
        };
        assert_eq!(selected, 3);

        // Any other choice takes it from the sun.
        assert!(settings.act(THEME_ACTION, "2"));
        assert_eq!((settings.follow_day, settings.sky()), (false, None));
        assert_eq!(settings.mode(false), Mode::Light);
        // One a person wrote beside a fixed theme changes nothing.
        settings.theme = Choice::Dark;
        settings.follow_day = true;
        assert!(!settings.look_up(Light::by(0.0), Rest::Resting));
        assert_eq!(settings.mode(false), Mode::Dark);
    }

    #[test]
    fn text_is_measured_over_the_two_pictures_as_they_pass() {
        if !skin::is_scene(Path::new("day.png")) {
            // Without scenes the picture changes at once.
            return;
        }
        let directory = tempfile::tempdir().expect("directory");
        let file = directory.path().join("settings.json");
        let skin = directory.path().join("skins").join("Passing.nrskin");
        std::fs::create_dir_all(&skin).expect("folder");
        std::fs::write(
            skin.join("skin.json"),
            r#"{ "light": { "picture": "day.png" }, "dark": { "picture": "night.png" } }"#,
        )
        .expect("skin");
        for (name, tone) in [("day.png", 240u8), ("night.png", 10)] {
            std::fs::write(skin.join(name), name).expect("picture");
            let bgra = vec![tone; 100 * 60 * 4];
            let pixels = skin::picture::Pixels {
                width: 100,
                height: 60,
                bgra: &bgra,
            };
            let reading = skin::picture::read(&pixels).expect("a reading");
            skin::keep_reading(&skin.join(name), reading);
        }
        let mut settings = Settings::open(&file);
        assert!(settings.choose_skin("Passing.nrskin"));
        assert!(settings.act(THEME_ACTION, "3"));
        let mut at = |night: f32, mode: Mode| {
            settings.look_up(Light::by(night), Rest::Resting);
            settings.backdrop(mode).expect("a backdrop").worst
        };
        assert_eq!(at(0.0, Mode::Light), [240; 3]);
        assert_eq!(at(1.0, Mode::Dark), [10; 3]);
        // The night's picture under a light theme that waits for the person.
        assert_eq!(at(1.0, Mode::Light), [10; 3]);
        assert_eq!(at(0.5, Mode::Dark)[1], 120);
    }

    #[test]
    fn a_checks_look_shows_as_chosen_until_a_choice_is_made() {
        let mut settings = Settings::default();
        assert_eq!(settings.shown_choice(), Choice::System);
        settings.check_choice(Some(false));
        assert_eq!(
            (settings.shown_choice(), settings.theme),
            (Choice::Light, Choice::System)
        );
        settings.check_choice(Some(true));
        assert_eq!(settings.shown_choice(), Choice::Dark);
        settings.choose(Choice::Light);
        assert_eq!(
            (settings.shown_choice(), settings.theme),
            (Choice::Light, Choice::Light)
        );
        settings.choose(Choice::System);
        assert_eq!(
            settings.shown_choice(),
            Choice::System,
            "the check's look is gone once a choice is made"
        );
        settings.check_choice(None);
        assert_eq!(settings.shown_choice(), Choice::System);
    }

    #[test]
    fn a_typed_channel_is_read_as_parse_int_reads_it() {
        assert_eq!(with_channel("111113", 0, "200").as_deref(), Some("C81113"));
        assert_eq!(with_channel("111113", 1, " 7px").as_deref(), Some("110713"));
        assert_eq!(with_channel("#111113", 2, "999").as_deref(), Some("1111FF"));
        assert_eq!(with_channel("111113", 2, "-4").as_deref(), Some("111100"));
        assert_eq!(with_channel("111113", 0, "+12").as_deref(), Some("0C1113"));
        assert_eq!(
            with_channel("111113", 0, "99999999999999999999999").as_deref(),
            Some("FF1113")
        );
        assert_eq!(with_channel("111113", 0, ""), None);
        assert_eq!(with_channel("111113", 0, "x12"), None);
        assert_eq!(with_channel("111113", 3, "12"), None);
        assert_eq!(with_channel("11111", 0, "12"), None);
    }

    #[test]
    fn the_picker_reads_hex_and_writes_it_back() {
        use picker::{hex, hsv, rgb};
        assert_eq!(rgb("#4382F2"), [0x43, 0x82, 0xF2]);
        assert_eq!(rgb("43"), [0x43, 0, 0], "a missing channel is 0");
        assert_eq!(rgb("zz8200"), [0, 0x82, 0]);
        let (hue, saturation, brightness) = hsv("4382F2");
        assert!(
            (hue - 218.4).abs() < 0.1
                && (saturation - 0.7231).abs() < 1e-3
                && (brightness - 0.949).abs() < 1e-3
        );
        assert_eq!(hsv("808080"), (0.0, 0.0, 128.0 / 255.0));
        assert_eq!(hsv("FF0000"), (0.0, 1.0, 1.0));
        assert_eq!(hsv("FF00FF").0, 300.0);
        for color in [
            "4382F2", "E34A49", "000000", "FFFFFF", "30A054", "D64B97", "123456",
        ] {
            let (hue, saturation, brightness) = hsv(color);
            assert_eq!(
                hex(hue, saturation, brightness),
                color,
                "round trip of {color}"
            );
        }
        assert_eq!(hex(360.0, 1.0, 1.0), "000000", "past the bar is no colour");
        assert_eq!(hex(359.999, 1.0, 1.0), "FF0000");
    }

    #[test]
    fn the_picker_keeps_a_hue_for_a_grey_and_drags_within_its_square_and_bar() {
        let mut picker = picker::Picker::open("#e34a49");
        assert_eq!(picker.hex(), "E34A49");
        picker.drag_square(0.0, 1.0);
        assert_eq!(picker.hex(), "000000");
        assert!(
            (picker.hue() - 0.3896).abs() < 1e-3,
            "black keeps the hue it had: {}",
            picker.hue()
        );
        picker.drag_square(2.0, -1.0);
        assert_eq!(picker.hex(), "FF0200", "outside the square is its edge");
        picker.drag_hue(1.5);
        assert_eq!(picker.hex(), "FF0000");
        assert_eq!(
            picker.hue(),
            0.0,
            "a colour with a hue of its own gives the bar its hue"
        );
        picker.drag_hue(0.5);
        assert_eq!(picker.hex(), "00FFFF");
        picker.set("808080");
        assert_eq!((picker.hex(), picker.hue()), ("808080", 180.0));
    }

    #[test]
    fn the_pickers_fields_take_what_is_typed() {
        let mut picker = picker::Picker::open("111113");
        assert!(!picker.commit_hex("12ab"));
        assert_eq!(picker.hex(), "111113");
        assert!(picker.commit_hex("#12-ab-cd-ef"));
        assert_eq!(picker.hex(), "12ABCD");
        assert!(picker.type_channel(0, "255"));
        assert_eq!(picker.hex(), "FFABCD");
        assert!(!picker.type_channel(1, "x"));
        picker.sampled(1.0, 0.5, 0.0);
        assert_eq!(picker.hex(), "FF8000");
        assert_eq!(picker::typed_hex("abcdef12"), "ABCDEF");
        assert_eq!(picker::PRESETS.len(), 56);
    }
}
