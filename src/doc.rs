//! One worker thread for each open document. It owns the MuPDF document, which cannot move between threads.
//! Long work (search, notes, printing) goes one page at a time, and the pages on screen always come first.
use crate::formats::{self, Source};
use crate::glass::Rect;
use crate::memory::Memory;
use crate::sys::{e, Res};
use crate::text::{self, Ch, PageText, Ref};
use crate::theme::{strong, Ink};
use mupdf::pdf::{PdfAnnotationType as A, PdfDocument, PdfWriteOptions};
use mupdf::{Colorspace, Device, DisplayList, Document, IRect, Matrix, MetadataName, Pixmap, Quad, TextPageFlags};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// A piece of a drawn page. `scale` is thousandths of a pixel for each point.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key { pub page: u32, pub scale: u32, pub rot: u8, pub tone: u8, pub tx: u16, pub ty: u16, pub rev: u32 }
pub const TILE: i32 = 1024;
/// A page up to this many pixels is drawn in one piece.
const WHOLE: i64 = 3_000_000;

pub struct Bits { pub w: usize, pub h: usize, pub px: Vec<u32> }
#[derive(Clone, Debug)]
pub struct Head { pub title: String, pub page: u32, pub y: f32, pub depth: u8 }
#[derive(Clone, Debug, PartialEq)]
pub enum Goto { Page(u32, f32), Web(String) }
/// What the window needs to know about the text of a page.
#[derive(Default)]
pub struct Page { pub text: PageText, pub links: Vec<(Rect, Goto)>, pub ocr: bool }
/// A highlight. `kind` is a place in the list of colours, or `OTHER`. `ink` is the real colour of a mark in a PDF.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Note { pub id: i64, pub page: u32, pub kind: u8, pub quote: String, #[serde(default)] pub before: String, pub text: String, pub boxes: Vec<(f32, f32, f32, f32)>, #[serde(default)] pub at: f32, #[serde(default)] pub ink: Option<u32>, /** 0 highlight, 1 underline, 2 wavy line, 3 struck out, `STICKY` */ #[serde(default)] pub style: u8 }
/// A note that stands on the page. In a book it keeps some words, because the page changes with the size of the letters.
pub const STICKY: u8 = 4;
const SIGN: f32 = 16.0;
impl Note {
    /// The places on the page that belong to the mark.
    pub fn places(&self) -> Vec<Rect> {
        let all = self.boxes.iter().map(|b| Rect::new(b.0, b.1, b.2, b.3));
        if self.style != STICKY { return all.collect(); }
        all.take(1).map(|r| if self.quote.is_empty() { r } else { Rect::new((r.x - SIGN - 6.0).max(1.0), r.y, SIGN, SIGN) }).collect()
    }
    pub fn tags(&self) -> Vec<String> { tags(&self.text) }
}
/// Tags are words with # in the note itself, so other programs show them and can search for them.
fn is_tag(w: &str) -> bool { w.strip_prefix('#').is_some_and(|t| t.starts_with(char::is_alphabetic)) }
fn bare(w: &str) -> &str { w.trim_start_matches('#').trim_end_matches(['.', ',', ';', ':', ')', '!', '?', '،', '؛']) }
pub fn tags(t: &str) -> Vec<String> { let mut v: Vec<String> = vec![]; for w in t.split_whitespace().filter(|w| is_tag(w)).map(bare) { if !v.iter().any(|x| x == w) { v.push(w.into()); } } v }
/// Tags typed as "method, to read".
pub fn tag_list(t: &str) -> Vec<String> { t.split([',', ';', '،', '#']).map(|w| w.split_whitespace().collect::<Vec<_>>().join("-")).filter(|w| w.starts_with(char::is_alphabetic)).collect() }
/// The note with exactly these tags. A tag inside a sentence stays there, or becomes a plain word when it is no longer wanted.
pub fn with_tags(t: &str, want: &[String]) -> String {
    let mut body = t.trim_end();
    while let Some(w) = body.split_whitespace().last().filter(|w| is_tag(w) && bare(w).len() + 1 == w.len()) { body = body[..body.len() - w.len()].trim_end(); }
    let mut out: String = body.split_inclusive(char::is_whitespace).map(|w| if is_tag(w) && !want.iter().any(|x| x == bare(w.trim_end())) { &w[1..] } else { w }).collect();
    let have = tags(&out);
    for x in want.iter().filter(|x| !have.contains(x)) { if !out.is_empty() { out.push(' '); } out += &format!("#{x}"); }
    out
}
#[derive(Clone)]
pub struct Hit { pub page: u32, pub boxes: Vec<Rect>, pub line: String, pub mark: (u32, u32) }
#[derive(Default, Clone)]
pub struct Info { pub title: String, pub author: String, pub year: String, pub sizes: Vec<(f32, f32)>, pub outline: Vec<Head>, pub labels: Vec<String>, pub reflow: bool, pub pdf: bool, pub picture: bool, pub hash: String, /** The fingerprint of its text */ pub words: String, /** What the memory knew when it was opened */ pub rec: crate::memory::Rec,
    /// After a new layout: the page that now has the words the reader was at.
    pub at: Option<u32> }

pub enum Want { Text, Table, Picture }
pub enum Cmd {
    Wake, Close, Password(String), Watch(bool), Text(u32),
    /// A new page size, and the page that is being read.
    Layout(Layout, u32),
    Search(u32, String, bool, u32), StopSearch,
    /// A range of characters: page and index, from and to.
    Copy((u32, usize), (u32, usize)), Speak((u32, usize)),
    Mark((u32, usize), (u32, usize), u8, u8), /** A note at a point of a page */ Put(u32, (f32, f32), u8, String), /** Looks for the DOI or ISBN in the text */ Number, Edit(Vec<Note>), Delete(Vec<i64>), Reach(i64, std::ops::Range<usize>),
    /// Takes back the last change to the marks, or does it again.
    Undo(bool),
    Save(Option<PathBuf>), Area(u32, Rect, Want), Peek(u32, Ref, u32, f32), PeekAt(u32, (u32, f32), f32),
    Ocr(Vec<u32>, String), Print { dc: isize, pages: Vec<u32>, name: String },
}
#[derive(Clone, PartialEq, Debug)]
pub struct Layout { pub w: f32, pub h: f32, pub em: f32, pub css: String }
pub enum Ev {
    Opened(Box<Info>), Locked(bool), Failed(String), Sizes(Vec<(f32, f32)>), Tile(Key, Bits), Page(u32, Arc<Page>),
    Hits(u32, Vec<Hit>, u32), Notes(Vec<Note>), Made(Vec<i64>), Dirty(bool), Redraw(Option<u32>), Copied(String, String), Speak(Vec<(u32, Vec<Rect>, String)>), Table(Vec<Vec<String>>), Picture(Vec<u8>),
    /// Why saving failed, and whether the marks are safe in the memory.
    Unsaved(String, bool),
    Peek(u32, Option<(u32, f32, Bits)>), Say(String), Number(Option<String>), Saved(Option<PathBuf>), Ocr(u32, u32),
    /// Saving made another file of it, with this fingerprint.
    Known(String),
    /// How many marks came back from the memory, and how many found no place.
    Back(usize, usize),
}

/// A document as the window sees it.
pub struct Handle { tx: Sender<Cmd>, pub want: Arc<Mutex<Vec<Key>>> }
impl Handle {
    pub fn send(&self, c: Cmd) { let _ = self.tx.send(c); }
    pub fn ask(&self, w: Vec<Key>) { let mut g = self.want.lock().unwrap(); if *g != w { *g = w; drop(g); self.send(Cmd::Wake); } }
}
impl Drop for Handle { fn drop(&mut self) { self.send(Cmd::Close); } }

/// Workers that still have something to finish. The program waits for them before it ends.
pub static ALIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn open(path: PathBuf, layout: Layout, memory: Option<Memory>, send: impl Fn(Ev) + Send + 'static) -> Handle {
    let (tx, rx) = channel();
    let want = Arc::new(Mutex::new(vec![]));
    let h = Handle { tx, want: want.clone() };
    std::thread::Builder::new().name("document".into()).stack_size(8 << 20).spawn(move || {
        // A document that breaks its reader must not close the others.
        let send = std::rc::Rc::new(send);
        let s = send.clone();
        ALIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || run(path, layout, memory, &*s, rx, want))).is_err() { send(Ev::Failed("This file is damaged and its reader stopped".into())); }
        ALIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }).expect("Windows can start a thread");
    h
}

// ---------------------------------------------------------------- MuPDF helpers

enum Any { Pdf(PdfDocument), Other(Document) }
impl std::ops::Deref for Any { type Target = Document; fn deref(&self) -> &Document { match self { Any::Pdf(d) => d, Any::Other(d) => d } } }

/// Fonts that a document names but does not contain, and scripts its fonts lack, come from Windows.
/// The list of Windows is read once: the search built into the crate reads every font file again for each name.
struct Fonts;
impl mupdf::font_loader::FontLoader for Fonts {
    fn load_font(&self, name: &str, h: mupdf::font_loader::FontHints) -> Option<mupdf::Font> {
        static LIST: std::sync::OnceLock<HashMap<FontKey, (PathBuf, i32)>> = std::sync::OnceLock::new();
        let list = LIST.get_or_init(|| {
            let mut m = HashMap::new();
            // "MS Gothic & MS UI Gothic (TrueType)" is one file with two fonts.
            for (n, f) in crate::sys::fonts() { for (i, n) in n.split(" (").next().unwrap_or("").split(" & ").enumerate() { m.entry(font_key(n)).or_insert((f.clone(), i as i32)); } }
            m
        });
        let k = font_key(name);
        let (bold, italic) = (k.1 || h.bold, k.2 || h.italic);
        let hit = list.get(&(k.0.clone(), bold, italic));
        let (f, i) = if h.needs_exact_metrics { hit? } else { hit.or_else(|| list.get(&(k.0.clone(), bold, false))).or_else(|| list.get(&(k.0, false, false)))? };
        mupdf::Font::from_bytes_with_index(name, *i, &std::fs::read(f).ok()?).ok()
    }
    fn load_fallback_font(&self, script: u32, _: u32, h: mupdf::font_loader::FontHints) -> Option<mupdf::Font> {
        let names: &[&str] = match script {
            6 => if h.bold { &["segoeuib.ttf"] } else { &["arabtype.ttf", "segoeui.ttf"] }, // Arabic
            5 => if h.bold { &["segoeuib.ttf"] } else { &["segoeui.ttf"] },
            19 => &["LeelawUI.ttf"], 24 => &["malgun.ttf"], 32 | 33 => &["YuGothR.ttc", "msyh.ttc"], 35 => &["msyh.ttc", "simsun.ttc", "YuGothR.ttc"],
            8..=18 => &["Nirmala.ttc", "Nirmala.ttf"],
            _ => &["segoeui.ttf", "seguisym.ttf"],
        };
        let dir = Path::new(&std::env::var_os("WINDIR")?).join("Fonts");
        names.iter().find_map(|n| mupdf::Font::from_bytes(n, &std::fs::read(dir.join(n)).ok()?).ok())
    }
    fn load_cjk_font(&self, _: &str, o: mupdf::CjkFontOrdering, serif: bool) -> Option<mupdf::Font> {
        use mupdf::CjkFontOrdering::*;
        let names: &[&str] = match (o, serif) { (AdobeGb, true) => &["SimSun", "Microsoft YaHei"], (AdobeGb, _) => &["Microsoft YaHei"], (AdobeCns, _) => &["Microsoft JhengHei", "Microsoft YaHei"], (AdobeJapan, true) => &["Yu Mincho", "Yu Gothic Regular"], (AdobeJapan, _) => &["Yu Gothic Regular", "MS Gothic"], (AdobeKorea, _) => &["Malgun Gothic"] };
        names.iter().find_map(|n| self.load_font(n, Default::default()))
    }
}
type FontKey = (String, bool, bool);
/// "ABCDEF+TimesNewRomanPS-BoldMT" and "Times New Roman Bold" are the same font.
fn font_key(n: &str) -> FontKey {
    let n = n.split_once('+').filter(|x| x.0.len() == 6).map_or(n, |x| x.1).to_lowercase();
    let (bold, italic) = (n.contains("bold"), n.contains("italic") || n.contains("oblique"));
    let mut k: String = n.replace("bold", "").replace("italic", "").replace("oblique", "").replace("regular", "").chars().filter(|c| c.is_alphanumeric()).collect();
    for end in ["mt", "ps"] { if let Some(x) = k.strip_suffix(end).filter(|x| x.len() > 3) { k = x.into(); } }
    (k, bold, italic)
}

