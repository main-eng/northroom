//! The skins the app ships with pictures (ADR-0027): original themes drawn for Northroom, each
//! with its scenes, materials, frames, marks, glyphs, heading face and sounds. They are kept in
//! the app and written out as skin folders in `skins/.shipped` the first time they are listed or
//! put on, so each is read as any other skin is. A file there that is missing, or not the size the
//! app's is, is written again, so a later version's art reaches everyone, and a skin the app no
//! longer ships is taken out of the folder (`retire`); to change one, copy its folder into `skins`
//! under another name.

use super::{read, Skin, EXTENSION};
use std::path::{Path, PathBuf};

/// The folder in `skins` the shipped skins are written to; it is no skin of its own, since its
/// name does not end `.nrskin`.
pub const FOLDER: &str = ".shipped";

/// One file of a shipped skin: its path in the skin's folder and its bytes.
type File = (&'static str, &'static [u8]);

macro_rules! shipped_file {
    ($skin:literal, $path:literal) => {
        (
            $path,
            include_bytes!(concat!("../../assets/skins/", $skin, ".nrskin/", $path)),
        )
    };
}

/// Each shipped skin: its id, the name of its folder, and its files.
const SHIPPED: [(&str, &str, &[File]); 12] = [
    (
        "kingdom",
        "Kingdom",
        &[
            shipped_file!("Kingdom", "fonts/Cinzel.ttf"),
            shipped_file!("Kingdom", "fonts/OFL.txt"),
            shipped_file!("Kingdom", "frames/knot-day.svg"),
            shipped_file!("Kingdom", "frames/knot-night.svg"),
            shipped_file!("Kingdom", "frames/rule-day.svg"),
            shipped_file!("Kingdom", "frames/rule-night.svg"),
            shipped_file!("Kingdom", "frames/studs-day.svg"),
            shipped_file!("Kingdom", "frames/studs-night.svg"),
            shipped_file!("Kingdom", "icons/file.svg"),
            shipped_file!("Kingdom", "icons/fileText.svg"),
            shipped_file!("Kingdom", "icons/folder.svg"),
            shipped_file!("Kingdom", "icons/folderOpen.svg"),
            shipped_file!("Kingdom", "icons/image.svg"),
            shipped_file!("Kingdom", "icons/terminalWindow.svg"),
            shipped_file!("Kingdom", "marks/finished.svg"),
            shipped_file!("Kingdom", "marks/idle.svg"),
            shipped_file!("Kingdom", "marks/needs-you.svg"),
            shipped_file!("Kingdom", "marks/working-1.svg"),
            shipped_file!("Kingdom", "marks/working-2.svg"),
            shipped_file!("Kingdom", "marks/working-3.svg"),
            shipped_file!("Kingdom", "marks/working-4.svg"),
            shipped_file!("Kingdom", "materials/oak.svg"),
            shipped_file!("Kingdom", "materials/parchment.svg"),
            shipped_file!("Kingdom", "materials/stone-day.svg"),
            shipped_file!("Kingdom", "materials/stone-night.svg"),
            shipped_file!("Kingdom", "scenes/day.svg"),
            shipped_file!("Kingdom", "scenes/night.svg"),
            shipped_file!("Kingdom", "skin.json"),
            shipped_file!("Kingdom", "sounds/bell.m4a"),
            shipped_file!("Kingdom", "sounds/horn.m4a"),
        ],
    ),
    (
        "matchday",
        "Matchday",
        &[
            shipped_file!("Matchday", "fonts/OFL.txt"),
            shipped_file!("Matchday", "fonts/Oswald.ttf"),
            shipped_file!("Matchday", "frames/centre.svg"),
            shipped_file!("Matchday", "frames/stripe.svg"),
            shipped_file!("Matchday", "frames/trim.svg"),
            shipped_file!("Matchday", "icons/file.svg"),
            shipped_file!("Matchday", "icons/fileText.svg"),
            shipped_file!("Matchday", "icons/folder.svg"),
            shipped_file!("Matchday", "icons/folderOpen.svg"),
            shipped_file!("Matchday", "icons/image.svg"),
            shipped_file!("Matchday", "icons/terminalWindow.svg"),
            shipped_file!("Matchday", "marks/finished.svg"),
            shipped_file!("Matchday", "marks/idle.svg"),
            shipped_file!("Matchday", "marks/needs-you.svg"),
            shipped_file!("Matchday", "marks/working.svg"),
            shipped_file!("Matchday", "materials/bar-day.svg"),
            shipped_file!("Matchday", "materials/bar-night.svg"),
            shipped_file!("Matchday", "materials/mesh-day.svg"),
            shipped_file!("Matchday", "materials/mesh-night.svg"),
            shipped_file!("Matchday", "scenes/day.svg"),
            shipped_file!("Matchday", "scenes/night.svg"),
            shipped_file!("Matchday", "skin.json"),
            shipped_file!("Matchday", "sounds/cheer.m4a"),
            shipped_file!("Matchday", "sounds/whistle.m4a"),
        ],
    ),
    (
        "comic-hero",
        "Comic Hero",
        &[
            shipped_file!("Comic Hero", "fonts/Bangers.ttf"),
            shipped_file!("Comic Hero", "fonts/OFL.txt"),
            shipped_file!("Comic Hero", "frames/burst.svg"),
            shipped_file!("Comic Hero", "frames/gutter.svg"),
            shipped_file!("Comic Hero", "frames/ink.svg"),
            shipped_file!("Comic Hero", "icons/file.svg"),
            shipped_file!("Comic Hero", "icons/fileText.svg"),
            shipped_file!("Comic Hero", "icons/folder.svg"),
            shipped_file!("Comic Hero", "icons/folderOpen.svg"),
            shipped_file!("Comic Hero", "icons/image.svg"),
            shipped_file!("Comic Hero", "icons/terminalWindow.svg"),
            shipped_file!("Comic Hero", "marks/finished.svg"),
            shipped_file!("Comic Hero", "marks/idle.svg"),
            shipped_file!("Comic Hero", "marks/needs-you.svg"),
            shipped_file!("Comic Hero", "marks/working.svg"),
            shipped_file!("Comic Hero", "materials/bar-day.svg"),
            shipped_file!("Comic Hero", "materials/bar-night.svg"),
            shipped_file!("Comic Hero", "materials/dots-day.svg"),
            shipped_file!("Comic Hero", "materials/dots-night.svg"),
            shipped_file!("Comic Hero", "scenes/day.svg"),
            shipped_file!("Comic Hero", "scenes/night.svg"),
            shipped_file!("Comic Hero", "skin.json"),
            shipped_file!("Comic Hero", "sounds/tada.m4a"),
            shipped_file!("Comic Hero", "sounds/zap.m4a"),
        ],
    ),
    (
        "sakura-station",
        "Sakura Station",
        &[
            shipped_file!("Sakura Station", "fonts/OFL.txt"),
            shipped_file!("Sakura Station", "fonts/ZenMaruGothic-Bold.ttf"),
            shipped_file!("Sakura Station", "frames/blossoms-day.svg"),
            shipped_file!("Sakura Station", "frames/blossoms-night.svg"),
            shipped_file!("Sakura Station", "frames/branch-day.svg"),
            shipped_file!("Sakura Station", "frames/branch-night.svg"),
            shipped_file!("Sakura Station", "frames/petals-day.svg"),
            shipped_file!("Sakura Station", "frames/petals-night.svg"),
            shipped_file!("Sakura Station", "icons/file.svg"),
            shipped_file!("Sakura Station", "icons/fileText.svg"),
            shipped_file!("Sakura Station", "icons/folder.svg"),
            shipped_file!("Sakura Station", "icons/folderOpen.svg"),
            shipped_file!("Sakura Station", "icons/image.svg"),
            shipped_file!("Sakura Station", "icons/terminalWindow.svg"),
            shipped_file!("Sakura Station", "marks/finished.svg"),
            shipped_file!("Sakura Station", "marks/idle.svg"),
            shipped_file!("Sakura Station", "marks/needs-you.svg"),
            shipped_file!("Sakura Station", "marks/working.svg"),
            shipped_file!("Sakura Station", "materials/lacquer-bar.svg"),
            shipped_file!("Sakura Station", "materials/lacquer.svg"),
            shipped_file!("Sakura Station", "materials/washi-bar.svg"),
            shipped_file!("Sakura Station", "materials/washi.svg"),
            shipped_file!("Sakura Station", "scenes/day.svg"),
            shipped_file!("Sakura Station", "scenes/night.svg"),
            shipped_file!("Sakura Station", "skin.json"),
            shipped_file!("Sakura Station", "sounds/crossing.m4a"),
            shipped_file!("Sakura Station", "sounds/wind-chime.m4a"),
        ],
    ),
    (
        "spirit-forest",
        "Spirit Forest",
        &[
            shipped_file!("Spirit Forest", "fonts/KiwiMaru-Medium.ttf"),
            shipped_file!("Spirit Forest", "fonts/OFL.txt"),
            shipped_file!("Spirit Forest", "frames/sprig-day.svg"),
            shipped_file!("Spirit Forest", "frames/sprig-night.svg"),
            shipped_file!("Spirit Forest", "frames/vine-day.svg"),
            shipped_file!("Spirit Forest", "frames/vine-night.svg"),
            shipped_file!("Spirit Forest", "frames/vine-side-day.svg"),
            shipped_file!("Spirit Forest", "frames/vine-side-night.svg"),
            shipped_file!("Spirit Forest", "icons/file.svg"),
            shipped_file!("Spirit Forest", "icons/fileText.svg"),
            shipped_file!("Spirit Forest", "icons/folder.svg"),
            shipped_file!("Spirit Forest", "icons/folderOpen.svg"),
            shipped_file!("Spirit Forest", "icons/image.svg"),
            shipped_file!("Spirit Forest", "icons/terminalWindow.svg"),
            shipped_file!("Spirit Forest", "marks/finished.svg"),
            shipped_file!("Spirit Forest", "marks/idle.svg"),
            shipped_file!("Spirit Forest", "marks/needs-you.svg"),
            shipped_file!("Spirit Forest", "marks/working.svg"),
            shipped_file!("Spirit Forest", "materials/bark-day.svg"),
            shipped_file!("Spirit Forest", "materials/bark-night.svg"),
            shipped_file!("Spirit Forest", "materials/moss-day.svg"),
            shipped_file!("Spirit Forest", "materials/moss-night.svg"),
            shipped_file!("Spirit Forest", "scenes/day.svg"),
            shipped_file!("Spirit Forest", "scenes/night.svg"),
            shipped_file!("Spirit Forest", "skin.json"),
            shipped_file!("Spirit Forest", "sounds/chime.m4a"),
            shipped_file!("Spirit Forest", "sounds/knock.m4a"),
        ],
    ),
    (
        "neon-district",
        "Neon District",
        &[
            shipped_file!("Neon District", "fonts/OFL.txt"),
            shipped_file!("Neon District", "fonts/Orbitron.ttf"),
            shipped_file!("Neon District", "frames/chip-day.svg"),
            shipped_file!("Neon District", "frames/chip-night.svg"),
            shipped_file!("Neon District", "frames/line-day.svg"),
            shipped_file!("Neon District", "frames/line-night.svg"),
            shipped_file!("Neon District", "frames/rail-day.svg"),
            shipped_file!("Neon District", "frames/rail-night.svg"),
            shipped_file!("Neon District", "icons/file.svg"),
            shipped_file!("Neon District", "icons/fileText.svg"),
            shipped_file!("Neon District", "icons/folder.svg"),
            shipped_file!("Neon District", "icons/folderOpen.svg"),
            shipped_file!("Neon District", "icons/image.svg"),
            shipped_file!("Neon District", "icons/terminalWindow.svg"),
            shipped_file!("Neon District", "marks/finished.svg"),
            shipped_file!("Neon District", "marks/idle.svg"),
            shipped_file!("Neon District", "marks/needs-you.svg"),
            shipped_file!("Neon District", "marks/working.svg"),
            shipped_file!("Neon District", "materials/carbon-bar.svg"),
            shipped_file!("Neon District", "materials/carbon-panel.svg"),
            shipped_file!("Neon District", "materials/metal-bar.svg"),
            shipped_file!("Neon District", "materials/metal-panel.svg"),
            shipped_file!("Neon District", "scenes/day.svg"),
            shipped_file!("Neon District", "scenes/night.svg"),
            shipped_file!("Neon District", "skin.json"),
            shipped_file!("Neon District", "sounds/ping.m4a"),
            shipped_file!("Neon District", "sounds/sweep.m4a"),
        ],
    ),
    (
        "deep-space",
        "Deep Space",
        &[
            shipped_file!("Deep Space", "fonts/Exo2.ttf"),
            shipped_file!("Deep Space", "fonts/OFL.txt"),
            shipped_file!("Deep Space", "frames/orbit-day.svg"),
            shipped_file!("Deep Space", "frames/orbit-night.svg"),
            shipped_file!("Deep Space", "frames/ruler-day.svg"),
            shipped_file!("Deep Space", "frames/ruler-night.svg"),
            shipped_file!("Deep Space", "frames/seam-day.svg"),
            shipped_file!("Deep Space", "frames/seam-night.svg"),
            shipped_file!("Deep Space", "icons/file.svg"),
            shipped_file!("Deep Space", "icons/fileText.svg"),
            shipped_file!("Deep Space", "icons/folder.svg"),
            shipped_file!("Deep Space", "icons/folderOpen.svg"),
            shipped_file!("Deep Space", "icons/image.svg"),
            shipped_file!("Deep Space", "icons/terminalWindow.svg"),
            shipped_file!("Deep Space", "marks/finished.svg"),
            shipped_file!("Deep Space", "marks/idle.svg"),
            shipped_file!("Deep Space", "marks/needs-you.svg"),
            shipped_file!("Deep Space", "marks/working-1.svg"),
            shipped_file!("Deep Space", "marks/working-2.svg"),
            shipped_file!("Deep Space", "marks/working-3.svg"),
            shipped_file!("Deep Space", "marks/working-4.svg"),
            shipped_file!("Deep Space", "marks/working-5.svg"),
            shipped_file!("Deep Space", "marks/working-6.svg"),
            shipped_file!("Deep Space", "marks/working-7.svg"),
            shipped_file!("Deep Space", "marks/working-8.svg"),
            shipped_file!("Deep Space", "materials/hull-bar-night.svg"),
            shipped_file!("Deep Space", "materials/hull-night.svg"),
            shipped_file!("Deep Space", "materials/panel-bar-day.svg"),
            shipped_file!("Deep Space", "materials/panel-day.svg"),
            shipped_file!("Deep Space", "scenes/day.svg"),
            shipped_file!("Deep Space", "scenes/night.svg"),
            shipped_file!("Deep Space", "skin.json"),
            shipped_file!("Deep Space", "sounds/beep.m4a"),
            shipped_file!("Deep Space", "sounds/warp.m4a"),
        ],
    ),
    (
        "synthwave",
        "Synthwave",
        &[
            shipped_file!("Synthwave", "fonts/Audiowide.ttf"),
            shipped_file!("Synthwave", "fonts/OFL.txt"),
            shipped_file!("Synthwave", "frames/stripes-day.svg"),
            shipped_file!("Synthwave", "frames/stripes-night.svg"),
            shipped_file!("Synthwave", "frames/stripes-v-day.svg"),
            shipped_file!("Synthwave", "frames/stripes-v-night.svg"),
            shipped_file!("Synthwave", "frames/sun-day.svg"),
            shipped_file!("Synthwave", "frames/sun-night.svg"),
            shipped_file!("Synthwave", "icons/file.svg"),
            shipped_file!("Synthwave", "icons/fileText.svg"),
            shipped_file!("Synthwave", "icons/folder.svg"),
            shipped_file!("Synthwave", "icons/folderOpen.svg"),
            shipped_file!("Synthwave", "icons/image.svg"),
            shipped_file!("Synthwave", "icons/terminalWindow.svg"),
            shipped_file!("Synthwave", "marks/finished.svg"),
            shipped_file!("Synthwave", "marks/idle.svg"),
            shipped_file!("Synthwave", "marks/needs-you.svg"),
            shipped_file!("Synthwave", "marks/working.svg"),
            shipped_file!("Synthwave", "materials/grid-bar-day.svg"),
            shipped_file!("Synthwave", "materials/grid-bar-night.svg"),
            shipped_file!("Synthwave", "materials/grid-day.svg"),
            shipped_file!("Synthwave", "materials/grid-night.svg"),
            shipped_file!("Synthwave", "scenes/day.svg"),
            shipped_file!("Synthwave", "scenes/night.svg"),
            shipped_file!("Synthwave", "skin.json"),
            shipped_file!("Synthwave", "sounds/arp.m4a"),
            shipped_file!("Synthwave", "sounds/stab.m4a"),
        ],
    ),
    (
        "pixel-quest",
        "Pixel Quest",
        &[
            shipped_file!("Pixel Quest", "fonts/OFL.txt"),
            shipped_file!("Pixel Quest", "fonts/PressStart2P.ttf"),
            shipped_file!("Pixel Quest", "frames/heart-day.svg"),
            shipped_file!("Pixel Quest", "frames/heart-night.svg"),
            shipped_file!("Pixel Quest", "frames/pillar-day.svg"),
            shipped_file!("Pixel Quest", "frames/pillar-night.svg"),
            shipped_file!("Pixel Quest", "frames/trim-day.svg"),
            shipped_file!("Pixel Quest", "frames/trim-night.svg"),
            shipped_file!("Pixel Quest", "icons/file.svg"),
            shipped_file!("Pixel Quest", "icons/fileText.svg"),
            shipped_file!("Pixel Quest", "icons/folder.svg"),
            shipped_file!("Pixel Quest", "icons/folderOpen.svg"),
            shipped_file!("Pixel Quest", "icons/image.svg"),
            shipped_file!("Pixel Quest", "icons/terminalWindow.svg"),
            shipped_file!("Pixel Quest", "marks/finished.svg"),
            shipped_file!("Pixel Quest", "marks/idle.svg"),
            shipped_file!("Pixel Quest", "marks/needs-you.svg"),
            shipped_file!("Pixel Quest", "marks/working-1.svg"),
            shipped_file!("Pixel Quest", "marks/working-2.svg"),
            shipped_file!("Pixel Quest", "marks/working-3.svg"),
            shipped_file!("Pixel Quest", "marks/working-4.svg"),
            shipped_file!("Pixel Quest", "materials/brick-day.svg"),
            shipped_file!("Pixel Quest", "materials/brick-night.svg"),
            shipped_file!("Pixel Quest", "materials/dungeon-night.svg"),
            shipped_file!("Pixel Quest", "materials/stone-day.svg"),
            shipped_file!("Pixel Quest", "scenes/day.svg"),
            shipped_file!("Pixel Quest", "scenes/night.svg"),
            shipped_file!("Pixel Quest", "skin.json"),
            shipped_file!("Pixel Quest", "sounds/coin.m4a"),
            shipped_file!("Pixel Quest", "sounds/fanfare.m4a"),
        ],
    ),
    (
        "rainy-window",
        "Rainy Window",
        &[
            shipped_file!("Rainy Window", "fonts/Lora.ttf"),
            shipped_file!("Rainy Window", "fonts/OFL.txt"),
            shipped_file!("Rainy Window", "frames/drop-day.svg"),
            shipped_file!("Rainy Window", "frames/drop-night.svg"),
            shipped_file!("Rainy Window", "frames/wood-bar-day.svg"),
            shipped_file!("Rainy Window", "frames/wood-bar-night.svg"),
            shipped_file!("Rainy Window", "frames/wood-side-day.svg"),
            shipped_file!("Rainy Window", "frames/wood-side-night.svg"),
            shipped_file!("Rainy Window", "icons/file.svg"),
            shipped_file!("Rainy Window", "icons/fileText.svg"),
            shipped_file!("Rainy Window", "icons/folder.svg"),
            shipped_file!("Rainy Window", "icons/folderOpen.svg"),
            shipped_file!("Rainy Window", "icons/image.svg"),
            shipped_file!("Rainy Window", "icons/terminalWindow.svg"),
            shipped_file!("Rainy Window", "marks/finished.svg"),
            shipped_file!("Rainy Window", "marks/idle.svg"),
            shipped_file!("Rainy Window", "marks/needs-you.svg"),
            shipped_file!("Rainy Window", "marks/working.svg"),
            shipped_file!("Rainy Window", "materials/frosted-day.svg"),
            shipped_file!("Rainy Window", "materials/frosted-night.svg"),
            shipped_file!("Rainy Window", "materials/slate-day.svg"),
            shipped_file!("Rainy Window", "materials/slate-night.svg"),
            shipped_file!("Rainy Window", "scenes/day.svg"),
            shipped_file!("Rainy Window", "scenes/night.svg"),
            shipped_file!("Rainy Window", "skin.json"),
            shipped_file!("Rainy Window", "sounds/drip.m4a"),
            shipped_file!("Rainy Window", "sounds/thunder-chime.m4a"),
        ],
    ),
    (
        "lo-fi-study",
        "Lo-fi Study",
        &[
            shipped_file!("Lo-fi Study", "fonts/Mali-SemiBold.ttf"),
            shipped_file!("Lo-fi Study", "fonts/OFL.txt"),
            shipped_file!("Lo-fi Study", "frames/eq-day.svg"),
            shipped_file!("Lo-fi Study", "frames/eq-night.svg"),
            shipped_file!("Lo-fi Study", "frames/lights-day.svg"),
            shipped_file!("Lo-fi Study", "frames/lights-night.svg"),
            shipped_file!("Lo-fi Study", "frames/pins-day.svg"),
            shipped_file!("Lo-fi Study", "frames/pins-night.svg"),
            shipped_file!("Lo-fi Study", "icons/file.svg"),
            shipped_file!("Lo-fi Study", "icons/fileText.svg"),
            shipped_file!("Lo-fi Study", "icons/folder.svg"),
            shipped_file!("Lo-fi Study", "icons/folderOpen.svg"),
            shipped_file!("Lo-fi Study", "icons/image.svg"),
            shipped_file!("Lo-fi Study", "icons/terminalWindow.svg"),
            shipped_file!("Lo-fi Study", "marks/finished.svg"),
            shipped_file!("Lo-fi Study", "marks/idle.svg"),
            shipped_file!("Lo-fi Study", "marks/needs-you.svg"),
            shipped_file!("Lo-fi Study", "marks/working.svg"),
            shipped_file!("Lo-fi Study", "materials/cork-day.svg"),
            shipped_file!("Lo-fi Study", "materials/cork-night.svg"),
            shipped_file!("Lo-fi Study", "materials/wood-day.svg"),
            shipped_file!("Lo-fi Study", "materials/wood-night.svg"),
            shipped_file!("Lo-fi Study", "scenes/day.svg"),
            shipped_file!("Lo-fi Study", "scenes/night.svg"),
            shipped_file!("Lo-fi Study", "skin.json"),
            shipped_file!("Lo-fi Study", "sounds/keys.m4a"),
            shipped_file!("Lo-fi Study", "sounds/vinyl-chord.m4a"),
        ],
    ),
    (
        "window-cat",
        "Window Cat",
        &[
            shipped_file!("Window Cat", "fonts/Fredoka-Medium.ttf"),
            shipped_file!("Window Cat", "fonts/OFL.txt"),
            shipped_file!("Window Cat", "frames/cable-day.svg"),
            shipped_file!("Window Cat", "frames/cable-night.svg"),
            shipped_file!("Window Cat", "frames/cord-day.svg"),
            shipped_file!("Window Cat", "frames/cord-night.svg"),
            shipped_file!("Window Cat", "frames/yarn-day.svg"),
            shipped_file!("Window Cat", "frames/yarn-night.svg"),
            shipped_file!("Window Cat", "icons/file.svg"),
            shipped_file!("Window Cat", "icons/fileText.svg"),
            shipped_file!("Window Cat", "icons/folder.svg"),
            shipped_file!("Window Cat", "icons/folderOpen.svg"),
            shipped_file!("Window Cat", "icons/image.svg"),
            shipped_file!("Window Cat", "icons/terminalWindow.svg"),
            shipped_file!("Window Cat", "marks/finished.svg"),
            shipped_file!("Window Cat", "marks/idle.svg"),
            shipped_file!("Window Cat", "marks/needs-you.svg"),
            shipped_file!("Window Cat", "marks/working.svg"),
            shipped_file!("Window Cat", "materials/sill-day.svg"),
            shipped_file!("Window Cat", "materials/sill-night.svg"),
            shipped_file!("Window Cat", "materials/wool-day.svg"),
            shipped_file!("Window Cat", "materials/wool-night.svg"),
            shipped_file!("Window Cat", "scenes/day.svg"),
            shipped_file!("Window Cat", "scenes/night.svg"),
            shipped_file!("Window Cat", "skin.json"),
            shipped_file!("Window Cat", "sounds/mrrp.m4a"),
            shipped_file!("Window Cat", "sounds/purr-chime.m4a"),
        ],
    ),
];

