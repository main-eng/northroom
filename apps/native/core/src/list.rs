//! The tree's rows and the words about a file: where a row's parts sit, Finder-style sizes
//! and dates, kinds and glyphs. `tests/list_parity.rs` checks the sizes against recorded ones.

pub mod moves;
pub mod row_keys;
pub mod row_pointer;

use crate::workspace::{EntryKind, FileFamily};

const BYTE_UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Formats a size as Finder does: decimal units, one decimal place from MB up, "--" if unknown.
pub fn format_size(size_bytes: Option<u64>) -> String {
    let Some(bytes) = size_bytes else {
        return "--".to_owned();
    };
    if bytes == 0 {
        return "Zero bytes".to_owned();
    }
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < BYTE_UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit <= 1 {
        // Halves round up.
        format!("{} {}", (value + 0.5).floor(), BYTE_UNITS[unit])
    } else {
        // A half rounds up; Rust's formatting rounds it to even.
        let tenths = (value * 10.0 + 0.5).floor() as u64;
        format!("{}.{} {}", tenths / 10, tenths % 10, BYTE_UNITS[unit])
    }
}

/// A moment in the local time zone and calendar.
pub(crate) struct Local {
    pub(crate) year: i32,
    /// 0 for January.
    pub(crate) month: usize,
    pub(crate) day: i32,
    pub(crate) hour: i32,
    pub(crate) minute: i32,
    pub(crate) second: i32,
}

pub(crate) fn local(seconds: i64) -> Option<Local> {
    let mut parts: libc::tm = unsafe { std::mem::zeroed() };
    let time: libc::time_t = seconds;
    // SAFETY: both pointers are to live values of the right types.
    #[cfg(unix)]
    let read = !unsafe { libc::localtime_r(&time, &mut parts) }.is_null();
    // SAFETY: as above.
    #[cfg(windows)]
    let read = unsafe { libc::localtime_s(&mut parts, &time) } == 0;
    if !read {
        return None;
    }
    Some(Local {
        year: parts.tm_year + 1900,
        month: parts.tm_mon as usize,
        day: parts.tm_mday,
        hour: parts.tm_hour,
        minute: parts.tm_min,
        second: parts.tm_sec,
    })
}

/// A time of day as Finder says it: "3:58 PM".
pub fn clock_of(hour: u32, minute: u32) -> String {
    let twelve = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!(
        "{twelve}:{minute:02} {}",
        if hour < 12 { "AM" } else { "PM" }
    )
}

/// A day of a year not far off, with no year: "Jan 5". `month` counts from 0.
pub fn month_day(month: usize, day: u32) -> String {
    format!("{} {day}", MONTHS[month.min(11)])
}

/// A day and time as Finder says it: "Oct 10, 2026 at 3:58 PM". `month` counts from 0.
pub fn dated(month: usize, day: u32, year: i64, clock: &str) -> String {
    format!("{} {day}, {year} at {clock}", MONTHS[month.min(11)])
}

/// The Kind column text, as Finder would word it.
pub fn describe_kind(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Folder => "Folder",
        EntryKind::Page => "Page",
        EntryKind::Terminal => "Terminal",
        EntryKind::Web => "Web Page",
        EntryKind::Image => "Image",
        EntryKind::Video => "Video",
        EntryKind::Audio => "Audio",
        EntryKind::File => "File",
    }
}

/// The text after the last dot of a name, or the whole name if it has none (`Makefile`; `.zshrc`
/// gives `zshrc`). Picks the syntax highlighting grammar.
pub fn name_extension(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// The label on the drag chip: the file name for one file, or "3 items" for several.
pub fn drag_label(count: usize, first_title: &str) -> String {
    let only = first_title.trim();
    match count {
        0 | 1 if only.is_empty() => "1 item".to_owned(),
        0 | 1 => only.to_owned(),
        _ => format!("{count} items"),
    }
}

/// Horizontal positions of a row's parts, in points from the sidebar's left: the 12 pt caret,
/// the 24 pt icon slot, the name, the rename field, and the placeholder text for an open
/// folder's contents.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowLayout {
    pub caret: f64,
    pub icon: f64,
    pub name: f64,
    pub rename: f64,
    pub placeholder: f64,
    /// Row height, which is also the row pitch and the hit height.
    pub height: f64,
    /// The gap between one row's bar and the next (the selection's bar or the hover's), half
    /// of it above the bar and half below: the bar is `height - gap` tall.
    pub gap: f64,
}

