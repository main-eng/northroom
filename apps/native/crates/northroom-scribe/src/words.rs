//! The model's pieces of words, and the words they spell. The model answers with numbers,
//! each a piece in its vocabulary: a whole short word, part of a longer one, or a mark, with
//! `▁` where a word begins.

/// The model's vocabulary: each piece by its number, and the number that means nothing was
/// said in a step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vocabulary {
    pieces: Vec<String>,
    pub blank: usize,
}

/// Where a word begins in a piece.
const WORD_BEGINS: char = '\u{2581}';
/// The piece that means nothing was said.
const BLANK: &str = "<blk>";

impl Vocabulary {
    /// The vocabulary `listed` holds, a `piece number` a line. `None` when it lists no blank.
    pub fn read(listed: &str) -> Option<Vocabulary> {
        let mut pieces: Vec<String> = Vec::new();
        let mut blank = None;
        for line in listed.lines() {
            let Some((piece, number)) = line.trim_end().rsplit_once(' ') else {
                continue;
            };
            let Ok(number) = number.parse::<usize>() else {
                continue;
            };
            if piece == BLANK {
                blank = Some(number);
            }
            if pieces.len() <= number {
                pieces.resize(number + 1, String::new());
            }
            pieces[number] = piece.replace(WORD_BEGINS, " ");
        }
        Some(Vocabulary {
            pieces,
            blank: blank?,
        })
    }

    /// How many pieces there are, the blank among them.
    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The words the pieces numbered `said` spell, in order.
    pub fn spells(&self, said: &[usize]) -> String {
        let joined: String = said
            .iter()
            .filter_map(|number| self.pieces.get(*number))
            .map(String::as_str)
            .collect();
        spaced(&joined)
    }
}

/// `joined` with its spaces put right: one before each word, none at the start, and none
/// before a mark or at the end, where a piece that begins a word left one.
fn spaced(joined: &str) -> String {
    let mut words = String::with_capacity(joined.len());
    let mut letters = joined.chars().peekable();
    while let Some(letter) = letters.next() {
        if !letter.is_whitespace() {
            words.push(letter);
            continue;
        }
        let before_a_word = letters
            .peek()
            .is_some_and(|next| next.is_alphanumeric() || *next == '_');
        if before_a_word && !words.is_empty() {
            words.push(' ');
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocabulary() -> Vocabulary {
        Vocabulary::read(
            "<unk> 0\n\u{2581}Yes 1\n, 2\n\u{2581}make 3\n\u{2581}it 4\n\u{2581}re 5\nmember 6\n. 7\n\u{2581} 8\n21 9\n<blk> 10\n",
        )
        .expect("a vocabulary")
    }

    #[test]
    fn pieces_spell_words_with_one_space_between_and_none_before_a_mark() {
        let vocabulary = vocabulary();
        assert_eq!((vocabulary.len(), vocabulary.blank), (11, 10));
        assert_eq!(
            vocabulary.spells(&[1, 2, 3, 4, 5, 6, 7]),
            "Yes, make it remember."
        );
        // A space of its own before a number, and a number no piece has, which is skipped.
        assert_eq!(vocabulary.spells(&[3, 8, 9, 99, 7]), "make 21.");
        assert_eq!(vocabulary.spells(&[]), "");
    }

    #[test]
    fn a_list_with_no_blank_is_no_vocabulary() {
        assert_eq!(Vocabulary::read("a 0\nb 1\n"), None);
        // A piece that is a space reads, and a line that is no piece is skipped.
        let read = Vocabulary::read("  0\nnonsense\n<blk> 1\n").expect("a vocabulary");
        assert_eq!((read.len(), read.blank), (2, 1));
    }

    #[test]
    fn spaces_are_put_right() {
        assert_eq!(spaced(" Open the side bar ."), "Open the side bar.");
        assert_eq!(spaced(" a  b "), "a b");
        assert_eq!(spaced(" don't"), "don't");
        assert_eq!(spaced(""), "");
    }
}