/// MuPDF has one style sheet for all threads and frees the old one without a lock. So it is only written here, when it
/// changes, and every thread that may lay out text holds the lock for reading. One thread must not hold it twice.
static CSS: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());
type Reading = std::sync::RwLockReadGuard<'static, String>;
fn reading() -> Reading { CSS.read().unwrap_or_else(|x| x.into_inner()) }

fn load(path: &Path) -> Res<Any> {
    static FONTS: std::sync::Once = std::sync::Once::new();
    FONTS.call_once(|| mupdf::font_loader::set_font_loader(Fonts));
    let d = match formats::load(path)? { Source::File => Document::open(path.to_string_lossy().as_ref()), Source::Bytes(b, kind) => Document::from_bytes(&b, kind) }.map_err(clean)?;
    if d.is_pdf() { return Ok(Any::Pdf(PdfDocument::try_from(d).map_err(clean)?)); }
    Ok(Any::Other(d))
}
fn clean(x: mupdf::Error) -> String { let s = x.to_string(); format!("The file could not be read: {}", s.rsplit(": ").next().unwrap_or(&s)) }
/// The words of the libraries for a file that was cut short.
fn plain(x: String) -> String { if ["central directory", "EOCD", "no objects found", "header CRC", "BadSignature", "bad magic"].iter().any(|w| x.contains(w)) { "This file is incomplete or damaged. Try to download or copy it again.".into() } else { x } }
fn apply(d: &mut Any, l: &Layout) -> Res<()> {
    let Any::Other(d) = d else { return Ok(()) };
    if !d.is_reflowable().unwrap_or(false) { return Ok(()); }
    if *reading() != l.css {
        let mut now = CSS.write().unwrap_or_else(|x| x.into_inner());
        let _ = mupdf::Context::get().set_user_css(&l.css);
        now.clone_from(&l.css);
    }
    let _css = reading();
    d.layout(l.w, l.h, l.em).map_err(clean)
}
fn read_page(d: &Document, n: u32) -> Res<Page> {
    let p = d.load_page(n as i32).map_err(clean)?;
    let b = p.bounds().map_err(clean)?;
    let t = p.to_text_page(TextPageFlags::empty()).map_err(clean)?;
    let mut text = PageText::default();
    for (i, bl) in t.blocks().enumerate() {
        for l in bl.lines() {
            text.push_line(i as u32, l.chars().filter_map(|c| {
                let q = c.quad();
                let (x0, x1) = (q.ul.x.min(q.ll.x).min(q.ur.x).min(q.lr.x), q.ul.x.max(q.ll.x).max(q.ur.x).max(q.lr.x));
                let (y0, y1) = (q.ul.y.min(q.ur.y).min(q.ll.y).min(q.lr.y), q.ll.y.max(q.lr.y).max(q.ul.y).max(q.ur.y));
                Some(Ch { c: c.char().filter(|c| !c.is_control())?, r: Rect::new(x0 - b.x0, y0 - b.y0, x1 - x0, y1 - y0), size: c.size() })
            }).collect::<Vec<_>>());
        }
    }
    let links = p.links().map(|l| l.filter_map(|l| {
        let r = Rect::new(l.bounds.x0 - b.x0, l.bounds.y0 - b.y0, l.bounds.width(), l.bounds.height());
        let to = match l.dest { Some(d) => Goto::Page(d.loc.page_number, top(&d.kind)), None if l.uri.contains(':') => Goto::Web(l.uri), None => return None };
        Some((r, to))
    }).collect()).unwrap_or_default();
    Ok(Page { text, links, ocr: false })
}
fn top(k: &mupdf::DestinationKind) -> f32 { use mupdf::DestinationKind::*; match k { XYZ { top, .. } | FitH { top } | FitBH { top } => top.unwrap_or(0.0), FitR { top, .. } => *top, _ => 0.0 } }
fn heads(o: &[mupdf::Outline], depth: u8, out: &mut Vec<Head>) {
    for h in o {
        if out.len() > 20_000 { return; }
        if let Some(d) = &h.dest { out.push(Head { title: h.title.split_whitespace().collect::<Vec<_>>().join(" "), page: d.loc.page_number, y: top(&d.kind), depth }); }
        heads(&h.down, (depth + 1).min(12), out);
    }
}

/// The matrix, and the whole size in pixels, of a page at a scale and quarter turns.
fn frame(size: (f32, f32), scale: f32, rot: u8) -> (Matrix, i32, i32) {
    let (w, h) = (size.0 * scale, size.1 * scale);
    let (m, w, h) = match rot % 4 {
        0 => (Matrix::new(scale, 0.0, 0.0, scale, 0.0, 0.0), w, h),
        1 => (Matrix::new(0.0, scale, -scale, 0.0, h, 0.0), h, w),
        2 => (Matrix::new(-scale, 0.0, 0.0, -scale, w, h), w, h),
        _ => (Matrix::new(0.0, -scale, scale, 0.0, 0.0, w), h, w),
    };
    (m, (w.round() as i32).max(1), (h.round() as i32).max(1))
}
/// Tiles across and down for a page of this many pixels.
pub fn tiles(w: i32, h: i32) -> (u16, u16) { if w as i64 * h as i64 <= WHOLE { (1, 1) } else { (((w + TILE - 1) / TILE) as u16, ((h + TILE - 1) / TILE) as u16) } }

/// Paper colours: 1 warm, 2 dark, 3 dark green for long reading at night.
fn toned(px: &mut [u32], tone: u8) {
    let mul = |a: u32, b: u32| (a * b + 127) / 255;
    for p in px {
        let (r, g, b) = (*p >> 16 & 255, *p >> 8 & 255, *p & 255);
        let (r, g, b) = match tone {
            1 => (mul(r, 0xfb), mul(g, 0xf3), mul(b, 0xe0)),
            // Light becomes dark while every hue stays itself. Black text ends at a soft white, paper at a soft black.
            2 | 3 => { let k = 255 - r.max(g).max(b) as i32 - r.min(g).min(b) as i32; let f = |c: u32, low: i32| (low + (c as i32 + k).clamp(0, 255) * (226 - low) / 255) as u32; if tone == 2 { (f(r, 24), f(g, 27), f(b, 32)) } else { (f(r, 16), f(g, 30), f(b, 26)) } }
            _ => return,
        };
        *p = 0xff00_0000 | r << 16 | g << 8 | b;
    }
}
fn draw(list: &DisplayList, origin: (f32, f32), size: (f32, f32), scale: f32, rot: u8, area: Option<(i32, i32, i32, i32)>) -> Res<Bits> {
    let (m, w, h) = frame(size, scale, rot);
    let (x, y, w, h) = area.map_or((0, 0, w, h), |a| (a.0, a.1, a.2.min(w - a.0).max(1), a.3.min(h - a.1).max(1)));
    // The page may not start at zero.
    let mut ctm = Matrix::new_translate(-origin.0, -origin.1);
    ctm.concat(m);
    let r = IRect { x0: x, y0: y, x1: x + w, y1: y + h };
    let mut pm = Pixmap::new_with_rect(&Colorspace::device_bgr(), r, true).map_err(clean)?;
    pm.clear_with(255).map_err(clean)?;
    {
        let dev = Device::from_pixmap(&pm).map_err(clean)?;
        // A page with one broken part is still shown.
        let _ = list.run(&dev, &ctm, mupdf::Rect { x0: r.x0 as f32, y0: r.y0 as f32, x1: r.x1 as f32, y1: r.y1 as f32 });
    }
    let (stride, s) = (pm.stride() as usize, pm.samples());
    let px = (0..h as usize).flat_map(|j| s[j * stride..j * stride + w as usize * 4].chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 255]))).collect();
    Ok(Bits { w: w as usize, h: h as usize, px })
}

// ---------------------------------------------------------------- the worker

struct Search { id: u32, q: String, whole: bool, start: u32, done: u32 }
struct Printing { dc: isize, pages: VecDeque<u32> }
/// A mark before and after a change.
type Step = (Option<Note>, Option<Note>);
struct Job<'a> {
    path: PathBuf, doc: Any, origin: HashMap<u32, (f32, f32)>, sizes: Vec<(f32, f32)>, lists: VecDeque<(u32, DisplayList)>, pages: HashMap<u32, Arc<Page>>, held: usize, order: VecDeque<u32>,
    send: &'a dyn Fn(Ev), layout: Layout, reflow: bool, picture: bool, stamp: Option<(SystemTime, u64)>, password: String, store: Option<Memory>, dirty: bool,
    /// `back` are the marks in the memory until the PDF was read, `bring` those that the PDF lacks, `brought` those put in, `loose` those without a place.
    hash: String, words: String, known: bool, back: Vec<Note>, bring: Vec<Note>, brought: Vec<Step>, loose: Vec<Note>,
    notes: Vec<Note>, next: i64, scan: Option<u32>, size_from: Option<u32>, search: Option<Search>, print: Option<Printing>, ocr: Option<(VecDeque<u32>, u32, String)>, lost: Vec<Note>, done: Vec<Vec<Step>>, undone: Vec<Vec<Step>>, moved: bool,
}
fn stamp(p: &Path) -> Option<(SystemTime, u64)> { let m = std::fs::metadata(p).ok()?; Some((m.modified().ok()?, m.len())) }

