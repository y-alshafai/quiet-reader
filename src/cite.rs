//! References: what a document is, and how each style writes it. Words between `I` and `J` are in italics.
use crate::text::{is_rtl_char, language};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const I: char = '\u{1}';
const J: char = '\u{2}';
pub const KINDS: [&str; 5] = ["Article", "Book", "Chapter", "Thesis", "Other"];
const ARTICLE: u8 = 0;
const CHAPTER: u8 = 2;
const THESIS: u8 = 3;
const APA: u8 = 0;
const MLA: u8 = 1;
const NOTES: u8 = 2;
const DATE: u8 = 3;

/// The parts of a reference, in the order of the dialog.
#[derive(Clone, Copy)]
pub enum P { Authors, Title, Within, Editors, Year, Volume, Issue, Pages, Publisher, Place, Link }
/// The names of the parts in the dialog
pub const NAMES: [&str; PARTS] = ["Authors", "Title", "Within", "Editors", "Year", "Volume", "Issue", "Pages", "Publisher", "Place", "DOI or ISBN"];
pub const PARTS: usize = 11;
/// Names are written "Family, Given; Family, Given". A name without a comma stays as it is.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Work { pub kind: u8, pub part: [String; PARTS] }
impl Work {
    pub fn get(&self, p: P) -> &str { self.part[p as usize].trim() }
    pub fn set(&mut self, p: P, s: impl Into<String>) { self.part[p as usize] = s.into(); }
}
/// Where the quoted words stand.
pub enum At { Nowhere, Page(String, bool), Part(String) }

type Name = (String, String);
fn names(s: &str) -> Vec<Name> { s.split(';').map(str::trim).filter(|s| !s.is_empty()).map(|s| s.split_once(',').map_or((s.into(), String::new()), |(a, b)| (a.trim().into(), b.trim().into()))).collect() }
/// "Jean-Paul Marie" becomes "J.-P. M.". Arabic and other scripts keep the whole name.
fn initials(g: &str) -> String {
    if !g.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase() || c.is_lowercase()) { return g.into(); }
    g.split_whitespace().map(|w| w.split('-').filter_map(|p| p.chars().next()).map(|c| format!("{c}.")).collect::<Vec<_>>().join("-")).collect::<Vec<_>>().join(" ")
}
fn turned(n: &Name) -> String { if n.1.is_empty() { n.0.clone() } else { format!("{}, {}", n.0, n.1) } }
fn straight(n: &Name) -> String { if n.1.is_empty() { n.0.clone() } else { format!("{} {}", n.1, n.0) } }
fn and(l: &str) -> &'static str { match l { "fr" => " et ", "ar" => " و", _ => " and " } }
/// "A, B, and C"
fn list(v: &[String], last: &str, serial: bool) -> String { match v { [] => String::new(), [a] => a.clone(), [a, b] => format!("{a}{last}{b}"), [all @ .., z] => format!("{}{}{last}{z}", all.join(", "), if serial { "," } else { "" }) } }
fn stop(s: &str) -> String { if s.is_empty() { return String::new(); } let t = s.trim_end_matches(J); if t.ends_with(['.', '?', '!', '؟', '…']) { s.into() } else { format!("{s}.") } }
fn it(s: &str) -> String { format!("{I}{s}{J}") }
/// A title in quotation marks, with the full stop inside them as American styles want it.
fn quoted(s: &str, end: &str) -> String { if s.ends_with(['?', '!', '؟']) { format!("“{s}”") } else { format!("“{s}{end}”") } }
fn link(s: &str) -> String { if s.starts_with("10.") { format!("https://doi.org/{s}") } else if s.contains("://") { s.into() } else { String::new() } }
fn range(s: &str) -> String { s.replace("--", "–").replace('-', "–") }
fn lang(w: &Work) -> &'static str { language(w.get(P::Title)) }
/// Joins the parts that exist.
fn join(v: &[String], by: &str) -> String { v.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(by) }
fn some(pre: &str, s: &str, post: &str) -> String { if s.is_empty() { String::new() } else { format!("{pre}{s}{post}") } }

