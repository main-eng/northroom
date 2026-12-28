//! The window's boundary (ADR-0001): which views it shows and where (`window`), the title bar
//! (`title_bar`), and row selection in the tree (`Columns::selection`).
//! Returned text is borrowed UTF-8 and rows are borrowed numbers, each valid until the next
//! call here that returns the same kind.

use crate::board::Frame;
use crate::columns::{Columns, Widget};
use crate::ffi::{
    file_kind, text_of, watch_open_columns, with_columns, NrKey, NrKeyPress, NrRect, NrText,
};
use crate::window::OpenedView;
use crate::Relock;
use std::ffi::c_char;
use std::sync::{LazyLock, Mutex};

fn lend(text: String) -> NrText {
    static LENT: Mutex<String> = Mutex::new(String::new());
    NrText::lend_into(&LENT, text)
}

/// Copies text lent by another boundary call before anything lends again.
fn owned(text: NrText) -> String {
    // SAFETY: the text was just lent and nothing has lent since.
    unsafe { text.to_owned_string() }
}

fn rect(frame: Option<Frame>) -> NrRect {
    let frame = frame.unwrap_or(Frame {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    });
    NrRect {
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
    }
}

// MARK: What the window shows

/// What the window shows of the drive.
#[repr(C)]
pub struct NrShellView {
    /// The active tab is the Settings tab, shown in the place of the sidebar and the open file.
    pub settings: bool,
    /// The sidebar is put away (`Columns::sidebar_hidden`).
    pub sidebar_hidden: bool,
    /// How wide the person left the sidebar (`nr_window_layout` keeps it in the window).
    pub sidebar_width: f64,
}

#[no_mangle]
pub extern "C" fn nr_shell_view() -> NrShellView {
    NrShellView {
        settings: crate::ffi::nr_settings_tab() >= 0,
        sidebar_hidden: with_columns(|columns| columns.sidebar_hidden()).unwrap_or(false),
        sidebar_width: with_columns(|columns| columns.sidebar_width())
            .unwrap_or(crate::window::SIDEBAR_WIDTH),
    }
}

/// Sets the sidebar's width as its edge is dragged, and keeps it for the drive when the drag
/// ends (`keep`).
#[no_mangle]
pub extern "C" fn nr_set_sidebar_width(width: f64, keep: bool) {
    with_columns(|columns| columns.set_sidebar_width(width, keep));
}

pub fn drag_sidebar(asked: f64, window_width: f64, keep: bool) {
    with_columns(|columns| {
        let width = super::sidebar_width(asked, window_width);
        columns.set_sidebar_width(width, keep);
    });
}

/// Home's widgets as the shell shows them.
#[derive(Clone, Debug, Default)]
pub struct PinnedWidgets {
    pub show: bool,
    /// The person is moving them by hand.
    pub edited: bool,
    /// The points between two of them.
    pub space: u16,
    /// The page of Home in sight, the first being 0, and how many there are.
    pub page: (u16, u16),
    pub pages: Vec<Widget>,
}

/// The widgets, hidden or not: the shell keeps the pages already running while they are hidden,
/// without launching invisible ones on startup.
pub fn pinned_widgets() -> PinnedWidgets {
    with_columns(|columns| PinnedWidgets {
        show: columns.widgets_show(),
        edited: columns.widgets_edited(),
        space: columns.widget_space(),
        page: columns.widget_page(),
        pages: columns.widgets().to_vec(),
    })
    .unwrap_or_default()
}

pub fn edit_widgets(on: bool) {
    with_columns(|columns| columns.edit_widgets(on));
}

/// Brings a page of Home in sight.
pub fn turn_widgets(page: u16) {
    with_columns(|columns| columns.turn_widgets(page));
}

/// Gives each widget named the cells it comes with.
pub fn place_widgets(places: &[(String, super::widgets::Cells)]) {
    with_columns(|columns| columns.place_widgets(places));
}

/// Sets the points between two widgets.
pub fn space_widgets(space: u16) {
    with_columns(|columns| {
        columns.arrange_widgets(crate::columns::Arrangement {
            space: Some(space),
            ..Default::default()
        })
    });
}

/// Whether ⌘Z and ⇧⌘Z on Home have a change to the widgets to take back and to make again.
pub fn widgets_undoable() -> (bool, bool) {
    with_columns(|columns| columns.widgets_undoable()).unwrap_or_default()
}

pub fn undo_widgets() {
    with_columns(Columns::undo_widgets);
}

pub fn redo_widgets() {
    with_columns(Columns::redo_widgets);
}

pub fn remove_widget(id: &str) {
    with_columns(|columns| columns.change_widget(id, crate::columns::WidgetAction::Remove));
}

/// A key for the open file as shown. When it changes, the shell rebuilds the view (another
/// file, another tab, or the same file moving from beside the sidebar to filling the tab). Empty
/// when no file is open. It uses the file id, so two `index.html` files in different folders
/// differ, and the tab's own id, so two tabs showing one file differ while a tab that only
/// moves along the row does not.
#[no_mangle]
pub extern "C" fn nr_opened_identity() -> NrText {
    let identity = with_columns(|columns| opened_identity(columns))
        .flatten()
        .unwrap_or_default();
    // A file shown as its text is another view of the same file, and so is text that has grown
    // too large to read whole.
    let shown = match crate::ffi::opened_as_text() {
        Some(true) => ":text",
        Some(false) | None => "",
    };
    let long = match crate::long::ffi::opened_form() {
        Some(_) => ":long",
        None => "",
    };
    // One that has come from another computer is drawn in its own view from then on.
    let awaited = match crate::ffi::opened_awaited() {
        Some(_) => ":awaited",
        None => "",
    };
    lend(identity + shown + long + awaited)
}

/// How far down the open file's view was scrolled when its tab last showed it, in points
/// (`Columns::opened_scroll`): where a view made for it opens.
#[no_mangle]
pub extern "C" fn nr_opened_scroll() -> f64 {
    with_columns(|columns| columns.opened_scroll()).unwrap_or(0.0)
}

