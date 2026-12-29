//! The window's state, commands and input. Drawing is in `paint.rs`. Nothing here blocks or pumps messages:
//! dialogs wait in `fx` and are run by `main.rs` once this state is no longer borrowed.
use crate::cite::{self, At, Work, P};
use crate::doc::{self, Bits, Cmd, Ev, Goto, Handle, Hit, Info, Key, Layout, Note, Page, Want};
use crate::gfx::*;
use crate::memory::{self, Bm, Memory, Place, Rec};
use crate::glass::Rect;
use crate::sys::{self, Res};
use crate::text::{self, Ref};
use crate::theme::*;
use crate::view::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::SetTimer;

pub const T_TOAST: usize = 2;
pub const T_HOVER: usize = 3;
pub const T_FLOW: usize = 4;
pub const T_SAVE: usize = 5;
pub const MIN: (f32, f32) = (560.0, 420.0);
pub const START: (f32, f32) = (1180.0, 820.0);
pub const T_BYE: usize = 6;
/// The room between two views, with the line that shares it.
const GAP: f32 = 8.0;
/// The buttons of the toolbar until the user chooses others.
const USUAL: [C; 8] = [C::Width, C::Page, C::Two, C::Book, C::Marker, C::Area, C::Read, C::Views];
pub const BUTTONS: &str = "Buttons of the toolbar";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum C { Open, Close, Save, SaveAs, Print, Props, Reveal, Find, FindOpen, FindFolder, NextHit, PrevHit, GoTo, Back, Forward, First, Last, Next, Prev, In, Out, Width, Page, Real, One, Two, Book, Dir, Rotate, Split, Contents, Thumbs, Notes, Results, Full, Paper, Copy, CopyRef, All, Area, Ocr, OcrAll, OcrLang, Read, Voice, Undo, ExportMd, ExportDocx, CopyNotes, Settings, OpenWith, NoOpenWith, Forget, About, Palette, Quit, History, Bookmark, Glide, Ruler, Reopen, OthersShut, OpenAs, Keys, Marker, Redo, Notebook, Sticky, FindNote, Source, Cite, FullRef, AllRefs, Bib, Ris, Memory, MemFolder, Help, Stack, Views, Swap, Link, Tools }
/// Every command, for the list behind Ctrl+K, with its icon and keys.
pub const CMDS: [(C, char, &str, &str); 82] = [
    (C::Open, '\u{e8e5}', "Open a document", "Ctrl+O"), (C::Find, '\u{e721}', "Search in this document", "Ctrl+F"), (C::GoTo, '\u{e8a0}', "Go to a page", "Ctrl+G"),
    (C::Contents, '\u{e8fd}', "Contents", "F12"), (C::Thumbs, '\u{e8a9}', "Small pages", "Ctrl+Shift+T"), (C::Notes, '\u{e70b}', "Notes and marks", "Ctrl+Shift+N"), (C::Results, '\u{e71c}', "Search results", "Ctrl+Shift+F"),
    (C::FindOpen, '\u{e721}', "Search in all open documents", ""), (C::FindFolder, '\u{e8b7}', "Search in a folder", ""), (C::NextHit, '\u{e70d}', "Next result", "F3"), (C::PrevHit, '\u{e70e}', "Previous result", "Shift+F3"),
    (C::Width, '\u{e9a6}', "Fit the width", "Ctrl+2"), (C::Page, '\u{e7c3}', "Fit the whole page", "Ctrl+0"), (C::Real, '\u{e8a3}', "Size on paper, 100 %", "Ctrl+1"), (C::In, '\u{e8a3}', "Larger", "Ctrl++"), (C::Out, '\u{e71f}', "Smaller", "Ctrl+−"),
    (C::One, '\u{e7c3}', "One page", "Ctrl+6"), (C::Two, '\u{e89a}', "Two pages", "Ctrl+7"), (C::Book, '\u{e82d}', "Book, the cover alone", "Ctrl+8"), (C::Dir, '\u{e8ab}', "Read right to left, or back", ""), (C::Rotate, '\u{e7ad}', "Turn the pages", "Ctrl+R"),
    (C::Split, '\u{e89f}', "Two views side by side", "Ctrl+\\"), (C::Stack, '\u{e90e}', "Two views, one above the other", "Ctrl+Shift+\\"), (C::Views, '\u{e89f}', "One or two views", ""), (C::Swap, '\u{e8ab}', "Change places of the two views", ""), (C::Link, '\u{e71b}', "Scroll both views together, or stop", ""), (C::Tools, '\u{e70f}', "Choose the buttons of the toolbar", ""), (C::Full, '\u{e740}', "Full screen", "F11"), (C::Paper, '\u{e790}', "Next page colour", "Ctrl+I"),
    (C::Copy, '\u{e8c8}', "Copy", "Ctrl+C"), (C::CopyRef, '\u{e9b1}', "Copy with its reference", "Ctrl+Shift+C"), (C::All, '\u{e8b3}', "Select all the text", "Ctrl+A"), (C::Area, '\u{e7a8}', "Select an area: table, text or picture", "Ctrl+drag"),
    (C::Ocr, '\u{e8d2}', "Recognise the text of this page", ""), (C::OcrAll, '\u{e8d2}', "Recognise the text of every scanned page", ""), (C::OcrLang, '\u{e774}', "Language of text recognition", ""),
    (C::Read, '\u{e767}', "Read aloud, or stop", "F8"), (C::Voice, '\u{e720}', "Choose the reading voice", ""), (C::Undo, '\u{e7a7}', "Undo the last change to the marks", "Ctrl+Z"), (C::Redo, '\u{e7a6}', "Do the change again", "Ctrl+Y"), (C::Marker, '\u{e7e6}', "Highlighter, on or off", "Alt+1"),
    (C::ExportDocx, '\u{ede1}', "Export the notes to Word", ""), (C::ExportMd, '\u{ede1}', "Export the notes to Markdown", ""), (C::CopyNotes, '\u{e8c8}', "Copy all the notes", ""), (C::Notebook, '\u{ede1}', "Export the notes of all open documents to Word", ""),
    (C::Save, '\u{e74e}', "Save", "Ctrl+S"), (C::SaveAs, '\u{e792}', "Save as", "Ctrl+Shift+S"), (C::Print, '\u{e749}', "Print", "Ctrl+P"), (C::Props, '\u{e946}', "About this document", ""), (C::Reveal, '\u{e838}', "Show the file in its folder", ""),
    (C::Back, '\u{e72b}', "Back to where I was", "Alt+Left"), (C::Forward, '\u{e72a}', "Forward again", "Alt+Right"), (C::First, '\u{e74a}', "First page", "Ctrl+Home"), (C::Last, '\u{e74b}', "Last page", "Ctrl+End"), (C::Next, '\u{e76c}', "Next page", "Right"), (C::Prev, '\u{e76b}', "Previous page", "Left"),
    (C::Settings, '\u{e713}', "Settings", "Ctrl+,"), (C::OpenWith, '\u{e7ac}', "Add Quiet Reader to the Open with menu", ""), (C::NoOpenWith, '\u{e74d}', "Remove Quiet Reader from the Open with menu", ""), (C::Forget, '\u{e74d}', "Forget the history and the whole memory", ""), (C::About, '\u{e946}', "About Quiet Reader", ""), (C::Close, '\u{e711}', "Close this document", "Ctrl+W"), (C::Quit, '\u{e7e8}', "Quit", "Alt+F4"),
    (C::History, '\u{e81c}', "History", "Ctrl+H"), (C::Bookmark, '\u{e734}', "Bookmark this page, or remove it", "Ctrl+D"), (C::Glide, '\u{ec8f}', "Scroll by itself, or stop", "F9"), (C::Ruler, '\u{ed5e}', "Reading line, on or off", "F7"),
    (C::Source, '\u{e82d}', "The reference of this document", "Ctrl+Shift+E"), (C::Cite, '\u{e9b1}', "Copy the citation with the page", "Ctrl+Shift+A"), (C::FullRef, '\u{e9b1}', "Copy the full reference", "Ctrl+Shift+R"), (C::AllRefs, '\u{e9b1}', "Copy the references of all open documents", ""), (C::Bib, '\u{e943}', "Copy the reference as BibTeX", ""), (C::Ris, '\u{e943}', "Copy the reference as RIS, for Zotero or Mendeley", ""),
    (C::Sticky, '\u{e70b}', "Put a note on the page", "Ctrl+M"), (C::FindNote, '\u{e721}', "Search in the notes and tags", ""),
    (C::Memory, '\u{e8f1}', "The memory: every document it knows", "Ctrl+Shift+M"), (C::MemFolder, '\u{e8b7}', "Choose the folder of the memory", ""), (C::Help, '\u{e897}', "Help and keys", "F1"),
    (C::Reopen, '\u{e7a7}', "Open the last closed document again", "Ctrl+Shift+O"), (C::OthersShut, '\u{e8bb}', "Close the other documents", ""), (C::OpenAs, '\u{e7ac}', "Open this file in another app", ""), (C::Keys, '\u{e765}', "Change the keys of a command", ""),
];

#[derive(Clone, PartialEq, Debug)]
pub enum Act { Block, Cancel, Cmd(C), Tab(u64), CloseTab(u64), Closing(u64), /** Adds or removes a button of the toolbar. None brings the usual ones back */ Tool(Option<C>), Item(usize), Set(O, u8), Pen(Option<u8>), PenColour(u32), PenPart(u8), PenRemove(u8), Shut(u64, bool), Seen(usize), SeenGone(usize), SeenClear, Bm(usize), BmGone(usize), SetKeys(C), Lookup, Side(u8), Head(usize), Thumb(u32), Recolour(u8), Restyle, MarksGone, MarksCopy, Grip(bool), PenNow(u8), StyleNow, Note(i64), NoteMenu(i64), NoteEdit(i64), TagEdit, TagList, TagPick(String), NoteField, Put(u32, u32, u32), Part(usize), WorkKind(u8), Online, Filter(u8), Hit(usize), Scope(u8), Field, PageNo, Kind(u8), NewNote, Ok, Win(u8), OcrLang(String), Voice(String), Area(u8), Peek, Scroll, SideScroll, ForgetNow, ReadFrom, Drag, /** A tab of the settings */ Page(u8), Url(&'static str), /** A document in the memory */ Mem(String), MemOpen(String), MemCopy(String), MemExport(String, bool), MemGone(String), MemGoneNow(String), MemShow, MemUsual }
pub enum Fx { Open, Memory, Show(PathBuf), SaveAs(u64, String), Folder, Print(u64, u32, u32), Export(bool, String), Web(String), OpenAs(PathBuf), Reveal(PathBuf), Win(u8), Full, Quit }

pub struct Item { pub icon: char, pub label: String, pub hint: String, pub on: Option<bool>, pub dot: Option<u32>, pub act: Act }
pub fn item(icon: char, label: impl Into<String>, hint: &str, act: Act) -> Item { Item { icon, label: label.into(), hint: hint.into(), on: None, dot: None, act } }
pub enum Pop {
    /// `field` filters the list.
    List { title: String, field: Option<Field>, items: Vec<Item>, sel: usize, top: f32, at: Option<(f32, f32)> },
    Prompt { title: String, hint: String, f: Field, then: Then, secret: bool },
    /// `sel` is the line, and the button in it.
    Settings { tab: u8, top: f32, sel: (usize, usize) },
    Text { title: String, lines: Vec<(String, String)> },
    /// The reference of a document. `at` is the field with the keyboard, in the order of `cite::P`.
    Source { doc: u64, kind: u8, f: Vec<Field>, at: usize, busy: bool },
    /// The colour editor. `at` is the part with the keyboard: name, colours, code.
    Pen { id: Option<u8>, name: Field, hex: Field, at: u8 },
    Keys(C),
}
/// The title of the list of the memory.
pub const KNOWN: &str = "The memory";
#[derive(Clone, PartialEq)]
pub enum Then { Password(u64), Note(i64), Put(u32, f32, f32), Tags }

#[derive(Default, Clone)]
pub struct Field { pub s: String, pub at: usize, pub all: bool }
impl Field {
    pub fn new(s: &str) -> Field { Field { s: s.into(), at: s.len(), all: !s.is_empty() } }
    fn insert(&mut self, t: &str) { if self.all { self.s.clear(); self.at = 0; self.all = false; } self.s.insert_str(self.at, t); self.at += t.len(); }
    fn prev(&self, word: bool) -> usize {
        let h = &self.s[..self.at];
        if word { let t = h.trim_end(); return t.rfind(char::is_whitespace).map_or(0, |i| i + t[i..].chars().next().unwrap().len_utf8()); }
        h.char_indices().last().map_or(0, |c| c.0)
    }
    /// True when the key belonged to the field.
    fn key(&mut self, vk: VIRTUAL_KEY, ctrl: bool) -> bool {
        let all = std::mem::take(&mut self.all);
        match vk {
            VK_BACK => { if all { self.s.clear(); self.at = 0; } else { let p = self.prev(ctrl); self.s.replace_range(p..self.at, ""); self.at = p; } }
            VK_DELETE => { if all { self.s.clear(); self.at = 0; } else if let Some(c) = self.s[self.at..].chars().next() { self.s.replace_range(self.at..self.at + c.len_utf8(), ""); } }
            VK_LEFT => self.at = if all { 0 } else { self.prev(ctrl) },
            VK_RIGHT => self.at += self.s[self.at..].chars().next().map_or(0, char::len_utf8),
            VK_HOME => self.at = 0,
            VK_END => self.at = self.s.len(),
            VK_A if ctrl => self.all = !self.s.is_empty(),
            _ => { self.all = all; return false; }
        }
        true
    }
}

pub enum State { Loading, Locked, Failed(String), Ready }
pub struct Doc { pub id: u64, pub path: PathBuf, pub name: String, pub h: Handle, pub info: Info, pub state: State, pub pages: HashMap<u32, Arc<Page>>, asked: HashSet<u32>, pub notes: Vec<Note>, pub dirty: bool, pub rev: HashMap<u32, u32>, pub back: Vec<(u32, f32)>, pub fwd: Vec<(u32, f32)>, pub view: Option<View>, start: Option<u32>, laid: Option<Layout>, pub picks: Vec<i64>, pub progress: Option<(u32, u32)>, closing: bool }
impl Doc {
    pub fn title(&self) -> &str { if self.info.title.is_empty() { &self.name } else { &self.info.title } }
    pub fn ready(&self) -> bool { matches!(self.state, State::Ready) }
    pub fn label(&self, p: u32) -> String { self.info.labels.get(p as usize).filter(|l| !l.is_empty()).cloned().unwrap_or_else(|| (p + 1).to_string()) }
    pub fn rev_of(&self, p: u32) -> u32 { self.rev.get(&p).or(self.rev.get(&u32::MAX)).copied().unwrap_or(0).max(self.rev.get(&u32::MAX).copied().unwrap_or(0)) }
    pub fn want_text(&mut self, p: u32) { if !self.pages.contains_key(&p) && self.asked.insert(p) { self.h.send(Cmd::Text(p)); } }
}
pub struct Pane { pub doc: Option<u64>, pub v: View }
/// A selection runs between two places, each a page and a character.
#[derive(Clone, Copy, PartialEq)]
pub struct Sel { pub doc: u64, pub pane: usize, pub a: (u32, usize), pub b: (u32, usize) }
impl Sel { pub fn ends(&self) -> ((u32, usize), (u32, usize)) { if self.a <= self.b { (self.a, self.b) } else { (self.b, self.a) } } }
enum Drag { No, Text { by: u8, from: ((u32, usize), (u32, usize)) }, Pan { x: f32, y: f32 }, Bar { pane: usize, grab: f32 }, SideBar(f32), Split, Area { pane: usize, page: u32, from: (f32, f32) }, Edge }
pub struct Found { pub doc: u64, pub path: Option<PathBuf>, pub name: String, pub hit: Hit }
pub struct Peek { pub id: u32, pub at: (f32, f32), pub pane: usize, pub text: Option<String>, pub img: Option<Bits>, pub to: Option<(u32, f32)> }
#[derive(Clone, Copy, PartialEq)]
pub enum Focus { None, Search, PageNo, Notes }
struct Reading { doc: u64, voice: sys::Voice, queue: VecDeque<(u32, Vec<Rect>, String)>, now: Option<(u32, Vec<Rect>, String)>, asked: bool, next: (u32, usize) }

/// What other threads send to the window.
pub enum Msg { Doc(u64, Ev), Folder(u32, Option<(PathBuf, Vec<Hit>)>, usize, bool), Work(u64, Result<Work, String>), Spoken }

pub struct App {
    pub hwnd: HWND, pub dir: PathBuf, pub set: Settings, pub mem: Memory, base: PathBuf, pub gfx: Gfx, pub pal: Pal, pub fx: Vec<Fx>, pub size: (f32, f32), pub maxed: bool, pub full: bool, pub hidden: bool, pub cursor: Cell<u8>,
    pub docs: Vec<Doc>, pub panes: Vec<Pane>, pub act: usize, next: u64, pub cache: Cache<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>,
    pub pop: Option<Pop>, pub toast: Option<String>, pub focus: Focus, pub search: Field, pub pageno: Field, pub scope: u8, pub found: Vec<Found>, pub cur: Option<usize>, pub seek: u32, pub looked: (usize, bool), folder: Option<PathBuf>, cancel: Arc<AtomicU32>, jump: bool,
    pub sel: Option<Sel>, pub mark: Option<(usize, u32, Rect)>, pub area_mode: bool, drag: Drag, pub peek: Option<Peek>, peeks: u32, reading: Option<Reading>, pub filter: Option<u8>, pub nfind: Field, pub side_y: Ease, pub side_h: Cell<f32>,
    pub mouse: (f32, f32), pub hits: RefCell<Vec<(Rect, Act)>>, pub live: Cell<bool>, pub tip: RefCell<Option<(Rect, String)>>, hot: Option<Rect>, ticking: bool, high: Option<u16>, last_click: (u64, f32, f32, u8), pub quitting: bool, refs: Option<(u32, u32)>, note_next: bool, pub marker: bool, pub grip: Option<i64>, whole: bool, only: Option<String>, lost: Vec<String>, frame: Option<std::time::Instant>, pub show: f32, pub was_pop: bool, pub glide: bool, closed: Vec<PathBuf>, /** The goodbye is on screen */ bye: bool, pub tools: Vec<C>, pub link: bool, /** Where both views were, to scroll them together */ led: [(Option<u64>, f32, f32); 2],
}

impl App {
    /// `base` is the usual folder. The memory may be in another one.
    pub fn new(hwnd: HWND, base: PathBuf) -> Res<App> {
        let (dir, away) = memory::whereabouts(&base);
        let mut toast = away.map(|p| format!("The folder of the memory cannot be reached: {}. What you do now is kept here and joined to it later", p.display()));
        if dir != base && (base.join("settings.json").exists() || base.join("documents").exists()) && let Err(x) = Memory::new(base.clone()).move_to(&dir, &base) { toast = Some(format!("What was kept on this computer could not be joined to the memory: {x}")); }
        let mem = Memory::new(dir.clone());
        if let Err(x) = memory::upgrade(&mem, &dir) { toast = Some(format!("The notes of the last version could not be taken over: {x}")); }
        let read = |n: &str| std::fs::read(dir.join(n)).ok();
        let set = read("settings.json").map_or_else(Settings::default, |b| Settings::read(&b));
        *doc::INKS.write().unwrap() = set.inks.clone();
        let tools = set.bar.as_ref().map_or(USUAL.to_vec(), |l| l.iter().filter_map(|n| CMDS.iter().find(|c| format!("{:?}", c.0) == *n)).map(|c| c.0).collect());
        Ok(App {
            hwnd, dir, pal: palette(&set), set, mem, base, gfx: Gfx::new(hwnd).map_err(sys::e)?, fx: vec![], size: START, maxed: false, full: false, hidden: false, cursor: Cell::new(0), docs: vec![], panes: vec![Pane { doc: None, v: View::new(Fit::Width, 1, false) }], act: 0, next: 1, cache: Cache::default(),
            pop: None, toast, focus: Focus::None, search: Field::default(), pageno: Field::default(), scope: 0, found: vec![], cur: None, seek: 0, looked: (0, true), folder: None, cancel: Default::default(), jump: false, sel: None, mark: None, area_mode: false, drag: Drag::No, peek: None, peeks: 0, reading: None, filter: None, nfind: Field::default(), side_y: Ease::default(), side_h: Cell::new(0.0),
            mouse: (-1.0, -1.0), hits: Default::default(), live: Cell::new(true), tip: Default::default(), hot: None, ticking: false, high: None, last_click: (0, 0.0, 0.0, 0), quitting: false, refs: None, note_next: false, marker: false, grip: None, whole: false, only: None, lost: vec![], frame: None, show: 1.0, was_pop: false, glide: false, closed: vec![], bye: false, tools, link: false, led: Default::default(),
        })
    }
    pub fn dirty(&self) { unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); } }
    pub fn retheme(&mut self) { self.pal = palette(&self.set); dress(self.hwnd, self.pal.dark); self.dirty(); }
    pub fn save(&mut self) { let b = serde_json::to_vec_pretty(&self.set).unwrap_or_default(); if let Err(x) = doc::write_safely(&self.dir.join("settings.json"), &b) { self.say(format!("The settings could not be saved: {x}")); } }
    pub fn say(&mut self, t: impl Into<String>) {
        let t = t.into();
        crate::access::announce(self.hwnd, &t);
        self.toast = Some(t);
        unsafe { SetTimer(Some(self.hwnd), T_TOAST, 5000, None); }
        self.dirty();
    }
    fn announce(&self, t: &str) { crate::access::announce(self.hwnd, t); }

