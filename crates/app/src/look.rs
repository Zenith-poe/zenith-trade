//! How the panel looks: one of six colour themes and one of four ways to mark a
//! searched mod. The choice is kept in the settings file and read by the painter on every frame,
//! so a change shows at once.

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

use eframe::egui::Color32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Forge,
    Midnight,
    Grove,
    Frost,
    Eldritch,
    Gilded,
    /// The player's own three colours: see `Custom`.
    Custom,
}

pub const THEMES: [Theme; 7] = [Theme::Forge, Theme::Midnight, Theme::Grove, Theme::Frost, Theme::Eldritch, Theme::Gilded, Theme::Custom];

/// The themes that are built in: what "Copy from" offers.
pub const BUILT_IN: [Theme; 6] = [Theme::Forge, Theme::Midnight, Theme::Grove, Theme::Frost, Theme::Eldritch, Theme::Gilded];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    Bar,
    Band,
    Badge,
    Plain,
}

pub const MARKERS: [Marker; 4] = [Marker::Bar, Marker::Band, Marker::Badge, Marker::Plain];

impl Theme {
    /// The word of the settings file, lower case.
    pub fn key(self) -> &'static str {
        match self {
            Theme::Forge => "forge",
            Theme::Midnight => "midnight",
            Theme::Grove => "grove",
            Theme::Frost => "frost",
            Theme::Eldritch => "eldritch",
            Theme::Gilded => "gilded",
            Theme::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::Forge => "Forge",
            Theme::Midnight => "Midnight",
            Theme::Grove => "Grove",
            Theme::Frost => "Frost",
            Theme::Eldritch => "Eldritch",
            Theme::Gilded => "Gilded",
            Theme::Custom => "Custom",
        }
    }

    pub fn from_key(word: &str) -> Option<Self> {
        THEMES.into_iter().find(|theme| theme.key() == word)
    }

    pub fn palette(self) -> Palette {
        let p = |night: u32, plate: u32, raise: u32, hair: u32, line: u32, star: u32, gold: u32, gold_hi: u32, mute: u32, ember: u32| Palette {
            night: rgb(night),
            plate: rgb(plate),
            raise: rgb(raise),
            hair: rgb(hair),
            line: rgb(line),
            star: rgb(star),
            gold: rgb(gold),
            gold_hi: rgb(gold_hi),
            mute: rgb(mute),
            ember: rgb(ember),
        };
        match self {
            Theme::Forge => p(0x1F1B18, 0x2E2925, 0x3A342F, 0x594F46, 0x7F7062, 0xF0E8DC, 0xE08E4F, 0xF5AC70, 0xBCAC99, 0xEF5D6B),
            Theme::Midnight => p(0x0F1526, 0x18213A, 0x212C4C, 0x3A4975, 0x566AA5, 0xE9E5D6, 0xC9AA5E, 0xE3C87E, 0x98A5CB, 0xDD6E54),
            Theme::Grove => p(0x0E211D, 0x16302B, 0x1F3F38, 0x325A50, 0x4A7E71, 0xE8EBDD, 0xD2B25C, 0xEBCB78, 0x94B8AB, 0xE67A5E),
            Theme::Frost => p(0x17222E, 0x22303F, 0x2C3D50, 0x405770, 0x5A7B99, 0xEAF1F5, 0x8FD3E8, 0xB9E8F5, 0xA1B7CD, 0xF0806A),
            Theme::Eldritch => p(0x181226, 0x241C38, 0x30264A, 0x504175, 0x745FA6, 0xEDE6F2, 0xE3B7A0, 0xF3CDB8, 0xAC9ECA, 0xF0647A),
            Theme::Gilded => p(0x1D1913, 0x2D271F, 0x3A3227, 0x5A4D3D, 0x806E52, 0xF2EAD8, 0xD9B45A, 0xF0CF79, 0xB9AB8F, 0xE2674F),
            Theme::Custom => {
                let custom = custom();
                match WORKED_OUT.get() {
                    Some((of, palette)) if of == custom => palette,
                    _ => {
                        let palette = custom.palette();
                        WORKED_OUT.set(Some((custom, palette)));
                        palette
                    }
                }
            }
        }
    }
}

impl Marker {
    pub fn key(self) -> &'static str {
        match self {
            Marker::Bar => "bar",
            Marker::Band => "band",
            Marker::Badge => "badge",
            Marker::Plain => "plain",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Marker::Bar => "Edge bar",
            Marker::Band => "Band",
            Marker::Badge => "Tier badge",
            Marker::Plain => "Plain",
        }
    }

    pub fn from_key(word: &str) -> Option<Self> {
        MARKERS.into_iter().find(|marker| marker.key() == word)
    }
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub night: Color32,
    pub plate: Color32,
    pub raise: Color32,
    pub hair: Color32,
    pub line: Color32,
    pub star: Color32,
    pub gold: Color32,
    pub gold_hi: Color32,
    pub mute: Color32,
    pub ember: Color32,
}


/// The three colours a player picks for the Custom theme, as 0xRR, 0xGG, 0xBB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Custom {
    pub background: [u8; 3],
    pub text: [u8; 3],
    pub accent: [u8; 3],
}

