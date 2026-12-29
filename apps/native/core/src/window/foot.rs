//! The sidebar's foot: one row, under the tree and the sessions list and in sight whatever they
//! hold, that names the computer whose drive the window shows, with the app's menu (`menus::app`)
//! at its end. A press on the name opens the menu of the computers (`menus::computers`), or, with
//! no other computer to go to, the app's too.

use crate::board::Frame;
use crate::list::{list_row_layout, BAR_LEFT, BAR_RIGHT};

/// How tall it is, with the hairline over it.
pub const HEIGHT: f64 = 42.0;
/// Its row, as tall as one of the tree's, and as far from the hairline as from the window's edge.
const ROW_TOP: f64 = 6.0;
/// The menu's button, as large as one of the title bar's, in the middle of its row and of the
/// column the marks at the ends of the rows above stand in.
const BUTTON: f64 = 26.0;
/// The gap between the name's bar and the button.
const PAST_NAME: f64 = 2.0;
/// The icon's side, in the middle of a row's icon slot.
const SLOT: f64 = 24.0;
const GLYPH: f64 = 16.0;
/// What is kept free between the name and the end of its bar.
const NAME_END: f64 = 6.0;
/// How far over the foot's hairline a menu it opens stands.
const MENU_OVER: f64 = 1.0;

/// What is where in the foot, from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Foot {
    /// The bar behind the name while the pointer is on it, and what a press on it takes.
    pub computer: Frame,
    pub glyph: Frame,
    /// Where the computer's name starts, and the room it has.
    pub name_x: f64,
    pub name_width: f64,
    /// The button that opens the app's menu.
    pub menu: Frame,
}

/// What of the foot a press is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Computer,
    Menu,
}

/// What a press lists in the menu it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    Computers,
    App,
}

impl Foot {
    /// The foot of a sidebar `width` wide.
    pub fn of(width: f64) -> Self {
        let row = list_row_layout(0, width);
        let bar = row.height - row.gap;
        let top = ROW_TOP + row.gap / 2.0;
        // A mark at a row's end is 12 pt wide from its `caret`.
        let button = row.caret + 6.0 - BUTTON / 2.0;
        let end = button - PAST_NAME;
        let square = |x: f64, side: f64| Frame {
            x,
            y: top + (bar - side) / 2.0,
            width: side,
            height: side,
        };
        Self {
            computer: Frame {
                x: BAR_LEFT,
                y: top,
                width: end - BAR_LEFT,
                height: bar,
            },
            glyph: square(row.icon + (SLOT - GLYPH) / 2.0, GLYPH),
            name_x: row.name,
            name_width: (end - NAME_END - row.name).max(0.0),
            menu: square(button, BUTTON),
        }
    }

    /// The part at (`x`, `y`), if any.
    pub fn part_at(&self, x: f64, y: f64) -> Option<Part> {
        let on = |frame: &Frame| {
            x >= frame.x && x < frame.x + frame.width && y >= frame.y && y < frame.y + frame.height
        };
        if on(&self.menu) {
            Some(Part::Menu)
        } else {
            on(&self.computer).then_some(Part::Computer)
        }
    }

    /// Where a menu `menu_width` wide that a press here opens has its bottom left: over the foot,
    /// the computers' from the name's left edge, and the app's ending where its button does, as
    /// far as the sidebar, `width` wide, has room for it.
    pub fn menu_at(&self, listed: Listed, menu_width: f64, width: f64) -> (f64, f64) {
        let x = match listed {
            Listed::Computers => BAR_LEFT,
            Listed::App => (width - BAR_RIGHT - menu_width).max(BAR_LEFT),
        };
        (x, -MENU_OVER)
    }
}

impl Part {
    /// What a press on it opens, with `others` to go to or none.
    pub fn opens(self, others: bool) -> Listed {
        match self {
            Self::Computer if others => Listed::Computers,
            Self::Computer | Self::Menu => Listed::App,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_icon_and_name_stand_in_the_columns_of_the_rows_above() {
        for width in [180.0, 240.0, 520.0] {
            let (foot, row) = (Foot::of(width), list_row_layout(0, width));
            let middle =
                |frame: &Frame| (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0);
            assert_eq!(middle(&foot.glyph), (row.icon + 12.0, 21.0));
            assert_eq!(foot.name_x, row.name);
            // The button is under the arrow of New session, and what lights stays in the sidebar.
            assert_eq!(middle(&foot.menu), (row.caret + 6.0, 21.0));
            assert_eq!(foot.computer.x, 4.0);
            assert_eq!(foot.computer.x + foot.computer.width + 2.0, foot.menu.x);
            assert!(foot.menu.x + foot.menu.width < width - 1.0);
            // As far from the hairline as from the window's edge.
            let under = HEIGHT - foot.computer.y - foot.computer.height;
            assert_eq!((foot.computer.y, under), (7.0, 7.0));
        }
        assert_eq!(Foot::of(240.0).name_width, 164.0);
        assert_eq!(Foot::of(180.0).name_width, 104.0);
    }

    #[test]
    fn a_press_on_the_name_opens_the_computers_or_with_none_the_apps_menu() {
        let foot = Foot::of(240.0);
        assert_eq!(foot.part_at(100.0, 21.0), Some(Part::Computer));
        assert_eq!(foot.part_at(4.0, 7.0), Some(Part::Computer));
        assert_eq!(foot.part_at(223.0, 21.0), Some(Part::Menu));
        assert_eq!(foot.part_at(100.0, 3.0), None, "over the row");
        assert_eq!(foot.part_at(209.0, 21.0), None, "between the two");
        assert_eq!(Part::Computer.opens(true), Listed::Computers);
        assert_eq!(Part::Computer.opens(false), Listed::App);
        assert_eq!(Part::Menu.opens(true), Listed::App);
    }

    #[test]
    fn its_menus_stand_over_it_inside_the_sidebar() {
        let at = |listed, width: f64| Foot::of(width).menu_at(listed, 220.0, width);
        assert_eq!(at(Listed::Computers, 240.0), (4.0, -1.0));
        assert_eq!(at(Listed::App, 240.0), (15.0, -1.0));
        assert_eq!(at(Listed::App, 520.0), (295.0, -1.0));
        assert_eq!(
            at(Listed::App, 180.0),
            (4.0, -1.0),
            "wider than the sidebar"
        );
    }
}
