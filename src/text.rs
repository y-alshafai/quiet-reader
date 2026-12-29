//! What can be done with the text of a page: select, copy, search, read tables, follow references. No Windows, no MuPDF.
use crate::glass::Rect;
use std::ops::Range;

/// A character and its box, in points from the top left of the page.
#[derive(Clone, Copy, Debug)]
pub struct Ch { pub c: char, pub r: Rect, pub size: f32 }
#[derive(Clone, Debug)]
pub struct Line { pub at: Range<usize>, pub r: Rect, pub block: u32 }
/// The characters of a page in reading order.
#[derive(Clone, Debug, Default)]
pub struct PageText { pub ch: Vec<Ch>, pub lines: Vec<Line> }

pub fn union(a: Rect, b: Rect) -> Rect { let (x, y) = (a.x.min(b.x), a.y.min(b.y)); Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y) }
fn both(a: &Rect, b: &Rect) -> f32 { (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0) }

impl PageText {
    pub fn push_line(&mut self, block: u32, chars: impl IntoIterator<Item = Ch>) {
        let from = self.ch.len();
        self.ch.extend(chars);
        let Some(r) = self.ch[from..].iter().map(|c| c.r).reduce(union) else { return };
        self.lines.push(Line { at: from..self.ch.len(), r, block });
    }
    pub fn line_of(&self, i: usize) -> usize { self.lines.partition_point(|l| l.at.end <= i).min(self.lines.len().saturating_sub(1)) }

