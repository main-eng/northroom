//! View state only the window knows, for a check's `ev:observe` and `ev:state`. Mirrors the
//! core's `script::Probe` field for field. Each screen fills its part (`Screen::probe`); the core
//! adds its own state and writes the line (`nr_script_observe`, `nr_script_state`).

use serde::Serialize;

#[derive(Serialize, Default, Debug)]
pub struct Probe {
    pub settings: bool,
    /// The tree's rows.
    pub rows: Vec<String>,
    /// The tree's selected rows.
    pub selected: Vec<String>,
    pub expanded: Vec<String>,
    pub renaming: bool,
    pub menus: Vec<Vec<String>>,
    pub dialog: String,
    pub keys: String,
    /// The view showing the open file, and whether it sits beside the sidebar.
    pub file: String,
    pub beside: bool,
    /// The selection as one line, the overlays above the window, and the focused view.
    pub said: String,
    pub over: String,
    /// The first run's step, the theme that is on, and what it says.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub first_run: Vec<String>,
}

impl Probe {
    pub fn json(&self) -> String {
        serde_json::to_string(self).expect("a probe is plain data")
    }
}