/// Keeps how far down the open file's view is scrolled, as it moves
/// (`Columns::keep_opened_scroll`).
#[no_mangle]
pub extern "C" fn nr_keep_opened_scroll(offset: f64) {
    with_columns(|columns| columns.keep_opened_scroll(offset));
}

fn opened_identity(columns: &crate::columns::Columns) -> Option<String> {
    let opened = columns.opened()?;
    let together: Vec<&str> = opened.together.iter().map(|(id, _)| id.as_str()).collect();
    Some(format!(
        "{}:{}:{}:{}:{}",
        file_kind(opened.kind) as u32,
        columns.active_tab_id().0,
        opened.id,
        columns.opened_fills_tab(),
        together.join(",")
    ))
}

/// The view an open file is drawn in (`window::OpenedView`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrOpenedViewKind {
    /// No file is open.
    None,
    Terminal,
    /// A live HTML page.
    Html,
    Page,
    Table,
    /// A 3D model.
    Model,
    Source,
    /// The file's preview and details.
    Details,
    /// A presentation's slides.
    Deck,
    /// A page from the web (ADR-0028).
    Web,
}

fn view_kind(view: Option<OpenedView>) -> NrOpenedViewKind {
    match view {
        None => NrOpenedViewKind::None,
        Some(OpenedView::Terminal) => NrOpenedViewKind::Terminal,
        Some(OpenedView::Html) => NrOpenedViewKind::Html,
        Some(OpenedView::Page) => NrOpenedViewKind::Page,
        Some(OpenedView::Table) => NrOpenedViewKind::Table,
        Some(OpenedView::Deck) => NrOpenedViewKind::Deck,
        Some(OpenedView::Model) => NrOpenedViewKind::Model,
        Some(OpenedView::Source) => NrOpenedViewKind::Source,
        Some(OpenedView::Details) => NrOpenedViewKind::Details,
        Some(OpenedView::Web) => NrOpenedViewKind::Web,
    }
}

fn view_of(kind: NrOpenedViewKind) -> Option<OpenedView> {
    Some(match kind {
        NrOpenedViewKind::None => return None,
        NrOpenedViewKind::Terminal => OpenedView::Terminal,
        NrOpenedViewKind::Html => OpenedView::Html,
        NrOpenedViewKind::Page => OpenedView::Page,
        NrOpenedViewKind::Table => OpenedView::Table,
        NrOpenedViewKind::Deck => OpenedView::Deck,
        NrOpenedViewKind::Model => OpenedView::Model,
        NrOpenedViewKind::Source => OpenedView::Source,
        NrOpenedViewKind::Details => OpenedView::Details,
        NrOpenedViewKind::Web => OpenedView::Web,
    })
}

/// The view the open file is drawn in (`window::OpenedView::of`).
#[repr(C)]
pub struct NrOpenedView {
    pub view: NrOpenedViewKind,
    /// The view takes the keyboard when created.
    pub takes_keys: bool,
    /// The file the live page runs; empty for other views.
    pub path: NrText,
}

#[no_mangle]
pub extern "C" fn nr_opened_view() -> NrOpenedView {
    use crate::ffi::{
        nr_opened_model_path, opened_database_path, opened_html_path, opened_text_form,
        opened_workbook_path,
    };
    use crate::workspace::TextForm;
    let opened = with_columns(|columns| {
        let opened = columns.opened()?.clone();
        Some((opened.kind, columns.opened_fills_tab()))
    })
    .flatten();
    let Some((kind, fills)) = opened else {
        return NrOpenedView {
            view: NrOpenedViewKind::None,
            takes_keys: false,
            path: lend(String::new()),
        };
    };
    // Nothing reads a file that is still on its way from another computer.
    if crate::ffi::opened_awaited().is_some() {
        return NrOpenedView {
            view: NrOpenedViewKind::Details,
            takes_keys: false,
            path: lend(String::new()),
        };
    }
    let html = opened_html_path();
    let form = std::cell::OnceCell::new();
    let long = crate::long::ffi::opened_form();
    let text_form = || long.or_else(|| *form.get_or_init(opened_text_form));
    // A file the person asked to see as its text leaves its own view for the source view.
    let as_text = crate::ffi::opened_as_text() == Some(true);
    let view = OpenedView::of(kind, |view| match view {
        OpenedView::Source if as_text => true,
        _ if as_text => false,
        OpenedView::Html => !html.is_empty(),
        OpenedView::Page => kind == crate::workspace::EntryKind::Page && long.is_none(),
        OpenedView::Table => {
            text_form() == Some(TextForm::Table)
                || opened_workbook_path().is_some()
                || opened_database_path().is_some()
        }
        OpenedView::Deck => {
            crate::deck::ffi::opened_deck().is_some() || crate::deck::ffi::opened_locked().is_some()
        }
        OpenedView::Model => !owned(nr_opened_model_path()).is_empty(),
        OpenedView::Web => crate::web::ffi::opened_location().is_some(),
        OpenedView::Source => {
            matches!(text_form(), Some(TextForm::Source | TextForm::Prose))
        }
        OpenedView::Terminal | OpenedView::Details => false,
    });
    let runs = match view {
        OpenedView::Html => html,
        _ => String::new(),
    };
    NrOpenedView {
        view: view_kind(Some(view)),
        takes_keys: view.takes_keys(fills),
        path: lend(runs),
    }
}

/// Window frames (`window::layout`) in points from the top-left.
#[repr(C)]
pub struct NrWindowLayout {
    pub widgets: NrRect,
    pub title_bar: NrRect,
    /// Under the title bar: what settings and the first run fill.
    pub content: NrRect,
    /// The sidebar, down the content's left edge.
    pub sidebar: NrRect,
    /// The open file: beside the sidebar, or filling the content.
    pub opened: NrRect,
    /// The open file sits beside the sidebar.
    pub beside: bool,
    /// The sidebar is not drawn.
    pub sidebar_hidden: bool,
    /// The open file is not drawn.
    pub opened_hidden: bool,
}

