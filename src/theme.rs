//! Settings and colours. The palettes come from the design database, with their codes unchanged:
//! Clouds: "Takeda Castle in a Sea of Clouds", Japanese Color Harmony Dictionary, ref 068.15.
//! Lagoon: "Kabira Bay, Ishigaki", same book, ref 074.16, with Cerulian Blue from Wada II-139.
//! Viridian: Wada, A Dictionary of Color Combinations, ref II-201.
//! Alpine: "Hakuba Valley and Happo Pond", Plum: "Red Plum Fragrance", Iris: "The Summer Solstice",
//! Japanese Color Harmony Dictionary: Traditional Colors, ref 064.12, 020.10 and 037.17.
//! Colours marked "adapted" are darker or lighter versions, made so that text stays readable.
use crate::gfx::{hex, Rgba};
use crate::glass::Look;
use serde::{Deserialize, Serialize};

/// Choices with a few answers. The number is the place in `Settings::opt`, so new ones go at the end.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum O { Colours, Light, Paper, Fit, Cols, Dir, Letters, Size, Lines, Width, Place, Recent, Session, AutoSave, Speed, Whole, Ruler, Glide, Style, Cites, After, Spacing, Panel, Views, Bye }
pub struct Row { pub o: O, pub name: &'static str, pub note: &'static str, pub of: &'static [&'static str] }
const fn row(o: O, name: &'static str, note: &'static str, of: &'static [&'static str]) -> Row { Row { o, name, note, of } }
pub const ROWS: [Row; 25] = [
    row(O::Colours, "Colours", "", &["Clouds", "Lagoon", "Viridian", "Alpine", "Plum", "Iris"]),
    row(O::Light, "Appearance", "Follow Windows or choose", &["Windows", "Light", "Dark"]),
    row(O::Paper, "Page colour", "Pictures keep their own colours", &["White", "Warm", "Dark", "Green"]),
    row(O::Fit, "Size when opening", "Until you change it", &["Fit width", "Fit page", "100 %"]),
    row(O::Cols, "Pages side by side", "Book shows the cover alone", &["One", "Two", "Book"]),
    row(O::Dir, "Direction", "For Arabic books and manga", &["Left to right", "Right to left"]),
    row(O::Letters, "Letters", "For books without fixed pages", &["The book's own", "Serif", "Sans serif"]),
    row(O::Size, "Letter size", "Also Ctrl and + or −", &["14", "16", "18", "20", "23", "26", "30"]),
    row(O::Lines, "Space between lines", "", &["The book's own", "Close", "Normal", "Wide"]),
    row(O::Width, "Width of the page", "Short lines are easier to follow", &["Narrow", "Medium", "Wide"]),
    row(O::Place, "Remember where I stopped", "The page, its size and the view", &["Off", "On"]),
    row(O::Recent, "History", "The list of what you opened. Off empties it", &["Off", "On"]),
    row(O::Session, "Reopen my tabs", "The documents that were open last time", &["Off", "On"]),
    row(O::AutoSave, "Save marks into the PDF", "They are always in the memory too", &["On closing", "At once", "Only Ctrl+S"]),
    row(O::Speed, "Reading speed", "", &["Slow", "Normal", "Fast", "Faster"]),
    row(O::Whole, "Search", "", &["Anywhere", "Whole words"]),
    row(O::Ruler, "Reading line", "Dims the page around the pointer", &["Off", "On"]),
    row(O::Glide, "Scrolling by itself", "Start and stop with F9", &["Slow", "Normal", "Fast", "Faster"]),
    row(O::Style, "New marks", "The bar on a mark changes it later", &["Highlight", "Underline"]),
    row(O::Cites, "Style", "For citations and references that you copy", &["APA", "MLA", "Chicago notes", "Chicago dates", "ISO 690"]),
    row(O::After, "A copied quotation carries", "Ctrl+Shift+C", &["The citation", "Also the full reference"]),
    row(O::Spacing, "Spacing", "Compact leaves more room for the page", &["Compact", "Roomy"]),
    row(O::Panel, "Side panel", "Contents, pages, notes, results, history", &["Left", "Right"]),
    row(O::Views, "Two views", "Pull the line between them to share the room", &["Side by side", "Top and bottom"]),
    row(O::Bye, "Message when the program closes", "Says that everything was saved", &["Off", "On"]),
];
pub const EM: [f32; 7] = [14.0, 16.0, 18.0, 20.0, 23.0, 26.0, 30.0];
const DEFAULT: [u8; 25] = [0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 1, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 0, 1];

