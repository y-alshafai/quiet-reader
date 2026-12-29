//! Drawing the window. Every size comes from a 4-unit grid. Pages are placed as pixels below the glass controls.
use crate::cite::{self, P};
use crate::doc::{ink_of, Note, STICKY};
use crate::gfx::*;
use crate::glass::{Panel, Rect};
use crate::theme::*;
use crate::ui::*;
use crate::view::*;

const R: f32 = 14.0; // radius of a panel; a control inside with a margin of 4 has 10

impl App {
    /// Draws `part` of the window again, in pixels.
    pub fn paint(&mut self, part: Clip) {
        // A dialog appears in a tenth of a second.
        if self.pop.is_some() && !self.was_pop { self.show = if crate::sys::motion() { 0.0 } else { 1.0 }; self.animate(); }
        self.was_pop = self.pop.is_some();
        self.follow();
        self.want();
        self.hits.borrow_mut().clear();
        self.tip.replace(None);
        self.live.set(self.pop.is_none());
        self.cache.clock += 1;
        let s = self.gfx.s;
        let (w, h) = (((self.size.0 * s).round() as usize).max(1), ((self.size.1 * s).round() as usize).max(1));
        let part = meet(part, (0, 0, w as i32, h as i32));
        let mut panels = vec![];
        if !self.full {
            panels.push(Panel { r: self.tabs_rect(), radius: R, body: self.pal.body });
            panels.push(Panel { r: self.bar_rect(), radius: R, body: self.pal.body });
        }
        if let Some(r) = self.side_rect() { panels.push(Panel { r, radius: R, body: self.pal.body }); }

        // Pages and small pages as pixels, then the ink of marks, results and selections, so that the letters stay sharp.
        let mut inks: Vec<(Rect, Rect, u32, bool)> = vec![];
        struct Put { small: bool, id: u64, r: Rect, clip: Rect, tiles: Vec<(crate::doc::Key, Rect)>, white: u32 }
        let tone = self.tone();
        let mut puts: Vec<Put> = vec![];
        for p in 0..self.panes.len() {
            let Some(d) = self.panes[p].doc.and_then(|i| self.doc(i)).filter(|d| d.ready()) else { continue };
            let (a, v) = (self.area(p), &self.panes[p].v);
            let (ax, ay) = ((a.x * s).round(), (a.y * s).round());
            let clip = Rect::new(ax, ay, v.area.0, v.area.1);
            let white = if d.info.picture { PAPER[0] } else { PAPER[tone as usize] };
            for g in v.seen() {
                let dark = tone >= 2 && !d.info.picture;
                for (bs, light, night) in self.inks(d, g) { for b in flat(&bs) { let r = v.from_page(g, &b); inks.push((Rect::new(r.x + ax, r.y + ay, r.w, r.h), clip, if dark { night } else { light }, dark)); } }
                let mv = |r: Rect| Rect::new(r.x + ax, r.y + ay, r.w, r.h);
                puts.push(Put { small: false, id: d.id, r: mv(v.at(g)), clip, tiles: v.tiles(g, tone, d.rev_of(g)).into_iter().map(|(k, r)| (k, mv(r))).collect(), white });
            }
        }
        if let Some(b) = self.side_body() { for (id, (k, r)) in self.thumbs() { let white = if self.doc(id).is_some_and(|d| d.info.picture) { PAPER[0] } else { PAPER[tone as usize] }; let r = r.scale(s); let r = Rect::new(r.x.round(), r.y.round(), r.w.round(), r.h.round()); puts.push(Put { small: true, id, r, clip: b.scale(s), tiles: vec![(k, r)], white }); } }
        match self.gfx.begin(w, h, &self.pal.look, &panels, self.pal.solid, &self.pal.ramp, part) { Ok(true) => {} Ok(false) => self.dirty(), Err(_) => return self.cache.lost() }
        let (g, cache, strength) = (&self.gfx, &mut self.cache, if self.pal.dark { 0.5 } else { 0.3 });
        for p in &puts {
            g.clip_px(clip_of(&p.clip, w, h));
            g.shade(&p.r, if p.small { s / 2.0 } else { s }, self.pal.shadow, strength);
            if p.tiles.iter().any(|t| !cache.has(p.id, &t.0)) {
                g.paper(&p.r, p.white);
                if let Some(b) = p.tiles.first().and_then(|t| cache.like(p.id, &t.0)) { g.tile(b, &p.r); }
            }
            for (k, r) in &p.tiles { if let Some(b) = cache.get(p.id, k) { g.tile(b, r); } }
            g.unclip();
        }
        for (r, c, colour, dark) in &inks { g.clip_px(clip_of(c, w, h)); g.marker(r, *colour, *dark); g.unclip(); }
        g.controls();

        for p in 0..self.panes.len() { self.draw_pane(p); }
        if self.panes.len() > 1 {
            // The line that shares the room between two views
            let (d, up) = (self.divide(), self.stacked());
            let hot = self.pop.is_none() && self.on_split(self.mouse.0, self.mouse.1);
            let c = if up { Rect::new(d.x + d.w / 2.0 - 24.0, d.y + 2.0, 48.0, 4.0) } else { Rect::new(d.x + 2.0, d.y + d.h / 2.0 - 24.0, 4.0, 48.0) };
            self.gfx.fill(c, 2.0, if hot { self.pal.accent } else { [self.pal.ink2[0], self.pal.ink2[1], self.pal.ink2[2], 0.5] });
        }
        if !self.full { self.draw_tabs(); self.draw_bar(); }
        if self.side_rect().is_some() { self.draw_side(); }
        if self.pop.is_none() { self.draw_selection_bar(); self.draw_peek(); }
        self.draw_tip();
        self.live.set(true);
        self.draw_pop();
        self.draw_toast();
        if self.gfx.end().is_err() { self.cache.lost(); self.dirty(); }
    }
    /// The coloured places of a page: boxes, colour on light paper, colour on dark paper.
    fn inks(&self, d: &Doc, i: u32) -> Vec<(Vec<Rect>, u32, u32)> {
        let mut out = vec![];
        // The marks of a PDF are part of its pages.
        if !d.info.pdf { for n in d.notes.iter().filter(|n| n.page == i && n.style == 0) { let c = ink_of(n.kind); out.push((n.boxes.iter().map(|b| Rect::new(b.0, b.1, b.2, b.3)).collect(), c, c)); } }
        for (k, f) in self.found.iter().enumerate().filter(|(_, f)| f.doc == d.id && f.hit.page == i) { let c = if self.cur == Some(k) { (0xffb84d, 0xff9500) } else { (0xffe97a, 0xffd000) }; out.push((f.hit.boxes.clone(), c.0, c.1)); }
        if let Some((_, bs)) = self.spoken(d.id).filter(|x| x.0 == i) { out.push((bs.to_vec(), 0xb8e6ea, 0x4bbbb3)); }
        if let (Some(sel), Some(t)) = (self.sel.filter(|x| x.doc == d.id), d.pages.get(&i)) {
            let (x, y) = sel.ends();
            if x.0 <= i && i <= y.0 { out.push((t.text.boxes(&((if x.0 == i { x.1 } else { 0 })..(if y.0 == i { y.1 } else { usize::MAX }))), 0xb3d2fb, 0x5fa8ff)); }
        }
        out
    }
    fn on(&self, r: Rect) -> bool { self.live.get() && !self.dragging() && r.has(self.mouse.0, self.mouse.1) }
    fn add(&self, r: Rect, a: Act) { if self.live.get() { self.hits.borrow_mut().push((r, a)); } }

    /// A square icon button.
    fn button(&self, r: Rect, g: char, on: bool, tip: &str, keys: &str, a: Act) {
        if on { self.gfx.fill(r, 10.0, self.pal.fill); } else if self.on(r) { self.gfx.fill(r, 10.0, self.pal.hover); }
        if self.on(r) && !tip.is_empty() { self.tip.replace(Some((r, if keys.is_empty() { tip.into() } else { format!("{tip}   {keys}") }))); }
        self.gfx.icon(g, r, if on { self.pal.on } else { self.pal.ink });
        self.add(r, a);
    }
    fn cmd(&self, r: Rect, on: bool, c: C) { let x = CMDS.iter().find(|x| x.0 == c).expect("every command is listed"); self.button(r, x.1, on, x.2, self.keys_of(c), Act::Cmd(c)); }
    /// The raised glass of a chosen thing.
    fn pill(&self, r: Rect, q: f32) { self.gfx.fill(Rect::new(r.x, r.y + 1.5, r.w, r.h), q, [0.0, 0.05, 0.1, 0.12]); self.gfx.grad(r, q, self.pal.sel_a, self.pal.sel_b); self.gfx.stroke(r, q, self.pal.sel_edge, 1.0); }
    fn field(&self, f: &Field, r: Rect, hint: &str, focus: bool, secret: bool) {
        let g = &self.gfx;
        g.fill(r, 10.0, self.pal.field);
        g.stroke(r, 10.0, if focus { self.pal.accent } else { self.pal.line }, if focus { 2.0 } else { 1.0 });
        let t = if secret { "•".repeat(f.s.chars().count()) } else { f.s.clone() };
        let at = if secret { f.s[..f.at].chars().count() * '•'.len_utf8() } else { f.at };
        let i = Rect::new(r.x + 12.0, r.y, r.w - 24.0, r.h);
        if t.is_empty() { g.text(hint, i, BODY, self.pal.ink2, Al::Left); }
        let Some(l) = g.layout(&t, BODY, 1e5, i.h, Al::Center, 1) else { return };
        let _ = l; // measured below: long text scrolls so that the caret stays in view
        let (all, x) = (g.width(&t, BODY), g.width(&t[..at], BODY));
        let shift = if focus { (x - i.w + 2.0).max(0.0) } else { 0.0 };
        g.clip(Rect::new(i.x - 1.0, i.y, i.w + 2.0, i.h));
        if focus && f.all && !t.is_empty() { g.fill(Rect::new(i.x - 1.0, i.mid() - 11.0, all.min(i.w) + 2.0, 22.0), 4.0, [self.pal.accent[0], self.pal.accent[1], self.pal.accent[2], 0.25]); }
        g.text(&t, Rect::new(i.x - shift, i.y, i.w.max(all + 4.0), i.h), BODY, self.pal.ink, Al::Left);
        if focus && !f.all { let rtl = crate::text::is_rtl(&t); let cx = if rtl { i.x + i.w.max(all + 4.0) - x - shift } else { i.x + x - shift }; g.fill(Rect::new(cx, i.mid() - 9.0, 1.5, 18.0), 0.0, self.pal.accent); }
        g.unclip();
    }
    /// Where the window for writing Chinese, Japanese and others belongs.
    pub fn caret(&self) -> (f32, f32) { match &self.pop { None if self.focus == Focus::Notes => self.side_rect().map_or((0.0, 0.0), |r| (r.x + 24.0 + self.gfx.width(&self.nfind.s, BODY).min(r.w - 80.0), r.y + self.hd() + self.step() + self.btn())), Some(_) => (self.size.0 / 2.0 - 200.0, self.size.1 / 2.0), None => { let r = self.search_rect(); (r.x + 12.0 + self.gfx.width(&self.search.s, BODY).min(r.w - 24.0), r.bottom()) } } }