/// Lays out a `width` × `height` window with the sidebar shown or put away and as wide as
/// the person left it (`NrShellView::sidebar_width`), the open file in
/// view `opened` (as `NrOpenedView::view`), and settings when shown.
#[no_mangle]
pub extern "C" fn nr_window_layout(
    width: f64,
    height: f64,
    sidebar_hidden: bool,
    sidebar_width: f64,
    opened: NrOpenedViewKind,
    settings: bool,
) -> NrWindowLayout {
    let laid = crate::window::layout(
        width,
        height,
        crate::window::Holds {
            widgets: with_columns(|columns| columns.widgets_show()).unwrap_or(false),
            sidebar_hidden,
            sidebar_width,
            opened: view_of(opened),
            settings,
        },
    );
    NrWindowLayout {
        widgets: rect(laid.widgets),
        title_bar: rect(Some(laid.title_bar)),
        content: rect(Some(laid.content)),
        sidebar: rect(Some(laid.sidebar)),
        opened: rect(Some(laid.opened)),
        beside: laid.beside,
        sidebar_hidden: laid.sidebar_hidden,
        opened_hidden: laid.opened_hidden,
    }
}

// MARK: A table file's view

/// Layout of the open table's view (`ffi::opened_table`) in `width` × `height`, with `sheet`
/// open (`nr_table_sheet`) and the pointer over tab `hovered` (`sheets::layout::View`, or `None`
/// with no table open): the background, any message replacing the grid, the grid's scroll area
/// and full size, and the sheet bar with its tabs.
pub fn table_view(
    sheet: usize,
    width: f64,
    height: f64,
    hovered: Option<usize>,
) -> Option<crate::sheets::layout::View> {
    crate::ffi::with_opened_table(|table| {
        crate::sheets::layout::view(
            table,
            sheet,
            width,
            height,
            hovered,
            &mut crate::text::typeset::width,
        )
    })
}