    /// The character boundary nearest to a point: 0 is before the first character.
    pub fn caret(&self, x: f32, y: f32) -> Option<usize> {
        let far = |r: &Rect| { let dx = (r.x - x).max(x - r.right()).max(0.0); let dy = (r.y - y).max(y - r.bottom()).max(0.0); dx + dy * 3.0 };
        let l = self.lines.iter().min_by(|a, b| far(&a.r).total_cmp(&far(&b.r)))?;
        let i = l.at.clone().min_by(|a, b| { let d = |i: usize| { let r = self.ch[i].r; (r.x - x).max(x - r.right()).max(0.0) }; d(*a).total_cmp(&d(*b)) })?;
        let r = self.ch[i].r;
        let past = x > r.x + r.w / 2.0;
        Some(i + (past != is_rtl_char(self.ch[i].c)) as usize)
    }
    /// The character under a point.
    pub fn over(&self, x: f32, y: f32) -> Option<usize> { self.lines.iter().filter(|l| l.r.has(x, y)).flat_map(|l| l.at.clone()).find(|i| self.ch[*i].r.has(x, y)) }
    pub fn word(&self, i: usize) -> Range<usize> {
        if self.ch.is_empty() { return 0..0; }
        let i = i.min(self.ch.len() - 1);
        let l = self.lines[self.line_of(i)].at.clone();
        let w = |i: usize| { let c = self.ch[i].c; c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '_') || is_mark(c) };
        if !w(i) { return i..i + 1; }
        let (mut a, mut b) = (i, i + 1);
        while a > l.start && w(a - 1) { a -= 1; }
        while b < l.end && w(b) { b += 1; }
        a..b
    }
    pub fn paragraph(&self, i: usize) -> Range<usize> {
        let Some(l) = self.lines.get(self.line_of(i)) else { return 0..0 };
        let of = |x: &&Line| x.block == l.block;
        self.lines.iter().find(of).map_or(0, |x| x.at.start)..self.lines.iter().rfind(of).map_or(0, |x| x.at.end)
    }
    /// The boxes covering a range, one for each line.
    pub fn boxes(&self, g: &Range<usize>) -> Vec<Rect> {
        self.lines.iter().filter_map(|l| {
            let (a, b) = (l.at.start.max(g.start), l.at.end.min(g.end));
            if a >= b { return None; }
            self.ch[a..b].iter().filter(|c| c.r.w > 0.0).map(|c| c.r).reduce(union).map(|r| Rect::new(r.x, l.r.y.max(r.y - 2.0), r.w, r.h))
        }).collect()
    }
    /// The text of a range as it should be pasted: lines joined, words cut at a line end repaired, one line for each paragraph.
    /// The characters that lie in some boxes, from the first to the last.
    pub fn range_of(&self, b: &[(f32, f32, f32, f32)]) -> Option<Range<usize>> {
        let mut i = (0..self.ch.len()).filter(|i| { let r = self.ch[*i].r; r.w > 0.0 && b.iter().any(|b| Rect::new(b.0, b.1, b.2, b.3).has(r.x + r.w / 2.0, r.y + r.h / 2.0)) });
        let a = i.next()?;
        Some(a..i.next_back().unwrap_or(a) + 1)
    }
    /// One end of a mark, moved by a letter or a word.
    pub fn step(&self, mut i: usize, on: bool, word: bool) -> usize {
        let n = self.ch.len();
        if !word { return if on { (i + 1).min(n) } else { i.saturating_sub(1) }; }
        if on { while i < n && self.ch[i].c.is_whitespace() { i += 1; } if i < n { self.word(i).end.max(i + 1) } else { n } }
        else { while i > 0 && self.ch[i - 1].c.is_whitespace() { i -= 1; } if i > 0 { self.word(i - 1).start.min(i - 1) } else { 0 } }
    }
    pub fn string(&self, g: &Range<usize>) -> String {
        let mut out = String::new();
        let mut last: Option<&Line> = None;
        for l in &self.lines {
            let (a, b) = (l.at.start.max(g.start), l.at.end.min(g.end));
            if a >= b { continue; }
            let t: String = self.ch[a..b].iter().map(|c| c.c).filter(|c| *c != '\u{ad}').collect();
            let t = t.trim();
            if t.is_empty() { continue; }
            if let Some(p) = last {
                let cut = out.ends_with(['-', '\u{2010}']) && out.chars().rev().nth(1).is_some_and(char::is_alphabetic) && t.chars().next().is_some_and(char::is_lowercase);
                // A soft hyphen at the end of the line was dropped above, so its two halves simply join.
                let soft = p.at.end > p.at.start && self.ch[p.at.end - 1].c == '\u{ad}';
                if cut { out.pop(); } else if soft { } else if p.block != l.block { out.push('\n'); } else { out.push(' '); }
            }
            out += t;
            last = Some(l);
        }
        out
    }
    /// The characters inside a rectangle, as separate lines.
    pub fn inside(&self, r: &Rect) -> PageText {
        let mut t = PageText::default();
        for l in &self.lines { t.push_line(l.block, l.at.clone().map(|i| self.ch[i]).filter(|c| r.has(c.r.x + c.r.w / 2.0, c.r.mid()))); }
        t
    }

    /// Rows and columns, read from the gaps between words.
    pub fn table(&self) -> Vec<Vec<String>> {
        // Words on the same height form a row, wherever the file stored them.
        let mut rows: Vec<(Rect, Vec<Ch>)> = vec![];
        for l in &self.lines {
            match rows.iter_mut().find(|r| both(&r.0, &l.r) > 0.5 * r.0.h.min(l.r.h)) { Some(r) => { r.0 = union(r.0, l.r); r.1.extend(&self.ch[l.at.clone()]); } None => rows.push((l.r, self.ch[l.at.clone()].to_vec())) }
        }
        rows.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
        type Cell = (f32, f32, Vec<Ch>);
        let cells: Vec<Vec<Cell>> = rows.into_iter().map(|(_, mut c)| {
            c.retain(|c| !c.c.is_whitespace());
            c.sort_by(|a, b| a.r.x.total_cmp(&b.r.x));
            let mut out: Vec<Cell> = vec![];
            for c in c { match out.last_mut() { Some(l) if c.r.x - l.1 < 0.9 * c.size.max(4.0) => { l.1 = l.1.max(c.r.right()); l.2.push(c); } _ => out.push((c.r.x, c.r.right(), vec![c])) } }
            out
        }).filter(|r| !r.is_empty()).collect();
        // The fullest rows show where the columns are; a title across the table does not.
        let most = cells.iter().map(Vec::len).max().unwrap_or(0);
        let mut cols: Vec<(f32, f32)> = vec![];
        for c in cells.iter().filter(|r| r.len() == most).flatten() {
            let (mut a, mut b) = (c.0, c.1);
            cols.retain(|k| { let hit = k.0 < b && a < k.1; if hit { a = a.min(k.0); b = b.max(k.1); } !hit });
            cols.push((a, b));
        }
        cols.sort_by(|a, b| a.0.total_cmp(&b.0));
        // A number under the edge of its heading may not touch it, so the closest neighbours are one column.
        while cols.len() > most { let i = (1..cols.len()).min_by(|a, b| (cols[*a].0 - cols[*a - 1].1).total_cmp(&(cols[*b].0 - cols[*b - 1].1))).unwrap(); let c = cols.remove(i); cols[i - 1].1 = c.1; }
        let rtl = cells.iter().flatten().flat_map(|c| &c.2).filter(|c| is_rtl_char(c.c)).count() * 2 > self.ch.len();
        cells.into_iter().map(|r| {
            let mut out = vec![String::new(); cols.len()];
            for (a, b, c) in r {
                let gap = |k: &(f32, f32)| (k.0 - b).max(a - k.1);
                let i = (0..cols.len()).min_by(|x, y| gap(&cols[*x]).total_cmp(&gap(&cols[*y]))).unwrap_or(0);
                let t = &mut out[i];
                if !t.is_empty() { t.push(' '); }
                *t += &spaced(c);
            }
            if rtl { out.reverse(); }
            out
        }).collect()
    }

    /// Every place where the words of `q` stand together, whatever the accents, vowel signs, line breaks or hyphens between.
    pub fn find(&self, q: &str, whole: bool, limit: usize) -> Vec<Range<usize>> {
        let want: Vec<char> = squeeze(q.chars()).into_iter().map(|x| x.0).collect();
        let (from, to) = (want.iter().position(|c| *c != ' ').unwrap_or(want.len()), want.iter().rposition(|c| *c != ' ').map_or(0, |i| i + 1));
        if from >= to { return vec![]; }
        let want = &want[from..to];
        let hay = self.folded();
        let mut out = vec![];
        let mut i = 0;
        while i + want.len() <= hay.len() && out.len() < limit {
            let j = i + want.len();
            if hay[i].0 == want[0] && hay[i..j].iter().zip(want).all(|(a, b)| a.0 == *b)
                && (!whole || ((i == 0 || !hay[i - 1].0.is_alphanumeric()) && hay.get(j).is_none_or(|c| !c.0.is_alphanumeric()))) {
                out.push(hay[i].1..hay[j - 1].1 + 1);
                i = j;
            } else { i += 1; }
        }
        out
    }
    /// Folded characters with their place, one space between words and lines, cut words joined.
    fn folded(&self) -> Vec<(char, usize)> {
        let mut raw: Vec<(char, usize)> = vec![];
        for (n, l) in self.lines.iter().enumerate() {
            let mut end = l.at.end;
            while end > l.at.start && self.ch[end - 1].c.is_whitespace() { end -= 1; }
            let next = self.lines.get(n + 1).and_then(|l| self.ch[l.at.clone()].iter().find(|c| !c.c.is_whitespace())).map(|c| c.c);
            let last = end.checked_sub(1).filter(|i| *i >= l.at.start).map(|i| self.ch[i].c);
            let cut = matches!(last, Some('\u{ad}')) || matches!(last, Some('-' | '\u{2010}')) && next.is_some_and(char::is_lowercase) && end - l.at.start > 1 && self.ch[end - 2].c.is_alphabetic();
            raw.extend((l.at.start..if cut { end - 1 } else { end }).map(|i| (self.ch[i].c, i)));
            if !cut { raw.push((' ', end.saturating_sub(1))); }
        }
        let at: Vec<usize> = raw.iter().map(|x| x.1).collect();
        squeeze(raw.into_iter().map(|x| x.0)).into_iter().map(|(c, i)| (c, at[i])).collect()
    }
    /// The sentence around a match, short enough for a list, and where the match is in it (UTF-16).
    pub fn context(&self, g: &Range<usize>) -> (String, (u32, u32)) {
        let flat = |r: Range<usize>| { let mut s = String::new(); for i in r { let c = self.ch[i].c; if c.is_whitespace() { if !s.ends_with(' ') { s.push(' '); } } else { s.push(c); } if self.lines[self.line_of(i)].at.end == i + 1 && !s.ends_with(' ') { s.push(' '); } } s };
        let mut a = g.start;
        while a > 0 && g.start - a < 60 && !matches!(self.ch[a - 1].c, '.' | '!' | '?' | '؟') { a -= 1; }
        while a > 0 && a < g.start && self.ch[a].c.is_alphanumeric() && self.ch[a - 1].c.is_alphanumeric() { a += 1; } // not inside a word
        let mut b = g.end;
        while b < self.ch.len() && b - g.end < 140 { b += 1; if matches!(self.ch[b - 1].c, '.' | '!' | '?' | '؟') { break; } }
        let (pre, hit, post) = (flat(a..g.start), flat(g.clone()), flat(g.end..b));
        let pre = pre.trim_start();
        let n = |s: &str| s.encode_utf16().count() as u32;
        let mark = (n(pre), n(hit.trim_end()));
        (format!("{pre}{hit}{post}").trim_end().to_string(), mark)
    }
    /// Sentences for reading aloud. Page numbers and running heads (a short line apart from the text) are left out.
    pub fn sentences(&self, from: usize) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = vec![];
        let blocks = self.lines.iter().map(|l| l.block).collect::<std::collections::BTreeSet<_>>();
        let (top, low) = self.lines.iter().fold((f32::MAX, 0f32), |a, l| (a.0.min(l.r.y), a.1.max(l.r.bottom())));
        for b in blocks {
            let ls: Vec<&Line> = self.lines.iter().filter(|l| l.block == b).collect();
            let g = ls[0].at.start..ls[ls.len() - 1].at.end;
            let edge = ls.len() == 1 && (ls[0].r.y - top < 4.0 || low - ls[0].r.bottom() < 4.0) && g.len() < 70 && self.lines.len() > 8;
            if edge || g.end <= from { continue; }
            let mut a = g.start.max(from);
            for i in a..g.end {
                let stop = matches!(self.ch[i].c, '.' | '!' | '?' | '؟' | '…') && (i + 1 >= g.end || self.ch[i + 1].c.is_whitespace() || self.line_of(i) != self.line_of(i + 1)) && i - a > 12;
                if stop || i + 1 == g.end || i - a > 600 && self.ch[i].c.is_whitespace() { if self.ch[a..=i].iter().any(|c| c.c.is_alphanumeric()) { out.push(a..i + 1); } a = i + 1; }
            }
        }
        out
    }
}

