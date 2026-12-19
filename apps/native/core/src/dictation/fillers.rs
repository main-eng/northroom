//! What a person says while they think of the next word ("uh", "um", "hmm") is left out of
//! what is put in their box (ADR-0022). Nothing else they said is changed: no word is
//! added, swapped or moved, and a word said twice stays said twice.

/// What can end a word that is not part of it.
const AFTER: [char; 9] = [',', '.', '?', '!', ';', ':', '…', '-', '—'];
/// Which of those end a sentence.
const ENDS: [char; 4] = ['.', '?', '!', '…'];

/// Words of English that are words of no other language the model writes. "Um" is a word
/// of German and of Portuguese, so it is left out only where one of these is said too. "Not"
/// is not one: German "Not" (need) is the same word in small letters.
const ENGLISH: [&str; 23] = [
    "the", "and", "you", "that", "this", "with", "what", "which", "there", "they", "your", "from",
    "just", "need", "make", "about", "when", "how", "would", "should", "could", "can", "are",
];

/// What a word is to this rule.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Said {
    Word,
    /// A sound that is a word of no language: "uh", "uhm", "hmm".
    Filler,
    /// "Um", which is a filler in English and a word elsewhere.
    FillerInEnglish,
}

/// A word without what ends it, and what ends it.
fn parted(word: &str) -> (&str, &str) {
    let body = word.trim_end_matches(AFTER);
    (body, &word[body.len()..])
}

/// How many of `letter` begin `letters`, either case.
fn run(letters: &str, letter: char) -> usize {
    letters
        .chars()
        .take_while(|one| one.eq_ignore_ascii_case(&letter))
        .count()
}

/// What `body`, a word without what ends it, is. A filler is some of "u", "h" and "m" in
/// that order, each drawn out as long as it was said: "uh", "uhh", "um", "umm", "uhm",
/// "hm", "hmm".
fn said(body: &str) -> Said {
    // A word all in capitals is a name ("HMM", a kind of model; "UM", a university), not a
    // sound: the model writes a sound with at most its first letter a capital.
    if body.len() > 1 && body.chars().all(|letter| letter.is_ascii_uppercase()) {
        return Said::Word;
    }
    let us = run(body, 'u');
    let hs = run(&body[us..], 'h');
    let ms = run(&body[us + hs..], 'm');
    let whole = us + hs + ms == body.len();
    match (whole, us, hs, ms) {
        (true, 1.., 0, 1..) => Said::FillerInEnglish,
        (true, 1.., 1.., _) | (true, 0, 1.., 1..) => Said::Filler,
        _ => Said::Word,
    }
}

/// Whether any of `words` is English and nothing else.
fn is_english(words: &str) -> bool {
    words
        .split_whitespace()
        .map(|word| parted(word).0.to_lowercase())
        .any(|body| ENGLISH.contains(&body.as_str()))
}

/// `word` with a capital first, when it is a plain word in small letters: the first word
/// of a sentence whose filler was left out.
fn capital(word: &str) -> String {
    let body = parted(word).0;
    let mut letters = word.chars();
    match letters.next() {
        Some(first) if body.chars().all(char::is_lowercase) => {
            first.to_uppercase().chain(letters).collect()
        }
        _ => word.to_owned(),
    }
}

/// The words kept so far, and whether the next one opens a sentence whose first word was a
/// filler.
#[derive(Default)]
struct Kept {
    words: Vec<String>,
    opens: bool,
}

impl Kept {
    /// Whether the word after these begins a sentence.
    fn begins(&self) -> bool {
        self.words.last().is_none_or(|last| last.ends_with(ENDS))
    }

    /// A word that is kept.
    fn word(&mut self, word: &str) {
        let opens = std::mem::take(&mut self.opens);
        self.words.push(if opens {
            capital(word)
        } else {
            word.to_owned()
        });
    }

