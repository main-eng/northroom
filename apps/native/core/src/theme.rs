//! The appearance kernel: derives every chrome colour from a person's background, text, accent
//! and contrast choices. `tests/files/theme_parity.rs` pins it to recorded choices and their colours.
//!
//! The surface ladder keeps each rung's lightness distance from the ground, so panels stay
//! distinct on any background. Contrast floors are enforced by moving the value, never by
//! warning.

/// A colour in OKLCH: perceptual lightness 0–1, chroma, hue in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f64,
    pub c: f64,
    pub h: f64,
}

#[derive(Clone, Copy)]
struct LinearRgb {
    r: f64,
    g: f64,
    b: f64,
}

fn clamp01(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn srgb_to_linear(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(channel: f64) -> f64 {
    if channel <= 0.003_130_8 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    }
}

fn oklab_to_linear(l: f64, a: f64, b: f64) -> LinearRgb {
    let long = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let medium = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let short = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    LinearRgb {
        r: 4.076_741_662_1 * long - 3.307_711_591_3 * medium + 0.230_969_929_2 * short,
        g: -1.268_438_004_6 * long + 2.609_757_401_1 * medium - 0.341_319_396_5 * short,
        b: -0.004_196_086_3 * long - 0.703_418_614_7 * medium + 1.707_614_701 * short,
    }
}

/// Parses `#RRGGBB` (the `#` optional).
fn hex_to_linear(hex: &str) -> Option<LinearRgb> {
    let digits = hex.trim().trim_start_matches('#');
    if digits.len() != 6 {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    let channel = |shift: u32| srgb_to_linear(f64::from((value >> shift) & 0xff) / 255.0);
    Some(LinearRgb {
        r: channel(16),
        g: channel(8),
        b: channel(0),
    })
}

/// True when every channel lands inside sRGB, within a rounding epsilon.
fn is_displayable(color: LinearRgb) -> bool {
    const EPSILON: f64 = 1e-4;
    [color.r, color.g, color.b]
        .iter()
        .all(|channel| *channel >= -EPSILON && *channel <= 1.0 + EPSILON)
}

pub fn hex_to_oklch(hex: &str) -> Option<Oklch> {
    Some(linear_to_oklch(hex_to_linear(hex)?))
}

/// The colour of gamma-encoded sRGB bytes.
pub fn srgb8_to_oklch(rgb: [u8; 3]) -> Oklch {
    let channel = |byte: u8| srgb_to_linear(f64::from(byte) / 255.0);
    linear_to_oklch(LinearRgb {
        r: channel(rgb[0]),
        g: channel(rgb[1]),
        b: channel(rgb[2]),
    })
}

fn linear_to_oklch(LinearRgb { r, g, b }: LinearRgb) -> Oklch {
    let long = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let medium = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let short = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    let l = 0.210_454_255_3 * long + 0.793_617_785 * medium - 0.004_072_046_8 * short;
    let a = 1.977_998_495_1 * long - 2.428_592_205 * medium + 0.450_593_709_9 * short;
    let b = 0.025_904_037_1 * long + 0.782_771_766_2 * medium - 0.808_675_766 * short;
    let chroma = a.hypot(b);
    // Below this, a and b are rounding noise and the hue angle means nothing: report 0 so a
    // neutral grey keeps a stable hue.
    let hue = if chroma < 1e-5 {
        0.0
    } else {
        b.atan2(a).to_degrees()
    };
    Oklch {
        l: clamp01(l),
        c: chroma,
        h: (hue + 360.0) % 360.0,
    }
}

/// The colour as gamma-encoded sRGB bytes, reducing chroma until it fits in sRGB. Lightness
/// and hue are preserved.
pub fn oklch_to_srgb8(color: Oklch) -> [u8; 3] {
    let lightness = clamp01(color.l);
    let radians = color.h.to_radians();
    let project =
        |chroma: f64| oklab_to_linear(lightness, radians.cos() * chroma, radians.sin() * chroma);
    let mut displayable = project(color.c);
    if !is_displayable(displayable) {
        let (mut low, mut high) = (0.0, color.c.max(0.0));
        // 20 halvings resolve chroma far finer than an 8-bit channel can show.
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            if is_displayable(project(middle)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        displayable = project(low);
    }
    // Halves round up.
    let byte =
        |channel: f64| (clamp01(linear_to_srgb(clamp01(channel))) * 255.0 + 0.5).floor() as u8;
    [
        byte(displayable.r),
        byte(displayable.g),
        byte(displayable.b),
    ]
}

pub(crate) fn relative_luminance(rgb: [u8; 3]) -> f64 {
    let linear = |byte: u8| clamp01(srgb_to_linear(f64::from(byte) / 255.0));
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

/// WCAG 2.x contrast ratio, 1–21, between two colours as they display.
pub fn contrast_ratio(color: Oklch, against: Oklch) -> f64 {
    let a = relative_luminance(oklch_to_srgb8(color));
    let b = relative_luminance(oklch_to_srgb8(against));
    let (lighter, darker) = if a > b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

/// A person's choices for one mode. Colours are `#RRGGBB`; `contrast` is a 0–100 dial where 50
/// gives the default ladder.
#[derive(Clone, Debug)]
pub struct Appearance {
    pub background: String,
    pub foreground: String,
    pub accent_color: String,
    pub cta_color: String,
    pub contrast: f64,
    pub status: Status,
    /// The skin's picture behind the window, once the shell has read it (`skin::picture`).
    pub picture: Option<Backdrop>,
    /// The terminal's sixteen named colours.
    pub terminal: TerminalColors,
}

/// Where the terminal's sixteen named colours come from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TerminalColors {
    /// xterm's, suited to the ground's lightness (`terminal::palette`), as before skins.
    #[default]
    Xterm,
    /// The skin's own, in the ANSI order, as sRGB bytes.
    Named([[u8; 3]; 16]),
    /// Derived from the theme's own colours (`derived_terminal`).
    Theme,
}

/// A picture behind the window as the theme needs it: the colour of the spot text is worst
/// over, and how much of the picture the person asks to show, 0 to 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    pub worst: [u8; 3],
    pub strength: f64,
    /// It shows through the window's panes as glass (`skin::is_scene`), and `worst` is its worst
    /// spot as that glass has it, blurred or sharp.
    pub glass: bool,
    /// How much of it the glass hides beyond what text needs, 0 to 100 (`skin::glass`).
    pub solid: f64,
}

/// The colours of a session's four states, each `#RRGGBB`, or empty to take the one the theme
/// gives (`derive`). Whichever it is, it is moved until it stands out from the ground.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub needs_you: String,
    pub finished: String,
    pub working: String,
    pub idle: String,
}

impl Appearance {
    /// The default look for `mode`, equal to an uncustomised appearance.
    pub fn shipped(mode: Mode) -> Self {
        let (background, foreground) = match mode {
            Mode::Light => ("#FAFAFB", "#111113"),
            Mode::Dark => ("#111111", "#EEEEF0"),
        };
        Self {
            background: background.to_owned(),
            foreground: foreground.to_owned(),
            accent_color: foreground.to_owned(),
            cta_color: foreground.to_owned(),
            contrast: CONTRAST_NEUTRAL,
            status: Status::default(),
            picture: None,
            terminal: TerminalColors::Xterm,
        }
    }
}

/// The default surface ladder: signed lightness offsets from the background per rung, negative
/// in light mode (deeper is darker) and positive in dark mode (raised is lighter).
struct Ladder {
    surface: f64,
    panel_header: f64,
    surface_raised: f64,
    muted: f64,
    field: f64,
    accent: f64,
    popover: f64,
    /// Where emphasis text sits relative to body text, toward the background.
    foreground_emphasis_offset: f64,
    /// Muted text as a fraction of the way from body text to the background.
    muted_foreground_fraction: f64,
    ink_lightness: f64,
    paper_lightness: f64,
    on_accent_lightness: f64,
}

const LIGHT_LADDER: Ladder = Ladder {
    surface: -0.025,
    panel_header: -0.0325,
    surface_raised: -0.04,
    muted: -0.05,
    field: -0.047,
    accent: -0.075,
    popover: -0.01,
    foreground_emphasis_offset: 0.04,
    muted_foreground_fraction: 0.3975,
    ink_lightness: 0.14,
    paper_lightness: 0.985,
    on_accent_lightness: 0.99,
};

const DARK_LADDER: Ladder = Ladder {
    surface: 0.018,
    panel_header: 0.0275,
    surface_raised: 0.037,
    muted: 0.057,
    field: 0.062,
    accent: 0.097,
    popover: 0.047,
    foreground_emphasis_offset: 0.0,
    muted_foreground_fraction: 0.3238,
    ink_lightness: 0.1,
    paper_lightness: 0.985,
    on_accent_lightness: 0.99,
};

const CONTRAST_NEUTRAL: f64 = 50.0;
const FOREGROUND_MINIMUM_RATIO: f64 = 7.0;
const MUTED_FOREGROUND_MINIMUM_RATIO: f64 = 4.5;
/// Text on a button or status mark has the same floor as a secondary label.
const LABEL_MINIMUM_RATIO: f64 = 4.5;
const MINIMUM_SURFACE_LIGHTNESS: f64 = 0.1;
const MAXIMUM_SURFACE_LIGHTNESS: f64 = 0.99;
/// Borders are body text at this alpha.
pub const BORDER_ALPHA: f64 = 0.10;

const BLACK: Oklch = Oklch {
    l: 0.0,
    c: 0.0,
    h: 0.0,
};
const WHITE: Oklch = Oklch {
    l: 1.0,
    c: 0.0,
    h: 0.0,
};

/// The dial as a multiplier for ladder distances; 50 gives 1. The floor stays above zero so
/// the surfaces never collapse into one plane.
fn contrast_scale(contrast: f64) -> f64 {
    let dial = if contrast.is_finite() {
        contrast.clamp(0.0, 100.0)
    } else {
        0.0
    };
    if dial <= CONTRAST_NEUTRAL {
        0.35 + dial / CONTRAST_NEUTRAL * 0.65
    } else {
        1.0 + (dial - CONTRAST_NEUTRAL) / CONTRAST_NEUTRAL * 0.9
    }
}

fn minimum_contrast(color: Oklch, surfaces: &[Oklch]) -> f64 {
    surfaces
        .iter()
        .map(|surface| contrast_ratio(color, *surface))
        .fold(f64::INFINITY, f64::min)
}

/// Keeps the rung distances, reversing elevation when the chosen ground has no safe room.
fn surface_direction(background: Oklch, offset: f64) -> f64 {
    let candidate = Oklch {
        l: background.l + offset,
        ..background
    };
    if candidate.l < MINIMUM_SURFACE_LIGHTNESS || candidate.l > MAXIMUM_SURFACE_LIGHTNESS {
        return -1.0;
    }
    let surfaces = [background, candidate];
    let available = minimum_contrast(BLACK, &surfaces).max(minimum_contrast(WHITE, &surfaces));
    if available >= MUTED_FOREGROUND_MINIMUM_RATIO {
        1.0
    } else {
        -1.0
    }
}

/// Moves `color` toward whichever extreme reads better until it clears `minimum` on every
/// surface. Returns whether it moved.
pub(crate) fn raise_contrast(color: Oklch, surfaces: &[Oklch], minimum: f64) -> (Oklch, bool) {
    if minimum_contrast(color, surfaces) >= minimum {
        return (color, false);
    }
    let direction = if minimum_contrast(WHITE, surfaces) >= minimum_contrast(BLACK, surfaces) {
        0.01
    } else {
        -0.01
    };
    let mut candidate = color;
    for _ in 0..100 {
        let lightness = (candidate.l + direction).clamp(0.0, 1.0);
        if lightness == candidate.l {
            break;
        }
        candidate.l = lightness;
        if minimum_contrast(candidate, surfaces) >= minimum {
            break;
        }
    }
    (candidate, true)
}

/// Every chrome colour for one mode.
#[derive(Clone, Debug)]
pub struct Theme {
    pub paper: Oklch,
    pub ink: Oklch,
    pub on_accent: Oklch,
    pub background: Oklch,
    pub foreground: Oklch,
    /// `card` and `panel`.
    pub surface: Oklch,
    pub panel_header: Oklch,
    /// `frame`, `secondary` and `input`.
    pub surface_raised: Oklch,
    pub muted: Oklch,
    pub field: Oklch,
    /// The `accent` surface.
    pub accent: Oklch,
    pub popover: Oklch,
    /// `secondary-foreground` and `accent-foreground`.
    pub foreground_emphasis: Oklch,
    pub muted_foreground: Oklch,
    /// `primary` and `ring`.
    pub primary: Oklch,
    pub primary_foreground: Oklch,
    pub cta: Oklch,
    pub cta_foreground: Oklch,
    /// The colour for warnings and irreversible actions; fixed per mode.
    pub destructive: Oklch,
    /// The colours of a session's states (`Statuses`).
    pub statuses: Statuses,
    /// How the ground lies over the skin's picture, when there is one.
    pub veil: Option<Veil>,
    /// How the title bar's and the sidebar's colours lie over the skin's materials, when it lays
    /// them (`Theme::over_materials`).
    pub laid: Laid,
    /// The terminal's sixteen named colours as sRGB bytes; `None` for xterm's.
    pub terminal: Option<[[u8; 3]; 16]>,
    /// True when a contrast floor moved a value away from the request.
    pub clamped: bool,
    /// The mode it was derived for, which decides whether views draw in the dark theme.
    pub mode: Mode,
}

/// A theme colour by role. At the boundary (a shell request, layout JSON) a token is named as a
/// CSS custom property without the leading dashes (`Token::name`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Paper,
    Ink,
    OnAccent,
    Background,
    Foreground,
    CardForeground,
    PopoverForeground,
    FieldForeground,
    Card,
    Panel,
    PanelHeader,
    Frame,
    Secondary,
    Input,
    Muted,
    Field,
    Accent,
    Popover,
    SecondaryForeground,
    AccentForeground,
    MutedForeground,
    Primary,
    Ring,
    StatusInfo,
    PrimaryForeground,
    Cta,
    CtaForeground,
    Destructive,
    /// A finished turn.
    StatusSuccess,
    /// A turn that needs the person.
    StatusWarning,
    /// Text on a `StatusWarning` ground.
    StatusWarningForeground,
    /// A session with nothing to do.
    StatusIdle,
    /// A line a change adds, as `Destructive` marks one it takes away.
    Added,
    /// The window's ground under everything: the page colour, or a veil of it over the skin's
    /// picture, thick enough for text to read over any of it.
    Ground,
    /// The veil where a view has drawn no text, so the skin's picture shows there as much as the
    /// person asks: the page colour at that opacity (`kit::backdrop::open`).
    Scene,
    /// The ground an open file or a session lays over the window's in the page colour: the page
    /// colour, or nothing over a picture, whose veil the window's ground already is.
    Sheet,
    /// The same in the panel colour.
    PanelSheet,
    /// The title bar's ground: the frame colour, or a light veil of it over a picture, or as much
    /// of it over the skin's material as its words need.
    TitleBar,
    /// The sidebar's own ground: nothing, so the window's shows, or as much of the panel colour
    /// over the skin's material as its words need.
    Sidebar,
    Border,
}

impl Token {
    pub const ALL: [Token; 40] = [
        Token::Paper,
        Token::Ink,
        Token::OnAccent,
        Token::Background,
        Token::Foreground,
        Token::CardForeground,
        Token::PopoverForeground,
        Token::FieldForeground,
        Token::Card,
        Token::Panel,
        Token::PanelHeader,
        Token::Frame,
        Token::Secondary,
        Token::Input,
        Token::Muted,
        Token::Field,
        Token::Accent,
        Token::Popover,
        Token::SecondaryForeground,
        Token::AccentForeground,
        Token::MutedForeground,
        Token::Primary,
        Token::Ring,
        Token::StatusInfo,
        Token::PrimaryForeground,
        Token::Cta,
        Token::CtaForeground,
        Token::Destructive,
        Token::StatusSuccess,
        Token::StatusWarning,
        Token::StatusWarningForeground,
        Token::StatusIdle,
        Token::Added,
        Token::Ground,
        Token::Scene,
        Token::Sheet,
        Token::PanelSheet,
        Token::TitleBar,
        Token::Sidebar,
        Token::Border,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Token::Paper => "paper",
            Token::Ink => "ink",
            Token::OnAccent => "on-accent",
            Token::Background => "background",
            Token::Foreground => "foreground",
            Token::CardForeground => "card-foreground",
            Token::PopoverForeground => "popover-foreground",
            Token::FieldForeground => "field-foreground",
            Token::Card => "card",
            Token::Panel => "panel",
            Token::PanelHeader => "panel-header",
            Token::Frame => "frame",
            Token::Secondary => "secondary",
            Token::Input => "input",
            Token::Muted => "muted",
            Token::Field => "field",
            Token::Accent => "accent",
            Token::Popover => "popover",
            Token::SecondaryForeground => "secondary-foreground",
            Token::AccentForeground => "accent-foreground",
            Token::MutedForeground => "muted-foreground",
            Token::Primary => "primary",
            Token::Ring => "ring",
            Token::StatusInfo => "status-info",
            Token::PrimaryForeground => "primary-foreground",
            Token::Cta => "cta",
            Token::CtaForeground => "cta-foreground",
            Token::Destructive => "destructive",
            Token::StatusSuccess => "status-success",
            Token::StatusWarning => "status-warning",
            Token::StatusWarningForeground => "status-warning-foreground",
            Token::StatusIdle => "status-idle",
            Token::Added => "added",
            Token::Ground => "ground",
            Token::Scene => "scene",
            Token::Sheet => "sheet",
            Token::PanelSheet => "panel-sheet",
            Token::TitleBar => "title-bar",
            Token::Sidebar => "sidebar",
            Token::Border => "border",
        }
    }

    pub fn named(name: &str) -> Option<Token> {
        Self::ALL.into_iter().find(|token| token.name() == name)
    }

    /// What the colour is to a page that stands on the skin's glass, a widget's here and on a
    /// paired phone: the page's ground is the glass itself, and what stands out from it is a
    /// little of the text's colour, so any page that takes the skin's colours is of glass without
    /// knowing of it.
    pub fn on_glass(self) -> OnGlass {
        match self {
            Token::Background | Token::Panel => OnGlass::Clear,
            Token::Card | Token::PanelHeader => OnGlass::OfText(0.05),
            Token::Muted | Token::Frame | Token::Secondary | Token::Input | Token::Field => {
                OnGlass::OfText(0.08)
            }
            Token::Accent => OnGlass::OfText(0.12),
            Token::Paper
            | Token::Ink
            | Token::OnAccent
            | Token::Foreground
            | Token::CardForeground
            | Token::PopoverForeground
            | Token::FieldForeground
            | Token::Popover
            | Token::SecondaryForeground
            | Token::AccentForeground
            | Token::MutedForeground
            | Token::Primary
            | Token::Ring
            | Token::StatusInfo
            | Token::PrimaryForeground
            | Token::Cta
            | Token::CtaForeground
            | Token::Destructive
            | Token::StatusSuccess
            | Token::StatusWarning
            | Token::StatusWarningForeground
            | Token::StatusIdle
            | Token::Added
            | Token::Ground
            | Token::Scene
            | Token::Sheet
            | Token::PanelSheet
            | Token::TitleBar
            | Token::Sidebar
            | Token::Border => OnGlass::Itself,
        }
    }
}

