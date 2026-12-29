//! Drawing with Direct2D on the graphics chip. The pieces of the pages stay there, so scrolling only copies them.
use crate::glass::{Art, Look, Panel, Rect};
use crate::view::{shadow_corner, Clip, Tile};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat24bppBGR;
use windows_numerics::Vector2;

pub type Rgba = [f32; 4];
pub const fn hex(c: u32, a: f32) -> Rgba { [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, a] }
fn col(c: Rgba) -> D2D1_COLOR_F { D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] } }
fn rc(r: Rect) -> D2D_RECT_F { D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() } }
fn rr(r: Rect, q: f32) -> D2D1_ROUNDED_RECT { let q = q.min(r.h / 2.0).min(r.w / 2.0).max(0.0); D2D1_ROUNDED_RECT { rect: rc(r), radiusX: q, radiusY: q } }

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face { Text, Icon }
/// Face, size in tenths of a unit, weight.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font(pub Face, pub u16, pub u16);
pub const BODY: Font = Font(Face::Text, 145, 400);
pub const BOLD: Font = Font(Face::Text, 145, 600);
pub const SMALL: Font = Font(Face::Text, 120, 400);
pub const SMALL_B: Font = Font(Face::Text, 120, 600);
pub const TITLE: Font = Font(Face::Text, 180, 600);
pub const ICON: Font = Font(Face::Icon, 160, 400);
pub const ICON_S: Font = Font(Face::Icon, 100, 400);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Al { Left, Center, Right, Justify }

/// The graphics device and what is shown in the window. Page tiles live on the device too, so they are lost with it.
struct Dev { rt: ID2D1DeviceContext, brush: ID2D1SolidColorBrush, dxgi: IDXGIDevice3, swap: IDXGISwapChain1 }
/// `pic` keeps the window as it was last drawn, so that a part of it can be drawn again. `base` is the glass alone.
struct Canvas { pic: ID2D1Bitmap1, back: ID2D1Bitmap1, base: Option<ID2D1Bitmap1>, px: (usize, usize), key: Vec<f32>, part: Clip }

/// What a laid out text depends on: the words, the font, the room, the side and the number of lines.
type Line = (String, Font, u32, u32, Al, u8);

pub struct Gfx { d2d: ID2D1Factory1, dw: IDWriteFactory, fonts: RefCell<HashMap<Font, IDWriteTextFormat>>, texts: RefCell<HashMap<Line, IDWriteTextLayout>>, dev: Option<Dev>, cv: Option<Canvas>, soft: bool, hwnd: HWND, edge: RefCell<Option<(Vec<f32>, ID2D1Bitmap1)>>, pub s: f32 }

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
fn how(alpha: D2D1_ALPHA_MODE, options: D2D1_BITMAP_OPTIONS) -> D2D1_BITMAP_PROPERTIES1 { D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: FORMAT, alphaMode: alpha }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: options, ..Default::default() } }
fn place(c: Clip) -> D2D_RECT_F { D2D_RECT_F { left: c.0 as f32, top: c.1 as f32, right: c.2 as f32, bottom: c.3 as f32 } }

