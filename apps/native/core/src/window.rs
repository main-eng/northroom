//! Window layout: which view draws the open file and whether it takes the keyboard, plus the
//! frames of the title bar, the sidebar and the open file. The shell creates the views and
//! places them as this says.

pub mod ffi;
pub mod screen_layout;
pub mod tiles;
pub mod title_bar;
pub mod tooltip;
pub mod widgets;

use crate::board::Frame;
use crate::workspace::EntryKind;

/// The title bar's height.
pub const TITLE_BAR_HEIGHT: f64 = 42.0;
/// The sidebar's width until the person drags its edge, its hairline edge included, and the
/// narrowest and widest a drag makes it. The open file beside it always keeps
/// `OPENED_FEWEST`.
pub const SIDEBAR_WIDTH: f64 = 240.0;
pub const SIDEBAR_WIDTH_FEWEST: f64 = 180.0;
pub const SIDEBAR_WIDTH_MOST: f64 = 520.0;
const OPENED_FEWEST: f64 = 480.0;
/// The window's initial and minimum size.
pub const WINDOW_SIZE: (f64, f64) = (1280.0, 800.0);
pub const WINDOW_MIN_SIZE: (f64, f64) = (1024.0, 700.0);
/// Inset of a full-tab terminal from the content area.
const INSET: f64 = 4.0;
/// A row of the sessions list, as tall as the tree's rows, and the list's inset above its
/// first row and below its last.
pub const SESSION_ROW_HEIGHT: f64 = crate::list::ROW;
/// How tall a heading of the sessions list is: its words alone, close over the rows they name.
pub const SESSION_HEADING_HEIGHT: f64 = 20.0;
pub const SESSIONS_INSET: f64 = 6.0;
/// The share of the sidebar's height its sessions list takes at most until the person drags
/// the line above it; past it the list scrolls.
pub const SESSIONS_SHARE: f64 = 0.4;
/// The height a dragged line always leaves the tree above the list.
const FILES_FEWEST: f64 = 120.0;

/// How wide the sidebar is in a window `window_width` wide when the person asked for `asked`:
/// between `SIDEBAR_WIDTH_FEWEST` and `SIDEBAR_WIDTH_MOST`, leaving the open file
/// `OPENED_FEWEST`, and never past the window. A whole point, so a drag stays where it is let
/// go.
pub fn sidebar_width(asked: f64, window_width: f64) -> f64 {
    let asked = if asked.is_finite() {
        asked
    } else {
        SIDEBAR_WIDTH
    };
    asked
        .round()
        .min(SIDEBAR_WIDTH_MOST)
        .min(window_width - OPENED_FEWEST)
        .max(SIDEBAR_WIDTH_FEWEST)
        .min(window_width.max(0.0))
}

/// How tall the sessions list at the bottom of a sidebar `sidebar_height` tall is when its
/// rows with the insets around them are `rows` tall (`sessions::list::height`; the list always
/// has the row that starts a session). Until the person drags the line above it (`dragged` is
/// `None`) it is as tall as its rows up to `SESSIONS_SHARE` of the sidebar. Once dragged it
/// takes that share of the sidebar whatever its rows, taller than them or shorter, so the line
/// stays where it was put. Never less than one row, never leaving the tree less than
/// `FILES_FEWEST`, and nothing with no rows.
pub fn sessions_list_height(rows: f64, sidebar_height: f64, dragged: Option<f64>) -> f64 {
    if rows <= 0.0 {
        return 0.0;
    }
    let within = |height: f64| {
        height
            .round()
            .min(sidebar_height - FILES_FEWEST)
            .max(SESSION_ROW_HEIGHT + 2.0 * SESSIONS_INSET)
    };
    match dragged {
        Some(share) => within(sidebar_height * share),
        None => rows.min(within(sidebar_height * SESSIONS_SHARE)),
    }
}

/// The share a drag sets when it puts the line above the list `height` above the sidebar's
/// foot. The line stops at one row and where the tree above would have less than
/// `FILES_FEWEST`, so where it is let go is where it stays.
pub fn sessions_share_dragged(height: f64, sidebar_height: f64) -> f64 {
    if sidebar_height <= 0.0 || !height.is_finite() {
        return SESSIONS_SHARE;
    }
    let height = height
        .min(sidebar_height - FILES_FEWEST)
        .max(SESSION_ROW_HEIGHT + 2.0 * SESSIONS_INSET);
    // A whole point, so the height laid out again is the one dragged to.
    (height.round() / sidebar_height).clamp(0.0, 1.0)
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
    /// A page from the web, in a web tab or as a web location file's view (ADR-0028).
    Web,
}

impl OpenedView {
    /// The views tried, in order, for a file that is not a terminal.
    const TRIED: [Self; 7] = [
        Self::Web,
        Self::Html,
        Self::Page,
        Self::Table,
        Self::Deck,
        Self::Model,
        Self::Source,
    ];