/// The visible cells of `sheet` in the grid region from (`x`, `y`), `width` × `height`
/// (`sheets::layout::Cell`s in draw order): each with its frame relative to the region
/// (`sheets::layout::from_view`), whether it is a heading on the muted background, and its text.
/// `None` with no table open. A database's visible rows are read from its file here
/// (`database::rows`), which caches the rows around them; a long file's are read on its own
/// thread, and a row not read yet is drawn empty (`table_waits`).
pub fn table_grid(
    sheet: usize,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Vec<crate::sheets::layout::Cell> {
    use crate::sheets::layout::{from_view, grid, rows_in_view, windowed, Table};
    let visible = crate::geometry::Rect::new(x, y, width, height);
    let read_in_view = crate::ffi::with_opened_table(|table| match table {
        Table::Database(workbook) | Table::Long(workbook) => workbook.sheets.get(sheet).cloned(),
        Table::Sheets(_) | Table::Unreadable(_) => None,
    })
    .flatten();
    if let Some(shown) = read_in_view {
        let rows = rows_in_view(visible, shown.row_count);
        let held = match crate::long::ffi::opened_long_table() {
            Some(long) => long.rows(rows.clone()),
            None => crate::ffi::opened_database_path().map_or_else(Vec::new, |path| {
                crate::sheets::database::rows(&path, sheet, rows.clone())
            }),
        };
        let cells = grid(
            &windowed(&shown, rows.start, held),
            visible,
            &mut crate::text::typeset::width,
        );
        return from_view(cells, visible);
    }
    crate::ffi::with_opened_table(|table| match table {
        Table::Sheets(workbook) => workbook.sheets.get(sheet).map_or_else(Vec::new, |shown| {
            from_view(
                grid(shown, visible, &mut crate::text::typeset::width),
                visible,
            )
        }),
        Table::Database(_) | Table::Long(_) | Table::Unreadable(_) => Vec::new(),
    })
    .unwrap_or_default()
}

/// Whether rows `table_grid` was asked for are still being read, so the view draws again.
pub fn table_waits() -> bool {
    crate::long::ffi::opened_long_table().is_some_and(|table| table.long().is_reading())
}

/// The marks of the charts of `sheet` that reach into the grid region from (`x`, `y`),
/// `width` × `height` (`sheets::layout::charts`), relative to the region as `table_grid`'s cells
/// are, in the order they are drawn: over the cells and under the pinned headings. Their data
/// colours stand out from the theme in effect. Empty with no table open.
pub fn table_charts(
    sheet: usize,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Vec<crate::sheets::chart::layout::Mark> {
    use crate::sheets::chart::layout::Look;
    let visible = crate::geometry::Rect::new(x, y, width, height);
    let (ground, mode) = {
        let theme = crate::app().theme.relock();
        (theme.background, theme.mode)
    };
    let look = Look {
        ground,
        mode,
        unnamed: crate::strings::text(
            crate::ffi::interface_language(),
            crate::strings::key::CHART_SERIES,
        ),
    };
    let marks = crate::ffi::with_opened_table(|table| {
        table.sheets().get(sheet).map_or_else(Vec::new, |shown| {
            crate::sheets::layout::charts(shown, visible, &look, &mut crate::text::typeset::width)
        })
    })
    .unwrap_or_default();
    marks
        .into_iter()
        .map(|mark| mark.moved(-visible.x, -visible.y))
        .collect()
}

/// The sheet tab at (`x`, `y`) in the open table's sheet bar, with `sheet` open; -1 for none.
#[no_mangle]
pub extern "C" fn nr_table_tab_at(sheet: usize, x: f64, y: f64) -> i64 {
    crate::ffi::with_opened_table(|table| {
        crate::sheets::layout::tab_at(table, sheet, x, y, &mut crate::text::typeset::width)
    })
    .flatten()
    .map_or(-1, |tab| tab as i64)
}

// MARK: The title bar

static TITLE_BAR: LazyLock<Mutex<crate::window::title_bar::TitleBar>> =
    LazyLock::new(Mutex::default);

fn with_title_bar<T>(action: impl FnOnce(&mut crate::window::title_bar::TitleBar) -> T) -> T {
    action(&mut TITLE_BAR.relock())
}

/// Title bar control frames (`title_bar::Layout`); a hidden control is all zero.
#[repr(C)]
pub struct NrTitleBar {
    /// The button that hides and shows the sidebar.
    pub sidebar: NrRect,
    /// The computer switcher (`title_bar::Switcher`): its frame, glyph and caret, where the
    /// computer's name starts and the room it has.
    pub computer: NrRect,
    pub computer_glyph: NrRect,
    pub computer_caret: NrRect,
    pub computer_label_x: f64,
    pub computer_label_width: f64,
    pub back: NrRect,
    pub forward: NrRect,
    pub home: NrRect,
    /// The visible part of the tab row.
    pub tabs: NrRect,
    /// The tabs overflow, so they are clipped and scroll.
    pub clipped: bool,
    /// The fades over the start and the end of the tab row where tabs are scrolled out of
    /// sight (`Layout::row_fades`); empty where none are.
    pub fade_before: NrRect,
    pub fade_after: NrRect,
    pub update: NrRect,
    pub menu: NrRect,
    /// How far the tabs are scrolled.
    pub offset: f64,
    /// How many tabs `nr_title_bar_tab` returns.
    pub tab_count: usize,
    /// The dragged tab, drawn over the others; -1 for none.
    pub carried: i64,
}

fn bar_of(layout: &crate::window::title_bar::Layout, carried: Option<usize>) -> NrTitleBar {
    let (fade_before, fade_after) = layout.row_fades();
    let computer = layout.computer;
    NrTitleBar {
        sidebar: rect(layout.sidebar),
        computer: rect(computer.map(|computer| computer.frame)),
        computer_glyph: rect(computer.map(|computer| computer.glyph)),
        computer_caret: rect(computer.map(|computer| computer.caret)),
        computer_label_x: computer.map_or(0.0, |computer| computer.label_x),
        computer_label_width: computer.map_or(0.0, |computer| computer.label_width),
        back: rect(layout.back),
        forward: rect(layout.forward),
        home: rect(layout.home),
        tabs: rect(layout.tabs_view),
        clipped: layout.clipped,
        fade_before: rect(fade_before),
        fade_after: rect(fade_after),
        update: rect(layout.update),
        menu: rect(layout.menu),
        offset: layout.offset,
        tab_count: layout.tabs.len(),
        carried: carried.map_or(-1, |tab| tab as i64),
    }
}

/// `count` widths at `widths`, or an empty slice when `count` is 0.
///
/// # Safety
/// `widths` must point to `count` values, or be null when `count` is 0.
unsafe fn widths_of<'a>(widths: *const f64, count: usize) -> &'a [f64] {
    if count == 0 {
        &[]
    } else {
        // SAFETY: the caller passes `count` values.
        unsafe { std::slice::from_raw_parts(widths, count) }
    }
}

/// Lays out the title bar for a window `width` wide. `computer` is how wide the shown
/// computer's name is, negative with no other computer to switch to. `titles` holds `count` tab name widths in
/// the tab font, and `shared` as many widths of the start each name shares with another tab's
/// (`title_bar::own_parts`), negative for a name that shares none. `update` shows the update
/// button. `pointer` is the pointer position, or null
/// when off the bar. `window_buttons` says whether the window buttons sit at the bar's left end
/// (they are hidden in full screen).
///
/// # Safety
/// `titles` and `shared` must each point to `count` values, or be null when `count` is 0.
/// `pointer` must point to one point, or be null.
#[no_mangle]
pub unsafe extern "C" fn nr_title_bar_lay_out(
    width: f64,
    computer: f64,
    titles: *const f64,
    shared: *const f64,
    count: usize,
    update: bool,
    pointer: *const crate::board::ffi::NrPoint,
    window_buttons: crate::window::title_bar::WindowButtons,
) -> NrTitleBar {
    // SAFETY: the caller passes `count` values in each.
    let (titles, shared) = unsafe { (widths_of(titles, count), widths_of(shared, count)) };
    let shared: Vec<Option<f64>> = shared
        .iter()
        .map(|&width| (width >= 0.0).then_some(width))
        .collect();
    let (closes, active, active_id) = with_columns(|columns| {
        (
            (0..count)
                .map(|tab| tab < columns.tab_count())
                .collect::<Vec<bool>>(),
            columns.active_tab().unwrap_or(count),
            columns.active_tab().map(|_| columns.active_tab_id()),
        )
    })
    .unwrap_or_else(|| (vec![false; count], 0, None));
    // SAFETY: the caller passes one point, or null.
    let pointer = unsafe { pointer.as_ref() }.map(|at| (at.x, at.y));
    with_title_bar(|bar| {
        bar.lay_out(&crate::window::title_bar::Shown {
            width,
            computer: (computer >= 0.0).then_some(computer),
            titles,
            shared: &shared,
            closes: &closes,
            pointer,
            active,
            active_id,
            update,
            window_buttons,
        });
        bar_of(bar.layout(), bar.carried())
    })
}

/// What the title bar's sidebar button shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarButton {
    /// A press hides or shows the sidebar: a drive shows, and not Settings, which has none.
    pub works: bool,
    /// The sidebar is put away and a session in it needs the person, other than the one the
    /// active tab shows. Its row can't say so then, and the button does.
    pub needs_you: bool,
}

pub fn sidebar_button() -> SidebarButton {
    let works = crate::menus::ffi::folder_shows();
    let hidden = with_columns(|columns| columns.sidebar_hidden()).unwrap_or(false);
    SidebarButton {
        works,
        needs_you: works
            && hidden
            && crate::sessions::list::needs_elsewhere(&crate::sessions::ffi::listed_rows()),
    }
}

/// Hides the sidebar, or shows it again (`Columns::toggle_sidebar`), while a drive shows.
pub fn toggle_sidebar() {
    if crate::menus::ffi::folder_shows() {
        with_columns(crate::columns::Columns::toggle_sidebar);
    }
}

/// What a press on the sidebar's button does, as the View menu says it; empty while it does
/// nothing.
fn sidebar_words() -> &'static str {
    if !crate::menus::ffi::folder_shows() {
        return "";
    }
    let hidden = with_columns(|columns| columns.sidebar_hidden()).unwrap_or(false);
    let words = crate::menus::sidebar_words(hidden);
    crate::strings::text(crate::ffi::interface_language(), words)
}