/// The names as they stand in the text: "Glass & Levchak", "Vaswani et al.". Without a name, the title.
fn short(w: &Work, style: u8, l: &str) -> String {
    let n = names(w.get(P::Authors));
    match &n[..] {
        [] => {
            let t = w.get(P::Title);
            let ws: Vec<&str> = t.split_whitespace().collect();
            let t = if ws.len() > 6 { ws[..4].join(" ") } else { t.into() };
            if matches!(w.kind, ARTICLE | CHAPTER) { format!("“{t}”") } else { it(&t) }
        }
        [a] => a.0.clone(),
        [a, b] => format!("{}{}{}", a.0, if style == APA && l == "en" { " & " } else { and(l) }, b.0),
        [a, ..] => format!("{} {}", a.0, if l == "ar" { "وآخرون" } else { "et al." }),
    }
}
/// The citation for the text, or the whole footnote in the notes style. `l` is the language of the quotation.
pub fn cite(w: &Work, style: u8, at: &At, l: &str) -> String {
    let place = |short: bool| match at {
        At::Nowhere => String::new(),
        At::Page(p, _) if short => p.clone(),
        At::Page(p, many) => match (l, many) { ("ar", _) => format!("ص\u{a0}{p}"), ("en", true) => format!("pp.\u{a0}{p}"), _ => format!("p.\u{a0}{p}") },
        At::Part(t) => match l { "ar" => format!("قسم «{t}»"), "fr" => format!("section «\u{a0}{t}\u{a0}»"), _ => format!("“{t}” section") },
    };
    if style == NOTES { return footnote(w, &place(true)); }
    let comma = if l == "ar" { "، " } else { ", " };
    // The list of ISO 690 is in French here, so its citations are too.
    let l = if style == 4 && l == "en" { "fr" } else { l };
    let who = short(w, style, l);
    let year = if w.get(P::Year).is_empty() { match l { "ar" => "د.ت.", "fr" => "s.\u{a0}d.", _ => "n.d." } } else { w.get(P::Year) };
    let t = match style {
        MLA => join(&[who, place(true)], if matches!(at, At::Part(_)) { comma } else { " " }),
        APA => join(&[who, year.into(), place(false)], comma),
        // Chicago writes the bare page number, ISO 690 "p. 12". Neither has a comma before the year.
        _ => join(&[format!("{who} {year}"), place(style == DATE)], comma),
    };
    format!("({t})")
}
/// Chicago, notes and bibliography: the note under the page.
fn footnote(w: &Work, page: &str) -> String {
    let l = lang(w);
    let n = names(w.get(P::Authors));
    let who = if n.len() > 2 { format!("{} et al.", straight(&n[0])) } else { list(&n.iter().map(straight).collect::<Vec<_>>(), and(l), true) };
    let g = |p| w.get(p);
    let year = if g(P::Year).is_empty() { "n.d." } else { g(P::Year) };
    let house = format!("({})", join(&[g(P::Publisher).into(), year.into()], ", "));
    let t = match w.kind {
        ARTICLE => { let s = format!("{} ({year})", join(&[it(g(P::Within)), g(P::Volume).into()], " ") + &some(", no. ", g(P::Issue), "")); format!("{} {s}{}", quoted(g(P::Title), ","), some(": ", page, "")) }
        CHAPTER => format!("{} in {}{} {house}{}", quoted(g(P::Title), ","), it(g(P::Within)), editors(w, ", ed. "), some(", ", page, "")),
        THESIS => format!("{} (thesis, {}{}", quoted(g(P::Title), ""), house.trim_start_matches('('), some(", ", page, "")),
        _ => format!("{} {house}{}", it(g(P::Title)), some(", ", page, "")),
    };
    stop(&join(&[who, t, link(g(P::Link))], ", "))
}
fn editors(w: &Work, before: &str) -> String { some(before, &list(&names(w.get(P::Editors)).iter().map(straight).collect::<Vec<_>>(), and(lang(w)), true), "") }