    // ------------------------------------------------------------ documents

    pub fn doc(&self, id: u64) -> Option<&Doc> { self.docs.iter().find(|d| d.id == id) }
    fn doc_mut(&mut self, id: u64) -> Option<&mut Doc> { self.docs.iter_mut().find(|d| d.id == id) }
    pub fn id(&self) -> Option<u64> { self.panes[self.act].doc }
    pub fn here(&self) -> Option<&Doc> { self.id().and_then(|i| self.doc(i)).filter(|d| d.ready()) }
    pub fn v(&self) -> &View { &self.panes[self.act].v }

    pub fn open(&mut self, path: &Path, page: Option<u32>) {
        let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
        if let Some(d) = self.docs.iter().find(|d| d.path == path && !matches!(d.state, State::Failed(_))) {
            let id = d.id;
            (self.bye, self.quitting) = (false, false);
            self.doc_mut(id).unwrap().closing = false;
            self.show_doc(id);
            if let Some(p) = page { self.go(p, 0.0, true); }
            return;
        }
        (self.bye, self.quitting) = (false, false);
        // A file that failed is tried again in the same tab.
        if let Some(i) = self.docs.iter().position(|d| d.path == path) { let id = self.docs[i].id; self.remove(id); }
        let id = self.next;
        self.next += 1;
        let hwnd = self.hwnd.0 as isize;
        let l = self.layout_for(self.act);
        let h = doc::open(path.clone(), l.clone(), Some(self.mem.clone()), move |e| crate::post(hwnd, Msg::Doc(id, e)));
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        self.docs.push(Doc { id, path, name, h, info: Info::default(), state: State::Loading, pages: HashMap::new(), asked: HashSet::new(), notes: vec![], dirty: false, rev: HashMap::new(), back: vec![], fwd: vec![], view: None, start: page, laid: Some(l), picks: vec![], progress: None, closing: false });
        self.show_doc(id);
    }
    /// The page size of a book whose text flows. It follows the window and the letter size.
    fn layout_for(&self, pane: usize) -> Layout {
        let a = self.area(pane);
        let em = EM[self.set.get(O::Size) as usize];
        let two = self.panes[pane].v.cols != 1;
        let measure = [30.0, 38.0, 48.0][self.set.get(O::Width) as usize] * em;
        let w = if two { (a.w - 48.0) / 2.0 } else { a.w - 32.0 };
        Layout { w: w.min(measure).max(200.0).floor(), h: (a.h - 32.0).max(200.0).floor(), em, css: self.set.css() }
    }
    pub fn show_doc(&mut self, id: u64) {
        let p = self.act;
        if self.panes[p].doc == Some(id) { return self.dirty(); }
        self.keep_view(p);
        self.panes[p].doc = Some(id);
        (self.sel, self.mark, self.peek) = (None, None, None);
        if let Some(v) = self.doc_mut(id).and_then(|d| d.view.take()) { self.panes[p].v = v; } else { self.panes[p].v = self.first_view(); }
        if self.scope == 0 && self.search.s.is_empty() { self.found.clear(); }
        self.focus = Focus::None;
        self.side_y.set(0.0);
        self.relay(p);
        self.watch();
        if self.scope == 0 && !self.search.s.is_empty() { self.look(false); }
        let t = self.doc(id).map(|d| d.title().to_string()).unwrap_or_default();
        self.announce(&t);
        self.dirty();
    }
    fn first_view(&self) -> View { View::new(match self.set.get(O::Fit) { 0 => Fit::Width, 1 => Fit::Page, _ => Fit::Real(1.0) }, self.set.get(O::Cols) + 1, self.set.get(O::Dir) == 1) }
    fn keep_view(&mut self, p: usize) { let v = self.panes[p].v.clone(); if let Some(d) = self.panes[p].doc.and_then(|i| self.doc_mut(i)) && d.ready() { d.view = Some(v); } }
    /// Only the document on screen looks for changes on disk.
    fn watch(&self) { for d in &self.docs { d.h.send(Cmd::Watch(!self.hidden && self.panes.iter().any(|p| p.doc == Some(d.id)))); } }

    fn remember(&mut self, id: u64) {
        let on = self.set.get(O::Place) == 1;
        self.closed_at(id);
        let v = self.panes.iter().find(|p| p.doc == Some(id)).map(|p| p.v.clone());
        let Some(d) = self.docs.iter().find(|d| d.id == id) else { return };
        let Some(v) = v.or(d.view.clone()).filter(|v| !v.rects.is_empty()) else { return };
        if !d.ready() || d.info.hash.is_empty() { return; }
        let (page, y) = v.place();
        let (fit, zoom) = match v.fit { Fit::Width => (0, 1.0), Fit::Page => (1, 1.0), Fit::Real(z) => (2, z) };
        let place = Place { page, y, zoom, fit, cols: v.cols, rot: v.rot, rtl: v.rtl, pages: d.info.sizes.len() as u32 };
        // Without a history the memory gets no names.
        let names = (self.set.get(O::Recent) == 1).then(|| (d.title().to_string(), d.info.author.clone(), d.path.to_string_lossy().into_owned()));
        let (pages, flows) = (place.pages, d.info.reflow);
        let _ = self.learn(id, |r| {
            if on { r.place = Some(place); }
            if let Some(n) = names { (r.title, r.author, r.file) = n; }
            (r.pages, r.flows, r.last) = (pages, flows, sys::now());
            if r.first == 0 { r.first = r.last; }
        });
    }
    /// Changes what the memory knows about an open document.
    fn learn(&mut self, id: u64, f: impl FnOnce(&mut Rec)) -> Res<()> {
        let mem = self.mem.clone();
        let Some(d) = self.doc_mut(id) else { return Ok(()) };
        d.info.rec = mem.edit(&d.info.hash, &d.info.words, f)?;
        Ok(())
    }
    /// What came back when a document is open again, from another place or without its marks.
    fn welcome(&mut self, id: u64, back: usize, loose: usize) {
        let Some(d) = self.doc(id) else { return };
        let r = &d.info.rec;
        let moved = !r.file.is_empty() && r.file != d.path.to_string_lossy();
        if !moved && back == 0 { return; }
        let some = |n: usize, one: &str| match n { 0 => None, 1 => Some(format!("1 {one}")), n => Some(format!("{n} {one}s")) };
        let l: Vec<String> = [(r.place.is_some() && self.set.get(O::Place) == 1).then(|| "your page".to_string()), some(r.marks.len(), "bookmark"), some(if d.info.pdf { back } else { r.notes.len() }, "mark"), r.work.is_some().then(|| "the reference".into())].into_iter().flatten().collect();
        if l.is_empty() { return; }
        let mut t = format!("Welcome back. From the memory: {}", l.join(", "));
        if back > 0 { t += ". Ctrl+S puts the marks into this PDF"; }
        if loose > 0 { t += &format!(". {loose} without their words stay in the memory"); }
        self.say(t);
    }
    fn save_places(&mut self) {
        for id in self.docs.iter().map(|d| d.id).collect::<Vec<_>>() { self.remember(id); }
        if self.set.get(O::Session) == 1 { self.set.session = self.docs.iter().map(|d| d.path.to_string_lossy().into_owned()).collect(); } else { self.set.session.clear(); }
    }
    /// The history learns how far the document was read.
    fn closed_at(&mut self, id: u64) {
        let v = self.panes.iter().find(|p| p.doc == Some(id)).map(|p| &p.v);
        let Some(d) = self.docs.iter().find(|d| d.id == id && d.ready()) else { return };
        let Some(v) = v.or(d.view.as_ref()).filter(|v| !v.rects.is_empty()) else { return };
        let (p, page, n) = (d.path.to_string_lossy(), v.now() + 1, d.info.sizes.len() as u32);
        if let Some(h) = self.set.history.iter_mut().find(|h| h.path == p) { (h.page, h.pages) = (page.min(n), n); }
    }
    pub fn restore_session(&mut self) { if self.set.get(O::Session) == 1 { for p in self.set.session.clone() { if Path::new(&p).exists() { self.open(Path::new(&p), None); } } } }

    pub fn close(&mut self, id: u64, sure: bool) {
        if !sure && self.save_first(Some(id)) { return; }
        self.remember(id);
        self.remove(id);
    }
    /// Saves what is open, or one document, before it closes. True when there is something to wait for.
    fn save_first(&mut self, id: Option<u64>) -> bool {
        // The user may want PDF files unchanged. Their marks are in the memory.
        if self.set.get(O::AutoSave) == 2 { return false; }
        let mut wait = false;
        for d in self.docs.iter_mut().filter(|d| (d.dirty || d.closing) && id.is_none_or(|i| i == d.id)) { wait = true; if !std::mem::replace(&mut d.closing, true) { d.h.send(Cmd::Save(None)); } }
        wait
    }
    fn remove(&mut self, id: u64) {
        let i = self.docs.iter().position(|d| d.id == id);
        if let Some(d) = i.map(|i| &self.docs[i]).filter(|d| d.ready()) { let p = d.path.clone(); self.closed.retain(|x| *x != p); self.closed.push(p); if self.closed.len() > 20 { self.closed.remove(0); } }
        self.docs.retain(|d| d.id != id);
        self.cache.forget(id);
        if self.reading.as_ref().is_some_and(|r| r.doc == id) { self.reading = None; }
        if self.scope < 2 { self.found.retain(|f| f.doc != id); self.cur = None; }
        self.sel = None;
        self.mark = None;
        let near = i.and_then(|i| self.docs.get(i.min(self.docs.len().saturating_sub(1)))).map(|d| d.id);
        for p in 0..self.panes.len() {
            if self.panes[p].doc != Some(id) { continue; }
            self.panes[p].doc = None;
            if let Some(n) = near { let was = self.act; self.act = p; self.show_doc(n); self.act = was; }
        }
        if near.is_none() && self.panes.len() > 1 { self.panes.truncate(1); self.act = 0; }
        self.watch();
        self.dirty();
    }
    /// Saves everything, says so for a moment and closes the window. Asking twice closes it at once.
    pub fn quit(&mut self) {
        if self.bye { return self.leave(); }
        self.quitting = true;
        self.pop = None;
        if self.save_first(None) { return; }
        self.reading = None;
        self.save_places();
        self.save();
        self.bye = true;
        if self.docs.is_empty() || self.set.get(O::Bye) == 0 && self.lost.is_empty() { return self.leave(); }
        // A message about a file that could not be changed stays longer.
        let t = if self.lost.is_empty() { "Saved automatically".to_string() } else { std::mem::take(&mut self.lost).join(". ") };
        let ms = if t.len() < 30 { 1000 } else { 4000 };
        self.say(t);
        unsafe { SetTimer(Some(self.hwnd), T_BYE, ms, None); }
    }
    pub fn leave(&mut self) {
        if !std::mem::take(&mut self.bye) { return; }
        // Something was marked while the message was there.
        if self.save_first(None) { return; }
        self.docs.clear();
        self.fx.push(Fx::Quit);
    }

    // ------------------------------------------------------------ answers from the threads

    pub fn message(&mut self, m: Msg) {
        match m {
            Msg::Doc(id, e) => self.event(id, e),
            Msg::Work(id, r) => {
                let Some(Pop::Source { doc, kind, f, busy, .. }) = &mut self.pop else { return };
                if *doc != id { return; }
                *busy = false;
                match r {
                    // What the register does not know stays as it was typed.
                    Ok(w) => { *kind = w.kind; for (f, p) in f.iter_mut().zip(&w.part) { if !p.is_empty() { *f = Field { all: false, ..Field::new(p) }; } } self.say("Found. Check it, then save it"); }
                    Err(x) => self.say(x),
                }
            }
            Msg::Spoken => { if let Some(r) = &mut self.reading { r.now = None; } self.speak(); }
            Msg::Folder(gen_, hit, seen, end) => {
                if gen_ != self.seek { return; }
                self.looked = (seen, end);
                if let Some((p, hits)) = hit { let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned(); if self.found.len() < 5000 { self.found.extend(hits.into_iter().map(|hit| Found { doc: 0, path: Some(p.clone()), name: name.clone(), hit })); } }
                if end { self.announce(&format!("{} results", self.found.len())); }
                self.dirty();
            }
        }
    }
    fn event(&mut self, id: u64, e: Ev) {
        if self.doc(id).is_none() { return; }
        match e {
            Ev::Opened(i) => {
                let old = self.doc(id).is_some_and(Doc::ready);
                let found = i.at;
                let n = i.sizes.len() as u32;
                let on = self.set.get(O::Place) == 1;
                let place = i.rec.place.clone().filter(|_| on);
                let waits = i.pdf && !i.rec.notes.is_empty();
                let first = self.first_view();
                let d = self.doc_mut(id).unwrap();
                let again = old.then(|| d.info.sizes.len() as u32);
                if old && i.hash.is_empty() { d.info.sizes = i.sizes; d.info.outline = i.outline; } else { d.info = *i; }
                d.pages.clear();
                d.asked.clear();
                d.state = State::Ready;
                let r = d.rev.get(&u32::MAX).copied().unwrap_or(0) + 1;
                d.rev.insert(u32::MAX, r + d.rev.values().copied().max().unwrap_or(0));
                let start = d.start.take();
                let reflow = d.info.reflow;
                let path = d.path.clone();
                self.sel = None;
                for p in 0..self.panes.len() {
                    if self.panes[p].doc != Some(id) { continue; }
                    if let Some(was) = again {
                        // New letters: the same part of the book, on another page number.
                        let (g, y) = self.panes[p].v.place();
                        let q = if let Some(f) = found { f } else if reflow { ((g as f32 + y.clamp(0.0, 1.0)) / was.max(1) as f32 * n as f32) as u32 } else { g };
                        self.lay(p);
                        self.panes[p].v.restore((q.min(n - 1), if reflow { -0.02 } else { y }));
                    } else {
                        let mut v = first.clone();
                        if let Some(s) = &place { v = View::new(match s.fit { 0 => Fit::Width, 1 => Fit::Page, _ => Fit::Real(s.zoom) }, s.cols.clamp(1, 3), s.rtl); v.rot = s.rot % 4; }
                        self.panes[p].v = v;
                        self.lay(p);
                        if let Some(g) = start { self.panes[p].v.go(g.min(n - 1), 0.0, true); }
                        else if let Some(s) = &place { let g = if reflow && s.pages != n { (s.page as u64 * n as u64 / s.pages.max(1) as u64) as u32 } else { s.page }; self.panes[p].v.restore((g.min(n - 1), s.y)); }
                    }
                }
                if again.is_none() {
                    // The marks of a PDF are compared first.
                    if !waits { self.welcome(id, 0, 0); }
                    if self.set.get(O::Recent) == 1 {
                        let p = path.to_string_lossy().into_owned();
                        let was = self.set.history.iter().position(|x| x.path == p).map(|i| self.set.history.remove(i));
                        let title = self.doc(id).map(|d| d.title().to_string()).unwrap_or_default();
                        self.set.history.insert(0, Seen { path: p, title, time: sys::now(), page: was.map_or(1, |w| w.page), pages: n });
                        self.set.history.truncate(300);
                        self.closed_at(id);
                        self.save();
                    }
                    self.flow();
                    if self.scope == 0 && !self.search.s.is_empty() && self.id() == Some(id) { self.look(false); }
                }
            }
            Ev::Locked(wrong) => {
                self.doc_mut(id).unwrap().state = State::Locked;
                self.pop = Some(Pop::Prompt { title: if wrong { "That password does not open it. Try again".into() } else { "This document has a password".into() }, hint: "Password".into(), f: Field::default(), then: Then::Password(id), secret: true });
            }
            Ev::Failed(x) => { self.doc_mut(id).unwrap().state = State::Failed(x.clone()); self.announce(&x); }
            Ev::Sizes(s) => {
                let keep: Vec<_> = self.panes.iter().map(|p| p.v.place()).collect();
                self.doc_mut(id).unwrap().info.sizes = s;
                for p in 0..self.panes.len() { if self.panes[p].doc == Some(id) { self.lay(p); self.panes[p].v.restore(keep[p]); } }
            }
            Ev::Tile(k, b) => self.cache.put(id, k, b),
            Ev::Page(n, p) => {
                let near: Vec<u32> = self.panes.iter().filter(|x| x.doc == Some(id)).map(|x| x.v.now()).collect();
                let d = self.doc_mut(id).unwrap();
                d.pages.insert(n, p);
                if d.pages.len() > 40 { let far: Vec<u32> = d.pages.iter().filter(|(k, p)| !p.ocr && near.iter().all(|n| n.abs_diff(**k) > 12)).map(|x| *x.0).collect(); for k in far { d.pages.remove(&k); d.asked.remove(&k); } }
            }
            Ev::Hits(s, hits, done) => {
                if s != self.seek { return; }
                let total = self.doc(id).map_or(0, |d| d.info.sizes.len());
                self.looked = (done as usize, done as usize >= total);
                if !hits.is_empty() && self.found.len() < 5000 {
                    let name = self.doc(id).map(|d| d.title().to_string()).unwrap_or_default();
                    let rank = |i: u64| self.docs.iter().position(|d| d.id == i);
                    let (r, page, n) = (rank(id), hits[0].page, hits.len());
                    let at = self.found.partition_point(|f| (rank(f.doc), f.hit.page) < (r, page));
                    self.found.splice(at..at, hits.into_iter().map(|hit| Found { doc: id, path: None, name: name.clone(), hit }));
                    match &mut self.cur { Some(c) if *c >= at => *c += n, None if self.jump => { self.jump = false; self.go_hit(at); } _ => {} }
                }
                if self.looked.1 && (self.scope == 0 || self.docs.last().is_some_and(|d| d.id == id)) { let t = if self.found.is_empty() { "Nothing found".into() } else { format!("{} results", self.found.len()) }; self.announce(&t); }
            }
            Ev::Notes(n) => {
                let d = self.doc_mut(id).unwrap();
                d.picks.retain(|i| n.iter().any(|n| n.id == *i));
                d.notes = n;
            }
            Ev::Made(ids) => if std::mem::take(&mut self.note_next) && self.id() == Some(id) && let Some(i) = ids.last() { self.run(Act::NoteEdit(*i)); },
            Ev::Number(n) => if let (Some(n), Some(Pop::Source { doc, f, .. })) = (n, &mut self.pop) && *doc == id && let Some(l) = f.last_mut() && l.s.is_empty() { *l = Field { all: false, ..Field::new(&n) }; }
            Ev::Dirty(on) => {
                let auto = self.set.get(O::AutoSave) == 1;
                let d = self.doc_mut(id).unwrap();
                d.dirty = on;
                if on && auto { unsafe { SetTimer(Some(self.hwnd), T_SAVE, 2500, None); } }
            }
            Ev::Redraw(p) => { let d = self.doc_mut(id).unwrap(); let r = d.rev.values().copied().max().unwrap_or(0) + 1; d.rev.insert(p.unwrap_or(u32::MAX), r); }
            Ev::Copied(t, _) => self.copied(id, t),
            Ev::Speak(list) => { if let Some(r) = &mut self.reading && r.doc == id { r.asked = false; if list.is_empty() && r.queue.is_empty() { self.reading = None; self.say("There is no text to read here"); } else { if let Some(l) = list.last() { r.next = (l.0 + 1, 0); } r.queue.extend(list); if r.now.is_none() { self.speak(); } } } }
            Ev::Table(t) => {
                let tsv = t.iter().map(|r| r.join("\t")).collect::<Vec<_>>().join("\n");
                let esc = |s: &String| s.replace('&', "&amp;").replace('<', "&lt;");
                let html = format!("<table>{}</table>", t.iter().map(|r| format!("<tr>{}</tr>", r.iter().map(|c| format!("<td>{}</td>", esc(c))).collect::<String>())).collect::<String>());
                let m = format!("Copied a table of {} rows and {} columns", t.len(), t.first().map_or(0, Vec::len));
                let r = sys::copy_text(self.hwnd, &tsv, Some(&html));
                self.say(r.map_or_else(|x| x, |_| m));
            }
            Ev::Picture(b) => { let r = sys::copy_png(self.hwnd, &b); self.say(r.map_or_else(|x| x, |_| "Copied the picture".into())); }
            Ev::Peek(n, r) => if let Some(p) = &mut self.peek && p.id == n { match r { Some((page, y, b)) => { p.to = Some((page, y)); p.img = Some(b); } None if p.text.is_none() => self.peek = None, None => {} } },
            Ev::Known(h) => self.doc_mut(id).unwrap().info.hash = h,
            Ev::Back(n, loose) => self.welcome(id, n, loose),
            Ev::Say(x) => { let d = self.doc_mut(id).unwrap(); d.progress = None; self.say(x); }
            Ev::Saved(to) => {
                let d = self.doc_mut(id).unwrap();
                let closing = std::mem::take(&mut d.closing);
                if to.is_none() { d.dirty = false; }
                if self.quitting { self.quit(); } else if closing { self.close(id, true); self.say("Saved automatically"); } else if self.set.get(O::AutoSave) != 1 || to.is_some() { self.say("Saved"); }
            }
            Ev::Unsaved(x, safe) => {
                let d = self.doc_mut(id).unwrap();
                let (closing, t) = (std::mem::take(&mut d.closing), d.title().to_string());
                if !closing { self.say(x); }
                else if safe {
                    d.dirty = false;
                    let t = format!("{t} could not be changed. Its marks are safe in the memory");
                    if self.quitting { self.lost.push(t); self.quit(); } else { self.close(id, true); self.say(t); }
                } else {
                    // Only here something would be lost, so the user decides.
                    self.quitting = false;
                    self.show_doc(id);
                    self.list("These marks could not be saved", None, vec![item('\u{e792}', "Save a copy", "", Act::Cmd(C::SaveAs)), item('\u{e74d}', "Close and lose the new marks", "", Act::Closing(id)), item('\u{e711}', "Go back", "Esc", Act::Cancel)]);
                    self.say(x);
                }
            }
            Ev::Ocr(n, total) => {
                let done = n >= total;
                self.doc_mut(id).unwrap().progress = (!done).then_some((n, total));
                if done { self.say(if total == 1 { "The text of this page can now be selected and searched".into() } else { format!("The text of {total} pages can now be selected and searched") }); if !self.search.s.is_empty() { self.look(false); } }
            }
        }
        self.dirty();
    }