/// How a tab's name shows (`title_bar::Short`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrShort {
    /// All of it fits.
    Whole,
    /// It fades out over its end.
    Faded,
    /// It is cut in the middle, keeping its own part (`title_bar::own_parts`).
    Cut,
}

/// One tab from the last title bar layout.
#[repr(C)]
pub struct NrTitleBarTab {
    pub frame: NrRect,
    /// The glyph for the tab's content (`nr_tab_glyph`).
    pub glyph: NrRect,
    /// Where its name starts.
    pub label_x: f64,
    /// How the name is shortened (`title_bar::Short`). Faded, it is opaque up to `fade_start`
    /// and gone at `name_end`; cut, it ends by `name_end`.
    pub short: NrShort,
    pub fade_start: f64,
    pub name_end: f64,
    /// Its cross, drawn over the end of the name on hover (`close_shown`).
    pub close: NrRect,
    pub close_shown: bool,
}

/// # Safety
/// `out` must point to writable storage for one `NrTitleBarTab`.
#[no_mangle]
pub unsafe extern "C" fn nr_title_bar_tab(index: usize, out: *mut NrTitleBarTab) -> bool {
    with_title_bar(|bar| {
        let Some(tab) = bar.layout().tabs.get(index) else {
            return false;
        };
        use crate::window::title_bar::{Fade, Short};
        let (short, fade_start, name_end) = match tab.short {
            None => (NrShort::Whole, 0.0, 0.0),
            Some(Short::Faded(Fade { start, end })) => (NrShort::Faded, start, end),
            Some(Short::Cut { end }) => (NrShort::Cut, 0.0, end),
        };
        let placed = NrTitleBarTab {
            frame: rect(Some(tab.frame)),
            glyph: rect(Some(tab.glyph)),
            label_x: tab.label_x,
            short,
            fade_start,
            name_end,
            close: rect(tab.close.map(|close| close.frame)),
            close_shown: tab.close.is_some_and(|close| close.shown),
        };
        // SAFETY: the caller passes storage for one tab.
        unsafe { out.write(placed) };
        true
    })
}

/// The result of a wheel event on the title bar.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrBarScroll {
    /// Not over the tabs or no travel, so it passes on.
    PassOn,
    /// The tabs consume it without moving.
    Kept,
    /// The tabs moved and need a redraw.
    Moved,
}

/// Handles wheel travel `across` and `down` (positive is right and down) in `unit` (0 points,
/// 3 clicks) at (`x`, `y`) on the bar. The tab row moves as `title_bar::row_travel` says: by a
/// wheel click's larger axis, by a trackpad's sideways travel only.
#[no_mangle]
pub extern "C" fn nr_title_bar_scroll(
    x: f64,
    y: f64,
    across: f64,
    down: f64,
    unit: u32,
) -> NrBarScroll {
    let travel = crate::window::title_bar::row_travel(across, down, unit);
    // Only a scroll over the tabs moves them.
    with_title_bar(|bar| match bar.over_tabs(x, y) && travel != 0.0 {
        false => NrBarScroll::PassOn,
        true if bar.scroll(travel, unit) => NrBarScroll::Moved,
        true => NrBarScroll::Kept,
    })
}

/// A control of the title bar (`title_bar::Control`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrBarControl {
    /// The bar itself, which moves the window.
    Bar,
    /// The button that hides and shows the sidebar.
    Sidebar,
    /// The computer switcher.
    Computer,
    Back,
    Forward,
    Home,
    /// The update button.
    Update,
    /// The menu button.
    Menu,
    /// A tab's cross.
    Close,
    Tab,
}

/// The control at a point on the title bar.
#[repr(C)]
pub struct NrTitleBarHit {
    pub control: NrBarControl,
    /// The tab, for `Close` and `Tab`; -1 otherwise.
    pub tab: i64,
}

/// The tab under (`x`, `y`) in the last title bar layout, cross included.
pub(crate) fn title_bar_tab_at(x: f64, y: f64) -> Option<usize> {
    with_title_bar(|bar| bar.tab_at(x, y))
}

/// Handles a middle-button release at (`x`, `y`): closes the tab under it. Returns whether one closed.
#[no_mangle]
pub extern "C" fn nr_title_bar_middle_up(x: f64, y: f64) -> bool {
    match title_bar_tab_at(x, y) {
        Some(tab) if crate::ffi::nr_tab_closable(tab) => {
            crate::ffi::nr_tab_close(tab);
            true
        }
        _ => false,
    }
}

/// Holds tab `tab`, pressed at (`x`, `y`). It is dragged once the pointer moves
/// (`nr_title_bar_carry`).
#[no_mangle]
pub extern "C" fn nr_title_bar_hold(tab: usize, x: f64, y: f64) {
    with_title_bar(|bar| bar.hold(tab, x, y));
}

/// The result of dragging the held tab (`title_bar::Carry`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrBarCarry {
    /// No tab is dragged.
    Still,
    /// The tab follows the pointer; redraw the bar.
    Carried,
    /// The tab order changed; reload the tabs.
    Moved,
}

/// Moves the pressed pointer to (`x`, `y`) on a screen of `scale` pixels per point. The held tab
/// follows and the tabs reorder around it.
#[no_mangle]
pub extern "C" fn nr_title_bar_carry(x: f64, y: f64, scale: f64) -> NrBarCarry {
    match with_title_bar(|bar| bar.carry(x, y, scale)) {
        crate::window::title_bar::Carry::Still => NrBarCarry::Still,
        crate::window::title_bar::Carry::Carried => NrBarCarry::Carried,
        crate::window::title_bar::Carry::Moved(from, to) => {
            with_columns(|columns| columns.move_tab(from, to));
            NrBarCarry::Moved
        }
    }
}

/// Releases the held tab in place. Returns whether it was dragged.
#[no_mangle]
pub extern "C" fn nr_title_bar_let_go() -> bool {
    with_title_bar(crate::window::title_bar::TitleBar::let_go)
}

/// The top-left of window button `index` (0 close, 1 minimise, 2 zoom), from the window's
/// top-left, in the system's points (`screen_layout::window_button`).
#[no_mangle]
pub extern "C" fn nr_window_button_place(index: u32) -> crate::board::ffi::NrPoint {
    let size = crate::window::text_size::shown();
    let (x, y) = crate::window::screen_layout::window_button(index, size);
    crate::board::ffi::NrPoint { x, y }
}

