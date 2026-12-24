//! Where the files a session names are: on this computer, or on the one it runs on, of which
//! what is looked at is kept here (`remote::reach`). A session's text names files by their paths
//! on its own computer, and what opens or draws one needs where it is here.

use crate::terminal::Far;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Whose files a session names: this computer's, or those of the one it runs on.
#[derive(Clone, Default)]
pub struct Files(Option<Arc<dyn Far>>);

impl Files {
    /// Those of the computer that `far` runs on.
    pub fn of(far: Arc<dyn Far>) -> Self {
        Self(Some(far))
    }

    /// The session's hold on another computer, when it runs on one.
    pub fn far(&self) -> Option<&Arc<dyn Far>> {
        self.0.as_ref()
    }

    /// Where the file or folder at `path` is here, when there is one. Of another computer's it
    /// may not be known yet: that one is asked, the window is drawn again once it answers, and
    /// the file may still have to be copied (`read`).
    pub fn find(&self, path: &Path) -> Option<PathBuf> {
        match &self.0 {
            None => path.exists().then(|| path.to_owned()),
            Some(far) => far.find(path),
        }
    }

    /// As `find`, for a file that is read at once. `Err` for one that is still on its way.
    pub fn read(&self, path: &Path) -> Result<PathBuf, Coming> {
        match &self.0 {
            None => Ok(path.to_owned()),
            Some(far) => far.read(path).ok_or(Coming),
        }
    }

    /// What is in `folder`, which is here, is to be as it is on the session's computer from now
    /// on.
    pub fn look_in(&self, folder: &Path) {
        if let Some(far) = &self.0 {
            far.look_in(folder);
        }
    }

    /// Tells one state of the files from the next: what was not here may be by then. This
    /// computer's own are here.
    pub fn changes(&self) -> u64 {
        self.0.as_ref().map_or(0, |far| far.changes())
    }

    /// The person's own folder, which `~` stands for.
    pub fn home(&self) -> Option<PathBuf> {
        match &self.0 {
            None => std::env::var_os("HOME").map(PathBuf::from),
            Some(far) => far.home(),
        }
    }
}

/// The file is another computer's and is not here yet: it was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coming;

impl std::fmt::Debug for Files {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let whose = if self.0.is_some() { "far" } else { "here" };
        to.debug_tuple("Files").field(&whose).finish()
    }
}

impl PartialEq for Files {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(one), Some(other)) => Arc::ptr_eq(one, other),
            _ => false,
        }
    }
}

impl Eq for Files {}
