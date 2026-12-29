//! Where pages stand in a window, and the drawn pieces kept for them. All in screen pixels, no Windows calls.
use crate::doc::{tiles, Bits, Key, TILE};
use crate::glass::Rect;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fit { Width, Page, Real(f32) }
#[derive(Clone, Copy, Default, Debug)]
pub struct Ease { pub v: f32, pub to: f32 }
impl Ease {
    pub fn set(&mut self, t: f32) { self.v = t; self.to = t; }
    /// `k` is the part of the way for this frame.
    pub fn step(&mut self, k: f32) -> bool { self.v += (self.to - self.v) * k; if (self.to - self.v).abs() < 0.6 { self.v = self.to; } self.v != self.to }
}

/// `cols`: 1 page, 2 pages, or 3 for two pages with the cover alone.
#[derive(Clone, Debug)]
pub struct View { pub fit: Fit, pub cols: u8, pub rot: u8, pub rtl: bool, pub x: Ease, pub y: Ease, pub rects: Vec<Rect>, pub scale: Vec<f32>, pub total: (f32, f32), pub area: (f32, f32), pub dpi: f32 }
impl View {
    pub fn new(fit: Fit, cols: u8, rtl: bool) -> View { View { fit, cols, rot: 0, rtl, x: Ease::default(), y: Ease::default(), rects: vec![], scale: vec![], total: (0.0, 0.0), area: (1.0, 1.0), dpi: 1.0 } }

    /// Places every page. `dpi` is pixels for each layout unit.
    pub fn lay(&mut self, sizes: &[(f32, f32)], area: (f32, f32), dpi: f32) {
        (self.area, self.dpi) = (area, dpi);
        let (gap, pad) = ((16.0 * dpi).round(), (16.0 * dpi).round());
        let turned = self.rot % 2 == 1;
        let size = |i: usize| if turned { (sizes[i].1, sizes[i].0) } else { sizes[i] };
        let n = sizes.len();
        self.rects = vec![Rect::default(); n];
        self.scale = vec![1.0; n];
        // Rows first, so that pages narrower than the widest one are centred.
        let mut rows: Vec<(usize, usize)> = vec![];
        let mut i = 0;
        while i < n { let k = if self.cols == 1 || self.cols == 3 && i == 0 { 1 } else { 2.min(n - i) }; rows.push((i, i + k)); i += k; }
        let wide = (area.0 - 2.0 * pad).max(40.0);
        let tall = (area.1 - 2.0 * pad).max(40.0);
        // The cover of a book has the size it would have beside another page.
        let spread = if self.cols == 3 { rows.get(1).map(|r| (r.0..r.1).map(|i| size(i).0).sum::<f32>()) } else { None };
        let mut out = vec![];
        let (mut y, mut most) = (pad, 0f32);
        for (a, b) in &rows {
            let gaps = gap * (b - a - 1) as f32;
            let w: f32 = (*a..*b).map(|i| size(i).0).sum();
            let h = (*a..*b).map(|i| size(i).1).fold(1.0, f32::max);
            let (gw, ww) = match spread { Some(s) if *a == 0 => (gap, w.max(s)), _ => (gaps, w) };
            let k = match self.fit { Fit::Width => (wide - gw) / ww, Fit::Page => ((wide - gw) / ww).min(tall / h), Fit::Real(z) => z * dpi * 96.0 / 72.0 }.clamp(0.02, 64.0);
            // The scale that a tile carries is in thousandths.
            let k = ((k * 1000.0).round() / 1000.0).max(0.02);
            let row_w = (w * k).round() + gaps;
            let row_h = (h * k).round();
            out.push((*a, *b, y, row_w, row_h, k));
            most = most.max(row_w);
            y += row_h + gap;
        }
        self.total = (most + 2.0 * pad, y - gap + pad);
        let full = self.total.0.max(area.0);
        for (a, b, y, row_w, row_h, k) in out {
            let mut x = ((full - row_w) / 2.0).round();
            let order: Vec<usize> = if self.rtl { (a..b).rev().collect() } else { (a..b).collect() };
            for i in order {
                let (w, h) = ((size(i).0 * k).round().max(1.0), (size(i).1 * k).round().max(1.0));
                self.rects[i] = Rect::new(x, (y + (row_h - h) / 2.0).round(), w, h);
                self.scale[i] = k;
                x += w + gap;
            }
        }
        self.bound();
    }
    pub fn bound(&mut self) {
        let m = self.most();
        for (e, m) in [(&mut self.x, m.0), (&mut self.y, m.1)] { e.to = e.to.clamp(0.0, m).round(); e.v = e.v.clamp(0.0, m); }
    }
    pub fn most(&self) -> (f32, f32) { ((self.total.0 - self.area.0).max(0.0), (self.total.1 - self.area.1).max(0.0)) }
    /// A short document stands in the middle of the window.
    pub fn off(&self) -> (f32, f32) { (-self.x.v.round(), ((self.area.1 - self.total.1) / 2.0).max(0.0).round() - self.y.v.round()) }
    /// The place of a page relative to the view.
    pub fn at(&self, i: u32) -> Rect { let (o, r) = (self.off(), self.rects[i as usize]); Rect::new(r.x + o.0, r.y + o.1, r.w, r.h) }
    pub fn seen(&self) -> std::ops::Range<u32> {
        let y = -self.off().1;
        let a = self.rects.partition_point(|r| r.bottom() <= y).saturating_sub(1);
        let b = self.rects.iter().skip(a).position(|r| r.y >= y + self.area.1).map_or(self.rects.len(), |i| a + i);
        // Pages in a row may have different heights, so the first one is checked again.
        let a = (a..b).find(|i| self.rects[*i].bottom() > y).unwrap_or(a);
        a as u32..b as u32
    }
    /// The page being read: the first that fills the upper third.
    pub fn now(&self) -> u32 { self.now_at(self.y.to) }
    fn now_at(&self, y: f32) -> u32 { let y = y + (self.area.1 / 3.0).min(self.total.1 / 2.0); self.rects.iter().position(|r| r.bottom() > y).unwrap_or(self.rects.len().saturating_sub(1)) as u32 }

