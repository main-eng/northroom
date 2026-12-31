//! What each release ships: its programs, the Cargo workspace and target each is built from,
//! and the other works (scripts, fonts, a model) that go with them. Paths are from the
//! repository's root.

/// A system a release is made for, each with its own acknowledgements file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Linux,
    Windows,
    /// The iPhone app (`apps/ios`).
    Phone,
}

impl Platform {
    pub const ALL: [Platform; 4] = [
        Platform::Mac,
        Platform::Linux,
        Platform::Windows,
        Platform::Phone,
    ];

    /// The file that is written, and that the release carries as `Acknowledgements.txt`.
    pub fn file(self) -> &'static str {
        match self {
            Platform::Mac => "apps/native/acknowledgements/mac.txt",
            Platform::Linux => "apps/native/acknowledgements/linux.txt",
            Platform::Windows => "apps/native/acknowledgements/windows.txt",
            Platform::Phone => "apps/native/acknowledgements/phone.txt",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Platform::Mac => "Northroom for macOS",
            Platform::Linux => "Northroom for Linux",
            Platform::Windows => "Northroom for Windows",
            Platform::Phone => "Northroom for iPhone",
        }
    }

    /// The target the release's programs are built for, which decides the crates each
    /// system's code pulls in.
    pub fn target(self) -> &'static str {
        match self {
            Platform::Mac => "aarch64-apple-darwin",
            Platform::Linux => "x86_64-unknown-linux-gnu",
            Platform::Windows => "x86_64-pc-windows-msvc",
            Platform::Phone => "aarch64-apple-ios",
        }
    }

    /// The programs the release holds, as `scripts/build.sh` builds them and `bundle.sh`,
    /// `package-linux.sh` and `package-windows.sh` pack them; for the iPhone, the Rust library
    /// inside iroh's Swift package.
    pub fn programs(self) -> &'static [Program] {
        match self {
            Platform::Mac | Platform::Linux | Platform::Windows => {
                &[SHELL, KEEPER, BRIDGE, HOST, SCRIBE]
            }
            Platform::Phone => &[IROH_FFI],
        }
    }
}

/// A program a release holds: the package that builds it.
#[derive(Debug)]
pub struct Program {
    /// The folder of the package, which Cargo finds the workspace from.
    pub workspace: Workspace,
    pub package: &'static str,
    pub features: &'static [&'static str],
}

