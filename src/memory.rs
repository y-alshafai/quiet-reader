//! What the reader knows about documents, kept apart from the documents. One readable file for each, in a folder that the user chooses.
//! A document is known again by its bytes, by the bytes of its earlier versions, or by its words.
use crate::cite::Work;
use crate::doc::{near, write_safely, Note};
use crate::theme::Settings;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

type Res<T> = Result<T, String>;
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Place { pub page: u32, pub y: f32, pub zoom: f32, pub fit: u8, pub cols: u8, pub rot: u8, pub rtl: bool, pub pages: u32 }
/// A bookmark. `pages` places it again in a book with other letters.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Bm { pub page: u32, pub pages: u32, pub name: String }

/// Everything about one document. `ids` are the fingerprints of all its versions, `words` the one of its text.
/// `loose` holds marks whose words were not found in the document as it is now.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Rec { pub title: String, pub author: String, pub file: String, pub pages: u32, pub flows: bool, pub first: u64, pub last: u64, pub place: Option<Place>, pub marks: Vec<Bm>, pub work: Option<Work>, pub notes: Vec<Note>, pub loose: Vec<Note>, pub ids: Vec<String>, pub words: String }
impl Rec {
    /// Names and dates alone are not worth a file.
    fn empty(&self) -> bool { self.place.is_none() && self.marks.is_empty() && self.work.is_none() && self.notes.is_empty() && self.loose.is_empty() }
    pub fn id(&self) -> &str { self.ids.first().map_or("", String::as_str) }
    pub fn name(&self) -> String {
        if !self.title.is_empty() { return self.title.clone(); }
        Path::new(&self.file).file_name().map_or_else(|| format!("A document of {} pages", self.pages), |n| n.to_string_lossy().into_owned())
    }
    /// Takes in what another record of the same document knows. Nothing is dropped.
    pub fn join(&mut self, o: Rec) {
        let newer = o.last > self.last;
        for i in o.ids { if !self.ids.contains(&i) { self.ids.push(i); } }
        for b in o.marks { if !self.marks.iter().any(|x| x.page as u64 * b.pages as u64 == b.page as u64 * x.pages as u64 && x.name == b.name) { self.marks.push(b); } }
        self.marks.sort_by(|a, b| (a.page as u64 * b.pages as u64).cmp(&(b.page as u64 * a.pages as u64)));
        let mut next = self.notes.iter().chain(&self.loose).map(|n| n.id).max().unwrap_or(0);
        for n in o.notes.into_iter().chain(o.loose) { if !self.notes.iter().chain(&self.loose).any(|x| same(x, &n) && x.text == n.text) { next += 1; self.notes.push(Note { id: next, ..n }); } }
        if newer || self.place.is_none() { self.place = o.place.or(self.place.take()); }
        if newer || self.work.is_none() { self.work = o.work.or(self.work.take()); }
        if newer || self.pages == 0 { (self.pages, self.flows) = (o.pages, o.flows); }
        if self.title.is_empty() { (self.title, self.author) = (o.title, o.author); }
        if self.file.is_empty() || newer && !o.file.is_empty() { self.file = o.file; }
        if self.words.is_empty() { self.words = o.words; }
        self.first = if self.first == 0 || o.first == 0 { self.first.max(o.first) } else { self.first.min(o.first) };
        self.last = self.last.max(o.last);
    }
}
/// The same mark: on the same place, or in a book on the same words after the same words. A copied mark has no place yet.
pub fn same(a: &Note, b: &Note) -> bool { a.style == b.style && (a.page == b.page && !a.boxes.is_empty() && near(&a.boxes, &b.boxes) || !a.quote.is_empty() && (!a.before.is_empty() || a.boxes.is_empty() || b.boxes.is_empty()) && a.quote == b.quote && a.before == b.before) }

/// `seen` is the index: the date, the fingerprints and the words of each file, by its name.
struct Store { dir: PathBuf, seen: Option<HashMap<String, (SystemTime, Vec<String>, String)>> }
/// Shared by the window and the threads of the documents. One of them at a time reads, changes and writes.
#[derive(Clone)]
pub struct Memory(Arc<Mutex<Store>>);