/// `Token::on_glass`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OnGlass {
    /// Nothing: the glass shows.
    Clear,
    /// This much of the text's colour.
    OfText(f32),
    Itself,
}

/// A colour a view names: a theme token, or a fixed `#rrggbb`. At the boundary it is the token
/// name or the hex (`Paint::name`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Theme(Token),
    Fixed(&'static str),
}

impl From<Token> for Paint {
    fn from(token: Token) -> Self {
        Paint::Theme(token)
    }
}

impl Paint {
    pub fn name(self) -> &'static str {
        match self {
            Paint::Theme(token) => token.name(),
            Paint::Fixed(hex) => hex,
        }
    }
}

/// The token for a switch thumb: the page colour on a light theme. On a dark theme, the text
/// colour when off and the accent's text colour when on.
pub fn switch_thumb(dark: bool, on: bool) -> Token {
    match (dark, on) {
        (false, _) => Token::Background,
        (true, true) => Token::PrimaryForeground,
        (true, false) => Token::Foreground,
    }
}

/// Derives the theme. `None` when a colour is not `#RRGGBB`.
pub fn derive(appearance: &Appearance, mode: Mode) -> Option<Theme> {
    let ladder = match mode {
        Mode::Light => &LIGHT_LADDER,
        Mode::Dark => &DARK_LADDER,
    };
    let scale = contrast_scale(appearance.contrast);

    let requested_background = hex_to_oklch(&appearance.background)?;
    // Keep visible range at both display extremes.
    let background = Oklch {
        l: requested_background
            .l
            .clamp(MINIMUM_SURFACE_LIGHTNESS, MAXIMUM_SURFACE_LIGHTNESS),
        ..requested_background
    };
    let requested_foreground = hex_to_oklch(&appearance.foreground)?;
    let direction = surface_direction(background, ladder.accent * scale);
    let available_range = if ladder.accent * direction > 0.0 {
        MAXIMUM_SURFACE_LIGHTNESS - background.l
    } else {
        background.l - MINIMUM_SURFACE_LIGHTNESS
    };
    let surface_scale = scale.min(available_range / ladder.accent.abs());

    // Surfaces share the ground's hue and chroma; only lightness separates them.
    let surface_at = |offset: f64| Oklch {
        l: background.l + offset * surface_scale * direction,
        ..background
    };
    let surface = surface_at(ladder.surface);
    let panel_header = surface_at(ladder.panel_header);
    let surface_raised = surface_at(ladder.surface_raised);
    let muted = surface_at(ladder.muted);
    let field = surface_at(ladder.field);
    let accent = surface_at(ladder.accent);
    let popover = surface_at(ladder.popover);
    let paper = Oklch {
        l: ladder.paper_lightness,
        c: 0.002,
        h: background.h,
    };
    let ink = Oklch {
        l: ladder.ink_lightness,
        c: 0.003,
        h: background.h,
    };
    let text_extreme = if mode == Mode::Dark { paper } else { ink };
    let veil = appearance
        .picture
        .map(|picture| Veil::over(picture, background, text_extreme));
    // Text over the picture is held to the same floors as on any surface.
    let over_picture = veil.map_or(background, |veil| veil.ground);
    let surfaces = [
        background,
        surface,
        panel_header,
        surface_raised,
        muted,
        field,
        accent,
        popover,
        over_picture,
    ];

    let (foreground, foreground_moved) =
        raise_contrast(requested_foreground, &surfaces, FOREGROUND_MINIMUM_RATIO);
    // Zero stays zero, where `signum` would give one.
    let gap = background.l - foreground.l;
    let toward_background = if gap == 0.0 { 0.0 } else { gap.signum() };
    let (foreground_emphasis, _) = raise_contrast(
        Oklch {
            l: (foreground.l + ladder.foreground_emphasis_offset * toward_background)
                .clamp(0.0, 1.0),
            ..foreground
        },
        &surfaces,
        MUTED_FOREGROUND_MINIMUM_RATIO,
    );

    // Muted text sits a fraction of the way from body text toward the ground; a higher
    // contrast dial pulls it back toward body text.
    let muted_fraction = (ladder.muted_foreground_fraction / scale).clamp(0.05, 0.9);
    let requested_muted = Oklch {
        l: foreground.l + muted_fraction * (background.l - foreground.l),
        ..foreground
    };
    let (muted_foreground, muted_moved) =
        raise_contrast(requested_muted, &surfaces, MUTED_FOREGROUND_MINIMUM_RATIO);

    let on_accent = Oklch {
        l: ladder.on_accent_lightness,
        c: 0.002,
        h: background.h,
    };
    let primary = hex_to_oklch(&appearance.accent_color)?;
    let primary_foreground = label_on(primary, paper, ink);
    let cta = hex_to_oklch(&appearance.cta_color)?;
    let cta_foreground = label_on(cta, paper, ink);
    let statuses = Statuses::derive(
        &appearance.status,
        &Given {
            accent: primary,
            foreground,
            muted_foreground,
            paper,
            ink,
            grounds: [background, surface, panel_header, over_picture],
            mode,
        },
    );

    Some(Theme {
        paper,
        ink,
        on_accent,
        background,
        foreground,
        surface,
        panel_header,
        surface_raised,
        muted,
        field,
        accent,
        popover,
        foreground_emphasis,
        muted_foreground,
        primary,
        primary_foreground,
        cta,
        cta_foreground,
        destructive: destructive(mode),
        statuses,
        veil,
        laid: Laid::default(),
        terminal: match appearance.terminal {
            TerminalColors::Xterm => None,
            TerminalColors::Named(colours) => Some(colours),
            TerminalColors::Theme => Some(derived_terminal(
                background,
                foreground,
                muted_foreground,
                primary,
                mode,
            )),
        },
        clamped: background.l != requested_background.l
            || direction != 1.0
            || surface_scale != scale
            || foreground_moved
            || muted_moved,
        mode,
    })
}

