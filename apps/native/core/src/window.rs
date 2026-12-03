//! Window layout: which view draws the open file and whether it takes the keyboard, plus the
//! frames of the title bar, the sidebar and the open file. The shell creates the views and
//! places them as this says.

pub mod ffi;
pub mod screen_layout;
pub mod tiles;
pub mod title_bar;
pub mod tooltip;

use crate::board::Frame;
use crate::workspace::EntryKind;

/// The title bar's height.
pub const TITLE_BAR_HEIGHT: f64 = 42.0;
/// The sidebar's width, its hairline edge included.
pub const SIDEBAR_WIDTH: f64 = 240.0;
/// The window's initial and minimum size.
pub const WINDOW_SIZE: (f64, f64) = (1280.0, 800.0);
pub const WINDOW_MIN_SIZE: (f64, f64) = (1024.0, 700.0);
/// Inset of a full-tab terminal from the content area.
const INSET: f64 = 4.0;
/// A row of the sessions list, as tall as the tree's rows, and the list's inset above its
/// first row and below its last.
pub const SESSION_ROW_HEIGHT: f64 = 28.0;
pub const SESSIONS_INSET: f64 = 6.0;
/// The share of the sidebar's height its sessions list takes at most until the person drags
/// the line above it; past it the list scrolls.
pub const SESSIONS_SHARE: f64 = 0.4;
/// The height a dragged line always leaves the tree above the list.
const FILES_FEWEST: f64 = 120.0;

/// How tall the sessions list at the bottom of a sidebar `sidebar_height` tall is for
/// `sessions` sessions when it may take `share` of the sidebar: its rows up to that share,
/// never less than one row, and nothing with no sessions.
pub fn sessions_list_height(sessions: usize, sidebar_height: f64, share: f64) -> f64 {
    if sessions == 0 {
        return 0.0;
    }
    let rows = sessions_rows_height(sessions);
    let most = (sidebar_height * share)
        .round()
        .min(sidebar_height - FILES_FEWEST)
        .max(sessions_rows_height(1));
    rows.min(most)
}

/// The share a drag sets when it puts the line above a list of `sessions` rows `height` above
/// the sidebar's foot. The line stops at the list's last row, at one row, and where the tree
/// above would have less than `FILES_FEWEST`, so where it is let go is where it stays.
pub fn sessions_share_dragged(sessions: usize, height: f64, sidebar_height: f64) -> f64 {
    if sidebar_height <= 0.0 || !height.is_finite() {
        return SESSIONS_SHARE;
    }
    let height = height
        .min(sessions_rows_height(sessions))
        .min(sidebar_height - FILES_FEWEST)
        .max(sessions_rows_height(1));
    // A whole point, so the height laid out again is the one dragged to.
    (height.round() / sidebar_height).clamp(0.0, 1.0)
}

/// A sessions list's rows and the inset above and below them.
fn sessions_rows_height(sessions: usize) -> f64 {
    sessions as f64 * SESSION_ROW_HEIGHT + 2.0 * SESSIONS_INSET
}

/// Tab width in spaces for source files, matching a browser's `pre` (`tab-size: 8`).
pub const SOURCE_TAB_SPACES: u32 = 8;

/// The view that draws the open file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenedView {
    /// A terminal's session.
    Terminal,
    /// An HTML file run as a live page.
    Html,
    /// A page, or a plain-text file read as one.
    Page,
    /// Delimited text or a workbook, as its table.
    Table,
    /// A presentation, as its slides.
    Deck,
    /// A 3D model's still.
    Model,
    /// Source code and any other text, as it is.
    Source,
    /// Any other file: its picture and details.
    Details,
}

impl OpenedView {
    /// The views tried, in order, for a file that is not a terminal.
    const TRIED: [Self; 6] = [
        Self::Html,
        Self::Page,
        Self::Table,
        Self::Deck,
        Self::Model,
        Self::Source,
    ];

    /// The view for an open file of `kind`: the terminal view for a terminal, else the first of
    /// `TRIED` that `shows` it, else details.
    pub fn of(kind: EntryKind, shows: impl Fn(Self) -> bool) -> Self {
        if kind == EntryKind::Terminal {
            return Self::Terminal;
        }
        Self::TRIED
            .into_iter()
            .find(|&view| shows(view))
            .unwrap_or(Self::Details)
    }

    /// Whether the view takes the keyboard when created: a terminal always, a live page or page
    /// when the file fills the tab. Beside the sidebar a file leaves the keyboard with the tree,
    /// whose row stays accented.
    pub fn takes_keys(self, fills_tab: bool) -> bool {
        match self {
            Self::Terminal => true,
            Self::Html | Self::Page => fills_tab,
            Self::Table | Self::Deck | Self::Model | Self::Source | Self::Details => false,
        }
    }
}