/// Whether `id` names one of the skins the app ships with a picture.
pub fn is_shipped(id: &str) -> bool {
    SHIPPED.iter().any(|(each, ..)| *each == id)
}

/// The name of the shipped skin `id`.
pub fn name(id: &str) -> Option<&'static str> {
    SHIPPED
        .iter()
        .find(|(each, ..)| *each == id)
        .map(|(_, name, _)| *name)
}

/// The ids of the shipped skins, in their order.
pub fn ids() -> impl Iterator<Item = &'static str> {
    SHIPPED.iter().map(|(id, ..)| *id)
}

/// Takes out of `skins/.shipped` every folder that is no skin the app ships now: one an earlier
/// version wrote out. The folder is the app's own; a person's copies live beside it.
pub fn retire(skins: &Path) {
    let shipped: Vec<String> = SHIPPED
        .iter()
        .map(|(_, name, _)| format!("{name}.{EXTENSION}"))
        .collect();
    let Ok(entries) = std::fs::read_dir(skins.join(FOLDER)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if shipped.contains(&name) {
            continue;
        }
        // A link is taken away itself, never what it points at.
        let gone = match entry.file_type() {
            Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(entry.path()),
            _ => std::fs::remove_file(entry.path()),
        };
        if let Err(error) = gone {
            eprintln!("a skin the app no longer ships was not taken out: {error}");
        }
    }
}