/// The characters of a cell with a space where a word ends.
fn spaced(c: Vec<Ch>) -> String {
    let rtl = c.iter().filter(|c| is_rtl_char(c.c)).count() * 2 > c.len();
    let mut out = String::new();
    let mut last: Option<Rect> = None;
    let it: Box<dyn Iterator<Item = Ch>> = if rtl { Box::new(c.into_iter().rev()) } else { Box::new(c.into_iter()) };
    for c in it {
        if let Some(l) = last { let gap = if rtl { l.x - c.r.right() } else { c.r.x - l.right() }; if gap > 0.14 * c.size { out.push(' '); } }
        out.push(c.c);
        last = Some(c.r);
    }
    out
}
fn squeeze(s: impl Iterator<Item = char>) -> Vec<(char, usize)> {
    let mut out: Vec<(char, usize)> = vec![];
    let mut put = |c: char, i: usize| if c.is_whitespace() { if out.last().is_some_and(|l| l.0 != ' ') { out.push((' ', i)); } } else if let Some(f) = fold(c) { out.push((f, i)); };
    for (i, c) in s.enumerate() { match c { 'ﬁ' => { put('f', i); put('i', i); } 'ﬂ' => { put('f', i); put('l', i); } 'ﬀ' => { put('f', i); put('f', i); } 'ﬃ' => { put('f', i); put('f', i); put('i', i); } 'œ' | 'Œ' => { put('o', i); put('e', i); } 'æ' | 'Æ' => { put('a', i); put('e', i); } 'ß' => { put('s', i); put('s', i); } 'ﻻ' | 'ﻼ' => { put('ل', i); put('ا', i); } _ => put(c, i) } }
    out
}