/// Amber for a turn that needs the person when the accent cannot say it (`signal`).
const STATUS_WARNING: Oklch = Oklch {
    l: 0.769,
    c: 0.188,
    h: 70.08,
};
/// Green for a line a change adds, in every theme: the colour every diff gives it.
const ADDED: Oklch = Oklch {
    l: 0.696,
    c: 0.17,
    h: 162.48,
};
/// A state's colour stands out from every ground its mark is drawn on by at least this ratio.
const STATUS_MINIMUM_RATIO: f64 = 3.0;
/// Below this chroma an accent has no hue of its own.
const NEUTRAL_ACCENT_CHROMA: f64 = 0.04;
/// An accent this many degrees or fewer from the destructive red would read as a loss.
const LOSS_HUE_DEGREES: f64 = 20.0;
/// Finished sits this share of the way from needs-you toward muted text…
const FINISHED_TOWARD_MUTED: f64 = 0.4;
/// …at this share of its chroma: the same colour, calmer.
const FINISHED_CHROMA: f64 = 0.42;

/// How finely the most of a picture that text allows is looked for.
const VEIL_STEPS: u32 = 200;
/// Even a picture with a dark average can have fine, bright lines between letters. Limit its
/// contribution behind type, leaving the open scene below at the strength the person chose.
const MAX_BEHIND_TEXT: f64 = 0.20;
/// Glass shows as much of the picture as the text on it allows, and the slider is a share of that.
/// Where text allows less than this, the slider is a share of this, so that a skin of its usual
/// strength still shows all that is allowed. No spot is lighter or darker than the one text was
/// checked over: the scene holds it to that (`Theme::glass_holds`).
const ASKED_OF_GLASS: f64 = 0.46;
/// The title bar's own ground over the veil, so the tabs read a shade apart from what they show.
const TITLE_BAR_VEIL: f64 = 0.35;