/// The shipped skin `id`, its folder written out in `skins` where it is not as the app has it.
pub fn skin(skins: &Path, id: &str) -> Option<Skin> {
    let (id, name, files) = SHIPPED.iter().find(|(each, ..)| *each == id)?;
    let folder = skins.join(FOLDER).join(format!("{name}.{EXTENSION}"));
    for (path, bytes) in *files {
        write_if_changed(&folder.join(path), bytes)?;
    }
    let mut skin = read(&folder)?;
    skin.id = (*id).to_owned();
    Some(skin)
}

/// A file up to this size is compared byte for byte; a larger one (a picture) by its size.
const COMPARED: usize = 64 * 1024;

fn write_if_changed(at: &PathBuf, bytes: &[u8]) -> Option<()> {
    // A link where a shipped file goes is taken away, not written through: writing through it
    // would change whatever file it points at.
    if std::fs::symlink_metadata(at).is_ok_and(|found| found.file_type().is_symlink()) {
        std::fs::remove_file(at).ok()?;
    }
    let kept = if bytes.len() <= COMPARED {
        std::fs::read(at).is_ok_and(|kept| kept == bytes)
    } else {
        std::fs::metadata(at).is_ok_and(|kept| kept.len() == bytes.len() as u64)
    };
    if !kept {
        std::fs::create_dir_all(at.parent()?).ok()?;
        std::fs::write(at, bytes).ok()?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shipped_skin_is_written_out_once_and_again_when_a_file_goes_missing() {
        let skins = tempfile::tempdir().expect("folder");
        let kingdom = skin(skins.path(), "kingdom").expect("Kingdom");
        assert_eq!(kingdom.id, "kingdom");
        assert_eq!(kingdom.name, "Kingdom");
        let picture = kingdom
            .picture(crate::theme::Mode::Dark)
            .expect("its picture");
        assert!(picture.starts_with(skins.path().join(FOLDER)));
        assert!(std::fs::metadata(&picture).expect("written").len() > 10_000);
        assert_eq!(kingdom.colors(crate::theme::Mode::Dark).accent, "#E2B44F");
        let described = kingdom.inside(super::super::FILE).expect("its description");
        std::fs::write(&described, "{ \"name\": \"Changed by hand\" }").expect("changed");
        assert_eq!(
            skin(skins.path(), "kingdom").expect("again").name,
            "Kingdom"
        );
        std::fs::remove_file(&picture).expect("removed");
        assert!(skin(skins.path(), "kingdom").is_some());
        assert!(picture.exists(), "written again");
        assert!(skin(skins.path(), "no-such-skin").is_none());
        for id in ids() {
            let each = skin(skins.path(), id).expect("each shipped skin");
            for mode in [crate::theme::Mode::Light, crate::theme::Mode::Dark] {
                let named = [
                    each.picture(mode),
                    each.material(mode, super::super::Surface::TitleBar),
                    each.material(mode, super::super::Surface::Sidebar),
                    each.frame(mode, super::super::Frame::TitleBar),
                    each.frame(mode, super::super::Frame::Sidebar),
                    each.frame(mode, super::super::Frame::Divider),
                ];
                assert!(
                    named
                        .iter()
                        .all(|path| path.as_ref().is_some_and(|path| path.exists())),
                    "{id} {mode:?}"
                );
            }
            assert!(each.has_sounds(), "{id}");
            assert!(
                each.inside(&each.described.fonts.heading)
                    .is_some_and(|path| path.exists()),
                "{id}"
            );
        }
    }

    #[test]
    fn a_skin_an_earlier_version_shipped_is_taken_out_and_the_person_s_own_left_alone() {
        let skins = tempfile::tempdir().expect("folder");
        let retired = skins.path().join(FOLDER).join("Sakura Dusk.nrskin");
        std::fs::create_dir_all(&retired).expect("folder");
        std::fs::write(retired.join(super::super::FILE), "{}").expect("written");
        let own = skins.path().join("Sakura Dusk.nrskin");
        std::fs::create_dir_all(&own).expect("the person's copy");
        assert!(skin(skins.path(), "kingdom").is_some());
        retire(skins.path());
        assert!(!retired.exists(), "an earlier version's");
        assert!(own.exists(), "the person's own");
        assert!(skins.path().join(FOLDER).join("Kingdom.nrskin").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_where_a_shipped_file_goes_is_replaced_and_what_it_points_at_left_alone() {
        let skins = tempfile::tempdir().expect("folder");
        let elsewhere = skins.path().join("notes.txt");
        std::fs::write(&elsewhere, "the person's own").expect("written");
        let folder = skins.path().join(FOLDER).join("Kingdom.nrskin");
        std::fs::create_dir_all(&folder).expect("folder");
        let described = folder.join(super::super::FILE);
        std::os::unix::fs::symlink(&elsewhere, &described).expect("link");
        let kingdom = skin(skins.path(), "kingdom").expect("Kingdom");
        assert_eq!(kingdom.name, "Kingdom");
        assert_eq!(
            std::fs::read_to_string(&elsewhere).expect("kept"),
            "the person's own"
        );
        let found = std::fs::symlink_metadata(&described).expect("written");
        assert!(found.file_type().is_file());
    }
}