/// How tall a row's bar is in the tree and in the sessions list.
const BAR: f64 = 28.0;

/// The gap between one row's bar and the next, so a selected row and the row under the pointer
/// next to it read as two.
const GAP: f64 = 2.0;

/// Row height in the tree and in the sessions list: a bar and the gap to the next.
pub const ROW: f64 = BAR + GAP;

/// Indent per level of folder nesting in the tree.
const DEPTH_INDENT: f64 = 16.0;
/// The indent per level past the levels that leave a name `NAME_ROOM`: still a step in, so the
/// nesting reads, but small enough that a folder many levels deep still shows its name.
const DEEP_INDENT: f64 = 6.0;
/// The room a row's name keeps before deeper levels step in by `DEEP_INDENT` only.
const NAME_ROOM: f64 = 96.0;
/// A row's name starts this far past its indent, and its bar ends this far before the tree's
/// right edge.
const NAME_START: f64 = 54.0;
const ROW_END: f64 = 6.0;

/// A row of the tree `depth` folders deep in a tree `width` wide: the caret 8 pt in, the icon
/// slot 4 pt after it, then the name 6 pt after the icon. The rename field starts 4 pt before
/// the name so its text lines up with it, and the placeholder lines up with the icons of the
/// folder's files.
pub fn list_row_layout(depth: u32, width: f64) -> RowLayout {
    let indent = depth_indent(depth, width);
    RowLayout {
        caret: indent + 8.0,
        icon: indent + 24.0,
        name: indent + NAME_START,
        rename: indent + 50.0,
        placeholder: indent + 32.0,
        height: ROW,
        gap: GAP,
    }
}

/// How far in a row `depth` folders deep starts in a tree `width` wide: `DEPTH_INDENT` a level
/// while its name keeps `NAME_ROOM`, then `DEEP_INDENT` a level, as an outline in a narrow
/// sidebar steps in less the deeper it goes.
fn depth_indent(depth: u32, width: f64) -> f64 {
    let room = (width - NAME_START - ROW_END - NAME_ROOM).max(0.0);
    let full = (room / DEPTH_INDENT).floor().min(f64::from(depth));
    full * DEPTH_INDENT + (f64::from(depth) - full) * DEEP_INDENT
}

/// A row of the sessions list `depth` folders deep (a row of another computer's drive; 0 for any
/// other) in a sidebar `width` wide: its mark and name in the same columns as a tree row's icon
/// and name, so the sidebar reads as one list from top to bottom, with its close button 23 pt
/// before the right edge, however wide the sidebar is dragged.
pub fn session_row_layout(depth: u32, width: f64) -> RowLayout {
    RowLayout {
        caret: width - 23.0,
        ..list_row_layout(depth, width)
    }
}

pub use crate::glyph::Glyph;

/// The glyph for a file of `kind` when no picture is drawn: in a row's icon slot, under a picture
/// still loading, and in the details pane. Pages use the generic sheet; source code and archives
/// have their own.
pub fn file_glyph(kind: EntryKind, family: FileFamily) -> Glyph {
    match kind {
        EntryKind::Folder => Glyph::Folder,
        EntryKind::Terminal => Glyph::TerminalWindow,
        EntryKind::Web => Glyph::Globe,
        EntryKind::Image => Glyph::Image,
        EntryKind::Video => Glyph::FilmStrip,
        EntryKind::Audio => Glyph::MusicNote,
        EntryKind::Page => Glyph::FileText,
        EntryKind::File => match family {
            FileFamily::Code => Glyph::FileCode,
            FileFamily::Archive => Glyph::FileZip,
            FileFamily::Other => Glyph::File,
        },
    }
}

