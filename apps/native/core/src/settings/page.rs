//! A settings page as a shell draws it: a title, or the names of the pages there are (`TABS`) with
//! its own lit, the words under it, then sections of rows, each row a label with its controls. A
//! sheet of many short rows sets its sections in two columns. A page another opened has a control
//! over its title that leads back, a title may have a control at its right, and a section may lay
//! its rows on the page itself, with no box around them, as the themes' tiles are. The core says
//! every word, which control goes where, how wide it is and what using it does (`action`, handed
//! back to `app_ffi::nr_settings_act` with the control's new value) and where everything goes
//! (`layout`); a shell builds the controls and draws the page where the layout says. The shell
//! takes these values as they are (`app_ffi::settings_page`,
//! `app_ffi::settings_window`): no JSON between them, so the compiler holds both sides to one
//! description.

pub mod find;
pub mod layout;

use crate::skin::glass::Glass;
use crate::strings::{self, key, Key};
use crate::theme::{derive, hex_to_oklch, Appearance, Backdrop, Mode, Theme};
use std::sync::atomic::{AtomicU32, Ordering};

/// Settings' pages, as places in `TABS`: the look (`appearance::page`), and the keys of the app's
/// commands (`menus::shortcuts::page`).
pub const TAB_APPEARANCE: u32 = 0;
pub const TAB_SHORTCUTS: u32 = 1;
const TABS: [Key; 2] = [key::APPEARANCE_PAGE_TITLE, key::SETTINGS_SHORTCUTS];

/// Shows another of the pages: `act` is handed its place in `TABS`.
pub const SHOW_ACTION: &str = "settings.show";

/// The page shown, which is the one Settings open at until the app ends.
static SHOWN: AtomicU32 = AtomicU32::new(TAB_APPEARANCE);

pub fn shown() -> u32 {
    SHOWN.load(Ordering::Relaxed)
}

/// Shows the page at `tab`, or the first when there is none.
pub fn show(tab: u32) {
    let there = (tab as usize) < TABS.len();
    SHOWN.store(if there { tab } else { TAB_APPEARANCE }, Ordering::Relaxed);
}

/// Dropdown width, in points.
pub const SELECT_WIDTH: f64 = 192.0;
/// Gap between controls in one row, in points.
pub const CONTROL_GAP: f64 = 8.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub title: String,
    /// The names of the pages there are, in the title's place (`among`).
    pub tabs: Option<Control>,
    /// Many short rows: they stand close, and the sections in two columns where there is room.
    pub sheet: bool,
    /// Words under the title, wrapped to the page.
    pub summary: Option<String>,
    /// A control over the title, which leads back to the page this one was opened from.
    pub back: Option<Control>,
    /// A control at the right of the title.
    pub action: Option<Control>,
    pub sections: Vec<Section>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub label: String,
    /// Smaller words under the label.
    pub description: Option<String>,
    /// A control at the right of the label: a preset's dropdown.
    pub action: Option<Control>,
    /// Its rows lie on the page itself, as wide as the page, with no box around them and no
    /// lines between them.
    pub open: bool,
    pub rows: Vec<Row>,
}

impl Section {
    pub fn new(label: &str) -> Self {
        Self {
            label: label.to_owned(),
            description: None,
            action: None,
            open: false,
            rows: Vec::new(),
        }
    }

    /// A section with no heading whose rows lie on the page itself.
    pub fn open() -> Self {
        Self {
            open: true,
            ..Self::new("")
        }
    }
}

/// A row: its label at the left, its controls `CONTROL_GAP` apart at the right.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    /// A control in the label's place, at the left.
    pub lead: Option<Control>,
    pub controls: Vec<Control>,
}

impl Row {
    pub fn new(label: &str) -> Self {
        Self {
            label: label.to_owned(),
            lead: None,
            controls: Vec::new(),
        }
    }

    /// A row that starts with `lead` where its label would be.
    pub fn led_by(lead: Control) -> Self {
        Self {
            lead: Some(lead),
            ..Self::new("")
        }
    }

    /// Adds a control after the ones already in the row.
    pub fn with(mut self, control: Control) -> Self {
        self.controls.push(control);
        self
    }
}

/// One choice of a dropdown: what `act` is handed, its name, and the colour it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// `#rrggbb`, a round swatch before the name.
    pub swatch: Option<String>,
}

impl Choice {
    /// A choice that is its own name.
    pub fn named(name: &str) -> Self {
        Self {
            id: name.to_owned(),
            name: name.to_owned(),
            swatch: None,
        }
    }
}

