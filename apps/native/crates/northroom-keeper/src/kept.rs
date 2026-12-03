//! What a keeper keeps of its shell's output for whoever joins next: a head the app wrote,
//! standing in for everything up to some byte, and after it the shell's own bytes since.

use std::collections::VecDeque;

/// The most of the shell's own output kept after the head. The app replaces the head long
/// before this fills while it is joined (`link::HEAD_EVERY`); with no app joined the oldest
/// bytes go, and the next app to join sees what is left.
pub(crate) const TAIL_MOST: usize = 4 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Kept {
    /// What stands in for everything the shell wrote before `head_at`.
    head: Vec<u8>,
    head_at: u64,
    /// The shell's last bytes, ending at `end`.
    tail: VecDeque<u8>,
    /// How many bytes the shell has written in all.
    end: u64,
}

impl Kept {
    /// The shell wrote `bytes`.
    pub(crate) fn wrote(&mut self, bytes: &[u8]) {
        self.tail.extend(bytes);
        self.end += bytes.len() as u64;
        let over = self.tail.len().saturating_sub(TAIL_MOST);
        self.tail.drain(..over);
    }

    /// Has `bytes` stand in for everything the shell wrote before byte `at`. A head older than
    /// the one kept is left out: two written at once may arrive in either order.
    pub(crate) fn head(&mut self, at: u64, bytes: Vec<u8>) {
        let at = at.min(self.end);
        if at < self.head_at {
            return;
        }
        let tail_from = self.end - self.tail.len() as u64;
        let covered = usize::try_from(at.saturating_sub(tail_from)).unwrap_or(usize::MAX);
        self.tail.drain(..covered.min(self.tail.len()));
        self.head = bytes;
        self.head_at = at;
    }

    /// Everything kept, in the order a joining app shows it.
    pub(crate) fn all(&self) -> VecDeque<u8> {
        let mut all = VecDeque::with_capacity(self.head.len() + self.tail.len());
        all.extend(&self.head);
        all.extend(&self.tail);
        all
    }

    pub(crate) fn end(&self) -> u64 {
        self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(kept: &Kept) -> String {
        String::from_utf8(kept.all().into_iter().collect()).expect("text")
    }

    #[test]
    fn a_head_stands_in_for_what_came_before_it() {
        let mut kept = Kept::default();
        kept.wrote(b"one two ");
        kept.wrote(b"three");
        assert_eq!(text(&kept), "one two three");
        assert_eq!(kept.end(), 13);
        // The app had read eight bytes when it wrote its head.
        kept.head(8, b"[1 2] ".to_vec());
        assert_eq!(text(&kept), "[1 2] three");
        kept.wrote(b" four");
        assert_eq!(text(&kept), "[1 2] three four");
        // An older head arriving late changes nothing; one past the end covers it all.
        kept.head(4, b"old".to_vec());
        assert_eq!(text(&kept), "[1 2] three four");
        kept.head(99, b"all".to_vec());
        assert_eq!(text(&kept), "all");
        assert_eq!(kept.end(), 18);
    }

    #[test]
    fn the_oldest_output_goes_once_the_tail_is_full() {
        let mut kept = Kept::default();
        kept.head(0, b"head".to_vec());
        kept.wrote(&vec![b'a'; TAIL_MOST]);
        kept.wrote(b"bc");
        let all = kept.all();
        assert_eq!(all.len(), 4 + TAIL_MOST);
        assert_eq!(
            all.iter().rev().take(3).collect::<Vec<_>>(),
            [&b'c', &b'b', &b'a']
        );
        // A head for a byte already gone leaves the tail as it is.
        kept.head(1, b"h".to_vec());
        assert_eq!(kept.all().len(), 1 + TAIL_MOST);
    }
}