/// The least contrast on the plate of the hairline, of the line and of the quiet text, in every theme.
const HAIR: f32 = 1.8;
const LINE: f32 = 3.0;
const MUTE: f32 = 6.5;

thread_local! {
    /// The last Custom palette worked out: every tone of every frame asks for it.
    static WORKED_OUT: Cell<Option<(Custom, Palette)>> = const { Cell::new(None) };
}

impl Custom {
    /// What no file gives: the Midnight colours.
    pub const DEFAULT: Self = Self { background: [0x18, 0x21, 0x3A], text: [0xE9, 0xE5, 0xD6], accent: [0xC9, 0xAA, 0x5E] };

    /// The three colours of a built-in theme: its plate, its star and its gold.
    pub fn from_theme(theme: Theme) -> Self {
        let p = theme.palette();
        let rgb = |c: Color32| [c.r(), c.g(), c.b()];
        Self { background: rgb(p.plate), text: rgb(p.star), accent: rgb(p.gold) }
    }

    /// `#RRGGBB`, upper case.
    pub fn hex(rgb: [u8; 3]) -> String {
        format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
    }

    /// Reads `#RRGGBB`; nothing for any other text.
    pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
        Some([byte(0)?, byte(2)?, byte(4)?])
    }

    /// The ten tones of a palette from the three colours: the plate is the background, the steps
    /// between it and the text make the raised row, the hairline and the line.
    pub fn palette(self) -> Palette {
        let (bg, text, accent) = (self.background.map(f32::from), self.text.map(f32::from), self.accent.map(f32::from));
        let c = |v: [f32; 3]| Color32::from_rgb(v[0].round() as u8, v[1].round() as u8, v[2].round() as u8);
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
        // From the plate towards the text, at least `from` of the way and on until it reads. The
        // cap keeps the steps apart when the two colours are close to each other.
        let step = |from: f32, goal: f32| {
            let mut t = from;
            while t < from + 0.2 && contrast(c(mix(bg, text, t)), c(bg)) < goal {
                t += 0.01;
            }
            mix(bg, text, t)
        };
        let light = luma(bg) > 0.5;
        let black = [0.0; 3];
        Palette {
            night: c(mix(bg, black, if light { 0.08 } else { 0.4 })),
            plate: c(bg),
            raise: c(mix(bg, text, 0.07)),
            hair: c(step(0.14, HAIR)),
            line: c(step(0.3, LINE)),
            star: c(text),
            gold: c(accent),
            // Lighter on a dark ground; on a light one, lighter would vanish, so it deepens.
            gold_hi: c(if light { mix(accent, black, 0.22) } else { mix(accent, [255.0; 3], 0.28) }),
            mute: c(step(0.68, MUTE)),
            ember: rgb(0xD9483B),
        }
    }
}

/// Relative luminance, 0 to 1, of a colour as 0..255 components.
pub fn luma(rgb: [f32; 3]) -> f32 {
    let lin = |v: f32| {
        let v = v / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
}

/// WCAG contrast ratio of two colours.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luma([a.r() as f32, a.g() as f32, a.b() as f32]), luma([b.r() as f32, b.g() as f32, b.b() as f32]));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The typeface of the panel and the Settings window, whatever the theme. Manrope and Sora are in
/// the program; the others are the ones every Windows has, read from its fonts folder at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Manrope,
    Segoe,
    Verdana,
    Georgia,
    Consolas,
}

pub const FONTS: [Font; 5] = [Font::Manrope, Font::Segoe, Font::Verdana, Font::Georgia, Font::Consolas];

impl Font {
    pub fn key(self) -> &'static str {
        match self {
            Font::Manrope => "manrope",
            Font::Segoe => "segoe",
            Font::Verdana => "verdana",
            Font::Georgia => "georgia",
            Font::Consolas => "consolas",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Font::Manrope => "Manrope",
            Font::Segoe => "Segoe UI",
            Font::Verdana => "Verdana",
            Font::Georgia => "Georgia",
            Font::Consolas => "Consolas",
        }
    }

    pub fn from_key(word: &str) -> Option<Self> {
        FONTS.into_iter().find(|font| font.key() == word)
    }

    /// The regular and the bold file in the Windows fonts folder; none for the built-in font.
    fn files(self) -> Option<(&'static str, &'static str)> {
        match self {
            Font::Manrope => None,
            Font::Segoe => Some(("segoeui.ttf", "segoeuib.ttf")),
            Font::Verdana => Some(("verdana.ttf", "verdanab.ttf")),
            Font::Georgia => Some(("georgia.ttf", "georgiab.ttf")),
            Font::Consolas => Some(("consola.ttf", "consolab.ttf")),
        }
    }

    /// One factor per font that keeps its rows inside the panel: the wide ones shrink.
    pub fn scale(self) -> f32 {
        match self {
            Font::Manrope | Font::Segoe => 1.0,
            Font::Georgia => 0.96,
            Font::Verdana => 0.88,
            Font::Consolas => 0.9,
        }
    }

    /// The regular and the bold file's bytes, when both are there.
    pub fn read(self) -> Option<(Vec<u8>, Vec<u8>)> {
        let (regular, bold) = self.files()?;
        let folder = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
        Some((std::fs::read(folder.join(regular)).ok()?, std::fs::read(folder.join(bold)).ok()?))
    }

}

