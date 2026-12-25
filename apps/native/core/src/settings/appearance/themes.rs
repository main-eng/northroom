//! The Appearance page's two views (ADR-0027). The first is the themes: the one in use, then
//! every theme as a tile under a search field and a row of collections, however many there
//! are. The second, behind Customize, is what the theme in use lets the person set: its
//! picture, style and effects, then the colours of the mode shown. The page never lists both.
//!
//! A tile pressed is kept (`keep_skin`) and remembered among the themes the person used
//! (`Settings::used`), which Yours shows first. An arrow key only tries the next one on
//! (`try_skin`): what was on before the first try is held, so Escape puts back exactly that.
//! What the person changed of a theme stays with it whatever is tried or kept (`changes`).

use super::sharing::SHARE_ACTION;
use super::{online, tile, Choice, Pair, Settings, CHOICES, SKIN_ACTION, THEME_ACTION};
use crate::glyph::Glyph;
use crate::settings::page::{Control, Page, Row, Section, SkinTile, SkinWords};
use crate::skin::{self, Skin};
use crate::strings::{self, key, Key};
use crate::theme::Mode;

/// Which of the page's views shows (`Settings::act`): `CUSTOMIZE` or `THEMES`.
pub const VIEW_ACTION: &str = "appearance.view";
pub const CUSTOMIZE: &str = "customize";
pub const THEMES: &str = "themes";
/// An arrow key over the tiles: a theme's id to try on, or nothing to put back what was on
/// before the trying began.
pub const TRY_ACTION: &str = "appearance.skin.try";
/// How many of the themes the person used are remembered.
const USED_MOST: usize = 24;

/// What a person has on: a theme, or one for each mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Worn {
    pub(super) skin: String,
    pair: Option<Pair>,
}

impl Worn {
    /// The tile that was in use, as `Settings::tile_in_use` names it.
    fn tile(&self, mode: Mode) -> &str {
        match &self.pair {
            _ if !self.skin.is_empty() => &self.skin,
            Some(pair) => pair.of(mode),
            None => super::NORTHROOM,
        }
    }
}

impl Settings {
    pub(super) fn shown_mode(&self) -> Mode {
        if self.showing_dark {
            Mode::Dark
        } else {
            Mode::Light
        }
    }

    /// Light, Dark, System and Daylight, at the right of the title on both views.
    fn mode_control(&self, language: &str) -> Control {
        // The sun has only what is left to the system, and a check's own look nothing has.
        let shown = self.shown_choice();
        let by_day = shown == Choice::System && self.follow_day;
        Control::Theme {
            action: THEME_ACTION.to_owned(),
            labels: CHOICES
                .iter()
                .map(|(_, _, name)| strings::text(language, *name).to_owned())
                .collect(),
            selected: CHOICES
                .iter()
                .position(|(choice, day, _)| (*choice, *day) == (shown, by_day))
                .expect("every choice is offered"),
        }
    }

    /// Every theme in the tiles' order: the illustrated ones by collection, the colour
    /// presets, then the person's own.
    fn listed(&self, language: &str) -> Vec<Skin> {
        let skins = skin::list(self.skins_folder().as_deref(), language);
        let mut skins: Vec<Skin> = skins
            .into_iter()
            .map(|skin| self.in_their_style(skin))
            .collect();
        skins.sort_by_key(|each| !skin::shipped::is_shipped(&each.id));
        skins
    }