/// How much larger than designed to draw the app in a window `width` by `height` of the system's
/// points: the person's text size, or the largest under it there is room for (`text_size::fit`).
#[no_mangle]
pub extern "C" fn nr_text_size_fit(width: f64, height: f64) -> f64 {
    let wanted = crate::ffi::with_appearance(|settings| settings.text_size);
    crate::window::text_size::fit(wanted, width, height)
}

#[no_mangle]
pub extern "C" fn nr_title_bar_hit(x: f64, y: f64) -> NrTitleBarHit {
    use crate::window::title_bar::Control;
    let (control, tab) = match with_title_bar(|bar| bar.hit(x, y)) {
        Control::Bar => (NrBarControl::Bar, -1),
        Control::Sidebar => (NrBarControl::Sidebar, -1),
        Control::Computer => (NrBarControl::Computer, -1),
        Control::Back => (NrBarControl::Back, -1),
        Control::Forward => (NrBarControl::Forward, -1),
        Control::Home => (NrBarControl::Home, -1),
        Control::Update => (NrBarControl::Update, -1),
        Control::Menu => (NrBarControl::Menu, -1),
        Control::Close(tab) => (NrBarControl::Close, tab as i64),
        Control::Tab(tab) => (NrBarControl::Tab, tab as i64),
    };
    NrTitleBarHit { control, tab }
}

/// The tooltip for the control at (`x`, `y`), with its `frame`; empty for none. `update` is the
/// update button's current label.
///
/// # Safety
/// `update` must point to a NUL-terminated string; `frame` to writable storage for one rect.
#[no_mangle]
pub unsafe extern "C" fn nr_title_bar_tooltip(
    x: f64,
    y: f64,
    update: *const c_char,
    frame: *mut NrRect,
) -> NrText {
    // SAFETY: the caller passes a NUL-terminated string.
    let update = unsafe { text_of(update) };
    let (back, forward) = (
        crate::ffi::nr_tab_can_go_back(),
        crate::ffi::nr_tab_can_go_forward(),
    );
    let tips = crate::window::title_bar::Tips {
        can_go_back: back,
        can_go_forward: forward,
        sidebar: sidebar_words(),
        update: &update,
    };
    let said = with_title_bar(|bar| bar.tooltip(x, y, &tips));
    let (place, words) = said.map_or((None, String::new()), |(place, words)| (Some(place), words));
    // SAFETY: the caller passes storage for one rect.
    unsafe { frame.write(rect(place)) };
    lend(words)
}

// MARK: The rows of the tree

/// The tree's rows, top first, borrowed until the next call here that returns rows.
#[repr(C)]
pub struct NrRows {
    pub rows: *const usize,
    pub count: usize,
    /// For a selection, the focus row keys act from; -1 for none.
    pub focus: i64,
}

fn lend_rows(rows: Vec<usize>, focus: Option<usize>) -> NrRows {
    static LENT: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    let mut lent = LENT.relock();
    *lent = rows;
    NrRows {
        rows: lent.as_ptr(),
        count: lent.len(),
        focus: focus.map_or(-1, |row| row as i64),
    }
}

/// Runs a selection change, which may show a file beside the sidebar.
fn changing<T: Default>(
    change: impl FnOnce(&mut crate::columns::Columns) -> crate::workspace::DriveResult<T>,
) -> T {
    let changed = with_columns(|columns| {
        change(columns).unwrap_or_else(|error| {
            eprintln!("the selection did not open: {error}");
            T::default()
        })
    });
    changed.unwrap_or_default()
}

/// The tree's selected rows and focus row.
#[no_mangle]
pub extern "C" fn nr_rows_selected() -> NrRows {
    let selected = with_columns(|columns| columns.selection()).unwrap_or_default();
    lend_rows(selected.rows, selected.focus)
}

/// Tab width in spaces for source files.
#[no_mangle]
pub extern "C" fn nr_source_tab_spaces() -> u32 {
    crate::window::SOURCE_TAB_SPACES
}

/// Where a file drag lands.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrDropPlace {
    Nowhere,
    /// Into the folder at the row.
    Folder,
    /// To the running terminal at the row.
    Terminal,
    /// Into the drive's own folder.
    Shown,
}

/// Where a drag of the tree's own rows `ids` (one per line) lands over `row` of the tree as
/// last loaded (-1 for empty space or between rows), per `list::moves::drop_place`. An "Empty
/// folder" placeholder row counts as empty space.
///
/// # Safety
/// `ids` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_list_drop_place(ids: *const c_char, row: i64) -> NrDropPlace {
    use crate::list::moves::{drop_place, Drop, Over};
    // SAFETY: the caller passes a NUL-terminated string.
    let ids = crate::ffi::ids_of(&unsafe { text_of(ids) });
    let takes = crate::ffi::takes_references_now();
    let over = usize::try_from(row).ok().and_then(|row| {
        let rows = crate::app().list_rows.relock();
        let shown = rows.get(row).filter(|shown| shown.placeholder.is_none())?;
        Some((
            row,
            shown.entry.id.clone(),
            shown.entry.kind == crate::workspace::EntryKind::Folder,
            takes(&shown.entry),
        ))
    });
    let over = over
        .as_ref()
        .map(|(row, id, folder, takes_references)| Over {
            row: *row,
            id,
            folder: *folder,
            takes_references: *takes_references,
        });
    let place = with_columns(|columns| {
        // Both branches read the same drive, but only one runs.
        let columns = std::cell::RefCell::new(columns);
        drop_place(
            &ids,
            over,
            |target| columns.borrow_mut().list_drop_takes(&ids, Some(target)),
            || columns.borrow_mut().list_drop_takes(&ids, None),
        )
    });
    match place {
        Some(Drop::Folder(_)) => NrDropPlace::Folder,
        Some(Drop::Terminal(_)) => NrDropPlace::Terminal,
        Some(Drop::Shown) => NrDropPlace::Shown,
        Some(Drop::Nowhere) | None => NrDropPlace::Nowhere,
    }
}