    // ------------------------------------------------------------ the two rows on top

    fn tabs_rect(&self) -> Rect { let m = self.m(); Rect::new(m, m, self.size.0 - 2.0 * m, self.row()) }
    pub fn bar_rect(&self) -> Rect { let m = self.m(); Rect::new(m, 2.0 * m + self.row(), self.size.0 - 2.0 * m, self.tall()) }
    fn draw_tabs(&self) {
        let g = &self.gfx;
        let (row, h) = (self.tabs_rect(), self.btn());
        self.add(row, Act::Drag);
        for (i, (c, t)) in [('\u{e921}', "Minimise"), (if self.maxed { '\u{e923}' } else { '\u{e922}' }, if self.maxed { "Restore" } else { "Maximise" }), ('\u{e8bb}', "Close")].into_iter().enumerate() {
            let r = Rect::new(row.right() - 4.0 - 40.0 * (3 - i) as f32, row.y + 4.0, 36.0, h);
            if self.on(r) { g.fill(r, 10.0, if i == 2 { hex(0xc42b1c, 1.0) } else { self.pal.hover }); self.tip.replace(Some((r, t.into()))); }
            g.text(&c.to_string(), r, ICON_S, if i == 2 && self.on(r) { [1.0; 4] } else { self.pal.ink }, Al::Center);
            self.add(r, Act::Win(i as u8));
        }
        let room = row.w - 8.0 - 124.0 - 40.0;
        let n = self.docs.len().max(1) as f32;
        let w = ((room - (n - 1.0) * 4.0) / n).min(220.0).floor();
        // Too many tabs: the ones around the open one are shown.
        let fit = if w < 72.0 { ((room + 4.0) / 76.0) as usize } else { self.docs.len() }.max(1);
        let w = if w < 72.0 { 72.0 } else { w };
        let here = self.docs.iter().position(|d| Some(d.id) == self.id()).unwrap_or(0);
        let from = here.saturating_sub(fit / 2).min(self.docs.len().saturating_sub(fit));
        let mut x = row.x + 4.0;
        for d in self.docs.iter().skip(from).take(fit) {
            let r = Rect::new(x, row.y + 4.0, w, h);
            let on = Some(d.id) == self.id();
            if on { self.pill(r, 10.0); } else if self.on(r) { g.fill(r, 10.0, self.pal.hover); }
            if !on && self.panes.iter().any(|p| p.doc == Some(d.id)) { g.stroke(r, 10.0, self.pal.line, 1.0); }
            self.add(r, Act::Tab(d.id));
            let close = Rect::new(r.right() - 28.0, r.y + (h - 24.0) / 2.0, 24.0, 24.0);
            let show = on || self.on(r);
            g.text(d.title(), Rect::new(r.x + 12.0, r.y, r.w - 24.0 - if show || d.dirty { 20.0 } else { 0.0 }, r.h), if on { SMALL_B } else { SMALL }, if on { self.pal.sel_ink } else { self.pal.ink2 }, Al::Left);
            if show && self.on(r) || on && !d.dirty { if self.on(close) { g.fill(close, 6.0, self.pal.hover); } g.text("\u{e8bb}", close, ICON_S, if on { self.pal.sel_ink } else { self.pal.ink2 }, Al::Center); self.add(close, Act::CloseTab(d.id)); }
            else if d.dirty { g.fill(Rect::new(close.x + 8.0, close.y + 8.0, 8.0, 8.0), 4.0, self.pal.accent); self.add(close, Act::CloseTab(d.id)); }
            if self.on(r) && g.width(d.title(), SMALL) > r.w - 40.0 { self.tip.replace(Some((r, d.title().into()))); }
            x += w + 4.0;
        }
        self.button(Rect::new(x, row.y + 4.0, h, h), '\u{e710}', false, "Open a document", "Ctrl+O", Act::Cmd(C::Open));
    }
    fn search_rect(&self) -> Rect { let b = self.bar_rect(); let w = if b.w < 760.0 { 140.0 } else { 240.0 }; let (h, p) = (self.btn(), (b.h - self.btn()) / 2.0); Rect::new(b.right() - p - 3.0 * (h + 4.0) - 4.0 - w, b.y + p, w, h) }
    fn draw_bar(&self) {
        let g = &self.gfx;
        let b = self.bar_rect();
        let h = self.btn();
        let (pad, step) = ((b.h - h) / 2.0, h + 4.0);
        let at = |x: f32| Rect::new(x, b.y + pad, h, h);
        let sep = |x: f32| g.fill(Rect::new(x, b.y + pad + 6.0, 1.0, h - 12.0), 0.0, self.pal.line);
        let mut x = b.x + pad;
        let side = self.set.side;
        self.button(at(x), '\u{e8a0}', side.is_some(), if side.is_some() { "Hide the side panel" } else { "Contents, pages, notes, results, history" }, "", match side { Some(n) => Act::Cmd([C::Contents, C::Thumbs, C::Notes, C::Results, C::History][n.min(4) as usize]), None => Act::Side(0) });
        x += step + 4.0;
        // What does not fit is left out from the end; every command stays in the list behind the last button.
        let end = self.search_rect().x - 8.0;
        let Some(d) = self.here() else { return self.draw_bar_end() };
        let (v, n) = (self.v(), d.info.sizes.len());
        sep(x - 4.0);
        self.cmd(at(x), false, C::Prev);
        let page = Rect::new(x + step, b.y + pad, 48.0, h);
        if self.focus == Focus::PageNo { self.field(&self.pageno, page, "", true, false); } else { g.fill(page, 10.0, self.pal.field); g.stroke(page, 10.0, self.pal.line, 1.0); g.text(&if v.rects.is_empty() { String::new() } else { d.label(v.now()) }, page, BODY, self.pal.ink, Al::Center); self.add(page, Act::PageNo); if self.on(page) { self.tip.replace(Some((page, "Go to a page   Ctrl+G".into()))); } }
        let of = if d.info.labels.is_empty() { format!("of {n}") } else { format!("({} of {n})", v.now() + 1) };
        let ow = g.width(&of, SMALL);
        g.text(&of, Rect::new(page.right() + 8.0, b.y + pad, ow + 2.0, h), SMALL, self.pal.ink2, Al::Left);
        x = (page.right() + 8.0 + ow + 8.0).ceil();
        self.cmd(at(x), false, C::Next);
        x += step + 8.0;
        if x + 2.0 * h + 48.0 < end {
            sep(x - 6.0);
            self.cmd(at(x), false, C::Out);
            let z = if d.info.reflow { format!("{}", EM[self.set.get(O::Size) as usize]) } else { format!("{:.0} %", v.percent() * 100.0) };
            g.text(&z, Rect::new(x + h, b.y + pad, 48.0, h), SMALL, self.pal.ink2, Al::Center);
            self.cmd(at(x + h + 48.0), false, C::In);
            x += 2.0 * h + 60.0;
        }
        // The buttons that the user chose. A line parts those for the size and the pages from the others.
        let view = |c: C| matches!(c, C::Width | C::Page | C::Real | C::One | C::Two | C::Book);
        let mut last = None;
        for c in self.tools.iter().copied().filter(|c| !(d.info.reflow && matches!(c, C::Width | C::Page | C::Real | C::Two | C::Book))) {
            if last.is_some_and(|l| l != view(c)) { x += 8.0; }
            if x + h >= end { break; }
            if last != Some(view(c)) { sep(x - 6.0); }
            last = Some(view(c));
            let on = match c { C::Width => v.fit == Fit::Width, C::Page => v.fit == Fit::Page, C::One => v.cols == 1, C::Two => v.cols == 2, C::Book => v.cols == 3, C::Marker => self.marker, C::Area => self.area_mode, C::Read => self.is_reading(), C::Views => self.panes.len() > 1, C::Link => self.link, C::Glide => self.glide, C::Ruler => self.set.get(O::Ruler) == 1, C::Bookmark => self.bookmarks().iter().any(|m| m.0 == v.now()), _ => false };
            self.cmd(at(x), on, c);
            x += step;
        }
        self.draw_bar_end();
    }
    fn draw_bar_end(&self) {
        let r = self.search_rect();
        self.field(&self.search, r, "Search", self.focus == Focus::Search, false);
        if self.focus != Focus::Search { self.add(r, Act::Field); if self.on(r) { self.tip.replace(Some((r, "Search   Ctrl+F".into()))); } } else { self.add(r, Act::Field); }
        let mut x = r.right() + 8.0;
        for c in [C::Paper, C::Settings, C::Palette] {
            let q = Rect::new(x, r.y, r.h, r.h);
            if c == C::Palette { self.button(q, '\u{e712}', false, "All commands", "Ctrl+K", Act::Cmd(c)); } else { self.cmd(q, false, c); }
            x += r.h + 4.0;
        }
    }

    // ------------------------------------------------------------ pages