/// Formats seconds to a tenth, dropping `.0`: "12 s", "3.5 s".
pub fn format_duration(seconds: f64) -> String {
    let tenths = (seconds * 10.0 + 0.5).floor() / 10.0;
    if tenths.fract() == 0.0 {
        format!("{tenths:.0} s")
    } else {
        format!("{tenths:.1} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_is_coloured_by_what_its_name_ends_in() {
        assert_eq!(name_extension("main.rs"), "rs");
        assert_eq!(name_extension("archive.tar.gz"), "gz");
        assert_eq!(name_extension("Makefile"), "Makefile");
        assert_eq!(name_extension(".zshrc"), "zshrc");
        assert_eq!(name_extension("notes."), "");
    }

    #[test]
    fn a_drag_chip_names_one_file_or_counts_several() {
        assert_eq!(drag_label(1, " cut.mp4 "), "cut.mp4");
        assert_eq!(drag_label(1, "  "), "1 item");
        assert_eq!(drag_label(3, "cut.mp4"), "3 items");
    }

    #[test]
    fn a_tree_row_moves_in_16_for_each_open_folder_it_is_inside() {
        assert_eq!(
            list_row_layout(0, 240.0),
            RowLayout {
                caret: 8.0,
                icon: 24.0,
                name: 54.0,
                rename: 50.0,
                placeholder: 32.0,
                height: 30.0,
                gap: 2.0
            }
        );
        assert_eq!(list_row_layout(2, 240.0).caret, 40.0);
        assert_eq!(list_row_layout(2, 240.0).name, 86.0);
        assert_eq!(list_row_layout(2, 240.0).placeholder, 64.0);
    }

    #[test]
    fn a_deep_row_steps_in_less_so_its_name_still_shows() {
        // 240 pt leaves 84 pt to indent by: five full levels, then 6 pt a level.
        let name = |depth| list_row_layout(depth, 240.0).name;
        assert_eq!(name(5), 134.0);
        assert_eq!(name(6), 140.0);
        assert_eq!(name(9), 158.0, "76 pt left for the name, not 36");
        assert!(name(9) - name(8) > 0.0, "each level still steps in");
        // A wider sidebar keeps full steps deeper.
        assert_eq!(list_row_layout(9, 400.0).name, 198.0);
        // No room at all: every level steps in by the small step.
        assert_eq!(list_row_layout(3, 0.0).name, 72.0);
    }

    #[test]
    fn a_session_row_is_as_tall_as_a_tree_row() {
        assert_eq!(
            session_row_layout(0, 240.0).height,
            list_row_layout(0, 240.0).height
        );
        assert_eq!(
            session_row_layout(0, 240.0).gap,
            list_row_layout(0, 240.0).gap
        );
        assert_eq!(
            crate::window::SESSION_ROW_HEIGHT,
            list_row_layout(0, 240.0).height
        );
    }

    #[test]
    fn a_session_rows_mark_and_name_line_up_with_a_tree_rows_icon_and_name() {
        for width in [180.0, 240.0, 520.0] {
            for depth in [0, 1, 3] {
                let (session, tree) = (
                    session_row_layout(depth, width),
                    list_row_layout(depth, width),
                );
                assert_eq!(session.icon, tree.icon, "{depth} deep, {width} wide");
                assert_eq!(session.name, tree.name, "{depth} deep, {width} wide");
            }
        }
    }

    #[test]
    fn a_session_rows_close_button_keeps_to_the_right_edge() {
        assert_eq!(session_row_layout(0, 240.0).caret, 217.0);
        assert_eq!(session_row_layout(0, 420.0).caret, 397.0);
        assert_eq!(session_row_layout(2, 240.0).caret, 217.0);
    }

    #[test]
    fn a_file_without_a_picture_shows_its_kinds_glyph() {
        let other = FileFamily::Other;
        assert_eq!(file_glyph(EntryKind::Folder, other), Glyph::Folder);
        // A page is a sheet with lines, apart from a file of no known kind.
        assert_eq!(file_glyph(EntryKind::Page, other), Glyph::FileText);
        assert_eq!(file_glyph(EntryKind::File, other), Glyph::File);
        assert_eq!(
            file_glyph(EntryKind::File, FileFamily::Code),
            Glyph::FileCode
        );
        assert_eq!(
            file_glyph(EntryKind::File, FileFamily::Archive),
            Glyph::FileZip
        );
        assert_eq!(file_glyph(EntryKind::File, other), Glyph::File);
        assert_eq!(file_glyph(EntryKind::Video, other), Glyph::FilmStrip);
        assert_eq!(
            file_glyph(EntryKind::Terminal, other).name(),
            "terminalWindow"
        );
        assert_eq!(FileFamily::of_extension("zip"), FileFamily::Archive);
        assert_eq!(FileFamily::of_extension("rs"), FileFamily::Code);
        assert_eq!(FileFamily::of_extension("pdf"), FileFamily::Other);
        assert_eq!(
            FileFamily::of_path(std::path::Path::new("Old/Archive.ZIP")),
            FileFamily::Archive
        );
    }
}