fn run(path: PathBuf, layout: Layout, store: Option<Memory>, send: &dyn Fn(Ev), rx: Receiver<Cmd>, want: Arc<Mutex<Vec<Key>>>) {
    let stamp0 = stamp(&path);
    // Web pages are laid out while they open.
    let first = { let _css = reading(); load(&path) };
    let mut doc = match first { Ok(d) => d, Err(x) => return send(Ev::Failed(plain(x))) };
    let mut password = String::new();
    let mut layout = layout;
    if doc.needs_password().unwrap_or(false) {
        send(Ev::Locked(false));
        loop {
            match rx.recv() {
                Ok(Cmd::Password(p)) => { let ok = match &mut doc { Any::Pdf(d) => d.authenticate(&p), Any::Other(d) => d.authenticate(&p) }; if ok.unwrap_or(false) { password = p; break; } send(Ev::Locked(true)); }
                Ok(Cmd::Layout(l, _)) => layout = l,
                Ok(Cmd::Close) | Err(_) => return,
                _ => {}
            }
        }
    }
    let picture = formats::is_picture(&formats::ext_of(&path));
    let hash = crate::sys::fingerprint(&path).unwrap_or_default();
    let mut j = Job { path, doc, origin: HashMap::new(), sizes: vec![], lists: VecDeque::new(), pages: HashMap::new(), held: 0, order: VecDeque::new(), send, layout, reflow: false, picture, stamp: stamp0, password, store, dirty: false, hash: String::new(), words: String::new(), known: false, back: vec![], bring: vec![], brought: vec![], loose: vec![], notes: vec![], done: vec![], undone: vec![], moved: false, next: 1, scan: None, size_from: None, search: None, print: None, ocr: None, lost: vec![] };
    if let Err(x) = j.begin(hash) { return send(Ev::Failed(x)); }
    let mut watch = false;
    loop {
        // Everything asked, then one piece of work, most urgent first.
        loop {
            match rx.try_recv() { Ok(Cmd::Close) | Err(TryRecvError::Disconnected) => { j.stop(); return; } Ok(Cmd::Watch(w)) => watch = w, Ok(c) => j.command(c), Err(TryRecvError::Empty) => break }
        }
        let next = { let mut w = want.lock().unwrap(); if w.is_empty() { None } else { Some(w.remove(0)) } };
        if let Some(k) = next { let _css = reading(); if let Some(b) = j.tile(&k) { send(Ev::Tile(k, b)); } slim(); continue; }
        if { let _css = reading(); j.background() } { continue; }
        let c = if watch { rx.recv_timeout(Duration::from_secs(2)) } else { rx.recv().map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected) };
        match c {
            Ok(Cmd::Close) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => { j.stop(); return; }
            Ok(Cmd::Watch(w)) => watch = w,
            Ok(c) => j.command(c),
            Err(_) => j.look(),
        }
    }
}