/// The entry for the list of references.
pub fn entry(w: &Work, style: u8) -> String {
    let g = |p| w.get(p);
    let l = lang(w);
    let n = names(g(P::Authors));
    let (title, within, year, link) = (g(P::Title), g(P::Within), g(P::Year), link(g(P::Link)));
    let pages = range(g(P::Pages));
    let none = |s: &'static str| if year.is_empty() { s } else { year };
    // The first name is turned for the alphabet, the others are not.
    let mixed = |most: usize, keep: usize| {
        let mut v: Vec<String> = n.iter().enumerate().map(|(i, x)| if i == 0 { turned(x) } else { straight(x) }).collect();
        if v.len() > most { v.truncate(keep); format!("{}, et al.", v.join(", ")) } else if let [a, b] = &v[..] { format!("{a},{}{b}", and(l)) } else { list(&v, and(l), true) }
    };
    let v: Vec<String> = match style {
        APA => {
            let mut v: Vec<String> = n.iter().map(|x| turned(&(x.0.clone(), initials(&x.1)))).collect();
            let amp = if l == "en" { " & " } else { and(l) };
            let who = if v.len() > 20 { let z = v.pop().unwrap(); v.truncate(19); format!("{}, … {z}", v.join(", ")) } else if let [a, b] = &v[..] { format!("{a}{}{amp}{b}", if l == "en" { "," } else { "" }) } else { list(&v, amp, l == "en") };
            let year = format!("({}).", none(if l == "fr" { "s.\u{a0}d." } else { "n.d." }));
            let name = match w.kind { ARTICLE | CHAPTER => stop(title), THESIS => format!("{} [{}].", it(title), join(&[if l == "fr" { "Thèse" } else { "Thesis" }.into(), g(P::Publisher).into()], ", ")), _ => stop(&it(title)) };
            let rest = match w.kind {
                ARTICLE => some("", &join(&[it(within), it(g(P::Volume)) + &some("(", g(P::Issue), ")"), pages].map(|s| if s == it("") { String::new() } else { s.replace(&it(""), "") }), ", "), "."),
                CHAPTER => { let e = names(g(P::Editors)); let e = list(&e.iter().map(|x| straight(&(x.0.clone(), initials(&x.1)))).collect::<Vec<_>>(), amp, l == "en") + if e.is_empty() { "" } else if l == "fr" { " (dir.), " } else if e.len() > 1 { " (Eds.), " } else { " (Ed.), " }; format!("{} {e}{}{}. {}", if l == "fr" { "Dans" } else { "In" }, it(within), some(if l == "fr" { " (p.\u{a0}" } else { " (pp.\u{a0}" }, &pages, ")"), some("", g(P::Publisher), ".")) }
                THESIS => String::new(),
                _ => some("", g(P::Publisher), "."),
            };
            if who.is_empty() { vec![name, year, rest, link] } else { vec![stop(&who), year, name, rest, link] }
        }
        MLA => {
            let who = some("", &mixed(2, 1), "");
            let end = |v: &[String]| stop(&join(v, ", "));
            let body = match w.kind {
                ARTICLE => format!("{} {}", quoted(title, "."), end(&[it(within), some("vol.\u{a0}", g(P::Volume), ""), some("no.\u{a0}", g(P::Issue), ""), year.into(), some("pp.\u{a0}", &pages, ""), link])),
                CHAPTER => format!("{} {}", quoted(title, "."), end(&[it(within), editors(w, "edited by "), g(P::Publisher).into(), year.into(), some("pp.\u{a0}", &pages, ""), link])),
                THESIS => format!("{} {}", stop(&it(title)), join(&[some("", year, "."), some("", g(P::Publisher), if link.is_empty() { ", thesis." } else { ", thesis," }), some("", &link, ".")], " ")),
                _ => format!("{} {}", stop(&it(title)), end(&[g(P::Publisher).into(), year.into(), link])),
            };
            vec![some("", &who, "").pipe_stop(), body.replace(&format!("{I}{J}"), "")]
        }
        NOTES | DATE => {
            let who = mixed(6, 3).pipe_stop();
            let (note, y) = (style == NOTES, none("n.d."));
            let house = if note { join(&[g(P::Publisher).into(), y.into()], ", ") } else { g(P::Publisher).into() };
            let head = if note { String::new() } else { stop(y) };
            let body = match w.kind {
                ARTICLE if note => format!("{} {}{} ({y}){}.", quoted(title, "."), join(&[it(within), g(P::Volume).into()], " "), some(", no. ", g(P::Issue), ""), some(": ", &pages, "")),
                ARTICLE => format!("{} {}{}{}.", quoted(title, "."), join(&[it(within), g(P::Volume).into()], " "), some(" (", g(P::Issue), ")"), some(": ", &pages, "")),
                CHAPTER => format!("{} In {}{}. {}", quoted(title, "."), it(within), editors(w, ", edited by "), stop(&house)),
                THESIS => format!("{} {}", quoted(title, "."), stop(&join(&["Thesis".into(), house], ", "))),
                _ => format!("{} {}", stop(&it(title)), stop(&house)),
            };
            vec![who, head, body, some("", &link, ".")]
        }
        _ => {
            // ISO 690 as French university libraries write it.
            let mut v: Vec<String> = n.iter().map(|x| turned(&(x.0.to_uppercase(), x.1.clone()))).collect();
            let more = v.len() > 3;
            v.truncate(3);
            let who = if more { format!("{} et al.", v.join(", ")) } else { list(&v, " et ", false) };
            let head = join(&[who, none("[s.\u{a0}d.]").into()], ", ") + ".";
            let id = g(P::Link);
            let id = if id.starts_with("10.") { format!("DOI\u{a0}{id}.") } else if !link.is_empty() { format!("Disponible à l’adresse\u{a0}: {link}") } else { some("ISBN\u{a0}", id, ".") };
            let house = some("", &join(&[g(P::Place).into(), g(P::Publisher).into()], "\u{a0}: "), ".");
            let part = |v: &[String]| some("", &join(v, ", "), ".");
            match w.kind {
                ARTICLE => vec![head, stop(title), some("", within, "").map_it(), part(&[some("Vol.\u{a0}", g(P::Volume), ""), some("n°\u{a0}", g(P::Issue), ""), some("p.\u{a0}", &pages, "")]), id],
                CHAPTER => { let e = names(g(P::Editors)).iter().map(|x| turned(&(x.0.to_uppercase(), x.1.clone()))).collect::<Vec<_>>(); vec![head, stop(title), format!("In\u{a0}: {}{}.", some("", &list(&e, " et ", false), " (dir.), "), it(within)), house, some("p.\u{a0}", &pages, "."), id] }
                THESIS => vec![head, stop(&it(title)), stop(&join(&["Thèse".into(), g(P::Publisher).into()], ". ")), id],
                _ => vec![head, stop(&it(title)), house, id],
            }
        }
    };
    join(&v.iter().map(|s| s.trim().to_string()).collect::<Vec<_>>(), " ")
}
trait Ends { fn pipe_stop(self) -> String; fn map_it(self) -> String; }
impl Ends for String {
    fn pipe_stop(self) -> String { if self.is_empty() { self } else { stop(&self) } }
    fn map_it(self) -> String { if self.is_empty() { self } else { stop(&it(&self)) } }
}