    fn draw_pane(&self, p: usize) {
        let g = &self.gfx;
        let a = self.area(p);
        let Some(d) = self.panes[p].doc.and_then(|i| self.doc(i)) else { return self.draw_home(a) };
        if !d.ready() {
            let (t, n) = match &d.state { State::Failed(x) => (format!("{} cannot be opened", d.name), x.clone()), State::Locked => (d.name.clone(), "Waiting for the password".into()), _ => (d.name.clone(), "Opening…".into()) };
            let c = Rect::new(a.x + 32.0, a.mid() - 40.0, a.w - 64.0, 32.0);
            g.text(&t, c, TITLE, self.pal.ink, Al::Center);
            if let Some(l) = g.layout(&n, BODY, c.w.min(480.0), 200.0, Al::Center, 0) { g.draw(&l, a.x + (a.w - c.w.min(480.0)) / 2.0, c.bottom() + 8.0, self.pal.ink2); }
            if matches!(d.state, State::Failed(_)) { self.dialog_button(Rect::new((a.x + (a.w - 200.0) / 2.0).round(), c.bottom() + 88.0, 200.0, 40.0), "Open in another app", true, Act::Cmd(C::OpenAs)); }
            return;
        }
        let v = &self.panes[p].v;
        let s = g.s;
        g.clip(a);
        let to = |i: u32, b: &Rect| { let r = v.from_page(i, b); Rect::new(r.x / s + a.x, r.y / s + a.y, r.w / s, r.h / s) };
        let dark = self.tone() >= 2 && !d.info.picture;
        for i in v.seen() {
            // The marks of a PDF are part of its pages. Elsewhere lines are drawn here.
            if !d.info.pdf { for n in d.notes.iter().filter(|n| n.page == i && (1..STICKY).contains(&n.style)) { for b in &n.boxes { let q = to(i, &Rect::new(b.0, b.1, b.2, b.3)); let c = ink_of(n.kind); g.fill(Rect::new(q.x, if n.style == 3 { q.mid() - 1.0 } else { q.bottom() - 2.0 }, q.w, 2.0), 1.0, hex(if dark { c } else { strong(c) }, 1.0)); } } }
            if !d.info.pdf { for n in d.notes.iter().filter(|n| n.page == i && n.style == STICKY) { if let Some(b) = n.places().first() {
                let q = to(i, b);
                g.fill(q, 3.0, hex(ink_of(n.kind), 1.0));
                g.stroke(q, 3.0, [0.0, 0.0, 0.0, 0.6], 1.0);
                for k in 1..4 { g.fill(Rect::new(q.x + q.w * 0.25, q.y + q.h * 0.25 * k as f32 - 0.5, q.w * 0.5, 1.0), 0.0, [0.0, 0.0, 0.0, 0.8]); }
            } } }
            for n in d.notes.iter().filter(|n| n.page == i && d.picks.contains(&n.id) && self.grip != Some(n.id)) {
                let blue = hex(if dark { 0x8fc4ff } else { 0x1f62b8 }, 1.0);
                for b in &n.places() { g.stroke(to(i, b).inset(-2.0), 4.0, blue, 1.5); }
                // Both ends of a single mark can be pulled.
                if p != self.act || d.picks.len() > 1 || n.style == STICKY { continue; }
                let (Some(a), Some(b)) = (n.boxes.first(), n.boxes.last()) else { continue };
                let rtl = crate::text::is_rtl(&n.quote);
                for (end, b, right) in [(false, a, rtl), (true, b, !rtl)] {
                    let q = to(i, &Rect::new(b.0, b.1, b.2, b.3));
                    let x = if right { q.right() + 2.0 } else { q.x - 2.0 };
                    g.fill(Rect::new(x - 1.5, q.y - 2.0, 3.0, q.h + 4.0), 1.5, blue);
                    let c = Rect::new(x - 5.0, if end { q.bottom() } else { q.y - 10.0 }, 10.0, 10.0);
                    g.fill(c, 5.0, blue);
                    self.add(Rect::new(x - 8.0, q.y - 10.0, 16.0, q.h + 20.0), Act::Grip(end));
                }
            }
            // A written note shows a small sign at its mark.
            for n in d.notes.iter().filter(|n| n.page == i && !n.text.is_empty() && n.style != STICKY) { if let Some(b) = n.boxes.first() { let r = to(i, &Rect::new(b.0 + b.2, b.1, 0.0, 0.0)); let q = Rect::new(r.x - 4.0, r.y - 8.0, 16.0, 16.0); g.fill(q, 8.0, self.pal.fill); g.text("\u{e70b}", q, Font(Face::Icon, 80, 400), self.pal.on, Al::Center); } }
            if let Some(f) = self.cur.and_then(|k| self.found.get(k)).filter(|f| f.doc == d.id && f.hit.page == i) { for b in &f.hit.boxes { g.stroke(to(i, b).inset(-2.0), 4.0, hex(if dark { 0xffc26b } else { 0xb35c00 }, 1.0), 2.0); } }
            if let Some((q, m, r)) = self.mark && q == p && m == i { let r = to(i, &r); g.fill(r, 3.0, hex(0x2f7fe0, 0.12)); g.stroke(r, 3.0, hex(if dark { 0x8fc4ff } else { 0x1f62b8 }, 1.0), 2.0); }
        }
        if p == self.act && !self.bookmarks().is_empty() {
            let marks = self.bookmarks();
            for i in v.seen().filter(|i| marks.iter().any(|m| m.0 == *i)) { let q = v.at(i); g.icon('\u{e735}', Rect::new(q.right() / s + a.x - 40.0, q.y / s + a.y, 32.0, 32.0), hex(if dark { 0xffc26b } else { 0xb35c00 }, 1.0)); }
        }
        // The reading line leaves about three lines clear and dims the rest.
        if self.set.get(O::Ruler) == 1 && a.has(self.mouse.0, self.mouse.1) && self.hits.borrow().iter().all(|h| !h.0.has(self.mouse.0, self.mouse.1)) {
            let half = if d.info.reflow { EM[self.set.get(O::Size) as usize] * 2.4 } else { (18.0 * v.percent()).clamp(20.0, 64.0) * 1.6 };
            let (y0, y1) = ((self.mouse.1 - half).max(a.y), (self.mouse.1 + half).min(a.bottom()));
            let shade = if dark { [0.0, 0.0, 0.0, 0.62] } else { [0.93, 0.94, 0.95, 0.78] };
            for i in v.seen() {
                let q = v.at(i);
                let (x, w) = ((q.x / s).max(0.0) + a.x, (q.right() / s).min(a.w) - (q.x / s).max(0.0));
                let (top, end) = ((q.y / s + a.y).max(a.y), (q.bottom() / s + a.y).min(a.bottom()));
                if y0 > top { g.fill(Rect::new(x, top, w, y0.min(end) - top), 0.0, shade); }
                if y1 < end { g.fill(Rect::new(x, y1.max(top), w, end - y1.max(top)), 0.0, shade); }
            }
        }
        if let Some((t, h)) = self.bar(p) {
            let hot = self.on(t);
            g.fill(h, 4.0, [self.pal.ink2[0], self.pal.ink2[1], self.pal.ink2[2], if hot { 0.8 } else { 0.45 }]);
            self.add(t, Act::Scroll);
        }
        // The active one of two views has a line on top.
        if self.panes.len() > 1 && self.act == p { g.fill(Rect::new(a.x + 16.0, a.y, a.w - 32.0, 2.0), 1.0, self.pal.accent); }
        if let Some((n, t)) = d.progress { let m = format!("Recognising text: {n} of {t}"); let w = g.width(&m, SMALL) + 32.0; let r = Rect::new((a.x + (a.w - w) / 2.0).round(), a.bottom() - 48.0, w, 32.0); self.panel(r, 10.0); g.text(&m, r, SMALL, self.pal.ink, Al::Center); }
        g.unclip();
    }
    fn draw_home(&self, a: Rect) {
        let g = &self.gfx;
        let list: Vec<(usize, &Seen)> = if self.set.get(O::Recent) == 1 { self.set.history.iter().enumerate().take(((a.h - 320.0) / 40.0).clamp(0.0, 8.0) as usize).collect() } else { vec![] };
        let h = 184.0 + if list.is_empty() { 0.0 } else { 24.0 + 40.0 * list.len() as f32 };
        let w = (a.w - 32.0).min(520.0);
        let r = Rect::new((a.x + (a.w - w) / 2.0).round(), (a.y + (a.h - h) / 2.0).max(a.y + 8.0).round(), w, h);
        self.panel(r, 20.0);
        g.text("Open a document", Rect::new(r.x + 24.0, r.y + 24.0, w - 48.0, 28.0), TITLE, self.pal.ink, Al::Center);
        if let Some(l) = g.layout("PDF, e-books, comics, DjVu, Office, text and pictures. You can also drop files on this window.", BODY, w - 64.0, 48.0, Al::Center, 0) { g.draw(&l, r.x + 32.0, r.y + 60.0, self.pal.ink2); }
        self.dialog_button(Rect::new(r.x + (w - 160.0) / 2.0, r.y + 120.0, 160.0, 40.0), "Choose a file", true, Act::Cmd(C::Open));
        for (k, (i, p)) in list.into_iter().enumerate() {
            let q = Rect::new(r.x + 16.0, r.y + 192.0 + 40.0 * k as f32, w - 32.0, 36.0);
            if self.on(q) { g.fill(q, 10.0, self.pal.hover); }
            let part = format!("{} %", p.page * 100 / p.pages.max(1));
            g.icon('\u{e81c}', Rect::new(q.x + 4.0, q.y, 32.0, 36.0), self.pal.ink2);
            g.text(&p.title, Rect::new(q.x + 40.0, q.y, q.w - 108.0, 36.0), BODY, self.pal.ink, Al::Left);
            g.text(&part, Rect::new(q.right() - 60.0, q.y, 48.0, 36.0), SMALL, self.pal.ink2, Al::Right);
            self.add(q, Act::Seen(i));
        }
    }
    /// The small bar above selected text or a chosen area.
    fn draw_selection_bar(&self) {
        let g = &self.gfx;
        let idle = self.sel.is_none() && self.mark.is_none() && self.pop.is_none();
        let picks = self.picked();
        let wide = self.pens().len() as f32 * 36.0 + 17.0;
        // The highlighter, and several marks at once, have their bar at the top of the page.
        if (self.marker && picks.is_empty() && self.mark.is_none() && (idle || self.dragging())) || (picks.len() > 1 && idle) {
            let w = wide + if picks.is_empty() { 72.0 } else { tools(&picks) };
            let head = if picks.is_empty() || self.size.0 < w + 88.0 { 0.0 } else { 72.0 };
            let (a, w) = (self.area(self.act), w + head);
            let bar = Rect::new((a.x + (a.w - w) / 2.0).clamp(8.0, (self.size.0 - w - 8.0).max(8.0)).round(), a.y + 12.0, w, 44.0);
            self.panel(bar, R);
            self.add(bar, Act::Block);
            if picks.is_empty() {
                let x = self.draw_pens(bar.x, bar.y, Some(self.pen()), "", Act::PenNow);
                let line = self.set.get(O::Style) == 1;
                self.button(Rect::new(x, bar.y + 6.0, 32.0, 32.0), '\u{e8dc}', line, if line { "Highlight instead" } else { "Underline instead" }, "", Act::StyleNow);
                self.button(Rect::new(x + 36.0, bar.y + 6.0, 32.0, 32.0), '\u{e711}', false, "Put the highlighter away", "Esc", Act::Cmd(C::Marker));
            } else {
                if head > 0.0 { g.text(&format!("{} marks", picks.len()), Rect::new(bar.x + 14.0, bar.y, 64.0, 44.0), SMALL_B, self.pal.ink, Al::Left); }
                self.draw_mark_tools(bar.x + head, bar.y, &picks);
            }
            return;
        }
        if self.dragging() { return; }
        let top = |p: usize, i: u32, b: &Rect| { let (v, a, s) = (&self.panes[p].v, self.area(p), g.s); let r = v.from_page(i, b); let r = Rect::new(r.x / s + a.x, r.y / s + a.y, r.w / s, r.h / s); (a, r) };
        let (a, r, w) = if let Some(m) = self.mark { let (a, r) = top(m.0, m.1, &m.2); (a, r, 3.0 * 116.0 + 8.0) } else if let Some(s) = self.sel {
            let (x, y) = s.ends();
            let Some(d) = self.doc(s.doc) else { return };
            let v = &self.panes[s.pane.min(self.panes.len() - 1)].v;
            // The first line of the selection that can be seen.
            let Some((i, b)) = v.seen().filter(|i| x.0 <= *i && *i <= y.0).find_map(|i| { let t = d.pages.get(&i)?; let r = (if x.0 == i { x.1 } else { 0 })..(if y.0 == i { y.1 } else { usize::MAX }); t.text.boxes(&r).into_iter().find(|b| { let (a, q) = top(s.pane, i, b); q.bottom() > a.y }).map(|b| (i, b)) }) else { return };
            let (a, r) = top(s.pane, i, &b);
            (a, r, wide + 5.0 * 36.0)
        } else if let [n] = picks[..] {
            let (p, a) = (self.act, self.area(self.act));
            let v = &self.panes[p].v;
            // The first line of the mark that can be seen.
            let Some(r) = v.seen().filter(|i| *i == n.page).find_map(|i| n.places().iter().map(|b| top(p, i, b).1).find(|r| r.bottom() > a.y && r.y < a.bottom())) else { return };
            (a, r, wide + tools(&picks))
        } else { return };
        let x = (r.x + r.w / 2.0 - w / 2.0).clamp(a.x + 8.0, (a.right() - w - 20.0).max(a.x + 8.0)).min(self.size.0 - w - 8.0).max(8.0).round();
        let y = if r.y - 52.0 > a.y { r.y - 52.0 } else { (r.bottom() + 12.0).min(a.bottom() - 52.0) }.round();
        let bar = Rect::new(x, y, w, 44.0);
        self.panel(bar, R);
        self.add(bar, Act::Block);
        if self.mark.is_some() {
            for (i, (c, t)) in [('\u{e80a}', "Table"), ('\u{e8c8}', "Text"), ('\u{e8b9}', "Picture")].into_iter().enumerate() {
                let q = Rect::new(x + 6.0 + 116.0 * i as f32, y + 6.0, 112.0, 32.0);
                if self.on(q) { g.fill(q, 10.0, self.pal.hover); }
                g.icon(c, Rect::new(q.x + 8.0, q.y, 24.0, 32.0), self.pal.ink);
                g.text(t, Rect::new(q.x + 40.0, q.y, 68.0, 32.0), BODY, self.pal.ink, Al::Left);
                self.add(q, Act::Area(i as u8));
            }
            return;
        }
        if self.sel.is_none() { return self.draw_mark_tools(x, y, &picks); }
        let x = self.draw_pens(x, y, None, "", Act::Kind);
        let line = self.set.get(O::Style) == 1;
        self.button(Rect::new(x, y + 6.0, 32.0, 32.0), '\u{e8dc}', line, if line { "Highlight instead" } else { "Underline instead" }, "", Act::StyleNow);
        self.button(Rect::new(x + 36.0, y + 6.0, 32.0, 32.0), '\u{e70f}', false, "Mark and write a note", "", Act::NewNote);
        self.cmd(Rect::new(x + 72.0, y + 6.0, 32.0, 32.0), false, C::Copy);
        self.cmd(Rect::new(x + 108.0, y + 6.0, 32.0, 32.0), false, C::CopyRef);
        self.button(Rect::new(x + 144.0, y + 6.0, 32.0, 32.0), '\u{e767}', false, "Read from here", "", Act::ReadFrom);
    }
    /// The colours in a row, with a ring around the one in use. Gives the place after them.
    fn draw_pens(&self, x: f32, y: f32, now: Option<u8>, verb: &str, act: fn(u8) -> Act) -> f32 {
        let g = &self.gfx;
        let pens = self.pens();
        for (k, (id, pen)) in pens.iter().enumerate() {
            let q = Rect::new(x + 6.0 + 36.0 * k as f32, y + 6.0, 32.0, 32.0);
            if self.on(q) { g.fill(q, 10.0, self.pal.hover); self.tip.replace(Some((q, format!("{verb}{}   {}   Right-click to change", pen.name, k + 1)))); }
            let c = q.inset(6.0);
            g.fill(c, 10.0, hex(pen.colour, 1.0));
            g.stroke(c, 10.0, [0.0, 0.0, 0.0, 0.45], 1.0);
            if now == Some(*id) { g.stroke(q.inset(2.0), 14.0, self.pal.ink, 2.0); }
            g.text(&(k + 1).to_string(), c, SMALL_B, hex(0x111111, 1.0), Al::Center);
            self.add(q, act(*id));
        }
        let x = x + 6.0 + 36.0 * pens.len() as f32 + 5.0;
        g.fill(Rect::new(x - 4.0, y + 12.0, 1.0, 20.0), 0.0, self.pal.line);
        x
    }
    /// What can be done with the marks that are chosen.
    fn draw_mark_tools(&self, x: f32, y: f32, l: &[&Note]) {
        let k = l[0].kind;
        let mut x = self.draw_pens(x, y, l.iter().all(|n| n.kind == k).then_some(k), "Change to: ", Act::Recolour);
        let line = l.iter().all(|n| n.style == 1);
        let mut put = |c: char, t: &str, keys: &str, a: Act| { self.button(Rect::new(x, y + 6.0, 32.0, 32.0), c, false, t, keys, a); x += 36.0; };
        if l.iter().any(|n| n.style != STICKY) { put(if line { '\u{e7e6}' } else { '\u{e8dc}' }, if line { "Highlight instead" } else { "Underline instead" }, "", Act::Restyle); }
        put('\u{e8ec}', "Tags", "", Act::TagEdit);
        if let [n] = l { put('\u{e70f}', if n.text.is_empty() { "Write a note" } else { "Change the note" }, "Enter", Act::NoteEdit(n.id)); }
        put('\u{e9b1}', "Copy with its reference", self.keys_of(C::CopyRef), Act::MarksCopy);
        put('\u{e74d}', if l.len() == 1 { "Delete the mark" } else { "Delete the marks" }, "Del", Act::MarksGone);
    }
    fn draw_peek(&self) {
        let Some(p) = &self.peek else { return };
        let Some(r) = self.peek_rect(p) else { return };
        self.panel(r, R);
        let i = r.inset(12.0);
        if let Some(b) = &p.img { self.gfx.bits(b, i); self.gfx.stroke(i.inset(-1.0), 3.0, self.pal.line, 1.0); self.add(r, Act::Peek); }
        else if let Some(t) = &p.text && let Some(l) = self.gfx.layout(t, BODY, i.w + 1.0, i.h, Al::Left, 0) { self.gfx.clip(i); self.gfx.draw(&l, i.x, i.y, self.pal.ink); self.gfx.unclip(); }
    }

