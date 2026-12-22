//! The colours and terminal inks of a preset stay together, in the order the menus
//! and the skin picker offer them. A hand edit takes the mode off its preset.

use crate::strings::{key, Key};

/// One mode's background, foreground, accent and contrast.
pub type PresetColors = (&'static str, &'static str, &'static str, f64);
/// None uses xterm, an empty slice derives the terminal colours from the theme.
pub type PresetTerminal = Option<&'static [&'static str]>;
type AnsiColors = [&'static str; 16];

#[derive(Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub name: Key,
    /// Words a search of the themes finds it by, besides its name.
    pub keywords: &'static str,
    pub light: PresetColors,
    pub dark: PresetColors,
    pub terminal: (PresetTerminal, PresetTerminal),
}

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "northroom",
        name: key::APPEARANCE_PRESET_NORTHROOM,
        keywords: "northroom’s neutral default black white simple minimal monochrome",
        light: ("#FAFAFB", "#111113", "#111113", 50.0),
        dark: ("#111111", "#EEEEF0", "#EEEEF0", 50.0),
        terminal: (None, None),
    },
    Preset {
        id: "terminal",
        name: key::APPEARANCE_PRESET_TERMINAL,
        keywords: "shell green pale mint deep charcoal retro hacker",
        light: ("#F1F9F3", "#101911", "#30A054", 50.0),
        dark: ("#0B110D", "#DFECE1", "#30A054", 50.0),
        terminal: (None, None),
    },
    Preset {
        id: "nord",
        name: key::APPEARANCE_PRESET_NORD,
        keywords: "cool gray blue accents scandinavian slate grey",
        light: ("#ECEFF4", "#2E3440", "#5E81AC", 50.0),
        dark: ("#2E3440", "#D8DEE9", "#88C0D0", 50.0),
        terminal: (Some(&[]), Some(&NORD)),
    },
    Preset {
        id: "rose-pine",
        name: key::APPEARANCE_PRESET_ROSE_PINE,
        keywords: "dusty rose muted violet pastel pink purple rosepine warm",
        light: ("#FAF4ED", "#575279", "#907AA9", 50.0),
        dark: ("#191724", "#E0DEF4", "#C4A7E7", 50.0),
        terminal: (Some(&ROSE_PINE_DAWN), Some(&ROSE_PINE)),
    },
    Preset {
        id: "gruvbox",
        name: key::APPEARANCE_PRESET_GRUVBOX,
        keywords: "warm neutrals earthy highlights brown vintage",
        light: ("#FBF1C7", "#3C3836", "#D65D0E", 50.0),
        dark: ("#282828", "#EBDBB2", "#FE8019", 50.0),
        terminal: (Some(&GRUVBOX_LIGHT), Some(&GRUVBOX_DARK)),
    },
    Preset {
        id: "solarized",
        name: key::APPEARANCE_PRESET_SOLARIZED,
        keywords: "cream deep teal yellow warm solarized",
        light: ("#FDF6E3", "#586E75", "#268BD2", 50.0),
        dark: ("#002B36", "#93A1A1", "#268BD2", 50.0),
        terminal: (Some(&SOLARIZED), Some(&SOLARIZED)),
    },
    Preset {
        id: "github",
        name: key::APPEARANCE_PRESET_GITHUB,
        keywords: "cool whites deep charcoal developer blue code editor",
        light: ("#FFFFFF", "#1F2328", "#0969DA", 50.0),
        dark: ("#0D1117", "#F0F6FC", "#1F6FEB", 50.0),
        terminal: (Some(&GITHUB_LIGHT), Some(&GITHUB_DARK)),
    },
    Preset {
        id: "one-dark-pro",
        name: key::APPEARANCE_PRESET_ONE_DARK_PRO,
        keywords: "charcoal blue gray grey cool code editor",
        light: ("#FAFAFB", "#111113", "#4D78CC", 50.0),
        dark: ("#282C34", "#ABB2BF", "#4D78CC", 50.0),
        terminal: (Some(&[]), Some(&ONE_DARK_PRO)),
    },
    Preset {
        id: "dracula",
        name: key::APPEARANCE_PRESET_DRACULA,
        keywords: "violet accents ivory charcoal vampire pink purple code editor",
        light: ("#FFFBEB", "#1F1F1F", "#644AC9", 50.0),
        dark: ("#282A36", "#F8F8F2", "#BD93F9", 50.0),
        terminal: (Some(&ALUCARD), Some(&DRACULA)),
    },
    Preset {
        id: "ayu",
        name: key::APPEARANCE_PRESET_AYU,
        keywords: "warm gold quiet neutrals charcoal orange",
        light: ("#FCFCFC", "#5C6166", "#F29718", 50.0),
        dark: ("#10141C", "#BFBDB6", "#E6B450", 50.0),
        terminal: (Some(&AYU_LIGHT), Some(&AYU_DARK)),
    },
    Preset {
        id: "night-owl",
        name: key::APPEARANCE_PRESET_NIGHT_OWL,
        keywords: "midnight blue cool highlights dark code",
        light: ("#FBFBFB", "#403F53", "#2AA298", 50.0),
        dark: ("#011627", "#D6DEEB", "#7E57C2", 50.0),
        terminal: (Some(&NIGHT_OWL_LIGHT), Some(&NIGHT_OWL)),
    },
    Preset {
        id: "tokyo-night",
        name: key::APPEARANCE_PRESET_TOKYO_NIGHT,
        keywords: "blue violet city palette purple japan neon",
        light: ("#E6E7ED", "#343B59", "#2959AA", 50.0),
        dark: ("#1A1B26", "#A9B1D6", "#3D59A1", 50.0),
        terminal: (Some(&TOKYO_NIGHT_LIGHT), Some(&TOKYO_NIGHT)),
    },
    Preset {
        id: "synthwave-84",
        name: key::APPEARANCE_PRESET_SYNTHWAVE_84,
        keywords: "coral accents violet night palette pink retro synth wave 80s",
        light: ("#FAFAFB", "#111113", "#F97E72", 50.0),
        dark: ("#262335", "#FFFFFF", "#F97E72", 50.0),
        terminal: (Some(&[]), Some(&[])),
    },
    Preset {
        id: "cobalt2",
        name: key::APPEARANCE_PRESET_COBALT2,
        keywords: "saturated cobalt gold blue vivid orange",
        light: ("#FAFAFB", "#111113", "#FFC600", 50.0),
        dark: ("#193549", "#FFFFFF", "#FFC600", 50.0),
        terminal: (Some(&[]), Some(&COBALT2)),
    },
    Preset {
        id: "catppuccin",
        name: key::APPEARANCE_PRESET_CATPPUCCIN,
        keywords: "soft pastel accents lilac pink purple cute",
        light: ("#EFF1F5", "#4C4F69", "#8839EF", 50.0),
        dark: ("#1E1E2E", "#CDD6F4", "#CBA6F7", 50.0),
        terminal: (Some(&CATPPUCCIN_LATTE), Some(&CATPPUCCIN_MOCHA)),
    },
    Preset {
        id: "high-contrast",
        name: key::APPEARANCE_PRESET_HIGH_CONTRAST,
        keywords: "black white strong contrast high accessible bold",
        light: ("#FFFFFF", "#080808", "#003B98", 100.0),
        dark: ("#020304", "#FFFFFF", "#FFD84A", 100.0),
        terminal: (Some(&HIGH_CONTRAST_LIGHT), Some(&HIGH_CONTRAST_DARK)),
    },
    Preset {
        id: "graphite",
        name: key::APPEARANCE_PRESET_GRAPHITE,
        keywords: "charcoal pale gray neutral black white simple monochrome grey minimal",
        light: ("#F1F1F1", "#232323", "#424242", 48.0),
        dark: ("#191919", "#E5E5E5", "#C3C3C3", 44.0),
        terminal: (Some(&GRAPHITE_LIGHT), Some(&GRAPHITE_DARK)),
    },
    Preset {
        id: "newsprint",
        name: key::APPEARANCE_PRESET_NEWSPRINT,
        keywords: "warm paper near-black ink cream book beige reading minimal",
        light: ("#F8F3E7", "#29251C", "#8C2519", 63.0),
        dark: ("#1D1A17", "#EEE3CC", "#FF7968", 62.0),
        terminal: (Some(&NEWSPRINT_LIGHT), Some(&NEWSPRINT_DARK)),
    },
    Preset {
        id: "espresso",
        name: key::APPEARANCE_PRESET_ESPRESSO,
        keywords: "coffee cream brown warm latte mocha",
        light: ("#F3E2D1", "#321E17", "#813D1A", 48.0),
        dark: ("#241713", "#F9E4CB", "#EFAF74", 44.0),
        terminal: (Some(&ESPRESSO_LIGHT), Some(&ESPRESSO_DARK)),
    },
    Preset {
        id: "sage",
        name: key::APPEARANCE_PRESET_SAGE,
        keywords: "soft greens olive forest green nature pastel calm",
        light: ("#E7EFDF", "#1C3026", "#306441", 41.0),
        dark: ("#15221B", "#DCEAD8", "#A6D39B", 42.0),
        terminal: (Some(&SAGE_LIGHT), Some(&SAGE_DARK)),
    },
    Preset {
        id: "fog",
        name: key::APPEARANCE_PRESET_FOG,
        keywords: "misty blue gray cool grey soft pastel clean",
        light: ("#E6EBF1", "#263443", "#36556E", 37.0),
        dark: ("#1E2730", "#DCE7ED", "#A6BFDA", 39.0),
        terminal: (Some(&FOG_LIGHT), Some(&FOG_DARK)),
    },
    Preset {
        id: "oyster",
        name: key::APPEARANCE_PRESET_OYSTER,
        keywords: "warm blush neutral pink gray muted cream",
        light: ("#F3ECE8", "#372E33", "#6E535B", 36.0),
        dark: ("#282125", "#F7EAE2", "#D9ADA0", 38.0),
        terminal: (Some(&OYSTER_LIGHT), Some(&OYSTER_DARK)),
    },
    Preset {
        id: "fjord",
        name: key::APPEARANCE_PRESET_FJORD,
        keywords: "polar blue deep teal ocean arctic sea green calm",
        light: ("#E1F2F1", "#113336", "#006566", 52.0),
        dark: ("#09292F", "#D0F3EF", "#57DED2", 53.0),
        terminal: (Some(&FJORD_LIGHT), Some(&FJORD_DARK)),
    },
    Preset {
        id: "amethyst",
        name: key::APPEARANCE_PRESET_AMETHYST,
        keywords: "pale lilac rich plum purple violet pastel",
        light: ("#F1E9FC", "#321F53", "#7141AB", 47.0),
        dark: ("#241831", "#EEE6FE", "#C69EFF", 46.0),
        terminal: (Some(&AMETHYST_LIGHT), Some(&AMETHYST_DARK)),
    },
    Preset {
        id: "ultramarine",
        name: key::APPEARANCE_PRESET_ULTRAMARINE,
        keywords: "cobalt ink powder blue ocean vibrant",
        light: ("#E7EFFF", "#111E49", "#194FE2", 62.0),
        dark: ("#101A40", "#E2EBFF", "#7AAEFF", 62.0),
        terminal: (Some(&ULTRAMARINE_LIGHT), Some(&ULTRAMARINE_DARK)),
    },
    Preset {
        id: "tangerine",
        name: key::APPEARANCE_PRESET_TANGERINE,
        keywords: "soft orange dark cocoa peach warm brown",
        light: ("#FFF1DD", "#431F0D", "#B13F00", 57.0),
        dark: ("#23150C", "#FFE4C6", "#FF893D", 57.0),
        terminal: (Some(&TANGERINE_LIGHT), Some(&TANGERINE_DARK)),
    },
    Preset {
        id: "black-cherry",
        name: key::APPEARANCE_PRESET_BLACK_CHERRY,
        keywords: "wine red pale rose pink burgundy crimson",
        light: ("#FCE8EF", "#460F22", "#9F1646", 53.0),
        dark: ("#2E0B19", "#FFE3E9", "#FF759C", 56.0),
        terminal: (Some(&BLACK_CHERRY_LIGHT), Some(&BLACK_CHERRY_DARK)),
    },
    Preset {
        id: "mint-chip",
        name: key::APPEARANCE_PRESET_MINT_CHIP,
        keywords: "soft mint dark jade green pastel aqua teal",
        light: ("#DCFAEC", "#10382C", "#006745", 48.0),
        dark: ("#06251F", "#D2FBE8", "#5BF3B0", 51.0),
        terminal: (Some(&MINT_CHIP_LIGHT), Some(&MINT_CHIP_DARK)),
    },
    Preset {
        id: "amber-crt",
        name: key::APPEARANCE_PRESET_AMBER_CRT,
        keywords: "amber phosphor vintage display orange gold terminal monochrome retro yellow",
        light: ("#FFF2CE", "#352106", "#8B4800", 66.0),
        dark: ("#160F05", "#FFD579", "#FFAD24", 68.0),
        terminal: (Some(&AMBER_CRT_LIGHT), Some(&AMBER_CRT_DARK)),
    },
    Preset {
        id: "phosphor",
        name: key::APPEARANCE_PRESET_PHOSPHOR,
        keywords: "green vintage display retro hacker monochrome terminal matrix",
        light: ("#E1FADC", "#0C3112", "#175719", 62.0),
        dark: ("#041407", "#B5FFA0", "#4CF360", 65.0),
        terminal: (Some(&PHOSPHOR_LIGHT), Some(&PHOSPHOR_DARK)),
    },
    Preset {
        id: "bubblegum",
        name: key::APPEARANCE_PRESET_BUBBLEGUM,
        keywords: "candy pinks plum pink pastel colorful",
        light: ("#FFE6F7", "#410E4D", "#A11174", 48.0),
        dark: ("#2D1137", "#FFE1FA", "#FF8BDD", 48.0),
        terminal: (Some(&BUBBLEGUM_LIGHT), Some(&BUBBLEGUM_DARK)),
    },
    Preset {
        id: "electric",
        name: key::APPEARANCE_PRESET_ELECTRIC,
        keywords: "cyan violet deep navy bright colorful cyberpunk neon blue",
        light: ("#EBF7FF", "#131A3B", "#6633CB", 71.0),
        dark: ("#080C1B", "#EDF7FF", "#16DBFF", 73.0),
        terminal: (Some(&ELECTRIC_LIGHT), Some(&ELECTRIC_DARK)),
    },
];

