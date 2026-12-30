//! The themes of the first run: seven moods of eight. One mood shows at a time, at the window's
//! foot, and each is found again as it was left. A mood is a collection of the gallery's, so a
//! theme that comes with the app is here by being shipped, and one more in a mood has to take
//! another's place (`EACH`).

use super::{say, NAME};
use crate::skin::shipped;
use crate::skin::title::Title;
use crate::strings::{key, Key as Words};
use std::ops::Range;

/// The app's own plain colours: the first of the quiet ones.
pub(super) const PLAIN: &str = "northroom";
/// How many themes a mood has: what stands in one row at a size worth looking at.
pub const EACH: usize = 8;

/// The moods in the order they show. The app opens on the first theme of the first.
const MOODS: [Words; 7] = [
    key::APPEARANCE_COLLECTION_COZY,
    key::APPEARANCE_COLLECTION_NATURE,
    key::APPEARANCE_COLLECTION_FANTASY,
    key::APPEARANCE_COLLECTION_HEROES,
    key::APPEARANCE_COLLECTION_GAMES,
    key::APPEARANCE_COLLECTION_FUTURE,
    key::APPEARANCE_COLLECTION_QUIET,
];

/// A theme to pick.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub title: Title,
    /// Its mood's place among them.
    mood: usize,
}

/// All of them, a mood after the other, and the one that is on.
#[derive(Default)]
pub struct Themes {
    all: Vec<Theme>,
    on: usize,
    /// The one each mood shows as the person comes to it: the last that was on there, or its first.
    left: Vec<usize>,
}

impl Themes {
    /// Begins on `worn`, for a person who chose one before, or on the first.
    pub(super) fn begin(worn: &str) -> Self {
        let theme = |id: &str, name: &str, title: &Title, mood| Theme {
            id: id.to_owned(),
            name: name.to_owned(),
            title: title.clone(),
            mood,
        };
        let mut all = Vec::new();
        for (mood, words) in MOODS.into_iter().enumerate() {
            if words == key::APPEARANCE_COLLECTION_QUIET {
                all.push(theme(PLAIN, NAME, &Title::default(), mood));
            }
            let of_it = shipped::titles().filter(|(id, ..)| shipped::collection(id) == Some(words));
            all.extend(of_it.map(|(id, name, title)| theme(id, name, title, mood)));
        }
        let first = |mood| all.iter().position(|theme: &Theme| theme.mood == mood);
        let left = (0..MOODS.len()).map(|mood| first(mood).unwrap_or(0));
        let left = left.collect();
        // The plain one is on for everyone who never chose.
        let chosen = |theme: &Theme| theme.id == worn && worn != PLAIN;
        let on = all.iter().position(chosen).unwrap_or(0);
        let mut themes = Self { all, on: 0, left };
        themes.wear(on);
        themes
    }

    pub fn all(&self) -> &[Theme] {
        &self.all
    }

    /// The one that is on, by its place among them all.
    pub fn on(&self) -> usize {
        self.on
    }

    pub fn worn(&self) -> Option<&Theme> {
        self.all.get(self.on)
    }

    pub fn mood(&self) -> usize {
        self.worn().map_or(0, |theme| theme.mood)
    }

    /// Those in sight, by their places: the ones of the mood that is on.
    pub fn in_sight(&self) -> Range<usize> {
        let mood = self.mood();
        let from = self.all.partition_point(|theme| theme.mood < mood);
        from..self.all.partition_point(|theme| theme.mood <= mood)
    }

    pub(super) fn wear(&mut self, theme: usize) {
        self.on = theme;
        let mood = self.mood();
        if let Some(left) = self.left.get_mut(mood) {
            *left = theme;
        }
    }

    /// The theme `mood` shows as the person comes to it.
    pub(super) fn left_in(&self, mood: usize) -> Option<usize> {
        self.left.get(mood).copied()
    }