/// A colour for marks and what it means. A removed one is only hidden, because notes point to its place in the list.
/// `was` holds its earlier colours, so that marks already in a PDF keep their meaning.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Ink { pub name: String, pub colour: u32, #[serde(default)] pub was: Vec<u32>, #[serde(default)] pub off: bool }
pub fn first_inks() -> Vec<Ink> { [("Main idea", 0xffe066), ("Evidence", 0x8ce99a), ("Definition", 0x8fd3ff), ("Doubt", 0xffb3c7), ("To quote", 0xd0b8ff)].map(|(n, c)| Ink { name: n.into(), colour: c, was: vec![], off: false }).to_vec() }
/// Offered in the colour editor. From the Japanese Color Harmony Dictionaries (Sakurai), codes unchanged.
pub const SWATCHES: [u32; 27] = [
    0xee847d, 0xd98332, 0xbe9738, 0x91ab47, 0x3ab483, 0x0db8d9, 0x7b9fd3, 0x9f86bc, 0xe177ab,
    0xf3aca3, 0xf6b98b, 0xe3c36e, 0xafcb85, 0x87c9ab, 0x75c9e2, 0xaec4e6, 0xc6b6d8, 0xf3adcb,
    0xfadbd9, 0xfbdec5, 0xeee0b5, 0xd1e3bf, 0xcee7d7, 0xbce2e8, 0xcbdaf0, 0xdad2e4, 0xf8d2e3,
];
/// A document in the history. `time` is in seconds of local time.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Seen { pub path: String, pub title: String, pub time: u64, pub page: u32, pub pages: u32 }

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings { #[serde(default)] made: u8, pub opt: Vec<u8>, #[serde(skip_serializing)] kinds: Vec<String>, pub inks: Vec<Ink>, pub pen: u8, pub keys: std::collections::BTreeMap<String, String>, pub history: Vec<Seen>, pub voice: String, pub ocr: String, pub rect: Option<(i32, i32, i32, i32)>, pub max: bool, pub side: Option<u8>, pub side_w: f32, pub session: Vec<String>, /** The buttons of the toolbar, when the user chose them */ pub bar: Option<Vec<String>>, /** The share of the first of two views */ pub split: f32 }
impl Default for Settings { fn default() -> Settings { Settings { made: 2, opt: DEFAULT.to_vec(), kinds: vec![], inks: first_inks(), pen: 0, keys: Default::default(), history: vec![], voice: String::new(), ocr: String::new(), rect: None, max: false, side: None, side_w: 280.0, session: vec![], bar: None, split: 0.5 } } }
impl Settings {
    /// Takes in the colours and the history of another copy of the settings.
    pub fn join(&mut self, o: Settings) {
        for i in o.inks {
            if self.inks.len() >= 250 || self.inks.iter().any(|x| x.colour == i.colour || x.was.contains(&i.colour)) { continue; }
            let off = i.off || self.inks.iter().filter(|x| !x.off).count() >= 9;
            self.inks.push(Ink { off, ..i });
        }
        for h in o.history { if !self.history.iter().any(|x| x.path == h.path) { self.history.push(h); } }
        self.history.sort_by_key(|h| std::cmp::Reverse(h.time));
        self.history.truncate(300);
    }
    pub fn read(b: &[u8]) -> Settings {
        let mut s: Settings = serde_json::from_slice(b).unwrap_or_default();
        // Version 0.1 had five fixed colours, and a list of recent documents that was off.
        if s.made < 2 { s.made = 2; s.put(O::Recent, 1); for (i, n) in s.inks.iter_mut().zip(std::mem::take(&mut s.kinds)) { i.name = n; } }
        if s.inks.iter().all(|i| i.off) || s.inks.len() > 250 { s.inks = first_inks(); }
        s
    }
    /// A missing or unknown value falls back to the first choice of the program.
    pub fn get(&self, o: O) -> u8 { let i = o as usize; self.opt.get(i).copied().filter(|v| (*v as usize) < ROWS[i].of.len()).unwrap_or(DEFAULT[i]) }
    pub fn put(&mut self, o: O, v: u8) { while self.opt.len() < DEFAULT.len() { self.opt.push(DEFAULT[self.opt.len()]); } self.opt[o as usize] = v; }
    pub fn css(&self) -> String {
        let mut c = String::new();
        let font = match self.get(O::Letters) { 1 => "font-family:Georgia,serif!important;", 2 => "font-family:\"Segoe UI\",sans-serif!important;", _ => "" };
        let line = match self.get(O::Lines) { 1 => "line-height:1.25!important;", 2 => "line-height:1.5!important;", 3 => "line-height:1.8!important;", _ => "" };
        if !font.is_empty() || !line.is_empty() { c += &format!("body,p,div,li,blockquote,td{{{font}{line}}}"); }
        c
    }
}

pub struct Pal { pub ink: Rgba, pub ink2: Rgba, pub line: Rgba, pub accent: Rgba, pub fill: Rgba, pub on: Rgba, pub sel_a: Rgba, pub sel_b: Rgba, pub sel_edge: Rgba, pub sel_ink: Rgba, pub hover: Rgba, pub pop_a: Rgba, pub pop_b: Rgba, pub rim: Rgba, pub field: Rgba, pub shadow: u32, pub look: Look, pub body: f32, pub solid: Option<u32>, pub dark: bool, pub ramp: [[f32; 3]; 3] }

/// ramp (dark, middle, light), ink, second ink, accent for text, fill and the text on it, panel top and bottom, edge
type Set = ([u32; 3], u32, u32, u32, u32, u32, u32, u32, u32);
const LIGHT: [Set; 6] = [
    // Late Fall, Sea of Clouds, Sheep Cloud. Ink and accent are adapted from Late Fall and Roasted Tea.
    ([0x4b5b66, 0xe6eef3, 0xf1ece2], 0x232d34, 0x4b5b66, 0x7a4f2c, 0x4b5b66, 0xffffff, 0xffffff, 0xf4f7f9, 0xc2cdd5),
    // Parrot Fish, Yaeyama Islands, Shaved Ice. Ink and accent are adapted from Cerulian Blue.
    ([0x4bbbb3, 0xa1d7e0, 0xf6f1f4], 0x0d3038, 0x33565e, 0x00606c, 0x00707e, 0xffffff, 0xffffff, 0xeef9fa, 0xa5d0d7),
    // Dull Viridian Green, Cream Yellow, White. Ink and accent are adapted from the green.
    ([0x009465, 0xfdbf68, 0xffffff], 0x10291f, 0x3d574c, 0x00603f, 0x006f4b, 0xffffff, 0xffffff, 0xf6faf4, 0xb9d3c5),
    // Mirror Surface, Large Snowy Gorge. Inks are adapted from the blue.
    ([0x2e5d94, 0xf0f7fb, 0xf0f7fb], 0x16283d, 0x3c4d60, 0x2e5d94, 0x2e5d94, 0xf0f7fb, 0xffffff, 0xf0f7fb, 0xbccbdb),
    // Sappanwood, Kokoroyosu, Mystery. Inks and accent are adapted from Sappanwood.
    ([0x992f3c, 0xdf7c7c, 0xf1efdb], 0x33141a, 0x63424a, 0x8a2a36, 0x992f3c, 0xffffff, 0xffffff, 0xfaf6ee, 0xdcc4c0),
    // Aoyagi, Ezo-Nishiki, Usu Geshou. Inks, accent and fill are adapted from Aoyagi.
    ([0x7a76b0, 0xdbc3de, 0xfce8e9], 0x231f3d, 0x4b4668, 0x524d8c, 0x5a5596, 0xffffff, 0xffffff, 0xf9f5fb, 0xcfc4dd),
];
const DARK: [Set; 6] = [
    ([0x10161a, 0x4b5b66, 0xb88b68], 0xf1ece2, 0xbcc8d0, 0xe3b993, 0xe6eef3, 0x1b242a, 0x2b363d, 0x20292f, 0x53636e),
    ([0x041a1f, 0x0093a5, 0x4bbbb3], 0xf6f1f4, 0xacd0d6, 0x8fdbe6, 0xa1d7e0, 0x06262c, 0x10363d, 0x0a272d, 0x2f6670),
    ([0x04150f, 0x009465, 0xfdbf68], 0xffffff, 0xb3d1c3, 0xfdbf68, 0xfdbf68, 0x13251c, 0x12352a, 0x0c261d, 0x2f6450),
    ([0x0a1420, 0x2e5d94, 0x70736c], 0xf0f7fb, 0xb9c8d8, 0x9cc3ee, 0x9cc3ee, 0x0e1c2c, 0x1c2c3f, 0x131f2e, 0x44607f),
    ([0x1c080c, 0x992f3c, 0xdf7c7c], 0xf1efdb, 0xdcc6c6, 0xf2b3b0, 0xf2b3b0, 0x2e1015, 0x3a181f, 0x271015, 0x7d4650),
    ([0x100e1e, 0x7a76b0, 0xdbc3de], 0xfce8e9, 0xd2cbe2, 0xdbc3de, 0xdbc3de, 0x221e3a, 0x2a2644, 0x1c1930, 0x5f5a8a),
];
/// Two colours of each palette, for the dots in the settings.
pub fn dots() -> [(u32, u32); 6] { LIGHT.map(|s| (s.0[0], s.0[1])) }
fn bgr(c: u32) -> [f32; 3] { [(c & 255) as f32, (c >> 8 & 255) as f32, (c >> 16 & 255) as f32] }

pub fn palette(s: &Settings) -> Pal {
    if crate::sys::high_contrast() {
        use windows::Win32::Graphics::Gdi::*;
        let c = |i| { let v = unsafe { GetSysColor(i) }; (v & 255) << 16 | (v & 0xff00) | v >> 16 & 255 };
        let (bg, fg, hl, ht, hot) = (c(COLOR_WINDOW), c(COLOR_WINDOWTEXT), c(COLOR_HIGHLIGHT), c(COLOR_HIGHLIGHTTEXT), c(COLOR_HOTLIGHT));
        let look = Look { wash: [0.0; 3], wash_top: 1.0, wash_low: 1.0, tint: [0.0; 3], gain: 0.0, rim: 0.0, shadow: 0.0, alpha: 1.0 };
        let (f, b, h, t) = (hex(fg, 1.0), hex(bg, 1.0), hex(hl, 1.0), hex(ht, 1.0));
        return Pal { ink: f, ink2: f, line: f, accent: hex(hot, 1.0), fill: h, on: t, sel_a: h, sel_b: h, sel_edge: f, sel_ink: t, hover: hex(fg, 0.2), pop_a: b, pop_b: b, rim: f, field: b, shadow: fg, look, body: 1.0, solid: Some(bg), dark: false, ramp: [[0.0; 3]; 3] };
    }
    let dark = match s.get(O::Light) { 0 => !crate::sys::system_light(), 1 => false, _ => true };
    let i = s.get(O::Colours) as usize;
    let (r, ink, ink2, accent, fill, on, a, b, edge) = if dark { DARK[i] } else { LIGHT[i] };
    let clear = crate::sys::transparency();
    let look = if dark { Look { wash: bgr(b), wash_top: 0.30, wash_low: 0.70, tint: bgr(a), gain: 0.72, rim: 0.34, shadow: 0.34, alpha: 1.0 } }
        else { Look { wash: bgr(b), wash_top: 0.18, wash_low: 0.55, tint: [255.0; 3], gain: 1.0, rim: 0.95, shadow: 0.15, alpha: 1.0 } };
    let h = |c| hex(c, 1.0);
    Pal { ink: h(ink), ink2: h(ink2), line: hex(edge, 0.6), accent: h(accent), fill: h(fill), on: h(on), sel_a: h(if dark { edge } else { 0xffffff }), sel_b: h(if dark { a } else { b }), sel_edge: h(edge), sel_ink: h(ink), hover: hex(ink2, 0.12),
        pop_a: h(a), pop_b: h(b), rim: h(edge), field: hex(if dark { 0x000000 } else { 0xffffff }, if dark { 0.28 } else { 0.8 }), shadow: if dark { 0x000000 } else { r[0] & 0x7f7f7f }, look, body: if clear { if dark { 0.84 } else { 0.80 } } else { 0.97 }, solid: None, dark, ramp: r.map(bgr) }
}
fn lum(c: u32) -> f32 { let f = |s: u32| { let v = (c >> s & 255) as f32 / 255.0; if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; 0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0) }
fn ratio(a: u32, b: u32) -> f32 { let (a, b) = (lum(a), lum(b)); (a.max(b) + 0.05) / (a.min(b) + 0.05) }
/// The same colour, made lighter until black letters can be read on it.
pub fn readable(c: u32) -> u32 { let mut c = c & 0xffffff; while ratio(0x111111, c) < 4.5 { c = [16, 8, 0].iter().fold(0, |o, s| { let v = c >> s & 255; o | (v + (255 - v).div_ceil(16)) << s }); } c }
/// The same colour, made darker until a thin line in it can be seen on white paper.
pub fn strong(c: u32) -> u32 { let mut c = c & 0xffffff; while ratio(0xffffff, c) < 3.0 { c = [16, 8, 0].iter().fold(0, |o, s| o | (c >> s & 255) * 15 / 16 << s); } c }
pub fn parse_hex(t: &str) -> Option<u32> { let t = t.trim().trim_start_matches('#'); (t.len() == 6 && t.is_ascii()).then(|| u32::from_str_radix(t, 16).ok()).flatten() }
/// The colour of an empty page in a page tone.
pub const PAPER: [u32; 4] = [0xffffff, 0xfbf3e0, 0x181b20, 0x101e1a];

#[cfg(test)]
mod tests {
    use super::*;
    /// Text on every panel colour. A panel lets the picture shine through a little, so its lightest and darkest mix are tested too.
    #[test]
    fn text_is_readable_in_every_theme() {
        for (dark, sets) in [(false, LIGHT), (true, DARK)] { for (n, t) in sets.iter().enumerate() {
            let mix = |a: u32, b: u32, k: f32| [16, 8, 0].iter().fold(0, |o, s| o | ((((a >> s & 255) as f32) * (1.0 - k) + ((b >> s & 255) as f32) * k) as u32) << s);
            let glass: Vec<u32> = t.0.iter().map(|c| { let c = if dark { mix(0, *c, 0.72) } else { *c }; mix(mix(c, t.7, if dark { 0.30 } else { 0.18 }), if dark { t.6 } else { 0xffffff }, if dark { 0.84 } else { 0.80 }) }).collect();
            for bg in glass.into_iter().chain([t.6, t.7]) { for ink in [t.1, t.2, t.3] { assert!(ratio(ink, bg) >= 4.5, "theme {n} dark {dark}: {ink:06x} on {bg:06x} is {:.2}", ratio(ink, bg)); } }
            assert!(ratio(t.4, t.5) >= 4.5, "theme {n} dark {dark}: button {:.2}", ratio(t.4, t.5));
        } }
        for i in first_inks() { assert!(ratio(0x111111, i.colour) >= 7.0); }
        for c in SWATCHES { assert!(ratio(0xffffff, strong(c)) >= 3.0); }
        for c in SWATCHES { assert_eq!(readable(c), c); }
        assert!(readable(0) != 0 && ratio(0x111111, readable(0x000080)) >= 4.5);
        assert_eq!((parse_hex("#0dB8d9"), parse_hex("12"), parse_hex("é12é")), (Some(0x0db8d9), None, None));
    }
    #[test]
    fn settings_of_version_1_are_kept() {
        let s = Settings::read(br#"{"opt":[0,1,0,0,0,0,0,2,0,1,1,0,0,0,1,0],"kinds":["A","B","C","D","E"],"recent":[]}"#);
        assert_eq!((s.get(O::Recent), s.get(O::Glide), s.inks[4].name.as_str(), s.inks[4].colour), (1, 1, "E", 0xd0b8ff));
        let mut s = s;
        s.put(O::Recent, 0);
        assert_eq!(Settings::read(&serde_json::to_vec(&s).unwrap()).get(O::Recent), 0);
    }
    #[test]
    fn unknown_settings_fall_back() {
        let s: Settings = serde_json::from_str(r#"{"opt":[9,1],"later":true}"#).unwrap();
        assert_eq!((s.get(O::Colours), s.get(O::Light), s.get(O::Size), s.get(O::Recent)), (0, 1, 2, 1));
        assert!(ROWS.iter().enumerate().all(|(i, r)| r.o as usize == i && (DEFAULT[i] as usize) < r.of.len()));
        let mut s = s;
        s.put(O::Whole, 1);
        assert_eq!(s.get(O::Whole), 1);
    }
}