/// The window's current content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holds {
    /// The sidebar is put away.
    pub sidebar_hidden: bool,
    /// The open file's view, if any.
    pub opened: Option<OpenedView>,
    /// Settings show in the place of the sidebar and the open file.
    pub settings: bool,
}

/// Frames in window points from the top-left.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub title_bar: Frame,
    /// Under the title bar: what settings and onboarding fill.
    pub content: Frame,
    /// The sidebar, down the content's left edge.
    pub sidebar: Frame,
    /// The open file: beside the sidebar, or filling the content when the sidebar is put away.
    pub opened: Frame,
    /// The open file sits beside the sidebar.
    pub beside: bool,
    /// The sidebar is not drawn: it is put away, or settings cover it.
    pub sidebar_hidden: bool,
    /// The open file is not drawn: settings cover it.
    pub opened_hidden: bool,
}

/// Lays out a `width` × `height` window holding `holds`. The sidebar is `SIDEBAR_WIDTH` wide
/// and the open file takes the rest. With the sidebar put away the file fills the content, a
/// terminal a little inside it.
pub fn layout(width: f64, height: f64, holds: Holds) -> Layout {
    let top = TITLE_BAR_HEIGHT;
    let below = height - top;
    let content = Frame {
        x: 0.0,
        y: top,
        width,
        height: below,
    };
    let beside = !holds.sidebar_hidden && holds.opened.is_some();
    let opened = match holds.opened {
        _ if !holds.sidebar_hidden => Frame {
            x: SIDEBAR_WIDTH,
            y: top,
            width: (width - SIDEBAR_WIDTH).max(0.0),
            height: below,
        },
        Some(OpenedView::Terminal) => Frame {
            x: INSET,
            y: top + INSET,
            width: (width - 2.0 * INSET).max(0.0),
            height: (below - 2.0 * INSET).max(0.0),
        },
        _ => content,
    };
    Layout {
        title_bar: Frame {
            x: 0.0,
            y: 0.0,
            width,
            height: top,
        },
        content,
        sidebar: Frame {
            x: 0.0,
            y: top,
            width: SIDEBAR_WIDTH.min(width),
            height: below,
        },
        opened,
        beside,
        sidebar_hidden: holds.sidebar_hidden || holds.settings,
        opened_hidden: holds.settings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_is_its_own_and_other_files_take_the_first_view_that_shows_them() {
        assert_eq!(
            OpenedView::of(EntryKind::Terminal, |_| true),
            OpenedView::Terminal
        );
        // The order: live page, page, table, deck, model, source; else details.
        let only = |shown: OpenedView| move |view: OpenedView| view == shown;
        for view in OpenedView::TRIED {
            assert_eq!(OpenedView::of(EntryKind::File, only(view)), view);
        }
        assert_eq!(
            OpenedView::of(EntryKind::File, |view| view == OpenedView::Page
                || view == OpenedView::Source),
            OpenedView::Page
        );
        assert_eq!(
            OpenedView::of(EntryKind::Image, |_| false),
            OpenedView::Details
        );
    }

    #[test]
    fn a_file_takes_the_keys_when_it_fills_the_tab_and_a_terminal_always() {
        assert!(OpenedView::Terminal.takes_keys(false));
        for view in [OpenedView::Html, OpenedView::Page] {
            assert!(view.takes_keys(true) && !view.takes_keys(false));
        }
        for view in [
            OpenedView::Table,
            OpenedView::Deck,
            OpenedView::Model,
            OpenedView::Source,
            OpenedView::Details,
        ] {
            assert!(!view.takes_keys(true));
        }
    }

    /// A window with the sidebar shown, holding `opened`.
    fn shown(opened: Option<OpenedView>) -> Holds {
        Holds {
            sidebar_hidden: false,
            opened,
            settings: false,
        }
    }

    /// A window with the sidebar put away, holding `opened`.
    fn hidden(opened: Option<OpenedView>) -> Holds {
        Holds {
            sidebar_hidden: true,
            ..shown(opened)
        }
    }

    #[test]
    fn the_sessions_list_is_as_tall_as_its_rows_up_to_a_limit() {
        assert_eq!(sessions_list_height(0, 758.0, SESSIONS_SHARE), 0.0);
        assert_eq!(
            sessions_list_height(3, 758.0, SESSIONS_SHARE),
            3.0 * SESSION_ROW_HEIGHT + 2.0 * SESSIONS_INSET
        );
        // Past two fifths of the sidebar it scrolls.
        assert_eq!(sessions_list_height(40, 758.0, SESSIONS_SHARE), 303.0);
        // A dragged share holds at least one row and leaves the files room.
        assert_eq!(sessions_list_height(40, 758.0, 0.0), 40.0);
        assert_eq!(sessions_list_height(40, 758.0, 1.0), 638.0);
    }

    #[test]
    fn the_line_above_the_sessions_list_stays_where_it_is_let_go() {
        let tall = 758.0;
        for dragged in [40.0, 100.5, 303.0, 500.0] {
            let share = sessions_share_dragged(40, dragged, tall);
            assert_eq!(sessions_list_height(40, tall, share), dragged.round());
        }
        // It stops at the list's last row, at one row, and short of the sidebar's top.
        let three = 3.0 * SESSION_ROW_HEIGHT + 2.0 * SESSIONS_INSET;
        let share = sessions_share_dragged(3, 600.0, tall);
        assert_eq!(sessions_list_height(3, tall, share), three);
        let share = sessions_share_dragged(40, 2.0, tall);
        assert_eq!(sessions_list_height(40, tall, share), 40.0);
        let share = sessions_share_dragged(40, 900.0, tall);
        assert_eq!(sessions_list_height(40, tall, share), 638.0);
    }

    #[test]
    fn the_sidebar_stands_down_the_left_with_or_without_a_file() {
        let sidebar = Frame {
            x: 0.0,
            y: 42.0,
            width: 240.0,
            height: 758.0,
        };
        let alone = layout(1280.0, 800.0, shown(None));
        assert_eq!(alone.sidebar, sidebar);
        assert!(!alone.sidebar_hidden && !alone.beside && !alone.opened_hidden);
        let with_file = layout(1280.0, 800.0, shown(Some(OpenedView::Page)));
        assert_eq!(with_file.sidebar, sidebar);
        assert!(!with_file.sidebar_hidden && with_file.beside);
    }

    #[test]
    fn every_kind_of_file_takes_the_rest_of_the_window_beside_the_sidebar() {
        let kinds = [
            OpenedView::Terminal,
            OpenedView::Html,
            OpenedView::Page,
            OpenedView::Table,
            OpenedView::Deck,
            OpenedView::Model,
            OpenedView::Source,
            OpenedView::Details,
        ];
        for kind in kinds {
            let laid = layout(1600.0, 900.0, shown(Some(kind)));
            assert!(laid.beside, "{kind:?}");
            assert_eq!(
                laid.opened,
                Frame {
                    x: SIDEBAR_WIDTH,
                    y: TITLE_BAR_HEIGHT,
                    width: 1600.0 - SIDEBAR_WIDTH,
                    height: 900.0 - TITLE_BAR_HEIGHT
                },
                "{kind:?}"
            );
        }
        // The smallest window still gives the file 784.
        let small = layout(1024.0, 700.0, shown(Some(OpenedView::Page)));
        assert_eq!((small.opened.x, small.opened.width), (240.0, 784.0));
    }

    #[test]
    fn with_the_sidebar_put_away_a_file_fills_the_tab_and_a_terminal_sits_inside() {
        let page = layout(1280.0, 800.0, hidden(Some(OpenedView::Page)));
        assert!(page.sidebar_hidden && !page.beside && !page.opened_hidden);
        assert_eq!(
            page.opened,
            Frame {
                x: 0.0,
                y: 42.0,
                width: 1280.0,
                height: 758.0
            }
        );
        assert_eq!(
            layout(1280.0, 800.0, hidden(Some(OpenedView::Terminal))).opened,
            Frame {
                x: 4.0,
                y: 46.0,
                width: 1272.0,
                height: 750.0
            }
        );
    }

    #[test]
    fn with_the_sidebar_put_away_and_nothing_open_only_the_content_is_left() {
        let empty = layout(1280.0, 800.0, hidden(None));
        assert!(empty.sidebar_hidden && !empty.beside);
        assert_eq!(
            empty.content,
            Frame {
                x: 0.0,
                y: 42.0,
                width: 1280.0,
                height: 758.0
            }
        );
    }

    #[test]
    fn settings_cover_the_sidebar_and_the_file() {
        for holds in [
            shown(Some(OpenedView::Details)),
            shown(None),
            hidden(Some(OpenedView::Details)),
            hidden(None),
        ] {
            let laid = layout(
                1280.0,
                800.0,
                Holds {
                    settings: true,
                    ..holds
                },
            );
            assert!(laid.sidebar_hidden && laid.opened_hidden, "{holds:?}");
            assert_eq!(
                laid.content,
                Frame {
                    x: 0.0,
                    y: 42.0,
                    width: 1280.0,
                    height: 758.0
                }
            );
        }
    }
}
