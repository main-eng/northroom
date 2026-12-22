//! Appearance settings: whether the light or dark theme applies, and each theme's colours and
//! contrast, edited independently. Saved in the settings file and fed to the theme kernel.

use crate::settings::page::{Control, Page, Row, Section, SkinPicture, SkinTile};
use crate::skin::{self, picture::Palette, Skin};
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
    System,
}

/// Id stored for a preset or accent that was hand-edited away from every named one.
pub const CUSTOM: &str = "custom";
/// Id of the accent that uses the theme's text colour.
pub const NEUTRAL: &str = "neutral";
/// Id of the state colours the theme gives (`theme::Status`); the other choice is `CUSTOM`.
pub const STATUS_THEME: &str = "theme";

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

mod presets;
pub use presets::PRESETS;
pub mod rotation;
pub use rotation::Rotate;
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

/// One mode's theme settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeChoice {
    pub preset: String,
    pub accent_preset: String,
    pub accent_color: String,
    pub cta_color: String,
    pub background: String,
    pub foreground: String,
    pub contrast: f64,
    /// A session's four state colours, each `#RRGGBB` or empty for the theme's own
    /// (`theme::Status`). Empty ones are left out of the file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub needs_you: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub finished: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub working: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub idle: String,
    /// The terminal's sixteen named colours: none for xterm's, `["theme"]` to derive them from
    /// the theme's own, or sixteen `#RRGGBB` in the ANSI order (`terminal_colors`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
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
        theme.apply_preset("northroom", mode);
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

    /// Marks the theme custom after a manual edit.
    fn mark_custom(&mut self) {
        self.preset = CUSTOM.to_owned();
    }

    /// Picks a named accent and marks the theme custom.
    pub fn set_accent(&mut self, accent: &str) -> bool {
        let Some(color) = accent_color(accent, &self.foreground) else {
            return false;
        };
        self.accent_color = color;
        self.accent_preset = accent.to_owned();
        self.mark_custom();
        true
    }

    pub fn set_accent_color(&mut self, color: &str) {
        self.accent_preset = accent_for_color(color, &self.foreground).to_owned();
        self.accent_color = color.to_owned();
        self.mark_custom();
    }

    pub fn set_cta_color(&mut self, color: &str) {
        self.cta_color = color.to_owned();
        self.mark_custom();
    }

    pub fn set_background(&mut self, color: &str) {
        self.background = color.to_owned();
        self.mark_custom();
    }

    /// A monochrome accent or call to action follows the text colour.
    pub fn set_foreground(&mut self, color: &str) {
        if accent_for_color(&self.accent_color, &self.foreground) == NEUTRAL {
            self.accent_color = color.to_owned();
        }
        if self.cta_color.eq_ignore_ascii_case(&self.foreground) {
            self.cta_color = color.to_owned();
        }
        self.foreground = color.to_owned();
        self.mark_custom();
    }

    pub fn set_contrast(&mut self, contrast: f64) {
        self.contrast = contrast.clamp(0.0, 100.0).round();
        self.mark_custom();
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

    /// Whether any state colour is the person's own rather than the theme's.
    pub fn status_is_custom(&self) -> bool {
        self.status() != Status::default()
    }

    /// `custom` writes down the state colours the theme gives now, so choosing it changes
    /// nothing until a colour is picked; `theme` hands them back to the theme.
    fn choose_status(&mut self, choice: &str, mode: Mode) -> bool {
        let status = match choice {
            STATUS_THEME => Status::default(),
            CUSTOM => self.derived_status(mode),
            _ => return false,
        };
        self.set_status(&status);
        self.mark_custom();
        true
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

/// A person's border preference survives a switch to another skin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(C)]
pub enum Border {
    Wave,
    Flow,
    Off,
    /// The theme's own. Also what a name this version does not know reads as, one a later
    /// version wrote, so the rest of the appearance is still read.
    #[default]
    #[serde(other)]
    Theme,
}

const BORDERS: [(Border, &str, Key); 4] = [
    (Border::Theme, "theme", key::APPEARANCE_BORDER_THEME),
    (Border::Wave, "wave", key::APPEARANCE_BORDER_WAVE),
    (Border::Flow, "flow", key::APPEARANCE_BORDER_FLOW),
    (Border::Off, "off", key::APPEARANCE_SOUNDS_OFF),
];

/// The settings file's `appearance` section. Missing fields take their defaults, so a person
/// or agent only writes what they change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Choice,
    pub light: ThemeChoice,
    pub dark: ThemeChoice,
    /// The skin in use (`skin::Skin::id`); empty before one is chosen.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skin: String,
    /// How much of the skin's picture shows, 0 to 100, once the person has moved it; until
    /// then the skin's own (`Skin::strength`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<f64>,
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
    #[serde(skip_serializing_if = "Border::is_theme")]
    pub border: Border,
    #[serde(rename = "edgeLight", skip_serializing_if = "is_off")]
    pub edge_light: bool,
    /// Whether a skin's picture moves: its scene, or its GIF. Named for the GIFs that came first.
    #[serde(rename = "playGif", skip_serializing_if = "is_on")]
    pub motion: bool,
    /// The skin was chosen before its picture was read, so its colours follow the reading.
    #[serde(skip)]
    awaiting_picture: bool,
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Choice::System,
            light: ThemeChoice::shipped(Mode::Light),
            dark: ThemeChoice::shipped(Mode::Dark),
            skin: String::new(),
            picture: None,
            rotate: Rotate::Off,
            rotated: None,
            sounds: true,
            border: Border::Theme,
            edge_light: false,
            motion: true,
            awaiting_picture: false,
            showing_dark: false,
            path: None,
            check_choice: None,
            used: Vec::new(),
            customizing: false,
            tried_from: None,
        }
    }
}