    /// The themes: the one in use beside what changes it by itself and the way to its
    /// settings, then every theme as a tile.
    pub(super) fn themes_page(&self, language: &str) -> Page {
        let say = |key: Key| strings::text(language, key);
        let skins = self.listed(language);
        let mode = self.shown_mode();
        let mut tiles: Vec<SkinTile> = skins
            .iter()
            .map(|each| tile(each, mode, language))
            .collect();
        tiles.extend(self.tiles_online(&skins, mode, language));
        let in_use = self.tile_in_use();
        let selected = skins.iter().position(|each| each.id == in_use);
        let mut page = Page::titled(say(key::APPEARANCE_PAGE_TITLE));
        page.action = Some(self.mode_control(language));
        // A theme that is gone is no tile: the row says so where the tile would be.
        let lead = match selected {
            Some(index) => Row::led_by(Control::InUse {
                tile: tiles[index].clone(),
            }),
            None => Row::new(say(key::APPEARANCE_PRESET_CUSTOM)),
        };
        let mut themes = Section::open();
        themes.rows.push(
            lead.with(Control::words(say(key::APPEARANCE_ROTATE)))
                .with(self.rotation_control(&skins, language))
                .with(Control::Button {
                    action: SHARE_ACTION.to_owned(),
                    value: String::new(),
                    title: say(key::APPEARANCE_SHARE).to_owned(),
                    glyph: Some(Glyph::Export),
                })
                .with(Control::Button {
                    action: VIEW_ACTION.to_owned(),
                    value: CUSTOMIZE.to_owned(),
                    title: say(key::APPEARANCE_CUSTOMIZE).to_owned(),
                    glyph: Some(Glyph::SlidersHorizontal),
                }),
        );
        let yours = self.yours(&skins, selected);
        // One picked in the library is the one the arrow keys go on from.
        let coming = (self.coming.as_ref())
            .and_then(|coming| tiles.iter().position(|tile| tile.id == coming.id));
        let (tiles, place) = online::in_collections(tiles);
        themes.rows.push(Row::new("").with(Control::Skins {
            action: SKIN_ACTION.to_owned(),
            try_action: TRY_ACTION.to_owned(),
            yours: yours.into_iter().map(|index| place[index]).collect(),
            selected: coming.or(selected).map(|index| place[index]),
            words: SkinWords {
                search: say(key::APPEARANCE_SEARCH).replace("{count}", &tiles.len().to_string()),
                yours: say(key::APPEARANCE_COLLECTION_YOURS).to_owned(),
                all: say(key::APPEARANCE_COLLECTION_ALL).to_owned(),
                add: say(key::APPEARANCE_SKIN_FROM_PICTURE).to_owned(),
                nothing: say(key::APPEARANCE_SEARCH_NOTHING).to_owned(),
            },
            tiles,
        }));
        page.sections.push(themes);
        page
    }

    /// Yours, as indices of `skins`: the theme in use, the ones the person put on, newest
    /// first, then the ones they made or were sent. One of the library's they only tried on is
    /// not theirs.
    fn yours(&self, skins: &[Skin], selected: Option<usize>) -> Vec<usize> {
        let used = self
            .used
            .iter()
            .filter_map(|id| skins.iter().position(|each| each.id == *id));
        let made = skins
            .iter()
            .enumerate()
            .filter(|(_, each)| each.folder.is_some() && !skin::shipped::is_shipped(&each.id))
            .filter(|(_, each)| skin::library::entry(&each.described.id).is_none())
            .map(|(index, _)| index);
        let mut yours: Vec<usize> = Vec::new();
        for index in selected.into_iter().chain(used).chain(made) {
            if !yours.contains(&index) {
                yours.push(index);
            }
        }
        yours
    }

    /// The settings of the theme in use, under its name and the way back: what it lets the
    /// person set, then the colours of the mode shown.
    pub(super) fn customize_page(&self, language: &str) -> Page {
        let say = |key: Key| strings::text(language, key);
        let skins = self.listed(language);
        let in_use = self.tile_in_use();
        let name = skins
            .iter()
            .find(|each| each.id == in_use)
            .map_or(say(key::APPEARANCE_PRESET_CUSTOM), |each| {
                each.name.as_str()
            });
        let mut page = Page::titled(name);
        page.back = Some(Control::Button {
            action: VIEW_ACTION.to_owned(),
            value: THEMES.to_owned(),
            title: say(key::APPEARANCE_THEMES).to_owned(),
            glyph: Some(Glyph::ArrowLeft),
        });
        page.action = Some(self.mode_control(language));
        let selected = skins
            .iter()
            .find(|each| each.id == self.skin && each.folder.is_some());
        let mut theme = self.theme_rows(selected, language);
        theme.rows.extend(self.changes_row(language));
        if !theme.rows.is_empty() {
            page.sections.push(theme);
        }
        page.sections.push(self.text_section(language));
        page.sections.extend(self.icon_section(language));
        let (mode, label) = match self.shown_mode() {
            Mode::Light => (Mode::Light, key::APPEARANCE_LIGHT_THEME),
            Mode::Dark => (Mode::Dark, key::APPEARANCE_DARK_THEME),
        };
        page.sections
            .push(self.mode_section(mode, say(label), language));
        page
    }

    /// Shows the view `value` names. The choices are as they were, so nothing is kept.
    pub(super) fn show_view(&mut self, value: &str) -> bool {
        match value {
            CUSTOMIZE => self.customizing = true,
            THEMES => self.customizing = false,
            _ => {}
        }
        false
    }

    /// Whether the page shows the settings of the theme in use, not the themes.
    pub fn is_customizing(&self) -> bool {
        self.customizing
    }