impl Job<'_> {
    fn is_pdf(&self) -> bool { matches!(self.doc, Any::Pdf(_)) && self.own() }
    /// Marks go into the file itself only when the file is a PDF, not when it was turned into one.
    fn own(&self) -> bool { matches!(formats::ext_of(&self.path).as_str(), "pdf" | "ai") }
    fn begin(&mut self, hash: String) -> Res<()> {
        apply(&mut self.doc, &self.layout)?;
        let _css = reading();
        self.reflow = self.doc.is_reflowable().unwrap_or(false);
        let n = self.count()?;
        let meta = |m| self.doc.metadata(m).unwrap_or_default().trim().to_string();
        let (title, author, year) = (meta(MetadataName::Title), meta(MetadataName::Author), meta(MetadataName::CreationDate).trim_start_matches("D:").chars().take(4).filter(char::is_ascii_digit).collect());
        let mut o = vec![];
        heads(&self.doc.outlines().unwrap_or_default(), 0, &mut o);
        let labels = match &self.doc { Any::Pdf(d) if self.own() => (0..n as usize).map(|i| d.page_label(i).unwrap_or_default()).collect(), _ => vec![] };
        let labels: Vec<String> = if labels.iter().enumerate().all(|(i, l): (usize, &String)| l.is_empty() || *l == (i + 1).to_string()) { vec![] } else { labels };
        self.measure()?;
        (self.hash, self.words) = (hash.clone(), self.fingerprint());
        let rec = self.store.as_ref().and_then(|m| m.load(&hash, &self.words)).unwrap_or_default();
        self.known = rec.ids.contains(&hash);
        self.loose = rec.loose.clone();
        self.next = rec.notes.iter().chain(&rec.loose).map(|n| n.id).max().unwrap_or(0) + 1;
        (self.back, self.bring, self.brought) = (vec![], vec![], vec![]);
        let notes = rec.notes.clone();
        let info = Info { title, author, year, sizes: self.sizes.clone(), outline: o, labels, reflow: self.reflow, pdf: self.is_pdf(), picture: self.picture, hash, words: self.words.clone(), rec, at: None };
        (self.send)(Ev::Opened(Box::new(info)));
        if self.is_pdf() { (self.scan, self.back) = (Some(0), notes); } else {
            // The colour says what a mark means, because the list of colours may be another one now.
            self.notes = notes.into_iter().map(|n| { let Some(c) = n.ink else { return n }; let kind = kind_of_ink(c); Note { kind, ink: (kind == OTHER).then_some(c), ..n } }).collect();
            self.place_notes();
        }
        Ok(())
    }
    /// Knows a document by its text when its bytes are others: downloaded again, or saved by another program.
    /// Letters and digits only, because the lines of a book break elsewhere in another window.
    fn fingerprint(&mut self) -> String {
        const ENOUGH: usize = 2000;
        if self.picture { return String::new(); }
        let (n, flows) = (self.sizes.len() as u32, self.reflow);
        let mut letters = |i| self.page(i).text.string(&(0..usize::MAX)).chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let mut t = String::new();
        let mut count = 0;
        for i in 0..n.min(if flows { 40 } else { 8 }) { let p = letters(i); count += p.chars().count(); t += &p; if count >= ENOUGH { break; } }
        let mut t: String = t.chars().take(ENOUGH).collect();
        // Forms and reports begin alike, so fixed pages also count, and the last one is read.
        if !flows { t += &format!("|{n}|{}", letters(n - 1)); }
        if count >= 200 { return crate::sys::digest(t.as_bytes()).unwrap_or_default(); }
        // A scan has no text, but most PDF files carry a number that stays when they are saved again.
        let Any::Pdf(d) = &self.doc else { return String::new() };
        let id = d.trailer().ok().and_then(|t| t.get_dict("ID").ok().flatten()).and_then(|a| a.get_array(0).ok().flatten()).and_then(|x| x.as_bytes().ok()).filter(|b| b.len() >= 8);
        id.and_then(|b| crate::sys::digest(&[&b[..], &n.to_le_bytes()].concat())).unwrap_or_default()
    }
    fn count(&self) -> Res<u32> { match self.doc.page_count().map_err(clean)? { n if n > 0 => Ok(n as u32), _ => Err("This document has no pages".into()) } }
    /// The first page gives its size to all, so a long document opens at once. The others are measured after that.
    fn measure(&mut self) -> Res<()> {
        let n = self.count()?;
        self.sizes.clear();
        self.origin.clear();
        let first = self.size(0)?;
        self.sizes = vec![first; n as usize];
        self.size_from = (!self.reflow && n > 1).then_some(1);
        Ok(())
    }
    fn size(&mut self, n: u32) -> Res<(f32, f32)> {
        let b = self.doc.load_page(n as i32).and_then(|p| p.bounds()).map_err(clean)?;
        self.origin.insert(n, (b.x0, b.y0));
        Ok((b.width().clamp(1.0, 20_000.0), b.height().clamp(1.0, 20_000.0)))
    }
    fn stop(&mut self) { if let Some(p) = self.print.take() { unsafe { use windows::Win32::{Graphics::Gdi::*, Storage::Xps::*}; let dc = HDC(p.dc as _); AbortDoc(dc); let _ = DeleteDC(dc); } } }

    fn list(&mut self, n: u32) -> Res<()> {
        if let Some(i) = self.lists.iter().position(|l| l.0 == n) { let l = self.lists.remove(i).unwrap(); self.lists.push_back(l); return Ok(()); }
        let p = self.doc.load_page(n as i32).map_err(clean)?;
        let b = p.bounds().map_err(clean)?;
        self.origin.insert(n, (b.x0, b.y0));
        let l = p.to_display_list(true).map_err(clean)?;
        if self.lists.len() >= 4 { self.lists.pop_front(); }
        self.lists.push_back((n, l));
        Ok(())
    }
    fn tile(&mut self, k: &Key) -> Option<Bits> {
        let size = *self.sizes.get(k.page as usize)?;
        let (_, w, h) = frame(size, k.scale as f32 / 1000.0, k.rot);
        let area = if tiles(w, h) == (1, 1) { None } else { Some((k.tx as i32 * TILE, k.ty as i32 * TILE, TILE, TILE)) };
        let mut b = match self.list(k.page) {
            Ok(()) => { let l = self.lists.back()?; draw(&l.1, self.origin[&k.page], size, k.scale as f32 / 1000.0, k.rot, area).ok()? }
            // A page that cannot be read stays white instead of being asked for again and again.
            Err(_) => { let (w, h) = area.map_or((w, h), |a| (TILE.min(w - a.0), TILE.min(h - a.1))); Bits { w: w as usize, h: h as usize, px: vec![!0; (w * h) as usize] } }
        };
        if !self.picture { toned(&mut b.px, k.tone); }
        Some(b)
    }
    fn page(&mut self, n: u32) -> Arc<Page> {
        if let Some(p) = self.pages.get(&n) { return p.clone(); }
        let p = Arc::new(read_page(&self.doc, n).unwrap_or_default());
        self.keep(n, p.clone());
        p
    }
    /// The first words of a page, to find it again when the letters change.
    fn opening(&mut self, n: u32) -> String { let p = self.page(n); p.text.string(&(0..p.text.ch.len().min(32))).replace('\n', " ") }
    /// The page with these words that is closest to a guess.
    fn nearest(&mut self, words: &str, guess: u32) -> Option<u32> {
        if words.trim().len() < 8 { return None; }
        let n = self.sizes.len() as u32;
        let g = guess.min(n.saturating_sub(1));
        // shortcut: 60 pages each way (about 0.1 s), use the bookmarks of MuPDF if books with very uneven pages lose their place.
        (0..=60).flat_map(|d| [g.checked_add(d), g.checked_sub(d)]).flatten().filter(|p| *p < n).find(|p| { let t = self.page(*p); !t.text.find(words, false, 1).is_empty() })
    }
    /// Keeps the text of the last pages, up to about 8 MB.
    fn keep(&mut self, n: u32, p: Arc<Page>) {
        self.held += p.text.ch.len();
        self.order.push_back(n);
        if let Some(old) = self.pages.insert(n, p) { self.held -= old.text.ch.len(); }
        while self.held > 330_000 && self.order.len() > 4 { if let Some(o) = self.order.pop_front() && o != n && self.pages.get(&o).is_some_and(|p| !p.ocr) && let Some(p) = self.pages.remove(&o) { self.held -= p.text.ch.len(); } }
    }

    /// One step of the long jobs. False when nothing is left.
    fn background(&mut self) -> bool {
        if let Some(p) = &mut self.print {
            let Some(n) = p.pages.pop_front() else {
                unsafe { use windows::Win32::{Graphics::Gdi::*, Storage::Xps::*}; let dc = HDC(p.dc as _); EndDoc(dc); let _ = DeleteDC(dc); }
                self.print = None;
                (self.send)(Ev::Say("Sent to the printer".into()));
                return true;
            };
            let dc = p.dc;
            if let Err(x) = self.print_page(dc, n) { self.stop(); (self.send)(Ev::Say(x)); }
            return true;
        }
        if let Some(s) = &self.search {
            let (id, q, whole, done, total) = (s.id, s.q.clone(), s.whole, s.done, self.sizes.len() as u32);
            if done >= total { self.search = None; return true; }
            let n = (s.start + done) % total;
            let p = self.page(n);
            let hits = p.text.find(&q, whole, 500).into_iter().map(|g| { let (line, mark) = p.text.context(&g); Hit { page: n, boxes: p.text.boxes(&g), line, mark } }).collect();
            if let Some(s) = &mut self.search { s.done += 1; }
            (self.send)(Ev::Hits(id, hits, done + 1));
            return true;
        }
        if let Some(from) = self.size_from {
            let n = self.sizes.len() as u32;
            let mut changed = false;
            for i in from..(from + 24).min(n) { if let Ok(s) = self.size(i) && s != self.sizes[i as usize] { self.sizes[i as usize] = s; changed = true; } }
            self.size_from = (from + 24 < n).then_some(from + 24);
            // Told in larger steps, because each one moves the pages below.
            if changed && (self.size_from.is_none() || from / 24 % 8 == 0) || self.size_from.is_none() { (self.send)(Ev::Sizes(self.sizes.clone())); }
            return true;
        }
        if let Some((list, total, lang)) = &mut self.ocr {
            let (Some(n), total, lang) = (list.pop_front(), *total, lang.clone()) else { self.ocr = None; return true; };
            let left = list.len() as u32;
            match self.recognise(n, &lang) { Ok(p) => (self.send)(Ev::Page(n, p)), Err(x) => { self.ocr = None; (self.send)(Ev::Say(x)); return true; } }
            (self.send)(Ev::Ocr(total - left, total));
            return true;
        }
        if self.compare_more() { return true; }
        if let Some(mut x) = self.lost.pop() {
            self.seek(&mut x);
            if let Some(n) = self.notes.iter_mut().find(|n| n.id == x.id) { *n = x; }
            if self.lost.is_empty() { self.tell_notes(); }
            return true;
        }
        false
    }
    /// One piece of comparing the marks in the file with those in the memory. False when it is done.
    fn compare_more(&mut self) -> bool {
        if let Some(n) = self.scan {
            let was = self.notes.len();
            for i in n..(n + 8).min(self.sizes.len() as u32) {
                let mut v = self.read_notes(i);
                // A mark made before this scan came to its page is in the list already.
                v.retain(|x| !self.notes.iter().any(|n| n.page == i && n.style == x.style && n.text == x.text && near(&n.boxes, &x.boxes)));
                for x in &mut v { x.id = self.next; self.next += 1; }
                self.notes.append(&mut v);
            }
            self.scan = (n + 8 < self.sizes.len() as u32).then_some(n + 8);
            if self.notes.len() > was { self.tell_notes(); }
            if self.scan.is_none() { self.compare(); }
            return true;
        }
        if let Some(x) = self.bring.pop() {
            let mut n = Note { ink: x.ink.or(Some(ink_for(x.kind, x.style))), ..x.clone() };
            if n.boxes.is_empty() { self.seek(&mut n); }
            let n = Some(n).filter(|n| !n.boxes.is_empty() && n.page < self.sizes.len() as u32);
            if n.is_some() && self.step(&None, &n).is_ok() { self.brought.push((None, n)); } else { self.loose.push(x); }
            if self.bring.is_empty() { self.settle(true); }
            return true;
        }
        false
    }
    /// The text moved because the letters or the window changed, or this is another edition, so the note looks for its words again.
    fn seek(&mut self, x: &mut Note) {
        let total = self.sizes.len() as u32;
        let guess = if x.at > 0.0 { (x.at * total as f32) as u32 } else { x.page.min(total - 1) };
        let quote = x.quote.replace('\n', " ");
        let head: String = quote.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
        for whole in [true, false] {
            let q = if whole { &quote } else { &head };
            for n in around(guess, total) {
                let p = self.page(n);
                let found = p.text.find(q, false, 50);
                let best = found.iter().find(|g| text::fold_str(&p.text.string(&(g.start.saturating_sub(40)..g.start))).trim_end().ends_with(text::fold_str(&x.before).trim())).or(found.first());
                if let Some(g) = best { (x.page, x.boxes) = (n, p.text.boxes(g).iter().map(|r| (r.x, r.y, r.w, r.h)).collect()); break; }
            }
            if !x.boxes.is_empty() { break; }
        }
        if x.boxes.is_empty() { x.page = guess.min(total - 1); }
    }

    fn command(&mut self, c: Cmd) {
        let mut _css = Some(reading());
        match c {
            Cmd::Text(n) => { if n < self.sizes.len() as u32 { let p = self.page(n); (self.send)(Ev::Page(n, p)); } }
            Cmd::Layout(l, at) => if l != self.layout {
                self.layout = l;
                if !self.reflow { return; }
                let was = self.sizes.len().max(1);
                let words = self.opening(at);
                _css = None;
                if let Err(x) = apply(&mut self.doc, &self.layout) { return (self.send)(Ev::Say(x)); }
                _css = Some(reading());
                self.forget();
                if self.measure().is_err() { return; }
                let mut o = vec![];
                heads(&self.doc.outlines().unwrap_or_default(), 0, &mut o);
                let info = Info { sizes: self.sizes.clone(), outline: o, reflow: true, at: self.nearest(&words, (at as usize * self.sizes.len() / was) as u32), ..Default::default() };
                (self.send)(Ev::Opened(Box::new(info)));
                self.place_notes();
            },
            Cmd::Search(id, q, whole, start) => self.search = Some(Search { id, q, whole, start: start.min(self.sizes.len() as u32 - 1), done: 0 }),
            Cmd::StopSearch => self.search = None,
            Cmd::Copy(a, b) => {
                let (t, first) = self.range(a, b);
                (self.send)(Ev::Copied(t, first));
            }
            Cmd::Speak(from) => {
                let mut out = vec![];
                for n in from.0..self.sizes.len() as u32 {
                    let p = self.page(n);
                    out.extend(p.text.sentences(if n == from.0 { from.1 } else { 0 }).into_iter().map(|g| (n, p.text.boxes(&g), p.text.string(&g).replace('\n', " "))));
                    if out.len() >= 12 || n > from.0 + 30 { break; }
                }
                (self.send)(Ev::Speak(out));
            }
            Cmd::Mark(a, b, kind, style) => {
                let total = self.sizes.len() as f32;
                let mut all = vec![];
                for n in a.0..=b.0.min(self.sizes.len() as u32 - 1) {
                    let p = self.page(n);
                    let g = (if n == a.0 { a.1 } else { 0 })..(if n == b.0 { b.1 } else { p.text.ch.len() }).min(p.text.ch.len());
                    if g.start >= g.end { continue; }
                    let new = placed(Note { page: n, kind, style, at: (n as f32 + 0.5) / total, ..Note::default() }, &p, &g);
                    if new.boxes.is_empty() { continue; }
                    // The same words marked again only change their colour.
                    if let Some(o) = self.notes.iter().find(|o| o.page == n && o.style != STICKY && near(&o.boxes, &new.boxes)).cloned() { all.push((Some(o.clone()), Some(Note { kind, style, ink: None, ..o }))); continue; }
                    all.push((None, Some(Note { id: self.next, ..new })));
                    self.next += 1;
                }
                let ids = all.iter().filter_map(|x| x.1.as_ref().map(|n| n.id)).collect();
                self.change(all);
                (self.send)(Ev::Made(ids));
            }
            Cmd::Put(n, (x, y), kind, text) => {
                let Some(s) = self.sizes.get(n as usize).copied() else { return };
                let new = Note { id: self.next, page: n, kind, text, style: STICKY, at: (n as f32 + 0.5) / self.sizes.len() as f32, ..Note::default() };
                let new = if self.reflow {
                    // The words from the pointer to the end of the line hold the place.
                    let p = self.page(n);
                    let Some(i) = p.text.caret(x, y) else { return (self.send)(Ev::Say("There is no text here to hold the note".into())) };
                    let i = i.min(p.text.ch.len() - 1);
                    let end = p.text.lines[p.text.line_of(i)].at.end;
                    let mut g = p.text.word(i).start..end;
                    if g.len() < 12 { g = p.text.lines[p.text.line_of(i)].at.clone(); }
                    placed(new, &p, &g)
                } else { Note { boxes: vec![((x - SIGN / 2.0).clamp(0.0, (s.0 - SIGN).max(0.0)), (y - SIGN / 2.0).clamp(0.0, (s.1 - SIGN).max(0.0)), SIGN, SIGN)], ..new } };
                self.next += 1;
                let id = new.id;
                self.change(vec![(None, Some(new))]);
                (self.send)(Ev::Made(vec![id]));
            }
            Cmd::Number => {
                let n = self.sizes.len() as u32;
                let mut text = |r: &mut dyn Iterator<Item = u32>| r.map(|i| self.page(i).text.string(&(0..usize::MAX))).collect::<Vec<_>>().join("\n");
                let start = text(&mut (0..n.min(2)));
                // The page with the ISBN of a book is among the first, or it is the last.
                let more = text(&mut (0..n.min(10)).chain(n.saturating_sub(2).max(n.min(10))..n));
                (self.send)(Ev::Number(crate::cite::number(&start, &more)));
            }
            Cmd::Edit(l) => { let all = l.into_iter().filter_map(|n| Some((Some(self.notes.iter().find(|x| x.id == n.id)?.clone()), Some(n)))).collect(); self.change(all); }
            Cmd::Delete(l) => { let all = self.notes.iter().filter(|n| l.contains(&n.id)).map(|n| (Some(n.clone()), None)).collect(); self.change(all); }
            Cmd::Reach(id, g) => {
                let Some(o) = self.notes.iter().find(|n| n.id == id && n.style != STICKY).cloned() else { return };
                let p = self.page(o.page);
                let new = placed(o.clone(), &p, &(g.start..g.end.min(p.text.ch.len())));
                if !new.boxes.is_empty() && new.boxes != o.boxes { self.change(vec![(Some(o), Some(new))]); }
            }
            Cmd::Undo(again) => {
                let Some(mut g) = (if again { self.undone.pop() } else { self.done.pop() }) else { return (self.send)(Ev::Say(if again { "There is nothing to do again" } else { "There is nothing to undo" }.into())) };
                if !again { g.reverse(); }
                g.retain(|(a, b)| { let r = if again { self.step(a, b) } else { self.step(b, a) }; if let Err(x) = &r { (self.send)(Ev::Say(x.clone())); } r.is_ok() });
                // The letters changed since then, so these marks look for their words again.
                if self.moved { self.lost.extend(g.iter().filter_map(|x| if again { x.1.clone() } else { x.0.clone() }).map(|n| Note { boxes: vec![], ..n })); }
                if !again { g.reverse(); }
                if !g.is_empty() { if again { self.done.push(g); } else { self.undone.push(g); } }
                self.notes_changed();
            }
            Cmd::Save(to) => match self.save(to.clone()) { Ok(()) => { self.saved(to.as_deref()); (self.send)(Ev::Saved(to)) } Err(x) => { let safe = self.is_pdf() && self.settled() && self.memorise(); (self.send)(Ev::Unsaved(x, safe)) } },
            Cmd::Area(n, r, w) => {
                let p = self.page(n);
                match w {
                    Want::Text => { let t = p.text.inside(&r); let s = t.string(&(0..t.ch.len())); (self.send)(if s.is_empty() { Ev::Say("There is no text in this area. Recognise the text of the page first".into()) } else { Ev::Copied(s, String::new()) }); }
                    Want::Table => { let t = p.text.inside(&r).table(); (self.send)(if t.is_empty() { Ev::Say("There is no text in this area. Recognise the text of the page first".into()) } else { Ev::Table(t) }); }
                    Want::Picture => { let b = self.crop(n, r, 3.0).and_then(|b| crate::sys::png_of(&b.px, b.w as u32, b.h as u32)); (self.send)(match b { Ok(b) => Ev::Picture(b), Err(x) => Ev::Say(x) }); }
                }
            }
            Cmd::Peek(id, r, from, scale) => {
                let n = self.sizes.len() as u32;
                let order: Vec<u32> = match &r {
                    // The list of references is near the end, a note below its text or at the end, a figure close by.
                    Ref::Number(_) | Ref::Author(..) => (0..n).rev().collect(),
                    Ref::Foot(_) => std::iter::once(from).chain((from + 1..n.min(from + 3)).chain((from + 3..n).rev())).collect(),
                    Ref::Item(..) => around(from, n).collect(),
                };
                let t = std::time::Instant::now();
                let mut got = None;
                for p in order { if let Some(x) = text::locate(&self.page(p).text, &r) { got = Some((p, x)); break; } if t.elapsed() > Duration::from_secs(2) { break; } }
                let out = got.and_then(|(p, x)| { let r = Rect::new(x.x - 8.0, x.y - 6.0, x.w + 16.0, x.h + 12.0); Some((p, x.y, self.crop(p, r, scale).ok()?)) });
                (self.send)(Ev::Peek(id, out));
            }
            Cmd::PeekAt(id, (p, y), scale) => {
                let Some(s) = self.sizes.get(p as usize).copied() else { return };
                // Without a height the link means the page, so its top is shown.
                let page = self.page(p);
                let x = page.text.lines.iter().filter(|l| l.r.bottom() > y && l.r.y < y + 150.0).map(|l| l.r).reduce(text::union).unwrap_or(Rect::new(20.0, y, s.0 - 40.0, 150.0));
                let b = self.crop(p, Rect::new(x.x - 8.0, y - 4.0, x.w + 16.0, 154.0), scale).ok();
                (self.send)(Ev::Peek(id, b.map(|b| (p, y, b))));
            }
            Cmd::Ocr(list, lang) => {
                let list: VecDeque<u32> = list.into_iter().filter(|n| *n < self.sizes.len() as u32).collect();
                self.ocr = Some((list.clone(), list.len() as u32, lang));
            }
            Cmd::Print { dc, pages, name } => {
                use windows::Win32::{Graphics::Gdi::*, Storage::Xps::*};
                let t = crate::sys::wide(&name);
                let d = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: windows::core::PCWSTR(t.as_ptr()), #[cfg(test)] lpszOutput: windows::core::PCWSTR(tests::PRINT_TO.as_ptr()), ..Default::default() };
                unsafe {
                    if self.print.is_some() || StartDocW(HDC(dc as _), &d) <= 0 { let _ = DeleteDC(HDC(dc as _)); return (self.send)(Ev::Say("The printer did not accept the document".into())); }
                }
                self.print = Some(Printing { dc, pages: pages.into() });
            }
            Cmd::Wake | Cmd::Close | Cmd::Password(_) | Cmd::Watch(_) => {}
        }
    }
    fn range(&mut self, a: (u32, usize), b: (u32, usize)) -> (String, String) {
        let mut out = String::new();
        for n in a.0..=b.0.min(self.sizes.len() as u32 - 1) {
            let p = self.page(n);
            let t = p.text.string(&(if n == a.0 { a.1 } else { 0 }..if n == b.0 { b.1 } else { usize::MAX }));
            if out.is_empty() { out = t; } else if !t.is_empty() {
                // A sentence that runs over the page continues on the same line.
                if out.ends_with('-') && t.starts_with(char::is_lowercase) { out.pop(); } else { out.push(if out.ends_with(['.', '!', '?', '؟', ':']) { '\n' } else { ' ' }); }
                out += &t;
            }
        }
        (out, String::new())
    }
    fn crop(&mut self, n: u32, r: Rect, scale: f32) -> Res<Bits> {
        let s = *self.sizes.get(n as usize).ok_or("This page does not exist")?;
        let (x, y) = (r.x.clamp(0.0, s.0 - 1.0), r.y.clamp(0.0, s.1 - 1.0));
        let (w, h) = ((r.right().min(s.0) - x).max(1.0), (r.bottom().min(s.1) - y).max(1.0));
        let scale = scale.min((WHOLE as f32 / (w * h)).sqrt());
        self.list(n)?;
        draw(&self.lists.back().unwrap().1, self.origin[&n], s, scale, 0, Some(((x * scale) as i32, (y * scale) as i32, (w * scale).ceil() as i32, (h * scale).ceil() as i32)))
    }
    fn recognise(&mut self, n: u32, lang: &str) -> Res<Arc<Page>> {
        let s = self.sizes[n as usize];
        let k = (3400.0 / s.0.max(s.1)).min(4.0);
        let b = self.crop(n, Rect::new(0.0, 0.0, s.0, s.1), k)?;
        let k = b.w as f32 / s.0;
        let words = crate::sys::ocr(&crate::sys::png_of(&b.px, b.w as u32, b.h as u32)?, lang)?;
        let mut t = PageText::default();
        let (mut block, mut last): (u32, Option<Rect>) = (0, None);
        for l in words {
            let Some(r) = l.iter().map(|w| w.1).reduce(text::union) else { continue };
            // A larger gap, or a jump back up to the next column, starts a paragraph.
            if last.is_some_and(|p| r.y - p.bottom() > 0.9 * p.h || r.y < p.y) { block += 1; }
            last = Some(r);
            let mut cs: Vec<Ch> = vec![];
            for (i, (w, q)) in l.iter().enumerate() {
                let q = q.scale(1.0 / k);
                if i > 0 { let p = cs.last().unwrap().r; let (a, b) = if q.x >= p.x { (p.right(), q.x) } else { (q.right(), p.x) }; cs.push(Ch { c: ' ', r: Rect::new(a, q.y, (b - a).max(0.0), q.h), size: q.h }); }
                let m = w.chars().count().max(1) as f32;
                let rtl = text::is_rtl(w);
                cs.extend(w.chars().enumerate().map(|(i, c)| Ch { c, r: Rect::new(q.x + if rtl { m - 1.0 - i as f32 } else { i as f32 } * q.w / m, q.y, q.w / m, q.h), size: q.h }));
            }
            t.push_line(block, cs);
        }
        let old = self.page(n);
        let p = Arc::new(Page { text: t, links: old.links.clone(), ocr: true });
        self.keep(n, p.clone());
        Ok(p)
    }
    fn print_page(&mut self, dc: isize, n: u32) -> Res<()> {
        use windows::Win32::{Graphics::Gdi::*, Storage::Xps::*};
        let dc = HDC(dc as _);
        let s = *self.sizes.get(n as usize).ok_or("This page does not exist")?;
        unsafe {
            let (pw, ph) = (GetDeviceCaps(Some(dc), HORZRES), GetDeviceCaps(Some(dc), VERTRES));
            let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX).max(72) as f32;
            // A wide page on tall paper is turned.
            let rot = ((s.0 > s.1) != (pw > ph) && s.0 != s.1) as u8;
            let (w, h) = if rot == 1 { (s.1, s.0) } else { s };
            // Real size when it fits, smaller when it does not.
            let k = (pw as f32 / w).min(ph as f32 / h).min(dpi / 72.0);
            let q = k * (300.0 / dpi).min(1.0); // 300 dots an inch are enough, and keep the memory small
            self.list(n)?;
            let b = draw(&self.lists.back().unwrap().1, self.origin[&n], s, q, rot, None)?;
            let (dw, dh) = ((w * k) as i32, (h * k) as i32);
            let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: b.w as i32, biHeight: -(b.h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            if StartPage(dc) <= 0 { return Err("The printer stopped".into()); }
            SetStretchBltMode(dc, HALFTONE);
            StretchDIBits(dc, (pw - dw) / 2, (ph - dh) / 2, dw, dh, 0, 0, b.w as i32, b.h as i32, Some(b.px.as_ptr() as *const _), &i, DIB_RGB_COLORS, SRCCOPY);
            if EndPage(dc) <= 0 { return Err("The printer stopped".into()); }
        }
        Ok(())
    }

    // ------------------------------------------------------------ notes

    fn tell_notes(&mut self) { self.notes.sort_by(|a, b| a.page.cmp(&b.page).then(a.boxes.first().map_or(0.0, |b| b.1).total_cmp(&b.boxes.first().map_or(0.0, |b| b.1)))); (self.send)(Ev::Notes(self.notes.clone())); }
    fn notes_changed(&mut self) {
        if self.is_pdf() { self.dirty = true; (self.send)(Ev::Dirty(true)); }
        // The marks of a PDF are kept here too, so that they outlive the file and a crash.
        self.tell_notes();
        // A mark made in the first moment must not wait there for the comparison.
        while self.compare_more() {}
        self.memorise();
    }
    /// True when the marks in the file and those in the memory were compared.
    fn settled(&self) -> bool { self.scan.is_none() && self.bring.is_empty() }
    /// True when the marks are safe there.
    fn memorise(&self) -> bool {
        let Some(m) = self.store.as_ref().filter(|_| !self.hash.is_empty()) else { return false };
        let notes = self.notes.iter().map(|n| Note { ink: n.ink.or(Some(ink_for(n.kind, n.style))), ..n.clone() }).collect();
        let r = m.edit(&self.hash, &self.words, |r| { (r.notes, r.loose) = (notes, self.loose.clone()); (r.pages, r.flows) = (self.sizes.len() as u32, self.reflow); });
        r.map_err(|x| (self.send)(Ev::Say(format!("The memory could not be written: {x}")))).is_ok()
    }
    /// The PDF was read. What the memory has and the file lacks comes back, as one step that can be undone.
    fn compare(&mut self) {
        let all = std::mem::take(&mut self.back);
        if self.store.is_none() { return; }
        let any = !all.is_empty();
        for n in all {
            let Some(x) = self.notes.iter_mut().find(|x| crate::memory::same(x, &n)) else { let id = self.next; self.next += 1; self.bring.push(Note { id, ..n }); continue };
            x.before = n.before;
            // An older copy of the file has the older words. In a file changed by another program they are newer.
            if self.known && x.text.trim() != n.text.trim() { let (old, new) = (Some(x.clone()), Some(Note { text: n.text, ..x.clone() })); if self.step(&old, &new).is_ok() { self.brought.push((old, new)); } }
        }
        if self.bring.is_empty() { self.settle(any); }
    }
    fn settle(&mut self, any: bool) {
        let g = std::mem::take(&mut self.brought);
        let n = g.len();
        // They are safe in the memory, so closing need not ask about them.
        if n > 0 { self.dirty = true; self.done.push(g); }
        if any || !self.notes.is_empty() { self.memorise(); }
        if any { self.tell_notes(); (self.send)(Ev::Back(n, self.loose.len())); }
    }
    /// The new file has other bytes, and the memory must know them.
    fn saved(&mut self, to: Option<&Path>) {
        let Some(h) = crate::sys::fingerprint(to.unwrap_or(&self.path)) else { return };
        if self.settled() && self.is_pdf() { self.memorise(); }
        if let Some(m) = &self.store { let _ = m.edit(&self.hash, &self.words, |r| if !r.ids.contains(&h) { r.ids.push(h.clone()); }); }
        if to.is_none() { self.hash = h.clone(); (self.send)(Ev::Known(h)); }
    }
    fn place_notes(&mut self) { if self.reflow { self.moved |= !self.done.is_empty() || !self.undone.is_empty(); self.lost = self.notes.iter().cloned().map(|mut n| { n.boxes.clear(); n }).collect(); } else { self.lost = self.notes.iter().filter(|n| n.boxes.is_empty()).cloned().collect(); } if self.lost.is_empty() && !self.notes.is_empty() { self.tell_notes(); } }
    fn touched(&mut self, n: u32) { self.lists.retain(|l| l.0 != n); if self.is_pdf() { (self.send)(Ev::Redraw(Some(n))); } }
    /// Changes marks, each from what it was to what it becomes. The whole group is undone at once.
    fn change(&mut self, mut all: Vec<(Option<Note>, Option<Note>)>) {
        if self.is_pdf() { for n in all.iter_mut().filter_map(|x| x.1.as_mut()) { n.ink = n.ink.or(Some(ink_for(n.kind, n.style))); } }
        all.retain(|(a, b)| { let r = if a == b { return false } else { self.step(a, b) }; if let Err(x) = &r { (self.send)(Ev::Say(x.clone())); } r.is_ok() });
        if all.is_empty() { return; }
        self.done.push(all);
        self.undone.clear();
        self.notes_changed();
    }
    fn step(&mut self, old: &Option<Note>, new: &Option<Note>) -> Res<()> {
        // The words may stand elsewhere now, so the mark is taken as it is and not as it was.
        let now = match old { Some(o) => Some(self.notes.iter().position(|n| n.id == o.id).ok_or("This mark is no longer in the document")?), None => None };
        if self.is_pdf() { match (now, new) { (Some(i), _) => { let o = self.notes[i].clone(); self.change_mark(&o, new.as_ref())?; } (None, Some(n)) => self.add_mark(n)?, _ => {} } }
        // Taken away while the file is still being read: it must not come back.
        if let (Some(o), None) = (old, new) { self.back.retain(|b| !crate::memory::same(b, o)); }
        for n in [old, new].into_iter().flatten() { self.touched(n.page); }
        match (now, new) { (Some(i), Some(n)) => self.notes[i] = n.clone(), (Some(i), None) => { self.notes.remove(i); } (None, Some(n)) => self.notes.push(n.clone()), _ => {} }
        Ok(())
    }
    fn add_mark(&mut self, n: &Note) -> Res<()> {
        self.lists.retain(|l| l.0 != n.page);
        let Any::Pdf(d) = &mut self.doc else { return Ok(()) };
        let mut p = d.load_pdf_page(n.page as i32).map_err(clean)?;
        let o = p.bounds().map_err(clean)?;
        let q = quads(&n.boxes, &o);
        let mut a = match n.style { STICKY => p.add_text_annotation(square(&n.boxes, &o), &n.text), 1 => p.add_underline_annotation(q), 2 => p.add_squiggly_annotation(q), 3 => p.add_strikeout_annotation(q), _ => p.add_highlight_annotation(q) }.map_err(clean)?;
        a.set_color(colour(n.ink.unwrap_or(ink_for(n.kind, n.style)))).map_err(clean)?;
        if !n.text.is_empty() { a.set_contents(&n.text).map_err(clean)?; }
        a.update().map_err(clean)?;
        Ok(())
    }
    /// Changes the mark that belongs to a note, or removes it.
    fn change_mark(&mut self, old: &Note, new: Option<&Note>) -> Res<()> {
        self.lists.retain(|l| l.0 != old.page);
        let Any::Pdf(d) = &mut self.doc else { return Ok(()) };
        let mut p = d.load_pdf_page(old.page as i32).map_err(clean)?;
        let o = p.bounds().map_err(clean)?;
        let is = |a: &mupdf::pdf::PdfAnnotation| style_of(a) == Some(old.style) && near(&boxes_of(a, &o), &old.boxes) && a.contents().ok().flatten().unwrap_or("") == old.text;
        // Two marks may lie on the same words. The colour tells them apart.
        let found = p.annotations().find(|a| is(a) && kind_of(a.color().ok().flatten()).1 == old.ink).or_else(|| p.annotations().find(is));
        let mut a = found.ok_or("This mark is no longer in the document")?;
        match new {
            Some(n) if n.style == old.style => {
                if n.ink != old.ink { a.set_color(colour(n.ink.unwrap_or(ink_for(n.kind, n.style)))).map_err(clean)?; }
                if n.boxes != old.boxes { a.set_quad_points(quads(&n.boxes, &o)).map_err(clean)?; }
                if n.text != old.text { a.set_contents(&n.text).map_err(clean)?; }
                a.update().map(|_| ()).map_err(clean)
            }
            _ => { p.delete_annotation(a).map_err(clean)?; drop(p); new.map_or(Ok(()), |n| self.add_mark(n)) }
        }
    }
    fn read_notes(&mut self, n: u32) -> Vec<Note> {
        let found: Vec<((u8, Option<u32>), u8, String, Vec<(f32, f32, f32, f32)>)> = {
            let Any::Pdf(d) = &self.doc else { return vec![] };
            let Ok(p) = d.load_pdf_page(n as i32) else { return vec![] };
            let Ok(o) = p.bounds() else { return vec![] };
            // An answer to another note belongs to that note and has no place of its own.
            p.annotations().filter(|a| !matches!(a.object().get_dict("IRT"), Ok(Some(_)))).filter_map(|a| Some((style_of(&a)?, a))).map(|(s, a)| (kind_of(a.color().ok().flatten()), s, a.contents().ok().flatten().unwrap_or("").to_string(), boxes_of(&a, &o))).filter(|x| !x.3.is_empty()).collect()
        };
        if found.is_empty() { return vec![]; }
        let p = self.page(n);
        found.into_iter().map(|((kind, ink), style, text, boxes)| {
            let quote = if style == STICKY { String::new() } else { boxes.iter().map(|b| { let t = p.text.inside(&Rect::new(b.0 - 0.5, b.1, b.2 + 1.0, b.3)); t.string(&(0..t.ch.len())) }).collect::<Vec<_>>().join(" ") };
            Note { id: 0, page: n, kind, quote, before: String::new(), text, boxes, at: 0.0, ink, style }
        }).collect()
    }

    // ------------------------------------------------------------ saving and reloading

    fn save(&mut self, to: Option<PathBuf>) -> Res<()> {
        let target = to.clone().unwrap_or_else(|| self.path.clone());
        if !self.is_pdf() {
            if same(&target, &self.path) { return Err("Notes in this type of document are saved by themselves".into()); }
            return std::fs::copy(&self.path, &target).map(|_| ()).map_err(e);
        }
        if to.is_none() && !self.dirty { return Ok(()); }
        if same(&target, &self.path) && stamp(&self.path) != self.stamp { return Err("Another program changed this file. Use Save as to keep your notes in a copy".into()); }
        let tmp = target.with_file_name(format!("{}.saving-{}", target.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
        let r = self.write_to(&tmp, &target);
        if r.is_err() { let _ = std::fs::remove_file(&tmp); }
        r
    }
    fn write_to(&mut self, tmp: &Path, target: &Path) -> Res<()> {
        let Any::Pdf(d) = &self.doc else { return Ok(()) };
        let name = tmp.to_string_lossy().into_owned();
        let mut o = PdfWriteOptions::default();
        // Adding to the end keeps the original bytes, and with them any signature.
        if d.can_be_saved_incrementally() { std::fs::copy(&self.path, tmp).map_err(e)?; o.set_incremental(true); } else { o.set_garbage_level(1); o.set_compress(true); }
        d.save_with_options(&name, o).map_err(clean)?;
        // The new file is read back before it takes the place of the old one.
        let pages = d.page_count().map_err(clean)?;
        let mut again = Document::open(&name).map_err(clean)?;
        if again.needs_password().unwrap_or(false) { let _ = again.authenticate(&self.password); }
        if again.page_count().map_err(clean)? != pages { return Err("The new file is not complete, so the old one was kept".into()); }
        drop(again);
        if same(target, &self.path) {
            // Windows does not replace an open file, so the document is closed for a moment.
            self.forget();
            self.doc = Any::Other(Document::from_bytes(b" ", "a.txt").map_err(clean)?);
            let done = if target.exists() { crate::sys::replace_file(tmp, target) } else { std::fs::rename(tmp, target).map_err(e) };
            // When the old file could not be replaced, the marks live on in the document opened from the new one.
            if let Err(x) = done { self.doc = load_with(tmp, &self.password)?; self.stamp = None; return Err(format!("The file could not be replaced ({x}). Your notes are still open: use Save as")); }
            self.doc = load_with(target, &self.password)?;
            self.stamp = stamp(target);
        } else {
            if target.exists() { crate::sys::replace_file(tmp, target)? } else { std::fs::rename(tmp, target).map_err(e)? }
        }
        self.dirty = false;
        (self.send)(Ev::Dirty(false));
        Ok(())
    }
    fn forget(&mut self) { self.lists.clear(); self.pages.clear(); self.order.clear(); self.held = 0; }
    /// Opens the file again when another program wrote it, for example LaTeX.
    fn look(&mut self) {
        let s = stamp(&self.path);
        if s.is_none() || s == self.stamp || self.stamp.is_none() { return; }
        std::thread::sleep(Duration::from_millis(400));
        if stamp(&self.path) != s { return; } // still being written
        if self.dirty { self.stamp = None; return (self.send)(Ev::Say("Another program changed this file. Your new notes are not in it yet: use Save as".into())); }
        let Ok(d) = ({ let _css = reading(); load_with(&self.path, &self.password) }) else { return };
        self.forget();
        (self.doc, self.stamp) = (d, s);
        self.notes.clear();
        (self.done, self.undone) = (vec![], vec![]);
        let hash = crate::sys::fingerprint(&self.path).unwrap_or_default();
        if self.begin(hash).is_ok() { (self.send)(Ev::Redraw(None)); }
    }
}
/// MuPDF keeps up to 256 MB of unpacked pictures. A page takes a moment to unpack again, so scanned books do not need that much.
fn slim() {
    const { assert!(size_of::<mupdf::Context>() == size_of::<*mut mupdf_sys::fz_context>()) };
    if crate::sys::memory() < 120 << 20 { return; }
    // SAFETY: `Context` holds only the pointer to the context of this thread, and the library has no function for this.
    unsafe { let c: *mut mupdf_sys::fz_context = std::mem::transmute(mupdf::Context::get()); mupdf_sys::fz_shrink_store(c, 25); }
}
fn load_with(p: &Path, pw: &str) -> Res<Any> {
    let mut d = load(p)?;
    if !pw.is_empty() { let _ = match &mut d { Any::Pdf(d) => d.authenticate(pw), Any::Other(d) => d.authenticate(pw) }; }
    Ok(d)
}
fn same(a: &Path, b: &Path) -> bool { a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b) }
pub fn write_safely(p: &Path, b: &[u8]) -> Res<()> {
    if let Some(d) = p.parent() { std::fs::create_dir_all(d).map_err(e)?; }
    let t = p.with_extension("new");
    std::fs::write(&t, b).map_err(e)?;
    std::fs::rename(&t, p).map_err(e)
}
/// Pages from the nearest outwards.
fn around(from: u32, n: u32) -> impl Iterator<Item = u32> { (0..n).flat_map(move |d| [from.checked_sub(d), (d > 0).then(|| from + d)]).flatten().filter(move |p| *p < n) }