pub fn plain(s: &str) -> String { s.replace([I, J], "") }
pub fn html(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace(I, "<i>").replace(J, "</i>").split('\n').map(|p| if p.is_empty() { String::new() } else { format!("<p{}>{p}</p>", if crate::text::is_rtl(p) { " dir=\"rtl\"" } else { "" }) }).collect() }

pub fn bibtex(w: &Work) -> String {
    let n = names(w.get(P::Authors));
    let key: String = n.first().map_or(w.get(P::Title), |n| &n.0).chars().filter(|c| c.is_ascii_alphanumeric()).take(20).collect::<String>().to_lowercase() + w.get(P::Year);
    let house = if w.kind == THESIS { "school" } else { "publisher" };
    let id = w.get(P::Link);
    let with = |p: P| names(w.get(p)).iter().map(|n| if n.1.is_empty() { format!("{{{}}}", n.0) } else { turned(n) }).collect::<Vec<_>>().join(" and ");
    let f = [("author", with(P::Authors)), ("title", some("{", w.get(P::Title), "}")), (if w.kind == ARTICLE { "journal" } else { "booktitle" }, w.get(P::Within).into()), ("editor", with(P::Editors)), ("year", w.get(P::Year).into()), ("volume", w.get(P::Volume).into()), ("number", w.get(P::Issue).into()), ("pages", range(w.get(P::Pages)).replace('–', "--")), (house, w.get(P::Publisher).into()), ("address", w.get(P::Place).into()), (if id.starts_with("10.") { "doi" } else if id.contains("://") { "url" } else { "isbn" }, id.to_string())];
    let safe = |s: &str| s.replace('\\', "").replace('&', "\\&").replace('%', "\\%");
    format!("@{}{{{},\n{}\n}}\n", ["article", "book", "incollection", "phdthesis", "misc"][w.kind.min(4) as usize], if key.is_empty() { "source" } else { &key }, f.iter().filter(|x| !x.1.is_empty()).map(|x| format!("  {} = {{{}}}", x.0, safe(&x.1))).collect::<Vec<_>>().join(",\n"))
}
/// For Zotero, Mendeley and EndNote.
pub fn ris(w: &Work) -> String {
    let id = w.get(P::Link);
    let p = range(w.get(P::Pages));
    let (a, b) = p.split_once('–').unwrap_or((&p, ""));
    let mut v = vec![("TY", ["JOUR", "BOOK", "CHAP", "THES", "GEN"][w.kind.min(4) as usize].to_string())];
    v.extend(names(w.get(P::Authors)).iter().map(|n| ("AU", turned(n))));
    v.extend(names(w.get(P::Editors)).iter().map(|n| ("ED", turned(n))));
    v.extend([("TI", w.get(P::Title).into()), ("T2", w.get(P::Within).into()), ("PY", w.get(P::Year).into()), ("VL", w.get(P::Volume).into()), ("IS", w.get(P::Issue).into()), ("SP", a.into()), ("EP", b.into()), ("PB", w.get(P::Publisher).into()), ("CY", w.get(P::Place).into()), (if id.starts_with("10.") { "DO" } else if id.contains("://") { "UR" } else { "SN" }, id.into())]);
    v.iter().filter(|x| !x.1.is_empty()).map(|x| format!("{}  - {}\r\n", x.0, x.1)).collect::<String>() + "ER  - \r\n"
}

