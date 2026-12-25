//! The gallery order and the files that travel together when a skin is shared: two paintings of
//! one scene, its depth, its sounds, and a licensed face several of them share at build time.
//! The folder written out has no dependency on any other skin.

use super::{Bundle, File};
use crate::strings::{key, Key};

const HEROES: Key = key::APPEARANCE_COLLECTION_HEROES;
const NATURE: Key = key::APPEARANCE_COLLECTION_NATURE;
const FANTASY: Key = key::APPEARANCE_COLLECTION_FANTASY;
const COZY: Key = key::APPEARANCE_COLLECTION_COZY;
const GAMES: Key = key::APPEARANCE_COLLECTION_GAMES;
const FUTURE: Key = key::APPEARANCE_COLLECTION_FUTURE;

/// A face always travels with the licence from the same folder.
struct Face {
    /// The skin its family is registered under, one of those that use it.
    source: &'static str,
    font: File,
    licence: File,
}

macro_rules! face {
    ($source:literal, $file:literal) => {
        Face {
            source: $source,
            font: (
                concat!("fonts/", $file, ".ttf"),
                include_bytes!(concat!(
                    "../../../assets/skins/shared/faces/",
                    $file,
                    "/",
                    $file,
                    ".ttf"
                )),
            ),
            licence: (
                "fonts/OFL.txt",
                include_bytes!(concat!(
                    "../../../assets/skins/shared/faces/",
                    $file,
                    "/OFL.txt"
                )),
            ),
        }
    };
}

const LORA: Face = face!("Glasshouse", "Lora");
const OSWALD: Face = face!("Rooftop Watch", "Oswald");
const CINZEL: Face = face!("Ronin", "Cinzel");
const EXO: Face = face!("Sentinel", "Exo2");
const BANGERS: Face = face!("Kaiju", "Bangers");
const KIWI_MARU: Face = face!("Spirit Forest", "KiwiMaru-Medium");
const ORBITRON: Face = face!("Neon District", "Orbitron");
const ZEN_MARU: Face = face!("Koi Pond", "ZenMaruGothic-Bold");
const MALI: Face = face!("Lo-fi Study", "Mali-SemiBold");
const AUDIOWIDE: Face = face!("Midnight Drive", "Audiowide");

macro_rules! local {
    ($name:literal, $file:literal) => {
        (
            $file,
            include_bytes!(concat!("../../../assets/skins/", $name, ".nrskin/", $file)),
        )
    };
}

/// A painting made small: `cwebp -q 80 -resize 640 360 <Name>.nrskin/day.webp -o <Name>-day.webp`.
macro_rules! small {
    ($name:literal, $mode:literal) => {
        include_bytes!(concat!(
            "../../../assets/skins/shared/small/",
            $name,
            "-",
            $mode,
            ".webp"
        ))
    };
}

macro_rules! skin {
    ($collection:ident, $id:literal, $name:literal, $face:ident) => {
        Bundle {
            id: $id,
            name: $name,
            collection: $collection,
            heading_source: $face.source,
            files: &[
                local!($name, "skin.json"),
                local!($name, "night.webp"),
                local!($name, "day.webp"),
                local!($name, "depth.webp"),
                local!($name, "sounds/notice.m4a"),
                local!($name, "sounds/done.m4a"),
                $face.font,
                $face.licence,
            ],
            small: [small!($name, "day"), small!($name, "night")],
        }
    };
}

pub(super) static SHIPPED: &[Bundle] = &[
    skin!(HEROES, "sentinel", "Sentinel", EXO),
    skin!(HEROES, "rooftop-watch", "Rooftop Watch", OSWALD),
    skin!(HEROES, "ronin", "Ronin", CINZEL),
    skin!(HEROES, "noir", "Noir", LORA),
    skin!(NATURE, "aurora-bay", "Aurora Bay", EXO),
    skin!(NATURE, "whale-song", "Whale Song", LORA),
    skin!(NATURE, "koi-pond", "Koi Pond", ZEN_MARU),
    skin!(NATURE, "riviera", "Riviera", LORA),
    skin!(NATURE, "sakura-station", "Sakura Station", ZEN_MARU),
    skin!(FANTASY, "kingdom", "Kingdom", CINZEL),
    skin!(FANTASY, "dragon-roost", "Dragon Roost", CINZEL),
    skin!(FANTASY, "spirit-forest", "Spirit Forest", KIWI_MARU),
    skin!(FANTASY, "sky-islands", "Sky Islands", KIWI_MARU),
    skin!(FANTASY, "two-moons", "Two Moons", CINZEL),
    skin!(COZY, "glasshouse", "Glasshouse", LORA),
    skin!(COZY, "lo-fi-study", "Lo-fi Study", MALI),
    skin!(COZY, "fox-den", "Fox Den", LORA),
    skin!(COZY, "snow-cabin", "Snow Cabin", MALI),
    skin!(GAMES, "midnight-drive", "Midnight Drive", AUDIOWIDE),
    skin!(GAMES, "kaiju", "Kaiju", BANGERS),
    skin!(GAMES, "matchday", "Matchday", OSWALD),
    skin!(FUTURE, "neon-district", "Neon District", ORBITRON),
    skin!(FUTURE, "deep-space", "Deep Space", EXO),
    skin!(FUTURE, "event-horizon", "Event Horizon", EXO),
];
