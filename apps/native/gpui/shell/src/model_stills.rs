//! Stills of 3D models for the drive views. The core draws each on a thread of its own and
//! keeps it as a PNG (`core/src/model_still.rs`); this starts it, waking the windows when a still
//! changes. Views read stills as picture files off the UI thread
//! (`kit::lists::thumbs::picture_file`).

use gpui::App;
use northroom_core::model_still;

/// Starts drawing the stills the views ask for, for the life of the app.
pub fn start(_: &mut App) {
    model_still::start(kit::wake::wake);
}