    /// A filler that ended with `after` is left out. What ended a sentence ends the word
    /// before it; a comma goes with the filler, and takes the comma before it too, since
    /// both were the filler's.
    fn filler(&mut self, after: &str) {
        let ended = after.contains(ENDS);
        self.opens = (self.opens || self.begins()) && !ended;
        let Some(last) = self.words.last_mut().filter(|last| !last.ends_with(ENDS)) else {
            return;
        };
        if ended || after.contains(',') {
            last.truncate(last.trim_end_matches(',').len());
        }
        if ended {
            last.push_str(after);
        }
    }
}

/// `words` as they were said, without the fillers. A sentence that began with one begins
/// with a capital on its next word.
pub fn left_out(words: &str) -> String {
    let fillers: &[Said] = if is_english(words) {
        &[Said::Filler, Said::FillerInEnglish]
    } else {
        &[Said::Filler]
    };
    let mut kept = Kept::default();
    for word in words.split_whitespace() {
        let (body, after) = parted(word);
        if fillers.contains(&said(body)) {
            kept.filler(after);
        } else {
            kept.word(word);
        }
    }
    kept.words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fillers_are_left_out_and_every_other_word_stays() {
        assert_eq!(
            left_out("can you improve our uh text to speech model"),
            "can you improve our text to speech model"
        );
        assert_eq!(
            left_out("I want the best possible uhh thing we can umm do hmm"),
            "I want the best possible thing we can do"
        );
        assert_eq!(
            left_out("that that is what I I said"),
            "that that is what I I said"
        );
        assert_eq!(
            left_out("Uh-huh, the drum and the hum."),
            "Uh-huh, the drum and the hum."
        );
        assert_eq!(left_out(""), "");
    }

    #[test]
    fn a_sentence_that_began_with_one_begins_with_its_next_word() {
        assert_eq!(
            left_out("Um, can you do some research?"),
            "Can you do some research?"
        );
        assert_eq!(
            left_out("It is free. Um but can you check that?"),
            "It is free. But can you check that?"
        );
        assert_eq!(left_out("Uh um so that works"), "So that works");
        // A name with a dot or a capital in it is left as it is written.
        assert_eq!(
            left_out("Um conversation.rs is the file"),
            "conversation.rs is the file"
        );
        assert_eq!(
            left_out("Um iPhone is what you need"),
            "iPhone is what you need"
        );
    }

    #[test]
    fn what_ended_a_filler_goes_with_it_unless_it_ended_the_sentence() {
        assert_eq!(left_out("I want, uh, the best one"), "I want the best one");
        assert_eq!(
            left_out("So um, I think that is it"),
            "So I think that is it"
        );
        assert_eq!(
            left_out("That is the thing, um. And the next"),
            "That is the thing. And the next"
        );
        assert_eq!(left_out("Is that right, uh? Yes."), "Is that right? Yes.");
        assert_eq!(
            left_out("That is it. Um. And the next"),
            "That is it. And the next"
        );
        assert_eq!(
            left_out("I think um... we should not"),
            "I think... we should not"
        );
    }

    #[test]
    fn nothing_but_fillers_is_nothing() {
        assert_eq!(left_out("Uh."), "");
        assert_eq!(
            left_out("Um. Um, that is all you need."),
            "That is all you need."
        );
        assert_eq!(left_out("uh, hmm"), "");
    }

    #[test]
    fn um_stays_where_no_english_is_said_with_it() {
        assert_eq!(
            left_out("Wir treffen uns um fünf Uhr, uh, am Bahnhof."),
            "Wir treffen uns um fünf Uhr am Bahnhof."
        );
        assert_eq!(left_out("Tenho um carro novo."), "Tenho um carro novo.");
        assert_eq!(left_out("Um, okay."), "Um, okay.");
        assert_eq!(
            left_out("Wir machen das zur Not um acht."),
            "Wir machen das zur Not um acht."
        );
    }

    #[test]
    fn a_name_in_capitals_is_a_word_and_stays() {
        assert_eq!(left_out("Fit an HMM to the data"), "Fit an HMM to the data");
        assert_eq!(
            left_out("I applied to UM and the UH campus, uh, last year"),
            "I applied to UM and the UH campus last year"
        );
        assert_eq!(left_out("Uh, that is it"), "That is it");
    }
}