    /// From a point in the view to page points, and back.
    pub fn to_page(&self, i: u32, x: f32, y: f32) -> (f32, f32) {
        let (r, k) = (self.at(i), self.scale[i as usize]);
        let (u, v) = ((x - r.x) / k, (y - r.y) / k);
        let (w, h) = (r.w / k, r.h / k);
        match self.rot % 4 { 0 => (u, v), 1 => (v, w - u), 2 => (w - u, h - v), _ => (h - v, u) }
    }
    pub fn from_page(&self, i: u32, b: &Rect) -> Rect {
        let (r, k) = (self.at(i), self.scale[i as usize]);
        let (w, h) = (r.w / k, r.h / k);
        let q = match self.rot % 4 { 0 => *b, 1 => Rect::new(w - b.bottom(), b.x, b.h, b.w), 2 => Rect::new(w - b.right(), h - b.bottom(), b.w, b.h), _ => Rect::new(b.y, h - b.right(), b.h, b.w) };
        Rect::new(r.x + q.x * k, r.y + q.y * k, q.w * k, q.h * k)
    }
    pub fn nearest(&self, x: f32, y: f32) -> Option<u32> { let far = |i: &u32| { let r = self.at(*i); (r.x - x).max(x - r.right()).max(0.0) + (r.y - y).max(y - r.bottom()).max(0.0) }; self.seen().min_by(|a, b| far(a).total_cmp(&far(b))) }

