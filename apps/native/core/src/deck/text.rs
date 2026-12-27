//! A page's text for selecting and copying: which glyph a point picks, and how a run of glyphs
//! reads as text, with spaces where words part and line breaks where lines do.

use crate::geometry::Rect;

/// How what begins a line reads after the line before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Begins {
    /// On a line of its own.
    #[default]
    Apart,
    /// As the next word: the line before had no room left.
    Word,
    /// As the rest of the word the line before ended in, which had no room left.
    InsideWord,
}

/// A glyph as a view shows it: its text and its box in view points.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub text: String,
    pub frame: Rect,
    /// How it reads when it begins a line.
    pub begins: Begins,
}

fn middle(frame: &Rect) -> (f64, f64) {
    (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0)
}

/// Whether glyph `b` sits on the same line as `a`: its middle within `a`'s height.
fn same_line(a: &Rect, b: &Rect) -> bool {
    let (_, y) = middle(b);
    y >= a.y && y <= a.y + a.height
}

/// The glyph a point picks: the one under it, else the nearest on its line, else the nearest.
pub fn glyph_at(glyphs: &[Glyph], (x, y): (f64, f64)) -> Option<usize> {
    if let Some(under) = glyphs.iter().position(|glyph| {
        let frame = &glyph.frame;
        x >= frame.x && x <= frame.x + frame.width && y >= frame.y && y <= frame.y + frame.height
    }) {
        return Some(under);
    }
    let distance = |glyph: &Glyph| {
        let (gx, gy) = middle(&glyph.frame);
        let on_line = y >= glyph.frame.y && y <= glyph.frame.y + glyph.frame.height;
        // A glyph on the pointer's line wins over any off it.
        let line_weight = if on_line { 0.0 } else { 1e6 };
        line_weight + (gx - x).powi(2) + (gy - y).powi(2)
    };
    (0..glyphs.len()).min_by(|&a, &b| distance(&glyphs[a]).total_cmp(&distance(&glyphs[b])))
}

/// What reads between glyph `before` and the one after it: a line break where that starts a new
/// line (a space, or nothing inside a word, where the line was broken only to fit) and a space where it stands apart by a
/// fifth of its height, unless one of them is already a space.
fn between(before: &Glyph, glyph: &Glyph) -> Option<char> {
    let on_line = same_line(&before.frame, &glyph.frame);
    match glyph.begins {
        Begins::Apart if !on_line => return Some('\n'),
        Begins::InsideWord if !on_line => return None,
        Begins::Apart | Begins::Word | Begins::InsideWord => {}
    }
    let gap = glyph.frame.x - (before.frame.x + before.frame.width);
    let apart = !on_line || gap > glyph.frame.height * 0.2;
    let spaced = before.text.ends_with(' ') || glyph.text.starts_with(' ');
    (apart && !spaced).then_some(' ')
}

/// Glyphs as they read, character by character, each with the glyph it came from; what reads
/// `between` two belongs to neither.
fn reading(glyphs: &[Glyph]) -> Vec<(char, Option<usize>)> {
    let mut out = Vec::new();
    let mut previous: Option<&Glyph> = None;
    for (index, glyph) in glyphs.iter().enumerate() {
        let read = previous.and_then(|before| between(before, glyph));
        out.extend(read.map(|character| (character, None)));
        out.extend(glyph.text.chars().map(|character| (character, Some(index))));
        previous = Some(glyph);
    }
    out
}

/// Glyphs `from` to `to` (either order, both included) as text (`reading`).
pub fn text_between(glyphs: &[Glyph], from: usize, to: usize) -> String {
    let (first, last) = (
        from.min(to),
        from.max(to).min(glyphs.len().saturating_sub(1)),
    );
    let slice = glyphs.get(first..=last).unwrap_or(&[]);
    reading(slice)
        .into_iter()
        .map(|(character, _)| character)
        .collect()
}

/// The word glyph `at` is in, by its first and last glyph: `None` on a sign or a blank. A word
/// broken to fit its line is one word, and an apostrophe inside a word is part of it.
pub fn word_around(glyphs: &[Glyph], at: usize) -> Option<(usize, usize)> {
    let read = reading(glyphs);
    let letter = |index: usize| read.get(index).is_some_and(|(it, _)| it.is_alphanumeric());
    let in_word = |index: usize| {
        let joins = |it: char| matches!(it, '\'' | '’' | '_');
        let joined = read.get(index).is_some_and(|(it, _)| joins(*it));
        letter(index) || (joined && index > 0 && letter(index - 1) && letter(index + 1))
    };
    let under = read.iter().position(|(_, owner)| *owner == Some(at))?;
    if !in_word(under) {
        return None;
    }
    let first = (0..under).rev().take_while(|index| in_word(*index)).last();
    let last = (under..read.len())
        .take_while(|index| in_word(*index))
        .last();
    Some((read[first.unwrap_or(under)].1?, read[last?].1?))
}