impl Gfx {
    pub fn new(hwnd: HWND) -> Result<Gfx> {
        let mut g = unsafe { Gfx { d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?, dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, fonts: Default::default(), texts: Default::default(), dev: None, cv: None, soft: false, hwnd, edge: Default::default(), s: 1.0 } };
        g.device()?;
        Ok(g)
    }
    /// Frees every large buffer. Called when the window hides.
    pub fn release(&mut self) {
        self.cv = None;
        *self.edge.borrow_mut() = None;
        self.fonts.borrow_mut().clear();
        self.texts.borrow_mut().clear();
        if let Some(d) = &self.dev { unsafe { d.rt.SetTarget(None); let _ = d.rt.Flush(None, None); d.dxgi.Trim(); } }
    }
    /// The graphics chip, or the software renderer of Windows when there is none or its driver failed.
    fn device(&mut self) -> Result<()> {
        if self.dev.is_some() { return Ok(()); }
        unsafe {
            let make = |kind| { let mut d: Option<ID3D11Device> = None; D3D11CreateDevice(None, kind, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED, None, D3D11_SDK_VERSION, Some(&mut d), None, None).and_then(|_| d.ok_or_else(|| windows::Win32::Foundation::E_FAIL.into())) };
            let d3d: ID3D11Device = if self.soft { make(D3D_DRIVER_TYPE_WARP)? } else { make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))? };
            let dxgi: IDXGIDevice3 = d3d.cast()?;
            let _ = dxgi.SetMaximumFrameLatency(1);
            let rt = self.d2d.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = rt.CreateSolidColorBrush(&col([0.0; 4]), None)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let d = DXGI_SWAP_CHAIN_DESC1 { Width: 8, Height: 8, Format: FORMAT, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_NONE, SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, AlphaMode: DXGI_ALPHA_MODE_IGNORE, ..Default::default() };
            let swap = factory.CreateSwapChainForHwnd(&d3d, self.hwnd, &d, None, None)?;
            // Full screen is a matter of the window here.
            let _ = factory.MakeWindowAssociation(self.hwnd, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);
            self.dev = Some(Dev { rt, brush, dxgi, swap });
        }
        Ok(())
    }
    fn lose(&mut self) { self.cv = None; *self.edge.borrow_mut() = None; self.dev = None; self.soft = true; }
    fn canvas(&mut self, w: usize, h: usize) -> Result<()> {
        self.device()?;
        if self.cv.as_ref().is_some_and(|c| c.px == (w, h)) { return Ok(()); }
        self.cv = None;
        let d = self.dev.as_ref().unwrap();
        unsafe {
            d.rt.SetTarget(None);
            d.swap.ResizeBuffers(0, w as u32, h as u32, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
            let back = d.rt.CreateBitmapFromDxgiSurface(&d.swap.GetBuffer::<IDXGISurface>(0)?, Some(&how(D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)))?;
            let pic = d.rt.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, None, 0, &how(D2D1_ALPHA_MODE_IGNORE, D2D1_BITMAP_OPTIONS_TARGET))?;
            d.rt.SetTarget(&pic);
            d.rt.SetDpi(96.0 * self.s, 96.0 * self.s);
            self.cv = Some(Canvas { pic, back, base: None, px: (w, h), key: vec![], part: (0, 0, 0, 0) });
        }
        Ok(())
    }

    /// Lays the glass down and opens the frame. The glass is only recomputed when `panels` or the theme change.
    /// Only `part` of the window is drawn again. The answer is false when `part` was not enough.
    /// Everything until `controls` is measured in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn begin(&mut self, w: usize, h: usize, look: &Look, panels: &[Panel], solid: Option<u32>, ramp: &[[f32; 3]; 3], part: Clip) -> Result<bool> {
        if let Err(x) = self.canvas(w, h) { self.lose(); return Err(x); }
        let mut key = vec![look.wash[0], look.tint[0], look.gain, ramp[1][0], ramp[1][1], solid.map_or(-1.0, |c| c as f32)];
        for p in panels { key.extend([p.r.x, p.r.y, p.r.w, p.r.h, p.radius, p.body]); }
        if self.cv.as_ref().unwrap().key != key {
            let base = if let Some(c) = solid { vec![0xff00_0000 | c; w * h] } else {
                // The picture is only needed when the glass changes, so it is not kept.
                let art = load_art(ramp)?;
                crate::glass::paint(&art, look, (w, h), Rect::new(0.0, 0.0, w as f32, h as f32), self.s, panels, look.alpha >= 1.0)
            };
            let base = self.upload(&base, w, h, D2D1_ALPHA_MODE_IGNORE)?;
            let cv = self.cv.as_mut().unwrap();
            (cv.base, cv.key, cv.part) = (Some(base), key, (0, 0, 0, 0));
        }
        let cv = self.cv.as_mut().unwrap();
        // After a change of the glass nothing of the last picture can stay.
        let all = (0, 0, w as i32, h as i32);
        let known = cv.part != (0, 0, 0, 0);
        cv.part = if known { part } else { all };
        let part = cv.part;
        unsafe {
            let rt = self.rt();
            rt.BeginDraw();
            rt.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            rt.PushAxisAlignedClip(&place(part), D2D1_ANTIALIAS_MODE_ALIASED);
            if let Some(b) = &self.cv().base { rt.DrawBitmap(b, Some(&place(all)), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, Some(&place(all)), None); }
        }
        Ok(known || part == all)
    }
    /// From here on everything is measured in units of the screen, not in pixels.
    pub fn controls(&self) { unsafe { self.rt().SetUnitMode(D2D1_UNIT_MODE_DIPS); } }
    /// Shows the frame. After an error the tiles on the device are gone.
    pub fn end(&mut self) -> Result<()> {
        let (Some(cv), Some(d)) = (&self.cv, &self.dev) else { return Ok(()) };
        let r = unsafe {
            d.rt.PopAxisAlignedClip();
            d.rt.EndDraw(None, None).and_then(|_| cv.back.CopyFromBitmap(None, &cv.pic, None)).and_then(|_| d.swap.Present(0, DXGI_PRESENT(0)).ok())
        };
        if r.is_err() { self.lose(); }
        r
    }
    fn cv(&self) -> &Canvas { self.cv.as_ref().expect("drawing happens between begin and end") }
    fn rt(&self) -> &ID2D1DeviceContext { &self.dev.as_ref().expect("drawing happens between begin and end").rt }
    fn upload(&self, px: &[u32], w: usize, h: usize, alpha: D2D1_ALPHA_MODE) -> Result<ID2D1Bitmap1> {
        assert!(px.len() >= w * h);
        unsafe { self.rt().CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, Some(px.as_ptr() as *const _), w as u32 * 4, &how(alpha, D2D1_BITMAP_OPTIONS_NONE)) }
    }

    /// Everything until `unclip` stays inside these pixels.
    pub fn clip_px(&self, c: Clip) { unsafe { self.rt().PushAxisAlignedClip(&place((c.0, c.1, c.2.max(c.0), c.3.max(c.1))), D2D1_ANTIALIAS_MODE_ALIASED) } }
    /// Draws a piece of a page. Its pixels move to the device the first time.
    pub fn tile(&self, t: &mut Tile<ID2D1Bitmap1>, r: &Rect) {
        if t.w == 0 || t.h == 0 { return; }
        if t.chip.is_none() { let Ok(b) = self.upload(&t.px, t.w, t.h, D2D1_ALPHA_MODE_IGNORE) else { return }; t.chip = Some(b); t.px = vec![]; }
        let Some(b) = &t.chip else { return };
        let (x, y, w, h) = (r.x.round(), r.y.round(), r.w.round(), r.h.round());
        let to = |w: f32, h: f32| D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
        let (tw, th) = (t.w as f32, t.h as f32);
        let same = (w - tw).abs() <= 1.0 && (h - th).abs() <= 1.0;
        unsafe {
            // A piece that is one pixel short is stretched below, so that no gap shows, and stays sharp above.
            if !same || (w, h) != (tw, th) { self.rt().DrawBitmap(b, Some(&to(w, h)), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None); }
            if same { self.rt().DrawBitmap(b, Some(&to(tw.min(w), th.min(h))), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: tw.min(w), bottom: th.min(h) }), None); }
        }
    }
    pub fn paper(&self, r: &Rect, colour: u32) { unsafe { self.rt().FillRectangle(&D2D_RECT_F { left: r.x.trunc(), top: r.y.trunc(), right: r.right().trunc(), bottom: r.bottom().trunc() }, self.ink(hex(colour, 1.0))) } }
    /// Colours a place like a marker pen: the paper takes the colour and black letters stay black. On dark paper it is a light veil.
    pub fn marker(&self, r: &Rect, colour: u32, dark: bool) {
        let q = D2D_RECT_F { left: r.x.round(), top: r.y.round(), right: r.right().round(), bottom: r.bottom().round() };
        unsafe {
            let rt = self.rt();
            if !dark { rt.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_MIN); }
            // The smallest value of each channel is only right without soft edges.
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            rt.FillRectangle(&q, self.ink(hex(colour, if dark { 0.3 } else { 1.0 })));
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            rt.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }
    /// The shadow of a sheet: one light from the upper left, so it falls down and to the right.
    pub fn shade(&self, r: &Rect, s: f32, tint: u32, strength: f32) {
        let n = (14.0 * s).ceil() as usize;
        let key = vec![s, tint as f32, strength];
        let mut e = self.edge.borrow_mut();
        if e.as_ref().is_none_or(|e| e.0 != key) {
            // One corner in each quarter and one pixel between them, which is stretched to the length of the sheet.
            let px: Vec<u32> = shadow_corner(n, 14.0 * s, tint, strength);
            let Ok(b) = self.upload(&px, 2 * n + 1, 2 * n + 1, D2D1_ALPHA_MODE_PREMULTIPLIED) else { return };
            *e = Some((key, b));
        }
        let Some((_, b)) = &*e else { return };
        let q = (r.x + s, r.y + 3.0 * s, r.right() + s, r.bottom() + 3.0 * s);
        let n = n as f32;
        let (x, y) = ([q.0 - n, q.0, q.2, q.2 + n].map(f32::round), [q.1 - n, q.1, q.3, q.3 + n].map(f32::round));
        let from = [0.0, n, n + 1.0, 2.0 * n + 1.0];
        for j in 0..3 { for i in 0..3 {
            unsafe { self.rt().DrawBitmap(b, Some(&D2D_RECT_F { left: x[i], top: y[j], right: x[i + 1], bottom: y[j + 1] }), 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, Some(&D2D_RECT_F { left: from[i], top: from[j], right: from[i + 1], bottom: from[j + 1] }), None); }
        } }
    }

    fn ink(&self, c: Rgba) -> &ID2D1SolidColorBrush { let b = &self.dev.as_ref().expect("drawing happens between begin and end").brush; unsafe { b.SetColor(&col(c)) }; b }

    /// True when nothing of this place is drawn again now. A dialog that fades in stands a little lower, so there is some room.
    fn away(&self, r: &Rect) -> bool { let (p, s, m) = (self.cv().part, self.s, 24.0); (r.right() + m) * s < p.0 as f32 || (r.x - m) * s > p.2 as f32 || (r.bottom() + m) * s < p.1 as f32 || (r.y - m) * s > p.3 as f32 }
    pub fn fill(&self, r: Rect, q: f32, c: Rgba) { if self.away(&r) { return; } unsafe { self.rt().FillRoundedRectangle(&rr(r, q), self.ink(c)) } }
    pub fn stroke(&self, r: Rect, q: f32, c: Rgba, w: f32) { if self.away(&r) { return; } unsafe { self.rt().DrawRoundedRectangle(&rr(r.inset(w / 2.0), q - w / 2.0), self.ink(c), w, None) } }
    pub fn grad(&self, r: Rect, q: f32, a: Rgba, b: Rgba) {
        if self.away(&r) { return; }
        unsafe {
            let rt: &ID2D1RenderTarget = self.rt();
            let st = [D2D1_GRADIENT_STOP { position: 0.0, color: col(a) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(b) }];
            let Ok(c) = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { x: r.x, y: r.y }, endPoint: Vector2 { x: r.x + r.h * 0.4, y: r.bottom() } };
            if let Ok(g) = rt.CreateLinearGradientBrush(&p, None, &c) { rt.FillRoundedRectangle(&rr(r, q), &g); }
        }
    }
    pub fn shadow(&self, r: Rect, q: f32, strength: f32) {
        for i in 0..12 { let d = i as f32 * 1.6; self.fill(Rect::new(r.x - d, r.y - d + 6.0, r.w + 2.0 * d, r.h + 2.0 * d), q + d, [0.04, 0.1, 0.24, strength * 0.016 * (12 - i) as f32 / 6.0]); }
    }
    pub fn clip(&self, r: Rect) { unsafe { self.rt().PushAxisAlignedClip(&rc(r), D2D1_ANTIALIAS_MODE_ALIASED) } }
    /// Everything until `unfade` is drawn see-through and a little lower.
    pub fn fade(&self, alpha: f32, dy: f32) {
        let far = D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 };
        let p = D2D1_LAYER_PARAMETERS { contentBounds: far, maskTransform: windows_numerics::Matrix3x2::identity(), opacity: alpha, ..Default::default() };
        unsafe { let rt: &ID2D1RenderTarget = self.rt(); rt.PushLayer(&p, None); rt.SetTransform(&windows_numerics::Matrix3x2::translation(0.0, dy)); }
    }
    pub fn unfade(&self) { unsafe { let rt = self.rt(); rt.SetTransform(&windows_numerics::Matrix3x2::identity()); rt.PopLayer(); } }
    pub fn unclip(&self) { unsafe { self.rt().PopAxisAlignedClip() } }

    fn format(&self, f: Font) -> Result<IDWriteTextFormat> {
        if let Some(x) = self.fonts.borrow().get(&f) { return Ok(x.clone()); }
        let name = match f.0 { Face::Text => w!("Segoe UI Variable Text"), Face::Icon => w!("Segoe Fluent Icons") };
        let x = unsafe { self.dw.CreateTextFormat(name, None, DWRITE_FONT_WEIGHT(f.2 as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, f.1 as f32 / 10.0, w!(""))? };
        self.fonts.borrow_mut().insert(f, x.clone());
        Ok(x)
    }
    /// `lines` 1 gives one trimmed line, 0 wraps freely. The same text is laid out once, because most of a window stays while pages move.
    pub fn layout(&self, s: &str, f: Font, w: f32, h: f32, al: Al, lines: u8) -> Option<IDWriteTextLayout> {
        let k = (s.to_string(), f, w.to_bits(), h.to_bits(), al, lines);
        if let Some(l) = self.texts.borrow().get(&k) { return Some(l.clone()); }
        let l = self.set_out(s, f, w, h, al, lines)?;
        let mut t = self.texts.borrow_mut();
        if t.len() >= 800 { t.clear(); }
        t.insert(k, l.clone());
        Some(l)
    }
    fn set_out(&self, s: &str, f: Font, w: f32, h: f32, al: Al, lines: u8) -> Option<IDWriteTextLayout> {
        unsafe {
            let u: Vec<u16> = s.encode_utf16().collect();
            let fm = self.format(f).ok()?;
            let l = self.dw.CreateTextLayout(&u, &fm, w.max(0.0), h.max(0.0)).ok()?;
            let rtl = al == Al::Left && crate::text::is_rtl(s);
            if rtl { let _ = l.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT); }
            let _ = l.SetTextAlignment(match al { Al::Left => DWRITE_TEXT_ALIGNMENT_LEADING, Al::Center => DWRITE_TEXT_ALIGNMENT_CENTER, Al::Right => DWRITE_TEXT_ALIGNMENT_TRAILING, Al::Justify => DWRITE_TEXT_ALIGNMENT_JUSTIFIED });
            if lines == 1 {
                let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&fm) { let _ = l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &sign); }
            } else { let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK); }
            Some(l)
        }
    }
    pub fn draw(&self, l: &IDWriteTextLayout, x: f32, y: f32, c: Rgba) { unsafe { self.rt().DrawTextLayout(Vector2 { x, y }, l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) } }
    pub fn text(&self, s: &str, r: Rect, f: Font, c: Rgba, al: Al) { if self.away(&r) { return; } if let Some(l) = self.layout(s, f, r.w, r.h, al, 1) { self.draw(&l, r.x, r.y, c); } }
    /// Text with search matches in bold and `mark` colour.
    pub fn marked(&self, s: &str, r: Rect, f: Font, c: Rgba, mark: Rgba, marks: &[(u32, u32)]) {
        // This one gets marks of its own, so it is not shared.
        let Some(l) = self.set_out(s, f, r.w, r.h, Al::Left, 1) else { return };
        unsafe {
            if let (false, Ok(b)) = (marks.is_empty(), self.rt().CreateSolidColorBrush(&col(mark), None)) {
                for m in marks {
                    let t = DWRITE_TEXT_RANGE { startPosition: m.0, length: m.1 };
                    let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, t);
                    let _ = l.SetDrawingEffect(&b, t);
                }
            }
        }
        self.draw(&l, r.x, r.y, c);
    }
    pub fn icon(&self, g: char, r: Rect, c: Rgba) { self.text(g.encode_utf8(&mut [0; 4]), r, ICON, c, Al::Center); }
    pub fn size(&self, l: &IDWriteTextLayout) -> (f32, f32) {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { let _ = l.GetMetrics(&mut m); }
        (m.widthIncludingTrailingWhitespace, m.height)
    }
    pub fn width(&self, s: &str, f: Font) -> f32 { self.layout(s, f, 4000.0, 100.0, Al::Center, 1).map_or(0.0, |l| self.size(&l).0.ceil()) }

    /// Draws pixels made elsewhere, already opaque.
    pub fn bits(&self, b: &crate::doc::Bits, r: Rect) {
        if b.w > 0 && b.h > 0 && let Ok(m) = self.upload(&b.px, b.w, b.h, D2D1_ALPHA_MODE_IGNORE) { self.image(&m, r); }
    }
    fn image(&self, b: &ID2D1Bitmap1, r: Rect) { unsafe { self.rt().DrawBitmap(b, Some(&rc(r)), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None) } }
}