/// The user's colours, shared with the threads of the documents.
pub static INKS: std::sync::LazyLock<std::sync::RwLock<Vec<Ink>>> = std::sync::LazyLock::new(|| std::sync::RwLock::new(crate::theme::first_inks()));
/// A mark from another program, in a colour that has no meaning here.
pub const OTHER: u8 = 255;
pub fn ink_of(kind: u8) -> u32 { INKS.read().unwrap().get(kind as usize).map_or(0xffd8a8, |i| i.colour) }
/// Lines are thin, so they take a stronger tone of the colour.
fn ink_for(kind: u8, style: u8) -> u32 { let c = ink_of(kind); if style == 0 || style == STICKY { c } else { strong(c) } }
pub fn kind_of_ink(c: u32) -> u8 { kind_of(Some(colour(c))).0 }
fn colour(c: u32) -> mupdf::color::AnnotationColor { let f = |s: u32| (c >> s & 255) as f32 / 255.0; mupdf::color::AnnotationColor::Rgb { red: f(16), green: f(8), blue: f(0) } }
fn kind_of(c: Option<mupdf::color::AnnotationColor>) -> (u8, Option<u32>) {
    let Some(mupdf::color::AnnotationColor::Rgb { red, green, blue }) = c else { return (OTHER, None) };
    let far = |k: u32| { let f = |s: u32, v: f32| ((k >> s & 255) as f32 / 255.0 - v).abs(); f(16, red) + f(8, green) + f(0, blue) };
    let l = INKS.read().unwrap();
    // The colours of today first, then the ones that a meaning had before.
    let same = |c: u32| far(c) < 0.03 || far(strong(c)) < 0.03;
    let i = l.iter().position(|i| !i.off && far(i.colour) < 0.03).or_else(|| l.iter().position(|i| !i.off && same(i.colour))).or_else(|| l.iter().position(|i| same(i.colour) || i.was.iter().any(|w| same(*w))));
    let v = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
    (i.map_or(OTHER, |i| i as u8), Some(v(red) << 16 | v(green) << 8 | v(blue)))
}
fn style_of(a: &mupdf::pdf::PdfAnnotation) -> Option<u8> { match a.r#type() { Ok(A::Highlight) => Some(0), Ok(A::Underline) => Some(1), Ok(A::Squiggly) => Some(2), Ok(A::StrikeOut) => Some(3), Ok(A::Text) => Some(STICKY), _ => None } }
type Boxes = [(f32, f32, f32, f32)];
pub fn near(a: &Boxes, b: &Boxes) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() < 1.5 && (a.1 - b.1).abs() < 1.5 && (a.2 - b.2).abs() < 1.5) }
fn quads(b: &Boxes, o: &mupdf::Rect) -> Vec<Quad> { b.iter().map(|b| mupdf::Rect { x0: b.0 + o.x0, y0: b.1 + o.y0, x1: b.0 + b.2 + o.x0, y1: b.1 + b.3 + o.y0 }.quad()).collect() }
/// The note, on these characters of its page.
fn placed(n: Note, p: &Page, g: &std::ops::Range<usize>) -> Note { Note { quote: p.text.string(g), before: p.text.string(&(g.start.saturating_sub(30)..g.start)), boxes: p.text.boxes(g).iter().map(|r| (r.x, r.y, r.w, r.h)).collect(), ..n } }
fn square(b: &Boxes, o: &mupdf::Rect) -> mupdf::Rect { let b = b.first().copied().unwrap_or_default(); mupdf::Rect { x0: b.0 + o.x0, y0: b.1 + o.y0, x1: b.0 + b.2 + o.x0, y1: b.1 + b.3 + o.y0 } }
fn boxes_of(a: &mupdf::pdf::PdfAnnotation, o: &mupdf::Rect) -> Vec<(f32, f32, f32, f32)> {
    if style_of(a) == Some(STICKY) { return a.rect().map_or(vec![], |r| vec![(r.x0 - o.x0, r.y0 - o.y0, r.x1 - r.x0, r.y1 - r.y0)]); }
    a.quads().unwrap_or_default().iter().map(|q| { let (x0, x1) = (q.ul.x.min(q.ll.x), q.ur.x.max(q.lr.x)); let (y0, y1) = (q.ul.y.min(q.ll.y), q.ll.y.max(q.ul.y)); (x0 - o.x0, y0 - o.y0, x1 - x0, y1 - y0) }).collect()
}