    /// The next one, whatever its mood, or the one before; after the last comes the first.
    pub(super) fn beside(&self, next: bool) -> usize {
        turned(self.on, self.all.len(), next)
    }

    /// The next mood, or the one before.
    pub(super) fn mood_beside(&self, next: bool) -> usize {
        turned(self.mood(), MOODS.len(), next)
    }

    /// What the moods are called, and which of them is on.
    pub(super) fn moods(&self) -> Vec<(String, bool)> {
        let on = self.mood();
        let named = MOODS.into_iter().enumerate();
        named
            .map(|(at, words)| (say(words).to_owned(), at == on))
            .collect()
    }
}

/// One on from `at` in a ring of `count`, or one back.
fn turned(at: usize, count: usize, next: bool) -> usize {
    let count = count.max(1);
    (at + if next { 1 } else { count - 1 }) % count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn on(themes: &Themes) -> &str {
        &themes.worn().expect("a theme").id
    }

    #[test]
    fn every_mood_has_a_row_of_themes_and_every_theme_a_mood() {
        let mut themes = Themes::begin("");
        assert_eq!(on(&themes), "glasshouse");
        // Those shipped, and the plain one.
        assert_eq!(themes.all().len(), shipped::ids().count() + 1);
        assert_eq!(themes.all().len(), MOODS.len() * EACH);
        for mood in 0..MOODS.len() {
            themes.wear(themes.left_in(mood).expect("its first"));
            assert_eq!(themes.mood(), mood);
            assert_eq!(themes.in_sight(), mood * EACH..(mood + 1) * EACH);
            assert_eq!(themes.on(), themes.in_sight().start);
        }
        assert_eq!(on(&themes), PLAIN, "the first of the quiet ones");
        let names: HashSet<_> = themes.all().iter().map(|theme| &theme.name).collect();
        assert_eq!(names.len(), themes.all().len());
    }

    /// Every theme with a painting says how its name stands in it, and none so near that it leaves
    /// its place as the pointer moves.
    #[test]
    fn every_painting_has_a_place_for_its_name() {
        let themes = Themes::begin("");
        for theme in themes.all().iter().filter(|theme| theme.id != PLAIN) {
            assert!(!theme.title.is_default(), "{}", theme.id);
            assert!(theme.title.from < theme.title.to, "{}", theme.id);
            assert!(theme.title.depth <= 1.1, "{}", theme.id);
        }
    }

    #[test]
    fn a_person_who_chose_one_before_begins_on_it_in_its_own_mood() {
        let themes = Themes::begin("ronin");
        assert_eq!(on(&themes), "ronin");
        let heroes = themes.moods().into_iter().find(|(_, on)| *on);
        assert_eq!(heroes, Some(("Heroes".to_owned(), true)));
        assert!(themes.in_sight().contains(&themes.on()));
        // The plain one is what everyone has who never chose, and a picture of theirs is not here.
        for other in [PLAIN, "mine.png"] {
            assert_eq!(on(&Themes::begin(other)), "glasshouse");
        }
    }

    #[test]
    fn one_after_the_other_goes_through_them_all_and_round() {
        let mut themes = Themes::begin("");
        let mut seen = HashSet::new();
        for _ in 0..themes.all().len() {
            seen.insert(on(&themes).to_owned());
            assert!(themes.in_sight().contains(&themes.on()));
            themes.wear(themes.beside(true));
        }
        assert_eq!(seen.len(), themes.all().len());
        assert_eq!(on(&themes), "glasshouse");
        themes.wear(themes.beside(false));
        assert_eq!(themes.mood(), MOODS.len() - 1);
    }

    #[test]
    fn a_mood_is_found_again_as_it_was_left() {
        let mut themes = Themes::begin("");
        themes.wear(3);
        let nature = themes.mood_beside(true);
        themes.wear(themes.left_in(nature).expect("a mood"));
        assert_eq!(on(&themes), "aurora-bay");
        assert_eq!(themes.left_in(themes.mood_beside(false)), Some(3));
    }
}