#[derive(Debug)]
pub enum Workspace {
    /// A package of the workspace in `apps/native`.
    Here(&'static str),
    /// iroh's Swift package, which the iPhone app pins in `Package.resolved` and Swift Package
    /// Manager checks out under `apps/ios/.build/checkouts` (`swift package resolve`): its
    /// library is built from its own Cargo workspace there.
    SwiftPackage(&'static str),
}

/// The app, with the core linked in.
const SHELL: Program = Program {
    workspace: Workspace::Here("apps/native/gpui/shell"),
    package: "shell",
    features: &[],
};
const KEEPER: Program = Program {
    workspace: Workspace::Here("apps/native/crates/northroom-keeper"),
    package: "northroom-keeper",
    features: &[],
};
const BRIDGE: Program = Program {
    workspace: Workspace::Here("apps/native/crates/northroom-bridge"),
    package: "northroom-bridge",
    features: &[],
};
const HOST: Program = Program {
    workspace: Workspace::Here("apps/native/crates/northroom-host"),
    package: "northroom-host",
    features: &[],
};
/// The scribe with its speech engine (transcribe.cpp, ggml).
const SCRIBE: Program = Program {
    workspace: Workspace::Here("apps/native/crates/northroom-scribe"),
    package: "northroom-scribe",
    features: &["program"],
};
const IROH_FFI: Program = Program {
    workspace: Workspace::SwiftPackage("iroh-swift"),
    package: "iroh-ffi",
    features: &[],
};

/// A work that is not a Rust package: a script, a font, an icon set or a model.
#[derive(Debug)]
pub struct Work {
    pub name: &'static str,
    /// Empty for a work without one.
    pub version: &'static str,
    pub address: &'static str,
    /// Its licence's SPDX identifier, or the licence's name where SPDX has none.
    pub licence: &'static str,
    /// The file that holds its licence and notice.
    pub text: &'static str,
    /// The files and folders it is, which every file in `SHIPPED_FOLDERS` must be one of.
    pub covers: &'static [&'static str],
    pub on: &'static [Platform],
}

const DESKTOP: &[Platform] = &[Platform::Mac, Platform::Linux, Platform::Windows];
const EVERYWHERE: &[Platform] = &Platform::ALL;

/// Folders whose every file ships, in the page host's resources or compiled into a program:
/// each must be a `Work`'s, or a work's licence.
pub const SHIPPED_FOLDERS: [&str; 4] = [
    "apps/native/gpui/webhost/resources",
    "apps/native/core/assets/fonts",
    "apps/native/core/assets/generated",
    "apps/native/core/src/skin/daylight",
];

/// The syntax highlighter's grammars and themes (`core/assets/generated/syntax`, written by
/// `scripts/syntax/grammars.ts`) are shiki's, as its npm packages ship them, and its tokenizer is
/// vscode-textmate's, written again in Rust (`core/src/highlight`). Oniguruma, which matches the
/// grammars' patterns, is built from the `onig_sys` crate's sources and named with the crates.
macro_rules! bundled {
    ($name:literal, $version:literal, $text:literal) => {
        Work {
            name: $name,
            version: $version,
            address: concat!("https://www.npmjs.com/package/", $name),
            licence: "MIT",
            text: concat!("apps/native/core/assets/licenses/syntax/", $text),
            covers: &[],
            on: DESKTOP,
        }
    };
}

pub const WORKS: &[Work] = &[
    Work {
        name: "Rust standard library",
        version: "",
        address: "https://github.com/rust-lang/rust",
        licence: "Apache-2.0 OR MIT",
        text: "apps/native/core/assets/licenses/rust.txt",
        covers: &[],
        on: EVERYWHERE,
    },
    Work {
        name: "GSAP",
        version: "3.15.0",
        address: "https://gsap.com",
        licence: "GSAP Standard License",
        text: "apps/native/gpui/webhost/resources/vendor/gsap-3.15.0/LICENSE.txt",
        covers: &["apps/native/gpui/webhost/resources/vendor/gsap-3.15.0"],
        on: DESKTOP,
    },
    Work {
        name: "three.js",
        version: "0.186.0",
        address: "https://threejs.org",
        licence: "MIT",
        text: "apps/native/gpui/webhost/resources/vendor/three-0.186.0/LICENSE",
        covers: &["apps/native/gpui/webhost/resources/vendor/three-0.186.0"],
        on: DESKTOP,
    },
    // The sound of a call on the iPhone, and the libraries inside it.
    Work {
        name: "WebRTC",
        version: "159.0.0",
        address: "https://github.com/stasel/WebRTC",
        licence: "BSD-3-Clause",
        text: "apps/native/core/assets/licenses/WebRTC.txt",
        covers: &[],
        on: &[Platform::Phone],
    },
    Work {
        name: "Inter",
        version: "",
        address: "https://rsms.me/inter",
        licence: "OFL-1.1",
        text: "apps/native/gpui/webhost/resources/fonts/OFL-Inter.txt",
        covers: &[
            "apps/native/gpui/webhost/resources/fonts/Inter-latin.woff2",
            "apps/native/core/assets/fonts/Inter-latin.woff2",
        ],
        on: EVERYWHERE,
    },
    Work {
        name: "Geist Mono",
        version: "",
        address: "https://vercel.com/font",
        licence: "OFL-1.1",
        text: "apps/native/gpui/webhost/resources/fonts/OFL-GeistMono.txt",
        covers: &[
            "apps/native/gpui/webhost/resources/fonts/GeistMono-latin.woff2",
            "apps/native/core/assets/fonts/GeistMono-latin.woff2",
        ],
        on: EVERYWHERE,
    },
    Work {
        name: "JetBrains Mono",
        version: "",
        address: "https://www.jetbrains.com/lp/mono",
        licence: "OFL-1.1",
        text: "apps/native/gpui/webhost/resources/fonts/OFL-JetBrainsMono.txt",
        covers: &["apps/native/gpui/webhost/resources/fonts/JetBrainsMono-SemiBold.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Cinzel",
        version: "",
        address: "https://github.com/NDISCOVER/Cinzel",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Cinzel/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Cinzel/Cinzel.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Oswald",
        version: "",
        address: "https://github.com/googlefonts/OswaldFont",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Oswald/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Oswald/Oswald.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Bangers",
        version: "",
        address: "https://github.com/googlefonts/bangers",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Bangers/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Bangers/Bangers.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Zen Maru Gothic",
        version: "",
        address: "https://github.com/googlefonts/zen-marugothic",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/ZenMaruGothic-Bold/OFL.txt",
        covers: &[
            "apps/native/core/assets/skins/shared/faces/ZenMaruGothic-Bold/ZenMaruGothic-Bold.ttf",
        ],
        on: DESKTOP,
    },
    Work {
        name: "Kiwi Maru",
        version: "",
        address: "https://github.com/Kiwi-KawagotoKajiru/Kiwi-Maru",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/KiwiMaru-Medium/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/KiwiMaru-Medium/KiwiMaru-Medium.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Orbitron",
        version: "",
        address: "https://github.com/theleagueof/orbitron",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Orbitron/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Orbitron/Orbitron.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Exo 2",
        version: "",
        address: "https://github.com/googlefonts/Exo-2.0",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Exo2/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Exo2/Exo2.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Audiowide",
        version: "",
        address: "https://fonts.google.com/specimen/Audiowide",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Audiowide/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Audiowide/Audiowide.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Lora",
        version: "",
        address: "https://github.com/cyrealtype/Lora-Cyrillic",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Lora/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Lora/Lora.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Mali",
        version: "",
        address: "https://github.com/cadsondemak/Mali",
        licence: "OFL-1.1",
        text: "apps/native/core/assets/skins/shared/faces/Mali-SemiBold/OFL.txt",
        covers: &["apps/native/core/assets/skins/shared/faces/Mali-SemiBold/Mali-SemiBold.ttf"],
        on: DESKTOP,
    },
    Work {
        name: "Lucide",
        version: "",
        address: "https://lucide.dev",
        licence: "ISC",
        text: "apps/native/core/assets/licenses/Lucide.txt",
        covers: &[],
        on: DESKTOP,
    },
    // Windows' names for the time zones (`core/src/skin/daylight.rs`).
    Work {
        name: "Unicode CLDR",
        version: "46",
        address: "https://cldr.unicode.org",
        licence: "Unicode-3.0",
        text: "apps/native/core/assets/licenses/Unicode.txt",
        covers: &["apps/native/core/src/skin/daylight"],
        on: &[Platform::Windows],
    },
    Work {
        name: "Parakeet TDT 0.6B v3 (downloaded by the scribe, not part of the app)",
        version: "",
        address: "https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3",
        licence: "CC-BY-4.0",
        text: "apps/native/core/assets/licenses/Parakeet.txt",
        covers: &[],
        on: DESKTOP,
    },
    // The scribe's engine is compiled with both, off a Mac (`scripts/with-speech-engine.sh`).
    Work {
        name: "Vulkan-Headers",
        version: "1.4.370",
        address: "https://github.com/KhronosGroup/Vulkan-Headers",
        licence: "MIT",
        text: "apps/native/core/assets/licenses/Vulkan.txt",
        covers: &[],
        on: &[Platform::Linux, Platform::Windows],
    },
    Work {
        name: "SPIRV-Headers",
        version: "1.4.370",
        address: "https://github.com/KhronosGroup/SPIRV-Headers",
        licence: "MIT-Khronos-old",
        text: "apps/native/core/assets/licenses/SPIRV.txt",
        covers: &[],
        on: &[Platform::Linux, Platform::Windows],
    },
    Work {
        name: "shiki",
        version: "4.6.0",
        address: "https://shiki.style",
        licence: "MIT",
        text: "apps/native/core/assets/licenses/syntax/shiki.txt",
        covers: &["apps/native/core/assets/generated/syntax"],
        on: DESKTOP,
    },
    bundled!("@shikijs/langs", "4.6.0", "shiki.txt"),
    bundled!("@shikijs/themes", "4.6.0", "shiki.txt"),
    bundled!("@shikijs/vscode-textmate", "10.1.0", "vscode-textmate.txt"),
    Work {
        name: "Visual Studio Code's grammars for JavaScript, TypeScript, TSX, JSX, JSON, shell \
               script, CSS, HTML, Python, Rust, Go, Markdown and SQL",
        version: "",
        address: "https://github.com/microsoft/vscode",
        licence: "MIT",
        text: "apps/native/core/assets/licenses/syntax/vscode.txt",
        covers: &[],
        on: DESKTOP,
    },
    Work {
        name: "TextMate's YAML grammar",
        version: "",
        address: "https://github.com/textmate/yaml.tmbundle",
        licence: "TextMate YAML bundle license",
        text: "apps/native/core/assets/licenses/syntax/yaml.tmbundle.txt",
        covers: &[],
        on: DESKTOP,
    },
    Work {
        name: "GitHub's Dark Default and Light Default themes",
        version: "",
        address: "https://github.com/primer/github-vscode-theme",
        licence: "MIT",
        text: "apps/native/core/assets/licenses/syntax/github-vscode-theme.txt",
        covers: &[],
        on: DESKTOP,
    },
];