/// The ground over a skin's picture: how opaque it is where text may be, the colour it makes
/// there where the picture is worst for text, and how opaque it is where a view has drawn no
/// text, which lets the picture show as much as the person asks (`Token::Scene`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Veil {
    pub alpha: f64,
    pub ground: Oklch,
    /// The light of the picture where it is worst for text, as contrast is measured.
    pub worst_light: f64,
    pub scene: f64,
    /// The veil is the tint of the window's glass, which the scene lays itself: the shell lays
    /// no ground of its own over it.
    pub glass: bool,
}

impl Veil {
    /// Follow the slider on both surfaces. Under text, keep the picture quiet and add
    /// more ground if even the lightest or darkest text would fall short of its floor.
    fn over(picture: Backdrop, background: Oklch, text_extreme: Oklch) -> Self {
        let shown = if picture.strength.is_finite() {
            (picture.strength / 100.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let allowed = most_behind(picture.worst, background, text_extreme);
        let under_text = if picture.glass {
            let clear = 1.0 - (picture.solid / 100.0).clamp(0.0, 1.0);
            (shown * allowed.max(ASKED_OF_GLASS)).min(allowed) * clear
        } else {
            (shown * MAX_BEHIND_TEXT).min(allowed)
        };
        let alpha = 1.0 - under_text;
        let worst_light = relative_luminance(picture.worst);
        // Glass stands over the picture itself, all of it in sight at what a skin asks when it
        // does not say. Less than that fades it, and none leaves the ground alone.
        let open = if picture.glass {
            (shown * 100.0 / crate::skin::STRENGTH).min(1.0)
        } else {
            shown
        };
        Self {
            alpha,
            ground: veiled(background, picture.worst, alpha),
            worst_light,
            scene: 1.0 - open,
            glass: picture.glass,
        }
    }
}

/// The most of a picture that may show under text where it is `worst` for it, 0 to 1, for the
/// lightest or darkest text there can be to stand out from it.
fn most_behind(worst: [u8; 3], background: Oklch, text_extreme: Oklch) -> f64 {
    (0..=VEIL_STEPS)
        .map(|step| f64::from(step) / f64::from(VEIL_STEPS))
        .find(|&alpha| {
            let ground = veiled(background, worst, alpha);
            contrast_ratio(text_extreme, ground) >= FOREGROUND_MINIMUM_RATIO
        })
        .map_or(0.0, |alpha| 1.0 - alpha)
}

/// The six ANSI hues in OKLCH degrees: red, green, yellow, blue, magenta, cyan.
const ANSI_HUES: [f64; 6] = [29.0, 142.0, 100.0, 264.0, 328.0, 195.0];
/// A named colour stands out from the terminal's ground by this ratio at least, as a state's does.
const ANSI_MINIMUM_RATIO: f64 = 3.0;

/// The terminal's sixteen named colours from a theme's own: its ground a shade off for black,
/// its muted text for bright black, its text for white, and the six hues in the accent's
/// vividness, each moved until it stands out from the ground. Red stays red and green green, so
/// a program's errors and passes still read so.
fn derived_terminal(
    background: Oklch,
    foreground: Oklch,
    muted: Oklch,
    accent: Oklch,
    mode: Mode,
) -> [[u8; 3]; 16] {
    let chroma = if accent.c < NEUTRAL_ACCENT_CHROMA {
        0.13
    } else {
        accent.c.clamp(0.09, 0.17)
    };
    let (plain, bright, shade) = match mode {
        Mode::Dark => (0.70, 0.80, 0.08),
        Mode::Light => (0.52, 0.45, -0.08),
    };
    let hue = |h: f64, l: f64| {
        let wanted = Oklch { l, c: chroma, h };
        oklch_to_srgb8(raise_contrast(wanted, &[background], ANSI_MINIMUM_RATIO).0)
    };
    let black = Oklch {
        l: (background.l + shade).clamp(0.0, 1.0),
        ..background
    };
    let white = Oklch {
        l: foreground.l + (background.l - foreground.l) * 0.2,
        ..foreground
    };
    let mut colours = [[0u8; 3]; 16];
    colours[0] = oklch_to_srgb8(black);
    colours[7] = oklch_to_srgb8(white);
    colours[8] = oklch_to_srgb8(raise_contrast(muted, &[background], ANSI_MINIMUM_RATIO).0);
    colours[15] = oklch_to_srgb8(foreground);
    for (index, h) in ANSI_HUES.into_iter().enumerate() {
        colours[1 + index] = hue(h, plain);
        colours[9 + index] = hue(h, bright);
    }
    colours
}

/// `background` at `alpha` over `under`, as the screen mixes them.
fn veiled(background: Oklch, under: [u8; 3], alpha: f64) -> Oklch {
    let over = oklch_to_srgb8(background);
    let channel = |index: usize| {
        let mixed = alpha * f64::from(over[index]) + (1.0 - alpha) * f64::from(under[index]);
        mixed.round().clamp(0.0, 255.0) as u8
    };
    srgb8_to_oklch([channel(0), channel(1), channel(2)])
}

/// The colours of a session's states. Each is the skin's own when it names one; otherwise
/// needs-you is the accent (or amber, `signal`), finished a calmer shade of it, working the
/// text and idle the muted text. Every one is then moved until it stands out from the grounds
/// its mark is drawn on, as text is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Statuses {
    pub needs_you: Oklch,
    /// Words on a `needs_you` ground.
    pub needs_you_foreground: Oklch,
    pub finished: Oklch,
    pub working: Oklch,
    pub idle: Oklch,
}

/// What the theme has already derived that the statuses follow.
struct Given {
    accent: Oklch,
    foreground: Oklch,
    muted_foreground: Oklch,
    paper: Oklch,
    ink: Oklch,
    /// The page, the sidebar, the title bar and the picture under its veil, where a session's
    /// mark is drawn.
    grounds: [Oklch; 4],
    mode: Mode,
}

impl Statuses {
    fn derive(chosen: &Status, given: &Given) -> Self {
        let standing_out = |hex: &str, otherwise: Oklch| {
            let requested = hex_to_oklch(hex).unwrap_or(otherwise);
            raise_contrast(requested, &given.grounds, STATUS_MINIMUM_RATIO).0
        };
        let needs_you = standing_out(&chosen.needs_you, signal(given.accent, given.mode));
        let calmer = Oklch {
            l: needs_you.l + (given.muted_foreground.l - needs_you.l) * FINISHED_TOWARD_MUTED,
            c: needs_you.c * FINISHED_CHROMA,
            h: needs_you.h,
        };
        Self {
            needs_you,
            needs_you_foreground: label_on(needs_you, given.paper, given.ink),
            finished: standing_out(&chosen.finished, calmer),
            working: standing_out(&chosen.working, given.foreground),
            idle: standing_out(&chosen.idle, given.muted_foreground),
        }
    }
}

/// The colour a session that needs the person takes when the skin names none: the accent, so it
/// is of the skin, unless the accent has no hue of its own (Northroom's monochrome) or would read
/// as a loss, which red means. Then amber.
fn signal(accent: Oklch, mode: Mode) -> Oklch {
    let plain = accent.c < NEUTRAL_ACCENT_CHROMA;
    let gap = (accent.h - destructive(mode).h).rem_euclid(360.0);
    let lossy = gap.min(360.0 - gap) <= LOSS_HUE_DEGREES;
    if plain || lossy {
        STATUS_WARNING
    } else {
        accent
    }
}

/// Keep the theme's paper or ink wherever possible. Midtones sometimes need pure
/// white or black to clear the floor without changing the chosen fill.
fn label_on(fill: Oklch, paper: Oklch, ink: Oklch) -> Oklch {
    [paper, ink, WHITE]
        .into_iter()
        .find(|label| contrast_ratio(*label, fill) >= LABEL_MINIMUM_RATIO)
        .unwrap_or(BLACK)
}

/// Red for a destructive action, in every theme.
fn destructive(mode: Mode) -> Oklch {
    match mode {
        Mode::Light => Oklch {
            l: 0.577,
            c: 0.245,
            h: 27.325,
        },
        Mode::Dark => Oklch {
            l: 0.704,
            c: 0.191,
            h: 22.216,
        },
    }
}

/// How opaque the title bar's and the sidebar's colours lie over the skin's materials; `None` for
/// a surface without one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Laid {
    pub title_bar: Option<f64>,
    pub sidebar: Option<f64>,
}