    // ------------------------------------------------------------ side panel

    fn draw_side(&self) {
        let g = &self.gfx;
        let Some(r) = self.side_rect() else { return };
        let Some(b) = self.side_body() else { return };
        let n = self.set.side.unwrap_or(0);
        let (hd, bh, line, card, o) = (self.hd(), self.btn(), self.line(), self.card(), self.dim(4.0, 0.0));
        let row2 = hd + self.step();
        let w = ((r.w - 16.0 - 16.0) / 5.0).floor();
        for (i, (c, t, k)) in [('\u{e8fd}', "Contents and bookmarks", C::Contents), ('\u{e8a9}', "Small pages", C::Thumbs), ('\u{e70b}', "Notes and marks", C::Notes), ('\u{e721}', "Search results", C::Results), ('\u{e81c}', "History", C::History)].into_iter().enumerate() {
            let k = self.keys_of(k);
            let q = Rect::new(r.x + 8.0 + (w + 4.0) * i as f32, r.y + self.m(), w, self.dim(28.0, 36.0));
            if i as u8 == n { self.pill(q, 10.0); g.icon(c, q, self.pal.sel_ink); self.add(q, Act::Side(i as u8)); if self.on(q) { self.tip.replace(Some((q, t.into()))); } } else { self.button(q, c, false, t, k, Act::Side(i as u8)); }
        }
        let empty = |t: &str| { if let Some(l) = g.layout(t, BODY, b.w - 16.0, 200.0, Al::Center, 0) { g.draw(&l, b.x + 8.0, b.y + 48.0, self.pal.ink2); } };
        let seen = |y: f32, h: f32| y + h > b.y && y < b.bottom();
        match n {
            0 => {
                let Some(d) = self.here() else { return empty("Open a document to see its contents.") };
                let (marks, top) = (self.bookmarks(), self.marks_h());
                self.side_h.set(top + d.info.outline.len() as f32 * line);
                if d.info.outline.is_empty() && marks.is_empty() { return empty("This document has no table of contents. Ctrl+D bookmarks a page, and it appears here."); }
                let here = self.heading();
                g.clip(b);
                for (i, (page, name)) in marks.iter().enumerate() {
                    let q = Rect::new(b.x, b.y + i as f32 * line - self.side_y.v, b.w, line);
                    if !seen(q.y, q.h) { continue; }
                    let hot = self.on(q) && b.has(self.mouse.0, self.mouse.1);
                    if hot { g.fill(q.inset(1.0), 9.0, self.pal.hover); }
                    self.add_in(q, &b, Act::Bm(i));
                    g.icon('\u{e735}', Rect::new(q.x + 4.0, q.y, 24.0, line), self.pal.accent);
                    g.text(name, Rect::new(q.x + 32.0, q.y, q.w - 80.0, line), SMALL, self.pal.ink, Al::Left);
                    let x = Rect::new(q.right() - 32.0, q.y + (line - 24.0) / 2.0, 24.0, 24.0);
                    if hot { self.small_x(x, &b, "Remove the bookmark", Act::BmGone(i)); } else { g.text(&d.label(*page), Rect::new(q.right() - 48.0, q.y, 40.0, line), SMALL, self.pal.ink2, Al::Right); }
                }
                if top > 0.0 && !d.info.outline.is_empty() { g.fill(Rect::new(b.x + 8.0, b.y + top - 6.0 - self.side_y.v, b.w - 16.0, 1.0), 0.0, self.pal.line); }
                for (i, h) in d.info.outline.iter().enumerate() {
                    let q = Rect::new(b.x, b.y + top + i as f32 * line - self.side_y.v, b.w, line);
                    if !seen(q.y, q.h) { continue; }
                    if here == Some(i) { self.pill(q.inset(1.0), 9.0); } else if self.on(q) && b.has(self.mouse.0, self.mouse.1) { g.fill(q.inset(1.0), 9.0, self.pal.hover); }
                    let c = if here == Some(i) { self.pal.sel_ink } else if h.depth == 0 { self.pal.ink } else { self.pal.ink2 };
                    let l = d.label(h.page);
                    let lw = g.width(&l, SMALL) + 4.0;
                    let dx = 8.0 + 12.0 * h.depth.min(6) as f32;
                    g.text(&h.title, Rect::new(q.x + dx, q.y, q.w - dx - lw - 16.0, q.h), if h.depth == 0 { SMALL_B } else { SMALL }, c, Al::Left);
                    g.text(&l, Rect::new(q.right() - lw - 8.0, q.y, lw, q.h), SMALL, c, Al::Right);
                    self.add_in(q, &b, Act::Head(i));
                }
                g.unclip();
            }
            1 => {
                let Some(d) = self.here() else { return empty("Open a document to see its pages.") };
                let row = self.thumb_size(&b).1 + 32.0;
                self.side_h.set(d.info.sizes.len().div_ceil(2) as f32 * row + 8.0);
                let now = self.v().now();
                g.clip(b);
                for (_, (k, q)) in self.thumbs() {
                    if !seen(q.y - 8.0, q.h + 32.0) { continue; }
                    if k.page == now { g.stroke(q.inset(-3.0), 5.0, self.pal.accent, 2.0); } else if self.on(q) { g.stroke(q.inset(-2.0), 4.0, self.pal.line, 2.0); }
                    g.text(&d.label(k.page), Rect::new(q.x - 8.0, q.bottom() + 4.0, q.w + 16.0, 20.0), if k.page == now { SMALL_B } else { SMALL }, if k.page == now { self.pal.accent } else { self.pal.ink2 }, Al::Center);
                    self.add_in(q, &b, Act::Thumb(k.page));
                }
                g.unclip();
            }
            2 => {
                // The colours filter the list. Their names appear under the pointer and in every line.
                let pens = self.pens();
                let step = ((b.w - 40.0) / pens.len() as f32).floor().min(36.0);
                for (i, (k, pen)) in pens.iter().enumerate() {
                    let (k, q) = (*k, Rect::new(b.x + step * i as f32, r.y + hd, step - 4.0, bh));
                    let on = self.filter == Some(k);
                    if on { self.pill(q, 10.0); } else if self.on(q) { g.fill(q, 10.0, self.pal.hover); }
                    if self.on(q) { self.tip.replace(Some((q, format!("Only: {}   Right-click to change", pen.name)))); }
                    let c = Rect::new(q.x + (q.w - 16.0) / 2.0, q.y + (bh - 16.0) / 2.0, 16.0, 16.0);
                    g.fill(c, 8.0, hex(pen.colour, 1.0));
                    g.stroke(c, 8.0, [0.0, 0.0, 0.0, 0.45], 1.0);
                    self.add(q, Act::Filter(k));
                }
                self.cmd(Rect::new(b.right() - bh, r.y + hd, bh, bh), false, C::ExportDocx);
                let Some(d) = self.here() else { return empty("Open a document to see its notes.") };
                let q = Rect::new(b.x, r.y + row2, b.w - bh - 4.0, bh);
                self.field(&self.nfind, q, "Search in the notes", self.focus == Focus::Notes, false);
                self.add(q, Act::NoteField);
                self.button(Rect::new(b.right() - bh, r.y + row2, bh, bh), '\u{e8ec}', false, "Tags", "", Act::TagList);
                let list = self.shown_notes();
                self.side_h.set(list.len() as f32 * card);
                if list.is_empty() { return empty(if d.notes.is_empty() { "Select some text and press the number of a colour to mark it." } else if self.nfind.s.is_empty() { "There are no marks of this colour." } else { "No mark has these words." }); }
                g.clip(b);
                for (i, n) in list.into_iter().enumerate() {
                    let q = Rect::new(b.x, b.y + i as f32 * card - self.side_y.v, b.w, card - 4.0);
                    if !seen(q.y, q.h) { continue; }
                    let picked = d.picks.contains(&n.id);
                    if picked { self.pill(q, 10.0); } else if self.on(q) { g.fill(q, 10.0, self.pal.hover); }
                    self.add_in(q, &b, Act::Note(n.id));
                    let c = Rect::new(q.x + 8.0, q.y + 12.0 - o, 8.0, q.h - 24.0 + 2.0 * o);
                    g.fill(c, 4.0, hex(n.ink.unwrap_or(ink_of(n.kind)), 1.0));
                    g.stroke(c, 4.0, [0.0, 0.0, 0.0, 0.35], 1.0);
                    g.text(&format!("{}, p. {}", self.kind_name(n.kind), d.label(n.page)), Rect::new(q.x + 28.0, q.y + 8.0 - o, q.w - 64.0, 20.0), SMALL, self.pal.ink2, Al::Left);
                    let alone = n.quote.is_empty();
                    let quote = if alone { &n.text } else { &n.quote }.replace('\n', " ");
                    if n.text.is_empty() || alone { if let Some(l) = g.layout(&quote, SMALL, q.w - 40.0, 36.0, Al::Left, 0) { let k = Rect::new(q.x + 28.0, q.y + 30.0 - o, q.w - 40.0, 34.0); g.clip(k.cut(&b)); g.draw(&l, k.x, k.y, self.pal.ink); g.unclip(); } }
                    else { g.text(&quote, Rect::new(q.x + 28.0, q.y + 28.0 - o, q.w - 40.0, 20.0), SMALL, self.pal.ink, Al::Left); g.text(&n.text, Rect::new(q.x + 28.0, q.y + 48.0 - o, q.w - 40.0, 20.0), SMALL_B, self.pal.ink, Al::Left); }
                    let m = Rect::new(q.right() - 32.0, q.y + 4.0, 28.0, 28.0);
                    if self.on(q) && b.has(self.mouse.0, self.mouse.1) { if self.on(m) { g.fill(m, 8.0, self.pal.hover); } g.icon('\u{e712}', m, self.pal.ink); self.add_in(m, &b, Act::NoteMenu(n.id)); }
                }
                g.unclip();
            }
            4 => {
                let on = self.set.get(O::Recent) == 1;
                g.text("Last opened", Rect::new(b.x + 8.0, r.y + hd, b.w - 48.0, bh), SMALL_B, self.pal.ink, Al::Left);
                if !on {
                    empty("The history is off. Turn it on to find the documents you opened last.");
                    return self.dialog_button(Rect::new((b.x + (b.w - 128.0) / 2.0).round(), b.y + 120.0, 128.0, 40.0), "Turn on", true, Act::Set(O::Recent, 1));
                }
                let rows = self.history_rows();
                if rows.is_empty() { return empty("Documents that you open will appear here."); }
                self.button(Rect::new(b.right() - bh, r.y + hd, bh, bh), '\u{e74d}', false, "Empty the history", "", Act::SeenClear);
                self.side_h.set(rows.iter().map(|r| if r.is_ok() { card } else { 32.0 }).sum());
                let open: Vec<_> = self.docs.iter().map(|d| d.path.to_string_lossy()).collect();
                g.clip(b);
                let mut y = b.y - self.side_y.v;
                for row in rows {
                    let i = match row { Ok(i) => i, Err(day) => { g.text(day, Rect::new(b.x + 8.0, y, b.w - 16.0, 32.0), SMALL_B, self.pal.accent, Al::Left); y += 32.0; continue; } };
                    let q = Rect::new(b.x, y, b.w, card - 4.0);
                    y += card;
                    if !seen(q.y, q.h) { continue; }
                    let h = &self.set.history[i];
                    let hot = self.on(q) && b.has(self.mouse.0, self.mouse.1);
                    if hot { g.fill(q, 10.0, self.pal.hover); }
                    self.add_in(q, &b, Act::Seen(i));
                    if hot { self.tip.replace(Some((q, h.path.clone()))); }
                    let t = q.w - 16.0 - if hot { 28.0 } else { 0.0 };
                    g.text(&h.title, Rect::new(q.x + 8.0, q.y + 6.0 - o, t, 20.0), if open.iter().any(|p| *p == h.path) { SMALL_B } else { SMALL }, self.pal.ink, Al::Left);
                    let kind = std::path::Path::new(&h.path).extension().map_or(String::new(), |x| x.to_string_lossy().to_uppercase());
                    g.text(&format!("{kind}   {} of {}", h.page, h.pages), Rect::new(q.x + 8.0, q.y + 26.0 - o, q.w - 16.0, 18.0), SMALL, self.pal.ink2, Al::Left);
                    // How far it was read
                    let line = Rect::new(q.x + 8.0, q.bottom() - 6.0, q.w - 16.0, 3.0);
                    g.fill(line, 1.5, [self.pal.ink2[0], self.pal.ink2[1], self.pal.ink2[2], 0.22]);
                    g.fill(Rect::new(line.x, line.y, (line.w * h.page as f32 / h.pages.max(1) as f32).clamp(3.0, line.w), 3.0), 1.5, self.pal.accent);
                    if hot { self.small_x(Rect::new(q.right() - 32.0, q.y + 4.0, 24.0, 24.0), &b, "Remove from the history", Act::SeenGone(i)); }
                }
                g.unclip();
            }
            _ => {
                let w = ((b.w - 8.0) / 3.0).floor();
                for (i, t) in ["This one", "All open", "Folder"].into_iter().enumerate() {
                    let q = Rect::new(b.x + (w + 4.0) * i as f32, r.y + hd, w, 28.0);
                    if self.scope == i as u8 { self.pill(q, 9.0); } else if self.on(q) { g.fill(q, 9.0, self.pal.hover); }
                    g.text(t, q, if self.scope == i as u8 { SMALL_B } else { SMALL }, if self.scope == i as u8 { self.pal.sel_ink } else { self.pal.ink2 }, Al::Center);
                    self.add(q, Act::Scope(i as u8));
                }
                let n = self.found.len();
                let what = if self.search.s.is_empty() { "Type in the search field".to_string() } else {
                    let r = if n == 1 { "1 result".to_string() } else { format!("{n} results") };
                    match (self.scope, self.folder_name(), self.looked.1) { (2, Some(f), true) => format!("{r} in {f}, {} files", self.looked.0), (2, Some(f), false) => format!("{r}, searching {f}…"), (_, _, false) if self.here().is_some() => format!("{r}, searching…"), _ => r }
                };
                g.text(&what, Rect::new(b.x + 4.0, r.y + hd + 30.0, b.w - 8.0, 20.0), SMALL, self.pal.ink2, Al::Left);
                self.side_h.set(n as f32 * card);
                g.clip(b);
                let first = (self.side_y.v / card) as usize;
                for (i, f) in self.found.iter().enumerate().skip(first).take((b.h / card) as usize + 2) {
                    let q = Rect::new(b.x, b.y + i as f32 * card - self.side_y.v, b.w, card - 4.0);
                    if self.cur == Some(i) { self.pill(q.inset(1.0), 9.0); } else if self.on(q) && b.has(self.mouse.0, self.mouse.1) { g.fill(q.inset(1.0), 9.0, self.pal.hover); }
                    let page = self.doc(f.doc).map_or((f.hit.page + 1).to_string(), |d| d.label(f.hit.page));
                    let head = if self.scope == 0 { format!("p. {page}") } else { format!("p. {page}, {}", f.name) };
                    g.text(&head, Rect::new(q.x + 8.0, q.y + 6.0 - o, q.w - 16.0, 18.0), SMALL, self.pal.ink2, Al::Left);
                    // The found words stay visible in a narrow panel.
                    let (line, m) = near(&f.hit.line, f.hit.mark, 18);
                    g.marked(&line, Rect::new(q.x + 8.0, q.y + 26.0 - o * 1.25, q.w - 16.0, 20.0), SMALL, self.pal.ink, self.pal.accent, &[m]);
                    self.add_in(q, &b, Act::Hit(i));
                }
                g.unclip();
            }
        }
        if let Some((t, h)) = self.side_bar() { g.fill(h, 3.0, [self.pal.ink2[0], self.pal.ink2[1], self.pal.ink2[2], if self.on(t) { 0.8 } else { 0.4 }]); self.add(t, Act::SideScroll); }
    }
    fn small_x(&self, r: Rect, b: &Rect, tip: &str, a: Act) {
        if self.on(r) { self.gfx.fill(r, 6.0, self.pal.hover); self.tip.replace(Some((r, tip.into()))); }
        self.gfx.text("\u{e8bb}", r, ICON_S, self.pal.ink, Al::Center);
        self.add_in(r, b, a);
    }
    /// A thing that can be scrolled out of its list is only clickable where it is seen.
    fn add_in(&self, r: Rect, b: &Rect, a: Act) { let c = r.cut(b); if c.h > 0.0 { self.add(c, a); } }

