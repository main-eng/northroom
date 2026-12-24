use super::*;
use crate::settings::appearance::sharing::VERSION_ACTION;
use crate::settings::appearance::themes::TRY_ACTION;
use crate::settings::appearance::SKIN_ACTION;
use crate::settings::page::Control;
use crate::skin::library::tests::{asked_for, serve};
use crate::skin::FILE;
use std::path::{Path, PathBuf};

const TIDAL: &str = "tidal";

/// A person's settings with a folder of their own for themes.
fn person() -> (tempfile::TempDir, Settings) {
    let home = tempfile::tempdir().expect("folder");
    let settings = Settings::open(&home.path().join("settings.json"));
    (home, settings)
}

/// The library has "tidal" at `version`, whose accent by night is `accent`. Its file, as it lies
/// here once it was fetched.
fn listed(home: &tempfile::TempDir, version: u64, accent: &str) -> PathBuf {
    let folder = home.path().join(format!("made {version}.nrskin"));
    std::fs::create_dir_all(&folder).expect("made");
    let described = format!(
        r##"{{"id": "{TIDAL}", "name": "Tidal", "version": {version},
            "dark": {{"accent": "{accent}", "background": "#101820"}}}}"##
    );
    std::fs::write(folder.join(FILE), described).expect("skin.json");
    let packed = share::pack(&folder).expect("packed");
    let file = home.path().join(format!("{version}.part"));
    std::fs::write(&file, packed.file).expect("fetched");
    let entry = Entry {
        id: TIDAL.to_owned(),
        version,
        name: "Tidal".to_owned(),
        collection: "Seaside".to_owned(),
        content: packed.content,
        ..Entry::default()
    };
    serve(&home.path().join("library"), vec![entry]);
    file
}

/// "tidal" has come in `file`, as `ffi::theme_came` takes it in.
fn came(settings: &mut Settings, version: u64, file: &Path) -> std::io::Result<bool> {
    let Some(skins) = settings.wants(TIDAL) else {
        return Ok(false);
    };
    settings.theme_came(TIDAL, share::unpack_listed(&skins, file, TIDAL, version)?)
}

/// The themes shown: the tile of "tidal", its place, which one is selected and which are Yours.
fn shown(settings: &Settings) -> (Option<SkinTile>, Option<usize>, Option<usize>, Vec<usize>) {
    let page = settings.themes_page("en");
    let rows = page.sections.into_iter().flat_map(|section| section.rows);
    let skins = rows
        .flat_map(|row| row.controls)
        .find_map(|control| match control {
            Control::Skins {
                tiles,
                selected,
                yours,
                ..
            } => Some((tiles, selected, yours)),
            _ => None,
        });
    let (tiles, selected, yours) = skins.expect("the themes");
    let at = tiles.iter().position(|tile| tile.name == "Tidal");
    (at.map(|at| tiles[at].clone()), at, selected, yours)
}

#[test]
fn a_theme_online_has_a_tile_and_is_put_on_once_it_is_here() {
    let (home, mut settings) = person();
    let file = listed(&home, 1, "#4DB6AC");
    let (tile, at, _, yours) = shown(&settings);
    let tile = tile.expect("a tile");
    assert_eq!((tile.collection.as_ref(), tile.coming), ("Seaside", false));
    assert!(!yours.contains(&at.expect("a place")));

    let before = settings.skin.clone();
    assert!(!settings.act(SKIN_ACTION, TIDAL));
    assert_eq!(settings.skin, before, "nothing changes until it is here");
    assert_eq!(asked_for(), [TIDAL]);
    let (tile, at, selected, _) = shown(&settings);
    assert!(tile.expect("a tile").coming && at == selected);

    assert!(came(&mut settings, 1, &file).expect("taken in"));
    assert_eq!(settings.dark.accent_color, "#4DB6AC");
    let (tile, at, selected, yours) = shown(&settings);
    assert!(!tile.expect("one tile still").coming && at == selected);
    assert!(yours.contains(&at.expect("a place")));
    assert!(settings.has_received());
}