    /// The place being read, as page and part of its height. It survives a change of size.
    pub fn place(&self) -> (u32, f32) { if self.rects.is_empty() { return (0, 0.0); } let i = self.now(); let r = self.rects[i as usize]; (i, (self.y.to - r.y) / r.h) }
    pub fn restore(&mut self, p: (u32, f32)) { let Some(r) = self.rects.get((p.0 as usize).min(self.rects.len().saturating_sub(1))) else { return }; self.y.set(r.y + p.1 * r.h); self.bound(); self.y.v = self.y.to; }
    /// Brings a height of a page near the top.
    pub fn go(&mut self, page: u32, y: f32, jump: bool) {
        let Some(k) = self.scale.get(page as usize).copied() else { return };
        let off = self.off();
        let r = self.from_page(page, &Rect::new(0.0, y, 1.0, 1.0));
        let top = if y <= 0.0 { self.rects[page as usize].y - 16.0 * self.dpi } else { r.y - off.1 - 48.0 * self.dpi.min(k.max(0.5) * 2.0) };
        self.y.to = top;
        self.bound();
        if jump { self.y.v = self.y.to; }
    }
    /// Shows a box if it is not visible yet.
    pub fn show(&mut self, page: u32, b: &Rect) {
        let r = self.from_page(page, b);
        let (o, a) = (self.off(), self.area);
        if r.y < 24.0 * self.dpi || r.bottom() > a.1 - 24.0 * self.dpi { self.y.to = r.y - o.1 - a.1 * 0.3; }
        if r.x < 0.0 || r.right() > a.0 { self.x.to = r.x - o.0 - a.0 * 0.2; }
        self.bound();
        (self.x.v, self.y.v) = (self.x.to, self.y.to);
    }
    /// The next row of pages, for paging.
    pub fn turn(&mut self, d: i32) {
        let i = self.now() as usize;
        let y = self.rects[i].y;
        let j = if d > 0 { self.rects.iter().skip(i).position(|r| r.y > y + self.rects[i].h * 0.5).map(|k| i + k) } else { (0..i).rev().find(|k| self.rects[*k].y < y - self.rects[*k].h * 0.5) };
        if let Some(j) = j { let first = self.rects[j].y; let j = self.rects.iter().position(|r| (r.y - first).abs() < r.h * 0.5).unwrap_or(j); self.go(j as u32, 0.0, false); }
    }
    /// Keeps the point under the pointer still while the size changes.
    pub fn zoom(&mut self, sizes: &[(f32, f32)], z: f32, at: (f32, f32)) {
        let Some(p) = self.nearest(at.0, at.1) else { return };
        let q = self.to_page(p, at.0, at.1);
        self.fit = Fit::Real(z.clamp(0.08, 24.0));
        self.lay(sizes, self.area, self.dpi);
        let r = self.from_page(p, &Rect::new(q.0, q.1, 0.0, 0.0));
        self.x.to += r.x - at.0;
        self.y.to += r.y - at.1;
        self.bound();
        (self.x.v, self.y.v) = (self.x.to, self.y.to);
    }
    /// 1.0 is the size on paper.
    pub fn percent(&self) -> f32 { self.scale.get(self.now() as usize).map_or(1.0, |k| k * 72.0 / 96.0 / self.dpi) }

    /// The tiles of a page that touch the view, with their places.
    pub fn tiles(&self, i: u32, tone: u8, rev: u32) -> Vec<(Key, Rect)> {
        let r = self.at(i);
        let (nx, ny) = tiles(r.w as i32, r.h as i32);
        let key = |tx, ty| Key { page: i, scale: (self.scale[i as usize] * 1000.0).round() as u32, rot: self.rot % 4, tone, tx, ty, rev };
        if (nx, ny) == (1, 1) { return vec![(key(0, 0), r)]; }
        let t = TILE as f32;
        (0..ny).flat_map(|ty| (0..nx).map(move |tx| (tx, ty))).filter_map(|(tx, ty)| {
            let q = Rect::new(r.x + tx as f32 * t, r.y + ty as f32 * t, t.min(r.w - tx as f32 * t), t.min(r.h - ty as f32 * t));
            (q.right() > 0.0 && q.bottom() > 0.0 && q.x < self.area.0 && q.y < self.area.1).then(|| (key(tx, ty), q))
        }).collect()
    }
}