/// The names in the properties of a file, which are often written "Jane Doe and John Roe".
pub fn authors(s: &str) -> String {
    let s = s.replace(" and ", ";").replace(" & ", ";").replace(" et ", ";");
    // "Jane Doe, John Roe" is a list, "Doe, Jane" is one name.
    let s = if !s.contains(';') && s.contains(',') && s.split(',').all(|p| p.split_whitespace().count() > 1) { s.replace(',', ";") } else { s };
    s.split(';').map(str::trim).filter(|n| !n.is_empty()).map(|n| {
        let w: Vec<&str> = n.split_whitespace().collect();
        if n.contains(',') || w.len() < 2 || w.len() > 5 || n.chars().any(is_rtl_char) { return n.to_string(); }
        // "Ludwig van Beethoven" belongs under van Beethoven.
        let k = w.iter().skip(1).position(|x| x.starts_with(char::is_lowercase)).map_or(w.len() - 1, |i| i + 1);
        format!("{}, {}", w[k..].join(" "), w[..k].join(" "))
    }).collect::<Vec<_>>().join("; ")
}
/// The number of a document in its own text: a DOI, an arXiv number or an ISBN. `start` is its first two pages.
pub fn number(start: &str, more: &str) -> Option<String> {
    let doi = start.match_indices("10.").find_map(|(i, _)| {
        let t: String = start[i..].chars().take_while(|c| !c.is_whitespace() && !"\"<>{}|“”".contains(*c)).collect();
        let (a, b) = t[3..].split_once('/')?;
        let mut t = t.trim_end_matches(['.', ',', ';', ':']);
        while t.ends_with(')') && t.matches(')').count() > t.matches('(').count() { t = t[..t.len() - 1].trim_end_matches(['.', ',']); }
        ((4..=9).contains(&a.len()) && a.bytes().all(|c| c.is_ascii_digit()) && !b.is_empty()).then(|| t.to_string())
    });
    let arxiv = || start.find("arXiv:").and_then(|i| { let t: String = start[i + 6..].trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect(); (t.len() >= 9).then(|| format!("10.48550/arXiv.{}", t.trim_end_matches('.'))) });
    let isbn = || more.match_indices("ISBN").find_map(|(i, _)| {
        // "ISBN-13: 978…"
        let s = &more[i + 4..];
        let s = s.strip_prefix(['-', ' ']).and_then(|s| s.strip_prefix("13").or(s.strip_prefix("10"))).filter(|s| s.starts_with([':', ' '])).unwrap_or(s);
        let t: String = s.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '–' | ' ' | 'X' | '\u{a0}' | '\u{2011}')).filter(|c| c.is_ascii_alphanumeric()).collect();
        t.get(..if t.starts_with("978") || t.starts_with("979") { 13 } else { 10 }).filter(|t| is_isbn(t)).map(String::from)
    });
    doi.or_else(arxiv).or_else(isbn)
}
pub fn is_isbn(t: &str) -> bool {
    let d: Vec<u32> = t.chars().enumerate().map_while(|(i, c)| c.to_digit(10).or((c == 'X' && i == 9).then_some(10))).collect();
    match (d.len(), t.len()) { (13, 13) => (t.starts_with("978") || t.starts_with("979")) && d.iter().enumerate().map(|(i, x)| x * (1 + i as u32 % 2 * 2)).sum::<u32>() % 10 == 0, (10, 10) => d.iter().enumerate().map(|(i, x)| x * (10 - i as u32)).sum::<u32>() % 11 == 0, _ => false }
}