/// The published terminal colours come from Nord and Rosé Pine's Alacritty themes,
/// Solarized's README, Gruvbox's Vim colours and the VS Code themes' terminal colours
/// (GitHub v6.7.0, One Dark Pro, Dracula and Alucard from the Cursor port, Ayu, Night
/// Owl, Tokyo Night, Cobalt2 and Catppuccin v3.19.0, all MIT).
const NORD: AnsiColors = [
    "#3B4252", "#BF616A", "#A3BE8C", "#EBCB8B", "#81A1C1", "#B48EAD", "#88C0D0", "#E5E9F0",
    "#4C566A", "#BF616A", "#A3BE8C", "#EBCB8B", "#81A1C1", "#B48EAD", "#8FBCBB", "#ECEFF4",
];
const ROSE_PINE: AnsiColors = [
    "#26233A", "#EB6F92", "#31748F", "#F6C177", "#9CCFD8", "#C4A7E7", "#EBBCBA", "#E0DEF4",
    "#6E6A86", "#EB6F92", "#31748F", "#F6C177", "#9CCFD8", "#C4A7E7", "#EBBCBA", "#E0DEF4",
];
const ROSE_PINE_DAWN: AnsiColors = [
    "#F2E9E1", "#B4637A", "#286983", "#EA9D34", "#56949F", "#907AA9", "#D7827E", "#575279",
    "#9893A5", "#B4637A", "#286983", "#EA9D34", "#56949F", "#907AA9", "#D7827E", "#575279",
];
const GRUVBOX_DARK: AnsiColors = [
    "#282828", "#CC241D", "#98971A", "#D79921", "#458588", "#B16286", "#689D6A", "#A89984",
    "#928374", "#FB4934", "#B8BB26", "#FABD2F", "#83A598", "#D3869B", "#8EC07C", "#EBDBB2",
];
const GRUVBOX_LIGHT: AnsiColors = [
    "#FBF1C7", "#CC241D", "#98971A", "#D79921", "#458588", "#B16286", "#689D6A", "#7C6F64",
    "#928374", "#9D0006", "#79740E", "#B57614", "#076678", "#8F3F71", "#427B58", "#3C3836",
];
const GITHUB_LIGHT: AnsiColors = [
    "#1F2328", "#CF222E", "#116329", "#4D2D00", "#0969DA", "#8250DF", "#1B7C83", "#59636E",
    "#393F46", "#A40E26", "#1A7F37", "#633C01", "#218BFF", "#A475F9", "#3192AA", "#818B98",
];
const GITHUB_DARK: AnsiColors = [
    "#656C76", "#FF7B72", "#3FB950", "#D29922", "#58A6FF", "#BE8FFF", "#39C5CF", "#D1D7E0",
    "#9198A1", "#FFA198", "#56D364", "#E3B341", "#79C0FF", "#D2A8FF", "#56D4DD", "#F0F6FC",
];
const ONE_DARK_PRO: AnsiColors = [
    "#3F4451", "#E05561", "#8CC265", "#D18F52", "#4AA5F0", "#C162DE", "#42B3C2", "#D7DAE0",
    "#4F5666", "#FF616E", "#A5E075", "#F0A45D", "#4DC4FF", "#DE73FF", "#4CD1E0", "#E6E6E6",
];
const ALUCARD: AnsiColors = [
    "#FFFBEB", "#CB3A2A", "#14710A", "#846E15", "#644AC9", "#A3144D", "#036A96", "#1F1F1F",
    "#6C664B", "#D74C3D", "#198D0C", "#9E841A", "#7862D0", "#BF185A", "#047FB4", "#2C2B31",
];
const DRACULA: AnsiColors = [
    "#21222C", "#FF5555", "#50FA7B", "#F1FA8C", "#BD93F9", "#FF79C6", "#8BE9FD", "#F8F8F2",
    "#6272A4", "#FF6E6E", "#69FF94", "#FFFFA5", "#D6ACFF", "#FF92DF", "#A4FFFF", "#FFFFFF",
];
const AYU_LIGHT: AnsiColors = [
    "#000000", "#F06B6C", "#6CBF43", "#E7A100", "#21A1E2", "#A176CB", "#4ABC96", "#C7C7C7",
    "#686868", "#F07171", "#86B300", "#EBA400", "#22A4E6", "#A37ACC", "#4CBF99", "#D1D1D1",
];
const AYU_DARK: AnsiColors = [
    "#1B1F29", "#F06B73", "#70BF56", "#FDB04C", "#4FBFFF", "#D0A1FF", "#93E2C8", "#C7C7C7",
    "#686868", "#F07178", "#AAD94C", "#FFB454", "#59C2FF", "#D2A6FF", "#95E6CB", "#FFFFFF",
];
const NIGHT_OWL_LIGHT: AnsiColors = [
    "#403F53", "#DE3D3B", "#08916A", "#E0AF02", "#288ED7", "#D6438A", "#2AA298", "#93A1A1",
    "#403F53", "#DE3D3B", "#08916A", "#DAAA01", "#288ED7", "#D6438A", "#2AA298", "#93A1A1",
];
const NIGHT_OWL: AnsiColors = [
    "#011627", "#EF5350", "#22DA6E", "#C5E478", "#82AAFF", "#C792EA", "#21C7A8", "#FFFFFF",
    "#575656", "#EF5350", "#22DA6E", "#FFEB95", "#82AAFF", "#C792EA", "#7FDBCA", "#FFFFFF",
];
const TOKYO_NIGHT_LIGHT: AnsiColors = [
    "#343B58", "#8C4351", "#33635C", "#8F5E15", "#2959AA", "#7B43BA", "#006C86", "#707280",
    "#343B58", "#8C4351", "#33635C", "#8F5E15", "#2959AA", "#7B43BA", "#006C86", "#707280",
];
const TOKYO_NIGHT: AnsiColors = [
    "#363B54", "#F7768E", "#73DACA", "#E0AF68", "#7AA2F7", "#BB9AF7", "#7DCFFF", "#787C99",
    "#363B54", "#F7768E", "#73DACA", "#E0AF68", "#7AA2F7", "#BB9AF7", "#7DCFFF", "#ACB0D0",
];
const COBALT2: AnsiColors = [
    "#000000", "#FF628C", "#3AD900", "#FFC600", "#0088FF", "#FB94FF", "#80FCFF", "#FFFFFF",
    "#0050A4", "#FF628C", "#3AD900", "#FFC600", "#0088FF", "#FB94FF", "#80FCFF", "#FFFFFF",
];
const CATPPUCCIN_LATTE: AnsiColors = [
    "#5C5F77", "#D20F39", "#40A02B", "#DF8E1D", "#1E66F5", "#EA76CB", "#179299", "#ACB0BE",
    "#6C6F85", "#DE293E", "#49AF3D", "#EEA02D", "#456EFF", "#FE85D8", "#2D9FA8", "#BCC0CC",
];
const CATPPUCCIN_MOCHA: AnsiColors = [
    "#45475A", "#F38BA8", "#A6E3A1", "#F9E2AF", "#89B4FA", "#F5C2E7", "#94E2D5", "#A6ADC8",
    "#585B70", "#F37799", "#89D88B", "#EBD391", "#74A8FC", "#F2AEDE", "#6BD7CA", "#BAC2DE",
];
const SOLARIZED: AnsiColors = [
    "#073642", "#DC322F", "#859900", "#B58900", "#268BD2", "#D33682", "#2AA198", "#EEE8D5",
    "#002B36", "#CB4B16", "#586E75", "#657B83", "#839496", "#6C71C4", "#93A1A1", "#FDF6E3",
];