/// The spot of each material a skin lays, as sRGB, where the surface's words read worst
/// (`skin::picture::Reading::worst`); `None` for a surface without one, or one not read yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Materials {
    pub title_bar: Option<[u8; 3]>,
    pub sidebar: Option<[u8; 3]>,
}

impl Theme {
    /// The theme with the skin's `materials` under the title bar and the sidebar: each surface's
    /// colour over its material as thinly as its text, muted text and state marks still read at
    /// their floors over the material's worst spot. The text keeps its colours; the veil does the
    /// work.
    pub fn over_materials(mut self, materials: &Materials) -> Self {
        self.laid = Laid {
            title_bar: materials
                .title_bar
                .map(|worst| self.veil_reading_over(self.surface_raised, worst)),
            sidebar: materials
                .sidebar
                .map(|worst| self.veil_reading_over(self.surface, worst)),
        };
        self
    }

    /// The least opacity of `color` over `under` at which this theme's text, muted text and
    /// state colours reach their floors.
    fn veil_reading_over(&self, color: Oklch, under: [u8; 3]) -> f64 {
        let reads = |ground: Oklch| {
            contrast_ratio(self.foreground, ground) >= FOREGROUND_MINIMUM_RATIO
                && contrast_ratio(self.muted_foreground, ground) >= MUTED_FOREGROUND_MINIMUM_RATIO
                && [
                    self.statuses.needs_you,
                    self.statuses.finished,
                    self.statuses.working,
                    self.statuses.idle,
                ]
                .into_iter()
                .all(|state| contrast_ratio(state, ground) >= STATUS_MINIMUM_RATIO)
        };
        (0..=VEIL_STEPS)
            .map(|step| f64::from(step) / f64::from(VEIL_STEPS))
            .find(|alpha| reads(veiled(color, under, *alpha)))
            .unwrap_or(1.0)
    }