/// Drawn tiles, the longest unused dropped first.
pub struct Cache<T> { map: HashMap<(u64, Key), (Tile<T>, u64)>, size: usize, pub clock: u64 }
/// The pixels wait in memory until the first drawing moves them to the graphics device.
pub struct Tile<T> { pub w: usize, pub h: usize, pub px: Vec<u32>, pub chip: Option<T> }
const ROOM: usize = 6_000_000; // pixels, 24 MB; what is on screen always stays
impl<T> Default for Cache<T> { fn default() -> Cache<T> { Cache { map: HashMap::new(), size: 0, clock: 0 } } }
impl<T> Cache<T> {
    pub fn get(&mut self, d: u64, k: &Key) -> Option<&mut Tile<T>> { let c = self.clock; self.map.get_mut(&(d, *k)).map(|x| { x.1 = c; &mut x.0 }) }
    pub fn has(&self, d: u64, k: &Key) -> bool { self.map.contains_key(&(d, *k)) }
    /// Any whole picture of the page, to show until the right one is ready.
    pub fn like(&mut self, d: u64, k: &Key) -> Option<&mut Tile<T>> { let k = self.map.iter().filter(|(q, b)| q.0 == d && q.1.page == k.page && q.1.rot == k.rot && q.1.tone == k.tone && (q.1.tx, q.1.ty) == (0, 0) && b.0.w > 0 && tiles((b.0.w as u32 * k.scale / q.1.scale.max(1)) as i32, 1) == (1, 1) && !self.map.contains_key(&(d, Key { tx: 1, ..q.1 })) && !self.map.contains_key(&(d, Key { ty: 1, ..q.1 })) && (b.0.w as i32) != TILE && (b.0.h as i32) != TILE).max_by_key(|(q, _)| (q.1.rev, q.1.scale)).map(|x| x.0.1)?; self.map.get_mut(&(d, k)).map(|x| &mut x.0) }
    pub fn put(&mut self, d: u64, k: Key, b: Bits) {
        // Older pictures of the same place make room at once.
        let old: Vec<_> = self.map.keys().filter(|q| q.0 == d && q.1.page == k.page && q.1.rev < k.rev && q.1.scale == k.scale && (q.1.tx, q.1.ty) == (k.tx, k.ty)).copied().collect();
        for q in old { self.drop_one(&q); }
        self.size += b.w * b.h;
        if let Some(x) = self.map.insert((d, k), (Tile { w: b.w, h: b.h, px: b.px, chip: None }, self.clock)) { self.size -= x.0.w * x.0.h; }
        while self.size > ROOM { let Some(q) = self.map.iter().filter(|x| x.1.1 < self.clock).min_by_key(|x| x.1.1).map(|x| *x.0) else { break }; self.drop_one(&q); }
    }
    fn drop_one(&mut self, q: &(u64, Key)) { if let Some(x) = self.map.remove(q) { self.size -= x.0.w * x.0.h; } }
    /// The graphics device is gone, and its pictures with it.
    pub fn lost(&mut self) { self.map.clear(); self.size = 0; }
    pub fn forget(&mut self, d: u64) { let all: Vec<_> = self.map.keys().filter(|q| q.0 == d).copied().collect(); for q in all { self.drop_one(&q); } }
    /// Keeps only what was on screen last. Called when the window is minimised.
    pub fn trim(&mut self) { let all: Vec<_> = self.map.iter().filter(|x| x.1.1 < self.clock).map(|x| *x.0).collect(); for q in all { self.drop_one(&q); } self.map.shrink_to_fit(); }
}