    // ------------------------------------------------------------ layout

    /// Every measure that follows the spacing: first the compact one, then the roomy one.
    pub fn dim(&self, compact: f32, roomy: f32) -> f32 { if self.set.get(O::Spacing) == 1 { roomy } else { compact } }
    pub fn m(&self) -> f32 { self.dim(4.0, 8.0) }
    /// A button in the rows on top and in the side panel
    pub fn btn(&self) -> f32 { self.dim(28.0, 32.0) }
    /// The row of tabs, and the toolbar
    pub fn row(&self) -> f32 { self.btn() + 8.0 }
    pub fn tall(&self) -> f32 { self.dim(36.0, 44.0) }
    pub fn item_h(&self) -> f32 { self.dim(32.0, 36.0) }
    /// A line of the settings
    pub fn srow(&self) -> f32 { self.dim(52.0, 64.0) }
    /// A line of the contents
    pub fn line(&self) -> f32 { self.dim(28.0, 32.0) }
    /// A card in the lists of notes, of the history and of results, with the room below it
    pub fn card(&self) -> f32 { match self.set.side { Some(2) => self.dim(72.0, 84.0), Some(4) => self.dim(52.0, 60.0), _ => self.dim(48.0, 56.0) } }
    /// Where the side panel goes on below its tabs, and from one row there to the next
    pub fn hd(&self) -> f32 { self.dim(40.0, 52.0) }
    pub fn step(&self) -> f32 { self.btn() + self.m() }
    pub fn chrome(&self) -> f32 { if self.full { 0.0 } else { 3.0 * self.m() + self.row() + self.tall() } }
    pub fn on_right(&self) -> bool { self.set.get(O::Panel) == 1 }
    pub fn side_rect(&self) -> Option<Rect> { self.set.side.filter(|_| !self.full).map(|_| { let (m, y, w) = (self.m(), self.chrome(), self.set.side_w.clamp(240.0, (self.size.0 * 0.5).max(240.0))); Rect::new(if self.on_right() { self.size.0 - m - w } else { m }, y, w, self.size.1 - y - m) }) }
    /// The part of the window for one of the views.
    pub fn area(&self, pane: usize) -> Rect {
        let r = self.room();
        if self.panes.len() < 2 { return r; }
        let g = self.divide();
        match (self.stacked(), pane) { (false, 0) => Rect::new(r.x, r.y, g.x - r.x, r.h), (false, _) => Rect::new(g.right(), r.y, r.right() - g.right(), r.h), (true, 0) => Rect::new(r.x, r.y, r.w, g.y - r.y), (true, _) => Rect::new(r.x, g.bottom(), r.w, r.bottom() - g.bottom()) }
    }
    /// All the room for documents
    fn room(&self) -> Rect {
        let (y, w) = (self.chrome(), self.side_rect().map_or(0.0, |r| r.w + self.m()));
        Rect::new(if self.on_right() { 0.0 } else { w }, y, self.size.0 - w, self.size.1 - y)
    }
    pub fn stacked(&self) -> bool { self.set.get(O::Views) == 1 }
    /// The room between two views
    pub fn divide(&self) -> Rect {
        let (r, k) = (self.room(), self.set.split.clamp(0.2, 0.8));
        if self.stacked() { Rect::new(r.x, r.y + ((r.h - GAP) * k).round(), r.w, GAP) } else { Rect::new(r.x + ((r.w - GAP) * k).round(), r.y, GAP, r.h) }
    }
    pub fn on_split(&self, x: f32, y: f32) -> bool { self.panes.len() > 1 && self.divide().has(x, y) }
    /// The other view goes as far as the active one did, however it moved.
    pub fn follow(&mut self) {
        if self.panes.len() < 2 { self.link = false; }
        if !self.link { return; }
        let at = |p: &Pane| (p.doc, p.v.total.1, p.v.y.v);
        let (a, b) = (self.act, 1 - self.act);
        let (was, now) = (self.led[a], at(&self.panes[a]));
        if (was.0, was.1) == (now.0, now.1) && was.2 != now.2 && !self.panes[b].v.rects.is_empty() {
            let d = (now.2 - was.2) / self.panes[a].v.percent().max(0.01);
            let v = &mut self.panes[b].v;
            v.y.set((v.y.v + d * v.percent()).clamp(0.0, v.most().1));
        }
        self.led = [at(&self.panes[0]), at(&self.panes[1])];
    }
    fn lay(&mut self, p: usize) {
        let (a, s) = (self.area(p), self.gfx.s);
        let Some(d) = self.panes[p].doc.and_then(|i| self.docs.iter().find(|d| d.id == i)).filter(|d| d.ready()) else { self.panes[p].v.rects.clear(); return };
        let v = &mut self.panes[p].v;
        if d.info.reflow { v.fit = Fit::Real(0.75); } // one point of the book is one unit of the screen
        v.lay(&d.info.sizes, ((a.w * s).round(), (a.h * s).round()), s);
    }
    fn relay(&mut self, p: usize) { let k = self.panes[p].v.place(); self.lay(p); self.panes[p].v.restore(k); }
    /// After any change of size: every page finds its place, and flowing books are set again a moment later.
    pub fn arrange(&mut self) {
        for p in 0..self.panes.len() { self.relay(p); }
        unsafe { SetTimer(Some(self.hwnd), T_FLOW, 180, None); }
        self.dirty();
    }
    pub fn flow(&mut self) {
        for p in 0..self.panes.len() {
            let l = self.layout_for(p);
            // A book shown twice keeps the size of the first view.
            if self.panes[..p].iter().any(|q| q.doc == self.panes[p].doc) { continue; }
            let at = if self.panes[p].v.rects.is_empty() { 0 } else { self.panes[p].v.now() };
            if let Some(d) = self.panes[p].doc.and_then(|i| self.doc_mut(i)) && d.ready() && d.info.reflow && d.laid.as_ref() != Some(&l) { d.laid = Some(l.clone()); d.h.send(Cmd::Layout(l, at)); }
        }
    }
    pub fn tone(&self) -> u8 { self.set.get(O::Paper) }

    /// Asks for what is on screen, then for what will be needed next.
    pub fn want(&mut self) {
        let tone = self.tone();
        let mut lists: HashMap<u64, Vec<Key>> = HashMap::new();
        let mut later: Vec<(u64, Key)> = vec![];
        for p in 0..self.panes.len() {
            let Some(id) = self.panes[p].doc else { continue };
            let Some(i) = self.docs.iter().position(|d| d.id == id && d.ready()) else { continue };
            let v = &self.panes[p].v;
            let (seen, n) = (v.seen(), v.rects.len() as u32);
            for g in seen.clone() {
                for (k, _) in v.tiles(g, tone, self.docs[i].rev_of(g)) { if !self.cache.has(id, &k) { lists.entry(id).or_default().push(k); } }
                self.docs[i].want_text(g);
            }
            for g in [seen.end, seen.start.wrapping_sub(1)] { if g < n { let r = v.rects[g as usize]; if doc::tiles(r.w as i32, r.h as i32) == (1, 1) { let k = v.tiles(g, tone, self.docs[i].rev_of(g))[0].0; if !self.cache.has(id, &k) { later.push((id, k)); } } } }
        }
        for (id, k) in self.thumbs() { if !self.cache.has(id, &k.0) { lists.entry(id).or_default().push(k.0); } }
        for (id, k) in later { lists.entry(id).or_default().push(k); }
        for d in &self.docs { d.h.ask(lists.remove(&d.id).unwrap_or_default()); }
    }
    /// The small pages in the side panel: key and place in units.
    pub fn thumbs(&self) -> Vec<(u64, (Key, Rect))> {
        let (Some(1), Some(b), Some(d)) = (self.set.side, self.side_body(), self.here()) else { return vec![] };
        let (tw, th) = self.thumb_size(&b);
        let cols = 2;
        let row = th + 32.0;
        let first = (self.side_y.v / row) as usize * cols;
        (first..d.info.sizes.len().min(first + (b.h / row) as usize * cols + 2 * cols)).map(|i| {
            let (w, h) = d.info.sizes[i];
            let k = (tw / w).min(th / h);
            let (x, y) = (b.x + 8.0 + (i % cols) as f32 * (tw + 16.0), b.y + 8.0 + (i / cols) as f32 * row - self.side_y.v);
            let r = Rect::new(x + (tw - w * k) / 2.0, y + (th - h * k) / 2.0, w * k, h * k);
            let key = Key { page: i as u32, scale: ((k * self.gfx.s * 1000.0) as u32).max(1), rot: 0, tone: self.tone(), tx: 0, ty: 0, rev: d.rev_of(i as u32) };
            (d.id, (key, r))
        }).collect()
    }
    pub fn thumb_size(&self, b: &Rect) -> (f32, f32) { let w = ((b.w - 32.0) / 2.0).floor(); (w, (w * 1.4).floor()) }
    /// The list inside the side panel.
    pub fn side_body(&self) -> Option<Rect> { self.side_rect().map(|r| { let top = self.hd() + match self.set.side { Some(2) => 2.0 * self.step() + 4.0, Some(4) => self.btn() + 12.0, Some(3) => self.btn() + 20.0, _ => 4.0 }; Rect::new(r.x + 12.0, r.y + top, r.w - 24.0, (r.h - top - 12.0).max(0.0)) }) }

    // ------------------------------------------------------------ moving