/// The fonts that can be used here, found once: the built-in one, then the Windows ones whose
/// files are both there.
pub fn available_fonts() -> &'static [Font] {
    static FOUND: std::sync::OnceLock<Vec<Font>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| FONTS.into_iter().filter(|font| *font == Font::Manrope || font.read().is_some()).collect())
}

/// The fill and the border of a searched row in the Band style: the accent mixed into the plate.
pub fn band(p: &Palette) -> (Color32, Color32) {
    let mix = |t: f32| {
        let c = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Color32::from_rgb(c(p.plate.r(), p.gold.r()), c(p.plate.g(), p.gold.g()), c(p.plate.b(), p.gold.b()))
    };
    (mix(0.14), mix(0.45))
}

static CUSTOM: [AtomicU32; 3] = [AtomicU32::new(0x18213A), AtomicU32::new(0xE9E5D6), AtomicU32::new(0xC9AA5E)];
static FONT: AtomicU8 = AtomicU8::new(0);
/// Ascender and descender per em, scaled, as f32 bits: the text face, then the display face.
static METRICS: [AtomicU32; 4] = [AtomicU32::new(0x3F88_72B0), AtomicU32::new(0x3E99_999A), AtomicU32::new(0x3F78_51EC), AtomicU32::new(0x3E94_7AE1)];

fn pack(rgb: [u8; 3]) -> u32 {
    u32::from(rgb[0]) << 16 | u32::from(rgb[1]) << 8 | u32::from(rgb[2])
}

fn unpack(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Makes `custom` the colours of the Custom theme, from the next frame on.
pub fn set_custom(custom: Custom) {
    CUSTOM[0].store(pack(custom.background), Relaxed);
    CUSTOM[1].store(pack(custom.text), Relaxed);
    CUSTOM[2].store(pack(custom.accent), Relaxed);
}

pub fn custom() -> Custom {
    Custom { background: unpack(CUSTOM[0].load(Relaxed)), text: unpack(CUSTOM[1].load(Relaxed)), accent: unpack(CUSTOM[2].load(Relaxed)) }
}

/// Makes `font` the typeface, reading its metrics from the file's `hhea` table. A font whose file
/// is missing leaves Manrope. The fonts are installed by the caller (`panel::install_fonts`).
pub fn set_font(font: Font) {
    let found = font.read().and_then(|(regular, _)| crate::fontin::metrics(&regular));
    let (font, text, display) = match found {
        Some((asc, desc)) => (font, (asc * font.scale(), desc * font.scale()), (asc * font.scale(), desc * font.scale())),
        None => (Font::Manrope, (1.066, 0.3), (0.97, 0.29)),
    };
    FONT.store(FONTS.iter().position(|f| *f == font).unwrap_or(0) as u8, Relaxed);
    for (slot, v) in METRICS.iter().zip([text.0, text.1, display.0, display.1]) {
        slot.store(v.to_bits(), Relaxed);
    }
}

pub fn font() -> Font {
    FONTS.get(FONT.load(Relaxed) as usize).copied().unwrap_or(Font::Manrope)
}

/// Ascender and descender per em of the text face (Manrope's rows) or of the display face
/// (Sora's), already scaled by the font's factor.
pub fn metrics(display: bool) -> (f32, f32) {
    let i = if display { 2 } else { 0 };
    (f32::from_bits(METRICS[i].load(Relaxed)), f32::from_bits(METRICS[i + 1].load(Relaxed)))
}

/// The size factor of the typeface in use.
pub fn scale() -> f32 {
    font().scale()
}

/// The font family a span of this weight is laid out in: Manrope and Sora are variable and take
/// the weight as an axis; a static family has a regular file and a bold one, the bold from 600.
pub fn family(display: bool, weight: f32) -> &'static str {
    match (font(), display, weight >= 600.0) {
        (Font::Manrope, true, _) => "display-vf",
        (Font::Manrope, false, _) => "text-vf",
        (_, _, true) => "text-bold",
        (_, _, false) => "text-vf",
    }
}

static THEME: AtomicU8 = AtomicU8::new(0);
static MARKER: AtomicU8 = AtomicU8::new(0);

/// Makes `theme` and `marker` the look of the panel, from the next frame on.
pub fn set(theme: Theme, marker: Marker) {
    THEME.store(THEMES.iter().position(|t| *t == theme).unwrap_or(0) as u8, Relaxed);
    MARKER.store(MARKERS.iter().position(|m| *m == marker).unwrap_or(0) as u8, Relaxed);
}

pub fn theme() -> Theme {
    THEMES.get(THEME.load(Relaxed) as usize).copied().unwrap_or(Theme::Forge)
}

pub fn marker() -> Marker {
    MARKERS.get(MARKER.load(Relaxed) as usize).copied().unwrap_or(Marker::Bar)
}

pub fn palette() -> Palette {
    theme().palette()
}