    /// The least and the most light the picture may have behind the window's glass, as contrast is
    /// measured: its worst spot, which this theme's text was checked over. Then the light the
    /// glass has there under its tint. What a scene adds to the picture, a lamp's glow or mist, is
    /// held to them, and a colour the tint changes more (`scene.wgsl`, `as_glass`).
    pub fn glass_holds(&self) -> [f32; 3] {
        // A most of 0 would hold nothing.
        const DIMMEST: f64 = 0.002;
        let Some(veil) = self.veil else {
            return [0.0; 3];
        };
        let ground = relative_luminance(oklch_to_srgb8(veil.ground)) as f32;
        match self.mode {
            Mode::Dark => [0.0, veil.worst_light.max(DIMMEST) as f32, ground],
            Mode::Light => [veil.worst_light as f32, 1.0, ground],
        }
    }

    /// `color`, opaque, or at the opacity `alpha` gives over the skin's picture.
    fn over_picture(&self, color: Oklch, alpha: impl Fn(&Veil) -> f64) -> (Oklch, f64) {
        (color, self.veil.as_ref().map_or(1.0, alpha))
    }

    /// A token's colour and its opacity.
    pub fn token(&self, token: Token) -> (Oklch, f64) {
        let opaque = |color: Oklch| (color, 1.0);
        match token {
            Token::Paper => opaque(self.paper),
            Token::Ink => opaque(self.ink),
            Token::OnAccent => opaque(self.on_accent),
            Token::Background => opaque(self.background),
            Token::Foreground
            | Token::CardForeground
            | Token::PopoverForeground
            | Token::FieldForeground => opaque(self.foreground),
            Token::Card | Token::Panel => opaque(self.surface),
            Token::PanelHeader => opaque(self.panel_header),
            Token::Frame | Token::Secondary | Token::Input => opaque(self.surface_raised),
            Token::Muted => opaque(self.muted),
            Token::Field => opaque(self.field),
            Token::Accent => opaque(self.accent),
            Token::Popover => opaque(self.popover),
            Token::SecondaryForeground | Token::AccentForeground => {
                opaque(self.foreground_emphasis)
            }
            Token::MutedForeground => opaque(self.muted_foreground),
            Token::Primary | Token::Ring => opaque(self.primary),
            Token::StatusInfo => opaque(self.statuses.working),
            Token::PrimaryForeground => opaque(self.primary_foreground),
            Token::Cta => opaque(self.cta),
            Token::CtaForeground => opaque(self.cta_foreground),
            Token::Destructive => opaque(self.destructive),
            Token::StatusSuccess => opaque(self.statuses.finished),
            Token::StatusWarning => opaque(self.statuses.needs_you),
            Token::StatusWarningForeground => opaque(self.statuses.needs_you_foreground),
            Token::StatusIdle => opaque(self.statuses.idle),
            Token::Added => opaque(ADDED),
            Token::Ground => self.over_picture(self.background, |veil| veil.alpha),
            Token::Scene => self.over_picture(self.background, |veil| veil.scene),
            Token::Sheet => self.over_picture(self.background, |_| 0.0),
            Token::PanelSheet => self.over_picture(self.surface, |_| 0.0),
            Token::TitleBar => match self.laid.title_bar {
                Some(alpha) => (self.surface_raised, alpha),
                None => self.over_picture(self.surface_raised, |veil| {
                    if veil.glass {
                        0.0
                    } else {
                        TITLE_BAR_VEIL
                    }
                }),
            },
            Token::Sidebar => (self.surface, self.laid.sidebar.unwrap_or(0.0)),
            Token::Border => (self.foreground, BORDER_ALPHA),
        }
    }
}

#[cfg(test)]
mod token_tests {
    use super::{derive, Appearance, Mode, Token};

    #[test]
    fn a_session_at_work_keeps_the_text_colour_whatever_the_accent() {
        for mode in [Mode::Light, Mode::Dark] {
            let shipped = derive(&Appearance::shipped(mode), mode).expect("the shipped look");
            // The brand is monochrome: the accent and a session at work are both the text.
            assert_eq!(
                shipped.token(Token::StatusInfo),
                shipped.token(Token::Foreground)
            );
            assert_eq!(
                shipped.token(Token::Primary).0,
                shipped.token(Token::Foreground).0
            );
            let green = derive(
                &Appearance {
                    accent_color: "#30A054".to_owned(),
                    ..Appearance::shipped(mode)
                },
                mode,
            )
            .expect("a green accent");
            assert_ne!(green.token(Token::Primary), green.token(Token::Foreground));
            assert_eq!(
                green.token(Token::StatusInfo),
                green.token(Token::Foreground)
            );
        }
    }

    use super::{contrast_ratio, hex_to_oklch, Oklch, Status, STATUS_MINIMUM_RATIO};

    fn hue_gap(a: f64, b: f64) -> f64 {
        let gap = (a - b).rem_euclid(360.0);
        gap.min(360.0 - gap)
    }

    fn with_accent(accent: &str, mode: Mode) -> super::Theme {
        derive(
            &Appearance {
                accent_color: accent.to_owned(),
                ..Appearance::shipped(mode)
            },
            mode,
        )
        .expect("a valid accent")
    }

    #[test]
    fn even_a_midtone_fill_keeps_a_legible_label() {
        for mode in [Mode::Light, Mode::Dark] {
            let theme = with_accent("#777777", mode);
            for level in 0..=255 {
                let fill = super::srgb8_to_oklch([level; 3]);
                let label = super::label_on(fill, theme.paper, theme.ink);
                assert!(contrast_ratio(label, fill) >= 4.5, "{mode:?} {level}");
            }
        }
    }

