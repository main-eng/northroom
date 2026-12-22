//! A new theme each day (ADR-0027). The person lets the tiles of the collection in use, or of
//! every collection, take turns: once a day the next one is put on, as a tile pressed in
//! Settings would be. The day decides the theme, so nothing but the day of the last turn is
//! remembered, and that by the app (`Settings::rotated`), not in the settings file.

use super::{collection_of, Settings, PRESET_SELECT_WIDTH};
use crate::settings::page::{Choice, Control, Row};
use crate::skin::{self, Skin};
use crate::strings::{self, key};
use serde::{Deserialize, Serialize};

/// Which tiles take turns: `appearance.rotate` in the settings file, left out when off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rotate {
    /// The collection of the theme in use. A theme picked by hand from another collection
    /// takes the turns there with it.
    Collection,
    /// Every tile of the gallery: the illustrated themes, the colour presets and the person's own.
    All,
    /// Also what a name this version does not know reads as, one a later version wrote, so
    /// the rest of the appearance is still read.
    #[default]
    #[serde(other)]
    Off,
}

impl Rotate {
    /// The row's choices, in its order.
    const EVERY: [Self; 3] = [Self::Off, Self::Collection, Self::All];

    pub(super) fn is_off(&self) -> bool {
        *self == Self::Off
    }

    /// Its name in the settings file, which is also its choice's id in the row.
    fn id(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Collection => "collection",
            Self::All => "all",
        }
    }

    fn named(id: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|rotate| rotate.id() == id)
    }
}

/// The New theme daily row's control (`Settings::act`): a `Rotate` as the file names it.
pub const ACTION: &str = "appearance.rotate";

/// A day starts at four in the morning, so the look does not change on someone still working
/// at midnight.
const DAY_STARTS_AT_HOUR: i64 = 4;
const SECONDS_IN_AN_HOUR: i64 = 3600;

/// The day the moment `seconds` after 1970 falls on where the person is, counted from 1970.
pub fn day_at(seconds: i64) -> Option<i64> {
    let local = crate::list::local(seconds - DAY_STARTS_AT_HOUR * SECONDS_IN_AN_HOUR)?;
    Some(crate::calendar::days_from_civil(
        local.year.into(),
        local.month as i64 + 1,
        local.day.into(),
    ))
}

/// The order `count` tiles are shown in on their `round`th time round: each once, shuffled
/// anew every round (Fisher–Yates over SplitMix64, seeded by the round alone).
fn order(count: usize, round: i64) -> Vec<usize> {
    let mut state = round as u64;
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    };
    let mut order: Vec<usize> = (0..count).collect();
    for last in (1..count).rev() {
        let other = (next() % (last as u64 + 1)) as usize;
        order.swap(last, other);
    }
    order
}

/// The tile of `pool` whose turn `day` is: every tile shows once before any shows again. The
/// one already `on` gives its turn to the next, so a day never passes without a change; none
/// when the pool holds nothing else.
pub fn pick<'a>(pool: &[&'a str], day: i64, on: &str) -> Option<&'a str> {
    if pool.is_empty() {
        return None;
    }
    let count = pool.len() as i64;
    let order = order(pool.len(), day.div_euclid(count));
    let turn = day.rem_euclid(count) as usize;
    [turn, (turn + 1) % pool.len()]
        .into_iter()
        .map(|at| pool[order[at]])
        .find(|id| *id != on)
}

impl Settings {
    /// The tile in use: the skin, or with none on, the preset of the theme shown.
    pub(super) fn tile_in_use(&self) -> &str {
        match self.skin.as_str() {
            "" if self.showing_dark => &self.dark.preset,
            "" => &self.light.preset,
            chosen => chosen,
        }
    }

    /// The collection the tile in use is of, among `skins`; colours made by hand are colours.
    fn collection_in_use(&self, skins: &[Skin]) -> strings::Key {
        let in_use = self.tile_in_use();
        skins
            .iter()
            .find(|each| each.id == in_use)
            .map_or(key::APPEARANCE_COLLECTION_COLORS, collection_of)
    }