/// A control of a row or a section's heading.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    /// Words: a value at the right of its row, or a caption between controls.
    Words { text: String },
    Select {
        action: String,
        enabled: bool,
        choices: Vec<Choice>,
        selected: usize,
        width: f64,
    },
    /// Light, Dark and System side by side, the chosen one filled; `act` is handed its index.
    Theme {
        action: String,
        labels: Vec<String>,
        selected: usize,
    },
    /// A colour's hex beside the swatch that opens the picker; `act` is handed each hex picked.
    Color { action: String, hex: String },
    /// 0 to `most`; `act` is handed each value as it is dragged.
    Slider {
        action: String,
        value: f64,
        most: f64,
    },
    /// Every theme as a tile under a search field and a row of collections, the one in use
    /// ringed. A press hands `action` a tile's id; an arrow key hands `try_action` the next
    /// tile's, which is put on without counting as one the person used, and Escape hands it
    /// nothing, which puts back what was on. The button named `SkinWords::add` asks the shell
    /// for a picture (`MAKE_SKIN`).
    Skins {
        action: String,
        try_action: String,
        tiles: Vec<SkinTile>,
        selected: Option<usize>,
        /// What the person made or put on, newest first: indices of `tiles`.
        yours: Vec<usize>,
        words: SkinWords,
    },
    /// The theme in use: its tile, small, beside its name and its collection.
    InUse { tile: SkinTile },
    /// The names of Settings' pages side by side, the one shown lit; `act` is handed the place of
    /// the one pressed.
    Tabs {
        action: String,
        labels: Vec<String>,
        selected: usize,
    },
    /// The keys that run a command, on a cap. A press hands `act` the command, `value`, and it is
    /// `asked` for others: until it is not, the shell hands `shortcuts::page::PRESS` each press.
    Keys {
        action: String,
        value: String,
        /// What the command is called, for who can't see its row.
        of: String,
        /// The keys, or what is said in their place.
        words: String,
        /// It has keys.
        set: bool,
        asked: bool,
    },
    /// A button; `act` is handed `value`.
    Button {
        action: String,
        value: String,
        title: String,
        glyph: Option<crate::glyph::Glyph>,
    },
}

/// What the themes' tiles say around them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkinWords {
    /// In the empty search field; `{count}` is how many themes there are.
    pub search: String,
    /// The collection of what the person made or used, and the one of every theme.
    pub yours: String,
    pub all: String,
    /// The button that makes a theme of a picture.
    pub add: String,
    /// Where the tiles would be when no theme matches; `{query}` is what was typed.
    pub nothing: String,
}

/// The shell asks for a picture and hands it to `app_ffi::nr_skin_from_picture`.
pub const MAKE_SKIN: &str = "picture";

/// One skin as its tile shows it: its name, and the colours it gives the mode in use, each
/// `#rrggbb`, over its picture when it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinTile {
    /// A single run of tiles with this label makes up a collection.
    pub collection: std::borrow::Cow<'static, str>,
    pub id: String,
    pub name: String,
    /// Words a search finds the tile by besides its name and collection.
    pub keywords: String,
    pub background: String,
    pub foreground: String,
    pub accent: String,
    /// The filled buttons.
    pub cta: String,
    pub needs_you: String,
    /// Green, yellow, blue and magenta as terminal text against the preview's background.
    pub terminal: [String; 4],
    pub picture: Option<SkinPicture>,
    /// How much of the picture shows, 0 to 100.
    pub strength: f64,
    /// The glass it shows through.
    pub glass: Glass,
    /// Whether it is on its way from the library (`skin::library`).
    pub coming: bool,
}

impl SkinTile {
    /// The whole theme the tile stands for, as the window would have it over a picture whose
    /// worst spot for text is `worst`, through its glass (`glazed`) or behind the veil. `None`
    /// when a colour is not `#RRGGBB`.
    pub fn theme(&self, worst: Option<[u8; 3]>, glazed: bool) -> Option<Theme> {
        let light = |hex: &str| Some(hex_to_oklch(hex)?.l);
        let dark = light(&self.foreground)? > light(&self.background)?;
        let mode = if dark { Mode::Dark } else { Mode::Light };
        let mut appearance = Appearance::shipped(mode);
        appearance.background.clone_from(&self.background);
        appearance.foreground.clone_from(&self.foreground);
        appearance.accent_color.clone_from(&self.accent);
        appearance.cta_color.clone_from(&self.cta);
        appearance.status.needs_you.clone_from(&self.needs_you);
        appearance.picture = worst.map(|worst| Backdrop {
            worst,
            strength: self.strength,
            glass: glazed,
            solid: self.glass.solid,
        });
        derive(&appearance, mode)
    }
}

/// The gallery can read a shipped scene before its folder exists.
#[derive(Clone, Debug, PartialEq)]
pub enum SkinPicture {
    Bundled(crate::theme::Mode),
    File(String),
    /// The small picture of a theme the library has and this computer does not, by its name
    /// there (`skin::library::preview`).
    Library(String),
}

impl Control {
    pub fn words(text: &str) -> Self {
        Self::Words {
            text: text.to_owned(),
        }
    }

    /// A dropdown of `choices` showing the one whose id is `value`. A value none of them is
    /// shows as an empty choice added last, which picks nothing.
    pub fn select(
        action: &str,
        enabled: bool,
        mut choices: Vec<Choice>,
        value: &str,
        width: f64,
    ) -> Self {
        let selected = match choices.iter().position(|choice| choice.id == value) {
            Some(index) => index,
            None => {
                choices.push(Choice::named(""));
                choices.len() - 1
            }
        };
        Self::Select {
            action: action.to_owned(),
            enabled,
            choices,
            selected,
            width,
        }
    }