    #[test]
    fn the_monochrome_look_keeps_amber_for_a_session_that_needs_the_person() {
        let dark = derive(&Appearance::shipped(Mode::Dark), Mode::Dark).expect("shipped");
        // Unchanged on the dark ground, where amber already stands out.
        assert_eq!(dark.token(Token::StatusWarning).0, super::STATUS_WARNING);
        for mode in [Mode::Light, Mode::Dark] {
            let shipped = derive(&Appearance::shipped(mode), mode).expect("shipped");
            let needs_you = shipped.token(Token::StatusWarning).0;
            assert!(
                hue_gap(needs_you.h, super::STATUS_WARNING.h) < 1.0,
                "{mode:?}"
            );
            // Finished is a calmer amber, no longer green.
            let finished = shipped.token(Token::StatusSuccess).0;
            assert!(hue_gap(finished.h, needs_you.h) < 1.0, "{mode:?}");
            assert!(finished.c < needs_you.c * 0.5, "{mode:?}");
            assert_eq!(
                shipped.token(Token::StatusIdle),
                shipped.token(Token::MutedForeground)
            );
        }
    }

    #[test]
    fn a_coloured_accent_is_the_colour_of_a_session_that_needs_the_person() {
        for mode in [Mode::Light, Mode::Dark] {
            for accent in [
                "#4382F2", "#0090D4", "#009B9B", "#30A054", "#CC6900", "#D64B97",
            ] {
                let theme = with_accent(accent, mode);
                let wanted = hex_to_oklch(accent).expect("hex");
                let needs_you = theme.token(Token::StatusWarning).0;
                assert!(hue_gap(needs_you.h, wanted.h) < 1.0, "{accent} {mode:?}");
                let finished = theme.token(Token::StatusSuccess).0;
                assert!(hue_gap(finished.h, wanted.h) < 1.0, "{accent} {mode:?}");
            }
        }
    }

    #[test]
    fn an_accent_that_reads_as_a_loss_leaves_needs_you_amber() {
        for mode in [Mode::Light, Mode::Dark] {
            let red = with_accent("#E34A49", mode);
            let needs_you = red.token(Token::StatusWarning).0;
            assert!(
                hue_gap(needs_you.h, super::STATUS_WARNING.h) < 1.0,
                "{mode:?}"
            );
        }
    }

    /// The theme a preset gives in `mode`, with its idle colour asked for as the ground itself.
    fn preset_theme(colors: (&str, &str, &str, f64), mode: Mode) -> super::Theme {
        let (background, foreground, accent, contrast) = colors;
        derive(
            &Appearance {
                background: background.to_owned(),
                foreground: foreground.to_owned(),
                accent_color: accent.to_owned(),
                cta_color: foreground.to_owned(),
                contrast,
                // A colour chosen too close to the ground is moved as well.
                status: Status {
                    idle: background.to_owned(),
                    ..Status::default()
                },
                picture: None,
                terminal: super::TerminalColors::Theme,
            },
            mode,
        )
        .expect("a preset")
    }

    fn assert_states_stand_out(theme: &super::Theme, label: &str) {
        let grounds = [theme.background, theme.surface, theme.panel_header];
        let states = [
            Token::StatusWarning,
            Token::StatusSuccess,
            Token::StatusInfo,
            Token::StatusIdle,
        ];
        for (token, ground) in states
            .into_iter()
            .flat_map(|token| grounds.map(|ground| (token, ground)))
        {
            let color: Oklch = theme.token(token).0;
            assert!(
                contrast_ratio(color, ground) >= STATUS_MINIMUM_RATIO - 0.01,
                "{label} {token:?}"
            );
        }
    }

    #[test]
    fn every_state_stands_out_from_the_grounds_its_mark_is_drawn_on() {
        for preset in crate::settings::appearance::PRESETS {
            let (id, light, dark) = (preset.id, preset.light, preset.dark);
            assert_states_stand_out(&preset_theme(light, Mode::Light), id);
            assert_states_stand_out(&preset_theme(dark, Mode::Dark), id);
        }
    }

    #[test]
    fn a_state_colour_the_skin_names_is_kept() {
        let theme = derive(
            &Appearance {
                status: Status {
                    needs_you: "#FF8FB1".to_owned(),
                    ..Status::default()
                },
                ..Appearance::shipped(Mode::Dark)
            },
            Mode::Dark,
        )
        .expect("a named colour");
        assert_eq!(
            theme.token(Token::StatusWarning).0,
            hex_to_oklch("#FF8FB1").expect("hex")
        );
    }

    fn over(worst: [u8; 3], strength: f64, mode: Mode) -> super::Theme {
        behind(worst, strength, false, mode)
    }

    fn behind(worst: [u8; 3], strength: f64, glass: bool, mode: Mode) -> super::Theme {
        standing_on(
            super::Backdrop {
                worst,
                strength,
                glass,
                solid: 0.0,
            },
            mode,
        )
    }

    fn standing_on(picture: super::Backdrop, mode: Mode) -> super::Theme {
        let picture = Some(picture);
        let appearance = Appearance {
            picture,
            ..Appearance::shipped(mode)
        };
        derive(&appearance, mode).expect("a picture")
    }

    /// How much of the picture shows where text stands on it.
    fn under_text(theme: &super::Theme) -> f64 {
        1.0 - theme.veil.expect("a picture").alpha
    }

    #[test]
    fn without_a_picture_every_ground_is_the_colour_it_was() {
        for mode in [Mode::Light, Mode::Dark] {
            let shipped = derive(&Appearance::shipped(mode), mode).expect("shipped");
            assert_eq!(shipped.veil, None);
            assert_eq!(
                shipped.token(Token::Ground),
                shipped.token(Token::Background)
            );
            assert_eq!(
                shipped.token(Token::Sheet),
                shipped.token(Token::Background)
            );
            assert_eq!(
                shipped.token(Token::PanelSheet),
                shipped.token(Token::Panel)
            );
            assert_eq!(shipped.token(Token::TitleBar), shipped.token(Token::Frame));
        }
    }

    #[test]
    fn glass_lets_more_of_the_picture_through_and_its_text_still_reads() {
        let clear = behind([40, 30, 60], 100.0, true, Mode::Dark);
        assert!(under_text(&clear) > super::ASKED_OF_GLASS);
        // The scene holds what it adds to the picture to the spot the text was checked over.
        let worst = super::relative_luminance([40, 30, 60]) as f32;
        assert_eq!(clear.glass_holds()[..2], [0.0, worst]);
        let paper = behind([40, 30, 60], 100.0, true, Mode::Light);
        assert_eq!(paper.glass_holds()[..2], [worst, 1.0]);
        // The scene lays the glass's tint; nothing of the shell's lies over it.
        for token in [
            Token::TitleBar,
            Token::Sidebar,
            Token::Sheet,
            Token::PanelSheet,
        ] {
            assert_eq!(clear.token(token).1, 0.0, "{token:?}");
        }
        // The open picture is all in sight at the strength a skin has unless it says, and fades
        // to nothing from there.
        let open = |strength| {
            behind([40; 3], strength, true, Mode::Dark)
                .token(Token::Scene)
                .1
        };
        assert_eq!((open(crate::skin::STRENGTH), open(100.0)), (0.0, 0.0));
        assert!((open(crate::skin::STRENGTH / 2.0) - 0.5).abs() < 1e-9);
        assert_eq!(open(0.0), 1.0);
        for (worst, mode) in [([255; 3], Mode::Dark), ([0; 3], Mode::Light)] {
            let held = behind(worst, 100.0, true, mode);
            let ground = held.veil.expect("glass").ground;
            assert!(contrast_ratio(held.foreground, ground) >= 7.0 - 0.01);
            assert!(contrast_ratio(held.muted_foreground, ground) >= 4.5 - 0.01);
        }
    }

