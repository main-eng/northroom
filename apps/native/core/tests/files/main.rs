//! The core read from outside, as a shell reads it: files other programs wrote, and recorded
//! results. One program for all of them, since each program links the whole core again. A test
//! that starts the app's own state has a program of its own beside this folder.

mod charts;
mod deck;
mod directory;
mod flow;
mod font;
mod inline_edit_parity;
mod list_parity;
mod mesh;
mod opendocument;
mod page_media_parity;
mod sidebar_timing;
mod strings_parity;
mod theme_parity;
mod update_parity;
mod workbook_edit;
mod workbook_parity;
mod xls;
