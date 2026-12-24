//! How a drive looks beyond the files in it: how its Home is laid out, and the icons chosen for
//! its files. A drive shown on another computer looks the same there (ADR-0032).

use super::widgets::{KeptDock, Past};
use super::Columns;
use crate::settings::icons::{Change, Icons};

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DriveLook {
    pub widgets: KeptDock,
    #[serde(default)]
    pub icons: Icons,
}

impl Columns {
    pub(crate) fn look(&self) -> DriveLook {
        DriveLook {
            widgets: self.kept_widgets().unwrap_or_default(),
            icons: self.workspace.icons().clone(),
        }
    }

    /// The drive is to look as `look` says, which another computer that shows it asked for. What
    /// it does to the widgets is one change, which can be taken back.
    pub(crate) fn take_look(&mut self, look: DriveLook) {
        self.workspace.take_icons(look.icons);
        if look.widgets != self.look().widgets {
            self.lay_widgets(look.widgets);
        }
    }

    /// Chooses the icon of the file `id`, or of its kind (`Workspace::set_icon`).
    pub(crate) fn set_icon(
        &mut self,
        id: &str,
        change: Change,
        language: &str,
    ) -> Result<(), String> {
        self.workspace.set_icon(id, change, language)?;
        self.look_changed();
        Ok(())
    }

    /// Another computer's drive was made to look otherwise here: it is to look so there.
    pub(super) fn look_changed(&mut self) {
        if let Some(key) = &self.computer {
            self.look_taken = None;
            crate::remote::app::set_look(key, &self.look());
        }
    }

    /// Makes another computer's drive look as it does there. While its widgets are moved by hand
    /// here that waits.
    pub(super) fn follow_look(&mut self) {
        let Some(key) = self.computer.as_ref().filter(|_| !self.widgets_edited()) else {
            return;
        };
        let now = crate::remote::app::look(key);
        let Some(now) = now.filter(|now| self.look_taken.as_ref() != Some(now)) else {
            return;
        };
        self.workspace.take_icons(now.icons.clone());
        self.put_widgets(now.widgets.clone());
        // What is taken back here would be laid over what was done there since.
        self.widgets_past = Past::default();
        self.keep_choices();
        self.look_taken = Some(now);
    }
}