/// Searches every document of a folder, one after the other, until `on` says stop.
pub fn search_folder(folder: PathBuf, q: String, whole: bool, layout: Layout, mut on: impl FnMut(Option<(&Path, Vec<Hit>)>, usize) -> bool) {
    let mut stack = vec![folder];
    let mut seen = 0;
    while let Some(d) = stack.pop() {
        let Ok(r) = std::fs::read_dir(&d) else { continue };
        let mut all: Vec<_> = r.flatten().collect();
        all.sort_by_cached_key(|x| formats::natural(&x.file_name().to_string_lossy()));
        for f in all {
            let (p, Ok(t)) = (f.path(), f.file_type()) else { continue };
            if t.is_dir() { stack.push(p); continue; }
            let x = formats::ext_of(&p);
            if !formats::known(&x) || formats::is_picture(&x) { continue; }
            seen += 1;
            let hits = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Res<Vec<Hit>> {
                let mut d = { let _css = reading(); load(&p)? };
                if d.needs_password().unwrap_or(false) { return Ok(vec![]); }
                apply(&mut d, &layout)?;
                let _css = reading();
                let mut out: Vec<Hit> = vec![];
                for n in 0..d.page_count().map_err(clean)? as u32 {
                    let t = read_page(&d, n)?.text;
                    out.extend(t.find(&q, whole, 50).into_iter().map(|g| { let (line, mark) = t.context(&g); Hit { page: n, boxes: vec![], line, mark } }));
                    if out.len() >= 50 { break; }
                    if n % 16 == 15 && !on(None, seen) { return Err(String::new()); }
                }
                Ok(out)
            })).unwrap_or(Ok(vec![])).unwrap_or_default();
            if !on(Some((&p, hits)), seen) { return; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A small PDF with one line of text on each page.
    fn pdf(lines: &[&str]) -> Vec<u8> {
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = vec![];
        let n = lines.len();
        let mut obj = |s: String| { at.push(out.len()); let i = at.len(); out.extend(format!("{i} 0 obj\n{s}\nendobj\n").bytes()); };
        obj("<</Type/Catalog/Pages 2 0 R>>".into());
        obj(format!("<</Type/Pages/Count {n}/Kids[{}]>>", (0..n).map(|i| format!("{} 0 R ", 4 + 2 * i)).collect::<String>()));
        obj("<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into());
        for (i, l) in lines.iter().enumerate() {
            obj(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<</Font<</F 3 0 R>>>>/Contents {} 0 R>>", 5 + 2 * i));
            let s = format!("BT /F 14 Tf 40 300 Td ({l}) Tj ET");
            obj(format!("<</Length {}>>stream\n{s}\nendstream", s.len()));
        }
        let x = out.len();
        let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        for a in &at { end += &format!("{a:010} 00000 n \n"); }
        end += &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF", at.len() + 1);
        out.extend(end.bytes());
        out
    }
    pub static PRINT_TO: std::sync::LazyLock<Vec<u16>> = std::sync::LazyLock::new(|| crate::sys::wide(&std::env::temp_dir().join("quiet-reader-print.pdf").to_string_lossy()));
    fn wait<T>(rx: &Receiver<Ev>, mut f: impl FnMut(Ev) -> Option<T>) -> T { loop { if let Some(x) = f(rx.recv_timeout(Duration::from_secs(20)).expect("an answer in time")) { return x; } } }
    fn temp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("quiet-reader-test-{}-{n}", std::process::id())); std::fs::create_dir_all(&d).unwrap(); d }
    fn next_of(n: &Note, kind: u8) -> Note { Note { kind, ..n.clone() } }
    fn lay() -> Layout { Layout { w: 400.0, h: 600.0, em: 12.0, css: String::new() } }

    /// Two threads used to free the style sheet of MuPDF twice, which ended the program.
    #[test]
    fn books_change_their_letters_side_by_side() {
        let d = temp("css");
        let f = d.join("a.html");
        std::fs::write(&f, "<html><body><p>Hello reader</p></body></html>").unwrap();
        let t: Vec<_> = (0..8).map(|i| { let f = f.clone(); std::thread::spawn(move || {
            let mut d = { let _css = reading(); load(&f).unwrap() };
            assert!(d.is_reflowable().unwrap());
            for k in 0..500 { apply(&mut d, &Layout { css: format!("p {{ margin: {}px }}", (i + k) % 5), ..lay() }).unwrap(); }
        }) }).collect();
        for t in t { t.join().unwrap(); }
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn tags_are_words_of_the_note() {
        let t = |a: &str, b: &str| with_tags(a, &tag_list(b));
        assert_eq!(tags("see #Method, and #3 #طريقة #Method"), ["Method", "طريقة"]);
        assert_eq!(tag_list("method, to read,, 4"), ["method", "to-read"]);
        assert_eq!(t("Compare with Smith", "method, to read"), "Compare with Smith #method #to-read");
        assert_eq!(t("Compare with Smith #method #to-read", "to read"), "Compare with Smith #to-read");
        assert_eq!(t("The #method of Smith\nis new #old", "new"), "The method of Smith\nis new #new");
        assert_eq!((t("The #method. Good", "method"), t("#a", ""), t("", "b")), ("The #method. Good".into(), String::new(), "#b".into()));
    }
    #[test]
    fn a_note_stands_anywhere_and_comes_back() {
        let d = temp("sticky");
        let f = d.join("a.pdf");
        std::fs::write(&f, pdf(&["Hello reader", "Second page"])).unwrap();
        let go = || { let (tx, rx) = channel(); (open(f.clone(), lay(), None, move |e| { let _ = tx.send(e); }), rx) };
        let (h, rx) = go();
        wait(&rx, |e| matches!(e, Ev::Opened(_)).then_some(()));
        let next = |rx: &std::sync::mpsc::Receiver<Ev>| wait(rx, |e| match e { Ev::Notes(n) => Some(n), Ev::Say(x) => panic!("{x}"), _ => None });
        h.send(Cmd::Put(1, (100.0, 120.0), 2, "Check this #todo".into()));
        let n = next(&rx);
        assert_eq!((n.len(), n[0].style, n[0].quote.as_str(), n[0].boxes[0]), (1, STICKY, "", (92.0, 112.0, 16.0, 16.0)));
        h.send(Cmd::Edit(vec![Note { kind: 1, ink: None, text: "Checked".into(), ..n[0].clone() }]));
        next(&rx);
        h.send(Cmd::Undo(false));
        assert_eq!(next(&rx), n);
        h.send(Cmd::Save(None));
        wait(&rx, |e| match e { Ev::Saved(_) => Some(()), Ev::Say(x) => panic!("{x}"), _ => None });
        let (h2, rx2) = go();
        let m = next(&rx2);
        assert_eq!((m.len(), m[0].kind, m[0].style, m[0].tags()), (1, 2, STICKY, vec!["todo".to_string()]));
        assert!(near(&m[0].boxes, &n[0].boxes), "{:?}", m[0].boxes);
        h2.send(Cmd::Delete(vec![m[0].id]));
        assert!(next(&rx2).is_empty());
    }
    #[test]
    fn a_highlight_is_saved_in_the_pdf_and_read_back() {
        let d = temp("save");
        let f = d.join("a.pdf");
        let first = pdf(&["Hello reader", "Second page"]);
        std::fs::write(&f, &first).unwrap();
        let go = || { let (tx, rx) = channel(); (open(f.clone(), lay(), None, move |e| { let _ = tx.send(e); }), rx) };
        let (h, rx) = go();
        let info = wait(&rx, |e| match e { Ev::Opened(i) => Some(i), Ev::Failed(x) => panic!("{x}"), _ => None });
        assert_eq!((info.sizes.len(), info.pdf), (2, true));
        h.send(Cmd::Mark((1, 0), (1, 6), 0, 0));
        let n = wait(&rx, |e| if let Ev::Notes(n) = e { Some(n) } else { None });
        assert_eq!(n[0].quote, "Second");
        let next = || wait(&rx, |e| match e { Ev::Notes(n) => Some(n), Ev::Say(x) => panic!("{x}"), _ => None });
        // A new colour, a line, another length, and all of it back and again.
        h.send(Cmd::Edit(vec![Note { kind: 2, ink: None, ..n[0].clone() }]));
        assert_eq!(next()[0].ink, Some(0x8fd3ff));
        h.send(Cmd::Edit(vec![Note { style: 1, ink: None, ..next_of(&n[0], 2) }]));
        assert_eq!(next()[0].ink, Some(strong(0x8fd3ff)));
        h.send(Cmd::Reach(n[0].id, 0..11));
        assert_eq!(next()[0].quote, "Second page");
        for _ in 0..3 { h.send(Cmd::Undo(false)); }
        next(); next();
        assert_eq!(next(), n);
        for _ in 0..3 { h.send(Cmd::Undo(true)); }
        next(); next();
        let last = next();
        assert_eq!((last[0].kind, last[0].style, last[0].quote.as_str()), (2, 1, "Second page"));
        // The same words again change the mark and do not lie on top of it.
        h.send(Cmd::Mark((1, 0), (1, 11), 3, 0));
        let same = next();
        assert_eq!((same.len(), same[0].kind, same[0].style, same[0].id), (1, 3, 0, n[0].id));
        h.send(Cmd::Undo(false));
        let n = next();
        h.send(Cmd::Edit(vec![Note { text: "why ?".into(), ..n[0].clone() }]));
        h.send(Cmd::Save(None));
        wait(&rx, |e| match e { Ev::Saved(_) => Some(()), Ev::Say(x) => panic!("{x}"), _ => None });
        assert!(std::fs::read(&f).unwrap().starts_with(&first), "the original bytes are kept");
        drop(h);
        let (h, rx) = go();
        let n = wait(&rx, |e| if let Ev::Notes(n) = e { Some(n) } else { None });
        assert_eq!((n.len(), n[0].page, n[0].kind, n[0].style, n[0].text.as_str(), n[0].quote.as_str()), (1, 1, 2, 1, "why ?", "Second page"));
        h.send(Cmd::Delete(vec![n[0].id]));
        assert!(wait(&rx, |e| if let Ev::Notes(n) = e { Some(n) } else { None }).is_empty());
        drop(h);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no temporary file stays");
        let _ = std::fs::remove_dir_all(d);
    }
    /// `PROBE=a;b` with `--ignored probe` opens any files and says what was read, for checking formats and speed.
    #[test]
    #[ignore]
    fn prints_to_a_file() {
        use windows::Win32::Graphics::Gdi::CreateDCW;
        use windows::core::{w, PCWSTR};
        let out = std::env::temp_dir().join("quiet-reader-print.pdf");
        let _ = std::fs::remove_file(&out);
        let dc = unsafe { CreateDCW(PCWSTR::null(), w!("Microsoft Print to PDF"), PCWSTR::null(), None) };
        assert!(!dc.is_invalid());
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let h = open(std::env::var("PRINT").unwrap().into(), lay(), None, move |e| { let _ = tx.lock().unwrap().send(e); });
        wait(&rx, |e| if let Ev::Opened(_) = e { Some(()) } else { None });
        h.send(Cmd::Print { dc: dc.0 as isize, pages: vec![2, 4], name: "Quiet Reader".into() });
        wait(&rx, |e| if let Ev::Say(t) = e { Some(assert_eq!(t, "Sent to the printer")) } else { None });
        std::thread::sleep(Duration::from_secs(3));
        assert!(std::fs::metadata(&out).unwrap().len() > 1000);
    }
    #[test]
    #[ignore]
    fn probe() {
        for f in std::env::var("PROBE").unwrap_or_default().split(';').filter(|f| !f.is_empty()) {
            let t = std::time::Instant::now();
            let name = Path::new(f).file_name().unwrap().to_string_lossy().into_owned();
            let r = (|| -> Res<String> {
                let mut d = load(Path::new(f))?;
                let l = Layout { w: 640.0, h: 860.0, em: 18.0, css: std::env::var("CSS").unwrap_or_default() };
                apply(&mut d, &l)?;
                let n = d.page_count().map_err(clean)?;
                let open = t.elapsed();
                let g = std::env::var("PAGE").ok().and_then(|p| p.parse().ok()).unwrap_or(0).min(n - 1);
                let p = d.load_page(g).map_err(clean)?;
                let b = p.bounds().map_err(clean)?;
                let x = draw(&p.to_display_list(true).map_err(clean)?, (b.x0, b.y0), (b.width(), b.height()), 1.5, 0, None)?;
                let all = t.elapsed();
                if let Ok(to) = std::env::var("OUT") { std::fs::write(Path::new(&to).join(format!("{name}.png")), crate::sys::png_of(&x.px, x.w as u32, x.h as u32)?).map_err(e)?; }
                let text = read_page(&d, g as u32)?.text;
                Ok(format!("{n} pages, open {open:.0?}, first page {all:.0?}, {} letters: {}", text.ch.len(), text.string(&(0..60)).replace('\n', " ")))
            })();
            println!("{name}: {}", r.unwrap_or_else(|x| format!("FAILED {x}")));
        }
    }
    #[test]
    fn a_file_changed_elsewhere_is_not_overwritten() {
        let d = temp("changed");
        let f = d.join("a.pdf");
        std::fs::write(&f, pdf(&["One"])).unwrap();
        let (tx, rx) = channel();
        let h = open(f.clone(), lay(), None, move |e| { let _ = tx.send(e); });
        wait(&rx, |e| matches!(e, Ev::Opened(_)).then_some(()));
        let other = pdf(&["Another text, longer"]);
        std::fs::write(&f, &other).unwrap();
        h.send(Cmd::Mark((0, 0), (0, 3), 0, 0));
        h.send(Cmd::Save(None));
        let m = wait(&rx, |e| match e { Ev::Unsaved(x, safe) => { assert!(!safe, "there is no memory here"); Some(x) } Ev::Saved(_) => panic!("saved over a changed file"), _ => None });
        assert!(m.contains("Another program"));
        assert_eq!(std::fs::read(&f).unwrap(), other);
        drop(h);
        let _ = std::fs::remove_dir_all(d);
    }
    /// The file is deleted, and a new copy without marks comes back under another name, once with the same bytes and once with others.
    #[test]
    fn marks_outlive_their_pdf() {
        let d = temp("outlive");
        let long = "A sentence about harbours that is long enough to be known again. ".repeat(5);
        let clean = pdf(&[&long, "The last page"]);
        let mem = Memory::new(d.join("m"));
        let go = |p: &Path| { let (tx, rx) = channel(); (open(p.into(), lay(), Some(mem.clone()), move |e| { let _ = tx.send(e); }), rx) };
        let f = d.join("a.pdf");
        std::fs::write(&f, &clean).unwrap();
        let (h, rx) = go(&f);
        wait(&rx, |e| matches!(e, Ev::Opened(_)).then_some(()));
        h.send(Cmd::Mark((0, 2), (0, 10), 1, 0));
        wait(&rx, |e| if let Ev::Notes(n) = e { (n.len() == 1).then_some(()) } else { None });
        h.send(Cmd::Edit(vec![]));
        h.send(Cmd::Text(1));
        wait(&rx, |e| matches!(e, Ev::Page(1, _)).then_some(()));
        assert_eq!(mem.all()[0].notes[0].quote, "sentence", "a mark is safe before it is saved");
        h.send(Cmd::Undo(false));
        h.send(Cmd::Mark((0, 2), (0, 10), 2, 0));
        h.send(Cmd::Save(None));
        wait(&rx, |e| match e { Ev::Saved(_) => Some(()), Ev::Say(x) => panic!("{x}"), _ => None });
        drop(h);
        while rx.recv().is_ok() {} // until the file is let go
        assert_eq!((mem.all().len(), mem.all()[0].notes.len(), mem.all()[0].ids.len()), (1, 1, 2));
        std::fs::remove_file(&f).unwrap();
        for (name, bytes) in [("same bytes.pdf", clean.clone()), ("other bytes.pdf", [&clean[..], b"\n% another program\n"].concat())] {
            let g = d.join(name);
            std::fs::write(&g, &bytes).unwrap();
            let (h, rx) = go(&g);
            let n = wait(&rx, |e| match e { Ev::Notes(n) => Some(n), Ev::Say(x) => panic!("{x}"), _ => None });
            assert_eq!((n.len(), n[0].quote.as_str(), n[0].kind), (1, "sentence", 2), "{name}");
            assert_eq!(wait(&rx, |e| if let Ev::Back(a, b) = e { Some((a, b)) } else { None }), (1, 0));
            assert_eq!(std::fs::read(&g).unwrap(), bytes, "the file itself is not touched");
            h.send(Cmd::Undo(false));
            assert!(wait(&rx, |e| if let Ev::Notes(n) = e { Some(n) } else { None }).is_empty());
            h.send(Cmd::Undo(true));
            h.send(Cmd::Text(1));
            wait(&rx, |e| matches!(e, Ev::Page(1, _)).then_some(()));
            assert_eq!(mem.all()[0].notes.len(), 1);
        }
        // Another edition: the words stand on another page.
        let g = d.join("edition.pdf");
        std::fs::write(&g, pdf(&["A new first page", &long, "The last page"])).unwrap();
        let id = mem.all()[0].id().to_string();
        mem.copy(&id, &crate::sys::fingerprint(&g).unwrap(), "").unwrap();
        let (_h, rx) = go(&g);
        assert_eq!(wait(&rx, |e| if let Ev::Notes(n) = e { Some((n.len(), n[0].page)) } else { None }), (1, 1));
        assert_eq!((mem.all().len(), mem.load(&id, "").unwrap().notes.len()), (2, 1), "the first memory stays as it was");
        drop(_h);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn a_note_in_a_book_follows_its_words() {
        let d = temp("book");
        let f = d.join("b.html");
        let body: String = (0..120).map(|i| format!("<p>Paragraph number {i} speaks about small things and nothing else.</p>")).collect();
        std::fs::write(&f, format!("<html><body>{body}<p>The remarkable sentence.</p>{body}</body></html>")).unwrap();
        let (tx, rx) = channel();
        let h = open(f, lay(), Some(Memory::new(d.join("m"))), move |e| { let _ = tx.send(e); });
        let i = wait(&rx, |e| match e { Ev::Opened(i) => Some(i), Ev::Failed(x) => panic!("{x}"), _ => None });
        assert!(i.reflow && i.sizes.len() > 3);
        h.send(Cmd::Search(1, "remarkable sentence".into(), false, 0));
        let hit = wait(&rx, |e| if let Ev::Hits(_, h, _) = e { h.into_iter().next() } else { None });
        h.send(Cmd::Text(hit.page));
        let p = wait(&rx, |e| if let Ev::Page(n, p) = e { (n == hit.page).then_some(p) } else { None });
        let g = p.text.find("remarkable sentence", false, 1)[0].clone();
        h.send(Cmd::Mark((hit.page, g.start), (hit.page, g.end), 1, 0));
        wait(&rx, |e| matches!(e, Ev::Notes(_)).then_some(()));
        h.send(Cmd::Layout(Layout { em: 20.0, ..lay() }, hit.page));
        let at = wait(&rx, |e| if let Ev::Opened(i) = e { Some(i.at) } else { None });
        assert!(at.is_some_and(|p| p > hit.page), "the place moves with its words");
        let n = wait(&rx, |e| if let Ev::Notes(n) = e { Some(n) } else { None });
        assert!(n[0].page > hit.page && !n[0].boxes.is_empty(), "larger letters move the sentence to a later page");
        assert_eq!(std::fs::read_dir(d.join("m/documents")).unwrap().count(), 1);
        drop(h);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn pages_are_drawn_in_every_direction_and_tone() {
        let (_, w, h) = frame((300.0, 400.0), 2.0, 1);
        assert_eq!((w, h), (800, 600));
        assert_eq!(tiles(800, 600), (1, 1));
        assert_eq!(tiles(4000, 3000), (4, 3));
        let mut p = [0xffff_ffff, 0xff00_0000];
        toned(&mut p, 2);
        assert_eq!(p, [0xff18_1b20, 0xffe2_e2e2]);
        assert_eq!(font_key("ABCDEF+TimesNewRomanPS-BoldMT"), font_key("Times New Roman Bold"));
        assert_eq!(font_key("ArialMT"), font_key("Arial"));
        assert_eq!(around(2, 5).collect::<Vec<_>>(), [2, 1, 3, 0, 4]);
    }
}