impl Settings {
    /// Loads the appearance section of `file` (`settings::file::APPEARANCE`), falling back to
    /// defaults if it is missing or invalid.
    pub fn open(file: &Path) -> Self {
        Self::read(file).unwrap_or_else(|_| Self {
            path: Some(file.to_path_buf()),
            ..Self::default()
        })
    }

    /// Like `open`, but fails if `file` is not a valid settings file at all (say, a bad hand
    /// edit), so the caller can keep its current choices.
    pub fn read(file: &Path) -> Result<Self, String> {
        let kept = crate::settings::file::read(file)?
            .remove(crate::settings::file::APPEARANCE)
            .and_then(|kept| serde_json::from_value::<Self>(kept).ok());
        let mut settings = Self {
            path: Some(file.to_path_buf()),
            ..kept.unwrap_or_default()
        };
        settings.settle_skin();
        Ok(settings)
    }

    /// Puts on a skin the file names but that is not yet on, as when the person or their agent
    /// writes its id into the file: each theme takes its colours unless the person made that
    /// theme's colours their own. A skin with a picture takes the picture's colours again once
    /// it is read.
    fn settle_skin(&mut self) {
        if self.skin.is_empty() {
            return;
        }
        let id = self.skin.clone();
        let unsettled = |theme: &ThemeChoice| theme.preset != id && theme.preset != CUSTOM;
        if skin::is_shipped(&id) {
            for mode in [Mode::Light, Mode::Dark] {
                if unsettled(self.theme_of(mode)) {
                    self.theme_mut(mode).apply_preset(&id, mode);
                }
            }
            return;
        }
        let Some(chosen) = self.folder_skin() else {
            return;
        };
        self.apply_skin(&chosen, unsettled);
        self.awaiting_picture = chosen.has_picture();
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
        self.check_choice = None;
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
        skin::read(&folder.join(id))
    }

    /// Puts the skin `id` on: its colours for both themes, its picture behind the window.
    /// Whether it is one.
    pub fn choose_skin(&mut self, id: &str) -> bool {
        if skin::is_shipped(id) {
            self.light.apply_preset(id, Mode::Light);
            self.dark.apply_preset(id, Mode::Dark);
        } else {
            let Some(chosen) = self.folder_skin_of(id) else {
                return false;
            };
            self.awaiting_picture = self.apply_skin(&chosen, |_| true);
        }
        self.skin = id.to_owned();
        self.picture = None;
        true
    }

    /// Gives `chosen`'s colours to each theme `takes` says. Whether its picture is still to be
    /// read, so its colours may change once it is.
    fn apply_skin(&mut self, chosen: &Skin, takes: impl Fn(&ThemeChoice) -> bool) -> bool {
        let mut awaiting = false;
        for mode in [Mode::Light, Mode::Dark] {
            let picture = chosen.picture(mode);
            let reading = picture.as_deref().and_then(skin::reading);
            awaiting |= picture.is_some() && reading.is_none();
            if takes(self.theme_of(mode)) {
                let palette = reading.as_ref().map(|reading| reading.palette(mode));
                self.theme_mut(mode).apply_skin(chosen, mode, palette);
            }
        }
        awaiting
    }