/// The glass picture, coloured from dark to light with three colours of the theme.
fn load_art(ramp: &[[f32; 3]; 3]) -> Result<Art> {
    let (c, w, h) = crate::sys::decode(include_bytes!("../assets/glass.jpg"), &GUID_WICPixelFormat24bppBGR, 640, 400)?;
    let mut b = vec![0u8; (w * h * 3) as usize];
    unsafe { c.CopyPixels(std::ptr::null(), w * 3, &mut b)?; }
    Ok(Art { px: b.chunks_exact(3).map(|p| {
        let l = (p[0] as f32 * 0.114 + p[1] as f32 * 0.587 + p[2] as f32 * 0.299) / 255.0;
        let (a, b, t) = if l < 0.5 { (ramp[0], ramp[1], l * 2.0) } else { (ramp[1], ramp[2], l * 2.0 - 1.0) };
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    }).collect(), w: w as usize, h: h as usize })
}

/// Tells Windows the colour of the frame, and to round its corners.
pub fn dress(hwnd: HWND, dark: bool) {
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::UI::Controls::MARGINS;
    unsafe {
        let set = |a: DWMWINDOWATTRIBUTE, v: i32| { let _ = DwmSetWindowAttribute(hwnd, a, &v as *const _ as *const _, 4); };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as i32);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
        // One pixel of frame keeps the shadow that Windows draws around the window.
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 });
    }
}
