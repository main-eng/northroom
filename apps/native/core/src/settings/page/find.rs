//! Finding a theme by what is typed (ADR-0027). A tile is found when every word typed starts a
//! word of its name, its collection or its keywords: "rain win" finds Rainy Window, "castle"
//! finds every theme whose keywords say castle. Letters are compared without their case or
//! their accents, so "rose" finds Rosé Pine.
//!
//! The words of every tile are read once (`Index::of`), and a search reads only those: the
//! list a person types against is the one already on the computer.

use super::SkinTile;

/// `letter` in lower case and without its accent, as a search compares it.
fn plain(letter: char) -> impl Iterator<Item = char> {
    let bare = match letter {
        'à'..='å' | 'À'..='Å' | 'ā' | 'Ā' => 'a',
        'ç' | 'Ç' | 'č' | 'Č' => 'c',
        'è'..='ë' | 'È'..='Ë' | 'ē' | 'Ē' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' | 'ī' | 'Ī' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'Ø' | 'ō' | 'Ō' => 'o',
        'š' | 'Š' => 's',
        'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'Ū' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        'ž' | 'Ž' => 'z',
        other => other,
    };
    bare.to_lowercase()
}

/// The words of `text` as a search compares them: runs of letters and digits.
pub fn words(text: &str) -> Vec<String> {
    let folded: String = text.chars().flat_map(plain).collect();
    folded
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Every tile's words, in the tiles' order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index(Vec<Vec<String>>);

impl Index {
    pub fn of(tiles: &[SkinTile]) -> Self {
        Self(
            tiles
                .iter()
                .map(|tile| {
                    let mut said = words(&tile.name);
                    said.extend(words(&tile.collection));
                    said.extend(words(&tile.keywords));
                    said
                })
                .collect(),
        )
    }

    /// Whether tile `index` has a word starting with each of `typed` (`words` of the search).
    pub fn has(&self, index: usize, typed: &[String]) -> bool {
        self.0.get(index).is_some_and(|said| {
            typed
                .iter()
                .all(|start| said.iter().any(|word| word.starts_with(start.as_str())))
        })
    }

    /// Those of `among` that `query` finds, in their order; all of them for an empty query.
    pub fn found(&self, among: impl Iterator<Item = usize>, query: &str) -> Vec<usize> {
        let typed = words(query);
        among.filter(|index| self.has(*index, &typed)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(name: &str, collection: &'static str, keywords: &str) -> SkinTile {
        SkinTile {
            collection: collection.into(),
            id: name.to_lowercase(),
            name: name.to_owned(),
            keywords: keywords.to_owned(),
            background: String::new(),
            foreground: String::new(),
            accent: String::new(),
            cta: String::new(),
            needs_you: String::new(),
            terminal: Default::default(),
            picture: None,
            strength: 0.0,
            glass: crate::skin::glass::Glass::PLAIN,
            coming: false,
        }
    }

    #[test]
    fn every_word_typed_must_start_a_word_of_the_tile() {
        let tiles = [
            tile("Kingdom", "Fantasy", "a castle reached by a stone bridge"),
            tile("Rainy Window", "Cozy", "rain glass evening"),
            tile("Rosé Pine", "Colors", "soho muted rose"),
            tile("Location", "Travel", ""),
        ];
        let index = Index::of(&tiles);
        let found = |query: &str| index.found(0..tiles.len(), query);
        assert_eq!(found(""), [0, 1, 2, 3], "nothing typed finds everything");
        assert_eq!(found("castle"), [0], "a keyword");
        assert_eq!(found("FANT"), [0], "a collection, whatever the case");
        assert_eq!(found("rain win"), [1], "each word typed");
        assert_eq!(found("win rain"), [1], "in any order");
        assert_eq!(found("rain castle"), [] as [usize; 0]);
        assert_eq!(found("rose"), [2], "without the accent");
        assert_eq!(found("rosé"), [2], "and with it");
        assert_eq!(found("cat"), [] as [usize; 0], "only the start of a word");
        assert_eq!(found("  ,  "), [0, 1, 2, 3], "no word typed");
        assert_eq!(
            index.found([3, 1].into_iter(), "r"),
            [1],
            "only among those"
        );
        assert!(!index.has(9, &[]), "no such tile");
    }

    #[test]
    fn words_are_runs_of_letters_and_digits() {
        assert_eq!(words("SynthWave ’84"), ["synthwave", "84"]);
        assert_eq!(words("Lo-fi Study"), ["lo", "fi", "study"]);
        assert_eq!(words("Åre Škoda"), ["are", "skoda"]);
    }
}