    /// The view for an open file of `kind`: the terminal view for a terminal, the web view for
    /// a web tab, else the first of `TRIED` that `shows` it, else details.
    pub fn of(kind: EntryKind, shows: impl Fn(Self) -> bool) -> Self {
        match kind {
            EntryKind::Terminal => return Self::Terminal,
            EntryKind::Web => return Self::Web,
            _ => {}
        }
        Self::TRIED
            .into_iter()
            .find(|&view| shows(view))
            .unwrap_or(Self::Details)
    }

    /// Whether the view takes the keyboard when created: a terminal and a web page always, a
    /// live page or page when the file fills the tab. Beside the sidebar a file leaves the
    /// keyboard with the tree, whose row stays accented.
    pub fn takes_keys(self, fills_tab: bool) -> bool {
        match self {
            Self::Terminal | Self::Web => true,
            Self::Html | Self::Page => fills_tab,
            Self::Table | Self::Deck | Self::Model | Self::Source | Self::Details => false,
        }
    }
}

/// The window's current content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Holds {
    pub widgets: Option<widgets::DockSize>,
    /// The sidebar is put away.
    pub sidebar_hidden: bool,
    /// How wide the person left the sidebar (`sidebar_width` keeps it in the window).
    pub sidebar_width: f64,
    /// The open file's view, if any.
    pub opened: Option<OpenedView>,
    /// Settings show in the place of the sidebar and the open file.
    pub settings: bool,
}

/// Frames in window points from the top-left.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub widgets: Option<Frame>,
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

/// Lays out a `width` × `height` window holding `holds`. The sidebar is as wide as the person
/// left it (`sidebar_width`) and the open file takes the rest. With the sidebar put away the file fills the content, a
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
    let pinned = holds.widgets.filter(|_| !holds.settings);
    // The sidebar keeps its width as a file opens over the widgets and closes again.
    let sidebar = fit_sidebar(holds.sidebar_width, width, pinned);
    let stack = pinned.filter(|_| holds.opened.is_none());
    let start = if holds.sidebar_hidden { 0.0 } else { sidebar };
    let (opened, widgets) = beside_widgets(content, start, holds, stack);
    Layout {
        widgets,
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
            width: sidebar,
            height: below,
        },
        opened,
        beside,
        sidebar_hidden: holds.sidebar_hidden || holds.settings,
        opened_hidden: holds.settings,
    }
}

/// Use the same limits while dragging and laying out the window. A sidebar dragged to
/// its limit must stay there when the person hides the widgets.
fn fit_sidebar(asked: f64, width: f64, stack: Option<widgets::DockSize>) -> f64 {
    sidebar_width(asked, width - stack.map_or(0.0, |_| widgets::MIN_WIDTH))
}