// ---------------------------------------------------------------- references

#[derive(Clone, Debug, PartialEq)]
pub enum Ref { Number(u32), Author(String, String), Item(&'static str, String), Foot(u32) }

const ITEMS: [(&str, &[&str]); 5] = [("figure", &["figure", "fig", "figures", "figs", "الشكل", "شكل"]), ("table", &["table", "tables", "tableau", "tab", "الجدول", "جدول"]), ("equation", &["equation", "eq", "eqs", "équation"]), ("box", &["box", "encadré"]), ("map", &["map", "carte"])];
fn item(w: &str) -> Option<&'static str> { let w = w.to_lowercase(); let w = w.trim_end_matches('.'); ITEMS.iter().find(|i| i.1.contains(&w)).map(|i| i.0) }

/// The reference under the pointer: `[12]`, `(Author, 2020)`, `Author (2020)`, `Figure 3` or a raised note number.
pub fn ref_at(t: &PageText, i: usize) -> Option<(Ref, Range<usize>)> {
    let li = t.line_of(i);
    // A citation may continue on the next line.
    let from = t.lines[li.saturating_sub(1)].at.start;
    let to = t.lines[(li + 1).min(t.lines.len() - 1)].at.end;
    let at = |k: usize| t.ch[k].c;
    let digits = |k: usize| { let (mut a, mut b) = (k, k); while a > from && at(a - 1).is_ascii_digit() { a -= 1; } while b < to && at(b).is_ascii_digit() { b += 1; } a..b };
    let text = |r: Range<usize>| t.ch[r].iter().map(|c| c.c).collect::<String>();
    // Brackets around the pointer.
    let open = (from..=i).rev().take(160).find(|k| matches!(at(*k), '[' | '(')).filter(|k| !(*k..i).any(|j| matches!(at(j), ']' | ')')));
    let close = open.and_then(|_| (i..to).take(160).find(|k| matches!(at(*k), ']' | ')')));
    if let (Some(a), Some(b)) = (open, close) {
        let inner = text(a + 1..b);
        if at(a) == '[' && inner.chars().any(|c| c.is_ascii_digit()) && inner.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | ' ' | '-' | '–' | ';')) {
            // The number under the pointer, or the nearest one.
            let k = (a + 1..b).filter(|k| at(*k).is_ascii_digit()).min_by_key(|k| k.abs_diff(i))?;
            let d = digits(k);
            return Some((Ref::Number(text(d.clone()).parse().ok()?), d));
        }
        if at(a) == '(' {
            // The part between semicolons that holds the pointer.
            let s = (a + 1..=i).rev().find(|k| at(*k) == ';').map_or(a + 1, |k| k + 1);
            let e = (i..b).find(|k| at(*k) == ';').unwrap_or(b);
            if s < e {
                let part = text(s..e);
                if let Some(y) = year(&part) {
                    if let Some(n) = part[..part.find(&y)?].split(|c: char| !c.is_alphabetic() && !matches!(c, '-' | '\'' | '’')).find(|w| w.chars().next().is_some_and(|c| c.is_uppercase() || is_rtl_char(c)) && w.chars().count() > 1) { return Some((Ref::Author(n.into(), y), s..e)); }
                    // Author (2020): the name stands before the bracket.
                    let before = text(from..a);
                    let words: Vec<&str> = before.split_whitespace().rev().take(6).collect();
                    let cap = |w: &&&str| w.chars().next().is_some_and(char::is_uppercase);
                    let mut n = words.iter().take_while(|w| cap(w) || matches!(**w, "and" | "et" | "&" | "al." | "al")).filter(cap).last().or(words.first().filter(cap))?.trim_matches(|c: char| !c.is_alphabetic());
                    if let Some(x) = n.strip_suffix("’s").or(n.strip_suffix("'s")) { n = x; }
                    return Some((Ref::Author(n.into(), y), a..b + 1));
                }
            }
        }
    }
    // Figure 3, Table 2.1
    let w = t.word(i);
    let around = |w: &Range<usize>| -> Option<(Ref, Range<usize>)> {
        let kind = item(&text(w.clone()))?;
        let mut k = w.end;
        while k < to && matches!(at(k), ' ' | '.' | '\u{a0}' | '(') { k += 1; }
        let s = k;
        while k < to && (at(k).is_ascii_digit() || at(k) == '.' && k + 1 < to && at(k + 1).is_ascii_digit()) { k += 1; }
        (k > s).then(|| (Ref::Item(kind, text(s..k)), w.start..k))
    };
    if let Some(x) = around(&w) { return Some(x); }
    if at(i).is_ascii_digit() {
        let mut k = i;
        while k > from && (at(k - 1).is_ascii_digit() || matches!(at(k - 1), '.' | ' ' | '\u{a0}' | '(')) { k -= 1; }
        if k > from && let Some(x) = around(&t.word(k - 1)) && x.1.contains(&i) { return Some(x); }
        // A small raised number after a word is a note.
        let d = digits(i);
        if d.start > t.lines[li].at.start {
            let (n, p) = (t.ch[d.start], t.ch[d.start - 1]);
            if d.len() <= 3 && n.size < 0.8 * p.size && n.r.bottom() < p.r.bottom() - 0.1 * p.size && !p.c.is_ascii_digit() { return Some((Ref::Foot(text(d.clone()).parse().ok()?), d)); }
        }
    }
    None
}
fn year(s: &str) -> Option<String> {
    let c: Vec<(usize, char)> = s.char_indices().collect();
    (0..c.len().saturating_sub(3)).find(|i| {
        let four = c[*i..i + 4].iter().all(|x| x.1.is_ascii_digit()) && matches!((c[*i].1, c[i + 1].1), ('1', '6'..='9') | ('2', '0'));
        four && (*i == 0 || !c[i - 1].1.is_ascii_digit()) && c.get(i + 4).is_none_or(|x| !x.1.is_ascii_digit())
    }).map(|i| c[i..i + 4].iter().map(|x| x.1).collect())
}