fn first(v: &Value) -> String { let s = v.as_str().or_else(|| v.get(0)?.as_str()).unwrap_or(""); let mut on = true; let s: String = s.chars().filter(|c| { if *c == '<' { on = false; } let k = on; if *c == '>' { on = true; } k }).collect(); s.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").split_whitespace().collect::<Vec<_>>().join(" ") }
/// Asks the public register for one number. Only the number is sent.
pub fn look_up(id: &str) -> Result<Work, String> {
    let id = id.trim();
    let id = id.find("10.").filter(|_| id.contains('/')).map_or(id, |i| &id[i..]);
    let isbn: String = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let nothing = || "The register has no complete record for this number".to_string();
    if id.starts_with("10.") && id.contains('/') {
        let safe: String = id.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/.-_()".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let mut w = from_csl(&crate::sys::fetch("doi.org", &format!("/{safe}"), "application/vnd.citationstyles.csl+json")?).ok_or_else(nothing)?;
        w.set(P::Link, id);
        Ok(w)
    } else if is_isbn(&isbn) {
        let mut w = from_library(&crate::sys::fetch("openlibrary.org", &format!("/api/books?bibkeys=ISBN:{isbn}&jscmd=data&format=json"), "application/json")?).ok_or("This book is not in Open Library")?;
        w.set(P::Link, isbn);
        Ok(w)
    } else { Err("Write a DOI, such as 10.1086/674703, or an ISBN".into()) }
}
fn from_csl(b: &[u8]) -> Option<Work> {
    let v: Value = serde_json::from_slice(b).ok()?;
    let title = first(&v["title"]);
    if title.is_empty() { return None; }
    let people = |k: &str| v[k].as_array().map_or(String::new(), |a| a.iter().map(|p| turned(&(first(if p["family"].is_string() { &p["family"] } else if p["literal"].is_string() { &p["literal"] } else { &p["name"] }), first(&p["given"])))).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; "));
    let within = first(&v["container-title"]);
    let kind = match v["type"].as_str().unwrap_or("") { t if t.contains("chapter") || t == "paper-conference" || t == "proceedings-article" => CHAPTER, "thesis" | "dissertation" => THESIS, "book" | "monograph" | "edited-book" | "reference-book" => 1, t if t.contains("article") && !within.is_empty() => ARTICLE, _ => 4 };
    let sub = first(&v["subtitle"]);
    let mut w = Work { kind, ..Work::default() };
    w.set(P::Title, if sub.is_empty() || title.contains(&sub) { title } else { format!("{title}: {sub}") });
    w.set(P::Authors, people("author"));
    w.set(P::Editors, people("editor"));
    w.set(P::Within, within);
    w.set(P::Year, v["issued"]["date-parts"][0][0].as_i64().map_or_else(|| first(&v["issued"]["date-parts"][0]), |y| y.to_string()));
    w.set(P::Volume, first(&v["volume"]));
    w.set(P::Issue, first(&v["issue"]));
    w.set(P::Pages, if v["page"].is_string() { range(&first(&v["page"])) } else { some("Article ", &first(&v["article-number"]), "") });
    w.set(P::Publisher, first(&v["publisher"]));
    w.set(P::Place, first(&v["publisher-place"]));
    Some(w)
}
fn from_library(b: &[u8]) -> Option<Work> {
    let v: Value = serde_json::from_slice(b).ok()?;
    let v = v.as_object()?.values().next()?;
    let all = |k: &str| v[k].as_array().map_or(vec![], |a| a.iter().map(|x| first(&x["name"])).collect::<Vec<_>>());
    let mut w = Work { kind: 1, ..Work::default() };
    let sub = first(&v["subtitle"]);
    w.set(P::Title, first(&v["title"]) + &some(": ", &sub, ""));
    w.set(P::Authors, all("authors").iter().map(|n| authors(n)).collect::<Vec<_>>().join("; "));
    w.set(P::Publisher, all("publishers").into_iter().next().unwrap_or_default());
    w.set(P::Place, all("publish_places").into_iter().next().unwrap_or_default());
    let date = first(&v["publish_date"]);
    w.set(P::Year, date.split(|c: char| !c.is_ascii_digit()).find(|t| t.len() == 4).unwrap_or(""));
    Some(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn article() -> Work {
        let j = r#"{"type":"journal-article","title":"Red States, Blue States, and Divorce","author":[{"given":"Jennifer","family":"Glass"},{"given":"Philip","family":"Levchak"}],"container-title":["American Journal of Sociology"],"volume":"119","issue":"4","page":"1002-1046","issued":{"date-parts":[[2014,1]]},"publisher":"University of Chicago Press"}"#;
        let mut w = from_csl(j.as_bytes()).unwrap();
        w.set(P::Link, "10.1086/674703");
        w
    }
    fn book() -> Work { let mut w = Work { kind: 1, ..Work::default() }; w.set(P::Authors, "Célérier, Sylvie"); w.set(P::Title, "Le travail"); w.set(P::Year, "2016"); w.set(P::Publisher, "Dunod"); w.set(P::Place, "Malakoff"); w }
    #[test]
    fn every_style_writes_an_article() {
        let w = article();
        let e = |s| html(&entry(&w, s));
        assert_eq!(e(0), "<p>Glass, J., &amp; Levchak, P. (2014). Red States, Blue States, and Divorce. <i>American Journal of Sociology</i>, <i>119</i>(4), 1002–1046. https://doi.org/10.1086/674703</p>");
        assert_eq!(e(1), "<p>Glass, Jennifer, and Philip Levchak. “Red States, Blue States, and Divorce.” <i>American Journal of Sociology</i>, vol.\u{a0}119, no.\u{a0}4, 2014, pp.\u{a0}1002–1046, https://doi.org/10.1086/674703.</p>");
        assert_eq!(e(2), "<p>Glass, Jennifer, and Philip Levchak. “Red States, Blue States, and Divorce.” <i>American Journal of Sociology</i> 119, no. 4 (2014): 1002–1046. https://doi.org/10.1086/674703.</p>");
        assert_eq!(e(3), "<p>Glass, Jennifer, and Philip Levchak. 2014. “Red States, Blue States, and Divorce.” <i>American Journal of Sociology</i> 119 (4): 1002–1046. https://doi.org/10.1086/674703.</p>");
        assert_eq!(e(4), "<p>GLASS, Jennifer et LEVCHAK, Philip, 2014. Red States, Blue States, and Divorce. <i>American Journal of Sociology</i>. Vol.\u{a0}119, n°\u{a0}4, p.\u{a0}1002–1046. DOI\u{a0}10.1086/674703.</p>");
        let at = At::Page("1005".into(), false);
        let c = |s| plain(&cite(&w, s, &at, "en"));
        assert_eq!([c(0), c(1), c(3), c(4)], ["(Glass & Levchak, 2014, p.\u{a0}1005)", "(Glass and Levchak 1005)", "(Glass and Levchak 2014, 1005)", "(Glass et Levchak 2014, p.\u{a0}1005)"]);
        assert_eq!(c(2), "Jennifer Glass and Philip Levchak, “Red States, Blue States, and Divorce,” American Journal of Sociology 119, no. 4 (2014): 1005, https://doi.org/10.1086/674703.");
    }
    #[test]
    fn books_parts_and_gaps() {
        let w = book();
        assert_eq!(plain(&entry(&w, 0)), "Célérier, S. (2016). Le travail. Dunod.");
        assert_eq!(plain(&entry(&w, 1)), "Célérier, Sylvie. Le travail. Dunod, 2016.");
        assert_eq!(plain(&entry(&w, 4)), "CÉLÉRIER, Sylvie, 2016. Le travail. Malakoff\u{a0}: Dunod.");
        assert_eq!(cite(&w, 0, &At::Page("12–14".into(), true), "fr"), "(Célérier, 2016, p.\u{a0}12–14)");
        assert_eq!(cite(&w, 0, &At::Part("Sorties".into()), "fr"), "(Célérier, 2016, section «\u{a0}Sorties\u{a0}»)");
        assert_eq!(cite(&w, 1, &At::Nowhere, "en"), "(Célérier)");
        let mut c = article();
        c.kind = CHAPTER;
        c.set(P::Editors, "Roe, John; Doe, Jane");
        assert_eq!(plain(&entry(&c, 0)), "Glass, J., & Levchak, P. (2014). Red States, Blue States, and Divorce. In J. Roe & J. Doe (Eds.), American Journal of Sociology (pp.\u{a0}1002–1046). University of Chicago Press. https://doi.org/10.1086/674703");
        // Nothing is invented for a document without data.
        let mut w = Work { kind: 4, ..Work::default() };
        w.set(P::Title, "Notes");
        for s in 0..5 { let t = plain(&entry(&w, s)); assert!(t.contains("Notes") && !t.contains("..") && !t.contains("  ") && !t.contains(" ,") && !t.contains("()"), "{s}: {t}"); }
        assert_eq!(plain(&cite(&w, 0, &At::Nowhere, "en")), "(Notes, n.d.)");
    }
    #[test]
    fn names_and_numbers_are_found() {
        assert_eq!(authors("Jane Doe and Ludwig van Beethoven"), "Doe, Jane; van Beethoven, Ludwig");
        assert_eq!((authors("Doe, Jane"), authors("Jane Doe, John Roe"), authors("طه حسين")), ("Doe, Jane".into(), "Doe, Jane; Roe, John".into(), "طه حسين".into()));
        assert_eq!(initials("Jean-Paul Marie"), "J.-P. M.");
        assert_eq!(number("see (https://doi.org/10.1086/674703). Next", ""), Some("10.1086/674703".into()));
        assert_eq!(number("10.1016/S0140-6736(05)67603-0, p", ""), Some("10.1016/S0140-6736(05)67603-0".into()));
        assert_eq!(number("arXiv:1706.03762v5 [cs.CL]", ""), Some("10.48550/arXiv.1706.03762".into()));
        assert_eq!((number("price 10.50 / 3", "ISBN 978-0-14-032872-1"), number("", "ISBN-13: 978-0-14-032872-1"), number("", "ISBN 978-0-14-032872-2")), (Some("9780140328721".into()), Some("9780140328721".into()), None));
    }
    #[test]
    fn other_programs_can_read_it() {
        let w = article();
        assert!(bibtex(&w).starts_with("@article{glass2014,\n  author = {Glass, Jennifer and Levchak, Philip},") && bibtex(&w).contains("pages = {1002--1046}"));
        assert!(ris(&w).starts_with("TY  - JOUR\r\nAU  - Glass, Jennifer\r\n") && ris(&w).contains("SP  - 1002\r\nEP  - 1046\r\n") && ris(&w).ends_with("ER  - \r\n"));
        let b = from_library(br#"{"ISBN:9780140328721":{"title":"Fantastic Mr. Fox","authors":[{"name":"Roald Dahl"}],"publishers":[{"name":"Puffin"}],"publish_date":"October 1, 1988"}}"#).unwrap();
        assert_eq!(plain(&entry(&b, 0)), "Dahl, R. (1988). Fantastic Mr. Fox. Puffin.");
    }
}