/// Handles a click released on `row` of the tree (-1 for the space below the rows) with `held`
/// modifiers (`menus::COMMAND`…); ⇧, ⌘ and Control choose how it selects (`row_pointer`). The
/// shell then shows the selection; one file selected alone shows beside the sidebar.
#[no_mangle]
pub extern "C" fn nr_rows_press(row: i64, held: u32) {
    use crate::menus::{COMMAND, CONTROL, SHIFT};
    let mode =
        crate::list::row_pointer::mode(held & SHIFT != 0, held & COMMAND != 0, held & CONTROL != 0);
    changing(|columns| columns.press_row(usize::try_from(row).ok(), mode));
}

/// The items a drag starting on `row` carries (`Columns::pick_up_rows`); none when nothing may
/// be dragged. The shell then shows the selection, which pick-up may have changed.
#[no_mangle]
pub extern "C" fn nr_rows_pick_up(row: usize) -> NrRows {
    lend_rows(
        with_columns(|columns| columns.pick_up_rows(row)).unwrap_or_default(),
        None,
    )
}

/// Handles a right click on `row` (-1 for empty space): updates the selection and returns the
/// rows the menu applies to, none for empty space (`Columns::context_rows`).
#[no_mangle]
pub extern "C" fn nr_rows_context(row: i64) -> NrRows {
    let rows = with_columns(|columns| columns.context_rows(usize::try_from(row).ok()));
    lend_rows(rows.unwrap_or_default(), None)
}

/// What a key in the tree asks the shell to do (`NrRowKey::intent`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrRowIntent {
    /// The rows ignore the key, so it passes on.
    PassOn,
    /// Show the core's selection, scrolling `row` into view unless it is -1.
    Selection,
    /// A folder opened or closed in place; reload the tree.
    Reload,
    /// Open `row`.
    Open,
    /// Rename `row`.
    Rename,
    /// ⌘⌫ or Delete: the shell trashes the selected files immediately, without confirmation,
    /// via `menus::ffi::nr_drive_edit(NrDriveEdit::Trash)`, and shows the result.
    Trash,
}

/// The result of a key in the tree (`row_keys`). A `row` of -1 with `Open` or `Rename` does
/// nothing.
#[repr(C)]
pub struct NrRowKey {
    pub intent: NrRowIntent,
    pub row: i64,
}

fn key_of(press: NrKeyPress) -> crate::list::row_keys::Key {
    use crate::list::row_keys::Key;
    match press.key {
        NrKey::Right => Key::Right,
        NrKey::Left => Key::Left,
        NrKey::Down => Key::Down,
        NrKey::Up => Key::Up,
        NrKey::Return => Key::Return,
        NrKey::F2 => Key::F2,
        NrKey::Space => Key::Space,
        NrKey::Delete => Key::Delete,
        NrKey::Backspace => Key::Backspace,
        NrKey::Escape => Key::Escape,
        NrKey::Home => Key::Home,
        NrKey::End => Key::End,
        _ => press.typed().map_or(Key::Other, Key::Character),
    }
}

/// Handles a key in the tree. Selection changes happen here; what the shell must do is
/// returned.
#[no_mangle]
pub extern "C" fn nr_rows_key(press: NrKeyPress) -> NrRowKey {
    use crate::list::row_keys::{list_intent, Intent};
    let held = crate::page::keys::held(press.held);
    let answer = NrRowKey::answer;
    let focus = || with_columns(|columns| columns.selection().focus).flatten();
    match list_intent(key_of(press), held) {
        None => answer(NrRowIntent::PassOn, None),
        Some(Intent::Move(direction, reach)) => {
            let range = reach == crate::list::row_keys::Reach::Range;
            let to = changing(|columns| columns.step_rows(direction, range));
            answer(NrRowIntent::Selection, to)
        }
        Some(Intent::Clear) => {
            changing(|columns| columns.clear_rows());
            answer(NrRowIntent::Selection, None)
        }
        Some(Intent::SelectAll) => {
            changing(|columns| columns.select_all_rows());
            answer(NrRowIntent::Selection, None)
        }
        Some(step @ (Intent::Expand | Intent::Collapse)) => match focus() {
            Some(row) => step_list_row(row, step),
            None => answer(NrRowIntent::Selection, None),
        },
        Some(Intent::Open) => answer(NrRowIntent::Open, focus()),
        Some(Intent::Rename) => answer(
            NrRowIntent::Rename,
            with_columns(|columns| columns.rename_row()).flatten(),
        ),
        Some(Intent::Delete) => answer(NrRowIntent::Trash, None),
        Some(Intent::TypeAhead(letter)) => answer(
            NrRowIntent::Selection,
            changing(|columns| columns.type_ahead(letter, std::time::Instant::now())),
        ),
    }
}

impl NrRowKey {
    fn answer(intent: NrRowIntent, row: Option<usize>) -> Self {
        Self {
            intent,
            row: row.map_or(-1, |row| row as i64),
        }
    }
}

/// → or ← (`step`) on the tree's focused `row`: opens or closes a folder in place, or moves
/// focus to its first file or to the folder it is in.
fn step_list_row(row: usize, step: crate::list::row_keys::Intent) -> NrRowKey {
    use crate::columns::ListStep;
    let decided = {
        let rows = crate::app().list_rows.relock();
        if step == crate::list::row_keys::Intent::Expand {
            crate::columns::list_expand_step(&rows, row)
        } else {
            crate::columns::list_collapse_step(&rows, row)
        }
    };
    match decided {
        ListStep::Toggle(id) => {
            with_columns(|columns| columns.toggle_expanded(&id));
            watch_open_columns();
            NrRowKey::answer(NrRowIntent::Reload, None)
        }
        ListStep::Focus(row) => {
            changing(|columns| columns.focus_row(row));
            NrRowKey::answer(NrRowIntent::Selection, Some(row))
        }
        ListStep::Stay => NrRowKey::answer(NrRowIntent::Selection, None),
    }
}

// MARK: A scroller the app draws