/// Where a reference points on this page, if it does: the box of its first lines.
pub fn locate(t: &PageText, r: &Ref) -> Option<Rect> {
    let text = |l: &Line| t.ch[l.at.clone()].iter().map(|c| c.c).collect::<String>();
    let grow = |i: usize| t.lines[i..].iter().take(8).enumerate().take_while(|(k, l)| *k == 0 || !text(l).trim_start().starts_with('[')).map(|x| x.1).take_while(|l| l.block == t.lines[i].block || l.r.y - t.lines[i].r.y < 30.0 && l.r.y >= t.lines[i].r.y).map(|l| l.r).reduce(union);
    match r {
        Ref::Number(n) => t.lines.iter().position(|l| { let s = text(l); let s = s.trim_start(); s.starts_with(&format!("[{n}]")) || s.strip_prefix(&n.to_string()).is_some_and(|x| x.starts_with(['.', ')']) && x[1..].starts_with([' ', '\u{a0}', '\t'])) }).and_then(grow),
        Ref::Author(a, y) => {
            let a = fold_str(a);
            t.lines.iter().enumerate().position(|(i, l)| {
                let s = fold_str(text(l).trim_start());
                // The name opens the entry, perhaps after a number or initials.
                let head: String = s.trim_start_matches(|c: char| !c.is_alphabetic()).chars().take(a.chars().count() + 8).collect();
                let near = head.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'' && c != '’').any(|w| w == a) || a.contains(' ') && head.starts_with(&a);
                near && t.lines[i..].iter().take(3).any(|l| text(l).contains(y.as_str()))
            }).and_then(grow)
        }
        Ref::Item(kind, n) => t.lines.iter().position(|l| {
            let s = text(l);
            let mut w = s.split([' ', '\u{a0}']).filter(|w| !w.is_empty());
            if *kind == "equation" { return s.trim_end().ends_with(&format!("({n})")); }
            // A caption goes on with a mark or a capital; "Figure 3 shows" is only a mention.
            w.next().and_then(item) == Some(kind) && w.next().is_some_and(|x| { let rest = x.strip_prefix(n.as_str()); rest.is_some_and(|x| x.starts_with([':', '.', '-', '–', '—', '|']) || x.is_empty() && w.next().is_none_or(|x| x.starts_with(|c: char| !c.is_lowercase()))) })
        }).map(|i| {
            let mut c = t.lines[i].r;
            // A short caption stands in a wider column, which the lines above and below it show.
            let own = c;
            for l in t.lines.iter().filter(|l| l.r.x < own.right() && l.r.right() > own.x) { let x = c.x.min(l.r.x); c = Rect::new(x, c.y, c.right().max(l.r.right()) - x, c.h); }
            // The picture stands above its caption, a table below it.
            match *kind { "table" | "box" => Rect::new(c.x, c.y, c.w, c.h + 220.0), "equation" => Rect::new(c.x, c.y - 20.0, c.w, c.h + 40.0), _ => { let up = (c.y).min(260.0); Rect::new(c.x, c.y - up, c.w, c.h + up + 24.0) } }
        }),
        Ref::Foot(n) => t.lines.iter().enumerate().rev().find(|(_, l)| { let s = text(l); s.trim_start().strip_prefix(&n.to_string()).is_some_and(|x| !x.starts_with(|c: char| c.is_ascii_digit()) && x.trim_start_matches(['.', ')', ' ', '\u{a0}']).starts_with(|c: char| c.is_alphabetic() || matches!(c, '«' | '“' | '"'))) }).and_then(|(i, _)| grow(i)),
    }
}

