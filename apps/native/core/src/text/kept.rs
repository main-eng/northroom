//! What was worked out for a text, kept for the next time it is asked for. A view asks for the
//! same texts each time it is drawn or typed in, and shaping one again costs hundreds of times
//! what finding it does.

use std::collections::HashMap;

/// Things kept by what decides them (a hash of it), up to twice `most` in size. Two generations:
/// whatever is asked for goes in the newer, and once that is full it takes the older one's place,
/// so what nothing asks for any more is let go.
pub struct Kept<T> {
    most: usize,
    size: usize,
    newer: HashMap<u64, T>,
    older: HashMap<u64, T>,
}

impl<T: Clone> Kept<T> {
    pub fn new(most: usize) -> Self {
        Self {
            most,
            size: 0,
            newer: HashMap::new(),
            older: HashMap::new(),
        }
    }

    /// What is kept under `key`, else what `made` makes, kept from now on; `size` says how large
    /// a thing is.
    pub fn of(&mut self, key: u64, size: impl Fn(&T) -> usize, made: impl FnOnce() -> T) -> T {
        if let Some(kept) = self.newer.get(&key) {
            return kept.clone();
        }
        let found = self.older.remove(&key).unwrap_or_else(made);
        let more = size(&found);
        if self.size + more > self.most {
            self.older = std::mem::take(&mut self.newer);
            self.size = 0;
        }
        self.size += more;
        self.newer.insert(key, found.clone());
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_for_stays_and_what_nothing_asks_for_goes() {
        let mut kept = Kept::new(100);
        for at in 0..1_000 {
            kept.of(1 << 40, |_| 1, || 7);
            kept.of(at, |_| 1, || at);
        }
        assert_eq!(kept.of(1 << 40, |_| 1, || 0), 7);
        assert_eq!(kept.of(0, |_| 1, || 9), 9, "let go, and made again");
        assert!(kept.newer.len() + kept.older.len() <= 200);
    }

    #[test]
    fn a_large_thing_counts_for_its_size() {
        let mut kept = Kept::new(100);
        for at in 0..50 {
            kept.of(at, |_| 60, || at);
        }
        assert!(kept.newer.len() + kept.older.len() <= 2);
        assert_eq!(kept.of(49, |_| 60, || 0), 49);
    }
}