/// A scroller the app draws itself, as the GPUI shell's tree and sessions list do
/// (`scroller::Scroller`): a clamped offset and an overlay scrollbar. Times are seconds on the
/// platform's monotonic clock; frames are in window points. Free it with `nr_scroller_free`.
pub struct NrScroller(crate::scroll::scroller::Scroller);

/// One wheel or trackpad event over a scroller (`scroller::Travel`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrScrollerTravel {
    /// A wheel that moves in clicks.
    Clicks,
    /// Trackpad points: finger travel, or system momentum after lift-off.
    Points,
}

/// How to draw a scroller's overlay scrollbar now (`scroller::Bar`): the fully rounded knob and
/// its opacity (0 hides it).
#[repr(C)]
pub struct NrScrollerBar {
    pub knob: NrRect,
    pub knob_opacity: f64,
}

fn frame_of(rect: NrRect) -> Frame {
    Frame {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

/// A new scroller at offset 0 with no extent.
#[no_mangle]
pub extern "C" fn nr_scroller_new() -> *mut NrScroller {
    Box::into_raw(Box::new(NrScroller(
        crate::scroll::scroller::Scroller::default(),
    )))
}

/// # Safety
/// `scroller` must be null or a scroller from `nr_scroller_new`; it is not used again.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_free(scroller: *mut NrScroller) {
    if !scroller.is_null() {
        // SAFETY: the caller hands over a scroller from `nr_scroller_new`.
        drop(unsafe { Box::from_raw(scroller) });
    }
}

/// Sets the extent to `shown` points of `length`, clamping the offset.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_set_extent(
    scroller: *mut NrScroller,
    shown: f64,
    length: f64,
) {
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }.0.set_extent(shown, length);
}

/// How far the scroller is scrolled.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_offset(scroller: *const NrScroller) -> f64 {
    // SAFETY: the caller passes a live scroller.
    unsafe { &*scroller }.0.offset()
}

/// Jumps to `offset`, clamped to the ends, as a programmatic scroll.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_scroll_to(scroller: *mut NrScroller, offset: f64) {
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }.0.scroll_to(offset);
}

/// Scrolls just far enough to show `start..end` (`scroll::route::reveal`).
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_reveal(scroller: *mut NrScroller, start: f64, end: f64) {
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }.0.reveal(start, end);
}

/// Applies a wheel or trackpad event at `now`, moving `down` clicks or points. True when it
/// moved.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_wheel(
    scroller: *mut NrScroller,
    travel: NrScrollerTravel,
    down: f64,
    now: f64,
) -> bool {
    use crate::scroll::scroller::Travel;
    let travel = match travel {
        NrScrollerTravel::Clicks => Travel::Clicks,
        NrScrollerTravel::Points => Travel::Points,
    };
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }.0.wheel(travel, down, now)
}

/// Shows the scrollbar at `now` without scrolling, when there is more than shows
/// (`Scroller::flash`). True when it shows.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_flash(scroller: *mut NrScroller, now: f64) -> bool {
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }.0.flash(now)
}

/// True while the scrollbar is still visible at `now`, so the shell redraws next frame.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_tick(scroller: *const NrScroller, now: f64) -> bool {
    // SAFETY: the caller passes a live scroller.
    unsafe { &*scroller }.0.tick(now)
}

/// The overlay scrollbar over the scroller's frame `view` at `now`.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_bar(
    scroller: *const NrScroller,
    view: NrRect,
    now: f64,
) -> NrScrollerBar {
    // SAFETY: the caller passes a live scroller.
    let bar = unsafe { &*scroller }.0.bar(frame_of(view), now);
    NrScrollerBar {
        knob: rect(Some(bar.knob)),
        knob_opacity: bar.knob_opacity,
    }
}

/// Handles the pointer moving to (`x`, `y`) over frame `view` at `now`: a held knob follows it,
/// and the scrollbar widens over the track. True when the scrollbar changed.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_pointer(
    scroller: *mut NrScroller,
    x: f64,
    y: f64,
    view: NrRect,
    now: f64,
) -> bool {
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }
        .0
        .pointer(x, y, frame_of(view), now)
}

/// Handles a press at `y` over frame `view` at `now`: grabs the knob, or jumps it there on the
/// track. True when the scrollbar took the press.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_press(
    scroller: *mut NrScroller,
    y: f64,
    view: NrRect,
    now: f64,
) -> bool {
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }.0.press(y, frame_of(view), now)
}

/// Handles button release at `now`, freeing a held knob. True when it was held.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_release(scroller: *mut NrScroller, now: f64) -> bool {
    // SAFETY: the caller passes a live scroller.
    unsafe { &mut *scroller }.0.release(now)
}

/// Whether the scroller's knob is held.
///
/// # Safety
/// `scroller` must be a scroller from `nr_scroller_new`.
#[no_mangle]
pub unsafe extern "C" fn nr_scroller_held(scroller: *const NrScroller) -> bool {
    // SAFETY: the caller passes a live scroller.
    unsafe { &*scroller }.0.is_held()
}

#[cfg(test)]
mod tests {
    use super::opened_identity;
    use crate::columns::Columns;
    use crate::workspace::Workspace;
    use std::fs;

    #[test]
    fn two_files_of_one_name_are_shown_as_two_files() {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        for folder in ["First", "Second"] {
            fs::create_dir_all(root.path().join(folder)).expect("folder");
            fs::write(root.path().join(folder).join("index.html"), b"<p>x</p>").expect("page");
        }
        let workspace = Workspace::open(root.path(), metadata.path()).expect("open");
        let mut columns = Columns::open(workspace).expect("columns");
        let pages: Vec<std::path::PathBuf> = ["First", "Second"]
            .iter()
            .map(|folder| root.path().join(folder).join("index.html"))
            .collect();
        columns.go_to_path(&pages[0]).expect("the first");
        let first = opened_identity(&columns).expect("a file is open");
        let first_title = columns.opened().expect("open").title.clone();
        columns.go_to_path(&pages[1]).expect("the second");
        let second = opened_identity(&columns).expect("a file is open");
        assert_eq!(columns.opened().expect("open").title, first_title);
        assert_ne!(first, second);
    }
}