/// The language of a text for the reading voice: ar, fr or en.
pub fn language(s: &str) -> &'static str {
    if s.chars().filter(|c| is_rtl_char(*c)).count() * 3 > s.chars().count() { return "ar"; }
    let n = |l: &[&str]| s.to_lowercase().split(|c: char| !c.is_alphabetic()).filter(|w| l.contains(w)).count();
    if n(&["le", "la", "les", "des", "du", "et", "est", "une", "dans", "que", "qui", "pour", "au", "aux", "ce", "sur"]) > n(&["the", "of", "and", "is", "to", "in", "that", "for", "with", "on", "as", "are"]) { "fr" } else { "en" }
}
fn is_mark(c: char) -> bool { matches!(c, '\u{300}'..='\u{36f}' | '\u{64b}'..='\u{652}' | '\u{640}' | '\u{670}') }
pub fn is_rtl_char(c: char) -> bool { matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff) }
/// One character folded for search: case, common accents, Arabic vowel signs and alef forms.
fn fold(c: char) -> Option<char> {
    let c = c.to_lowercase().next().unwrap_or(c);
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' | 'ş' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ى' => 'ي',
        'ة' => 'ه',
        '\u{300}'..='\u{36f}' | '\u{64b}'..='\u{652}' | '\u{640}' | '\u{670}' => return None,
        _ => c,
    })
}
pub fn fold_str(s: &str) -> String { s.chars().filter_map(fold).collect() }
pub fn is_rtl(s: &str) -> bool { s.chars().find(|c| c.is_alphabetic()).is_some_and(is_rtl_char) }