/// The room glyphs `chosen` take, one frame a line, so a selection shows no seams between its
/// letters.
pub fn lines_of(glyphs: &[Glyph], chosen: std::ops::Range<usize>) -> Vec<Rect> {
    let chosen = chosen.start.min(glyphs.len())..chosen.end.min(glyphs.len());
    let mut lines: Vec<Rect> = Vec::new();
    for glyph in &glyphs[chosen] {
        let frame = glyph.frame;
        match lines.last_mut() {
            Some(line) if same_line(line, &frame) && frame.x >= line.x => {
                let right = (line.x + line.width).max(frame.x + frame.width);
                let bottom = (line.y + line.height).max(frame.y + frame.height);
                line.y = line.y.min(frame.y);
                line.width = right - line.x;
                line.height = bottom - line.y;
            }
            _ => lines.push(frame),
        }
    }
    lines
}

fn folded(character: char) -> char {
    character.to_lowercase().next().unwrap_or(character)
}

/// Where `query` occurs in the glyphs' text, case aside and a line break counting as a space:
/// each match's first and last glyph.
pub fn find(glyphs: &[Glyph], query: &str) -> Vec<(usize, usize)> {
    let wanted: Vec<char> = query.chars().map(folded).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let read = reading(glyphs);
    let plain: Vec<char> = read
        .iter()
        .map(|(character, _)| {
            if *character == '\n' {
                ' '
            } else {
                folded(*character)
            }
        })
        .collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at + wanted.len() <= plain.len() {
        if plain[at..at + wanted.len()] != wanted[..] {
            at += 1;
            continue;
        }
        let owners = read[at..at + wanted.len()]
            .iter()
            .filter_map(|(_, owner)| *owner);
        let (first, last) = owners.fold((usize::MAX, 0), |(low, high), owner| {
            (low.min(owner), high.max(owner))
        });
        if first != usize::MAX {
            found.push((first, last));
        }
        at += wanted.len();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(text: &str, x: f64, y: f64) -> Glyph {
        Glyph {
            text: text.into(),
            frame: Rect::new(x, y, 6.0, 10.0),
            begins: Begins::Apart,
        }
    }

    #[test]
    fn glyphs_read_as_words_and_lines() {
        let glyphs = vec![
            glyph("H", 0.0, 0.0),
            glyph("i", 6.0, 0.0),
            glyph("t", 20.0, 0.0),
            glyph("o", 26.0, 0.0),
            glyph("N", 0.0, 14.0),
            glyph("o", 6.0, 14.0),
        ];
        assert_eq!(text_between(&glyphs, 0, 5), "Hi to\nNo");
        assert_eq!(text_between(&glyphs, 3, 1), "i to");
        assert_eq!(find(&glyphs, "TO no"), [(2, 5)]);
        assert_eq!(find(&glyphs, "o"), [(3, 3), (5, 5)]);
        assert!(find(&glyphs, "").is_empty());
    }

    #[test]
    fn a_word_is_found_from_any_of_its_glyphs() {
        let mut glyphs = Vec::new();
        for (index, letter) in "I don't, no".chars().enumerate() {
            glyphs.push(glyph(&letter.to_string(), index as f64 * 6.0, 0.0));
        }
        assert_eq!(word_around(&glyphs, 0), Some((0, 0)));
        assert_eq!(word_around(&glyphs, 2), Some((2, 6)));
        assert_eq!(word_around(&glyphs, 5), Some((2, 6)));
        assert_eq!(word_around(&glyphs, 10), Some((9, 10)));
        // On a blank, a sign, and past the end there is none.
        assert_eq!(word_around(&glyphs, 1), None);
        assert_eq!(word_around(&glyphs, 7), None);
        assert_eq!(word_around(&glyphs, 99), None);
        // A word the line broke goes on where the next line begins; other lines are apart.
        let mut broken = vec![glyph("a", 0.0, 0.0), glyph("b", 0.0, 20.0)];
        assert_eq!(word_around(&broken, 0), Some((0, 0)));
        broken[1].begins = Begins::InsideWord;
        assert_eq!(word_around(&broken, 0), Some((0, 1)));
    }

    #[test]
    fn a_selection_takes_one_frame_a_line() {
        let glyphs = vec![
            glyph("a", 0.0, 0.0),
            glyph("b", 20.0, 1.0),
            glyph("c", 0.0, 20.0),
        ];
        let lines = [
            Rect::new(0.0, 0.0, 26.0, 11.0),
            Rect::new(0.0, 20.0, 6.0, 10.0),
        ];
        assert_eq!(lines_of(&glyphs, 0..3), lines);
        assert_eq!(lines_of(&glyphs, 2..9), lines[1..]);
        assert!(lines_of(&glyphs, 1..1).is_empty());
    }

    #[test]
    fn a_point_picks_the_glyph_under_it_or_the_nearest_on_its_line() {
        let glyphs = vec![
            glyph("a", 0.0, 0.0),
            glyph("b", 6.0, 0.0),
            glyph("c", 0.0, 20.0),
        ];
        assert_eq!(glyph_at(&glyphs, (8.0, 5.0)), Some(1));
        assert_eq!(glyph_at(&glyphs, (40.0, 5.0)), Some(1));
        assert_eq!(glyph_at(&glyphs, (2.0, 40.0)), Some(2));
        assert_eq!(glyph_at(&[], (0.0, 0.0)), None);
    }
}