    /// The action a person's use of it hands back; words have none.
    pub fn action(&self) -> &str {
        match self {
            Self::Words { .. } => "",
            Self::Select { action, .. }
            | Self::Theme { action, .. }
            | Self::Color { action, .. }
            | Self::Slider { action, .. }
            | Self::Skins { action, .. }
            | Self::Tabs { action, .. }
            | Self::Keys { action, .. }
            | Self::Button { action, .. } => action,
            Self::InUse { .. } => "",
        }
    }
}

impl Page {
    pub fn titled(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            ..Self::default()
        }
    }

    /// This page, at `shown` among those there are, whose names are its title. One that another
    /// opened has a way back there, and its own.
    pub fn among(mut self, shown: u32, language: &str) -> Self {
        if self.back.is_none() {
            let name = |tab: &Key| strings::text(language, *tab).to_owned();
            self.tabs = Some(Control::Tabs {
                action: SHOW_ACTION.to_owned(),
                labels: TABS.iter().map(name).collect(),
                selected: shown as usize,
            });
        }
        self
    }

    /// The command whose keys are asked for, by its name.
    pub fn asked(&self) -> Option<&str> {
        self.controls().find_map(|control| match control {
            Control::Keys {
                value, asked: true, ..
            } => Some(value.as_str()),
            _ => None,
        })
    }

    /// The last section, which rows are added to.
    pub fn section(&mut self) -> &mut Section {
        self.sections.last_mut().expect("a row goes in a section")
    }

    pub fn row(&mut self, row: Row) {
        self.section().rows.push(row);
    }

    /// Every control on the page, the headings' too: the one that leads back, the pages' names, the
    /// title's, then each section's heading control and its rows' controls, a row's lead first.
    pub fn controls(&self) -> impl Iterator<Item = &Control> {
        let sections = self.sections.iter().flat_map(|section| {
            section.action.iter().chain(
                section
                    .rows
                    .iter()
                    .flat_map(|row| row.lead.iter().chain(row.controls.iter())),
            )
        });
        let title = self.tabs.iter().chain(self.action.iter());
        self.back.iter().chain(title).chain(sections)
    }

    /// The control whose action is `action`.
    pub fn control(&self, action: &str) -> Option<&Control> {
        self.controls().find(|control| control.action() == action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_none_of_the_choices_is_shows_as_an_empty_choice() {
        let choices = vec![Choice::named("UTC"), Choice::named("Asia/Tokyo")];
        let Control::Select {
            choices: shown,
            selected,
            ..
        } = Control::select("tz", true, choices.clone(), "Asia/Tokyo", SELECT_WIDTH)
        else {
            panic!("a select");
        };
        assert_eq!((shown.len(), selected), (2, 1));
        let Control::Select {
            choices: shown,
            selected,
            ..
        } = Control::select("tz", true, choices, "Mars/Olympus", SELECT_WIDTH)
        else {
            panic!("a select");
        };
        assert_eq!((shown.len(), selected, shown[2].name.as_str()), (3, 2, ""));
    }

    #[test]
    fn a_page_finds_a_control_by_its_action() {
        let mut page = Page::titled("Appearance");
        page.sections.push(Section::new("Colours"));
        let contrast = Control::Slider {
            action: "contrast".to_owned(),
            value: 50.0,
            most: 100.0,
        };
        page.row(Row::new("Contrast").with(contrast.clone()));
        assert_eq!(page.summary, None);
        assert_eq!(page.sections[0].rows[0].label, "Contrast");
        assert_eq!(page.control("contrast"), Some(&contrast));
        assert_eq!(page.control("missing"), None);
    }

    #[test]
    fn a_page_lists_its_controls_in_the_order_they_are_laid_out() {
        let button = |action: &str| Control::Button {
            action: action.to_owned(),
            value: String::new(),
            title: String::new(),
            glyph: None,
        };
        let mut page = Page::titled("Kingdom");
        page.back = Some(button("back"));
        page.tabs = Some(button("tabs"));
        page.action = Some(button("title"));
        let mut section = Section::open();
        section.action = Some(button("heading"));
        section
            .rows
            .push(Row::led_by(button("lead")).with(button("row")));
        page.sections.push(section);
        let order: Vec<&str> = page.controls().map(Control::action).collect();
        assert_eq!(order, ["back", "tabs", "title", "heading", "lead", "row"]);
    }

    #[test]
    fn the_pages_are_named_in_the_title_s_place_but_not_on_one_opened_from_another() {
        let page = Page::titled("Shortcuts").among(TAB_SHORTCUTS, "en");
        let Some(Control::Tabs {
            labels, selected, ..
        }) = &page.tabs
        else {
            panic!("the names");
        };
        assert_eq!(labels[*selected], page.title);
        assert_eq!(labels.len(), 2);
        let mut opened = Page::titled("Kingdom");
        opened.back = Some(Control::words("Themes"));
        assert_eq!(opened.among(TAB_APPEARANCE, "en").tabs, None);
    }
}
