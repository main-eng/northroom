//! Appearance settings: whether the light or dark theme applies, and each theme's colours and
//! contrast, edited independently. Saved in the settings file and fed to the theme kernel.

use crate::settings::page::{Control, Page, Row, Section, SkinTile};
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

/// A preset's values for one mode: background, foreground, accent, contrast.
type PresetColors = (&'static str, &'static str, &'static str, f64);

/// Presets in dropdown order: id, name key, light values, dark values. Those after Terminal
/// are the published palettes of the themes they are named for.
pub const PRESETS: [(&str, Key, PresetColors, PresetColors); 15] = [
    (
        "northroom",
        key::APPEARANCE_PRESET_NORTHROOM,
        ("#FAFAFB", "#111113", "#111113", 50.0),
        ("#111111", "#EEEEF0", "#EEEEF0", 50.0),
    ),
    (
        "terminal",
        key::APPEARANCE_PRESET_TERMINAL,
        ("#F1F9F3", "#101911", "#30A054", 50.0),
        ("#0B110D", "#DFECE1", "#30A054", 50.0),
    ),
    (
        "nord",
        key::APPEARANCE_PRESET_NORD,
        ("#ECEFF4", "#2E3440", "#5E81AC", 50.0),
        ("#2E3440", "#D8DEE9", "#88C0D0", 50.0),
    ),
    (
        "rose-pine",
        key::APPEARANCE_PRESET_ROSE_PINE,
        ("#FAF4ED", "#575279", "#907AA9", 50.0),
        ("#191724", "#E0DEF4", "#C4A7E7", 50.0),
    ),
    (
        "gruvbox",
        key::APPEARANCE_PRESET_GRUVBOX,
        ("#FBF1C7", "#3C3836", "#D65D0E", 50.0),
        ("#282828", "#EBDBB2", "#FE8019", 50.0),
    ),
    (
        "solarized",
        key::APPEARANCE_PRESET_SOLARIZED,
        ("#FDF6E3", "#586E75", "#268BD2", 50.0),
        ("#002B36", "#93A1A1", "#268BD2", 50.0),
    ),
    (
        "github",
        key::APPEARANCE_PRESET_GITHUB,
        ("#FFFFFF", "#1F2328", "#0969DA", 50.0),
        ("#0D1117", "#F0F6FC", "#1F6FEB", 50.0),
    ),
    (
        "one-dark-pro",
        key::APPEARANCE_PRESET_ONE_DARK_PRO,
        ("#FAFAFB", "#111113", "#4D78CC", 50.0),
        ("#282C34", "#ABB2BF", "#4D78CC", 50.0),
    ),
    (
        "dracula",
        key::APPEARANCE_PRESET_DRACULA,
        ("#FFFBEB", "#1F1F1F", "#644AC9", 50.0),
        ("#282A36", "#F8F8F2", "#BD93F9", 50.0),
    ),
    (
        "ayu",
        key::APPEARANCE_PRESET_AYU,
        ("#FCFCFC", "#5C6166", "#F29718", 50.0),
        ("#10141C", "#BFBDB6", "#E6B450", 50.0),
    ),
    (
        "night-owl",
        key::APPEARANCE_PRESET_NIGHT_OWL,
        ("#FBFBFB", "#403F53", "#2AA298", 50.0),
        ("#011627", "#D6DEEB", "#7E57C2", 50.0),
    ),
    (
        "tokyo-night",
        key::APPEARANCE_PRESET_TOKYO_NIGHT,
        ("#E6E7ED", "#343B59", "#2959AA", 50.0),
        ("#1A1B26", "#A9B1D6", "#3D59A1", 50.0),
    ),
    (
        "synthwave-84",
        key::APPEARANCE_PRESET_SYNTHWAVE_84,
        ("#FAFAFB", "#111113", "#F97E72", 50.0),
        ("#262335", "#FFFFFF", "#F97E72", 50.0),
    ),
    (
        "cobalt2",
        key::APPEARANCE_PRESET_COBALT2,
        ("#FAFAFB", "#111113", "#FFC600", 50.0),
        ("#193549", "#FFFFFF", "#FFC600", 50.0),
    ),
    (
        "catppuccin",
        key::APPEARANCE_PRESET_CATPPUCCIN,
        ("#EFF1F5", "#4C4F69", "#8839EF", 50.0),
        ("#1E1E2E", "#CDD6F4", "#CBA6F7", 50.0),
    ),
];

/// The sixteen named terminal colours of a theme: xterm's, `#RRGGBB` each in the ANSI order.
type AnsiColors = [&'static str; 16];

/// The terminal's colours each preset's makers publish for it, for its light and dark themes, in
/// the presets' order: `None` keeps xterm's (Northroom and Terminal) and `Some(&[])` derives them
/// from the theme (Nord, and the developer themes that publish no light theme or no full terminal
/// palette). From Nord's and Rosé Pine's Alacritty themes, Solarized's README and Gruvbox's Vim
/// colours; the developer themes' from their VS Code themes' `terminal.ansi*` colours (GitHub's
/// v6.7.0 package, One Dark Pro, Dracula and its light Alucard from the Cursor port, Ayu, Night
/// Owl, Tokyo Night, Cobalt2, Catppuccin's v3.19.0 package; all MIT).
pub const PRESET_TERMINALS: [(PresetTerminal, PresetTerminal); 15] = [
    (None, None),
    (None, None),
    (Some(&[]), Some(&NORD)),
    (Some(&ROSE_PINE_DAWN), Some(&ROSE_PINE)),
    (Some(&GRUVBOX_LIGHT), Some(&GRUVBOX_DARK)),
    (Some(&SOLARIZED), Some(&SOLARIZED)),
    (Some(&GITHUB_LIGHT), Some(&GITHUB_DARK)),
    (Some(&[]), Some(&ONE_DARK_PRO)),
    (Some(&ALUCARD), Some(&DRACULA)),
    (Some(&AYU_LIGHT), Some(&AYU_DARK)),
    (Some(&NIGHT_OWL_LIGHT), Some(&NIGHT_OWL)),
    (Some(&TOKYO_NIGHT_LIGHT), Some(&TOKYO_NIGHT)),
    (Some(&[]), Some(&[])),
    (Some(&[]), Some(&COBALT2)),
    (Some(&CATPPUCCIN_LATTE), Some(&CATPPUCCIN_MOCHA)),
];
const NORD: AnsiColors = [
    "#3B4252", "#BF616A", "#A3BE8C", "#EBCB8B", "#81A1C1", "#B48EAD", "#88C0D0", "#E5E9F0",
    "#4C566A", "#BF616A", "#A3BE8C", "#EBCB8B", "#81A1C1", "#B48EAD", "#8FBCBB", "#ECEFF4",
];
const ROSE_PINE: AnsiColors = [
    "#26233A", "#EB6F92", "#31748F", "#F6C177", "#9CCFD8", "#C4A7E7", "#EBBCBA", "#E0DEF4",
    "#6E6A86", "#EB6F92", "#31748F", "#F6C177", "#9CCFD8", "#C4A7E7", "#EBBCBA", "#E0DEF4",
];
const ROSE_PINE_DAWN: AnsiColors = [
    "#F2E9E1", "#B4637A", "#286983", "#EA9D34", "#56949F", "#907AA9", "#D7827E", "#575279",
    "#9893A5", "#B4637A", "#286983", "#EA9D34", "#56949F", "#907AA9", "#D7827E", "#575279",
];
const GRUVBOX_DARK: AnsiColors = [
    "#282828", "#CC241D", "#98971A", "#D79921", "#458588", "#B16286", "#689D6A", "#A89984",
    "#928374", "#FB4934", "#B8BB26", "#FABD2F", "#83A598", "#D3869B", "#8EC07C", "#EBDBB2",
];
const GRUVBOX_LIGHT: AnsiColors = [
    "#FBF1C7", "#CC241D", "#98971A", "#D79921", "#458588", "#B16286", "#689D6A", "#7C6F64",
    "#928374", "#9D0006", "#79740E", "#B57614", "#076678", "#8F3F71", "#427B58", "#3C3836",
];
const GITHUB_LIGHT: AnsiColors = [
    "#1F2328", "#CF222E", "#116329", "#4D2D00", "#0969DA", "#8250DF", "#1B7C83", "#59636E",
    "#393F46", "#A40E26", "#1A7F37", "#633C01", "#218BFF", "#A475F9", "#3192AA", "#818B98",
];
const GITHUB_DARK: AnsiColors = [
    "#656C76", "#FF7B72", "#3FB950", "#D29922", "#58A6FF", "#BE8FFF", "#39C5CF", "#D1D7E0",
    "#9198A1", "#FFA198", "#56D364", "#E3B341", "#79C0FF", "#D2A8FF", "#56D4DD", "#F0F6FC",
];
const ONE_DARK_PRO: AnsiColors = [
    "#3F4451", "#E05561", "#8CC265", "#D18F52", "#4AA5F0", "#C162DE", "#42B3C2", "#D7DAE0",
    "#4F5666", "#FF616E", "#A5E075", "#F0A45D", "#4DC4FF", "#DE73FF", "#4CD1E0", "#E6E6E6",
];
const ALUCARD: AnsiColors = [
    "#FFFBEB", "#CB3A2A", "#14710A", "#846E15", "#644AC9", "#A3144D", "#036A96", "#1F1F1F",
    "#6C664B", "#D74C3D", "#198D0C", "#9E841A", "#7862D0", "#BF185A", "#047FB4", "#2C2B31",
];
const DRACULA: AnsiColors = [
    "#21222C", "#FF5555", "#50FA7B", "#F1FA8C", "#BD93F9", "#FF79C6", "#8BE9FD", "#F8F8F2",
    "#6272A4", "#FF6E6E", "#69FF94", "#FFFFA5", "#D6ACFF", "#FF92DF", "#A4FFFF", "#FFFFFF",
];
const AYU_LIGHT: AnsiColors = [
    "#000000", "#F06B6C", "#6CBF43", "#E7A100", "#21A1E2", "#A176CB", "#4ABC96", "#C7C7C7",
    "#686868", "#F07171", "#86B300", "#EBA400", "#22A4E6", "#A37ACC", "#4CBF99", "#D1D1D1",
];
const AYU_DARK: AnsiColors = [
    "#1B1F29", "#F06B73", "#70BF56", "#FDB04C", "#4FBFFF", "#D0A1FF", "#93E2C8", "#C7C7C7",
    "#686868", "#F07178", "#AAD94C", "#FFB454", "#59C2FF", "#D2A6FF", "#95E6CB", "#FFFFFF",
];
const NIGHT_OWL_LIGHT: AnsiColors = [
    "#403F53", "#DE3D3B", "#08916A", "#E0AF02", "#288ED7", "#D6438A", "#2AA298", "#93A1A1",
    "#403F53", "#DE3D3B", "#08916A", "#DAAA01", "#288ED7", "#D6438A", "#2AA298", "#93A1A1",
];
const NIGHT_OWL: AnsiColors = [
    "#011627", "#EF5350", "#22DA6E", "#C5E478", "#82AAFF", "#C792EA", "#21C7A8", "#FFFFFF",
    "#575656", "#EF5350", "#22DA6E", "#FFEB95", "#82AAFF", "#C792EA", "#7FDBCA", "#FFFFFF",
];
const TOKYO_NIGHT_LIGHT: AnsiColors = [
    "#343B58", "#8C4351", "#33635C", "#8F5E15", "#2959AA", "#7B43BA", "#006C86", "#707280",
    "#343B58", "#8C4351", "#33635C", "#8F5E15", "#2959AA", "#7B43BA", "#006C86", "#707280",
];
const TOKYO_NIGHT: AnsiColors = [
    "#363B54", "#F7768E", "#73DACA", "#E0AF68", "#7AA2F7", "#BB9AF7", "#7DCFFF", "#787C99",
    "#363B54", "#F7768E", "#73DACA", "#E0AF68", "#7AA2F7", "#BB9AF7", "#7DCFFF", "#ACB0D0",
];
const COBALT2: AnsiColors = [
    "#000000", "#FF628C", "#3AD900", "#FFC600", "#0088FF", "#FB94FF", "#80FCFF", "#FFFFFF",
    "#0050A4", "#FF628C", "#3AD900", "#FFC600", "#0088FF", "#FB94FF", "#80FCFF", "#FFFFFF",
];
const CATPPUCCIN_LATTE: AnsiColors = [
    "#5C5F77", "#D20F39", "#40A02B", "#DF8E1D", "#1E66F5", "#EA76CB", "#179299", "#ACB0BE",
    "#6C6F85", "#DE293E", "#49AF3D", "#EEA02D", "#456EFF", "#FE85D8", "#2D9FA8", "#BCC0CC",
];
const CATPPUCCIN_MOCHA: AnsiColors = [
    "#45475A", "#F38BA8", "#A6E3A1", "#F9E2AF", "#89B4FA", "#F5C2E7", "#94E2D5", "#A6ADC8",
    "#585B70", "#F37799", "#89D88B", "#EBD391", "#74A8FC", "#F2AEDE", "#6BD7CA", "#BAC2DE",
];
const SOLARIZED: AnsiColors = [
    "#073642", "#DC322F", "#859900", "#B58900", "#268BD2", "#D33682", "#2AA198", "#EEE8D5",
    "#002B36", "#CB4B16", "#586E75", "#657B83", "#839496", "#6C71C4", "#93A1A1", "#FDF6E3",
];
/// One theme's entry in `PRESET_TERMINALS`.
pub type PresetTerminal = Option<&'static [&'static str]>;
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
        let Some(index) = PRESETS.iter().position(|(id, ..)| *id == preset) else {
            return false;
        };
        let (id, _, light, dark) = PRESETS[index];
        let terminal = match mode {
            Mode::Light => PRESET_TERMINALS[index].0,
            Mode::Dark => PRESET_TERMINALS[index].1,
        };
        self.terminal = match terminal {
            None => Vec::new(),
            Some([]) => vec![THEME_TERMINAL.to_owned()],
            Some(named) => named.iter().map(|hex| (*hex).to_owned()).collect(),
        };
        let (background, foreground, accent, contrast) =
            if mode == Mode::Light { light } else { dark };
        self.background = background.to_owned();
        self.foreground = foreground.to_owned();
        self.accent_color = accent.to_owned();
        self.cta_color = foreground.to_owned();
        self.contrast = contrast;
        self.set_status(&Status::default());
        self.preset = id.to_owned();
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
    /// Whether a skin's sounds play as a session comes to need the person or finishes
    /// (`skin::Sounds`): on until the person turns them off.
    #[serde(default = "sounds_on", skip_serializing_if = "is_on")]
    pub sounds: bool,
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Choice::System,
            light: ThemeChoice::shipped(Mode::Light),
            dark: ThemeChoice::shipped(Mode::Dark),
            skin: String::new(),
            picture: None,
            sounds: true,
            awaiting_picture: false,
            showing_dark: false,
            path: None,
            check_choice: None,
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
    fn folder_skin_of(&self, id: &str) -> Option<Skin> {
        if id.is_empty() || skin::is_shipped(id) {
            return None;
        }
        let folder = self.skins_folder()?;
        if skin::shipped::is_shipped(id) {
            return skin::shipped::skin(&folder, id);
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
        let reading = skin::reading(&chosen.picture(mode)?)?;
        Some(Backdrop {
            worst: reading.worst(mode),
            strength: self.picture.unwrap_or_else(|| chosen.strength()),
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
/// Whether a skin's sounds play: `SOUNDS_ON` or `SOUNDS_OFF`.
pub const SOUNDS_ACTION: &str = "appearance.sounds";
const SOUNDS_ON: &str = "on";
const SOUNDS_OFF: &str = "off";

fn sounds_on() -> bool {
    true
}

fn is_on(sounds: &bool) -> bool {
    *sounds
}
/// The preset and accent dropdowns are narrower than the page default (`SELECT_WIDTH`).
const PRESET_SELECT_WIDTH: f64 = 160.0;
const ACCENT_SELECT_WIDTH: f64 = 128.0;
/// Options of the theme control, in order.
const CHOICES: [(Choice, Key); 3] = [
    (Choice::Light, key::ACCOUNT_THEME_LIGHT),
    (Choice::Dark, key::ACCOUNT_THEME_DARK),
    (Choice::System, key::ACCOUNT_THEME_SYSTEM),
];

/// Whether `value` is a valid theme colour: `#` and six hex digits.
fn well_formed(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Settings {
    /// The Appearance tab's page in `language`: which theme applies, then each mode's preset,
    /// colours and contrast.
    pub fn page(&self, language: &str) -> Page {
        let say = |key: Key| strings::text(language, key);
        let mut page = Page::titled(say(key::APPEARANCE_PAGE_TITLE));
        page.summary = Some(say(key::APPEARANCE_PAGE_DESCRIPTION).to_owned());
        let mut theme = Section::new(say(key::ACCOUNT_THEME_LABEL));
        let shown = self.shown_choice();
        theme.rows.push(
            Row::new(say(key::ACCOUNT_THEME_LABEL)).with(Control::Theme {
                action: THEME_ACTION.to_owned(),
                labels: CHOICES
                    .iter()
                    .map(|(_, name)| say(*name).to_owned())
                    .collect(),
                selected: CHOICES
                    .iter()
                    .position(|(choice, _)| *choice == shown)
                    .expect("every choice is offered"),
            }),
        );
        theme
            .rows
            .push(Row::new("").with(self.skins_control(language)));
        if let Some(chosen) = self.folder_skin().filter(Skin::has_picture) {
            theme.rows.push(
                Row::new(say(key::APPEARANCE_PICTURE)).with(Control::Slider {
                    action: PICTURE_ACTION.to_owned(),
                    value: self.picture.unwrap_or_else(|| chosen.strength()),
                }),
            );
        }
        if let Some(chosen) = self.own_skin() {
            theme.rows.push(
                Row::new(say(key::APPEARANCE_STYLE)).with(Self::style_control(&chosen, language)),
            );
        }
        if self.folder_skin().is_some_and(|chosen| chosen.has_sounds()) {
            theme
                .rows
                .push(Row::new(say(key::APPEARANCE_SOUNDS)).with(self.sounds_control(language)));
        }
        let words = match skin::fonts::standing(self.folder_skin().as_ref()) {
            skin::fonts::Standing::InUse => None,
            skin::fonts::Standing::NextStart => Some(key::APPEARANCE_FONTS_NEXT_START),
            skin::fonts::Standing::Refused => Some(key::APPEARANCE_FONTS_REFUSED),
        };
        if let Some(words) = words {
            theme
                .rows
                .push(Row::new(say(key::APPEARANCE_FONTS)).with(Control::words(say(words))));
        }
        page.sections.push(theme);
        page.sections.push(self.mode_section(
            Mode::Light,
            say(key::APPEARANCE_LIGHT_THEME),
            language,
        ));
        page.sections.push(self.mode_section(
            Mode::Dark,
            say(key::APPEARANCE_DARK_THEME),
            language,
        ));
        page
    }

    /// One mode's section: its preset's dropdown at the heading, then the accent (a named
    /// one, with the colour each stands for, beside the colour itself), the call to action,
    /// the background, the text and the contrast. A theme that is none of the named presets
    /// or accents shows the custom choice, listed last.
    fn mode_section(&self, mode: Mode, label: &str, language: &str) -> Section {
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
            .map(|(id, name, ..)| crate::settings::page::Choice {
                id: (*id).to_owned(),
                name: say(*name).to_owned(),
                swatch: None,
            })
            .collect();
        // A theme a skin of the person's coloured lists that skin, by its name.
        if let Some(own) = self.folder_skin().filter(|own| own.id == theme.preset) {
            presets.push(crate::settings::page::Choice {
                id: own.id,
                name: own.name,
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
        section.rows.extend(status_rows(theme, &action, language));
        section
    }

    /// Every skin as a tile in the colours it gives the theme shown, the one in use ringed.
    fn skins_control(&self, language: &str) -> Control {
        let mode = if self.showing_dark {
            Mode::Dark
        } else {
            Mode::Light
        };
        let skins = skin::list(self.skins_folder().as_deref(), language);
        let in_use = match self.skin.as_str() {
            "" => self.theme_of(mode).preset.as_str(),
            chosen => chosen,
        };
        Control::Skins {
            action: SKIN_ACTION.to_owned(),
            selected: skins.iter().position(|each| each.id == in_use),
            tiles: skins.iter().map(|each| tile(each, mode)).collect(),
            add: strings::text(language, key::APPEARANCE_SKIN_FROM_PICTURE).to_owned(),
        }
    }

    /// A person used a control of the Appearance page: `action` is the control's
    /// (`THEME_ACTION` or a mode's own), `value` what it now holds: the
    /// theme's index as `CHOICES` lists them, a preset's or an accent's id, a `#rrggbb`
    /// colour, a contrast. Returns whether the choices changed; a malformed colour or an id
    /// that is no preset or accent changes nothing.
    pub fn act(&mut self, action: &str, value: &str) -> bool {
        match action {
            THEME_ACTION => self.choose_listed(value),
            SKIN_ACTION => self.choose_skin(value),
            PICTURE_ACTION => self.show_picture(value),
            SOUNDS_ACTION => self.let_sounds_play(value),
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

    /// The Sounds row's choice: on or off.
    fn sounds_control(&self, language: &str) -> Control {
        let choice = |id: &str, key: Key| crate::settings::page::Choice {
            id: id.to_owned(),
            name: strings::text(language, key).to_owned(),
            swatch: None,
        };
        Control::select(
            SOUNDS_ACTION,
            true,
            vec![
                choice(SOUNDS_ON, key::APPEARANCE_SOUNDS_ON),
                choice(SOUNDS_OFF, key::APPEARANCE_SOUNDS_OFF),
            ],
            if self.sounds { SOUNDS_ON } else { SOUNDS_OFF },
            PRESET_SELECT_WIDTH,
        )
    }

    /// Lets a skin's sounds play, or not, as `value` (`SOUNDS_ON`, `SOUNDS_OFF`) says.
    fn let_sounds_play(&mut self, value: &str) -> bool {
        let plays = match value {
            SOUNDS_ON => true,
            SOUNDS_OFF => false,
            _ => return false,
        };
        let changed = self.sounds != plays;
        self.sounds = plays;
        changed
    }

    /// The sound the skin in use plays at `moment`, when the person lets sounds play.
    pub fn sound(&self, moment: skin::Moment) -> Option<PathBuf> {
        self.folder_skin()
            .filter(|_| self.sounds)
            .and_then(|chosen| chosen.sound(moment))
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
            || self.sounds != read.sounds;
        if differs {
            self.theme = read.theme;
            self.light = read.light;
            self.dark = read.dark;
            self.skin = read.skin;
            self.picture = read.picture;
            self.sounds = read.sounds;
            // A skin put on as the file was read may still wait for its picture's colours.
            self.awaiting_picture = read.awaiting_picture;
        }
        differs
    }
}

/// `each` as its tile shows it in `mode`: the colours its theme derives, over its picture.
fn tile(each: &Skin, mode: Mode) -> SkinTile {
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
    SkinTile {
        id: each.id.clone(),
        name: each.name.clone(),
        background: hex(|t| t.background, &theme.background),
        foreground: hex(|t| t.foreground, &theme.foreground),
        accent: hex(|t| t.primary, &theme.accent_color),
        needs_you: hex(|t| t.statuses.needs_you, &theme.foreground),
        picture: each
            .picture(mode)
            .map(|path| path.to_string_lossy().into_owned()),
    }
}

/// The state colours' rows: whether they are the theme's or the person's own, and when their
/// own, a row for each state with its colour.
fn status_rows(theme: &ThemeChoice, action: &dyn Fn(&str) -> String, language: &str) -> Vec<Row> {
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
        rows.extend(states.into_iter().map(|(name, field, hex)| {
            Row::new(say(name)).with(Control::Color {
                action: action(field),
                hex: hex.clone(),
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
        let index = |id: &str| PRESETS.iter().position(|(each, ..)| *each == id).expect(id);
        let dracula = index("dracula");
        assert_eq!(PRESETS[dracula].3, ("#282A36", "#F8F8F2", "#BD93F9", 50.0));
        let (light, dark) = PRESET_TERMINALS[dracula];
        assert_eq!(dark.expect("Dracula's")[1], "#FF5555");
        assert_eq!(light.expect("Alucard's").len(), 16);
        // A theme with no light one of its own, or no whole palette, derives what it lacks.
        let synthwave = index("synthwave-84");
        assert_eq!(PRESET_TERMINALS[synthwave], (Some(&[][..]), Some(&[][..])));
        assert!(
            PRESETS.iter().all(|(id, ..)| *id != "shades-of-purple"),
            "its licence"
        );
        let mut settings = Settings::default();
        assert!(settings.act("appearance.dark.preset", "catppuccin"));
        assert_eq!(settings.dark.background, "#1E1E2E");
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
        assert!(settings.act(SOUNDS_ACTION, SOUNDS_OFF));
        assert!(!settings.act(SOUNDS_ACTION, SOUNDS_OFF), "already off");
        assert!(!settings.act(SOUNDS_ACTION, "loud"));
        assert_eq!(settings.sound(skin::Moment::NeedsYou), None);
        // Kept in the file only once turned off, and read back so.
        settings.save().expect("saved");
        let written = std::fs::read_to_string(&settings_file).expect("written");
        assert!(written.contains("\"sounds\": false"), "{written}");
        assert!(!Settings::open(&settings_file).sounds);
        assert!(Settings::default().sounds);
    }

    #[test]
    fn the_appearance_page_offers_the_theme_then_each_modes_colours() {
        use crate::settings::page::Choice as Named;
        let mut settings = Settings::default();
        let page = settings.page("en");
        assert_eq!(
            (page.title.as_str(), page.summary.is_some()),
            ("Appearance", true)
        );
        let labels: Vec<&str> = page
            .sections
            .iter()
            .map(|section| section.label.as_str())
            .collect();
        assert_eq!(labels, ["Theme", "Light theme", "Dark theme"]);
        assert_eq!(
            page.sections[0].action, None,
            "the theme's section has no button"
        );
        assert_eq!(
            page.sections[0].rows[0].controls,
            [Control::Theme {
                action: THEME_ACTION.into(),
                labels: vec!["Light".into(), "Dark".into(), "System".into()],
                selected: 2
            }]
        );
        let Some(Control::Select {
            action,
            choices,
            selected,
            width,
            ..
        }) = &page.sections[2].action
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
        let accent = &page.sections[2].rows[0];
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
        assert_eq!((choices[*selected].id.as_str(), *width), ("neutral", 128.0));
        assert_eq!(
            accent.controls[1],
            Control::Color {
                action: "appearance.dark.accent-color".into(),
                hex: "#EEEEF0".into()
            }
        );
        assert_eq!(
            page.sections[1].rows[4].controls,
            [Control::Slider {
                action: "appearance.light.contrast".into(),
                value: 50.0
            }]
        );

        // A custom colour makes both the preset and the accent custom.
        assert!(settings.act("appearance.dark.accent-color", "#123456"));
        let page = settings.page("en");
        assert_eq!(
            page.sections[0].action, None,
            "no reset button; the presets put a theme back"
        );
        let Some(Control::Select {
            choices, selected, ..
        }) = &page.sections[2].action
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
        } = &page.sections[2].rows[0].controls[0]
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
        assert_eq!(
            settings.page("en").sections[0].rows[0].label,
            crate::strings::text("en", key::ACCOUNT_THEME_LABEL)
        );
        let english = choices_named(&settings.page("en"));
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
                "Catppuccin"
            ]
        );
    }

    /// The light section's preset dropdown choices.
    fn choices_named(page: &Page) -> Vec<crate::settings::page::Choice> {
        let Some(Control::Select { choices, .. }) = &page.sections[1].action else {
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
        let dark_rows = |settings: &Settings| settings.page("en").sections[2].rows.len();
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
        assert_eq!(selected, Some(0), "Northroom's own until another is chosen");
        let ink = tiles.last().expect("the person's skin");
        assert_eq!(ink.name, "Ink");
        assert_eq!(ink.background, "#101820");
        assert!(ink
            .picture
            .as_deref()
            .is_some_and(|path| path.ends_with("p.png")));
        assert!(tiles[0].picture.is_none());
        assert!(settings.choose_skin("Ink.nrskin"));
        let page = settings.page("en");
        assert_eq!(skins_of(&page).1, Some(PRESETS.len() + shipped));
        // Each theme's dropdown names the skin that coloured it.
        let Some(Control::Select {
            choices, selected, ..
        }) = &page.sections[2].action
        else {
            panic!("the dark theme's dropdown");
        };
        assert_eq!(choices[*selected].name, "Ink");
        // A skin with a picture has a row for how much of it shows.
        assert!(page.sections[0]
            .rows
            .iter()
            .any(|row| row.label == "Picture"));
        assert!(settings.choose_skin("solarized"));
        let page = settings.page("en");
        assert!(!page.sections[0]
            .rows
            .iter()
            .any(|row| row.label == "Picture"));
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
        assert_eq!(settings.dark.background, "#080E18");
        assert_eq!(settings.dark.accent_color, "#39D36E");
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