    /// The tile of the theme in use, for the first run to begin with.
    pub(crate) fn worn_tile(&self) -> &str {
        self.tile_in_use()
    }

    fn worn(&self) -> Worn {
        Worn {
            skin: self.skin.clone(),
            pair: self.pair.clone(),
        }
    }

    /// Puts the theme `id` on for as long as the person looks at it: what they had on before
    /// the first of these is held until one is kept or anything else is changed. An empty
    /// `id` puts that back. Whether the look changed.
    pub(super) fn try_skin(&mut self, id: &str) -> bool {
        if id.is_empty() {
            return self.put_back();
        }
        if self.comes_from_the_library(id, online::Picked::ToTry) {
            return false;
        }
        let before = self.worn();
        if !self.choose_skin(id) {
            return false;
        }
        self.tried_from.get_or_insert_with(|| Box::new(before));
        true
    }

    fn put_back(&mut self) -> bool {
        self.coming = None;
        let Some(worn) = self.tried_from.take() else {
            return false;
        };
        self.skin = worn.skin;
        self.pair = worn.pair;
        self.picks += 1;
        self.wear();
        true
    }

    /// Puts the theme `id` on to stay, as its tile pressed does, and remembers it as one the
    /// person used. Whether it is a theme.
    pub(super) fn keep_skin(&mut self, id: &str) -> bool {
        if self.comes_from_the_library(id, online::Picked::ToKeep) {
            return false;
        }
        // The theme this one takes over from was in use, so it too is one the person used:
        // the one on before the trying began, when this one was tried on first.
        let mode = self.shown_mode();
        let before = match self.tried_from.take() {
            Some(worn) => worn.tile(mode).to_owned(),
            None => self.tile_in_use().to_owned(),
        };
        if !self.choose_skin(id) {
            return false;
        }
        for used in [before.as_str(), id] {
            self.used.retain(|each| each != used);
            self.used.insert(0, used.to_owned());
        }
        self.used.truncate(USED_MOST);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::appearance::RESET_ACTION;

    /// Settings beside a skins folder holding the person's `own` skins.
    fn settings_in(folder: &std::path::Path, own: &[&str]) -> Settings {
        for name in own {
            let skin = folder.join(skin::FOLDER).join(name);
            std::fs::create_dir_all(&skin).expect("a skin folder");
            std::fs::write(skin.join(skin::FILE), "{}").expect("skin.json");
        }
        Settings::open(&folder.join("settings.json"))
    }

    struct Tiles {
        tiles: Vec<SkinTile>,
        selected: Option<usize>,
        yours: Vec<usize>,
        words: SkinWords,
    }

    fn tiles_of(page: &Page) -> Tiles {
        let Some(Control::Skins {
            tiles,
            selected,
            yours,
            words,
            try_action,
            ..
        }) = page.control(SKIN_ACTION)
        else {
            panic!("the themes' tiles");
        };
        assert_eq!(try_action, TRY_ACTION);
        Tiles {
            tiles: tiles.clone(),
            selected: *selected,
            yours: yours.clone(),
            words: words.clone(),
        }
    }

    fn yours_of(settings: &Settings) -> Vec<String> {
        let shown = tiles_of(&settings.page("en"));
        shown
            .yours
            .iter()
            .map(|index| shown.tiles[*index].id.clone())
            .collect()
    }

    #[test]
    fn the_page_is_the_theme_in_use_then_every_theme_and_nothing_else() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &[]);
        assert!(settings.act(SKIN_ACTION, "kingdom"));
        let page = settings.page("en");
        assert_eq!((page.title.as_str(), &page.summary), ("Appearance", &None));
        assert!(page.back.is_none());
        assert!(matches!(page.action, Some(Control::Theme { .. })));
        assert_eq!(page.sections.len(), 1);
        let themes = &page.sections[0];
        assert!(themes.open && themes.label.is_empty() && themes.action.is_none());
        assert_eq!(themes.rows.len(), 2);
        let Some(Control::InUse { tile }) = &themes.rows[0].lead else {
            panic!("the theme in use");
        };
        assert_eq!(
            (tile.name.as_str(), &*tile.collection),
            ("Kingdom", "Fantasy")
        );
        let beside: Vec<&str> = themes.rows[0]
            .controls
            .iter()
            .map(|control| match control {
                Control::Words { text } => text.as_str(),
                Control::Select { action, .. } => action.as_str(),
                Control::Button { title, .. } => title.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(
            beside,
            ["New theme daily", "appearance.rotate", "Share", "Customize"]
        );
        let shown = tiles_of(&page);
        assert_eq!(shown.tiles.len(), 56);
        assert_eq!(
            shown.selected.map(|index| shown.tiles[index].id.as_str()),
            Some("kingdom")
        );
        assert_eq!(
            shown.words,
            SkinWords {
                search: "Search 56 themes".to_owned(),
                yours: "Yours".to_owned(),
                all: "All".to_owned(),
                add: "From a picture…".to_owned(),
                nothing: "No theme matches “{query}”".to_owned(),
            }
        );
        // No colour, slider or effect is on this view.
        assert!(!page
            .controls()
            .any(|control| matches!(control, Control::Color { .. } | Control::Slider { .. })));
    }

    #[test]
    fn every_shipped_theme_is_found_by_words_about_it() {
        let folder = tempfile::tempdir().expect("folder");
        let settings = settings_in(folder.path(), &[]);
        let shown = tiles_of(&settings.page("en"));
        for tile in &shown.tiles {
            assert!(
                crate::settings::page::find::words(&tile.keywords).len() >= 3,
                "{} says too little about itself: {:?}",
                tile.id,
                tile.keywords
            );
        }
        let index = crate::settings::page::find::Index::of(&shown.tiles);
        let found = |query: &str| -> Vec<&str> {
            index
                .found(0..shown.tiles.len(), query)
                .into_iter()
                .map(|at| shown.tiles[at].id.as_str())
                .collect()
        };
        assert!(
            found("castle").contains(&"kingdom"),
            "{:?}",
            found("castle")
        );
        assert!(found("nord").contains(&"nord"));
        let fantasy = shown
            .tiles
            .iter()
            .filter(|tile| tile.collection == "Fantasy");
        assert!(
            fantasy.clone().count() == 5
                && fantasy
                    .clone()
                    .all(|tile| found("fantasy").contains(&tile.id.as_str())),
            "a collection by its name"
        );
        assert!(found("zzzz").is_empty());
    }

    #[test]
    fn a_theme_changed_by_hand_is_still_the_one_in_use_with_the_way_back_on_its_page() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &[]);
        let way_back = |settings: &Settings| settings.page("en").control(RESET_ACTION).is_some();
        settings.act(VIEW_ACTION, CUSTOMIZE);
        assert!(!way_back(&settings));
        assert!(settings.act("appearance.light.background", "#123456"));
        assert_eq!(settings.light.preset, "northroom");
        assert!(way_back(&settings));
        assert_eq!(settings.page("en").title, "Northroom");
        settings.act(VIEW_ACTION, THEMES);
        let shown = tiles_of(&settings.page("en"));
        let selected = shown.selected.expect("its tile is ringed");
        assert_eq!(shown.tiles[selected].id, "northroom");
    }

    #[test]
    fn customize_shows_the_theme_s_settings_and_the_colours_of_the_mode_shown() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &[]);
        assert!(settings.act(SKIN_ACTION, "kingdom"));
        assert!(!settings.act(VIEW_ACTION, CUSTOMIZE), "no choice changed");
        assert!(settings.is_customizing());
        let page = settings.page("en");
        assert_eq!(page.title, "Kingdom");
        assert_eq!(
            page.back,
            Some(Control::Button {
                action: VIEW_ACTION.to_owned(),
                value: THEMES.to_owned(),
                title: "Themes".to_owned(),
                glyph: Some(Glyph::ArrowLeft),
            })
        );
        assert!(matches!(page.action, Some(Control::Theme { .. })));
        assert!(page.control(SKIN_ACTION).is_none(), "no tiles here");
        let labels: Vec<&str> = page
            .sections
            .iter()
            .map(|section| section.label.as_str())
            .collect();
        // Only a Mac's icon is the app's to change.
        let expected: &[&str] = if cfg!(target_os = "macos") {
            &["", "Text", "", "Light theme"]
        } else {
            &["", "Text", "Light theme"]
        };
        assert_eq!(labels, expected);
        assert!(page.control(super::super::PICTURE_ACTION).is_some());
        assert!(page.control("appearance.light.background").is_some());
        assert!(page.control("appearance.dark.background").is_none());
        settings.showing_dark = true;
        let dark = settings.page("en");
        let last = dark.sections.last().expect("sections");
        assert_eq!(last.label, "Dark theme");
        assert!(dark.control("appearance.dark.background").is_some());
        assert!(dark.control("appearance.light.background").is_none());
        // Neither a view no one named nor the settings file changes the view.
        assert!(!settings.act(VIEW_ACTION, "elsewhere"));
        assert!(settings.is_customizing());
        let written = serde_json::to_value(&settings).expect("json");
        assert!(written.get("customizing").is_none());
        assert!(!settings.act(VIEW_ACTION, THEMES));
        assert!(settings.page("en").control(SKIN_ACTION).is_some());
    }

    #[test]
    fn yours_is_the_theme_in_use_then_those_used_newest_first_then_those_made() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &["Lake.nrskin"]);
        assert_eq!(yours_of(&settings), ["northroom", "Lake.nrskin"]);
        assert!(settings.act(SKIN_ACTION, "nord"));
        assert!(settings.act(SKIN_ACTION, "kingdom"));
        assert!(settings.act(SKIN_ACTION, "nord"));
        assert!(!settings.act(SKIN_ACTION, "no-such-theme"));
        // The one a theme took over from was in use, so it is among those used.
        assert_eq!(settings.used, ["nord", "kingdom", "northroom"]);
        assert_eq!(
            yours_of(&settings),
            ["nord", "kingdom", "northroom", "Lake.nrskin"]
        );
        // One the day's turn puts on is in use, and not one the person put on.
        assert!(settings.choose_skin("matchday"));
        assert_eq!(
            yours_of(&settings),
            ["matchday", "nord", "kingdom", "northroom", "Lake.nrskin"]
        );
        assert_eq!(settings.used, ["nord", "kingdom", "northroom"]);
        // A theme that is gone is no tile; the list keeps the newest few.
        settings.used = vec!["gone".to_owned(), "nord".to_owned()];
        assert_eq!(yours_of(&settings), ["matchday", "nord", "Lake.nrskin"]);
        let ids: Vec<&str> = skin::shipped::ids()
            .chain(super::super::PRESETS.iter().map(|preset| preset.id))
            .collect();
        for id in &ids[..USED_MOST + 6] {
            assert!(settings.act(SKIN_ACTION, id));
        }
        assert_eq!(settings.used.len(), USED_MOST);
        assert_eq!(settings.used[0], ids[USED_MOST + 5]);
        let written = serde_json::to_value(&settings).expect("json");
        assert!(written.get("used").is_none(), "the app's own to remember");
    }

    #[test]
    fn a_theme_tried_on_is_not_one_used_and_escape_puts_back_what_was_on() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &[]);
        assert!(settings.act(SKIN_ACTION, "kingdom"));
        assert!(settings.act(super::super::PICTURE_ACTION, "40"));
        assert!(settings.act("appearance.dark.background", "#123456"));
        let before = (settings.worn(), settings.dark.clone(), settings.changed());
        assert_eq!((before.1.background.as_str(), before.2), ("#123456", 2));
        assert!(settings.act(TRY_ACTION, "nord"));
        assert!(settings.act(TRY_ACTION, "matchday"));
        // The mode may change while themes are tried.
        assert!(settings.act(THEME_ACTION, "1"));
        assert!(!settings.act(TRY_ACTION, "no-such-theme"));
        assert_eq!(settings.skin, "matchday");
        assert_eq!(
            settings.used,
            ["kingdom", "northroom"],
            "trying is not using"
        );
        assert!(settings.act(TRY_ACTION, ""), "escape");
        assert_eq!(
            (settings.worn(), settings.dark.clone(), settings.changed()),
            before,
            "the colours made by hand too"
        );
        assert!(!settings.act(TRY_ACTION, ""), "nothing more to put back");
        // One kept is used, and there is no going back from it.
        assert!(settings.act(TRY_ACTION, "nord"));
        assert!(settings.act(SKIN_ACTION, "nord"));
        assert_eq!(settings.used, ["nord", "kingdom", "northroom"]);
        assert!(!settings.act(TRY_ACTION, ""));
        assert_eq!(settings.skin, "nord");
        // Anything else changed ends the trying: what was changed is not undone.
        assert!(settings.act(TRY_ACTION, "matchday"));
        assert!(settings.act("appearance.light.background", "#654321"));
        assert!(!settings.act(TRY_ACTION, ""));
        assert_eq!(settings.light.background, "#654321");
        // So does the day's turn, and the settings file changed by hand.
        assert!(settings.act(TRY_ACTION, "nord"));
        assert!(settings.act(super::super::rotation::ACTION, "all"));
        assert!(settings.act(TRY_ACTION, "kingdom"));
        assert!(!settings.turn(20_000));
        assert!(settings.turn(20_001));
        assert!(!settings.act(TRY_ACTION, ""));
    }
}