    /// The picture at `path` has been read: the skin waiting for it takes its colours. Whether
    /// the choices changed.
    pub fn picture_read(&mut self, path: &std::path::Path) -> bool {
        let Some(chosen) = self.folder_skin().filter(|_| self.awaiting_picture) else {
            return false;
        };
        let named = [Mode::Light, Mode::Dark]
            .into_iter()
            .any(|mode| chosen.picture(mode).as_deref() == Some(path));
        if !named {
            return false;
        }
        // A theme whose colours the person made their own keeps them.
        self.awaiting_picture = self.apply_skin(&chosen, |theme| theme.preset == chosen.id);
        true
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
        let picture = chosen.picture(mode)?;
        let reading = skin::reading(&picture)?;
        let glass = skin::is_scene(&picture);
        Some(Backdrop {
            worst: if glass {
                reading.frosted(mode)
            } else {
                reading.worst(mode)
            },
            strength: self.picture.unwrap_or_else(|| chosen.strength()),
            glass,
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
/// The style of the person's own skin (`skin::Described::style`): a shipped skin's id, or empty
/// for none.
pub const STYLE_ACTION: &str = "appearance.style";
/// Whether a skin's sounds play: `SWITCH_ON` or `SWITCH_OFF`.
pub const SOUNDS_ACTION: &str = "appearance.sounds";
const BORDER_ACTION: &str = "appearance.border";
const LIGHT_ACTION: &str = "appearance.edgeLight";
const MOTION_ACTION: &str = "appearance.playGif";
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

impl Border {
    fn is_theme(&self) -> bool {
        *self == Self::Theme
    }

    fn control(self, language: &str) -> Control {
        let mut selected = "theme";
        let choices = BORDERS
            .into_iter()
            .map(|(kind, id, name)| {
                if kind == self {
                    selected = id;
                }
                crate::settings::page::Choice {
                    id: id.to_owned(),
                    name: strings::text(language, name).to_owned(),
                    swatch: None,
                }
            })
            .collect();
        Control::select(BORDER_ACTION, true, choices, selected, PRESET_SELECT_WIDTH)
    }
}
/// The preset and accent dropdowns are narrower than the page default (`SELECT_WIDTH`).
const PRESET_SELECT_WIDTH: f64 = 160.0;
const ACCENT_SELECT_WIDTH: f64 = 144.0;
/// Options of the theme control, in order.
const CHOICES: [(Choice, Key); 3] = [
    (Choice::Light, key::ACCOUNT_THEME_LIGHT),
    (Choice::Dark, key::ACCOUNT_THEME_DARK),
    (Choice::System, key::ACCOUNT_THEME_SYSTEM),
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
fn well_formed(value: &str) -> bool {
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
            theme.rows.push(
                Row::new(say(key::APPEARANCE_PICTURE)).with(Control::Slider {
                    action: PICTURE_ACTION.to_owned(),
                    value: self.picture.unwrap_or_else(|| chosen.strength()),
                }),
            );
        }
        if let Some(chosen) = selected.filter(|chosen| !skin::shipped::is_shipped(&chosen.id)) {
            theme.rows.push(
                Row::new(say(key::APPEARANCE_STYLE)).with(Self::style_control(chosen, language)),
            );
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
        let words = match skin::fonts::standing(selected) {
            skin::fonts::Standing::InUse => None,
            skin::fonts::Standing::NextStart => Some(key::APPEARANCE_FONTS_NEXT_START),
            skin::fonts::Standing::Refused => Some(key::APPEARANCE_FONTS_REFUSED),
        };
        if let Some(words) = words {
            theme
                .rows
                .push(Row::new(say(key::APPEARANCE_FONTS)).with(Control::words(say(words))));
        }
        theme
    }

    /// One mode's section: its preset's dropdown at the heading, then the accent (a named
    /// one, with the colour each stands for, beside the colour itself), the call to action,
    /// the background, the text and the contrast. A theme that is none of the named presets
    /// or accents shows the custom choice, listed last.
    fn mode_section(
        &self,
        selected: Option<&Skin>,
        mode: Mode,
        label: &str,
        language: &str,
    ) -> Section {
        let say = |key: Key| strings::text(language, key);
        let theme = self.theme_of(mode);
        let action = |field: &str| {
            format!(
                "appearance.{}.{field}",
                if mode == Mode::Light { "light" } else { "dark" }
            )
        };
        let color = |field: &str, hex: &str| Control::Color {
            action: action(field),
            hex: hex.to_owned(),
        };
        let custom = |key: Key| crate::settings::page::Choice {
            id: CUSTOM.to_owned(),
            name: say(key).to_owned(),
            swatch: None,
        };

        let mut presets: Vec<_> = PRESETS
            .iter()
            .map(|preset| crate::settings::page::Choice {
                id: preset.id.to_owned(),
                name: say(preset.name).to_owned(),
                swatch: None,
            })
            .collect();
        // A mode using a skin's palette names that skin in the preset menu.
        if let Some(own) = selected.filter(|own| own.id == theme.preset) {
            presets.push(crate::settings::page::Choice {
                id: own.id.clone(),
                name: own.name.clone(),
                swatch: None,
            });
        }
        let named_preset = presets.iter().any(|choice| choice.id == theme.preset);
        if !named_preset {
            presets.push(custom(key::APPEARANCE_PRESET_CUSTOM));
        }
        let mut accents: Vec<_> = ACCENTS
            .iter()
            .map(|(id, name, fixed)| crate::settings::page::Choice {
                id: (*id).to_owned(),
                name: say(*name).to_owned(),
                swatch: Some(fixed.unwrap_or(&theme.foreground).to_owned()),
            })
            .collect();
        let named_accent = ACCENTS.iter().any(|(id, ..)| *id == theme.accent_preset);
        if !named_accent {
            accents.push(custom(key::APPEARANCE_ACCENT_CUSTOM));
        }
        let mut section = Section::new(label);
        section.action = Some(Control::select(
            &action("preset"),
            true,
            presets,
            if named_preset { &theme.preset } else { CUSTOM },
            PRESET_SELECT_WIDTH,
        ));
        section.rows = vec![
            Row::new(say(key::APPEARANCE_ACCENT))
                .with(Control::select(
                    &action("accent"),
                    true,
                    accents,
                    if named_accent {
                        &theme.accent_preset
                    } else {
                        CUSTOM
                    },
                    ACCENT_SELECT_WIDTH,
                ))
                .with(color("accent-color", &theme.accent_color)),
            Row::new(say(key::APPEARANCE_CTA)).with(color("cta", &theme.cta_color)),
            Row::new(say(key::APPEARANCE_BACKGROUND)).with(color("background", &theme.background)),
            Row::new(say(key::APPEARANCE_FOREGROUND)).with(color("foreground", &theme.foreground)),
            Row::new(say(key::APPEARANCE_CONTRAST)).with(Control::Slider {
                action: action("contrast"),
                value: theme.contrast,
            }),
        ];
        section
            .rows
            .extend(status_rows(theme, mode, &action, language));
        section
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
            LIGHT_ACTION => Self::toggle(&mut self.edge_light, value),
            MOTION_ACTION => Self::toggle(&mut self.motion, value),
            BORDER_ACTION => self.set_border(value),
            STYLE_ACTION => self.style_own_skin(value),
            _ => self.set_theme_field(action, value),
        }
    }

    /// Sets how much of the skin's picture shows, from the slider's 0 to 100.
    fn show_picture(&mut self, value: &str) -> bool {
        match value.parse::<f64>() {
            Ok(strength) if strength.is_finite() => {
                self.picture = Some(strength.clamp(0.0, 100.0).round());
                true
            }
            _ => false,
        }
    }

    /// Gives the person's own skin in use the style of the shipped skin `value`, or none for an
    /// empty one, in its `skin.json`. Whether it did.
    fn style_own_skin(&mut self, value: &str) -> bool {
        let style = (!value.is_empty()).then_some(value);
        if style.is_some_and(|style| !skin::shipped::is_shipped(style)) {
            return false;
        }
        let Some(folder) = self.own_skin().and_then(|chosen| chosen.folder) else {
            return false;
        };
        match skin::set_style(&folder, style) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("the skin's style was not kept: {error}");
                false
            }
        }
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
        section
            .rows
            .push(Row::new(say(key::APPEARANCE_BORDER)).with(self.border.control(language)));
        if self.border != Border::Off {
            section.rows.push(
                Row::new(say(key::APPEARANCE_BORDER_LIGHT)).with(Self::switch(
                    language,
                    LIGHT_ACTION,
                    self.edge_light,
                )),
            );
        }
    }

    fn set_border(&mut self, value: &str) -> bool {
        let Some((kind, _, _)) = BORDERS.into_iter().find(|(_, id, _)| *id == value) else {
            return false;
        };
        std::mem::replace(&mut self.border, kind) != kind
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
        let Some((choice, _)) = value
            .parse::<usize>()
            .ok()
            .and_then(|index| CHOICES.get(index))
        else {
            return false;
        };
        self.choose(*choice);
        true
    }

    /// A mode's own control, `appearance.<mode>.<field>`, sets that field of the mode's theme.
    fn set_theme_field(&mut self, action: &str, value: &str) -> bool {
        let Some((mode, field)) = action
            .strip_prefix("appearance.")
            .and_then(|rest| rest.split_once('.'))
        else {
            return false;
        };
        let mode = match mode {
            "light" => Mode::Light,
            "dark" => Mode::Dark,
            _ => return false,
        };
        let changed = self.theme_mut(mode).set_field(field, value, mode);
        if changed && field == "preset" && value != self.skin {
            // A theme picked by name is the person's choice over the skin's: the skin comes off,
            // or it would be put on again as the file is next read (`settle_skin`).
            self.skin.clear();
            self.picture = None;
            self.awaiting_picture = false;
        }
        changed
    }

    /// Takes the appearance of `read`, the settings file as it is now on disk, where it differs
    /// from this one. Whether it did.
    pub fn adopt(&mut self, read: Self) -> bool {
        let differs = self.theme != read.theme
            || self.light != read.light
            || self.dark != read.dark
            || self.skin != read.skin
            || self.picture != read.picture
            || self.sounds != read.sounds
            || self.rotate != read.rotate
            || self.border != read.border
            || self.edge_light != read.edge_light
            || self.motion != read.motion;
        if differs {
            self.tried_from = None;
            self.theme = read.theme;
            self.light = read.light;
            self.dark = read.dark;
            self.skin = read.skin;
            self.picture = read.picture;
            self.sounds = read.sounds;
            self.border = read.border;
            self.edge_light = read.edge_light;
            self.motion = read.motion;
            self.rotate_as(read.rotate);
            // A skin put on as the file was read may still wait for its picture's colours.
            self.awaiting_picture = read.awaiting_picture;
        }
        differs
    }
}

/// The collection `each` is a tile of: an illustrated theme's own, Colors for a preset and
/// Yours for a folder of the person's.
fn collection_of(each: &Skin) -> Key {
    skin::shipped::collection(&each.id).unwrap_or(if each.folder.is_none() {
        key::APPEARANCE_COLLECTION_COLORS
    } else {
        key::APPEARANCE_COLLECTION_YOURS
    })
}

/// `each` as its tile shows it in `mode`: the colours its theme derives, over its picture.
fn tile(each: &Skin, mode: Mode, language: &str) -> SkinTile {
    if let Some(group) = skin::shipped::collection(&each.id) {
        // Both modes of a bundled skin name their own colours. Only the backdrop and
        // outline show while the picture loads. No terminal miniature is needed.
        let colors = each.colors(mode);
        return SkinTile {
            collection: strings::text(language, group),
            id: each.id.clone(),
            name: each.name.clone(),
            keywords: each.described.keywords.clone(),
            background: colors.background.clone(),
            foreground: colors.foreground.clone(),
            accent: colors.accent.clone(),
            needs_you: colors.needs_you.clone(),
            terminal: Default::default(),
            picture: Some(SkinPicture::Bundled(mode)),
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
        collection: strings::text(language, collection_of(each)),
        id: each.id.clone(),
        name: each.name.clone(),
        keywords: each.described.keywords.clone(),
        background: hex(|t| t.background, &theme.background),
        foreground: hex(|t| t.foreground, &theme.foreground),
        accent: hex(|t| t.primary, &theme.accent_color),
        needs_you: hex(|t| t.statuses.needs_you, &theme.foreground),
        terminal: [2, 3, 4, 5].map(|index| {
            let ink = crate::terminal::cells::Colour::Indexed(index);
            terminal
                .and_then(|palette| palette.text_on_ground(ink, false))
                .map(|c| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b))
                .unwrap_or_else(|| theme.foreground.clone())
        }),
        picture: picture.map(|path| SkinPicture::File(path.to_string_lossy().into_owned())),
    }
}

/// The state colours' rows: whether they are the theme's or the person's own, and when their
/// own, a row for each state with its colour. A state left to the theme while others are the
/// person's shows the colour the theme gives it.
fn status_rows(
    theme: &ThemeChoice,
    mode: Mode,
    action: &dyn Fn(&str) -> String,
    language: &str,
) -> Vec<Row> {
    let say = |key: Key| strings::text(language, key);
    let custom = theme.status_is_custom();
    let choice = |id: &str, key: Key| crate::settings::page::Choice {
        id: id.to_owned(),
        name: say(key).to_owned(),
        swatch: None,
    };
    let mut rows = vec![Row::new(say(key::APPEARANCE_STATUS)).with(Control::select(
        &action("status"),
        true,
        vec![
            choice(STATUS_THEME, key::APPEARANCE_STATUS_THEME),
            choice(CUSTOM, key::APPEARANCE_STATUS_CUSTOM),
        ],
        if custom { CUSTOM } else { STATUS_THEME },
        PRESET_SELECT_WIDTH,
    ))];
    if custom {
        let given = theme.derived_status(mode);
        let states = [
            (
                key::TERMINAL_ACTIVITY_NEEDS_YOU,
                "needs-you",
                &theme.needs_you,
            ),
            (key::TERMINAL_ACTIVITY_FINISHED, "finished", &theme.finished),
            (key::TERMINAL_ACTIVITY_WORKING, "working", &theme.working),
            (key::TERMINAL_ACTIVITY_IDLE, "idle", &theme.idle),
        ];
        let theirs = [
            &given.needs_you,
            &given.finished,
            &given.working,
            &given.idle,
        ];
        let shown = states.into_iter().zip(theirs);
        rows.extend(shown.map(|((name, field, own), theirs)| {
            Row::new(say(name)).with(Control::Color {
                action: action(field),
                hex: if own.is_empty() { theirs } else { own }.clone(),
            })
        }));
    }
    rows
}

impl ThemeChoice {
    /// Sets the theme's `field` (a preset, an accent, a colour, the contrast, whose state colours
    /// apply or one of them) to `value`, for `mode`. Whether it changed: a malformed colour or an
    /// unknown id changes nothing.
    fn set_field(&mut self, field: &str, value: &str, mode: Mode) -> bool {
        let colour = well_formed(value);
        match field {
            "preset" => self.apply_preset(value, mode),
            "accent" => self.set_accent(value),
            "status" => self.choose_status(value, mode),
            "needs-you" | "finished" | "working" | "idle" if colour => {
                self.set_state_color(field, value);
                true
            }
            "accent-color" if colour => {
                self.set_accent_color(value);
                true
            }
            "cta" if colour => {
                self.set_cta_color(value);
                true
            }
            "background" if colour => {
                self.set_background(value);
                true
            }
            "foreground" if colour => {
                self.set_foreground(value);
                true
            }
            "contrast" => match value.parse::<f64>() {
                Ok(contrast) if contrast.is_finite() => {
                    self.set_contrast(contrast);
                    true
                }
                _ => false,
            },
            _ => false,
        }
    }
}

impl ThemeChoice {
    /// Sets one state's colour (`needs-you`, `finished`, `working` or `idle`).
    fn set_state_color(&mut self, field: &str, color: &str) {
        let slot = match field {
            "needs-you" => &mut self.needs_you,
            "finished" => &mut self.finished,
            "working" => &mut self.working,
            _ => &mut self.idle,
        };
        *slot = color.to_owned();
        self.mark_custom();
    }
}

/// Contrast at `share` (0 to 1) along the slider: 0 to 100 in whole steps.
pub fn contrast_at(share: f64) -> f64 {
    (share.clamp(0.0, 1.0) * 100.0).round()
}

/// The slider's label: the contrast truncated to a whole number.
pub fn contrast_words(value: f64) -> String {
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
                labels: vec!["Light".into(), "Dark".into(), "System".into()],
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
                value: 50.0
            }]
        );

        // A custom colour makes both the preset and the accent custom.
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
            (PRESETS.len() + 1, "custom", "Custom")
        );
        let Control::Select {
            choices, selected, ..
        } = &dark.rows[0].controls[0]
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
        assert!(!settings.act(THEME_ACTION, "3"), "no fourth choice");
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
        assert!(!settings.act("appearance.reset", ""), "there is no reset");
    }

    #[test]
    fn the_slider_writes_its_contrast_as_a_whole_number() {
        assert_eq!(
            (
                contrast_words(50.0),
                contrast_words(0.0),
                contrast_words(99.6)
            ),
            ("50".into(), "0".into(), "99".into())
        );
        assert_eq!(contrast_words(contrast_at(0.624)), "62");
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
    fn an_edit_by_hand_ends_the_preset_and_monochrome_follows_the_text() {
        let mut theme = ThemeChoice::shipped(Mode::Light);
        theme.set_foreground("#202020");
        assert_eq!(theme.preset, "custom");
        assert_eq!(
            (theme.accent_color.as_str(), theme.cta_color.as_str()),
            ("#202020", "#202020")
        );
        theme.set_accent_color("#e34a49");
        assert_eq!(
            theme.accent_preset, "red",
            "a typed hex shows as its name in any case"
        );
        theme.set_foreground("#101010");
        assert_eq!(theme.accent_color, "#e34a49", "a coloured accent stays");
        theme.set_accent_color("#123456");
        assert_eq!(theme.accent_preset, "custom");
        assert!(theme.set_accent("neutral"));
        assert_eq!(theme.accent_color, "#101010");
        theme.set_contrast(140.0);
        assert_eq!(theme.contrast, 100.0);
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
        settings.dark.apply_preset("nord", Mode::Dark);
        settings.save().expect("save");

        let again = Settings::open(&file);
        assert_eq!(again.theme, Choice::Light);
        assert_eq!(again.dark.preset, "nord");
        assert_eq!(again.mode(true), Mode::Light);
        let kept = crate::settings::file::read(&file).expect("settings");
        assert_eq!(kept["drive"], "/a", "the other keys are left as they were");
        assert_eq!(kept["appearance"]["theme"], "light");
    }

    #[test]
    fn state_colours_are_the_theme_s_until_the_person_makes_them_their_own() {
        let mut settings = Settings::default();
        let dark_rows = |settings: &Settings| customized(settings, Mode::Dark).1.rows.len();
        let before = dark_rows(&settings);
        let derived = settings.dark.derived_status(Mode::Dark);
        assert!(settings.act("appearance.dark.status", CUSTOM));
        // Written down as the theme gives them, so nothing looks different until one is picked.
        assert_eq!(settings.dark.status(), derived);
        assert_eq!(dark_rows(&settings), before + 4);
        assert!(settings.act("appearance.dark.needs-you", "#FF8FB1"));
        assert_eq!(settings.dark.appearance().status.needs_you, "#FF8FB1");
        assert!(!settings.act("appearance.dark.needs-you", "pink"));
        assert!(
            settings.light.status().needs_you.is_empty(),
            "each theme has its own"
        );
        assert!(settings.act("appearance.dark.status", STATUS_THEME));
        assert!(!settings.dark.status_is_custom());
        assert_eq!(dark_rows(&settings), before);
        assert!(!settings.act("appearance.dark.status", "loud"));
        assert!(settings.act("appearance.dark.status", CUSTOM));
        assert!(settings.act("appearance.dark.preset", "nord"));
        assert!(
            !settings.dark.status_is_custom(),
            "a preset brings its theme's"
        );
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
    fn picture_motion_and_borders_are_independent_and_persist_across_skins() {
        let folder = tempfile::tempdir().expect("folder");
        let mut s = with_skins(
            folder.path(),
            &[("Lake.nrskin", r#"{ "dark":{"picture":"stars.GIF"} }"#)],
        );
        assert_eq!(s.border, Border::Theme);
        assert!(s.motion && !s.edge_light);
        assert!(s.choose_skin("Lake.nrskin"));
        let has = |s: &Settings, id: &str| customized(s, Mode::Light).0.control(id).is_some();
        assert!(has(&s, MOTION_ACTION));
        assert!(!s.act(BORDER_ACTION, "unknown"));
        assert!(s.act(MOTION_ACTION, "off"));
        assert!(s.act(LIGHT_ACTION, "on"));
        assert!(s.act(BORDER_ACTION, "off"));
        assert!(!has(&s, LIGHT_ACTION));
        assert!(s.act(BORDER_ACTION, "flow"));
        assert!(s.choose_skin("nord"));
        assert!(!has(&s, MOTION_ACTION));
        let saved = serde_json::to_value(&s).expect("json");
        let read: Settings = serde_json::from_value(saved).expect("settings");
        assert!(!read.motion && read.edge_light);
        assert_eq!(read.border, Border::Flow);
    }

    #[test]
    fn a_border_this_version_does_not_know_leaves_the_rest_of_the_appearance_read() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        std::fs::write(
            &file,
            r#"{ "appearance": { "theme": "dark", "border": "glow", "edgeLight": true } }"#,
        )
        .expect("written");
        let read = Settings::read(&file).expect("read");
        assert_eq!(read.border, Border::Theme, "the theme's own");
        assert_eq!(read.theme, Choice::Dark, "the mode beside it");
        assert!(read.edge_light, "the light beside it");
    }

    #[test]
    fn a_border_light_or_still_picture_written_into_the_file_is_taken_up() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        let mut current = Settings::default();
        std::fs::write(
            &file,
            r#"{ "appearance": { "border": "flow", "edgeLight": true, "playGif": false } }"#,
        )
        .expect("written");
        assert!(current.adopt(Settings::read(&file).expect("read")));
        assert_eq!(current.border, Border::Flow);
        assert!(current.edge_light && !current.motion);
        assert!(!current.adopt(Settings::read(&file).expect("read")), "once");
        for (written, what) in [
            (r#"{ "border": "flow", "edgeLight": true }"#, "the picture"),
            (r#"{ "border": "flow" }"#, "the light"),
            (r#"{}"#, "the border"),
        ] {
            std::fs::write(&file, format!(r#"{{ "appearance": {written} }}"#)).expect("written");
            assert!(
                current.adopt(Settings::read(&file).expect("read")),
                "{what}"
            );
        }
        assert_eq!(current.border, Border::Theme);
        assert!(current.motion && !current.edge_light);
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
        // Each theme's dropdown names the skin that coloured it.
        let (page, dark) = customized(&settings, Mode::Dark);
        let Some(Control::Select {
            choices, selected, ..
        }) = &dark.action
        else {
            panic!("the dark theme's dropdown");
        };
        assert_eq!(choices[*selected].name, "Ink");
        // A skin with a picture has a row for how much of it shows.
        assert!(page.control(PICTURE_ACTION).is_some());
        assert!(settings.choose_skin("solarized"));
        let page = settings.page("en");
        let (tiles, active) = skins_of(&page);
        assert_eq!(tiles[active.expect("selected preset")].id, "solarized");
        let (page, _) = customized(&settings, Mode::Dark);
        assert!(page.control(PICTURE_ACTION).is_none());
    }

    #[test]
    fn a_state_left_to_the_theme_beside_the_person_s_own_shows_the_theme_s_colour() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = with_skins(folder.path(), &[]);
        // Kingdom names the colours of two states and leaves the others to the theme.
        assert!(settings.choose_skin("kingdom"));
        assert!(settings.dark.status_is_custom() && settings.dark.working.is_empty());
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
    fn a_skin_written_into_the_file_is_put_on_except_where_the_person_made_colours_their_own() {
        let folder = tempfile::tempdir().expect("folder");
        with_skins(
            folder.path(),
            &[(
                "Ink.nrskin",
                r##"{ "dark": { "background": "#101820" }, "light": { "background": "#F0F4F8" } }"##,
            )],
        );
        let file = folder.path().join("settings.json");
        let mut light = serde_json::to_value(ThemeChoice::shipped(Mode::Light)).expect("json");
        light["preset"] = serde_json::json!(CUSTOM);
        light["background"] = serde_json::json!("#FFFFFF");
        let written = serde_json::json!({ "appearance": { "skin": "Ink.nrskin", "light": light } });
        std::fs::write(&file, written.to_string()).expect("written");
        let settings = Settings::open(&file);
        assert_eq!(settings.dark.background, "#101820");
        assert_eq!(settings.dark.preset, "Ink.nrskin");
        assert_eq!(
            settings.light.background, "#FFFFFF",
            "the person's own colours stay"
        );
        // A preset named so is put on too.
        std::fs::write(&file, r#"{ "appearance": { "skin": "nord" } }"#).expect("written");
        assert_eq!(Settings::open(&file).dark.preset, "nord");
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
        // Northroom keeps xterm's, as before skins, and writes nothing for it.
        assert!(settings.choose_skin("northroom"));
        assert_eq!(settings.dark.appearance().terminal, TerminalColors::Xterm);
        assert!(serde_json::to_value(&settings.dark)
            .expect("json")
            .get("terminal")
            .is_none());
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
        assert_eq!(again.picture, Some(30.0));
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

    #[test]
    fn state_colours_the_theme_gives_are_left_out_of_the_file() {
        let written = serde_json::to_value(ThemeChoice::shipped(Mode::Dark)).expect("json");
        assert!(written.get("needsYou").is_none());
        let mut own = ThemeChoice::shipped(Mode::Dark);
        own.set_state_color("idle", "#777777");
        let written = serde_json::to_value(&own).expect("json");
        assert_eq!(written["idle"], "#777777");
        let read: ThemeChoice = serde_json::from_value(written).expect("read back");
        assert_eq!(read.idle, "#777777");
        assert!(read.needs_you.is_empty());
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
        assert_eq!(contrast_at(0.504), 50.0);
        assert_eq!(contrast_at(0.506), 51.0);
        assert_eq!(contrast_at(-0.2), 0.0);
        assert_eq!(contrast_at(1.4), 100.0);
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