pub type Clip = (i32, i32, i32, i32);
pub fn clip_of(r: &Rect, w: usize, h: usize) -> Clip { ((r.x as i32).max(0), (r.y as i32).max(0), (r.right() as i32).min(w as i32), (r.bottom() as i32).min(h as i32)) }
pub fn meet(a: Clip, b: Clip) -> Clip { (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3)) }
/// A shadow as see-through pixels: four corners of `n` pixels around one full pixel.
pub fn shadow_corner(n: usize, reach: f32, tint: u32, strength: f32) -> Vec<u32> {
    let m = 2 * n + 1;
    (0..m * m).map(|i| {
        let d = |v: usize| (v as f32 - n as f32).abs();
        let t = (1.0 - d(i % m).hypot(d(i / m)) / reach).max(0.0);
        let a = t * t * strength;
        [16, 8, 0].iter().fold(((a * 255.0) as u32) << 24, |o, s| o | (((tint >> s & 255) as f32 * a) as u32) << s)
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(cols: u8, fit: Fit, n: usize) -> View { let mut v = View::new(fit, cols, false); v.lay(&vec![(600.0, 800.0); n], (1232.0, 900.0), 1.0); v }
    #[test]
    fn a_shadow_fades_from_the_sheet() {
        let p = shadow_corner(4, 4.0, 0x204060, 0.5);
        assert_eq!((p.len(), p[40], p[0]), (81, 0x7f102030, 0));
        assert!(p[36..=40].windows(2).all(|w| w[0] >> 24 < w[1] >> 24));
    }
    #[test]
    fn pages_line_up() {
        let v = view(1, Fit::Width, 5);
        assert!(v.rects.iter().all(|r| r.x == 16.0 && r.w == 1200.0));
        assert!(v.rects.windows(2).all(|w| w[1].y - w[0].bottom() == 16.0));
        let v = view(2, Fit::Page, 5);
        assert_eq!(v.rects[0].y, v.rects[1].y);
        assert_eq!(v.rects[1].x - v.rects[0].right(), 16.0);
        assert!(v.rects[0].h <= 868.0);
        let v = view(3, Fit::Page, 5);
        assert!(v.rects[1].y > v.rects[0].y && v.rects[1].y == v.rects[2].y);
        let mut v = View::new(Fit::Page, 2, true);
        v.lay(&[(600.0, 800.0); 2], (1232.0, 900.0), 1.0);
        assert!(v.rects[0].x > v.rects[1].x, "the first page of an Arabic book stands on the right");
    }
    #[test]
    fn points_go_to_the_page_and_back() {
        for rot in 0..4 {
            let mut v = View::new(Fit::Real(1.3), 1, false);
            v.rot = rot;
            v.lay(&[(600.0, 800.0); 3], (900.0, 700.0), 1.5);
            v.go(1, 200.0, true);
            let b = v.from_page(1, &Rect::new(100.0, 250.0, 40.0, 20.0));
            let (p, q) = (v.to_page(1, b.x, b.y), v.to_page(1, b.right(), b.bottom()));
            let r = Rect::new(p.0.min(q.0), p.1.min(q.1), (p.0 - q.0).abs(), (p.1 - q.1).abs());
            assert!((r.x - 100.0).abs() < 0.6 && (r.y - 250.0).abs() < 0.6 && (r.w - 40.0).abs() < 0.1 && (r.h - 20.0).abs() < 0.1, "{rot} {r:?}");
        }
    }
    #[test]
    fn the_place_survives_a_new_size_and_zoom_stays_under_the_pointer() {
        let mut v = view(1, Fit::Width, 40);
        v.go(20, 300.0, true);
        let p = v.place();
        v.lay(&vec![(600.0, 800.0); 40], (700.0, 500.0), 1.0);
        v.restore(p);
        assert_eq!(v.place().0, p.0);
        let i = v.nearest(300.0, 200.0).unwrap();
        let a = v.to_page(i, 300.0, 200.0);
        v.zoom(&vec![(600.0, 800.0); 40], 3.0, (300.0, 200.0));
        let b = v.to_page(i, 300.0, 200.0);
        assert!((a.0 - b.0).abs() < 1.5 && (a.1 - b.1).abs() < 1.5, "{a:?} {b:?}");
        v.turn(1);
        assert_eq!(v.now(), i + 1);
        v.turn(-1);
        assert_eq!(v.now(), i);
    }
    #[test]
    fn the_cache_keeps_its_size() {
        let mut c = Cache::<()>::default();
        let k = |page| Key { page, scale: 1000, rot: 0, tone: 0, tx: 0, ty: 0, rev: 0 };
        for i in 0..20 { c.clock += 1; c.put(1, k(i), Bits { w: 1000, h: 1000, px: vec![0; 1_000_000] }); }
        assert!(c.size <= ROOM && c.has(1, &k(19)) && !c.has(1, &k(0)));
        assert!(c.like(1, &Key { scale: 1500, ..k(19) }).is_some());
        c.forget(1);
        assert_eq!(c.size, 0);
    }
}