const FOLDER: &str = "documents";
/// Saves reading every file for a new document. It is made again when it is missing or old.
const INDEX: &str = "documents-index.json";
/// In the usual folder of the program: the path of the folder that the user chose.
const SIGNPOST: &str = "memory-folder.txt";
pub const OWN: &str = "Quiet Reader Memory";

fn is_ours(p: &Path) -> bool { p.extension().is_some_and(|x| x == "json" || x == "damaged") }
fn read(p: &Path) -> Res<Option<Rec>> {
    match std::fs::read(p) {
        Ok(b) => Ok(serde_json::from_slice(&b).ok()),
        Err(x) if x.kind() == ErrorKind::NotFound => Ok(None),
        // A file that is locked or not downloaded yet must not be taken for an empty one.
        Err(x) => Err(x.to_string()),
    }
}
impl Store {
    fn new(dir: PathBuf) -> Store { Store { dir, seen: None } }
    fn docs(&self) -> PathBuf { self.dir.join(FOLDER) }
    fn files(&self) -> Vec<(PathBuf, SystemTime)> { std::fs::read_dir(self.docs()).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "json")).filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?))).collect() }
    fn find(&mut self, id: &str, words: &str) -> Option<PathBuf> {
        let p = self.docs().join(format!("{id}.json"));
        if !id.is_empty() && p.exists() { return Some(p); }
        let now = self.files();
        let index = self.dir.join(INDEX);
        let mut seen = self.seen.take().or_else(|| serde_json::from_slice(&std::fs::read(&index).ok()?).ok()).unwrap_or_default();
        let (mut new, mut fresh) = (HashMap::with_capacity(now.len()), false);
        for (p, t) in &now {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let e = match seen.remove(&name) { Some(e) if e.0 == *t => e, _ => { fresh = true; let Ok(Some(r)) = read(p) else { continue }; (*t, r.ids, r.words) } };
            new.insert(name, e);
        }
        if fresh || !seen.is_empty() { let _ = serde_json::to_vec(&new).map(|b| write_safely(&index, &b)); }
        let docs = self.docs();
        let new = &*self.seen.insert(new);
        let by = |f: &dyn Fn(&(SystemTime, Vec<String>, String)) -> bool| new.iter().filter(|s| f(s.1)).max_by_key(|s| s.1.0).map(|s| docs.join(s.0));
        by(&|s| !id.is_empty() && s.1.iter().any(|i| i == id)).or_else(|| by(&|s| !words.is_empty() && s.2 == words))
    }
    fn edit(&mut self, id: &str, words: &str, f: impl FnOnce(&mut Rec)) -> Res<Rec> {
        if id.is_empty() { return Err("this file cannot be read again".into()); }
        let p = self.find(id, words).unwrap_or_else(|| self.docs().join(format!("{id}.json")));
        let old = read(&p)?;
        // A file that makes no sense is put aside, never written over.
        if old.is_none() && p.exists() { std::fs::rename(&p, p.with_extension(format!("{}.damaged", crate::sys::now()))).map_err(|x| x.to_string())?; }
        let mut r = old.clone().unwrap_or_default();
        if !r.ids.iter().any(|i| i == id) { r.ids.push(id.into()); }
        // Every save makes a new version. The first ones and the latest are enough.
        if r.ids.len() > 60 { r.ids.drain(20..r.ids.len() - 40); }
        if r.words.is_empty() { r.words = words.into(); }
        f(&mut r);
        if r.empty() { if old.is_some() { std::fs::remove_file(&p).map_err(|x| x.to_string())?; } } else if old.as_ref() != Some(&r) { write_safely(&p, &serde_json::to_vec_pretty(&r).map_err(|x| x.to_string())?)?; }
        Ok(r)
    }
    fn all(&self) -> Vec<Rec> { self.files().iter().filter_map(|f| read(&f.0).ok().flatten()).collect() }
    /// Deletes only what this program wrote.
    fn clear(&self) -> Res<()> {
        for f in std::fs::read_dir(self.docs()).into_iter().flatten().flatten().filter(|f| is_ours(&f.path())) { std::fs::remove_file(f.path()).map_err(|x| x.to_string())?; }
        let _ = std::fs::remove_file(self.dir.join(INDEX));
        let _ = std::fs::remove_dir(self.docs());
        Ok(())
    }
}
impl Memory {
    pub fn new(dir: PathBuf) -> Memory { Memory(Arc::new(Mutex::new(Store::new(dir)))) }
    fn on<T>(&self, f: impl FnOnce(&mut Store) -> T) -> T { f(&mut self.0.lock().unwrap_or_else(|x| x.into_inner())) }
    pub fn load(&self, id: &str, words: &str) -> Option<Rec> { self.on(|s| s.find(id, words).and_then(|p| read(&p).ok().flatten())) }
    pub fn edit(&self, id: &str, words: &str, f: impl FnOnce(&mut Rec)) -> Res<Rec> { self.on(|s| s.edit(id, words, f)) }
    /// The latest read first.
    pub fn all(&self) -> Vec<Rec> { let mut v = self.on(|s| s.all()); v.sort_by_key(|r| std::cmp::Reverse(r.last)); v }
    pub fn clear(&self) -> Res<()> { self.on(|s| s.clear()) }
    pub fn remove(&self, id: &str) -> Res<()> { self.on(|s| s.find(id, "").map_or(Ok(()), |p| std::fs::remove_file(p).map_err(|x| x.to_string()))) }
    pub fn no_places(&self) -> Res<()> { self.on(|s| { for r in s.all() { s.edit(r.id(), "", |r| r.place = None)?; } Ok(()) }) }
    /// Copies what is known about one document to another one, such as a new edition. The marks look for their words there.
    pub fn copy(&self, from: &str, id: &str, words: &str) -> Res<()> {
        self.on(|s| {
            let mut o = s.find(from, "").map(|p| read(&p)).transpose()?.flatten().ok_or("it is no longer in the memory")?;
            for n in o.notes.iter_mut().chain(&mut o.loose).filter(|n| !n.quote.is_empty()) { n.boxes.clear(); }
            s.edit(id, words, |r| r.join(Rec { place: o.place, marks: o.marks, work: o.work, notes: o.notes, loose: o.loose, ..Rec::default() })).map(|_| ())
        })
    }
    /// Brings everything to another folder. What is there already stays and is joined. The old files go only when the new ones can be read.
    pub fn move_to(&self, to: &Path, base: &Path) -> Res<usize> {
        self.on(|s| {
            if s.dir == to { return Ok(0); }
            let mut new = Store::new(to.into());
            let set = |d: &Path| match std::fs::read(d.join("settings.json")) { Ok(b) => Ok(Some(b)), Err(x) if x.kind() == ErrorKind::NotFound => Ok(None), Err(x) => Err(x.to_string()) };
            // Before anything is copied: a folder that cannot be written to is refused here.
            if let Some(mine) = set(&s.dir)? {
                let b = match set(to)? { Some(theirs) => { let mut t = Settings::read(&theirs); t.join(Settings::read(&mine)); serde_json::to_vec_pretty(&t).map_err(|x| x.to_string())? } None => mine };
                write_safely(&to.join("settings.json"), &b)?;
            }
            let files = s.files();
            let mut done = vec![];
            for (p, _) in &files {
                // A damaged file stays where it is.
                let Some(r) = read(p)? else { continue };
                done.push(p);
                let (id, words) = (r.id().to_string(), r.words.clone());
                new.edit(&id, &words, |x| x.join(r.clone()))?;
                let back = new.find(&id, &words).and_then(|p| read(&p).ok().flatten()).ok_or("a copy could not be read again")?;
                if back.notes.len() + back.loose.len() < r.notes.len().max(r.loose.len()) || back.marks.len() < r.marks.len() { return Err("a copy is not complete".into()); }
            }
            let sign = base.join(SIGNPOST);
            if to == base { let _ = std::fs::remove_file(&sign); } else { write_safely(&sign, to.to_string_lossy().as_bytes())?; }
            for p in &done { let _ = std::fs::remove_file(p); }
            let _ = std::fs::remove_file(s.dir.join("settings.json"));
            let _ = std::fs::remove_file(s.dir.join(INDEX));
            let _ = std::fs::remove_dir(s.docs());
            *s = new;
            Ok(done.len())
        })
    }
}
/// The folder of the memory, and the chosen one when it cannot be reached now.
pub fn whereabouts(base: &Path) -> (PathBuf, Option<PathBuf>) {
    let chosen = std::fs::read_to_string(base.join(SIGNPOST)).ok().map(|t| PathBuf::from(t.trim())).filter(|p| p.is_absolute());
    match chosen { Some(p) if p.is_dir() => (p, None), Some(p) => (base.into(), Some(p)), None => (base.into(), None) }
}
/// A chosen folder that holds a memory is used as it is. In any other one the memory gets a folder of its own.
pub fn home_in(p: &Path) -> PathBuf { if p.join(FOLDER).is_dir() && p.join("settings.json").is_file() || p.file_name().is_some_and(|n| n == OWN) { p.into() } else { p.join(OWN) } }