    #[test]
    fn the_glass_s_slider_is_a_share_of_what_its_text_allows() {
        let behind = |worst, strength| under_text(&behind(worst, strength, true, Mode::Dark));
        // Dim, so its text allows most of it.
        let dim = [40, 30, 60];
        let most = behind(dim, 100.0);
        assert!((behind(dim, 50.0) - most / 2.0).abs() < 1e-9);
        // So bright that its text allows little, all of which shows at the strength the app's own
        // skins have.
        let bright = [255; 3];
        let most = behind(bright, 100.0);
        assert!(most < super::ASKED_OF_GLASS, "{most}");
        assert_eq!(behind(bright, 79.0), most);
        assert!(behind(bright, 5.0) < most);
    }

    #[test]
    fn solid_glass_hides_what_text_would_have_allowed() {
        let shows = |solid| {
            let picture = super::Backdrop {
                worst: [40, 30, 60],
                strength: 100.0,
                glass: true,
                solid,
            };
            under_text(&standing_on(picture, Mode::Dark))
        };
        assert!((shows(50.0) - shows(0.0) / 2.0).abs() < 1e-9);
        assert_eq!(shows(100.0), 0.0);
        assert_eq!(shows(400.0), 0.0, "a file may say anything");
    }

    #[test]
    fn over_a_picture_one_veil_shows_as_much_of_it_as_text_allows() {
        // Turning down the picture also dims it under the words.
        let dim = over([40, 30, 60], 12.0, Mode::Dark);
        let veil = dim.veil.expect("a veil");
        assert!((veil.alpha - 0.976).abs() < 1e-9);
        assert_eq!(dim.token(Token::Ground).1, veil.alpha);
        assert_eq!(
            dim.token(Token::Sheet).1,
            0.0,
            "the window's veil is the only one"
        );
        assert_eq!(dim.token(Token::PanelSheet).1, 0.0);
        assert!(dim.token(Token::TitleBar).1 > 0.0);
        // A bright sun behind dark-theme text: the veil thickens until text reads.
        let bright = over([255, 230, 160], 45.0, Mode::Dark);
        let held = bright.veil.expect("a veil");
        assert!(held.alpha > 0.55);
        for theme in [&dim, &bright] {
            let ground = theme.veil.expect("a veil").ground;
            assert!(contrast_ratio(theme.foreground, ground) >= 7.0 - 0.01);
            assert!(contrast_ratio(theme.muted_foreground, ground) >= 4.5 - 0.01);
        }
        // The light theme's text darkens: a dark spot is what holds its veil.
        let light = over([20, 20, 20], 45.0, Mode::Light);
        assert!(light.veil.expect("a veil").alpha > 0.55);
    }

    #[test]
    fn detail_in_a_picture_never_competes_with_type_even_on_a_quiet_ground() {
        for (mode, worst) in [(Mode::Light, [240; 3]), (Mode::Dark, [20; 3])] {
            let veil = over(worst, 100.0, mode).veil.expect("picture");
            assert!(veil.alpha >= 1.0 - super::MAX_BEHIND_TEXT);
            assert_eq!(veil.scene, 0.0);
        }
    }

    #[test]
    fn where_no_text_is_the_picture_shows_as_much_as_asked_whatever_text_needs() {
        // A bright sun behind dark-theme text: text's veil thickens, the scene's does not.
        let bright = over([255, 230, 160], 80.0, Mode::Dark);
        let veil = bright.veil.expect("a veil");
        assert!(veil.alpha > 0.2);
        assert!((veil.scene - 0.2).abs() < 1e-9);
        assert_eq!(bright.token(Token::Scene), (bright.background, veil.scene));
        assert_eq!(Token::named("scene"), Some(Token::Scene));
        // Asked to show none, the scene is as opaque as the ground.
        let hidden = over([255, 230, 160], 0.0, Mode::Dark);
        assert_eq!(hidden.token(Token::Scene).1, 1.0);
    }

    #[test]
    fn a_material_shows_as_much_as_the_theme_s_words_let_it() {
        let theme = derive(&Appearance::shipped(Mode::Dark), Mode::Dark).expect("shipped");
        assert_eq!(theme.token(Token::Sidebar).1, 0.0, "no material, no ground");
        let frame = theme.token(Token::TitleBar);
        // Dark oak under dark-theme text needs little of the panel colour; bright stone more.
        let laid = theme.clone().over_materials(&super::Materials {
            title_bar: Some([200, 190, 170]),
            sidebar: Some([52, 35, 26]),
        });
        let (oak, stone) = (laid.token(Token::Sidebar).1, laid.token(Token::TitleBar).1);
        assert!(oak < stone, "{oak} {stone}");
        assert!(oak < 0.5, "{oak}");
        for (alpha, color, under) in [
            (oak, laid.surface, [52, 35, 26]),
            (stone, laid.surface_raised, [200, 190, 170]),
        ] {
            let ground = super::veiled(color, under, alpha);
            assert!(contrast_ratio(laid.foreground, ground) >= 7.0 - 0.01);
            assert!(contrast_ratio(laid.muted_foreground, ground) >= 4.5 - 0.01);
            assert!(contrast_ratio(laid.statuses.needs_you, ground) >= 3.0 - 0.01);
        }
        // The text keeps its colours.
        assert_eq!(laid.foreground, theme.foreground);
        assert_ne!(laid.token(Token::TitleBar), frame);
    }

    #[test]
    fn a_picture_asked_not_to_show_is_under_an_opaque_ground() {
        for strength in [0.0, f64::NAN, -10.0] {
            let theme = over([128, 128, 128], strength, Mode::Dark);
            assert_eq!(theme.veil.expect("a veil").alpha, 1.0);
        }
    }

    #[test]
    fn colours_derived_for_the_terminal_keep_their_hues_and_stand_out_from_the_ground() {
        for preset in crate::settings::appearance::PRESETS {
            let (id, light, dark) = (preset.id, preset.light, preset.dark);
            for (colors, mode) in [(light, Mode::Light), (dark, Mode::Dark)] {
                let theme = preset_theme(colors, mode);
                let named = theme.terminal.expect("derived");
                let ground = theme.background;
                for index in (1..=6).chain(9..=14) {
                    let colour = super::srgb8_to_oklch(named[index]);
                    assert!(
                        contrast_ratio(colour, ground) >= 3.0 - 0.01,
                        "{id} {mode:?} {index}"
                    );
                    let wanted = super::ANSI_HUES[(index - 1) % 8];
                    assert!(hue_gap(colour.h, wanted) < 12.0, "{id} {mode:?} {index}");
                }
                assert_eq!(named[15], super::oklch_to_srgb8(theme.foreground));
            }
        }
        let xterm = derive(&Appearance::shipped(Mode::Dark), Mode::Dark).expect("shipped");
        assert_eq!(xterm.terminal, None);
    }

    #[test]
    fn an_added_line_stays_green_whatever_the_skin() {
        for mode in [Mode::Light, Mode::Dark] {
            assert_eq!(
                with_accent("#D64B97", mode).token(Token::Added),
                with_accent("#30A054", mode).token(Token::Added)
            );
        }
    }

    #[test]
    fn every_token_reads_back_from_its_name() {
        for token in Token::ALL {
            assert_eq!(Token::named(token.name()), Some(token));
        }
        assert_eq!(Token::named("--foreground"), None);
    }
}
