//! The library's themes (`skin::library`) in Settings ▸ Appearance: a tile for each this computer
//! has not, among the others of its collection, and the theme itself once it has come.

use super::Settings;
use crate::settings::page::{SkinPicture, SkinTile};
use crate::skin::library::{self, Entry};
use crate::skin::share::{self, Arrived};
use crate::skin::Skin;
use crate::strings::{self, key};
use crate::theme::Mode;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[cfg(test)]
mod tests;

/// A theme the person picked and that is on its way.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Coming {
    pub id: String,
    picked: Picked,
}

/// What the person picked a theme for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Picked {
    /// To keep it (`Settings::keep_skin`).
    ToKeep,
    /// Only to try it on (`Settings::try_skin`).
    ToTry,
}

/// The collections the library may put a theme in by the app's own names for them. One it has
/// named since is shown as it names it.
const KNOWN: [strings::Key; 6] = [
    key::APPEARANCE_COLLECTION_HEROES,
    key::APPEARANCE_COLLECTION_NATURE,
    key::APPEARANCE_COLLECTION_FANTASY,
    key::APPEARANCE_COLLECTION_COZY,
    key::APPEARANCE_COLLECTION_GAMES,
    key::APPEARANCE_COLLECTION_FUTURE,
];

/// The library's `collection` as a person reading `language` sees it.
pub(super) fn collection(named: &str, language: &str) -> Cow<'static, str> {
    let known = KNOWN
        .into_iter()
        .find(|key| strings::text("en", *key).eq_ignore_ascii_case(named));
    match known {
        Some(key) => strings::text(language, key).into(),
        None => named.to_owned().into(),
    }
}

/// `tiles` with each collection in one run, in the order the collections begin, and where each
/// tile went.
pub(super) fn in_collections(tiles: Vec<SkinTile>) -> (Vec<SkinTile>, Vec<usize>) {
    let mut runs: HashMap<Cow<str>, usize> = HashMap::new();
    let run: Vec<usize> = tiles
        .iter()
        .map(|tile| {
            let next = runs.len();
            *runs.entry(tile.collection.clone()).or_insert(next)
        })
        .collect();
    let mut order: Vec<usize> = (0..tiles.len()).collect();
    order.sort_by_key(|index| run[*index]);
    let mut place = vec![0; tiles.len()];
    for (at, index) in order.iter().enumerate() {
        place[*index] = at;
    }
    let mut tiles: Vec<Option<SkinTile>> = tiles.into_iter().map(Some).collect();
    let sorted = order
        .into_iter()
        .filter_map(|index| tiles[index].take())
        .collect();
    (sorted, place)
}

impl Settings {
    /// The tiles of the library's themes that are not among `skins`.
    pub(super) fn tiles_online(&self, skins: &[Skin], mode: Mode, language: &str) -> Vec<SkinTile> {
        let here: HashSet<&str> = skins
            .iter()
            .map(|skin| skin.described.id.as_str())
            .collect();
        library::list()
            .themes
            .iter()
            .filter(|entry| !here.contains(entry.id.as_str()))
            .map(|entry| self.tile_online(entry, mode, language))
            .collect()
    }

    fn tile_online(&self, entry: &Entry, mode: Mode, language: &str) -> SkinTile {
        let side = entry.side(mode);
        SkinTile {
            collection: collection(&entry.collection, language),
            id: entry.id.clone(),
            name: entry.name.clone(),
            keywords: entry.keywords.clone(),
            background: side.background.clone(),
            foreground: side.foreground.clone(),
            accent: side.accent.clone(),
            needs_you: side.accent.clone(),
            terminal: Default::default(),
            picture: Some(SkinPicture::Library(side.preview.clone())),
            coming: self
                .coming
                .as_ref()
                .is_some_and(|coming| coming.id == entry.id),
        }
    }

    /// Whether the theme `id` is the library's and not here, so that it is on its way from now
    /// on and put on when it is here (`theme_came`), unless the person picks another first.
    pub(super) fn comes_from_the_library(&mut self, id: &str, picked: Picked) -> bool {
        let here = crate::skin::is_named_by_the_app(id) || self.folder_skin_of(id).is_some();
        if here || !library::get(id) {
            return false;
        }
        self.coming = Some(Coming {
            id: id.to_owned(),
            picked,
        });
        true
    }

    /// The skins folder, when the theme `id` of the library's, which has come, is to go into it:
    /// the person has it, or waits for it. One they passed by is not kept.
    pub fn wants(&self, id: &str) -> Option<PathBuf> {
        let skins = self.skins_folder()?;
        let waits = self.coming.as_ref().is_some_and(|coming| coming.id == id);
        (waits || share::here(&skins, id).is_some()).then_some(skins)
    }

    /// The theme `id` of the library's has come and is unpacked: one the person picked is put on,
    /// and a new version of one they have takes the place of the last. Whether anything of the
    /// appearance changed.
    pub fn theme_came(&mut self, id: &str, theme: Arrived) -> std::io::Result<bool> {
        let Some(skins) = self.skins_folder() else {
            return Ok(false);
        };
        let had = share::here(&skins, id).map(|skin| skin.id);
        let coming = self.coming.take_if(|coming| coming.id == id);
        if had.is_none() && coming.is_none() {
            return Ok(false);
        }
        let now = theme.install()?;
        if let Some(had) = &had {
            for used in self.used.iter_mut().filter(|used| *used == had) {
                used.clone_from(&now);
            }
        }
        Ok(match coming {
            Some(coming) if coming.picked == Picked::ToKeep => self.keep_skin(&now),
            Some(_) => self.try_skin(&now),
            None if had.as_ref() == Some(&self.skin) => {
                // Not a choice of the person's, so what they were trying on or waiting for stays.
                self.skin = now;
                self.wear();
                true
            }
            None => had.as_ref() != Some(&now),
        })
    }

    /// The theme `id` did not come. Whether the person was waiting for it.
    pub fn theme_did_not_come(&mut self, id: &str) -> bool {
        self.coming.take_if(|coming| coming.id == id).is_some()
    }

    /// The themes here that the library has another version of, and whether each is in use.
    pub fn themes_behind(&self) -> Vec<(String, bool)> {
        let list = library::list();
        let Some(skins) = self.skins_folder().filter(|_| !list.themes.is_empty()) else {
            return Vec::new();
        };
        let versions = |id: &str| {
            let entry = list.themes.iter().find(|entry| entry.id == id)?;
            Some(entry.version)
        };
        let in_use = self.folder_skin().map(|skin| skin.described.id);
        share::behind(&skins, versions)
            .into_iter()
            .map(|id| {
                let used = in_use.as_ref() == Some(&id);
                (id, used)
            })
            .collect()
    }

    /// Whether a theme someone else made is here, which the library may have a newer version of.
    pub fn has_received(&self) -> bool {
        self.skins_folder()
            .is_some_and(|skins| share::has_received(&skins))
    }
}