/// Version 0.4 kept places in one file and the notes of books in another folder.
pub fn upgrade(m: &Memory, dir: &Path) -> Res<()> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Old { list: Vec<(String, Place)>, marks: Vec<(String, Vec<Bm>)>, works: Vec<(String, Work)> }
    let places = dir.join("places.json");
    if let Some(o) = std::fs::read(&places).ok().and_then(|b| serde_json::from_slice::<Old>(&b).ok()) {
        for (id, p) in o.list { m.edit(&id, "", |r| { r.pages = p.pages; r.place = Some(p); })?; }
        for (id, b) in o.marks { m.edit(&id, "", |r| r.marks = b)?; }
        for (id, w) in o.works { m.edit(&id, "", |r| r.work = Some(w))?; }
        std::fs::remove_file(places).map_err(|x| x.to_string())?;
    }
    let notes = dir.join("notes");
    for f in std::fs::read_dir(&notes).into_iter().flatten().flatten().map(|f| f.path()) {
        let (Some(id), Some(n)) = (f.file_stem().map(|s| s.to_string_lossy().into_owned()), std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<Vec<Note>>(&b).ok())) else { continue };
        m.edit(&id, "", |r| r.notes = n)?;
        std::fs::remove_file(f).map_err(|x| x.to_string())?;
    }
    let _ = std::fs::remove_dir(notes);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn temp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("quiet-reader-memory-{}-{n}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
    fn note(id: i64, q: &str) -> Note { Note { id, quote: q.into(), before: "before".into(), boxes: vec![(id as f32 * 50.0, 0.0, 9.0, 9.0)], ..Note::default() } }
    fn bm(page: u32) -> Bm { Bm { page, pages: 10, name: format!("p{page}") } }

    #[test]
    fn a_document_is_known_by_its_versions_and_its_words() {
        let d = temp("known");
        let m = Memory::new(d.clone());
        m.edit("one", "text", |r| r.marks = vec![bm(3)]).unwrap();
        m.edit("two", "text", |_| {}).unwrap(); // saved with a mark: other bytes, the same words
        assert_eq!(m.all().len(), 1);
        assert_eq!(m.load("two", "").unwrap().marks, vec![bm(3)]);
        assert_eq!(Memory::new(d.clone()).load("three", "text").unwrap().ids, ["one", "two"]);
        // An index that is wrong or old does no harm.
        std::fs::write(d.join(INDEX), b"{ half").unwrap();
        assert!(Memory::new(d.clone()).load("two", "").is_some() && Memory::new(d.clone()).load("three", "text").is_some());
        assert!(m.load("three", "").is_none() && m.load("", "").is_none() && m.load("three", "other").is_none());
        m.edit("one", "", |r| r.marks.clear()).unwrap();
        assert!(m.all().is_empty(), "nothing to remember leaves no file");
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn a_damaged_file_is_put_aside() {
        let d = temp("damaged");
        let m = Memory::new(d.clone());
        m.edit("one", "", |r| r.marks = vec![bm(1)]).unwrap();
        std::fs::write(d.join("documents/one.json"), b"{ half").unwrap();
        m.edit("one", "", |r| r.marks = vec![bm(2)]).unwrap();
        let mut all: Vec<_> = std::fs::read_dir(d.join("documents")).unwrap().flatten().map(|f| std::fs::read(f.path()).unwrap()).collect();
        all.sort_by_key(Vec::len);
        assert_eq!((all.len(), all[0].as_slice()), (2, &b"{ half"[..]));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn moving_joins_and_loses_nothing() {
        let d = temp("move");
        let (base, to) = (d.join("base"), d.join("stick"));
        let there = Memory::new(to.clone());
        there.edit("b", "same", |r| { r.notes = vec![note(1, "x")]; r.marks = vec![bm(5)]; r.last = 1; }).unwrap();
        std::fs::write(to.join("photo.txt"), b"mine").unwrap();
        let m = Memory::new(base.clone());
        m.edit("a", "same", |r| { r.notes = vec![note(1, "x"), note(2, "y")]; r.marks = vec![bm(2)]; r.last = 9; r.place = Some(Place { page: 7, ..Place::default() }); }).unwrap();
        m.edit("c", "", |r| r.marks = vec![bm(1)]).unwrap();
        write_safely(&base.join("settings.json"), &serde_json::to_vec(&Settings::default()).unwrap()).unwrap();
        assert_eq!(m.move_to(&to, &base).unwrap(), 2);
        let r = m.load("b", "").unwrap();
        assert_eq!((r.notes.len(), r.marks.iter().map(|b| b.page).collect::<Vec<_>>(), r.place.clone().unwrap().page), (2, vec![2, 5], 7));
        assert!(r.notes[0].id != r.notes[1].id && m.all().len() == 2);
        assert_eq!(whereabouts(&base), (to.clone(), None));
        assert!(!base.join("documents").exists() && !base.join("settings.json").exists() && to.join("settings.json").exists());
        // The stick is taken out, and the reader works on in the usual folder.
        std::fs::rename(&to, d.join("away")).unwrap();
        assert_eq!(whereabouts(&base), (base.clone(), Some(to.clone())));
        let t = Memory::new(base.clone());
        t.edit("a", "same", |r| r.marks = vec![bm(8)]).unwrap();
        std::fs::rename(d.join("away"), &to).unwrap();
        t.move_to(&to, &base).unwrap();
        assert_eq!(t.load("a", "").unwrap().marks.len(), 3);
        t.clear().unwrap();
        assert!(to.join("photo.txt").exists() && t.all().is_empty());
        // A place that cannot be written to changes nothing.
        t.edit("z", "", |r| r.marks = vec![bm(8)]).unwrap();
        write_safely(&to.join("settings.json"), b"{}").unwrap();
        assert!(t.move_to(&to.join("photo.txt"), &base).is_err() && t.load("z", "").is_some());
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn the_memory_of_version_4_is_taken_over() {
        let d = temp("old");
        std::fs::create_dir_all(d.join("notes")).unwrap();
        std::fs::write(d.join("places.json"), br#"{"list":[["h",{"page":4,"y":0.5,"zoom":1.0,"fit":0,"cols":1,"rot":0,"rtl":false,"pages":9}]],"marks":[["h",[{"page":2,"pages":9,"name":"Two"}]]],"works":[]}"#).unwrap();
        std::fs::write(d.join("notes/h.json"), serde_json::to_vec(&[note(1, "x")]).unwrap()).unwrap();
        let m = Memory::new(d.clone());
        upgrade(&m, &d).unwrap();
        let r = m.load("h", "").unwrap();
        assert_eq!((r.place.unwrap().page, r.marks[0].name.as_str(), r.notes.len()), (4, "Two", 1));
        assert!(!d.join("places.json").exists() && !d.join("notes").exists());
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn a_folder_of_the_user_is_not_filled() {
        let d = temp("home");
        assert_eq!(home_in(&d), d.join(OWN));
        assert_eq!(home_in(&d.join(OWN)), d.join(OWN));
        let _ = std::fs::remove_dir_all(d);
    }
}