    // ------------------------------------------------------------ on top of everything

    fn panel(&self, r: Rect, q: f32) { let g = &self.gfx; g.shadow(r, q, 1.0); g.grad(r, q, self.pal.pop_a, self.pal.pop_b); g.stroke(r, q, self.pal.rim, 1.0); }
    fn dialog_button(&self, r: Rect, t: &str, main: bool, a: Act) {
        let g = &self.gfx;
        if main { g.fill(r, 12.0, self.pal.fill); if self.on(r) { g.fill(r, 12.0, [self.pal.on[0], self.pal.on[1], self.pal.on[2], 0.12]); } } else { self.pill(r, 12.0); }
        g.text(t, r, BOLD, if main { self.pal.on } else { self.pal.sel_ink }, Al::Center);
        self.add(r, a);
    }
    fn draw_tip(&self) {
        if self.pop.is_some() || self.dragging() { return; }
        let t = self.tip.borrow();
        let Some((r, t)) = t.as_ref() else { return };
        let g = &self.gfx;
        let w = (g.width(t, SMALL) + 24.0).min(self.size.0 - 16.0);
        let y = if r.bottom() + 40.0 < self.size.1 { r.bottom() + 8.0 } else { r.y - 36.0 };
        let q = Rect::new((r.x + r.w / 2.0 - w / 2.0).clamp(8.0, (self.size.0 - w - 8.0).max(8.0)).round(), y.round(), w, 28.0);
        self.panel(q, 8.0);
        g.text(t, Rect::new(q.x + 12.0, q.y, q.w - 22.0, q.h), SMALL, self.pal.ink, Al::Left);
    }
    fn draw_toast(&self) {
        let Some(t) = &self.toast else { return };
        let g = &self.gfx;
        let most = (self.size.0 - 48.0).min(560.0);
        let Some(l) = g.layout(t, BODY, most - 48.0, 200.0, Al::Center, 0) else { return };
        let (w, h) = g.size(&l);
        let r = Rect::new(((self.size.0 - w - 48.0) / 2.0).round(), (self.size.1 - h - 24.0 - 24.0).round(), (w + 48.0).ceil(), (h + 24.0).ceil());
        g.shadow(r, 16.0, 1.0);
        g.fill(r, 16.0, self.pal.fill);
        g.draw(&l, r.x + 24.0 - (most - 48.0 - w) / 2.0, r.y + 12.0, self.pal.on);
    }
    pub fn list_rect(&self) -> Rect {
        let Some(Pop::List { title, field, items, at, .. }) = &self.pop else { return Rect::default() };
        let g = &self.gfx;
        let head = if field.is_some() { 64.0 } else if title.is_empty() { 8.0 } else { 48.0 };
        let w = if field.is_some() { 560.0 } else { items.iter().map(|i| 48.0 + g.width(&i.label, BODY) + if i.hint.is_empty() { 0.0 } else { g.width(&i.hint, SMALL) + 24.0 } + 16.0).fold(g.width(title, BOLD) + 48.0, f32::max).clamp(220.0, 440.0) }.min(self.size.0 - 32.0).ceil();
        let h = head + self.list_height() + 8.0;
        match at { Some((x, y)) => Rect::new(x.clamp(8.0, (self.size.0 - w - 8.0).max(8.0)).round(), y.min(self.size.1 - h - 8.0).max(8.0).round(), w, h), None => Rect::new(((self.size.0 - w) / 2.0).round(), if field.is_some() { 96.0f32.min((self.size.1 - h) / 2.0).max(8.0) } else { (self.size.1 - h) / 2.0 }.round(), w, h) }
    }
    fn draw_pop(&self) {
        let g = &self.gfx;
        let Some(pop) = &self.pop else { return };
        if !matches!(pop, Pop::List { at: Some(_), .. }) { g.fill(Rect::new(0.0, 0.0, self.size.0, self.size.1), 0.0, [0.02, 0.06, 0.1, if self.pal.dark { 0.5 } else { 0.28 }]); }
        let soft = self.show < 1.0;
        if soft { let k = 1.0 - (1.0 - self.show).powi(3); g.fade(k, 10.0 * (1.0 - k)); }
        self.draw_dialog(pop);
        if soft { g.unfade(); }
    }
    fn draw_dialog(&self, pop: &Pop) {
        let g = &self.gfx;
        match pop {
            Pop::List { title, field, items, sel, top, .. } => {
                let (r, ih) = (self.list_rect(), self.item_h());
                self.panel(r, 20.0);
                self.add(r, Act::Block);
                let mut y = r.y + 8.0;
                if let Some(f) = field { self.field(f, Rect::new(r.x + 12.0, r.y + 12.0, r.w - 24.0, 40.0), if *title == KNOWN { "Type a name, or words from a mark or a note" } else if *title == BUTTONS { "Choose the buttons of the toolbar, or type to find one" } else { "Type a command or a chapter. Right-click changes its keys" }, true, false); y = r.y + 64.0; }
                else if !title.is_empty() { g.text(title, Rect::new(r.x + 20.0, r.y + 8.0, r.w - 40.0, 36.0), BOLD, self.pal.ink, Al::Left); y = r.y + 48.0; }
                let b = Rect::new(r.x + 8.0, y, r.w - 16.0, r.bottom() - 8.0 - y);
                if items.is_empty() { g.text("No command has these words", b, BODY, self.pal.ink2, Al::Center); }
                g.clip(b);
                for (i, it) in items.iter().enumerate() {
                    let q = Rect::new(b.x, b.y + i as f32 * ih - top, b.w, ih);
                    if q.bottom() <= b.y || q.y >= b.bottom() { continue; }
                    let on = i == *sel;
                    if on { self.pill(q.inset(1.0), 10.0); } else if self.on(q) { g.fill(q.inset(1.0), 10.0, self.pal.hover); }
                    let c = if on { self.pal.sel_ink } else { self.pal.ink };
                    let k = Rect::new(q.x + 4.0, q.y, 32.0, ih);
                    if let Some(d) = it.dot { let o = Rect::new(k.x + 8.0, k.y + (ih - 16.0) / 2.0, 16.0, 16.0); g.fill(o, 8.0, hex(d, 1.0)); g.stroke(o, 8.0, [0.0, 0.0, 0.0, 0.45], 1.0); if it.on == Some(true) { g.text("\u{e73e}", o, ICON_S, hex(0x111111, 1.0), Al::Center); } }
                    else if it.on == Some(true) { g.icon('\u{e73e}', k, c); } else if it.icon != ' ' { g.icon(it.icon, k, c); }
                    let hw = if it.hint.is_empty() { 0.0 } else { g.width(&it.hint, SMALL) + 4.0 };
                    g.text(&it.label, Rect::new(q.x + 44.0, q.y, q.w - 56.0 - hw - if hw > 0.0 { 12.0 } else { 0.0 }, ih), BODY, c, Al::Left);
                    if hw > 0.0 { g.text(&it.hint, Rect::new(q.right() - hw - 12.0, q.y, hw, ih), SMALL, if on { c } else { self.pal.ink2 }, Al::Right); }
                    self.add_in(q, &b, Act::Item(i));
                }
                g.unclip();
            }
            Pop::Prompt { title, hint, f, secret, .. } => {
                let w = (self.size.0 - 48.0).min(480.0);
                let r = Rect::new(((self.size.0 - w) / 2.0).round(), ((self.size.1 - 184.0) / 2.0).round(), w, 184.0);
                self.panel(r, 20.0);
                self.add(r, Act::Block);
                g.text(title, Rect::new(r.x + 24.0, r.y + 20.0, w - 48.0, 28.0), BOLD, self.pal.ink, Al::Left);
                self.field(f, Rect::new(r.x + 24.0, r.y + 60.0, w - 48.0, 40.0), hint, true, *secret);
                self.dialog_button(Rect::new(r.right() - 24.0 - 112.0, r.y + 120.0, 112.0, 40.0), "OK", true, Act::Ok);
                self.dialog_button(Rect::new(r.right() - 24.0 - 112.0 - 12.0 - 112.0, r.y + 120.0, 112.0, 40.0), "Go back", false, Act::Cancel);
            }
            Pop::Pen { id, name, hex: code, at } => {
                let w = (self.size.0 - 48.0).min(520.0);
                let r = Rect::new(((self.size.0 - w) / 2.0).round(), ((self.size.1 - 384.0) / 2.0).round(), w, 384.0);
                self.panel(r, 20.0);
                self.add(r, Act::Block);
                let (x, iw) = (r.x + 24.0, w - 48.0);
                g.text(if id.is_some() { "Colour and meaning" } else { "A new colour" }, Rect::new(x, r.y + 20.0, iw, 32.0), TITLE, self.pal.ink, Al::Left);
                let q = Rect::new(x, r.y + 64.0, iw, 40.0);
                self.field(name, q, "Meaning, such as Theory", *at == 0, false);
                self.add(q, Act::PenPart(0));
                let now = parse_hex(&code.s);
                let step = iw / 9.0;
                for (i, c) in SWATCHES.iter().enumerate() {
                    let q = Rect::new((x + step * (i % 9) as f32 + (step - 32.0) / 2.0).round(), r.y + 120.0 + 44.0 * (i / 9) as f32, 32.0, 32.0);
                    g.fill(q, 16.0, hex(*c, 1.0));
                    g.stroke(q, 16.0, [0.0, 0.0, 0.0, 0.3], 1.0);
                    if now == Some(*c) { g.stroke(q.inset(-4.0), 20.0, if *at == 1 { self.pal.accent } else { self.pal.ink2 }, 2.0); g.text("\u{e73e}", q, ICON_S, hex(0x111111, 1.0), Al::Center); } else if self.on(q) { g.stroke(q.inset(-4.0), 20.0, self.pal.line, 2.0); }
                    self.add(q, Act::PenColour(*c));
                }
                let q = Rect::new(x, r.y + 264.0, 112.0, 40.0);
                self.field(code, q, "FFE066", *at == 2, false);
                self.add(q, Act::PenPart(2));
                // The words on the colour, as they will look on a page
                let q = Rect::new(x + 124.0, r.y + 264.0, iw - 124.0, 40.0);
                g.fill(q, 10.0, hex(0xffffff, 1.0));
                g.stroke(q, 10.0, self.pal.line, 1.0);
                let t = "Words marked in this colour";
                let tw = g.width(t, BODY).min(q.w - 24.0);
                let m = Rect::new(q.x + (q.w - tw) / 2.0 - 4.0, q.y + 9.0, tw + 8.0, 22.0);
                if let Some(c) = now { g.fill(m, 3.0, hex(readable(c), 1.0)); }
                g.text(t, Rect::new(q.x + 12.0, q.y, q.w - 24.0, q.h), BODY, hex(0x111111, 1.0), Al::Center);
                let y = r.y + 324.0;
                self.dialog_button(Rect::new(r.right() - 24.0 - 112.0, y, 112.0, 40.0), "Save", true, Act::Ok);
                self.dialog_button(Rect::new(r.right() - 24.0 - 236.0, y, 112.0, 40.0), "Go back", false, Act::Cancel);
                if let Some(k) = id { self.dialog_button(Rect::new(x, y, 112.0, 40.0), "Remove", false, Act::PenRemove(*k)); }
            }
            Pop::Keys(c) => {
                let w = (self.size.0 - 48.0).min(480.0);
                let r = Rect::new(((self.size.0 - w) / 2.0).round(), ((self.size.1 - 168.0) / 2.0).round(), w, 168.0);
                self.panel(r, 20.0);
                self.add(r, Act::Block);
                let k = self.keys_of(*c);
                g.text("Press the new keys", Rect::new(r.x + 24.0, r.y + 20.0, w - 48.0, 32.0), TITLE, self.pal.ink, Al::Left);
                g.text(CMDS.iter().find(|x| x.0 == *c).map_or("", |x| x.2), Rect::new(r.x + 24.0, r.y + 60.0, w - 48.0, 24.0), BODY, self.pal.ink, Al::Left);
                g.text(&if k.is_empty() { "It has no keys now".to_string() } else { format!("Now: {k}") }, Rect::new(r.x + 24.0, r.y + 88.0, w - 48.0, 24.0), SMALL, self.pal.ink2, Al::Left);
                g.text("Backspace brings back the usual keys. Esc leaves them.", Rect::new(r.x + 24.0, r.y + 124.0, w - 48.0, 24.0), SMALL, self.pal.ink2, Al::Left);
            }
            Pop::Text { title, lines } => {
                let w = (self.size.0 - 48.0).min(480.0);
                let h = 72.0 + lines.len() as f32 * 32.0 + 76.0;
                let r = Rect::new(((self.size.0 - w) / 2.0).round(), ((self.size.1 - h) / 2.0).round(), w, h);
                self.panel(r, 20.0);
                self.add(r, Act::Block);
                g.text(title, Rect::new(r.x + 24.0, r.y + 20.0, w - 48.0, 32.0), TITLE, self.pal.ink, Al::Left);
                for (i, (a, b)) in lines.iter().enumerate() { let y = r.y + 64.0 + i as f32 * 32.0; g.text(a, Rect::new(r.x + 24.0, y, 136.0, 32.0), SMALL, self.pal.ink2, Al::Left); g.text(b, Rect::new(r.x + 160.0, y, w - 184.0, 32.0), BODY, self.pal.ink, Al::Left); }
                self.dialog_button(Rect::new(r.right() - 24.0 - 112.0, r.bottom() - 60.0, 112.0, 40.0), "Close", true, Act::Cancel);
            }
            Pop::Source { kind, f, at, busy, .. } => self.draw_source(*kind, f, *at, *busy),
            Pop::Settings { tab, top, sel } => self.draw_settings(*tab, *top, *sel),
        }
    }
    fn draw_source(&self, kind: u8, f: &[Field], at: usize, busy: bool) {
        let g = &self.gfx;
        let low = self.size.1 < 620.0;
        let (step, head, view) = if low { (36.0, 12.0, 0.0) } else { (40.0, 64.0, 84.0) };
        let on = App::parts(kind);
        let pick = |l: &[P]| l.iter().map(|p| *p as usize).filter(|p| on.contains(p)).collect::<Vec<_>>();
        let rows: Vec<Vec<usize>> = [&[P::Link][..], &[P::Authors], &[P::Title], &[P::Within], &[P::Editors], &[P::Year, P::Volume, P::Issue, P::Pages], &[P::Publisher, P::Place]].map(pick).into_iter().filter(|r| !r.is_empty()).collect();
        let w = (self.size.0 - 48.0).min(640.0);
        let h = head + step * (rows.len() + 1) as f32 + 8.0 + view + 40.0 + if low { 12.0 } else { 24.0 };
        let r = Rect::new(((self.size.0 - w) / 2.0).round(), ((self.size.1 - h) / 2.0).max(4.0).round(), w, h);
        self.panel(r, 20.0);
        self.add(r, Act::Block);
        let (x, iw) = (r.x + 24.0, w - 48.0);
        if !low { g.text("The reference of this document", Rect::new(x, r.y + 20.0, iw, 32.0), TITLE, self.pal.ink, Al::Left); if iw > 540.0 { g.text("The look-up sends only the number", Rect::new(x, r.y + 20.0, iw, 32.0), SMALL, self.pal.ink2, Al::Right); } }
        let mut y = r.y + head;
        let one = (iw / cite::KINDS.len() as f32).floor();
        for (i, t) in cite::KINDS.iter().enumerate() {
            let q = Rect::new(x + one * i as f32, y, one - 4.0, 32.0);
            let on = i as u8 == kind;
            if on { self.pill(q, 10.0); } else if self.on(q) { g.fill(q, 10.0, self.pal.hover); }
            g.text(t, q, if on { SMALL_B } else { SMALL }, if on { self.pal.sel_ink } else { self.pal.ink }, Al::Center);
            self.add(q, Act::WorkKind(i as u8));
        }
        for row in &rows {
            y += step;
            // The first name stands in a column, the others next to their fields.
            let name = |p: usize| if p == P::Within as usize { if kind == 0 { "Journal" } else { "Book" } } else if p == P::Publisher as usize && kind == 3 { "University" } else { cite::NAMES[p] };
            let wide = |p: usize| if p == row[0] { 96.0 } else { (g.width(name(p), SMALL) + 20.0).ceil() };
            let end = if row[0] == P::Link as usize { 140.0 } else { 0.0 };
            // Page numbers need more room than a year.
            let long = if row.len() > 1 && row.last() == Some(&(P::Pages as usize)) { 0.8 } else { 0.0 };
            let each = ((iw - end - row.iter().map(|p| wide(*p)).sum::<f32>()) / (row.len() as f32 + long)).floor();
            let mut cx = x;
            for (i, p) in row.iter().enumerate() {
                let l = wide(*p);
                g.text(name(*p), Rect::new(if i == 0 { cx } else { cx + 12.0 }, y, l, 32.0), SMALL, self.pal.ink2, Al::Left);
                cx += l;
                let q = Rect::new(cx, y, if i + 1 == row.len() { x + iw - end - cx } else { each }, 32.0);
                self.field(&f[*p], q, if *p == P::Link as usize { "10.1086/674703" } else if *p == P::Authors as usize { "Family, Given; Family, Given" } else { "" }, at == *p, false);
                self.add(q, Act::Part(*p));
                cx += each;
            }
            if end > 0.0 {
                let q = Rect::new(x + iw - 128.0, y, 128.0, 32.0);
                self.pill(q, 10.0);
                g.text(if busy { "Asking…" } else { "Look up online" }, q, SMALL_B, self.pal.sel_ink, Al::Center);
                self.add(q, Act::Online);
            }
        }
        y += step + 8.0;
        if !low {
            // How the reference will look in the chosen style
            let mut w = cite::Work { kind, ..Default::default() };
            for (p, f) in w.part.iter_mut().zip(f) { *p = f.s.clone(); }
            let q = Rect::new(x, y, iw, 72.0);
            g.fill(q, 10.0, self.pal.field);
            g.stroke(q, 10.0, self.pal.line, 1.0);
            let i = Rect::new(q.x + 12.0, q.y + 8.0, q.w - 24.0, 56.0);
            if let Some(l) = g.layout(&cite::plain(&cite::entry(&w, self.set.get(O::Cites))), SMALL, i.w, i.h, Al::Left, 0) { g.clip(i); g.draw(&l, i.x, i.y, self.pal.ink); g.unclip(); }
        }
        y += view;
        self.dialog_button(Rect::new(r.right() - 24.0 - 112.0, y, 112.0, 40.0), "Save", true, Act::Ok);
        self.dialog_button(Rect::new(r.right() - 24.0 - 236.0, y, 112.0, 40.0), "Go back", false, Act::Cancel);
    }
    fn draw_settings(&self, tab: u8, top: f32, sel: (usize, usize)) {
        let g = &self.gfx;
        let r = self.settings_rect();
        self.panel(r, 20.0);
        self.add(r, Act::Block);
        g.text("Settings", Rect::new(r.x + 24.0, r.y + 20.0, 300.0, 32.0), TITLE, self.pal.ink, Al::Left);
        self.button(Rect::new(r.right() - 56.0, r.y + 20.0, 32.0, 32.0), '\u{e8bb}', false, "", "", Act::Cancel);
        let step = ((r.w - 48.0 + 8.0) / TABS.len() as f32).min(112.0).floor();
        for (i, t) in TABS.iter().enumerate() {
            let c = Rect::new(r.x + 24.0 + i as f32 * step, r.y + 68.0, step - 8.0, 36.0);
            let on = i == tab as usize;
            if on { g.fill(c, 10.0, self.pal.fill); } else if self.on(c) { g.fill(c, 10.0, self.pal.hover); }
            g.text(t, c, if on { BOLD } else { BODY }, if on { self.pal.on } else { self.pal.ink }, Al::Center);
            self.add(c, Act::Page(i as u8));
        }
        g.fill(Rect::new(r.x + 24.0, r.y + 112.0, r.w - 48.0, 1.0), 0.0, self.pal.line);
        let b = self.settings_body();
        let lines = self.settings_lines(tab);
        let mut y = b.y - top.clamp(0.0, self.settings_most(&lines));
        let pens = self.pens();
        g.clip(b);
        for (i, l) in lines.iter().enumerate() {
            if !l.head.is_empty() { g.text(l.head, Rect::new(b.x + 8.0, y + 8.0, b.w - 16.0, 28.0), BOLD, self.pal.accent, Al::Left); y += 40.0; }
            let q = Rect::new(b.x, y, b.w, l.h);
            y += l.h;
            if q.bottom() <= b.y || q.y >= b.bottom() { continue; }
            if i == sel.0 && !matches!(l.what, What::Say(_)) { g.stroke(q.inset(2.0), 12.0, self.pal.line, 2.0); }
            // A name with a note below it, and what is left for them beside the buttons.
            let name = |name: &str, note: &str, left: f32| {
                g.text(name, Rect::new(q.x + 8.0, if note.is_empty() { q.y + (q.h - 24.0) / 2.0 } else { q.y + (q.h - 44.0) / 2.0 }, left.max(60.0), 24.0), BODY, self.pal.ink, Al::Left);
                if !note.is_empty() { g.text(note, Rect::new(q.x + 8.0, q.y + (q.h + 4.0) / 2.0, left, 20.0), SMALL, self.pal.ink2, Al::Left); }
            };
            let wide = |t: &str| (g.width(t, SMALL_B) + 24.0).max(36.0).ceil();
            match &l.what {
                // The palettes show their colours.
                What::Choice(0) => {
                    let (x, now) = (&ROWS[0], self.set.get(O::Colours) as usize);
                    let all = crate::theme::dots();
                    let left = q.w - 8.0 - 36.0 * all.len() as f32;
                    let at = |v: usize| Rect::new(q.x + left + 36.0 * v as f32 + 4.0, q.y + (q.h - 28.0) / 2.0, 28.0, 28.0);
                    name(x.name, x.of[(0..all.len()).find(|v| self.on(at(*v))).unwrap_or(now)], left - 16.0);
                    for (v, (a, z)) in all.into_iter().enumerate() {
                        let c = at(v);
                        let o = c.inset(3.0);
                        g.grad(o, 11.0, hex(z, 1.0), hex(a, 1.0));
                        g.stroke(o, 11.0, self.pal.line, 1.0);
                        if v == now { g.stroke(c, 14.0, self.pal.accent, 2.0); } else if self.on(c) { g.stroke(c, 14.0, self.pal.line, 2.0); }
                        self.add_in(c, &b, Act::Set(x.o, v as u8));
                    }
                }
                What::Choice(i) => {
                    // Answers from the right; a long row of answers becomes smaller steps instead of leaving the window.
                    let x = &ROWS[*i];
                    let ws: Vec<f32> = x.of.iter().map(|t| wide(t)).collect();
                    let sum: f32 = ws.iter().sum::<f32>() + 4.0 * (ws.len() - 1) as f32;
                    let left = q.w - 24.0 - sum;
                    name(x.name, if left >= 200.0 { x.note } else { "" }, left);
                    let mut cx = q.right() - 8.0 - sum;
                    for (v, t) in x.of.iter().enumerate() {
                        let c = Rect::new(cx, q.y + (q.h - 32.0) / 2.0, ws[v], 32.0);
                        let on = self.set.get(x.o) as usize == v;
                        if on { g.fill(c, 10.0, self.pal.fill); } else if self.on(c) { g.fill(c, 10.0, self.pal.hover); }
                        g.text(t, c, if on { SMALL_B } else { SMALL }, if on { self.pal.on } else { self.pal.ink }, Al::Center);
                        self.add_in(c, &b, Act::Set(x.o, v as u8));
                        cx += ws[v] + 4.0;
                    }
                }
                What::Do(t, note, acts) => {
                    let mut cx = q.right() - 8.0;
                    for (n, (t, a)) in acts.iter().enumerate().rev() {
                        let w = wide(t);
                        cx -= w;
                        let c = Rect::new(cx, q.y + (q.h - 32.0) / 2.0, w, 32.0);
                        self.pill(c, 10.0);
                        if self.on(c) { g.fill(c, 10.0, self.pal.hover); }
                        if (i, n) == sel { g.stroke(c, 10.0, self.pal.accent, 2.0); }
                        g.text(t, c, SMALL_B, self.pal.sel_ink, Al::Center);
                        self.add_in(c, &b, a.clone());
                        cx -= 8.0;
                    }
                    name(t, note, cx - q.x - 16.0);
                }
                What::Say(t) => if let Some(t) = g.layout(t, BODY, b.w - 16.0, 2000.0, Al::Justify, 0) { g.draw(&t, q.x + 8.0, q.y + 4.0, self.pal.ink); },
                What::Key(t, k) => { g.text(t, Rect::new(q.x + 8.0, q.y, q.w - 176.0, q.h), BODY, self.pal.ink, Al::Left); g.text(k, Rect::new(q.right() - 160.0, q.y, 152.0, q.h), SMALL_B, self.pal.ink2, Al::Left); }
                What::Pen(Some(k)) => {
                    let Some((n, (_, pen))) = pens.iter().enumerate().find(|p| p.1.0 == *k) else { continue };
                    let c = Rect::new(q.x + 8.0, q.y + (q.h - 24.0) / 2.0, 24.0, 24.0);
                    g.fill(c, 12.0, hex(pen.colour, 1.0));
                    g.stroke(c, 12.0, [0.0, 0.0, 0.0, 0.45], 1.0);
                    g.text(&(n + 1).to_string(), c, SMALL_B, hex(0x111111, 1.0), Al::Center);
                    g.text(&pen.name, Rect::new(q.x + 44.0, q.y, q.w - 172.0, q.h), BODY, self.pal.ink, Al::Left);
                    let c = Rect::new(q.right() - 8.0 - 96.0, q.y + (q.h - 32.0) / 2.0, 96.0, 32.0);
                    self.pill(c, 10.0);
                    g.text("Change", c, SMALL_B, self.pal.sel_ink, Al::Center);
                    self.add_in(c, &b, Act::Pen(Some(*k)));
                }
                What::Pen(None) => {
                    let q = Rect::new(q.x + 8.0, q.y + (q.h - 40.0) / 2.0, 160.0, 40.0);
                    if pens.len() < 9 { self.pill(q, 12.0); g.text("Add a colour", q, BOLD, self.pal.sel_ink, Al::Center); self.add_in(q, &b, Act::Pen(None)); }
                    else { g.text("Nine colours, one for each number key", Rect::new(q.x, q.y, 400.0, 40.0), SMALL, self.pal.ink2, Al::Left); }
                }
            }
        }
        g.unclip();
    }
}
/// The width of the buttons for these marks.
fn tools(l: &[&Note]) -> f32 { 36.0 * (3 + (l.len() == 1) as u8 + l.iter().any(|n| n.style != STICKY) as u8) as f32 }
/// Lines whose boxes overlap a little would show darker seams, so each box ends where the next begins.
fn flat(b: &[Rect]) -> Vec<Rect> {
    let mut b = b.to_vec();
    for i in 1..b.len() { let (y, h) = (b[i].y, b[i].h); let a = &mut b[i - 1]; if y > a.y + a.h * 0.5 && y < a.bottom() && y - a.y < h * 1.5 { a.h = y - a.y; } }
    b
}
/// Cuts the start of a line so that the found words are among the first letters.
fn near(line: &str, m: (u32, u32), keep: usize) -> (String, (u32, u32)) {
    let u: Vec<u16> = line.encode_utf16().collect();
    if m.0 as usize <= keep { return (line.into(), m); }
    let mut a = m.0 as usize - keep;
    while a < m.0 as usize && u[a - 1] != 32 { a += 1; }
    (format!("…{}", String::from_utf16_lossy(&u[a..])), (m.0 - a as u32 + 1, m.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boxes_of_two_lines_do_not_overlap() {
        let b = flat(&[Rect::new(0.0, 0.0, 9.0, 24.0), Rect::new(0.0, 21.0, 9.0, 24.0), Rect::new(20.0, 21.0, 9.0, 24.0)]);
        assert_eq!((b[0].h, b[1].h, b[2].h), (21.0, 24.0, 24.0));
    }
    #[test]
    fn found_words_stay_in_view() {
        let (l, m) = near("a long beginning before the word here", (28, 4), 10);
        assert_eq!((l.as_str(), m), ("…the word here", (5, 4)));
        assert_eq!(near("word", (0, 4), 10).0, "word");
    }
}