#[test]
fn a_theme_passed_by_or_that_does_not_come_changes_nothing() {
    let (home, mut settings) = person();
    let file = listed(&home, 1, "#4DB6AC");
    assert!(!settings.act(TRY_ACTION, TIDAL));
    assert!(settings.act(TRY_ACTION, "ronin"));
    assert!(!came(&mut settings, 1, &file).expect("passed by"));
    assert_eq!(settings.skin, "ronin");
    assert!(!settings.has_received(), "one passed by is not kept");
    assert!(!settings.theme_did_not_come(TIDAL), "nobody waits for it");

    assert!(!settings.act(SKIN_ACTION, TIDAL));
    assert!(settings.theme_did_not_come(TIDAL));
    assert!(!shown(&settings).0.expect("a tile").coming);
    assert_eq!(settings.skin, "ronin");
}

#[test]
fn a_theme_the_file_names_since_is_not_taken_off_by_one_on_its_way() {
    let (home, mut settings) = person();
    let file = listed(&home, 1, "#4DB6AC");
    settings.act(SKIN_ACTION, TIDAL);
    let mut sounds_off = settings.clone();
    sounds_off.sounds = false;
    assert!(settings.adopt(sounds_off));
    assert!(settings.wants(TIDAL).is_some(), "it is waited for still");
    let mut nord = settings.clone();
    assert!(nord.choose_skin("nord"));
    assert!(settings.adopt(nord));
    assert!(!came(&mut settings, 1, &file).expect("passed by"));
    assert_eq!(settings.skin, "nord");
}

#[test]
fn a_new_version_that_comes_while_another_is_looked_at_is_what_is_gone_back_to() {
    let (home, mut settings) = person();
    let file = listed(&home, 1, "#4DB6AC");
    settings.act(SKIN_ACTION, TIDAL);
    came(&mut settings, 1, &file).expect("taken in");
    let file = listed(&home, 2, "#E5C07B");
    assert!(settings.act(TRY_ACTION, "nord"));
    came(&mut settings, 2, &file).expect("taken in");
    assert_eq!(settings.skin, "nord", "it is still being looked at");
    assert!(settings.act(TRY_ACTION, ""));
    let worn = settings.folder_skin().expect("a theme");
    assert_eq!(worn.version(), 2);
    assert_eq!(settings.dark.accent_color, "#E5C07B");
    assert!(settings.used.contains(&worn.id));
}

#[test]
fn a_new_version_keeps_what_the_person_changed_and_one_gone_back_from_stays_away() {
    let (home, mut settings) = person();
    let file = listed(&home, 1, "#4DB6AC");
    settings.act(SKIN_ACTION, TIDAL);
    came(&mut settings, 1, &file).expect("taken in");
    assert!(settings.act("appearance.dark.background", "#0A0B0C"));
    assert!(settings.themes_behind().is_empty());

    let file = listed(&home, 2, "#E5C07B");
    assert_eq!(settings.themes_behind(), [(TIDAL.to_owned(), true)]);
    assert!(came(&mut settings, 2, &file).expect("taken in"));
    let dark = |settings: &Settings| {
        let dark = &settings.dark;
        (dark.accent_color.clone(), dark.background.clone())
    };
    assert_eq!(
        dark(&settings),
        ("#E5C07B".to_owned(), "#0A0B0C".to_owned())
    );
    assert!(settings.themes_behind().is_empty());

    assert!(settings.act(VERSION_ACTION, ""));
    assert_eq!(
        dark(&settings),
        ("#4DB6AC".to_owned(), "#0A0B0C".to_owned())
    );
    assert!(
        settings.themes_behind().is_empty(),
        "the person went back from it"
    );
    listed(&home, 3, "#61AFEF");
    assert_eq!(settings.themes_behind(), [(TIDAL.to_owned(), true)]);
}

#[test]
fn tiles_of_a_collection_stand_together_in_the_order_the_collections_began() {
    let tile = |collection: &'static str, id: &str| SkinTile {
        collection: collection.into(),
        id: id.to_owned(),
        ..Settings::default().tile_online(&Entry::default(), Mode::Dark, "en")
    };
    let tiles = vec![
        tile("A", "1"),
        tile("B", "2"),
        tile("A", "3"),
        tile("C", "4"),
    ];
    let (tiles, place) = in_collections(tiles);
    let ids: Vec<&str> = tiles.iter().map(|tile| tile.id.as_str()).collect();
    assert_eq!(ids, ["1", "3", "2", "4"]);
    assert_eq!(place, [0, 2, 1, 3]);
    assert_eq!(collection("nature", "en"), "Nature");
    assert_eq!(collection("Seaside", "en"), "Seaside");
}
