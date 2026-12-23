//! Files shown as sheets: delimited text, Excel and OpenDocument workbooks, SQLite databases, and
//! contacts and calendar events.

pub mod archive;
pub mod block;
pub mod chart;
pub mod database;
pub mod delimited;
pub mod directory;
pub mod ffi;
pub mod formula;
pub mod layout;
pub mod opendocument;
mod recalc;
pub mod spreadsheet;
pub(crate) mod sqlite;
pub mod workbook;
pub mod workbook_edit;
pub mod xls;