#[cfg(test)]
mod tests {
    use super::*;
    /// Lines of text, 6 points for each character. `|` moves on 40 points without a character.
    fn page(lines: &[(f32, f32, u32, &str)]) -> PageText {
        let mut t = PageText::default();
        for (x, y, b, s) in lines {
            let mut x = *x;
            t.push_line(*b, s.chars().filter_map(|c| { if c == '|' { x += 40.0; return None; } x += 6.0; Some(Ch { c, r: Rect::new(x - 6.0, *y, 6.0, 10.0), size: 10.0 }) }).collect::<Vec<_>>());
        }
        t
    }
    #[test]
    fn the_ends_of_a_mark_move() {
        let mut t = PageText::default();
        t.push_line(0, "One two  three".chars().enumerate().map(|(i, c)| Ch { c, r: Rect::new(i as f32 * 10.0, 0.0, 10.0, 10.0), size: 10.0 }));
        assert_eq!(t.range_of(&[(40.0, 0.0, 30.0, 10.0)]), Some(4..7));
        assert_eq!((t.step(7, true, true), t.step(9, false, true), t.step(4, true, false), t.step(0, false, true)), (14, 4, 5, 0));
        assert_eq!(t.step(t.ch.len(), true, true), t.ch.len());
    }
    #[test]
    fn copying_repairs_cut_words() {
        let t = page(&[(0.0, 0.0, 0, "The inter-"), (0.0, 12.0, 0, "national law"), (0.0, 40.0, 1, "Next")]);
        assert_eq!(t.string(&(0..t.ch.len())), "The international law\nNext");
        assert_eq!(t.string(&t.find("international law", false, 9)[0]), "international law");
        assert_eq!(t.string(&t.word(5)), "inter-");
    }
    #[test]
    fn search_ignores_accents_and_vowel_signs() {
        let t = page(&[(0.0, 0.0, 0, "L’énergie et l’État, modèle"), (0.0, 12.0, 0, "كَتَبَ الأستاذُ")]);
        assert_eq!(t.find("energie", false, 9).len(), 1);
        assert_eq!(t.find("الاستاذ", false, 9).len(), 1);
        assert_eq!(t.find("mod", true, 9).len(), 0);
        assert_eq!(t.find("  ", false, 9).len(), 0);
        let (s, m) = t.context(&t.find("etat", false, 9)[0]);
        let u: Vec<u16> = s.encode_utf16().collect();
        assert_eq!(String::from_utf16(&u[m.0 as usize..(m.0 + m.1) as usize]).unwrap(), "État");
    }
    #[test]
    fn tables_keep_their_columns() {
        let t = page(&[(0.0, 0.0, 0, "A title across all the columns of it"), (0.0, 20.0, 1, "Year|Export|Price"), (0.0, 40.0, 2, "2020|12.5"), (170.0, 40.0, 3, "300"), (0.0, 60.0, 4, "2021"), (178.0, 60.0, 5, "310")]);
        let g = t.table();
        assert_eq!(g[1], ["Year", "Export", "Price"]);
        assert_eq!(g[2], ["2020", "12.5", "300"]);
        assert_eq!(g[3], ["2021", "", "310"]);
    }
    #[test]
    fn references_are_recognised_and_found() {
        let t = page(&[(0.0, 0.0, 0, "as shown [3, 12] by Smith and Jones (2019) in Figure 2.1 and (Bown, 2020; Müller, 2021)."), (0.0, 20.0, 0, "Figure 2.1 shows it (see p. 4)")]);
        let s: String = t.ch.iter().map(|c| c.c).collect();
        let i = |x: &str| s[..s.find(x).unwrap()].chars().count();
        assert_eq!(ref_at(&t, i("12]")).unwrap().0, Ref::Number(12));
        assert_eq!(ref_at(&t, i("2019")).unwrap().0, Ref::Author("Smith".into(), "2019".into()));
        assert_eq!(ref_at(&t, i("Figure")).unwrap().0, Ref::Item("figure", "2.1".into()));
        assert_eq!(ref_at(&t, i("2.1")).unwrap().0, Ref::Item("figure", "2.1".into()));
        assert_eq!(ref_at(&t, i("Müller")).unwrap().0, Ref::Author("Müller".into(), "2021".into()));
        assert_eq!(ref_at(&t, i("shown")), None);
        assert_eq!(ref_at(&t, i("see")), None);
        assert!(locate(&t, &Ref::Item("figure", "2.1".into())).is_none());
        let b = page(&[(0.0, 0.0, 0, "[12] Smith, J. Title. 2019."), (0.0, 20.0, 1, "Muller, K. (2021). Book."), (0.0, 40.0, 2, "Figure 2.1: Exports"), (0.0, 60.0, 3, "7 See the annex.")]);
        assert_eq!(locate(&b, &Ref::Number(12)).unwrap().y, 0.0);
        assert!(locate(&b, &Ref::Number(1)).is_none());
        assert_eq!(locate(&b, &Ref::Author("Müller".into(), "2021".into())).unwrap().y, 20.0);
        assert!(locate(&b, &Ref::Item("figure", "2.1".into())).is_some());
        assert_eq!(locate(&b, &Ref::Foot(7)).unwrap().y, 60.0);
    }
    #[test]
    fn the_pointer_finds_the_nearest_place() {
        let t = page(&[(0.0, 0.0, 0, "abc"), (0.0, 20.0, 0, "def")]);
        assert_eq!(t.caret(-5.0, 5.0), Some(0));
        assert_eq!(t.caret(100.0, 25.0), Some(6));
        assert_eq!(PageText::default().caret(0.0, 0.0), None);
        assert_eq!(language("le prix de la liquéfaction est dans une zone"), "fr");
        assert_eq!(language("the price of gas is high"), "en");
    }
}
