//! The GPUI shell's components. The core decides what each shows, where it goes and what using
//! it does; a component draws that and forwards input. Positions come from the core's layouts,
//! so components are placed at a frame rather than laid out by GPUI.

#[cfg(target_os = "macos")]
pub mod app_icon;
pub mod at_work;
pub mod backdrop;
pub mod colour_art;
pub mod core;
pub mod display;
pub mod draw;
pub mod fonts;
pub mod frames;
pub mod hosted;
pub mod hosted_input;
pub mod icons;
pub mod materials;
pub mod microphone;
pub mod miniature;
pub mod nr;
pub mod platform;
pub mod scene;
pub mod signs;
#[cfg(not(target_os = "macos"))]
pub mod sound;
pub mod svg_picture;
pub mod text;
pub mod theme;
pub mod title;
pub mod wake;
pub mod zoom;

pub mod controls;
pub mod lists;

// Overlays: tooltips, menus, dialogs and notices.
pub mod dialog;
pub mod keys;
pub mod layer;
pub mod look;
pub mod menu;
pub mod menu_model;
pub mod motion;
pub mod popover;
pub mod text_menu;
pub mod toast;
pub mod tooltip;