/// The file and widgets share the room after the sidebar. Only a full-tab terminal is inset.
fn beside_widgets(
    content: Frame,
    start: f64,
    holds: Holds,
    stack: Option<widgets::DockSize>,
) -> (Frame, Option<Frame>) {
    let Frame {
        width,
        height: below,
        y: top,
        ..
    } = content;
    let room = (width - start).max(0.0);
    let wide = stack.map_or(0.0, |size| size.in_room(room));
    let left = stack.is_some_and(|size| size.side == widgets::Side::Left);
    let widgets = (wide > 0.0).then_some(Frame {
        x: if left { start } else { width - wide },
        y: top,
        width: wide,
        height: below,
    });
    let inset = if holds.sidebar_hidden && holds.opened == Some(OpenedView::Terminal) {
        INSET
    } else {
        0.0
    };
    let opened = Frame {
        x: start + if left { wide } else { 0.0 } + inset,
        y: top + inset,
        width: (room - wide - 2.0 * inset).max(0.0),
        height: (below - 2.0 * inset).max(0.0),
    };
    (opened, widgets)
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
        assert_eq!(
            OpenedView::of(EntryKind::Web, |_| false),
            OpenedView::Web,
            "a web tab shows its page whatever the views say"
        );
        assert!(OpenedView::Web.takes_keys(false));
        assert_eq!(OpenedView::of(EntryKind::Web, |_| true), OpenedView::Web);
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
            widgets: None,
            sidebar_hidden: false,
            sidebar_width: SIDEBAR_WIDTH,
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

    /// `count` one-line rows with the insets around them.
    fn rows(count: usize) -> f64 {
        count as f64 * SESSION_ROW_HEIGHT + 2.0 * SESSIONS_INSET
    }

    #[test]
    fn the_sessions_list_is_as_tall_as_its_rows_up_to_a_limit() {
        assert_eq!(sessions_list_height(0.0, 758.0, None), 0.0);
        assert_eq!(sessions_list_height(rows(3), 758.0, None), rows(3));
        // Past two fifths of the sidebar it scrolls.
        assert_eq!(sessions_list_height(rows(40), 758.0, None), 303.0);
    }

    #[test]
    fn a_dragged_sessions_list_keeps_its_share_whatever_its_rows() {
        // Taller than its three rows, and shorter than its forty.
        assert_eq!(sessions_list_height(rows(3), 758.0, Some(0.5)), 379.0);
        assert_eq!(sessions_list_height(rows(40), 758.0, Some(0.5)), 379.0);
        // It holds at least one row and leaves the files room.
        assert_eq!(sessions_list_height(rows(40), 758.0, Some(0.0)), rows(1));
        assert_eq!(sessions_list_height(rows(1), 758.0, Some(1.0)), 638.0);
    }

    #[test]
    fn the_line_above_the_sessions_list_stays_where_it_is_let_go() {
        let tall = 758.0;
        for dragged in [rows(1), 100.5, 303.0, 500.0] {
            let share = sessions_share_dragged(dragged, tall);
            for listed in [rows(1), rows(3), rows(40)] {
                assert_eq!(
                    sessions_list_height(listed, tall, Some(share)),
                    dragged.round()
                );
            }
        }
        // It stops at one row and short of the sidebar's top.
        let share = sessions_share_dragged(2.0, tall);
        assert_eq!(sessions_list_height(rows(40), tall, Some(share)), rows(1));
        let share = sessions_share_dragged(900.0, tall);
        assert_eq!(sessions_list_height(rows(3), tall, Some(share)), 638.0);
    }

    #[test]
    fn widgets_show_only_on_an_empty_tab_and_an_open_file_has_all_the_room() {
        use widgets::DockSize;
        for sidebar_hidden in [false, true] {
            let mut holds = Holds {
                widgets: Some(DockSize::default()),
                sidebar_hidden,
                ..shown(None)
            };
            let empty = layout(1280.0, 800.0, holds);
            assert!(empty.widgets.is_some());
            for view in OpenedView::TRIED
                .into_iter()
                .chain([OpenedView::Terminal, OpenedView::Details])
            {
                holds.opened = Some(view);
                let laid = layout(1280.0, 800.0, holds);
                assert_eq!(laid.widgets, None, "{view:?}");
                assert_eq!(laid.sidebar, empty.sidebar);
                let unpinned = Holds {
                    widgets: None,
                    ..holds
                };
                assert_eq!(laid.opened, layout(1280.0, 800.0, unpinned).opened);
            }
        }
    }

    #[test]
    fn widgets_leave_the_empty_tab_room_on_either_side_and_stay_out_of_settings() {
        use widgets::{DockSize, Side};
        let mut holds = shown(None);
        holds.widgets = Some(DockSize::default());
        let laid = layout(1280.0, 800.0, holds);
        assert_eq!((laid.opened.x, laid.opened.width), (240.0, 720.0));
        let dock = laid.widgets.unwrap();
        assert_eq!((dock.x, dock.width, dock.height), (960.0, 320.0, 758.0));
        holds.sidebar_width = 520.0;
        holds.widgets = Some(DockSize {
            side: Side::Left,
            width: 520.0,
        });
        let narrow = layout(WINDOW_MIN_SIZE.0, WINDOW_MIN_SIZE.1, holds);
        let dock = narrow.widgets.unwrap();
        assert_eq!(dock.x, narrow.sidebar.width);
        assert_eq!(dock.x + dock.width, narrow.opened.x);
        assert!(dock.width >= 224.0);
        assert_eq!(narrow.opened.width, 480.0);
        let dragged = fit_sidebar(520.0, WINDOW_MIN_SIZE.0, holds.widgets);
        assert_eq!(dragged, narrow.sidebar.width);
        assert_eq!(fit_sidebar(dragged, WINDOW_MIN_SIZE.0, None), dragged);
        holds.sidebar_hidden = true;
        let full = layout(1280.0, 800.0, holds);
        assert_eq!((full.opened.x, full.opened.width), (520.0, 760.0));
        holds.settings = true;
        let settings = layout(1280.0, 800.0, holds);
        assert!(settings.widgets.is_none());
        assert_eq!(settings.content.width, 1280.0);
    }

    #[test]
    fn the_sidebar_is_as_wide_as_it_was_dragged_within_its_limits() {
        assert_eq!(sidebar_width(SIDEBAR_WIDTH, 1280.0), 240.0);
        assert_eq!(sidebar_width(333.4, 1280.0), 333.0);
        assert_eq!(sidebar_width(20.0, 1280.0), SIDEBAR_WIDTH_FEWEST);
        assert_eq!(sidebar_width(900.0, 1280.0), SIDEBAR_WIDTH_MOST);
        // A narrow window keeps the open file its room, down to the sidebar's narrowest.
        assert_eq!(sidebar_width(500.0, 900.0), 420.0);
        assert_eq!(sidebar_width(500.0, 600.0), SIDEBAR_WIDTH_FEWEST);
        assert_eq!(sidebar_width(f64::NAN, 1280.0), SIDEBAR_WIDTH);
        // The open file starts where the sidebar ends.
        let laid = layout(
            1280.0,
            800.0,
            Holds {
                sidebar_width: 300.0,
                ..shown(None)
            },
        );
        assert_eq!((laid.sidebar.width, laid.opened.x), (300.0, 300.0));
        assert_eq!(laid.opened.width, 980.0);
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