/// Northroom's other presets use their own sixteen inks, in ANSI order.
const HIGH_CONTRAST_LIGHT: AnsiColors = [
    "#E4E4E4", "#97001A", "#005825", "#633C00", "#003393", "#70007D", "#005562", "#303030",
    "#686868", "#750216", "#02451E", "#4D3002", "#022972", "#570261", "#02434C", "#080808",
];
const HIGH_CONTRAST_DARK: AnsiColors = [
    "#1E1F20", "#FF8491", "#70F597", "#FFD84A", "#83BCFF", "#EFA3FF", "#6BEFF4", "#D7D7D7",
    "#9C9D9D", "#FFA2AB", "#92F7B0", "#FFE175", "#A1CCFF", "#F3B9FF", "#8FF3F7", "#FFFFFF",
];
const GRAPHITE_LIGHT: AnsiColors = [
    "#DADADA", "#7E4444", "#365B43", "#6A542E", "#3E567A", "#684667", "#325D61", "#444444",
    "#737373", "#683C3C", "#314E3B", "#59482B", "#384A65", "#573E57", "#2E4F52", "#232323",
];
const GRAPHITE_DARK: AnsiColors = [
    "#2F2F2F", "#DB9999", "#A0C7A3", "#D2BE8A", "#9EB9DC", "#C5A2D3", "#96C8C7", "#C4C4C4",
    "#959595", "#DDABAB", "#B1CEB3", "#D7C7A0", "#AFC4DE", "#CDB2D7", "#A9CFCE", "#E5E5E5",
];
const NEWSPRINT_LIGHT: AnsiColors = [
    "#E1DCD1", "#A1251E", "#365E36", "#845810", "#184D71", "#7B375F", "#1F5C61", "#4A463C",
    "#7A756B", "#84251E", "#335030", "#6E4C13", "#1C435D", "#67334F", "#214F50", "#29251C",
];
const NEWSPRINT_DARK: AnsiColors = [
    "#34302B", "#EA7868", "#A9C985", "#EEC170", "#90B7D3", "#D399B4", "#84BCB0", "#CDC3AF",
    "#9C9585", "#EB9280", "#BACF96", "#EEC986", "#A7C2D1", "#D9ABBA", "#9DC5B7", "#EEE3CC",
];
const ESPRESSO_LIGHT: AnsiColors = [
    "#DECCBD", "#8B2819", "#4E5B24", "#7F4907", "#30557C", "#803F59", "#225E58", "#513D35",
    "#7D6A60", "#762619", "#474C21", "#6D3F0B", "#304864", "#6D3749", "#264F48", "#321E17",
];
const ESPRESSO_DARK: AnsiColors = [
    "#3B2E27", "#FF8F6F", "#C8D88E", "#EFB76D", "#A1C5E3", "#E4A0B5", "#8FCDBB", "#D7C3AE",
    "#A69483", "#FEA385", "#D4DB9D", "#F1C284", "#B6CCDD", "#E9B0BA", "#A8D3BF", "#F9E4CB",
];
const SAGE_LIGHT: AnsiColors = [
    "#D1DACB", "#983D36", "#336034", "#6F5416", "#355A77", "#765073", "#225F5A", "#3C4F44",
    "#6B7A6E", "#7A3A32", "#2D5431", "#5B4B1A", "#2F5064", "#604861", "#21544E", "#1C3026",
];
const SAGE_DARK: AnsiColors = [
    "#2B3830", "#F28C7E", "#A6D39B", "#D7BE73", "#8DBBCB", "#CCA5C7", "#84C9B7", "#BCCABA",
    "#8E9C8E", "#EDA394", "#B3D9AA", "#D8C98B", "#A0C6CE", "#D0B6CB", "#99D1BF", "#DCEAD8",
];
const FOG_LIGHT: AnsiColors = [
    "#D1D7DE", "#923944", "#38604F", "#815319", "#2F567A", "#604F80", "#256272", "#45515F",
    "#717B87", "#783844", "#34554C", "#6B4C23", "#2D4E6D", "#524971", "#255767", "#263443",
];
const FOG_DARK: AnsiColors = [
    "#333C45", "#F1999C", "#9BD1B1", "#EACA96", "#A6BFDA", "#BFB0E6", "#89CDD1", "#BEC8CF",
    "#929CA3", "#ECACAF", "#ABD6BF", "#E7D1AB", "#B3C9DF", "#C6BDE8", "#9DD3D8", "#DCE7ED",
];
const OYSTER_LIGHT: AnsiColors = [
    "#DED7D4", "#954147", "#426345", "#825029", "#4C557C", "#794F6D", "#305E67", "#554C50",
    "#80787A", "#7E3C42", "#3F5641", "#70482B", "#474C6A", "#69475F", "#32525B", "#372E33",
];
const OYSTER_DARK: AnsiColors = [
    "#3F373A", "#EB9293", "#B8CFA2", "#E8BC89", "#A4BADA", "#E6A6CE", "#88C5C9", "#D6CAC4",
    "#A69C98", "#EEA7A6", "#C7D5B1", "#ECC79E", "#B8C6DC", "#EAB6D3", "#A3CECF", "#F7EAE2",
];
const FJORD_LIGHT: AnsiColors = [
    "#CADDDC", "#9F3440", "#1E633D", "#885400", "#21599A", "#794977", "#006566", "#325254",
    "#627D7F", "#7D343E", "#1B573B", "#6B4C0D", "#1D5082", "#604467", "#04595A", "#113336",
];
const FJORD_DARK: AnsiColors = [
    "#1F3F44", "#FF9587", "#A4E19A", "#FFCE79", "#90C5FA", "#E3A0DF", "#57DED2", "#B0D3D0",
    "#82A4A4", "#F4ACA0", "#AFE5AE", "#F4D795", "#9FD0F7", "#DEB4E3", "#74E3D9", "#D0F3EF",
];
const AMETHYST_LIGHT: AnsiColors = [
    "#DCD3E9", "#AE2145", "#256141", "#864B00", "#3D49AE", "#853B9F", "#006572", "#513F6E",
    "#7C6E95", "#902148", "#285145", "#724014", "#3A3F98", "#71348D", "#0C546B", "#321F53",
];
const AMETHYST_DARK: AnsiColors = [
    "#3A2F48", "#FF83A5", "#8EE2B3", "#FBD486", "#9FB4FF", "#D89CF0", "#72DEDE", "#CEC5DD",
    "#9F96AE", "#FB9BBA", "#A5E3C5", "#F8D8A3", "#B2C0FF", "#DDAEF3", "#90E0E6", "#EEE6FE",
];
const ULTRAMARINE_LIGHT: AnsiColors = [
    "#CFD8EB", "#A81B3E", "#0A633E", "#885108", "#194FC6", "#713CAA", "#015F7C", "#333F66",
    "#647090", "#841C41", "#0C5241", "#6B4518", "#1743A8", "#5A3593", "#054F70", "#111E49",
];
const ULTRAMARINE_DARK: AnsiColors = [
    "#273155", "#FF899E", "#6EE7AE", "#FFD077", "#7AAEFF", "#D2A3FF", "#58DCFA", "#C0CAE0",
    "#9099B5", "#F8A1B5", "#8AE8C1", "#F8D698", "#93BDFF", "#D6B4FF", "#79E0FB", "#E2EBFF",
];
const TANGERINE_LIGHT: AnsiColors = [
    "#EADAC6", "#AE3211", "#286332", "#915300", "#185493", "#A72B65", "#006564", "#61412E",
    "#8C715E", "#942D10", "#2E5329", "#7E4703", "#224773", "#8F2850", "#10544F", "#431F0D",
];
const TANGERINE_DARK: AnsiColors = [
    "#3B2C20", "#FF7558", "#B2E196", "#FFB446", "#81BFFF", "#F595BE", "#72DDD1", "#DCC3A8",
    "#A9937D", "#FF9072", "#C4E2A2", "#FFC065", "#9FC8F1", "#F7A8C0", "#94DFCE", "#FFE4C6",
];
const BLACK_CHERRY_LIGHT: AnsiColors = [
    "#E8D0D8", "#A31639", "#066541", "#8B4512", "#354E92", "#912171", "#005F65", "#633243",
    "#8D6472", "#8D1433", "#15503A", "#7A3816", "#393F77", "#7F1D5E", "#114C55", "#460F22",
];
const BLACK_CHERRY_DARK: AnsiColors = [
    "#452330", "#FF758C", "#AADB98", "#FFB966", "#99BFFF", "#FF94CE", "#81DFCB", "#DEC0C8",
    "#AD8F98", "#FF8FA2", "#BEDDAB", "#FFC385", "#B1C8FA", "#FFA7D4", "#9FE0D2", "#FFE3E9",
];
const MINT_CHIP_LIGHT: AnsiColors = [
    "#C6E5D7", "#AC2343", "#00633C", "#835100", "#2259A5", "#823A9A", "#03626C", "#31574B",
    "#608477", "#87283D", "#045938", "#674B0B", "#1E5188", "#673A80", "#06585D", "#10382C",
];
const MINT_CHIP_DARK: AnsiColors = [
    "#1C3D35", "#FF838E", "#5BF3B0", "#F8D180", "#82BFFF", "#F7A5E1", "#4BE2DB", "#B1D9C8",
    "#82A89A", "#F4A0A4", "#78F5BD", "#EFDB99", "#95CDF9", "#EEBAE3", "#6BE8DE", "#D2FBE8",
];
const AMBER_CRT_LIGHT: AnsiColors = [
    "#E9DBB8", "#A02700", "#52610F", "#854400", "#394E6D", "#853033", "#355E46", "#554226",
    "#847354", "#862601", "#4B520D", "#723C01", "#384354", "#722C28", "#354F37", "#352106",
];
const AMBER_CRT_DARK: AnsiColors = [
    "#302512", "#FF7744", "#DADD76", "#FFAD24", "#C6BCC2", "#F6A47F", "#AFDB9B", "#DAB566",
    "#A4884C", "#FF8E51", "#E3DB77", "#FFB738", "#D4C2B0", "#F8B07E", "#C2DA93", "#FFD579",
];
const PHOSPHOR_LIGHT: AnsiColors = [
    "#CAE4C6", "#983E2B", "#005B17", "#595E03", "#205777", "#74416B", "#006653", "#2E5132",
    "#5F7F61", "#763B25", "#035116", "#475307", "#1B4E5F", "#5B3D56", "#035943", "#0C3112",
];
const PHOSPHOR_DARK: AnsiColors = [
    "#172E18", "#FF916C", "#55E763", "#DCFF61", "#7AC9DE", "#CFB2E1", "#54F0AE", "#99D988",
    "#70A364", "#EDAB78", "#6CED72", "#D3FF70", "#88D6CF", "#C9C4D1", "#6BF4AB", "#B5FFA0",
];
const BUBBLEGUM_LIGHT: AnsiColors = [
    "#EACEE4", "#A01D5C", "#1F634D", "#894605", "#473FAB", "#941284", "#006074", "#5F3168",
    "#8B628F", "#891958", "#274F4D", "#783916", "#463394", "#801177", "#104C6B", "#410E4D",
];
const BUBBLEGUM_DARK: AnsiColors = [
    "#44284C", "#FF789D", "#A4F5BC", "#FFD66A", "#A3B2FF", "#FF8BDD", "#64EFEE", "#DDC0DB",
    "#AD90AE", "#FF91B3", "#BAF0CB", "#FFD98D", "#B9BDFE", "#FFA0E4", "#89ECF1", "#FFE1FA",
];
const ELECTRIC_LIGHT: AnsiColors = [
    "#D3DFE9", "#B10737", "#006439", "#874500", "#003DC6", "#8B08A7", "#005D79", "#363D5A",
    "#677087", "#8B0C38", "#055239", "#6B3B0E", "#0535A5", "#6E0C8D", "#054D6A", "#131A3B",
];
const ELECTRIC_DARK: AnsiColors = [
    "#212634", "#FF668A", "#45FC9E", "#FFE03B", "#739EFF", "#F77BFF", "#16DBFF", "#C8D1DB",
    "#949BA6", "#FB89A6", "#6DFBB5", "#FBE66A", "#90B3FF", "#F599FF", "#4AE2FF", "#EDF7FF",
];