    /// The row under the tiles: off, the collection in use by its name, or every theme.
    pub(super) fn rotation_row(&self, skins: &[Skin], language: &str) -> Row {
        let say = |key| strings::text(language, key);
        let choices = Rotate::EVERY
            .into_iter()
            .map(|rotate| Choice {
                id: rotate.id().to_owned(),
                name: say(match rotate {
                    Rotate::Off => key::APPEARANCE_SOUNDS_OFF,
                    Rotate::Collection => self.collection_in_use(skins),
                    Rotate::All => key::APPEARANCE_ROTATE_ALL,
                })
                .to_owned(),
                swatch: None,
            })
            .collect();
        Row::new(say(key::APPEARANCE_ROTATE)).with(Control::select(
            ACTION,
            true,
            choices,
            self.rotate.id(),
            PRESET_SELECT_WIDTH,
        ))
    }

    /// The row's choice, by its id (`Rotate::id`). Whether it changed.
    pub(super) fn choose_rotation(&mut self, value: &str) -> bool {
        Rotate::named(value).is_some_and(|rotate| self.rotate_as(rotate))
    }

    /// Lets the tiles `rotate` names take turns. One turned on today keeps today's theme: the
    /// first change comes with the next day. Whether it changed.
    pub(super) fn rotate_as(&mut self, rotate: Rotate) -> bool {
        if self.rotate == rotate {
            return false;
        }
        if self.rotate.is_off() {
            self.rotated = None;
        }
        self.rotate = rotate;
        true
    }

    /// Whether the theme changes with the day.
    pub fn rotates(&self) -> bool {
        !self.rotate.is_off()
    }