    pub fn go(&mut self, page: u32, y: f32, keep: bool) {
        let p = self.act;
        let at = self.panes[p].v.place();
        if let Some(d) = self.panes[p].doc.and_then(|i| self.doc_mut(i)) && keep && at.0 != page { d.back.push(at); d.fwd.clear(); if d.back.len() > 100 { d.back.remove(0); } }
        self.panes[p].v.go(page, y, false);
        self.slide(p);
        self.peek = None;
        self.dirty();
    }
    /// A near place is reached by moving, a far one at once.
    fn slide(&mut self, p: usize) { let v = &mut self.panes[p].v; if !sys::motion() || (v.y.to - v.y.v).abs() > v.area.1 * 1.5 { v.y.v = v.y.to; } else { self.animate(); } }
    fn history(&mut self, back: bool) {
        let p = self.act;
        let at = self.panes[p].v.place();
        let Some(d) = self.panes[p].doc.and_then(|i| self.doc_mut(i)) else { return };
        let to = if back { d.back.pop() } else { d.fwd.pop() };
        let Some(to) = to else { return };
        if back { d.fwd.push(at); } else { d.back.push(at); }
        self.panes[p].v.restore(to);
        self.dirty();
    }
    fn scroll(&mut self, dx: f32, dy: f32) {
        let smooth = sys::motion();
        let v = &mut self.panes[self.act].v;
        v.x.to += dx;
        v.y.to += dy;
        v.bound();
        if !smooth { v.x.v = v.x.to; v.y.v = v.y.to; }
        if self.peek.take().is_some() { self.dirty(); }
        self.wake();
    }
    /// The main loop draws frame after frame while this is on. The empty message wakes it.
    pub fn animate(&mut self) { self.wake(); self.dirty(); }
    fn wake(&mut self) { if !self.ticking { self.ticking = true; self.frame = None; unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(Some(self.hwnd), 0, Default::default(), Default::default()); } } }
    pub fn moving(&self) -> bool { self.ticking && !self.hidden }
    pub fn tick(&mut self) {
        let now = std::time::Instant::now();
        let dt = self.frame.replace(now).map_or(0.016, |f| (now - f).as_secs_f32()).clamp(0.001, 0.05);
        let k = 1.0 - (-dt / 0.055).exp();
        if self.glide {
            let speed = [18.0, 32.0, 55.0, 90.0][self.set.get(O::Glide) as usize] * self.gfx.s;
            let v = &mut self.panes[self.act].v;
            let m = v.most().1;
            v.y.set((v.y.v + speed * dt).min(m));
            if v.y.v >= m { self.glide = false; self.say("The end"); }
        }
        // While only pages move, only their place is drawn again.
        let whole = self.side_y.v != self.side_y.to || self.pop.is_some() || self.peek.is_some() || self.panes.len() > 1;
        let page = self.v().now();
        let mut on = self.side_y.step(k) | self.glide;
        for p in &mut self.panes { on |= p.v.x.step(k); on |= p.v.y.step(k); }
        if self.pop.is_some() && self.show < 1.0 { self.show = (self.show + dt / 0.13).min(1.0); on = true; }
        self.ticking = on;
        if whole || self.here().is_none() || self.v().now() != page { return self.dirty(); }
        let (a, s) = (self.area(self.act), self.gfx.s);
        let r = windows::Win32::Foundation::RECT { left: (a.x * s) as i32, top: (a.y * s) as i32, right: (a.right() * s).ceil() as i32, bottom: (a.bottom() * s).ceil() as i32 };
        unsafe { let _ = InvalidateRect(Some(self.hwnd), Some(&r), false); }
    }
    fn stop_glide(&mut self) -> bool { std::mem::take(&mut self.glide) }
    fn page_step(&mut self, d: i32) {
        let h = self.v().area.1;
        let (y, most) = (self.v().y.to, self.v().most().1);
        // Paging through a page that fits turns it, a taller one scrolls first.
        if matches!(self.v().fit, Fit::Page) || self.here().is_some_and(|d| d.info.reflow) { return self.turn(d); }
        if d > 0 && y < most || d < 0 && y > 0.0 { self.scroll(0.0, d as f32 * (h - 48.0 * self.gfx.s)); }
    }
    fn turn(&mut self, d: i32) { if self.v().rects.is_empty() { return; } let p = self.act; self.panes[p].v.turn(d); self.slide(p); let t = self.here().map(|d| format!("Page {}", d.label(self.v().now()))).unwrap_or_default(); self.announce(&t); self.peek = None; self.dirty(); }
    fn zoom(&mut self, k: f32, at: Option<(f32, f32)>) {
        let Some(d) = self.here() else { return };
        if d.info.reflow { let v = (self.set.get(O::Size) as i32 + if k > 1.0 { 1 } else { -1 }).clamp(0, EM.len() as i32 - 1) as u8; return self.choose(O::Size, v); }
        let sizes = d.info.sizes.clone();
        let (p, s, a) = (self.act, self.gfx.s, self.area(self.act));
        let v = &mut self.panes[p].v;
        let z = v.percent() * k;
        let c = at.map_or((v.area.0 / 2.0, v.area.1 / 3.0), |m| ((m.0 - a.x) * s, (m.1 - a.y) * s));
        // Near 100 % the size becomes exact.
        v.zoom(&sizes, if (z - 1.0).abs() < 0.04 { 1.0 } else { z }, c);
        self.peek = None;
        self.dirty();
    }
    fn fit(&mut self, f: Fit) { let p = self.act; self.panes[p].v.fit = f; self.relay(p); self.dirty(); }
    fn choose(&mut self, o: O, v: u8) {
        self.set.put(o, v);
        match o {
            O::Colours | O::Light => self.retheme(),
            O::Letters | O::Size | O::Lines | O::Width => self.flow(),
            O::Place if v == 0 => if let Err(x) = self.mem.no_places() { self.say(format!("The memory could not be written: {x}")); },
            O::Recent if v == 0 => self.set.history.clear(),
            O::Session if v == 0 => self.set.session.clear(),
            O::Fit => { let f = self.first_view().fit; self.fit(f); }
            O::Cols => { let p = self.act; self.panes[p].v.cols = v + 1; self.arrange(); }
            O::Spacing | O::Panel | O::Views => self.arrange(),
            O::Dir => { let p = self.act; self.panes[p].v.rtl = v == 1; self.relay(p); }
            O::Whole if !self.search.s.is_empty() => self.look(false),
            _ => {}
        }
        self.save();
        self.dirty();
    }

    // ------------------------------------------------------------ searching

    /// Starts the search again. `jump` moves to the first result after this page.
    fn look(&mut self, jump: bool) {
        self.seek += 1;
        self.cancel.store(self.seek, Ordering::Relaxed);
        self.found.clear();
        (self.cur, self.jump, self.looked) = (None, jump, (0, false));
        self.side_y.set(0.0);
        let (q, whole, id) = (self.search.s.trim().to_string(), self.set.get(O::Whole) == 1, self.seek);
        if q.is_empty() { self.looked.1 = true; for d in &self.docs { d.h.send(Cmd::StopSearch); } return self.dirty(); }
        match self.scope {
            0 => { let from = if self.v().rects.is_empty() { 0 } else { self.v().now() }; for d in &self.docs { d.h.send(if Some(d.id) == self.panes[self.act].doc && d.ready() { Cmd::Search(id, q.clone(), whole, from) } else { Cmd::StopSearch }); } }
            1 => for d in &self.docs { if d.ready() { d.h.send(Cmd::Search(id, q.clone(), whole, 0)); } },
            _ => {
                let Some(f) = self.folder.clone() else { return self.fx.push(Fx::Folder) };
                if q.chars().count() < 3 { self.looked.1 = true; return self.dirty(); }
                let (hwnd, cancel, l) = (self.hwnd.0 as isize, self.cancel.clone(), self.layout_for(self.act));
                std::thread::spawn(move || {
                    // Fast typing starts many searches, and only the last one goes on.
                    std::thread::sleep(std::time::Duration::from_millis(350));
                    let ok = || cancel.load(Ordering::Relaxed) == id;
                    let mut last = 0;
                    if ok() { doc::search_folder(f, q, whole, l, |r, seen| { last = seen; if ok() { crate::post(hwnd, Msg::Folder(id, r.map(|r| (r.0.to_path_buf(), r.1)), seen, false)); true } else { false } }); }
                    if ok() { crate::post(hwnd, Msg::Folder(id, None, last, true)); }
                });
            }
        }
        self.dirty();
    }
    pub fn folder_chosen(&mut self, p: Option<PathBuf>) { match p { Some(p) => { self.folder = Some(p); self.scope = 2; self.set.side = Some(3); self.focus = Focus::Search; self.arrange(); self.look(false); } None => { if self.folder.is_none() { self.scope = 0; } self.dirty(); } } }
    pub fn folder_name(&self) -> Option<String> { self.folder.as_ref().map(|f| f.file_name().map_or(f.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())) }
    fn go_hit(&mut self, i: usize) {
        let Some(f) = self.found.get(i) else { return };
        self.cur = Some(i);
        let (id, page, b, path, line) = (f.doc, f.hit.page, f.hit.boxes.first().copied(), f.path.clone(), f.hit.line.clone());
        if let Some(p) = path {
            // In a folder the document opens at the page, and the same words are searched in it.
            let keep = std::mem::take(&mut self.found);
            self.open(&p, Some(page));
            (self.found, self.cur) = (keep, Some(i));
            return;
        }
        if self.id() != Some(id) { let keep = std::mem::take(&mut self.found); self.show_doc(id); self.found = keep; }
        self.cur = Some(i);
        let at = self.v().place();
        if let Some(d) = self.doc_mut(id) && at.0 != page { d.back.push(at); }
        let p = self.act;
        if let Some(b) = b { self.panes[p].v.show(page, &b); } else { self.panes[p].v.go(page, 0.0, true); }
        self.announce(&line);
        self.dirty();
    }
    fn step_hit(&mut self, d: i32) {
        if self.found.is_empty() { return if self.search.s.is_empty() { self.focus_search() } else { self.say("Nothing found") }; }
        let n = self.found.len() as i32;
        let i = match self.cur { Some(c) => (c as i32 + d).rem_euclid(n) as usize, None => 0 };
        self.go_hit(i);
        // The side panel follows the result.
        if self.set.side == Some(3) && let Some(b) = self.side_body() { let y = i as f32 * 56.0; if y < self.side_y.to || y + 56.0 > self.side_y.to + b.h { self.side_y.set((y - b.h / 3.0).clamp(0.0, (self.side_h.get() - b.h).max(0.0))); } }
    }
    fn focus_search(&mut self) { self.focus = Focus::Search; self.search.all = !self.search.s.is_empty(); self.search.at = self.search.s.len(); self.dirty(); }

    // ------------------------------------------------------------ marks, copying, reading aloud

    fn copy(&mut self, with_ref: bool) {
        let Some(s) = self.sel else { return self.say("Select some text first") };
        let (a, b) = s.ends();
        self.refs = with_ref.then(|| pages_of(a, b));
        if let Some(d) = self.doc(s.doc) { d.h.send(Cmd::Copy(a, b)); }
    }
    fn copied(&mut self, id: u64, t: String) {
        if t.is_empty() { return self.say("There is no text here"); }
        if let (Some(p), Some(d)) = (self.refs.take(), self.doc(id)) { let q = self.quotation(d, &t, p); return self.put_ref(d.id, vec![q], "Copied with its reference"); }
        let r = sys::copy_text(self.hwnd, &t, None);
        self.say(r.map_or_else(|x| x, |_| "Copied".into()));
    }

    // ------------------------------------------------------------ references

    /// What is known about a document: what the reader saved, or else what the file says about itself.
    fn work(&self, d: &Doc) -> Work {
        if let Some(w) = &d.info.rec.work { return w.clone(); }
        let mut w = Work { kind: if d.info.reflow { 1 } else { 4 }, ..Work::default() };
        let t = d.title();
        w.set(P::Title, if d.info.title.is_empty() { t.rsplit_once('.').map_or(t, |t| t.0) } else { t });
        w.set(P::Authors, cite::authors(&d.info.author));
        // The date of a PDF is often the day of a scan or a download, so it is not taken for the year of publication.
        if d.info.reflow { w.set(P::Year, d.info.year.clone()); }
        w
    }
    fn style(&self) -> u8 { self.set.get(O::Cites) }
    /// The printed page numbers. A book without fixed pages gives the chapter.
    fn at(&self, d: &Doc, (a, b): (u32, u32)) -> At {
        if d.info.reflow { return d.info.outline.iter().rfind(|h| h.page <= a).map_or(At::Nowhere, |h| At::Part(h.title.trim().into())); }
        let (a, b) = (d.label(a), d.label(b.min(d.info.sizes.len() as u32 - 1)));
        if a == b { At::Page(a, false) } else { At::Page(format!("{a}–{b}"), true) }
    }
    fn quotation(&self, d: &Doc, t: &str, p: (u32, u32)) -> String { let c = cite::cite(&self.work(d), self.style(), &self.at(d, p), text::language(t)); if t.is_empty() { c } else { quoted(t, &c, self.style() == 2) } }
    /// Copies lines for a text program: plain, and with italics. The full reference comes last when the reader wants it.
    fn put_ref(&mut self, id: u64, mut l: Vec<String>, done: &str) {
        let Some(w) = self.doc(id).map(|d| self.work(d)) else { return };
        if self.set.get(O::After) == 1 { l.push(cite::entry(&w, self.style())); }
        let gaps = [(P::Authors, "author"), (P::Year, "year")].into_iter().filter(|g| w.get(g.0).is_empty()).map(|g| g.1).collect::<Vec<_>>().join(" and ");
        self.put_rich(&l.join("\n\n"), &if gaps.is_empty() { done.into() } else { format!("{done}. The {gaps} is not known: add it with {}", self.keys_of(C::Source)) });
    }
    fn put_rich(&mut self, t: &str, done: &str) { let r = sys::copy_text(self.hwnd, &cite::plain(t), Some(&cite::html(t))); self.say(r.map_or_else(|x| x, |_| done.into())); }
    fn source(&mut self) {
        let Some(d) = self.here() else { return };
        let w = self.work(d);
        d.h.send(Cmd::Number);
        self.pop = Some(Pop::Source { doc: d.id, kind: w.kind, f: w.part.iter().map(|p| Field { all: false, ..Field::new(p) }).collect(), at: P::Link as usize, busy: false });
        self.announce("The reference of this document. DOI or ISBN");
    }
    pub fn source_done(&mut self) {
        let Some(Pop::Source { doc, kind, f, .. }) = self.pop.take() else { return };
        let mut w = Work { kind, ..Work::default() };
        for (p, f) in w.part.iter_mut().zip(&f) { *p = f.s.trim().to_string(); }
        let r = self.learn(doc, |r| r.work = Some(w));
        self.say(r.map_or_else(|x| format!("The memory could not be written: {x}"), |_| "The reference is saved".into()));
    }
    fn online(&mut self) {
        let Some(Pop::Source { doc, f, busy, .. }) = &mut self.pop else { return };
        let (id, n, hwnd) = (*doc, f[P::Link as usize].s.trim().to_string(), self.hwnd.0 as isize);
        if *busy || n.is_empty() { return if n.is_empty() { self.say("Write the DOI or the ISBN first") }; }
        *busy = true;
        std::thread::spawn(move || crate::post(hwnd, Msg::Work(id, cite::look_up(&n))));
        self.say("Asking the public register");
    }
    /// The fields of the reference that this type of document has.
    pub fn parts(kind: u8) -> Vec<usize> { [P::Link, P::Authors, P::Title, P::Within, P::Editors, P::Year, P::Volume, P::Issue, P::Pages, P::Publisher, P::Place].map(|p| p as usize).into_iter().filter(|p| match kind { 0 => *p != P::Editors as usize, 2 => *p != P::Volume as usize && *p != P::Issue as usize, _ => ![P::Within, P::Editors, P::Volume, P::Issue, P::Pages].iter().any(|x| *x as usize == *p) }).collect() }
    fn part(&mut self, p: usize) { if let Some(Pop::Source { at, f, .. }) = &mut self.pop { *at = p; f[p].at = f[p].s.len(); f[p].all = !f[p].s.is_empty(); let t = format!("{}: {}", cite::NAMES[p], f[p].s); self.announce(&t); } }
    fn highlight(&mut self, kind: u8, note: bool) {
        let Some(s) = self.sel.take() else { return self.say("Select some text, then press the number of a colour") };
        let (a, b) = s.ends();
        let name = self.kind_name(kind).to_string();
        let style = self.set.get(O::Style);
        self.note_next = note;
        self.set.pen = kind;
        if let Some(d) = self.doc_mut(s.doc) { d.h.send(Cmd::Mark(a, b, kind, style)); }
        self.announce(&format!("Marked as {name}"));
        self.dirty();
    }

    // ------------------------------------------------------------ marks that are chosen

    /// The colour of the highlighter.
    pub fn pen(&self) -> u8 { let p = self.pens(); p.iter().find(|p| p.0 == self.set.pen).map_or(p[0].0, |p| p.0) }
    pub fn picked(&self) -> Vec<&Note> { self.here().map_or(vec![], |d| d.notes.iter().filter(|n| d.picks.contains(&n.id)).collect()) }
    /// The marks in the side panel, in its order.
    pub fn shown_notes(&self) -> Vec<&Note> { self.here().map_or(vec![], |d| d.notes.iter().filter(|n| self.shows(d, n)).collect()) }
    /// Every word of the search is in the quotation, the note, its tags, its meaning or its page.
    fn shows(&self, d: &Doc, n: &Note) -> bool {
        if self.filter.is_some_and(|f| f != n.kind) { return false; }
        if self.nfind.s.trim().is_empty() { return true; }
        let t = text::fold_str(&format!("{} {} {} p. {}", n.quote, n.text, self.kind_name(n.kind), d.label(n.page)));
        text::fold_str(&self.nfind.s).split_whitespace().all(|w| t.contains(w))
    }
    /// All tags of the document, the most used first.
    fn all_tags(&self) -> Vec<(String, usize)> {
        let mut v: Vec<(String, usize)> = vec![];
        for t in self.here().iter().flat_map(|d| &d.notes).flat_map(Note::tags) { match v.iter_mut().find(|x| x.0 == t) { Some(x) => x.1 += 1, None => v.push((t, 1)) } }
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }
    fn find_note(&mut self, q: Option<String>) { if self.set.side != Some(2) { self.side(2); } if let Some(q) = q { self.nfind = Field { all: false, ..Field::new(&q) }; } self.nfind.all = !self.nfind.s.is_empty(); self.focus = Focus::Notes; self.side_y.set(0.0); self.dirty(); }
    fn pick(&mut self, ids: Vec<i64>) {
        if let Some(d) = self.id().and_then(|i| self.doc_mut(i)) { d.picks = ids; }
        (self.sel, self.mark, self.peek) = (None, None, None);
        let p = self.picked();
        let t = match p[..] { [] => String::new(), [n] => format!("{}: {}", self.kind_name(n.kind), n.quote), _ => format!("{} marks", p.len()) };
        if !t.is_empty() { self.announce(&t); }
        self.dirty();
    }
    fn toggle_pick(&mut self, id: i64) { let mut p = self.here().map_or(vec![], |d| d.picks.clone()); if p.contains(&id) { p.retain(|x| *x != id); } else { p.push(id); } self.pick(p); }
    fn change_picks(&mut self, f: impl Fn(&mut Note)) { let l: Vec<Note> = self.picked().into_iter().map(|n| { let mut n = n.clone(); f(&mut n); n }).collect(); if let Some(d) = self.here() && !l.is_empty() { d.h.send(Cmd::Edit(l)); } }
    fn copy_marks(&mut self, refs: bool) {
        let Some(d) = self.here() else { return };
        let l = self.picked();
        let t: Vec<String> = l.iter().map(|n| { let q = n.quote.replace('\n', " "); let q = if refs { self.quotation(d, &q, (n.page, n.page)) } else { q }; if n.text.is_empty() { q } else if n.quote.is_empty() { format!("{} {q}", n.text).trim().into() } else { format!("{q}\n{}", n.text) } }).collect();
        let m = match (refs, l.len()) { (true, 1) => "Copied with its reference".into(), (_, 1) => "Copied".to_string(), (true, n) => format!("Copied {n} marks with their references"), (_, n) => format!("Copied {n} marks") };
        if refs { let id = d.id; return self.put_ref(id, t, &m); }
        let r = sys::copy_text(self.hwnd, &t.join("\n\n"), None);
        self.say(r.map_or_else(|x| x, |_| m));
    }
    /// The one chosen mark and the characters that it covers.
    fn reach(&self) -> Option<(i64, u32, std::ops::Range<usize>, bool)> { let p = self.picked(); let [n] = p[..] else { return None }; let t = self.here()?.pages.get(&n.page)?; Some((n.id, n.page, t.text.range_of(&n.boxes)?, text::is_rtl(&n.quote))) }
    fn stretch(&mut self, right: bool, start: bool, word: bool) {
        let Some((id, page, mut g, rtl)) = self.reach() else { return };
        let Some(d) = self.here() else { return };
        let t = &d.pages[&page].text;
        if start { g.start = t.step(g.start, right != rtl, word); } else { g.end = t.step(g.end, right != rtl, word); }
        if g.start < g.end { d.h.send(Cmd::Reach(id, g)); }
    }

    fn read_aloud(&mut self, from: Option<(u32, usize)>) {
        if self.reading.take().is_some() && from.is_none() { return self.dirty(); }
        let Some(d) = self.here() else { return };
        let (id, page) = (d.id, self.v().now());
        let start = from.or(self.sel.filter(|s| s.doc == id).map(|s| s.ends().0)).unwrap_or((page, 0));
        let hwnd = self.hwnd.0 as isize;
        match sys::Voice::new(move || crate::post(hwnd, Msg::Spoken)) {
            Ok(voice) => { self.reading = Some(Reading { doc: id, voice, queue: VecDeque::new(), now: None, asked: true, next: start }); self.doc(id).unwrap().h.send(Cmd::Speak(start)); }
            Err(x) => self.say(x),
        }
        self.dirty();
    }
    fn speak(&mut self) {
        let speed = [0.8, 1.0, 1.3, 1.7][self.set.get(O::Speed) as usize];
        let chosen = self.set.voice.clone();
        let Some(r) = &mut self.reading else { return };
        let total = self.docs.iter().find(|d| d.id == r.doc).map_or(0, |d| d.info.sizes.len() as u32);
        if r.queue.len() < 4 && !r.asked && r.next.0 < total { r.asked = true; let n = r.next; if let Some(d) = self.docs.iter().find(|d| d.id == r.doc) { d.h.send(Cmd::Speak(n)); } }
        let Some(s) = r.queue.pop_front() else { if !r.asked { self.reading = None; } return self.dirty() };
        let res = r.voice.say(&s.2, text::language(&s.2), &chosen, speed);
        let (id, page, b) = (r.doc, s.0, s.1.first().copied());
        r.now = Some(s);
        if let Err(x) = res { self.reading = None; return self.say(x); }
        for p in &mut self.panes { if p.doc == Some(id) && let Some(b) = b { p.v.show(page, &b); } }
        self.dirty();
    }
    pub fn spoken(&self, id: u64) -> Option<(u32, &[Rect])> { self.reading.as_ref().filter(|r| r.doc == id).and_then(|r| r.now.as_ref()).map(|n| (n.0, &n.1[..])) }
    pub fn is_reading(&self) -> bool { self.reading.is_some() }

    /// The notes as styled paragraphs, grouped as the document runs.
    fn notes_text(&self, all: bool) -> Vec<(&'static str, String)> { self.docs.iter().filter(|d| if all { !d.notes.is_empty() } else { Some(d.id) == self.id() }).flat_map(|d| self.notes_of(d)).collect() }
    fn notes_of(&self, d: &Doc) -> Vec<(&'static str, String)> {
        let mut out = vec![("h1", d.title().to_string())];
        out.push(("note", cite::plain(&cite::entry(&self.work(d), self.style()))));
        for n in d.notes.iter().filter(|n| self.shows(d, n)) {
            out.push(("h2", format!("{}, p. {}", self.kind_name(n.kind), d.label(n.page))));
            if !n.quote.is_empty() { out.push(("quote", cite::plain(&self.quotation(d, &n.quote, (n.page, n.page))))); }
            if !n.text.is_empty() { out.push(("note", n.text.clone())); }
        }
        out
    }
    /// The notes of a document that need not be there any more.
    fn notes_in(&self, r: &Rec) -> Vec<(&'static str, String)> {
        let mut out = vec![("h1", r.name())];
        if let Some(w) = &r.work { out.push(("note", cite::plain(&cite::entry(w, self.style())))); }
        for n in r.notes.iter().chain(&r.loose) {
            let k = self.kind_name(n.ink.map_or(n.kind, doc::kind_of_ink));
            out.push(("h2", if r.flows { k.into() } else { format!("{k}, page {}", n.page + 1) }));
            if !n.quote.is_empty() { out.push(("quote", n.quote.replace('\n', " "))); }
            if !n.text.is_empty() { out.push(("note", n.text.clone())); }
        }
        out
    }
    /// The documents of the memory that have these words in their name or their notes.
    fn known(&self, q: &str) -> Vec<Item> {
        let q = text::fold_str(q);
        let some = |n: usize, one: &str| match n { 0 => None, 1 => Some(format!("1 {one}")), n => Some(format!("{n} {one}s")) };
        self.mem.all().into_iter().filter(|r| { let t = text::fold_str(&format!("{} {} {} {}", r.name(), r.author, r.file, r.notes.iter().map(|n| format!("{} {}", n.quote, n.text)).collect::<Vec<_>>().join(" "))); q.split_whitespace().all(|w| t.contains(w)) })
            .map(|r| { let hint = [some(r.notes.len() + r.loose.len(), "mark"), some(r.marks.len(), "bookmark")].into_iter().flatten().collect::<Vec<_>>().join(", "); item('\u{e8a5}', r.name(), &hint, Act::Mem(r.id().into())) }).collect()
    }
    /// The user chose a folder for the memory, or wants the usual one again.
    pub fn memory_to(&mut self, p: Option<PathBuf>) {
        let to = p.map_or_else(|| self.base.clone(), |p| memory::home_in(&p));
        if to == self.dir { return self.say("The memory is already there"); }
        self.save_places();
        self.save();
        match self.mem.move_to(&to, &self.base) {
            Err(x) => self.say(format!("The memory stays where it was: {x}")),
            Ok(n) => {
                self.dir = to;
                self.set = std::fs::read(self.dir.join("settings.json")).map_or_else(|_| Settings::default(), |b| Settings::read(&b));
                *doc::INKS.write().unwrap() = self.set.inks.clone();
                self.retheme();
                self.arrange();
                self.settings(3);
                self.say(match n { 0 => "The memory is now in the new folder".into(), 1 => "The memory is now in the new folder, with 1 document".to_string(), n => format!("The memory is now in the new folder, with {n} documents") });
            }
        }
    }
    pub fn kind_name(&self, k: u8) -> &str { self.set.inks.get(k as usize).map_or("Other mark", |i| i.name.as_str()) }
    /// The colours in use, with the number that notes keep.
    pub fn pens(&self) -> Vec<(u8, &Ink)> { self.set.inks.iter().enumerate().filter(|i| !i.1.off).map(|(i, x)| (i as u8, x)).collect() }
    fn pen_dots(&self) -> Vec<(u8, u32, String)> { self.pens().into_iter().map(|(i, x)| (i, x.colour, x.name.clone())).collect() }
    pub fn export(&mut self, word: bool, to: &Path) {
        let t = match self.only.take() { Some(id) => self.mem.load(&id, "").map_or(vec![], |r| self.notes_in(&r)), None => self.notes_text(self.whole) };
        let b = if word { crate::formats::docx(&t) } else { Ok(markdown(&t).into_bytes()) };
        let r = b.and_then(|b| doc::write_safely(to, &b));
        self.say(r.map_or_else(|x| format!("The notes could not be exported: {x}"), |_| format!("Exported the notes to {}", to.file_name().unwrap_or_default().to_string_lossy())));
    }
    pub fn save_as(&mut self, id: u64, to: PathBuf) { if let Some(d) = self.doc(id) { d.h.send(Cmd::Save(Some(to))); } }
    pub fn print(&mut self, id: u64, dc: isize, ranges: Vec<(u32, u32)>, copies: u32) {
        let Some(d) = self.doc(id) else { return };
        let one: Vec<u32> = ranges.into_iter().flat_map(|(a, b)| a..=b).map(|n| n - 1).collect();
        d.h.send(Cmd::Print { dc, pages: (0..copies).flat_map(|_| one.clone()).collect(), name: "Quiet Reader".into() }); // the name of the document is not left in the print queue
        self.say("Printing");
    }
    pub fn autosave(&mut self) { for d in &self.docs { if d.dirty && !d.closing { d.h.send(Cmd::Save(None)); } } }

    // ------------------------------------------------------------ commands

    fn list(&mut self, title: &str, at: Option<(f32, f32)>, items: Vec<Item>) { self.pop = Some(Pop::List { title: title.into(), field: None, items, sel: 0, top: 0.0, at }); self.speak_item(); self.dirty(); }
    fn speak_item(&self) { if let Some(Pop::List { title, items, sel, .. }) = &self.pop && let Some(i) = items.get(*sel) { self.announce(&if *sel == 0 && !title.is_empty() { format!("{title}, {}", i.label) } else { i.label.clone() }); } }
    fn commands(&self, q: &str) -> Vec<Item> {
        let ws: Vec<String> = text::fold_str(q).split_whitespace().map(String::from).collect();
        let mut out: Vec<Item> = CMDS.iter().filter(|c| { let l = text::fold_str(c.2); ws.iter().all(|w| l.contains(w.as_str())) }).map(|c| item(c.1, c.2, self.keys_of(c.0), Act::Cmd(c.0))).collect();
        // Headings of the document answer too, so the list is also a quick way to a chapter.
        if !ws.is_empty() && let Some(d) = self.here() { out.extend(d.info.outline.iter().enumerate().filter(|(_, h)| { let l = text::fold_str(&h.title); ws.iter().all(|w| l.contains(w.as_str())) }).take(30).map(|(i, h)| item('\u{e8fd}', h.title.clone(), &d.label(h.page), Act::Head(i)))); }
        out
    }
    /// Every command as a possible button of the toolbar, the chosen ones first.
    fn buttons(&self, q: &str) -> Vec<Item> {
        let mut v: Vec<Item> = self.commands(q).into_iter().filter_map(|i| if let Act::Cmd(c) = i.act { Some(Item { on: Some(self.tools.contains(&c)), act: Act::Tool(Some(c)), ..i }) } else { None }).collect();
        v.sort_by_key(|i| i.on != Some(true));
        if q.is_empty() { v.insert(0, item('\u{e7a7}', "The usual buttons again", "", Act::Tool(None))); }
        v
    }
    /// Changes the toolbar. The list to choose from stays open, a small menu closes.
    fn tool(&mut self, c: Option<C>) {
        match c {
            None => { self.tools = USUAL.to_vec(); self.set.bar = None; self.announce("The usual buttons are back"); }
            Some(c) => {
                let had = self.tools.contains(&c);
                if had { self.tools.retain(|t| *t != c); } else { self.tools.push(c); }
                self.set.bar = Some(self.tools.iter().map(|c| format!("{c:?}")).collect());
                self.announce(if had { "Removed" } else { "Added" });
            }
        }
        self.save();
        let tools = self.tools.clone();
        match &mut self.pop {
            Some(Pop::List { title, items, .. }) if title == BUTTONS => for i in items { if let Act::Tool(Some(c)) = i.act { i.on = Some(tools.contains(&c)); } },
            Some(Pop::Settings { .. }) => {}
            _ => self.pop = None,
        }
        self.dirty();
    }
    /// The keys of a command: the user's own, or the usual ones.
    pub fn keys_of(&self, c: C) -> &str { self.set.keys.get(&format!("{c:?}")).map_or_else(|| CMDS.iter().find(|x| x.0 == c).map_or("", |x| x.3), String::as_str) }
    fn side(&mut self, n: u8) { self.set.side = if self.set.side == Some(n) { None } else { Some(n) }; self.side_y.set(0.0); if n == 0 { self.show_heading(); } self.arrange(); }
    /// Opens the contents at the chapter being read.
    fn show_heading(&mut self) { if let (Some(i), Some(b)) = (self.heading(), self.side_body()) { self.side_y.set((self.marks_h() + i as f32 * self.line() - b.h / 3.0).max(0.0)); } }
    /// The height of the bookmarks above the contents.
    pub fn marks_h(&self) -> f32 { let n = self.bookmarks().len(); if n == 0 { 0.0 } else { n as f32 * self.line() + 12.0 } }
    pub fn heading(&self) -> Option<usize> { let d = self.here()?; if self.v().rects.is_empty() { return None; } let p = self.v().now(); d.info.outline.iter().rposition(|h| h.page <= p) }

    pub fn command(&mut self, c: C) {
        self.pop = None;
        self.peek = None;
        let has = self.here().is_some();
        let free = matches!(c, C::Open | C::Settings | C::OpenWith | C::NoOpenWith | C::Forget | C::About | C::Palette | C::Quit | C::Full | C::Paper | C::FindFolder | C::FindOpen | C::Results | C::Voice | C::OcrLang | C::Close | C::Contents | C::Thumbs | C::Notes | C::History | C::Reopen | C::Keys | C::Ruler | C::OpenAs | C::Memory | C::MemFolder | C::Help | C::Tools);
        if !has && !free { return self.say("Open a document first"); }
        let p = self.act;
        match c {
            C::Open => self.fx.push(Fx::Open),
            C::Close => if let Some(i) = self.id() { self.close(i, false) },
            C::Save => { let d = self.here().unwrap(); if !d.info.pdf { self.say("Marks in this type of document are saved by themselves"); } else { d.h.send(Cmd::Save(None)); } }
            C::SaveAs => { let d = self.here().unwrap(); let n = d.path.file_name().unwrap_or_default().to_string_lossy().into_owned(); self.fx.push(Fx::SaveAs(d.id, n)); }
            C::Print => { let (id, n, now) = (self.id().unwrap(), self.here().unwrap().info.sizes.len() as u32, self.v().now() + 1); self.fx.push(Fx::Print(id, n, now)); }
            C::Props => {
                let d = self.here().unwrap();
                let s = d.info.sizes.get(self.v().now() as usize).copied().unwrap_or_default();
                let mm = |p: f32| (p * 25.4 / 72.0).round();
                let size = std::fs::metadata(&d.path).map_or(0, |m| m.len());
                let mut l = vec![("Title".to_string(), d.title().to_string()), ("Author".into(), d.info.author.clone()), ("Year of the file".into(), d.info.year.clone()), ("Pages".into(), d.info.sizes.len().to_string()), ("Page size".into(), if d.info.reflow { "Follows the window".into() } else { format!("{} × {} mm", mm(s.0), mm(s.1)) }), ("File".into(), d.path.file_name().unwrap_or_default().to_string_lossy().into_owned()), ("Size of the file".into(), if size < 1_000_000 { format!("{} KB", size.div_ceil(1000)) } else { format!("{:.1} MB", size as f64 / 1e6) }), ("Marks".into(), d.notes.len().to_string())];
                l.retain(|x| !x.1.is_empty());
                self.pop = Some(Pop::Text { title: "About this document".into(), lines: l });
            }
            C::Reveal => { let f = self.here().unwrap().path.clone(); self.fx.push(Fx::Reveal(f)); }
            C::Find => self.focus_search(),
            C::FindOpen => { self.scope = 1; self.set.side = Some(3); self.arrange(); self.focus_search(); if !self.search.s.is_empty() { self.look(false); } }
            C::FindFolder => self.fx.push(Fx::Folder),
            C::NextHit => self.step_hit(1),
            C::PrevHit => self.step_hit(-1),
            C::GoTo => { self.focus = Focus::PageNo; let t = self.here().unwrap().label(self.v().now()); self.pageno = Field::new(&t); }
            C::Back => self.history(true),
            C::Forward => self.history(false),
            C::First => self.go(0, 0.0, true),
            C::Last => { let n = self.here().unwrap().info.sizes.len() as u32 - 1; self.go(n, 0.0, true); }
            C::Next => self.turn(1),
            C::Prev => self.turn(-1),
            C::In => self.zoom(1.2, None),
            C::Out => self.zoom(1.0 / 1.2, None),
            C::Width => self.fit(Fit::Width),
            C::Page => self.fit(Fit::Page),
            C::Real => self.fit(Fit::Real(1.0)),
            C::One | C::Two | C::Book => { self.panes[p].v.cols = match c { C::One => 1, C::Two => 2, _ => 3 }; self.arrange(); }
            C::Dir => { self.panes[p].v.rtl = !self.panes[p].v.rtl; self.relay(p); let t = if self.panes[p].v.rtl { "Pages run from right to left" } else { "Pages run from left to right" }; self.say(t); }
            C::Rotate => { self.panes[p].v.rot = (self.panes[p].v.rot + 1) % 4; self.relay(p); }
            C::Split | C::Stack => {
                let same = self.stacked() == (c == C::Stack);
                self.set.put(O::Views, (c == C::Stack) as u8);
                if self.panes.len() < 2 { let v = self.v().clone(); self.panes.push(Pane { doc: self.id(), v }); self.act = 1; }
                else if same { self.keep_view(1 - p); let k = self.panes.remove(p); self.panes = vec![k]; self.act = 0; }
                (self.sel, self.mark) = (None, None);
                self.save();
                self.arrange();
                self.watch();
            }
            C::Views => {
                let (two, up) = (self.panes.len() > 1, self.stacked());
                let it = |icon, t: &str, on: bool, c: C| Item { on: Some(on), ..item(icon, t, self.keys_of(c), if on { Act::Cancel } else { Act::Cmd(c) }) };
                let mut v = vec![Item { on: Some(!two), ..item('\u{e7c3}', "One view", "", if two { Act::Cmd(if up { C::Stack } else { C::Split }) } else { Act::Cancel }) }, it('\u{e89f}', "Side by side", two && !up, C::Split), it('\u{e90e}', "One above the other", two && up, C::Stack)];
                if two { v.push(item('\u{e8ab}', "Change their places", self.keys_of(C::Swap), Act::Cmd(C::Swap))); v.push(Item { on: Some(self.link), ..item('\u{e71b}', "Scroll both together", self.keys_of(C::Link), Act::Cmd(C::Link)) }); }
                let at = (self.mouse.1 >= 0.0 && self.mouse.1 < self.chrome()).then_some((self.mouse.0 - 16.0, self.chrome()));
                self.list("", at, v);
            }
            C::Swap | C::Link if self.panes.len() < 2 => self.say("Open two views first"),
            C::Swap => { self.panes.swap(0, 1); self.act = 1 - p; self.arrange(); }
            C::Link => { self.link = !self.link; self.led = Default::default(); self.say(if self.link { "Both views scroll together" } else { "Each view scrolls alone" }); }
            C::Tools => { let items = self.buttons(""); self.pop = Some(Pop::List { title: BUTTONS.into(), field: Some(Field::default()), items, sel: 0, top: 0.0, at: None }); self.announce(BUTTONS); }
            C::Contents => self.side(0),
            C::Thumbs => { self.side(1); if let (true, Some(b), false) = (self.set.side == Some(1), self.side_body(), self.v().rects.is_empty()) { let row = self.thumb_size(&b).1 + 32.0; self.side_y.set(((self.v().now() / 2) as f32 * row - b.h / 3.0).max(0.0)); } }
            C::Notes => self.side(2),
            C::Results => self.side(3),
            C::Full => self.fx.push(Fx::Full),
            C::Paper => { let v = (self.tone() + 1) % 4; self.choose(O::Paper, v); }
            C::Copy | C::CopyRef if self.sel.is_none() && self.mark.is_none() && !self.picked().is_empty() => self.copy_marks(c == C::CopyRef),
            C::Copy => if let Some(m) = self.mark { self.area_do(m, Want::Text) } else { self.copy(false) },
            C::CopyRef => self.copy(true),
            C::Source => self.source(),
            C::Cite | C::FullRef => {
                let now = self.v().now();
                let at = self.sel.map(|s| s.ends()).map(|(a, b)| pages_of(a, b)).or_else(|| { let l = self.picked(); Some((l.first()?.page, l.last()?.page)) }).unwrap_or((now, now));
                let d = self.here().unwrap();
                let w = self.work(d);
                let t = if c == C::Cite { cite::cite(&w, self.style(), &self.at(d, at), text::language(w.get(P::Title))) } else { cite::entry(&w, self.style()) };
                self.put_rich(&t, &format!("Copied: {}", cite::plain(&t)));
            }
            C::AllRefs => {
                let mut l: Vec<String> = self.docs.iter().filter(|d| d.ready()).map(|d| cite::entry(&self.work(d), self.style())).collect();
                l.sort_by_key(|t| text::fold_str(&cite::plain(t)));
                l.dedup();
                self.put_rich(&l.join("\n"), &match l.len() { 1 => "Copied one reference".into(), n => format!("Copied {n} references") });
            }
            C::Bib | C::Ris => { let w = self.work(self.here().unwrap()); let r = sys::copy_text(self.hwnd, &if c == C::Bib { cite::bibtex(&w) } else { cite::ris(&w) }, None); self.say(r.map_or_else(|x| x, |_| if c == C::Bib { "Copied as BibTeX" } else { "Copied. In Zotero, choose File, Import from Clipboard" }.into())); }
            C::Sticky => {
                // At the pointer, or in the corner of the page when the pointer is elsewhere.
                let now = self.v().now();
                let (g, x, y) = self.over(self.mouse.0, self.mouse.1).and_then(|(p, x, y)| self.spot(p, x, y)).filter(|s| s.3).map_or_else(|| { let y = self.v().to_page(now, 0.0, 0.0).1.max(0.0); (now, 40.0, y + 40.0) }, |s| (s.0, s.1, s.2));
                self.run(Act::Put(g, x as u32, y as u32));
            }
            C::FindNote => self.find_note(None),
            C::All if !self.picked().is_empty() || self.set.side == Some(2) && self.side_rect().is_some_and(|r| r.has(self.mouse.0, self.mouse.1)) => { let v = self.shown_notes().iter().map(|n| n.id).collect(); self.pick(v); }
            C::All => { let (id, n) = (self.id().unwrap(), self.here().unwrap().info.sizes.len() as u32); self.sel = Some(Sel { doc: id, pane: p, a: (0, 0), b: (n - 1, 1 << 40) }); }
            C::Area => { self.area_mode = true; self.sel = None; self.say("Draw a rectangle around a table, some text or a picture"); }
            C::Ocr | C::OcrAll => {
                let d = self.here().unwrap();
                let list = if c == C::Ocr { vec![self.v().now()] } else { (0..d.info.sizes.len() as u32).filter(|i| d.pages.get(i).is_none_or(|p| p.text.ch.is_empty())).collect() };
                d.h.send(Cmd::Ocr(list, self.set.ocr.clone()));
                self.say("Recognising the text on this computer");
            }
            C::OcrLang => { let mut v = vec![Item { on: Some(self.set.ocr.is_empty()), ..item(' ', "The languages of Windows", "", Act::OcrLang(String::new())) }]; v.extend(sys::ocr_languages().into_iter().map(|(t, n)| Item { on: Some(self.set.ocr == t), ..item(' ', n, "", Act::OcrLang(t)) })); self.list("Language of text recognition", None, v); }
            C::Read => self.read_aloud(None),
            C::Voice => { let v: Vec<Item> = sys::Voice::voices().into_iter().map(|(id, n, l)| Item { on: Some(self.set.voice == id), ..item(' ', n, &l, Act::Voice(id)) }).collect(); if v.is_empty() { self.say("Windows has no reading voice"); } else { self.list("Reading voice", None, v); } }
            C::Undo | C::Redo => self.here().unwrap().h.send(Cmd::Undo(c == C::Redo)),
            C::Marker => { self.marker = !self.marker; if self.marker { let k = self.pen(); self.pick(vec![]); let t = format!("Highlighter on, {}", self.kind_name(k)); self.announce(&t); } }
            C::ExportMd | C::ExportDocx => { let d = self.here().unwrap(); if d.notes.is_empty() { return self.say("There are no notes to export"); } let n = format!("{} notes", d.name); self.whole = false; self.only = None; self.fx.push(Fx::Export(c == C::ExportDocx, n)); }
            C::Notebook => { if self.docs.iter().all(|d| d.notes.is_empty()) { return self.say("There are no notes to export"); } self.whole = true; self.only = None; self.fx.push(Fx::Export(true, "Notebook".into())); }
            C::CopyNotes => { if self.here().unwrap().notes.is_empty() { return self.say("There are no notes to copy"); } let t = markdown(&self.notes_text(false)); let r = sys::copy_text(self.hwnd, &t, None); self.say(r.map_or_else(|x| x, |_| "Copied all the notes".into())); }
            C::Settings => self.settings(0),
            C::Help => self.settings(4),
            C::MemFolder => self.fx.push(Fx::Memory),
            C::Memory => { self.save_places(); let v = self.known(""); if v.is_empty() { return self.say("The memory is still empty. It fills by itself while you read"); } self.pop = Some(Pop::List { title: KNOWN.into(), field: Some(Field::default()), items: v, sel: 0, top: 0.0, at: None }); self.announce("The memory. Type to find a document"); }
            C::OpenWith => { let r = sys::register(&crate::formats::all_types()); self.say(r.map_or_else(|x| x, |_| "Quiet Reader is now in the Open with menu of Windows".into())); }
            C::NoOpenWith => { let r = sys::unregister(); self.say(r.map_or_else(|x| x, |_| "Quiet Reader is no longer in the Open with menu".into())); }
            C::Forget => self.list("Forget the history and everything in the memory?", None, vec![item('\u{e74d}', "Forget everything", "", Act::ForgetNow), item('\u{e711}', "Go back", "Esc", Act::Cancel)]),
            C::About => self.settings(5),
            C::Palette => { self.pop = Some(Pop::List { title: String::new(), field: Some(Field::default()), items: self.commands(""), sel: 0, top: 0.0, at: None }); self.announce("Commands. Type to find one"); }
            C::Quit => self.quit(),
            C::History => self.side(4),
            C::Bookmark => self.bookmark(),
            C::Glide => { if !self.stop_glide() { if self.v().most().1 <= 0.0 { return self.say("The whole document is already in view"); } self.glide = true; self.animate(); self.say("Up and Down change the speed. Esc stops"); } }
            C::Ruler => { let v = 1 - self.set.get(O::Ruler); self.choose(O::Ruler, v); }
            C::Reopen => match self.closed.pop() { Some(p) => self.open(&p, None), None => self.say("No document was closed yet") },
            C::OthersShut => { let id = self.id().unwrap(); self.shut(id, false); }
            C::OpenAs => match self.id().and_then(|i| self.doc(i)) { Some(d) => { let p = d.path.clone(); self.fx.push(Fx::OpenAs(p)); } None => self.say("Open a document first") },
            C::Keys => { let v: Vec<Item> = CMDS.iter().map(|c| item(c.1, c.2, self.keys_of(c.0), Act::SetKeys(c.0))).collect(); self.list("Which command?", None, v); }
        }
        self.dirty();
    }
    fn area_do(&mut self, m: (usize, u32, Rect), w: Want) { if let Some(d) = self.panes[m.0].doc.and_then(|i| self.doc(i)) { d.h.send(Cmd::Area(m.1, m.2, w)); } self.mark = None; self.dirty(); }

    // ------------------------------------------------------------ history, bookmarks, colours, keys

    /// The history as rows: a day, or a place in the list.
    pub fn history_rows(&self) -> Vec<Result<usize, &'static str>> {
        let today = sys::now() / 86400;
        let (mut out, mut last) = (vec![], "");
        for (i, h) in self.set.history.iter().enumerate() {
            let day = day_name(today, h.time / 86400);
            if day != last { out.push(Err(day)); last = day; }
            out.push(Ok(i));
        }
        out
    }
    pub fn bookmarks(&self) -> Vec<(u32, String)> {
        let Some(d) = self.here() else { return vec![] };
        let n = d.info.sizes.len() as u32;
        d.info.rec.marks.iter().map(|b| (if b.pages == n { b.page } else { (b.page as u64 * n as u64 / b.pages.max(1) as u64) as u32 }.min(n - 1), b.name.clone())).collect()
    }
    fn bookmark(&mut self) {
        let (now, marks) = (self.v().now(), self.bookmarks());
        if let Some(i) = marks.iter().position(|m| m.0 == now) { return self.run(Act::BmGone(i)); }
        let name = self.heading().and_then(|i| self.here()?.info.outline.get(i)).map_or(String::new(), |h| h.title.clone());
        let d = self.here().unwrap();
        let (id, pages, label) = (d.id, d.info.sizes.len() as u32, d.label(now));
        let b = Bm { page: now, pages, name: if name.is_empty() { format!("Page {label}") } else { name } };
        let r = self.learn(id, |r| { let i = r.marks.partition_point(|x| x.page as u64 * pages as u64 <= now as u64 * x.pages as u64); r.marks.insert(i, b); });
        self.say(r.map_or_else(|x| format!("The memory could not be written: {x}"), |_| format!("Bookmarked page {label}")));
    }
    /// Closes every other document, or those to the right. One with unsaved marks stays.
    fn shut(&mut self, id: u64, right: bool) {
        let from = if right { self.docs.iter().position(|d| d.id == id).unwrap_or(0) } else { 0 };
        let ids: Vec<(u64, bool)> = self.docs.iter().skip(from).filter(|d| d.id != id).map(|d| (d.id, d.dirty)).collect();
        self.show_doc(id);
        for (i, _) in ids.iter().filter(|i| !i.1) { self.close(*i, true); }
        if ids.iter().any(|i| i.1) { self.say("Documents with unsaved marks stay open"); }
    }
    fn chosen_word(&self) -> String {
        let Some(s) = self.sel else { return String::new() };
        let (a, b) = s.ends();
        let Some(p) = self.doc(s.doc).and_then(|d| d.pages.get(&a.0)).filter(|_| a.0 == b.0) else { return String::new() };
        let t = p.text.string(&(a.1..b.1.min(p.text.ch.len()))).replace('\n', " ");
        let t = t.trim().trim_matches(|c: char| !c.is_alphanumeric());
        if t.chars().count() <= 40 { t.into() } else { String::new() }
    }
    fn inks_changed(&mut self) { *doc::INKS.write().unwrap() = self.set.inks.clone(); self.save(); }
    fn pen_done(&mut self) {
        let Some(Pop::Pen { id, name, hex, .. }) = &self.pop else { return };
        let (id, name, Some(c)) = (*id, name.s.trim().to_string(), parse_hex(&hex.s)) else { return self.say("Write the colour as six signs, such as FFE066") };
        if name.is_empty() { return self.say("Give the colour a meaning"); }
        let r = readable(c);
        if self.pens().iter().any(|p| Some(p.0) != id && p.1.colour == r) { return self.say("Another meaning already has this colour"); }
        match id.and_then(|i| self.set.inks.get_mut(i as usize)) {
            Some(i) => { if i.colour != r { i.was.retain(|w| *w != r); i.was.push(i.colour); i.colour = r; } i.name = name; }
            None => self.set.inks.push(Ink { name, colour: r, was: vec![], off: false }),
        }
        self.inks_changed();
        self.settings(2);
        if r != c { self.say("Made a little lighter, so that the words stay readable"); }
    }
    /// The keys that were pressed for a command.
    fn keys_done(&mut self, c: C, k: Option<String>) {
        self.pop = None;
        let name = |c: C| CMDS.iter().find(|x| x.0 == c).map_or("", |x| x.2);
        let Some(k) = k else { self.set.keys.remove(&format!("{c:?}")); self.save(); return self.say(format!("{} has its usual keys again", name(c))) };
        let other = CMDS.iter().find(|x| x.0 != c && self.keys_of(x.0) == k).map(|x| x.0);
        if let Some(o) = other { self.set.keys.insert(format!("{o:?}"), String::new()); }
        self.set.keys.insert(format!("{c:?}"), k.clone());
        self.save();
        self.say(match other { Some(o) => format!("{k}: {}. It was: {}", name(c), name(o)), None => format!("{k}: {}", name(c)) });
    }

    pub fn run(&mut self, a: Act) {
        match a {
            Act::Block | Act::Scroll | Act::SideScroll | Act::Drag => {}
            Act::Cancel => { self.pop = None; self.quitting = false; }
            Act::Cmd(c) => return self.command(c),
            Act::Tab(id) => self.show_doc(id),
            Act::CloseTab(id) => self.close(id, false),
            Act::Closing(id) => { self.pop = None; self.close(id, true); }
            Act::Tool(c) => self.tool(c),
            Act::Item(i) => { if let Some(Pop::List { items, .. }) = &self.pop && let Some(x) = items.get(i) { let a = x.act.clone(); if let Act::Tool(c) = a { return self.tool(c); } self.pop = None; return self.run(a); } }
            Act::Set(o, v) => self.choose(o, v),
            Act::Pen(id) => {
                let x = id.and_then(|i| self.set.inks.get(i as usize)).map(|i| (i.name.clone(), i.colour));
                // A new colour starts with the first one that is still free.
                let (n, c) = x.unwrap_or_else(|| (String::new(), SWATCHES.iter().copied().find(|c| self.pens().iter().all(|p| p.1.colour != *c)).unwrap_or(SWATCHES[0])));
                if id.is_none() && self.pens().len() >= 9 { return self.say("Nine colours is the most, one for each number key"); }
                self.pop = Some(Pop::Pen { id, name: Field::new(&n), hex: Field { all: false, ..Field::new(&format!("{c:06X}")) }, at: 0 });
                self.announce("Meaning of the colour");
            }
            Act::PenColour(c) => if let Some(Pop::Pen { hex, .. }) = &mut self.pop { *hex = Field { all: false, ..Field::new(&format!("{c:06X}")) }; },
            Act::PenPart(n) => if let Some(Pop::Pen { at, .. }) = &mut self.pop { *at = n; },
            Act::PenRemove(k) => {
                if self.pens().len() < 2 { return self.say("One colour must stay"); }
                if let Some(i) = self.set.inks.get_mut(k as usize) { i.off = true; }
                if self.filter == Some(k) { self.filter = None; }
                self.inks_changed();
                self.settings(2);
                self.say("Removed. Marks that have it keep their colour and meaning");
            }
            Act::Shut(id, right) => self.shut(id, right),
            Act::Seen(i) => if let Some(h) = self.set.history.get(i) { let p = PathBuf::from(&h.path); if p.exists() { self.open(&p, None); } else { self.say("This file was moved or deleted. Its bookmarks and marks are safe in the memory, and come back when you open it from anywhere"); } },
            Act::SeenGone(i) => { if i < self.set.history.len() { self.set.history.remove(i); self.save(); } }
            Act::SeenClear => { self.set.history.clear(); self.closed.clear(); self.save(); self.side_y.set(0.0); self.say("The history is empty"); }
            Act::Bm(i) => if let Some(b) = self.bookmarks().get(i) { let p = b.0; self.go(p, 0.0, true); },
            Act::BmGone(i) => {
                let Some(id) = self.id() else { return };
                if let Err(x) = self.learn(id, |r| if i < r.marks.len() { r.marks.remove(i); }) { return self.say(format!("The memory could not be written: {x}")); }
                self.say("Bookmark removed");
            }
            Act::SetKeys(c) => { self.pop = Some(Pop::Keys(c)); self.announce("Press the new keys"); }
            Act::Lookup => { let w = self.chosen_word(); let u: String = w.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect(); self.fx.push(Fx::Web(format!("https://{}.wiktionary.org/wiki/{u}", text::language(&w)))); }
            Act::Side(n) => { self.set.side = Some(n); self.side_y.set(0.0); if n == 0 { self.show_heading(); } self.arrange(); }
            Act::Head(i) => { self.pop = None; if let Some(h) = self.here().and_then(|d| d.info.outline.get(i)).cloned() { self.go(h.page, h.y, true); } }
            Act::Thumb(p) => self.go(p, 0.0, true),
            Act::Note(id) => {
                let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
                if down(VK_CONTROL) { return self.toggle_pick(id); }
                if down(VK_SHIFT) && let Some(from) = self.here().and_then(|d| d.picks.first().copied()) {
                    let l: Vec<i64> = self.shown_notes().iter().map(|n| n.id).collect();
                    if let (Some(a), Some(b)) = (l.iter().position(|x| *x == from), l.iter().position(|x| *x == id)) { let mut v = l[a.min(b)..=a.max(b)].to_vec(); v.retain(|x| *x != from); v.insert(0, from); return self.pick(v); }
                }
                self.pick(vec![id]);
                if let Some(n) = self.here().and_then(|d| d.notes.iter().find(|n| n.id == id)).cloned() { let y = n.places().first().map_or(0.0, |b| b.y); self.go(n.page, (y - 72.0).max(0.1), true); }
            }
            Act::NoteMenu(id) => {
                if !self.here().is_some_and(|d| d.picks.contains(&id)) { self.pick(vec![id]); }
                let l = self.picked();
                let Some(n) = l.first() else { return };
                let mut v = vec![];
                if l.len() == 1 { v.push(item('\u{e70f}', if n.text.is_empty() { "Write a note" } else { "Change the note" }, "Enter", Act::NoteEdit(id))); }
                for (i, (k, c, t)) in self.pen_dots().into_iter().enumerate() { v.push(Item { dot: Some(c), on: Some(l.iter().all(|n| n.kind == k)), ..item(' ', t, &(i + 1).to_string(), Act::Recolour(k)) }); }
                let (line, sign) = (l.iter().all(|n| n.style == 1), l.iter().all(|n| n.style == doc::STICKY));
                v.push(item('\u{e8ec}', "Tags", "", Act::TagEdit));
                if !sign { v.push(item(if line { '\u{e7e6}' } else { '\u{e8dc}' }, if line { "Highlight instead" } else { "Underline instead" }, "", Act::Restyle)); }
                v.push(item('\u{e9b1}', "Copy with its reference", self.keys_of(C::CopyRef), Act::MarksCopy));
                v.push(item('\u{e74d}', if l.len() == 1 { "Delete the mark" } else { "Delete the marks" }, "Del", Act::MarksGone));
                let at = self.mouse;
                self.list(&if l.len() > 1 { format!("{} marks", l.len()) } else { String::new() }, Some(at), v);
            }
            Act::Recolour(k) => { self.set.pen = k; self.change_picks(|n| { n.kind = k; n.ink = None; }); let t = format!("Changed to {}", self.kind_name(k)); self.announce(&t); }
            Act::Restyle => { let to = !self.picked().iter().all(|n| n.style == 1) as u8; self.change_picks(|n| if n.style != doc::STICKY { n.style = to; n.ink = None; }); }
            Act::MarksGone => { let l: Vec<i64> = self.picked().iter().map(|n| n.id).collect(); if let Some(d) = self.here() && !l.is_empty() { d.h.send(Cmd::Delete(l)); self.say("Deleted. Ctrl+Z brings it back"); } }
            Act::MarksCopy => self.copy_marks(true),
            Act::PenNow(k) => { self.set.pen = k; let t = self.kind_name(k).to_string(); self.announce(&t); }
            Act::StyleNow => { let v = 1 - self.set.get(O::Style); self.choose(O::Style, v); }
            Act::Grip(end) => if let Some((id, page, g, _)) = self.reach() {
                let (still, moving) = if end { (g.start, g.end) } else { (g.end, g.start) };
                self.sel = Some(Sel { doc: self.id().unwrap(), pane: self.act, a: (page, still), b: (page, moving) });
                self.drag = Drag::Text { by: 0, from: ((page, still), (page, still)) };
                self.grip = Some(id);
            },
            Act::NoteEdit(id) => { if let Some(n) = self.here().and_then(|d| d.notes.iter().find(|n| n.id == id)) { let mut f = Field::new(&n.text); f.all = false; self.pop = Some(Pop::Prompt { title: "Note".into(), hint: "Write your note".into(), f, then: Then::Note(id), secret: false }); } }
            Act::TagEdit => {
                let l = self.picked();
                let (one, now) = (l.len() == 1, l.first().map_or(vec![], |n| n.tags()).join(", "));
                if !l.is_empty() { self.pop = Some(Pop::Prompt { title: if one { "Tags".into() } else { format!("Add tags to {} marks", l.len()) }, hint: "With commas between them: method, to read".into(), f: Field { all: false, ..Field::new(if one { &now } else { "" }) }, then: Then::Tags, secret: false }); }
            }
            Act::TagList => { let v: Vec<Item> = self.all_tags().into_iter().map(|(t, n)| item('\u{e8ec}', t.clone(), &n.to_string(), Act::TagPick(t))).collect(); if v.is_empty() { self.say("No tags yet. Right-click a mark to give it some, or write #words in a note"); } else { let at = self.mouse; self.list("Tags", Some(at), v); } }
            Act::TagPick(t) => { self.pop = None; self.find_note(Some(format!("#{t}"))); self.nfind.all = false; self.focus = Focus::None; }
            Act::NoteField => { if self.focus != Focus::Notes { self.find_note(None); } }
            Act::Put(g, x, y) => { let k = self.pen(); let t = format!("Note on page {}, {}", self.here().map_or(String::new(), |d| d.label(g)), self.kind_name(k)); self.pop = Some(Pop::Prompt { title: t, hint: "Write your note".into(), f: Field::default(), then: Then::Put(g, x as f32, y as f32), secret: false }); }
            Act::Part(p) => self.part(p),
            Act::WorkKind(k) => if let Some(Pop::Source { kind, at, .. }) = &mut self.pop { *kind = k; if !Self::parts(k).contains(at) { *at = P::Title as usize; } let t = cite::KINDS[k as usize]; self.announce(t); },
            Act::Online => self.online(),
            Act::Filter(k) => { self.pick(vec![]); self.filter = if self.filter == Some(k) { None } else { Some(k) }; self.side_y.set(0.0); }
            Act::Hit(i) => self.go_hit(i),
            Act::Scope(s) => { if s == 2 { self.fx.push(Fx::Folder); } else { self.scope = s; self.look(false); } }
            Act::Field => self.focus_search(),
            Act::PageNo => return self.command(C::GoTo),
            Act::Kind(k) => self.highlight(k, false),
            Act::NewNote => { let k = self.pen(); self.highlight(k, true); }
            Act::Ok => if matches!(self.pop, Some(Pop::Pen { .. })) { self.pen_done() } else if matches!(self.pop, Some(Pop::Source { .. })) { self.source_done() } else { self.answer() },
            Act::Win(n) => self.fx.push(Fx::Win(n)),
            Act::OcrLang(l) => { self.set.ocr = l; self.save(); self.say("Language changed"); }
            Act::Voice(v) => { self.set.voice = v; self.save(); self.say("Voice changed"); }
            Act::Area(n) => if let Some(m) = self.mark { self.area_do(m, match n { 0 => Want::Table, 1 => Want::Text, _ => Want::Picture }); },
            Act::Peek => if let Some(p) = self.peek.take() && let Some((g, y)) = p.to { self.act = p.pane; self.go(g, y.max(0.1), true); },
            Act::ReadFrom => { let s = self.sel.map(|s| s.ends().0); self.sel = None; self.read_aloud(s); }
            Act::Page(t) => self.settings(t),
            Act::Url(u) => self.fx.push(Fx::Web(u.into())),
            Act::MemShow => self.fx.push(Fx::Show(self.dir.clone())),
            Act::MemUsual => self.memory_to(None),
            Act::Mem(id) => {
                let Some(r) = self.mem.load(&id, "") else { return self.say("It is no longer in the memory") };
                let mut v = vec![];
                if !r.file.is_empty() { v.push(item('\u{e8e5}', "Open the document", "", Act::MemOpen(id.clone()))); }
                if let Some(d) = self.here() && !r.ids.contains(&d.info.hash) { v.push(item('\u{e8c8}', "Copy this to the document that is open", "", Act::MemCopy(id.clone()))); }
                if !r.notes.is_empty() || !r.loose.is_empty() { v.push(item('\u{ede1}', "Export its marks to Word", "", Act::MemExport(id.clone(), true))); v.push(item('\u{ede1}', "Export its marks to Markdown", "", Act::MemExport(id.clone(), false))); }
                v.push(item('\u{e74d}', "Delete it from the memory", "", Act::MemGone(id)));
                self.list(&r.name(), None, v);
            }
            Act::MemOpen(id) => if let Some(r) = self.mem.load(&id, "") { let p = PathBuf::from(&r.file); if p.exists() { self.open(&p, None); } else { self.say("The file is not there any more. Open it from its new place, or a new copy of it, and everything comes back"); } },
            Act::MemCopy(id) => {
                let Some(d) = self.here() else { return };
                if d.dirty { return self.say("Save the marks of this document first"); }
                let (own, path) = (d.id, d.path.clone());
                self.remember(own);
                let Some((h, w)) = self.doc(own).map(|d| (d.info.hash.clone(), d.info.words.clone())) else { return };
                match self.mem.copy(&id, &h, &w) { Ok(()) => { self.remove(own); self.open(&path, None); self.say("Copied. Its marks look for their words in this document"); } Err(x) => self.say(format!("It could not be copied: {x}")) }
            }
            Act::MemExport(id, word) => if let Some(r) = self.mem.load(&id, "") {
                let n: String = r.name().chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).take(80).collect();
                self.only = Some(id);
                self.fx.push(Fx::Export(word, format!("{} notes", n.trim())));
            },
            Act::MemGone(id) => self.list("Delete its marks, bookmarks and reference from the memory?", None, vec![item('\u{e74d}', "Delete", "", Act::MemGoneNow(id)), item('\u{e711}', "Go back", "Esc", Act::Cancel)]),
            Act::MemGoneNow(id) => { let r = self.mem.remove(&id); for d in &mut self.docs { if d.info.rec.ids.contains(&id) { d.info.rec = Rec::default(); } } self.say(r.map_or_else(|x| format!("It could not be deleted: {x}"), |_| "Deleted from the memory".into())); }
            Act::ForgetNow => {
                self.set.history.clear();
                self.closed.clear();
                self.set.session.clear();
                let r = self.mem.clear();
                for d in &mut self.docs { d.info.rec = Rec::default(); }
                self.save();
                self.say(match r { Err(x) => format!("Some of the memory could not be deleted: {x}"), _ => "Forgotten. Marks inside PDF files stay where they are".into() });
            }
        }
        self.dirty();
    }
    fn answer(&mut self) {
        let Some(Pop::Prompt { f, then, .. }) = self.pop.take() else { return };
        let t = f.s.trim().to_string();
        match then {
            Then::Password(id) => if let Some(d) = self.doc_mut(id) { d.state = State::Loading; d.h.send(Cmd::Password(f.s)); },
            Then::Note(id) => if let Some(d) = self.here() && let Some(n) = d.notes.iter().find(|n| n.id == id) { d.h.send(Cmd::Edit(vec![Note { text: t, ..n.clone() }])); },
            Then::Put(g, x, y) => { let k = self.pen(); if t.is_empty() { self.say("An empty note is not kept"); } else if let Some(d) = self.here() { d.h.send(Cmd::Put(g, (x, y), k, t)); } }
            Then::Tags => { let (new, one) = (doc::tag_list(&t), self.picked().len() == 1); self.change_picks(|n| { let mut v = if one { vec![] } else { n.tags() }; v.extend(new.iter().filter(|t| !n.tags().contains(t) || one).cloned()); n.text = doc::with_tags(&n.text, &v); }); }
        }
        self.dirty();
    }
    fn go_page_field(&mut self) {
        let t = self.pageno.s.trim().to_string();
        self.focus = Focus::None;
        let Some(d) = self.here() else { return };
        // The printed number first, because that is what a reference gives.
        let n = d.info.sizes.len() as u32;
        let i = d.info.labels.iter().position(|l| l.eq_ignore_ascii_case(&t)).map(|i| i as u32).or(t.parse::<u32>().ok().filter(|p| *p >= 1 && *p <= n).map(|p| p - 1));
        match i { Some(i) => self.go(i, 0.0, true), None => self.say(format!("There is no page {t}")) }
    }

    // ------------------------------------------------------------ keyboard

    pub fn typed(&mut self, u: u16) {
        let c = match u { 0xd800..=0xdbff => { self.high = Some(u); return; } 0xdc00..=0xdfff => match self.high.take().and_then(|h| char::decode_utf16([h, u]).next()?.ok()) { Some(c) => c, None => return }, _ => match char::from_u32(u as u32) { Some(c) => c, None => return } };
        if c.is_control() { return; }
        self.insert(c.encode_utf8(&mut [0; 4]));
    }
    fn insert(&mut self, t: &str) {
        match &mut self.pop {
            Some(Pop::List { field: Some(f), .. }) => { f.insert(t); return self.filtered(); }
            Some(Pop::Prompt { f, .. }) => { f.insert(t); return self.dirty(); }
            Some(Pop::Source { f, at, .. }) => { f[*at].insert(t); return self.dirty(); }
            Some(Pop::Pen { name, hex, at, .. }) => { match at { 0 => name.insert(t), 2 => hex.insert(t), _ => {} } return self.dirty(); }
            Some(_) => return,
            None => {}
        }
        match self.focus {
            Focus::Search => { self.search.insert(t); self.look(true); }
            Focus::PageNo => self.pageno.insert(t),
            Focus::Notes => { self.nfind.insert(t); self.side_y.set(0.0); }
            Focus::None => {
                // Single letters work as in SumatraPDF, and numbers mark the selection.
                match t { "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if self.sel.is_some() => { if let Some(k) = self.pens().get((t.as_bytes()[0] - b'1') as usize).map(|p| p.0) { return self.highlight(k, false); } }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if self.marker || !self.picked().is_empty() => { if let Some(k) = self.pens().get((t.as_bytes()[0] - b'1') as usize).map(|p| p.0) { return self.run(if self.picked().is_empty() { Act::PenNow(k) } else { Act::Recolour(k) }); } } "/" => return self.focus_search(), "j" => self.scroll(0.0, 80.0 * self.gfx.s), "k" => self.scroll(0.0, -80.0 * self.gfx.s), "n" => self.turn(1), "p" => self.turn(-1), "+" => self.zoom(1.2, None), "-" => self.zoom(1.0 / 1.2, None), "g" => return self.command(C::GoTo), "a" => return self.command(C::Area), _ => {} }
            }
        }
        self.dirty();
    }
    fn filtered(&mut self) { let (q, title) = if let Some(Pop::List { field: Some(f), title, .. }) = &self.pop { (f.s.clone(), title.clone()) } else { return }; let v = match title.as_str() { KNOWN => self.known(&q), BUTTONS => self.buttons(&q), _ => self.commands(&q) }; if let Some(Pop::List { items, sel, top, .. }) = &mut self.pop { (*items, *sel, *top) = (v, 0, 0.0); } self.speak_item(); self.dirty(); }
    fn pasted(&mut self) { if let Some(t) = sys::paste_text(self.hwnd) { let t: String = t.split_whitespace().collect::<Vec<_>>().join(" "); self.insert(&t); } }

    pub fn escape(&mut self) {
        if self.pop.is_some() { let locked = matches!(&self.pop, Some(Pop::Prompt { then: Then::Password(_), .. })); self.pop = None; self.quitting = false; if locked && let Some(i) = self.id() { self.close(i, true); } }
        else if self.stop_glide() {}
        else if self.focus != Focus::None { if self.focus == Focus::Notes { self.nfind = Field::default(); } self.focus = Focus::None; }
        else if self.peek.is_some() { self.peek = None; }
        else if self.sel.is_some() || self.mark.is_some() || self.area_mode { (self.sel, self.mark, self.area_mode) = (None, None, false); }
        else if !self.picked().is_empty() { self.pick(vec![]); }
        else if self.marker { self.marker = false; }
        else if self.reading.is_some() { self.reading = None; }
        else if self.full { self.fx.push(Fx::Full); }
        else if !self.search.s.is_empty() { self.search = Field::default(); self.look(false); }
        self.dirty();
    }
    pub fn key(&mut self, vk: u16) -> bool { let d = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0; self.press(VIRTUAL_KEY(vk), d(VK_CONTROL), d(VK_SHIFT), d(VK_MENU)) }
    pub fn press(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> bool {
        // AltGr writes characters on many keyboards.
        if ctrl && alt { return false; }
        self.dirty();
        if vk == VK_ESCAPE { self.escape(); return true; }
        if ctrl && vk == VK_V { self.pasted(); return true; }
        // Lists and dialogs
        let mut chosen = None;
        match &mut self.pop {
            Some(Pop::List { field, items, sel, .. }) => {
                let n = items.len();
                match vk {
                    VK_DOWN | VK_TAB if n > 0 && !shift => *sel = (*sel + 1) % n,
                    VK_UP | VK_TAB if n > 0 => *sel = (*sel + n - 1) % n,
                    VK_NEXT => *sel = (*sel + 8).min(n.saturating_sub(1)),
                    VK_PRIOR => *sel = sel.saturating_sub(8),
                    VK_RETURN => chosen = Some(*sel),
                    _ => { if field.as_mut().is_some_and(|f| f.key(vk, ctrl)) { self.filtered(); } return !ctrl && !alt && field_key(vk); }
                }
                if let Some(i) = chosen { self.run(Act::Item(i)); } else { self.keep_item(); self.speak_item(); }
                return true;
            }
            Some(Pop::Prompt { f, .. }) => { if vk == VK_RETURN { self.answer(); return true; } return f.key(vk, ctrl); }
            Some(Pop::Pen { name, hex, at, .. }) => {
                match vk {
                    VK_RETURN => self.pen_done(),
                    VK_TAB => *at = (*at + if shift { 2 } else { 1 }) % 3,
                    _ if *at == 0 => return name.key(vk, ctrl),
                    _ if *at == 2 => return hex.key(vk, ctrl),
                    VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                        let i = SWATCHES.iter().position(|c| parse_hex(&hex.s) == Some(*c)).unwrap_or(0) as i32;
                        let d = match vk { VK_LEFT => -1, VK_RIGHT => 1, VK_UP => -9, _ => 9 };
                        self.run(Act::PenColour(SWATCHES[(i + d).rem_euclid(27) as usize]));
                    }
                    _ => {}
                }
                return true;
            }
            Some(Pop::Source { kind, f, at, .. }) => {
                let l = Self::parts(*kind);
                let i = l.iter().position(|p| p == at).unwrap_or(0);
                match vk {
                    VK_TAB => { let p = l[(i + if shift { l.len() - 1 } else { 1 }) % l.len()]; self.part(p); }
                    VK_UP | VK_DOWN => { let k = (*kind + if vk == VK_UP { 4 } else { 1 }) % 5; self.run(Act::WorkKind(k)); }
                    // With only a number the next step is to look it up.
                    VK_RETURN if *at == P::Link as usize && (f[P::Authors as usize].s.is_empty() || f[P::Year as usize].s.is_empty()) && !f[*at].s.trim().is_empty() => self.online(),
                    VK_RETURN => self.source_done(),
                    _ => return f[*at].key(vk, ctrl),
                }
                return true;
            }
            Some(Pop::Keys(c)) => {
                let c = *c;
                if matches!(vk, VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) { return true; }
                if vk == VK_BACK || vk == VK_DELETE { self.keys_done(c, None); return true; }
                match combo(vk, ctrl, shift, alt) { Some(k) => self.keys_done(c, Some(k)), None => self.say("Use Ctrl or Alt with a letter or a number, or a key from F1 to F12") }
                return true;
            }
            Some(Pop::Text { .. }) => { if vk == VK_RETURN { self.pop = None; } return true; }
            Some(Pop::Settings { .. }) => { self.settings_key(vk, ctrl, shift); return true; }
            None => {}
        }
        // Fields in the toolbar
        match self.focus {
            Focus::Search if !alt => {
                match vk { VK_RETURN => { if self.found.is_empty() { self.look(true); } else { self.step_hit(if shift { -1 } else { 1 }); } return true; } VK_DOWN | VK_TAB => { self.focus = Focus::None; return true; } _ => {} }
                let was = self.search.s.clone();
                if self.search.key(vk, ctrl) { if self.search.s != was { self.look(true); } return true; }
            }
            Focus::Notes if !alt => { if matches!(vk, VK_RETURN | VK_DOWN | VK_TAB) { self.focus = Focus::None; return true; } if self.nfind.key(vk, ctrl) { self.side_y.set(0.0); return true; } }
            Focus::PageNo if !alt => { if vk == VK_RETURN { self.go_page_field(); return true; } if self.pageno.key(vk, ctrl) { return true; } }
            _ => {}
        }
        let line = 60.0 * self.gfx.s;
        // The user's own keys come before the usual ones.
        if let Some(k) = combo(vk, ctrl, shift, alt) && let Some(c) = CMDS.iter().find(|c| self.set.keys.get(&format!("{:?}", c.0)) == Some(&k)) { self.command(c.0); return true; }
        if self.glide && !ctrl && !alt && matches!(vk, VK_UP | VK_DOWN) { let v = self.set.get(O::Glide); let v = if vk == VK_UP { v.saturating_sub(1) } else { (v + 1).min(3) }; self.choose(O::Glide, v); self.say(["Slow", "Normal", "Fast", "Faster"][v as usize]); return true; }
        // One chosen mark: the arrows move its end, or its start with Ctrl, by letters, or by words with Alt.
        if shift && matches!(vk, VK_LEFT | VK_RIGHT) && self.sel.is_none() && !self.picked().is_empty() { self.stretch(vk == VK_RIGHT, ctrl, alt); return true; }
        if vk == VK_RETURN && !ctrl && !alt && self.sel.is_none() && let [n] = self.picked()[..] { let id = n.id; self.run(Act::NoteEdit(id)); return true; }
        let c = match (vk, ctrl, shift, alt) {
            (VK_Y, true, ..) | (VK_Z, true, true, _) => C::Redo, (VK_1, false, false, true) => C::Marker, (VK_A, true, true, _) => C::Cite, (VK_R, true, true, _) => C::FullRef, (VK_E, true, true, _) => C::Source, (VK_M, true, false, _) => C::Sticky,
            (VK_O, true, false, _) => C::Open, (VK_O, true, true, _) => C::Reopen, (VK_H, true, ..) => C::History, (VK_D, true, ..) => C::Bookmark, (VK_F7, ..) => C::Ruler, (VK_F9, ..) => C::Glide, (VK_W | VK_F4, true, ..) => C::Close, (VK_S, true, false, _) => C::Save, (VK_S, true, true, _) => C::SaveAs, (VK_P, true, ..) => C::Print, (VK_F, true, false, _) => C::Find, (VK_F, true, true, _) => C::Results, (VK_G, true, ..) => C::GoTo,
            (VK_F3, _, false, _) => C::NextHit, (VK_F3, _, true, _) => C::PrevHit, (VK_K, true, ..) => C::Palette, (VK_C | VK_INSERT, true, false, _) => C::Copy, (VK_C, true, true, _) => C::CopyRef, (VK_A, true, ..) => C::All, (VK_Z, true, ..) => C::Undo, (VK_I, true, ..) => C::Paper, (VK_R, true, ..) => C::Rotate,
            (VK_OEM_PLUS | VK_ADD, true, ..) => C::In, (VK_OEM_MINUS | VK_SUBTRACT, true, ..) => C::Out, (VK_0 | VK_NUMPAD0, true, ..) => C::Page, (VK_1 | VK_NUMPAD1, true, ..) => C::Real, (VK_2 | VK_NUMPAD2, true, ..) => C::Width, (VK_6 | VK_NUMPAD6, true, ..) => C::One, (VK_7 | VK_NUMPAD7, true, ..) => C::Two, (VK_8 | VK_NUMPAD8, true, ..) => C::Book,
            (VK_OEM_5 | VK_OEM_102, true, false, _) => C::Split, (VK_OEM_5 | VK_OEM_102, true, true, _) => C::Stack, (VK_T, true, true, _) => C::Thumbs, (VK_N, true, true, _) => C::Notes, (VK_OEM_COMMA, true, ..) => C::Settings, (VK_F12, ..) => C::Contents, (VK_F1, ..) => C::Help, (VK_M, true, true, _) => C::Memory, (VK_F11, ..) => C::Full, (VK_F8, ..) => C::Read, (VK_LEFT, _, _, true) => C::Back, (VK_RIGHT, _, _, true) => C::Forward, (VK_HOME, ..) => C::First, (VK_END, ..) => C::Last,
            (VK_TAB, true, back, _) => {
                let n = self.docs.len();
                if n > 1 { let i = self.docs.iter().position(|d| Some(d.id) == self.id()).unwrap_or(0); let id = self.docs[(i + if back { n - 1 } else { 1 }) % n].id; self.show_doc(id); }
                return true;
            }
            (VK_F6, ..) => { self.act = (self.act + 1) % self.panes.len(); let t = format!("View {}", self.act + 1); self.announce(&t); return true; }
            (_, false, _, false) if self.here().is_some() => {
                let wide = self.v().most().0 > 0.0;
                match vk {
                    VK_DOWN => self.scroll(0.0, line), VK_UP => self.scroll(0.0, -line),
                    VK_RIGHT if wide => self.scroll(line, 0.0), VK_LEFT if wide => self.scroll(-line, 0.0),
                    // In a book that runs from right to left, the left key goes on.
                    VK_RIGHT => self.turn(if self.v().rtl { -1 } else { 1 }), VK_LEFT => self.turn(if self.v().rtl { 1 } else { -1 }),
                    VK_NEXT => self.page_step(1), VK_PRIOR => self.page_step(-1), VK_SPACE => self.page_step(if shift { -1 } else { 1 }),
                    VK_DELETE | VK_BACK if self.picked().is_empty() => { if vk == VK_DELETE && let Some((id, _)) = self.note_under() { self.pick(vec![id]); self.run(Act::MarksGone); } }
                    VK_DELETE | VK_BACK => self.run(Act::MarksGone),
                    VK_APPS => { let at = self.mouse; self.context(at); }
                    _ => return false,
                }
                return true;
            }
            _ => return false,
        };
        // A command with other keys of its own, or whose keys were given away, leaves the usual ones free.
        if !self.set.keys.contains_key(&format!("{c:?}")) { self.command(c); }
        true
    }
    fn keep_item(&mut self) {
        let (h, k) = (self.list_height(), self.item_h());
        if let Some(Pop::List { sel, top, .. }) = &mut self.pop { let y = *sel as f32 * k; *top = top.clamp((y + k - h).max(0.0), y); }
    }
    pub fn list_height(&self) -> f32 { let Some(Pop::List { items, field, title, .. }) = &self.pop else { return 0.0 }; let head = if field.is_some() { 64.0 } else if title.is_empty() { 8.0 } else { 48.0 }; let k = self.item_h(); (items.len() as f32 * k).min(self.size.1 - 2.0 * 48.0 - head - 8.0).min(k * 14.0).max(k) }
    fn settings(&mut self, tab: u8) { self.pop = Some(Pop::Settings { tab, top: 0.0, sel: (0, 0) }); self.announce(&format!("Settings, {}", TABS[tab as usize])); self.dirty(); }
    fn settings_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let Some(Pop::Settings { tab, sel, .. }) = &self.pop else { return };
        let (tab, mut sel, n) = (*tab, *sel, TABS.len() as u8);
        match vk { VK_TAB if ctrl => return self.settings((tab + if shift { n - 1 } else { 1 }) % n), VK_NEXT => return self.settings((tab + 1) % n), VK_PRIOR => return self.settings((tab + n - 1) % n), _ => {} }
        let lines = self.settings_lines(tab);
        let n = lines.len();
        match vk { VK_TAB if shift => sel = ((sel.0 + n - 1) % n, 0), VK_DOWN | VK_TAB => sel = ((sel.0 + 1) % n, 0), VK_UP => sel = ((sel.0 + n - 1) % n, 0), VK_LEFT | VK_RIGHT | VK_SPACE | VK_RETURN => {} _ => return }
        let go = matches!(vk, VK_RETURN | VK_SPACE);
        let (mut act, mut t) = (None, String::new());
        match &lines[sel.0].what {
            What::Choice(i) => {
                let r = &ROWS[*i];
                let v = self.set.get(r.o) as usize;
                let v = match vk { VK_LEFT => v.saturating_sub(1), VK_RIGHT => (v + 1).min(r.of.len() - 1), _ if go => (v + 1) % r.of.len(), _ => v } as u8;
                if v != self.set.get(r.o) { act = Some(Act::Set(r.o, v)); }
                t = format!("{}, {}", r.name, r.of[v as usize]);
            }
            What::Pen(k) => { if go { act = Some(Act::Pen(*k)); } t = k.map_or("Add a colour".into(), |k| format!("Colour {}", self.kind_name(k))); }
            What::Do(name, note, b) => {
                if !b.is_empty() { match vk { VK_LEFT => sel.1 = sel.1.saturating_sub(1), VK_RIGHT => sel.1 = (sel.1 + 1).min(b.len() - 1), _ if go => act = b.get(sel.1).map(|b| b.1.clone()), _ => {} } }
                t = format!("{name}. {note}. {}", b.get(sel.1).map_or("", |b| b.0));
            }
            What::Say(s) => t += s,
            What::Key(name, k) => t = format!("{name}, {k}"),
        }
        // The chosen line stays in view, with its heading.
        let (y, h, room) = (lines[..sel.0].iter().map(Line::tall).sum::<f32>(), lines[sel.0].tall(), self.settings_body().h);
        let most = self.settings_most(&lines);
        if let Some(Pop::Settings { top, sel: s, .. }) = &mut self.pop { *s = sel; *top = top.clamp((y + h - room).max(0.0), y).min(most); }
        if !go || act.is_none() { self.announce(&t); }
        if let Some(a) = act { self.run(a); }
    }
    pub fn settings_most(&self, l: &[Line]) -> f32 { (l.iter().map(Line::tall).sum::<f32>() - self.settings_body().h).max(0.0) }
    pub fn settings_body(&self) -> Rect { let r = self.settings_rect(); Rect::new(r.x + 16.0, r.y + 120.0, r.w - 32.0, r.h - 136.0) }
    /// The lines of a tab, from the top to the bottom.
    pub fn settings_lines(&self, tab: u8) -> Vec<Line> {
        let w = self.settings_body().w - 16.0;
        let srow = self.srow();
        let choice = |head, l: std::ops::RangeInclusive<usize>| l.enumerate().map(move |(n, i)| Line { head: if n == 0 { head } else { "" }, what: What::Choice(i), h: srow });
        let act = |head, name: &str, note: String, b: Vec<(&'static str, Act)>| Line { head, what: What::Do(name.into(), note, b), h: srow };
        let say = |head, t: &str| Line { head, h: self.gfx.layout(t, BODY, w, 2000.0, Al::Justify, 0).map_or(40.0, |l| self.gfx.size(&l).1.ceil()) + 16.0, what: What::Say(t.into()) };
        match tab {
            0 => {
                let mut v: Vec<Line> = choice("Colours", 0..=2).chain(choice("Window", 21..=23)).collect();
                v.push(act("", "Buttons of the toolbar", "Also with a right-click on it".into(), vec![("Usual", Act::Tool(None)), ("Choose", Act::Cmd(C::Tools))]));
                v.extend(choice("Reading aids", 16..=17));
                v
            }
            1 => choice("Pages", 3..=5).chain(choice("E-books", 6..=9)).chain(choice("Voice and search", 14..=15)).collect(),
            2 => {
                let mut v: Vec<Line> = choice("Marks", 13..=13).chain(choice("", 18..=18)).collect();
                v.extend(self.pens().iter().enumerate().map(|(n, p)| Line { head: if n == 0 { "Colours and their meaning" } else { "" }, what: What::Pen(Some(p.0)), h: srow }));
                v.push(Line { head: "", what: What::Pen(None), h: srow });
                v.extend(choice("References", 19..=20));
                v
            }
            3 => {
                let mut b = vec![("Open", Act::MemShow), ("Change", Act::Cmd(C::MemFolder))];
                if self.dir != self.base { b.insert(0, ("Usual folder", Act::MemUsual)); }
                let mut v = vec![
                    act("The folder", "Kept in", self.dir.to_string_lossy().into_owned(), b),
                    act("", "What it knows", "Every document, also those whose file is gone".into(), vec![("Show the list", Act::Cmd(C::Memory))]),
                    say("How it works", "The memory holds your marks and notes, bookmarks, last page, references, colours and history. It is written at once, apart from your documents, with one small file for each of them."),
                    say("", "When you delete, move or rename a document, its memory stays untouched. Open the same document again, from any folder or as a new download, and everything comes back by itself. The reader knows it by its content, not by its name."),
                    say("", "Marks that a new copy of a PDF lacks are shown on its pages again. The file itself stays unchanged until you add a mark of your own or press Ctrl+S, and Ctrl+Z takes them back out."),
                    say("", "For another edition, open it, then choose the old one in the list and copy its memory. Each mark looks for its words in the new text."),
                    say("", "Choose a folder on a USB stick, or one that OneDrive or another service keeps in step, to have the same memory on several computers. Use it on one computer at a time. When the folder cannot be reached, the reader works on and joins the new notes later."),
                ];
                v.extend(choice("What is kept", 10..=12).chain(choice("", 24..=24)));
                v.push(act("", "Forget everything", "Deletes the history and the whole memory".into(), vec![("Forget", Act::Cmd(C::Forget))]));
                v
            }
            4 => {
                let mut v = vec![
                    say("First steps", "Open a document with Ctrl+O, or drop it on the window. Select words and press a number from 1 to 9 to mark them in the colour with that number. Press Ctrl+K and type what you want to do: every command of the program is there."),
                    say("", "To quote, select the words and press Ctrl+Shift+C. The passage is copied with its author, year and page. Marks and bookmarks return when you open the document again: the Memory tab explains how."),
                    say("Make it yours", "The Look tab has the colours, the spacing, the side of the panel and the buttons of the toolbar. Right-click the toolbar to add or remove a button, right-click a colour to change it, and pull the line between two views to share the room. Everything is saved by itself: nothing is asked when you close."),
                    act("Keys", "Your own keys", "Give any command the keys that you like".into(), vec![("Change", Act::Cmd(C::Keys))]),
                ];
                v.extend(CMDS.iter().map(|c| (c.2, self.keys_of(c.0))).filter(|c| !c.1.is_empty()).map(|c| Line { head: "", what: What::Key(c.0.into(), c.1.into()), h: 32.0 }));
                v
            }
            _ => vec![
                say("Quiet Reader", concat!("Version ", env!("CARGO_PKG_VERSION"), " for Windows on ARM. A calm reader for PDF, e-books, comics, Office files and pictures, with marks, notes and references for study and research.")),
                act("", "Built by", "y-alshafai".into(), vec![("Open GitHub", Act::Url("https://github.com/y-alshafai"))]),
                act("", "New versions", "Opens the page of the versions in your browser".into(), vec![("Look for one", Act::Url(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases")))]),
                act("", "Report a problem", "Opens a page on GitHub. Nothing is sent by itself".into(), vec![("Report", Act::Url(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues")))]),
                act("Licence and thanks", "Free software", "GNU Affero General Public License, version 3 or later".into(), vec![("Source code", Act::Url(env!("CARGO_PKG_REPOSITORY")))]),
                act("", "MuPDF", "Draws the pages. By Artifex Software".into(), vec![("Website", Act::Url("https://mupdf.com"))]),
                act("", "SumatraPDF", "The light reader that gave the idea".into(), vec![("Website", Act::Url("https://www.sumatrapdfreader.org"))]),
                say("Privacy", "No account, no advertising and no statistics. The program goes online only when you look up a reference by its DOI or ISBN, and then it sends that number alone."),
                act("Windows", "Open with", "Offer Quiet Reader for documents in Windows".into(), vec![("Remove", Act::Cmd(C::NoOpenWith)), ("Add", Act::Cmd(C::OpenWith))]),
            ],
        }
    }
    pub fn settings_rect(&self) -> Rect { let (w, h) = ((self.size.0 - 48.0).min(760.0), (self.size.1 - 48.0).min(720.0)); Rect::new(((self.size.0 - w) / 2.0).round(), ((self.size.1 - h) / 2.0).round(), w, h) }

    // ------------------------------------------------------------ mouse

    /// The view under the pointer and the pointer in it, in pixels.
    pub fn over(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> { (0..self.panes.len()).find(|p| self.area(*p).has(x, y)).map(|p| { let a = self.area(p); (p, (x - a.x) * self.gfx.s, (y - a.y) * self.gfx.s) }) }
    /// The page, the point on it and its text.
    fn spot(&self, pane: usize, x: f32, y: f32) -> Option<(u32, f32, f32, bool, Arc<Page>)> {
        let d = self.panes[pane].doc.and_then(|i| self.doc(i)).filter(|d| d.ready())?;
        let v = &self.panes[pane].v;
        let g = v.nearest(x, y)?;
        let (px, py) = v.to_page(g, x, y);
        Some((g, px, py, v.at(g).has(x, y), d.pages.get(&g)?.clone()))
    }
    fn note_under(&self) -> Option<(i64, String)> {
        let (p, x, y) = self.over(self.mouse.0, self.mouse.1)?;
        let (g, px, py, inside, _) = self.spot(p, x, y)?;
        let d = self.doc(self.panes[p].doc?)?;
        d.notes.iter().rev().find(|n| inside && n.page == g && n.places().iter().any(|b| b.inset(-2.0).has(px, py))).map(|n| (n.id, n.text.clone()))
    }
    fn hit(&self, x: f32, y: f32) -> Option<Act> { self.hits.borrow().iter().rev().find(|h| h.0.has(x, y)).map(|h| h.1.clone()) }
    pub fn caption(&self, x: f32, y: f32) -> u8 { if self.full || self.pop.is_some() || y > self.m() + self.row() { return 0; } match self.hit(x, y) { Some(Act::Win(1)) => 2, Some(Act::Drag) => 1, _ => 0 } }

    pub fn moved(&mut self, x: f32, y: f32) {
        let was = self.mouse;
        self.mouse = (x, y);
        match self.drag {
            Drag::No => {}
            Drag::Pan { x: a, y: b } => { let s = self.gfx.s; self.drag = Drag::Pan { x, y }; let v = &mut self.panes[self.act].v; v.x.to -= (x - a) * s; v.y.to -= (y - b) * s; v.bound(); (v.x.v, v.y.v) = (v.x.to, v.y.to); return self.dirty(); }
            Drag::Bar { pane, grab } => { let (t, h) = self.bar(pane).map_or((0.0, 1.0), |b| (b.0.y, b.0.h - b.1.h)); let v = &mut self.panes[pane].v; let m = v.most().1; v.y.set(((y - grab - t) / h.max(1.0)).clamp(0.0, 1.0) * m); v.bound(); return self.dirty(); }
            Drag::SideBar(grab) => { if let Some((t, b)) = self.side_bar() { let m = (self.side_h.get() - t.h).max(0.0); self.side_y.set(((y - grab - t.y) / (t.h - b.h).max(1.0)).clamp(0.0, 1.0) * m); } return self.dirty(); }
            Drag::Edge => { let m = self.m(); self.set.side_w = if self.on_right() { self.size.0 - m - x } else { x - m }.clamp(240.0, 480.0).round(); return self.arrange(); }
            Drag::Split => { let r = self.room(); self.set.split = if self.stacked() { (y - r.y) / r.h.max(1.0) } else { (x - r.x) / r.w.max(1.0) }.clamp(0.2, 0.8); return self.arrange(); }
            Drag::Area { pane, page, from } => {
                let a = self.area(pane);
                let s = self.gfx.s;
                let q = self.panes[pane].v.to_page(page, (x - a.x) * s, (y - a.y) * s);
                self.mark = Some((pane, page, Rect::new(from.0.min(q.0), from.1.min(q.1), (from.0 - q.0).abs(), (from.1 - q.1).abs())));
                return self.dirty();
            }
            Drag::Text { by, from } => {
                let Some(s) = self.sel else { return };
                let a = self.area(s.pane);
                let k = self.gfx.s;
                // At the edge the page moves on.
                if y > a.bottom() - 24.0 { self.scroll(0.0, 30.0 * k); } else if y < a.y + 24.0 { self.scroll(0.0, -30.0 * k); }
                if let Some((g, px, py, _, p)) = self.spot(s.pane, (x - a.x) * k, (y - a.y) * k) && let Some(i) = p.text.caret(px, py) {
                    let (lo, hi) = match by { 1 => { let w = p.text.word(i.min(p.text.ch.len() - 1)); (w.start, w.end) } 2 => { let w = p.text.paragraph(i.min(p.text.ch.len() - 1)); (w.start, w.end) } _ => (i, i) };
                    let (lo, hi) = ((g, lo), (g, hi));
                    self.sel = Some(if lo < from.0 { Sel { a: from.1, b: lo, ..s } } else { Sel { a: from.0, b: hi.max(from.1), ..s } });
                }
                return self.dirty();
            }
        }
        // A new control under the pointer, or a new thing on the page.
        let hot = self.hits.borrow().iter().rev().find(|h| h.0.has(x, y)).map(|h| h.0);
        if hot != self.hot { self.hot = hot; self.dirty(); }
        if let Some(p) = &self.peek && !self.peek_rect(p).is_some_and(|r| r.inset(-12.0).has(x, y)) && (p.at.0 - x).hypot(p.at.1 - y) > 20.0 { self.peek = None; self.dirty(); }
        if was != self.mouse && hot.is_none() && self.peek.is_none() { unsafe { SetTimer(Some(self.hwnd), T_HOVER, 350, None); } }
        if self.set.get(O::Ruler) == 1 && self.pop.is_none() { self.dirty(); }
        self.cursor.set(self.shape(x, y));
    }
    /// 0 arrow, 1 text, 2 hand, 3 cross, 4 sideways, 5 up and down
    fn shape(&self, x: f32, y: f32) -> u8 {
        if self.pop.is_some() { return 0; }
        if self.on_edge(x, y) { return 4; }
        if self.on_split(x, y) { return if self.stacked() { 5 } else { 4 }; }
        if let Some(a) = self.hit(x, y) { return if matches!(a, Act::Grip(_)) { 4 } else { 0 }; }
        let Some((p, u, v)) = self.over(x, y) else { return 0 };
        if self.area_mode || unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0 && self.here().is_some() { return 3; }
        let Some((_, px, py, inside, t)) = self.spot(p, u, v) else { return 0 };
        if !inside { return 0; }
        if t.links.iter().any(|l| l.0.has(px, py)) || self.note_under().is_some() && !self.marker { return 2; }
        if t.text.lines.iter().any(|l| l.r.inset(-2.0).has(px, py)) { 1 } else { 0 }
    }
    fn on_edge(&self, x: f32, y: f32) -> bool { self.side_rect().is_some_and(|r| (x - if self.on_right() { r.x } else { r.right() }).abs() < 5.0 && y > r.y) }
    pub fn left(&mut self) { self.mouse = (-1.0, -1.0); self.hot = None; self.dirty(); }

    /// The pointer rests: shows what a link, a reference or a note says.
    pub fn hover(&mut self) {
        if self.pop.is_some() || !matches!(self.drag, Drag::No) || self.peek.is_some() || self.hit(self.mouse.0, self.mouse.1).is_some() { return; }
        let Some((p, x, y)) = self.over(self.mouse.0, self.mouse.1) else { return };
        let Some((g, px, py, true, t)) = self.spot(p, x, y) else { return };
        self.peeks += 1;
        let Some(d) = self.panes[p].doc.and_then(|i| self.doc(i)) else { return };
        let mut k = Peek { id: self.peeks, at: self.mouse, pane: p, text: None, img: None, to: None };
        let scale = 1.25 * self.gfx.s;
        if let Some(n) = self.note_under().filter(|n| !n.1.is_empty() && !d.picks.contains(&n.0)) { k.text = Some(n.1); }
        else if let Some(l) = t.links.iter().find(|l| l.0.has(px, py)) { match &l.1 { Goto::Web(u) => k.text = Some(u.clone()), Goto::Page(q, v) => d.h.send(Cmd::PeekAt(k.id, (*q, *v), scale)) } }
        else if let Some(i) = t.text.over(px, py) && let Some((r, _)) = text::ref_at(&t.text, i) {
            // A figure on the same page can already be seen.
            if matches!(&r, Ref::Item(..)) && text::locate(&t.text, &r).is_some() { return; }
            d.h.send(Cmd::Peek(k.id, r, g, scale));
        }
        else { return; }
        self.peek = Some(k);
        self.dirty();
    }
    pub fn peek_rect(&self, p: &Peek) -> Option<Rect> {
        let (w, h) = if let Some(b) = &p.img { (b.w as f32 / self.gfx.s + 24.0, b.h as f32 / self.gfx.s + 24.0) } else { let t = p.text.as_ref()?; let l = self.gfx.layout(t, BODY, 336.0, 400.0, Al::Left, 0)?; let s = self.gfx.size(&l); (360.0f32.min(s.0 + 24.0), s.1.min(300.0) + 24.0) };
        let k = ((self.size.0 - 32.0) / w).min(1.0);
        let (w, h) = ((w * k).round(), (h * k).round());
        let x = (p.at.0 - w / 2.0).clamp(16.0, (self.size.0 - w - 16.0).max(16.0)).round();
        // Above the line, or below when there is no room.
        let y = if p.at.1 - h - 16.0 > self.chrome() { p.at.1 - h - 16.0 } else { (p.at.1 + 20.0).min(self.size.1 - h - 8.0) };
        Some(Rect::new(x, y.round(), w, h))
    }

    pub fn click(&mut self, x: f32, y: f32, right: bool) -> bool {
        self.moved(x, y);
        let t = sys::ticks();
        let (lt, lx, ly, n) = self.last_click;
        let count = if t - lt < 450 && (lx - x).abs() < 4.0 && (ly - y).abs() < 4.0 && !right { n % 3 + 1 } else { 1 };
        self.last_click = (t, x, y, count);
        self.dirty();
        self.stop_glide();
        if self.pop.is_some() {
            if right && let (Some(Act::Item(i)), Some(Pop::List { items, .. })) = (self.hit(x, y), &self.pop) && let Some(Act::Cmd(c)) = items.get(i).map(|x| x.act.clone()) { self.run(Act::SetKeys(c)); return false; }
            match self.hit(x, y) { Some(a) => self.run(a), None => self.escape() }
            return false;
        }
        if right && !self.full && self.bar_rect().has(x, y) {
            let mut v = vec![item('\u{e70f}', "Choose the buttons", self.keys_of(C::Tools), Act::Cmd(C::Tools))];
            if let Some(Act::Cmd(c)) = self.hit(x, y) && self.tools.contains(&c) { v.insert(0, item('\u{e74d}', "Remove this button", "", Act::Tool(Some(c)))); }
            self.list("", Some((x, y)), v);
            return false;
        }
        if let Some(a) = self.hit(x, y) {
            if right { match a { Act::Note(id) => self.run(Act::NoteMenu(id)), Act::Tab(id) => self.tab_menu(id), Act::Kind(k) | Act::Filter(k) | Act::Recolour(k) | Act::PenNow(k) => self.run(Act::Pen(Some(k))), _ => {} } return false; }
            match a {
                Act::Scroll => { if let Some(p) = (0..self.panes.len()).find(|p| self.bar(*p).is_some_and(|b| b.0.has(x, y))) { let b = self.bar(p).unwrap().1; self.drag = Drag::Bar { pane: p, grab: if b.has(x, y) { y - b.y } else { b.h / 2.0 } }; self.moved(x, y); } }
                Act::SideScroll => { if let Some((_, b)) = self.side_bar() { self.drag = Drag::SideBar(if b.has(x, y) { y - b.y } else { b.h / 2.0 }); self.moved(x, y); } }
                Act::Grip(_) => self.run(a),
                Act::Field => { self.focus_search(); if count > 1 { self.search.all = true; } }
                a => { if !matches!(a, Act::PageNo) { self.focus = Focus::None; } self.run(a); return false; }
            }
            return true;
        }
        self.focus = Focus::None;
        if self.on_edge(x, y) { self.drag = Drag::Edge; return true; }
        if self.on_split(x, y) { if count == 2 { self.set.split = 0.5; self.arrange(); } self.drag = Drag::Split; return true; }
        let Some((p, u, v)) = self.over(x, y) else { return false };
        self.act = p;
        self.peek = None;
        if right { self.context((x, y)); return false; }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        if (self.area_mode || ctrl) && self.here().is_some() && let Some(g) = self.panes[p].v.nearest(u, v) {
            let from = self.panes[p].v.to_page(g, u, v);
            (self.sel, self.mark, self.area_mode) = (None, None, false);
            self.drag = Drag::Area { pane: p, page: g, from };
            return true;
        }
        self.mark = None;
        if let Some(d) = self.id().and_then(|i| self.doc_mut(i)) { d.picks.clear(); }
        let Some((g, px, py, inside, t)) = self.spot(p, u, v) else { self.sel = None; self.drag = Drag::Pan { x, y }; return self.here().is_some() };
        if inside && count == 1 && let Some(l) = t.links.iter().find(|l| l.0.has(px, py)) {
            match l.1.clone() { Goto::Page(q, v) => self.go(q, v.max(0.0), true), Goto::Web(u) => self.fx.push(Fx::Web(u)) }
            return false;
        }
        // Text starts a selection, the rest of the page moves it.
        let on = inside && t.text.lines.iter().any(|l| l.r.inset(-3.0).has(px, py));
        let doc = self.panes[p].doc.unwrap();
        if let (true, Some(i)) = (on, t.text.caret(px, py)) {
            if shift && let Some(s) = self.sel.filter(|s| s.doc == doc) { self.sel = Some(Sel { b: (g, i), pane: p, ..s }); self.drag = Drag::Text { by: 0, from: (s.a, s.a) }; return true; }
            let at = t.text.over(px, py).unwrap_or(i.min(t.text.ch.len() - 1));
            let r = match count { 2 => t.text.word(at), 3 => t.text.paragraph(at), _ => i..i };
            let (a, b) = ((g, r.start), (g, r.end));
            self.sel = Some(Sel { doc, pane: p, a, b });
            self.drag = Drag::Text { by: count - 1, from: (a, b) };
        } else { self.sel = None; self.drag = Drag::Pan { x, y }; }
        true
    }
    pub fn release(&mut self) {
        let still = (self.mouse.0 - self.last_click.1).hypot(self.mouse.1 - self.last_click.2) < 4.0;
        match std::mem::replace(&mut self.drag, Drag::No) {
            Drag::Text { .. } if self.grip.is_some() => {
                if let (Some(id), Some(s), Some(from)) = (self.grip.take(), self.sel.take(), self.reach()) {
                    let ((a, b), page) = (s.ends(), from.1);
                    let g = (if a.0 < page { 0 } else { a.1 })..(if b.0 > page { usize::MAX } else { b.1 });
                    if a.0 <= page && page <= b.0 && g.start < g.end && let Some(d) = self.here() { d.h.send(Cmd::Reach(id, g)); }
                }
            }
            Drag::Text { .. } => {
                if self.sel.is_some_and(|s| s.a == s.b) { self.sel = None; if still && let Some((id, _)) = self.note_under() { self.pick(vec![id]); } }
                else if self.marker && self.sel.is_some() { let k = self.pen(); self.highlight(k, false); }
            }
            Drag::Pan { .. } if still => if let Some((id, _)) = self.note_under() { self.pick(vec![id]); },
            Drag::Area { .. } => { if self.mark.is_none_or(|m| m.2.w < 4.0 || m.2.h < 4.0) { self.mark = None; if still && let Some((id, _)) = self.note_under() { self.toggle_pick(id); } } }
            Drag::Edge | Drag::Split => self.save(),
            _ => {}
        }
        self.dirty();
    }
    pub fn dragging(&self) -> bool { !matches!(self.drag, Drag::No) }
    fn tab_menu(&mut self, id: u64) { let at = self.mouse; self.show_doc(id); self.list("", Some(at), vec![item('\u{e946}', "About this document", "", Act::Cmd(C::Props)), item('\u{e838}', "Show in its folder", "", Act::Cmd(C::Reveal)), item('\u{e711}', "Close", "Ctrl+W", Act::CloseTab(id)), item(' ', "Close the others", "", Act::Shut(id, false)), item(' ', "Close those to the right", "", Act::Shut(id, true)), item('\u{e7ac}', "Open in another app", "", Act::Cmd(C::OpenAs))]); }
    fn context(&mut self, at: (f32, f32)) {
        if let Some((id, _)) = self.note_under() { return self.run(Act::NoteMenu(id)); }
        if self.here().is_none() { return self.command(C::Palette); }
        let c = |c: C| { let x = CMDS.iter().find(|x| x.0 == c).unwrap(); item(x.1, x.2, self.keys_of(c), Act::Cmd(c)) };
        let v = if self.sel.is_some() { let mut v = vec![c(C::Copy), c(C::CopyRef), item('\u{e70f}', "Mark and write a note", "", Act::NewNote), item('\u{e767}', "Read from here", "", Act::ReadFrom)]; for (i, (k, c, t)) in self.pen_dots().into_iter().enumerate() { v.push(Item { dot: Some(c), ..item(' ', t, &(i + 1).to_string(), Act::Kind(k)) }); } if !self.chosen_word().is_empty() { v.push(item('\u{e82d}', "Look up in Wiktionary, in the browser", "", Act::Lookup)); } v }
            else { let mut v = vec![c(C::Area), c(C::Width), c(C::Page), c(C::Two), c(C::Rotate), c(C::Read)]; if self.here().unwrap().pages.get(&self.v().now()).is_some_and(|p| p.text.ch.is_empty()) { v.insert(0, c(C::Ocr)); } if let Some((g, x, y, ..)) = self.over(at.0, at.1).and_then(|(p, x, y)| self.spot(p, x, y)).filter(|s| s.3) { v.insert(0, item('\u{e70b}', "Put a note here", self.keys_of(C::Sticky), Act::Put(g, x as u32, y as u32))); } v.push(c(C::Bookmark)); v.push(c(C::Source)); v.push(c(C::Print)); v };
        self.list("", Some(at), v);
    }
    pub fn wheel(&mut self, d: f32, ctrl: bool, across: bool) {
        let (x, y) = self.mouse;
        let step = 100.0 * d;
        match &mut self.pop {
            Some(Pop::List { .. }) => { let (h, k) = (self.list_height(), self.item_h()); if let Some(Pop::List { items, top, .. }) = &mut self.pop { *top = (*top - step).clamp(0.0, (items.len() as f32 * k - h).max(0.0)); } return self.dirty(); }
            Some(Pop::Settings { tab, .. }) => { let tab = *tab; let m = self.settings_most(&self.settings_lines(tab)); if let Some(Pop::Settings { top, .. }) = &mut self.pop { *top = (*top - step).clamp(0.0, m); } return self.dirty(); }
            Some(_) => return,
            None => {}
        }
        if self.side_rect().is_some_and(|r| r.has(x, y)) { let h = self.side_body().map_or(0.0, |b| b.h); self.side_y.to = (self.side_y.to - step).clamp(0.0, (self.side_h.get() - h).max(0.0)); if !sys::motion() { self.side_y.v = self.side_y.to; } return self.animate(); }
        if let Some((p, ..)) = self.over(x, y) { self.act = p; }
        if self.here().is_none() { return; }
        if ctrl { return self.zoom(1.1f32.powf(d), Some((x, y))); }
        let s = self.gfx.s;
        // A page that fills the window turns, as in a book.
        if !across && (matches!(self.v().fit, Fit::Page) || self.here().is_some_and(|d| d.info.reflow)) && d.abs() >= 1.0 { return self.turn(if d > 0.0 { -1 } else { 1 }); }
        if across { self.scroll(step * s, 0.0) } else { self.scroll(0.0, -step * s) }
    }
    /// The scroll bar of a view: its track and its handle.
    pub fn bar(&self, p: usize) -> Option<(Rect, Rect)> {
        let (a, v) = (self.area(p), &self.panes[p].v);
        let m = v.most().1;
        if m <= 0.0 || v.rects.is_empty() { return None; }
        let t = Rect::new(a.right() - 14.0, a.y + 4.0, 12.0, a.h - 8.0);
        let h = (t.h * v.area.1 / v.total.1).max(32.0);
        Some((t, Rect::new(t.x + 2.0, t.y + (t.h - h) * v.y.v / m, 8.0, h)))
    }
    pub fn side_bar(&self) -> Option<(Rect, Rect)> {
        let b = self.side_body()?;
        let m = self.side_h.get() - b.h;
        if m <= 0.0 { return None; }
        let t = Rect::new(b.right() + 1.0, b.y, 10.0, b.h);
        let h = (t.h * b.h / self.side_h.get()).max(32.0);
        Some((t, Rect::new(t.x + 1.0, t.y + (t.h - h) * (self.side_y.v / m).min(1.0), 6.0, h)))
    }
}
pub fn day_name(today: u64, day: u64) -> &'static str { match today.saturating_sub(day) { 0 => "Today", 1 => "Yesterday", 2..=6 => "The last days", 7..=30 => "This month", _ => "Earlier" } }
/// Keys that a command may have, written as in the list of commands.
fn combo(vk: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> Option<String> {
    let k = match vk.0 { n @ 0x30..=0x39 | n @ 0x41..=0x5a if ctrl || alt => (n as u8 as char).to_string(), n @ 0x70..=0x7b if n != 0x79 => format!("F{}", n - 0x6f), _ => return None };
    let t = format!("{}{}{}{k}", if ctrl { "Ctrl+" } else { "" }, if alt { "Alt+" } else { "" }, if shift { "Shift+" } else { "" });
    (!matches!(t.as_str(), "Alt+F4" | "Ctrl+V")).then_some(t)
}
fn field_key(vk: VIRTUAL_KEY) -> bool { matches!(vk, VK_BACK | VK_DELETE | VK_LEFT | VK_RIGHT | VK_HOME | VK_END) }
/// The top of a row of the settings, with the headings above it.
pub const TABS: [&str; 6] = ["Look", "Reading", "Marks", "Memory", "Help", "About"];
/// A line of the settings: a choice by its place in `ROWS`, a colour or a new one, something to do, a text, or the keys of a command.
pub enum What { Choice(usize), Pen(Option<u8>), Do(String, String, Vec<(&'static str, Act)>), Say(String), Key(String, String) }
pub struct Line { pub head: &'static str, pub what: What, pub h: f32 }
impl Line { pub fn tall(&self) -> f32 { self.h + if self.head.is_empty() { 0.0 } else { 40.0 } } }

/// The pages of a selection. One that ends before the first letter of a page does not reach it.
fn pages_of(a: (u32, usize), b: (u32, usize)) -> (u32, u32) { (a.0, if b.1 == 0 && b.0 > a.0 { b.0 - 1 } else { b.0 }) }
/// A quotation with its source, in the marks of its own language. A footnote has its own line.
fn quoted(t: &str, cite: &str, note: bool) -> String {
    let t = t.replace('\n', " ");
    let (a, b) = match text::language(&t) { "fr" => ("«\u{a0}", "\u{a0}»"), "ar" => ("«", "»"), _ => ("“", "”") };
    format!("{a}{}{b}{}{cite}", t.trim(), if note { "\n" } else { " " })
}
fn markdown(t: &[(&str, String)]) -> String { t.iter().map(|(k, s)| match *k { "h1" => format!("# {s}\n\n"), "h2" => format!("## {s}\n\n"), "quote" => format!("> {s}\n\n"), _ => format!("{s}\n\n") }).collect() }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_quotation_speaks_its_language() {
        assert_eq!(quoted("the price of gas\nis high", "(A, 2020)", false), "“the price of gas is high” (A, 2020)");
        assert_eq!(quoted("le prix de la mer et des ports", "A, 3.", true), "«\u{a0}le prix de la mer et des ports\u{a0}»\nA, 3.");
        assert!(quoted("هذا كتاب جيد", "(ع)", false).starts_with("«هذا"));
        assert_eq!([pages_of((3, 9), (3, 20)), pages_of((3, 9), (4, 0)), pages_of((3, 9), (5, 1))], [(3, 3), (3, 3), (3, 5)]);
    }
    #[test]
    fn every_command_is_listed_once() {
        for (i, c) in CMDS.iter().enumerate() { assert!(CMDS[..i].iter().all(|d| d.0 != c.0 && d.2 != c.2), "{}", c.2); }
        for (i, c) in CMDS.iter().enumerate() { assert!(c.3.is_empty() || CMDS[..i].iter().all(|d| d.3 != c.3), "{} twice", c.3); }
        assert_eq!((combo(VK_J, true, true, false).as_deref(), combo(VK_J, false, false, false), combo(VK_F9, false, false, false).as_deref(), combo(VK_F4, false, false, true)), (Some("Ctrl+Shift+J"), None, Some("F9"), None));
        assert_eq!([0, 1, 5, 20, 99].map(|d| day_name(100, 100 - d)), ["Today", "Yesterday", "The last days", "This month", "Earlier"]);
    }
}
impl App {
    /// Minimised: gives back the memory of the pages.
    pub fn sleep(&mut self, on: bool) {
        if on == self.hidden { return; }
        self.hidden = on;
        if on { self.cache.trim(); self.gfx.release(); }
        self.watch();
    }
    /// The middle button closes a tab.
    pub fn middle(&mut self, x: f32, y: f32) { if self.pop.is_none() && let Some(Act::Tab(id) | Act::CloseTab(id)) = self.hit(x, y) { self.close(id, false); } }
    /// Windows is closing: marks and places are kept.
    pub fn autosave_books(&mut self) { if self.set.get(O::AutoSave) != 2 { self.autosave(); } self.save_places(); self.save(); }
}
