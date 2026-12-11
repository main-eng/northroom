//! How far down the open file's view is scrolled, kept with the tab that shows it
//! (`Columns::keep_opened_scroll`), so the tab shows the file there again after another tab,
//! another space, Back or the next launch, as a browser's tab does.

use kit::lists::scroll::Scroller;
use kit::nr::{nr_keep_opened_scroll, nr_opened_scroll};

/// A file view's side of it: the view opens where its tab left the file, once the file is long
/// enough to be scrolled there, and tells the core each time it moves after that.
#[derive(Debug)]
pub struct KeptScroll {
    /// The offset still to reach, while the file may grow as it loads; `None` once it is reached
    /// or the person scrolls first.
    wanted: Option<f64>,
    /// The offset last set or told.
    told: f64,
}

impl KeptScroll {
    /// For a view made for the open file: it opens where the tab left the file.
    pub fn opened() -> Self {
        let wanted = nr_opened_scroll();
        Self {
            wanted: (wanted > 0.0).then_some(wanted),
            told: 0.0,
        }
    }

    /// Follows `scroller` each time the view is drawn, after its extent is set and before what
    /// it shows is placed by its offset.
    pub fn follow(&mut self, scroller: &mut Scroller) {
        let offset = scroller.long_offset();
        if let Some(wanted) = self.wanted {
            if offset == self.told {
                scroller.scroll_to_long(wanted);
                self.told = scroller.long_offset();
                if self.told + 0.5 >= wanted {
                    self.wanted = None;
                }
                return;
            }
            // The person scrolled before the file was long enough: theirs wins.
            self.wanted = None;
        }
        if offset != self.told {
            self.told = offset;
            nr_keep_opened_scroll(offset);
        }
    }
}