    /// The tiles that take turns, in the gallery's order.
    fn pool<'a>(&self, skins: &'a [Skin]) -> Vec<&'a str> {
        let within = match self.rotate {
            Rotate::Off => return Vec::new(),
            Rotate::Collection => Some(self.collection_in_use(skins)),
            Rotate::All => None,
        };
        skins
            .iter()
            .filter(|each| within.is_none_or(|within| collection_of(each) == within))
            .map(|each| each.id.as_str())
            .collect()
    }

    /// It is `today` (`day_at`): on the first look at a new day the theme whose turn it is
    /// is put on, both modes together, as its tile would. A theme picked by hand stays for the
    /// rest of its day. Whether the theme changed; `rotated` says which day was last seen.
    pub fn turn(&mut self, today: i64) -> bool {
        if self.rotate.is_off() {
            self.rotated = None;
            return false;
        }
        if self.rotated.replace(today).is_none_or(|seen| seen == today) {
            return false;
        }
        let skins = skin::list(self.skins_folder().as_deref(), "en");
        let Some(next) = pick(&self.pool(&skins), today, self.tile_in_use()).map(str::to_owned)
        else {
            return false;
        };
        self.choose_skin(&next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_tile_has_its_day_before_any_has_a_second() {
        let pool: Vec<String> = (0..16).map(|at| format!("tile-{at}")).collect();
        let pool: Vec<&str> = pool.iter().map(String::as_str).collect();
        // Days 20,000 to 20,015 are one round of sixteen: 20,000 is a multiple of 16.
        let round: Vec<&str> = (20_000..20_016)
            .map(|day| pick(&pool, day, "").expect("a tile"))
            .collect();
        assert_eq!(round.iter().collect::<HashSet<_>>().len(), 16);
        let after: Vec<&str> = (20_016..20_032)
            .map(|day| pick(&pool, day, "").expect("a tile"))
            .collect();
        assert_eq!(after.iter().collect::<HashSet<_>>().len(), 16);
        assert_ne!(round, after, "each round is shuffled anew");
        assert_eq!(
            pick(&pool, 20_003, ""),
            pick(&pool, 20_003, ""),
            "the day alone decides"
        );
        // A day before 1970 is a day like any other.
        assert!(pick(&pool, -3, "").is_some());
    }

    #[test]
    fn the_theme_already_on_gives_its_turn_to_the_next() {
        let pool = ["a", "b", "c"];
        for day in 0..30 {
            let due = pick(&pool, day, "").expect("a tile");
            let instead = pick(&pool, day, due).expect("another");
            assert_ne!(instead, due);
            assert!(pool.contains(&instead));
        }
        assert_eq!(pick(&["a"], 7, ""), Some("a"));
        assert_eq!(pick(&["a"], 7, "a"), None, "nothing else to put on");
        assert_eq!(pick(&[], 7, "a"), None);
    }

    /// Settings beside a skins folder holding the person's `own` skins.
    fn settings_in(folder: &std::path::Path, own: &[&str]) -> Settings {
        for name in own {
            let skin = folder.join(skin::FOLDER).join(name);
            std::fs::create_dir_all(&skin).expect("a skin folder");
            std::fs::write(skin.join(skin::FILE), "{}").expect("skin.json");
        }
        Settings::open(&folder.join("settings.json"))
    }

    fn rotation_choices(settings: &Settings) -> (Vec<String>, usize) {
        let page = settings.page("en");
        let row = page.sections[0]
            .rows
            .iter()
            .find(|row| row.label == "New theme daily")
            .expect("the row");
        let Control::Select {
            choices, selected, ..
        } = &row.controls[0]
        else {
            panic!("a dropdown");
        };
        (
            choices.iter().map(|choice| choice.name.clone()).collect(),
            *selected,
        )
    }

    #[test]
    fn the_row_names_the_collection_in_use_and_keeps_only_a_choice_that_is_on() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &[]);
        assert_eq!(
            rotation_choices(&settings),
            (vec!["Off".into(), "Colors".into(), "All themes".into()], 0)
        );
        let written = serde_json::to_value(&settings).expect("json");
        assert!(written.get("rotate").is_none(), "off is not written");
        for rotate in Rotate::EVERY {
            let written = serde_json::to_value(rotate).expect("json");
            assert_eq!(written, rotate.id(), "the file's name is the choice's id");
            assert_eq!(Rotate::named(rotate.id()), Some(rotate));
        }
        let later: Settings =
            serde_json::from_str(r#"{ "skin": "nord", "rotate": "favourites" }"#).expect("read");
        assert_eq!(
            (later.skin.as_str(), later.rotate),
            ("nord", Rotate::Off),
            "a later version's choice reads as off and loses nothing else"
        );
        assert!(settings.choose_skin("kingdom"));
        assert!(settings.act(ACTION, "collection"));
        assert!(!settings.act(ACTION, "collection"), "already so");
        assert!(!settings.act(ACTION, "weekly"));
        assert_eq!(
            rotation_choices(&settings),
            (vec!["Off".into(), "Fantasy".into(), "All themes".into()], 1)
        );
        settings.save().expect("save");
        let again = Settings::open(&folder.path().join("settings.json"));
        assert_eq!(again.rotate, Rotate::Collection);
        assert_eq!(again.rotated, None, "the day seen is the app's to remember");
    }

    #[test]
    fn a_collection_takes_turns_a_day_at_a_time_and_stays_in_itself() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &[]);
        assert!(settings.choose_skin("kingdom"));
        assert!(!settings.turn(20_000), "nothing rotates");
        assert_eq!(settings.rotated, None);
        assert!(settings.act(ACTION, "collection"));
        assert!(
            !settings.turn(20_000),
            "the day it is turned on keeps its theme"
        );
        assert_eq!(
            (settings.skin.as_str(), settings.rotated),
            ("kingdom", Some(20_000))
        );
        assert!(!settings.turn(20_000), "one turn a day");
        let fantasy = skin::shipped::collection("kingdom");
        let mut shown = HashSet::from(["kingdom".to_owned()]);
        for day in 20_001..20_016 {
            let before = settings.skin.clone();
            assert!(settings.turn(day), "day {day}");
            assert_ne!(settings.skin, before, "day {day}");
            assert_eq!(skin::shipped::collection(&settings.skin), fantasy);
            assert_eq!(settings.light.preset, settings.skin, "both modes together");
            assert_eq!(settings.dark.preset, settings.skin);
            shown.insert(settings.skin.clone());
        }
        assert!(shown.len() >= 15, "sixteen days show nearly all sixteen");
        // A week away is one change, to the theme of the day the person comes back on.
        let mut away = settings.clone();
        assert!(away.turn(20_023));
        assert_eq!(away.rotated, Some(20_023));
    }

    #[test]
    fn a_theme_picked_by_hand_stays_for_its_day_and_takes_the_turns_to_its_collection() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &[]);
        assert!(settings.choose_skin("kingdom"));
        assert!(settings.act(ACTION, "collection"));
        assert!(!settings.turn(20_000));
        assert!(settings.turn(20_001));
        assert!(settings.act(super::super::SKIN_ACTION, "matchday"));
        assert!(!settings.turn(20_001), "picked today, kept today");
        assert_eq!(settings.skin, "matchday");
        assert!(settings.turn(20_002));
        assert_eq!(
            skin::shipped::collection(&settings.skin),
            skin::shipped::collection("matchday"),
            "the turns followed it to Sports"
        );
        // Turned off, the theme stays, and turned on again another day it starts from that day.
        let kept = settings.skin.clone();
        assert!(settings.act(ACTION, "off"));
        assert!(!settings.turn(20_005));
        assert_eq!(
            (settings.skin.as_str(), settings.rotated),
            (kept.as_str(), None)
        );
        assert!(settings.act(ACTION, "all"));
        assert!(!settings.turn(20_009));
        assert!(settings.turn(20_010));
    }

    #[test]
    fn every_theme_takes_turns_the_person_s_own_among_them_and_a_lone_one_stays() {
        let folder = tempfile::tempdir().expect("folder");
        let mut settings = settings_in(folder.path(), &["Ink.nrskin", "Lake.nrskin"]);
        assert!(settings.choose_skin("Ink.nrskin"));
        assert_eq!(rotation_choices(&settings).0[1], "Yours");
        assert!(settings.act(ACTION, "collection"));
        assert!(!settings.turn(20_000));
        assert!(settings.turn(20_001));
        assert_eq!(
            settings.skin, "Lake.nrskin",
            "the only other of the person's"
        );
        assert!(settings.turn(20_002));
        assert_eq!(settings.skin, "Ink.nrskin");
        std::fs::remove_dir_all(folder.path().join(skin::FOLDER).join("Lake.nrskin"))
            .expect("removed");
        assert!(!settings.turn(20_003), "nothing else to put on");
        assert_eq!(
            (settings.skin.as_str(), settings.rotated),
            ("Ink.nrskin", Some(20_003))
        );
        assert!(settings.act(ACTION, "all"));
        let skins = skin::list(settings.skins_folder().as_deref(), "en");
        let pool = settings.pool(&skins);
        assert_eq!(pool.len(), skins.len());
        assert!(
            pool.contains(&"Ink.nrskin") && pool.contains(&"nord") && pool.contains(&"kingdom")
        );
    }

    #[test]
    fn the_settings_file_turns_the_daily_theme_on_and_off() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("settings.json");
        let mut settings = settings_in(folder.path(), &[]);
        assert!(settings.choose_skin("nord"));
        std::fs::write(
            &file,
            r#"{ "appearance": { "skin": "nord", "rotate": "all" } }"#,
        )
        .expect("written by hand");
        assert!(settings.adopt(Settings::read(&file).expect("read")));
        assert_eq!((settings.rotate, settings.rotated), (Rotate::All, None));
        assert!(!settings.turn(20_000));
        assert!(settings.turn(20_001));
        let on = settings.skin.clone();
        settings.save().expect("save");
        assert!(
            !settings.adopt(Settings::read(&file).expect("read")),
            "its own save changes nothing"
        );
        assert_eq!(
            (settings.skin.as_str(), settings.rotated),
            (on.as_str(), Some(20_001))
        );
    }

    #[test]
    fn a_day_starts_at_four_in_the_morning_where_the_person_is() {
        // Whatever the zone, four hours on is never an earlier day, and a whole day on is the next.
        let noon = 1_797_854_400;
        let today = day_at(noon).expect("a day");
        assert_eq!(day_at(noon + 86_400), Some(today + 1));
        let midnight = (0..86_400)
            .step_by(900)
            .map(|past| noon + past)
            .find(|at| crate::list::local(*at).is_some_and(|local| local.hour == 0))
            .expect("a midnight within a day");
        assert_eq!(
            day_at(midnight),
            day_at(midnight - 3600),
            "midnight is still the day before"
        );
        assert_eq!(
            day_at(midnight + 5 * 3600),
            day_at(midnight).map(|day| day + 1)
        );
    }
}
