//! Quiet Reader: PDF, e-books, comics and more in one small native window.
//! `quiet-reader [-page N] [files]`. `--data <folder>` keeps settings elsewhere.
#![windows_subsystem = "windows"]
mod access;
mod cite;
mod doc;
mod formats;
mod gfx;
mod glass;
mod memory;
mod paint;
mod sys;
mod text;
mod theme;
mod ui;
mod view;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use sys::{e, Res};
use ui::{App, Fx, Msg};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_DONE: u32 = WM_APP + 1;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// Where the window was before full screen.
    static BEFORE: RefCell<Option<(WINDOWPLACEMENT, i32)>> = const { RefCell::new(None) };
}
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f)) }

pub fn post(hwnd: isize, m: Msg) {
    let p = Box::into_raw(Box::new(m));
    unsafe { if PostMessageW(Some(HWND(hwnd as *mut _)), WM_DONE, WPARAM(0), LPARAM(p as isize)).is_err() { drop(Box::from_raw(p)); } }
}

fn main() {
    if let Err(x) = start() {
        let t = sys::wide(&x);
        unsafe { MessageBoxW(None, PCWSTR(t.as_ptr()), w!("Quiet Reader"), MB_OK | MB_ICONERROR); }
    }
}

fn start() -> Res<()> {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    // The installer uses these.
    match args.first().map(String::as_str) { Some("--register") => return sys::register(&formats::all_types()), Some("--unregister") => return sys::unregister(), _ => {} }
    let (mut files, mut page, mut custom, mut it) = (vec![], None, None, args.into_iter());
    while let Some(a) = it.next() { match a.as_str() { "--data" => custom = it.next().map(PathBuf::from), "-page" => page = it.next().and_then(|p| p.parse::<u32>().ok()).map(|p| p.max(1) - 1), _ => files.push(std::path::absolute(&a).unwrap_or(a.into())) } }
    // Beside the program when a folder named "data" is there: a portable copy leaves nothing on the computer.
    let beside = std::env::current_exe().ok().and_then(|x| Some(x.parent()?.join("data"))).filter(|d| d.is_dir());
    let dir = match custom.clone().or(beside) { Some(d) => d, None => PathBuf::from(std::env::var_os("APPDATA").ok_or("The APPDATA folder is not set")?).join("Quiet Reader") };
    let name = if custom.is_some() { format!("QuietReader-{:x}", dir.to_string_lossy().bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64))) } else { "QuietReader".into() };
    let class = sys::wide(&name);
    let class = PCWSTR(class.as_ptr());
    unsafe {
        let _one = CreateMutexW(None, false, class).map_err(e)?;
        if GetLastError() == ERROR_ALREADY_EXISTS && let Ok(h) = FindWindowW(class, None) {
            // The running window opens the files.
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
            let t = format!("{}\n{}", page.map_or(String::new(), |p| p.to_string()), files.iter().map(|f| f.to_string_lossy()).collect::<Vec<_>>().join("\n"));
            let d = COPYDATASTRUCT { dwData: 1, cbData: t.len() as u32, lpData: t.as_ptr() as *mut _ };
            SendMessageW(h, WM_COPYDATA, None, Some(LPARAM(&d as *const _ as isize)));
            return Ok(());
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst: HINSTANCE = GetModuleHandleW(None).map_err(e)?.into();
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class, hIcon: LoadIconW(Some(inst), PCWSTR(1 as _)).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_ACCEPTFILES, class, w!("Quiet Reader"), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, 1180, 820, None, None, Some(inst), None).map_err(e)?;
        let app = App::new(hwnd, dir)?;
        let (rect, max) = (app.set.rect, app.set.max);
        APP.with(|a| *a.borrow_mut() = Some(app));
        let r = place(hwnd, rect);
        let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        sized(hwnd);
        with(|a| { a.retheme(); a.restore_session(); for (i, f) in files.iter().enumerate() { a.open(f, if i == 0 { page } else { None }); } });
        let _ = ShowWindow(hwnd, if max { SW_SHOWMAXIMIZED } else { SW_SHOW });
        let mut m = MSG::default();
        'all: loop {
            // While something moves, every picture waits for the screen, which is smoother than a timer.
            if with(|a| a.moving()) == Some(true) {
                for _ in 0..50 { if !PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { break; } if m.message == WM_QUIT { break 'all; } let _ = TranslateMessage(&m); DispatchMessageW(&m); }
                with(|a| a.tick());
                let _ = UpdateWindow(hwnd);
                if windows::Win32::Graphics::Dwm::DwmFlush().is_err() { std::thread::sleep(std::time::Duration::from_millis(10)); }
                continue;
            }
            if GetMessageW(&mut m, None, 0, 0).0 <= 0 { break; }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // The drawing objects must go before Windows unloads their libraries.
        drop(APP.with(|a| a.take()));
        // A note may still be on its way to the disk.
        for _ in 0..300 { if doc::ALIVE.load(std::sync::atomic::Ordering::SeqCst) == 0 { break; } std::thread::sleep(std::time::Duration::from_millis(10)); }
    }
    Ok(())
}

fn work_area(m: HMONITOR, all: bool) -> RECT { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; unsafe { let _ = GetMonitorInfoW(m, &mut i); } if all { i.rcMonitor } else { i.rcWork } }
/// Where the window was, always fully on a screen that still exists.
fn place(hwnd: HWND, saved: Option<(i32, i32, i32, i32)>) -> RECT {
    unsafe {
        let mon = match saved { Some(r) => MonitorFromRect(&RECT { left: r.0, top: r.1, right: r.0 + r.2, bottom: r.1 + r.3 }, MONITOR_DEFAULTTONEAREST), None => MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let k = dx as f32 / 96.0;
        let a = work_area(mon, false);
        let (w, h) = saved.map_or(((ui::START.0 * k) as i32, (ui::START.1 * k) as i32), |r| (r.2, r.3));
        let (w, h) = (w.max((ui::MIN.0 * k) as i32).min(a.right - a.left), h.max((ui::MIN.1 * k) as i32).min(a.bottom - a.top));
        let (x, y) = saved.map_or((a.left + (a.right - a.left - w) / 2, a.top + (a.bottom - a.top - h) / 2), |r| (r.0, r.1));
        let (x, y) = (x.clamp(a.left, a.right - w), y.clamp(a.top, a.bottom - h));
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }
}
fn sized(hwnd: HWND) {
    let mut r = RECT::default();
    unsafe { let _ = GetClientRect(hwnd, &mut r); }
    if r.right == 0 || r.bottom == 0 { return; }
    let s = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
    let max = unsafe { IsZoomed(hwnd) }.as_bool();
    with(|a| { if a.gfx.s != s { a.gfx.release(); a.gfx.s = s; } a.size = (r.right as f32 / s, r.bottom as f32 / s); a.maxed = max; a.arrange(); });
}
fn full(hwnd: HWND) {
    unsafe {
        let on = with(|a| { a.full = !a.full; a.full }).unwrap_or(false);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as i32;
        if on {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(hwnd, &mut p);
            BEFORE.with(|b| *b.borrow_mut() = Some((p, style)));
            let r = work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), true);
            SetWindowLongPtrW(hwnd, GWL_STYLE, (style & !(WS_OVERLAPPEDWINDOW.0 as i32) | WS_POPUP.0 as i32) as isize);
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
            with(|a| a.say("Press Esc or F11 to leave the full screen"));
        } else if let Some((p, style)) = BEFORE.with(|b| b.borrow_mut().take()) {
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
            let _ = SetWindowPlacement(hwnd, &p);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        }
        sized(hwnd);
    }
}

fn effect(hwnd: HWND, f: Fx) {
    match f {
        Fx::Open => {
            let all = format!("*.{}", formats::KINDS.iter().map(|k| k.1.replace(' ', ";*.")).collect::<Vec<_>>().join(";*."));
            let kinds: Vec<(&str, String)> = formats::KINDS.iter().map(|k| (k.0, format!("*.{}", k.1.replace(' ', ";*.")))).collect();
            let mut t = vec![("All documents", all.as_str())];
            t.extend(kinds.iter().map(|k| (k.0, k.1.as_str())));
            t.push(("All files", "*.*"));
            if let Some(p) = sys::pick_file(hwnd, None, &t) { with(|a| a.open(&p, None)); }
        }
        Fx::SaveAs(id, name) => { let x = formats::ext_of(Path::new(&name)); let pat = format!("*.{x}"); if let Some(p) = sys::pick_file(hwnd, Some(&name), &[("The same type", &pat)]) { with(|a| a.save_as(id, p)); } }
        Fx::Memory => if let Some(p) = sys::pick_file(hwnd, None, &[]) { with(|a| a.memory_to(Some(p))); },
        Fx::Show(p) => if !sys::open(&p.to_string_lossy()) { with(|a| a.say("Windows could not open this folder")); },
        Fx::Folder => { let p = sys::pick_file(hwnd, None, &[]); with(|a| a.folder_chosen(p)); }
        Fx::Export(word, name) => if let Some(p) = sys::pick_file(hwnd, Some(&name), &[if word { ("Word document", "*.docx") } else { ("Markdown", "*.md") }]) { with(|a| a.export(word, &p)); },
        Fx::Print(id, pages, now) => if let Some((dc, r, n)) = sys::print_dialog(hwnd, pages, now) { with(|a| a.print(id, dc, r, n)); },
        // A document must not start programs, so only web and mail addresses are opened.
        Fx::Web(u) => { let l = u.to_lowercase(); if !(l.starts_with("https://") || l.starts_with("http://") || l.starts_with("mailto:")) { with(|a| a.say("This link is not a web address, so it was not opened")); } else if !sys::open(&u) { with(|a| a.say("Windows could not open this link")); } }
        Fx::OpenAs(p) => if !sys::open_as(&p) { with(|a| a.say("Windows has no other app for this file")); },
        Fx::Reveal(p) => { let a = sys::wide(&format!("/select,\"{}\"", p.display())); unsafe { ShellExecuteW(None, None, w!("explorer.exe"), PCWSTR(a.as_ptr()), None, SW_SHOWNORMAL); } }
        Fx::Win(n) => unsafe { match n { 0 => { let _ = ShowWindow(hwnd, SW_MINIMIZE); } 1 => { let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); } _ => { with(|a| a.quit()); } } },
        Fx::Full => full(hwnd),
        Fx::Quit => unsafe { let _ = DestroyWindow(hwnd); },
    }
}

extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let r = handle(hwnd, msg, wp, lp);
    // Effects may pump messages or call back into this procedure, so they run with nothing borrowed.
    while let Some(f) = with(|a| if a.fx.is_empty() { None } else { Some(a.fx.remove(0)) }).flatten() { effect(hwnd, f); }
    r.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    const DONE: Option<LRESULT> = Some(LRESULT(0));
    let xy = || ((lp.0 & 0xffff) as i16 as i32, (lp.0 >> 16 & 0xffff) as i16 as i32);
    let scale = || with(|a| a.gfx.s).unwrap_or(1.0);
    let at = || { let (x, y) = xy(); let s = scale(); (x as f32 / s, y as f32 / s) };
    let screen = || { let (x, y) = xy(); let mut p = POINT { x, y }; unsafe { let _ = ScreenToClient(hwnd, &mut p); } let s = scale(); (p.x as f32 / s, p.y as f32 / s) };
    unsafe {
        match msg {
            WM_DONE => { let m = *Box::from_raw(lp.0 as *mut Msg); with(|a| a.message(m)); DONE }
            WM_COPYDATA => {
                let d = &*(lp.0 as *const COPYDATASTRUCT);
                if d.dwData != 1 || d.cbData > 1 << 20 { return DONE; }
                let t = String::from_utf8_lossy(std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize)).into_owned();
                let mut l = t.lines();
                let page = l.next().and_then(|p| p.parse().ok());
                with(|a| for (i, f) in l.filter(|f| !f.is_empty()).enumerate() { a.open(Path::new(f), if i == 0 { page } else { None }); });
                if IsIconic(hwnd).as_bool() { let _ = ShowWindow(hwnd, SW_RESTORE); }
                let _ = SetForegroundWindow(hwnd);
                Some(LRESULT(1))
            }
            WM_DROPFILES => {
                let h = HDROP(wp.0 as *mut _);
                let n = DragQueryFileW(h, u32::MAX, None);
                let files: Vec<PathBuf> = (0..n).map(|i| { let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1]; DragQueryFileW(h, i, Some(&mut b)); sys::from_wide(&b).into() }).collect();
                DragFinish(h);
                with(|a| for f in files.iter().filter(|f| f.is_file()) { a.open(f, None); });
                DONE
            }
            WM_TIMER => {
                let _ = KillTimer(Some(hwnd), wp.0);
                with(|a| match wp.0 { ui::T_TOAST => { a.toast = None; a.dirty(); } ui::T_HOVER => a.hover(), ui::T_FLOW => a.flow(), ui::T_SAVE => a.autosave(), ui::T_BYE => a.leave(), _ => {} });
                DONE
            }
            WM_PAINT => { let mut ps = PAINTSTRUCT::default(); BeginPaint(hwnd, &mut ps); let r = ps.rcPaint; with(|a| a.paint((r.left, r.top, r.right, r.bottom))); let _ = EndPaint(hwnd, &ps); DONE }
            WM_ERASEBKGND => Some(LRESULT(1)),
            // The whole window is client area. Windows still resizes, snaps, shadows and rounds it.
            WM_NCCALCSIZE if wp.0 != 0 => {
                if IsZoomed(hwnd).as_bool() {
                    // A maximised window is larger than the screen by its frame.
                    let r = &mut *(lp.0 as *mut RECT);
                    let d = GetDpiForWindow(hwnd);
                    let f = GetSystemMetricsForDpi(SM_CXSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d);
                    (r.left, r.top, r.right, r.bottom) = (r.left + f, r.top + f, r.right - f, r.bottom - f);
                }
                DONE
            }
            WM_NCACTIVATE => Some(DefWindowProcW(hwnd, msg, wp, LPARAM(-1))),
            WM_NCHITTEST => {
                let (x, y) = xy();
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let s = scale();
                if !IsZoomed(hwnd).as_bool() && with(|a| a.full) != Some(true) {
                    let b = (6.0 * s) as i32;
                    let hit = match (x < r.left + b, y < r.top + b, x >= r.right - b, y >= r.bottom - b) { (true, true, ..) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, _, true, true) => HTBOTTOMRIGHT, (true, ..) => HTLEFT, (_, true, ..) => HTTOP, (_, _, true, _) => HTRIGHT, (.., true) => HTBOTTOM, _ => 0 };
                    if hit != 0 { return Some(LRESULT(hit as isize)); }
                }
                let (u, v) = screen();
                // Windows shows its snap layouts over the maximise button.
                Some(LRESULT(match with(|a| a.caption(u, v)) { Some(1) => HTCAPTION, Some(2) => HTMAXBUTTON, _ => HTCLIENT } as isize))
            }
            WM_NCMOUSEMOVE => { let (x, y) = screen(); with(|a| a.moved(x, y)); let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 }); None }
            WM_NCMOUSELEAVE => { with(|a| a.left()); None }
            WM_NCLBUTTONDOWN if wp.0 as u32 == HTMAXBUTTON => DONE,
            WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => { with(|a| a.run(ui::Act::Win(1))); DONE }
            WM_GETMINMAXINFO => { let k = GetDpiForWindow(hwnd).max(96) as f32 / 96.0; (*(lp.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (ui::MIN.0 * k) as i32, y: (ui::MIN.1 * k) as i32 }; DONE }
            WM_SIZE => {
                let small = wp.0 as u32 == SIZE_MINIMIZED;
                with(|a| a.sleep(small));
                if small { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); } else { sized(hwnd); let _ = UpdateWindow(hwnd); }
                DONE
            }
            WM_EXITSIZEMOVE | WM_DESTROY => {
                let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(hwnd, &mut p);
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let plain = !IsZoomed(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
                with(|a| if !a.full { a.set.max = p.showCmd == SW_SHOWMAXIMIZED.0 as u32; if plain { a.set.rect = Some((r.left, r.top, r.right - r.left, r.bottom - r.top)); } a.save(); });
                if msg == WM_DESTROY { PostQuitMessage(0); }
                DONE
            }
            WM_DPICHANGED => { let r = *(lp.0 as *const RECT); let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); sized(hwnd); DONE }
            WM_SETTINGCHANGE | WM_THEMECHANGED => { with(|a| a.retheme()); None }
            WM_SETCURSOR if lp.0 as u32 & 0xffff == HTCLIENT => {
                let c = match with(|a| a.cursor.get()) { Some(1) => IDC_IBEAM, Some(2) => IDC_HAND, Some(3) => IDC_CROSS, Some(4) => IDC_SIZEWE, Some(5) => IDC_SIZENS, _ => IDC_ARROW };
                SetCursor(LoadCursorW(None, c).ok());
                Some(LRESULT(1))
            }
            WM_MOUSEMOVE => { let (x, y) = at(); with(|a| a.moved(x, y)); let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 }); DONE }
            WM_MOUSELEAVE => { with(|a| a.left()); DONE }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => { let (x, y) = at(); if with(|a| a.click(x, y, false)) == Some(true) { SetCapture(hwnd); } DONE }
            WM_LBUTTONUP => { with(|a| a.release()); let _ = ReleaseCapture(); DONE }
            WM_CAPTURECHANGED => { with(|a| if a.dragging() { a.release() }); DONE }
            WM_MBUTTONDOWN => { let (x, y) = at(); with(|a| a.middle(x, y)); DONE }
            WM_RBUTTONDOWN => { let (x, y) = at(); with(|a| a.click(x, y, true)); DONE }
            WM_XBUTTONUP => { with(|a| a.command(if wp.0 >> 16 & 1 == 1 { ui::C::Back } else { ui::C::Forward })); Some(LRESULT(1)) }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => { let d = (wp.0 >> 16) as u16 as i16 as f32 / 120.0; with(|a| a.wheel(d, wp.0 & 8 != 0, msg == WM_MOUSEHWHEEL || wp.0 & 4 != 0)); DONE }
            WM_KEYDOWN | WM_SYSKEYDOWN => { if with(|a| a.key(wp.0 as u16)) == Some(true) { return DONE; } None }
            WM_CHAR => { with(|a| a.typed(wp.0 as u16)); DONE }
            WM_SYSCHAR if wp.0 != 32 => DONE, // no beep for Alt shortcuts
            WM_IME_STARTCOMPOSITION => {
                if let Some(((x, y), s)) = with(|a| (a.caret(), a.gfx.s)) {
                    let c = ImmGetContext(hwnd);
                    let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: POINT { x: (x * s) as i32, y: (y * s) as i32 }, ..Default::default() });
                    let _ = ImmReleaseContext(hwnd, c);
                }
                None
            }
            WM_GETOBJECT if lp.0 as i32 == windows::Win32::UI::Accessibility::UiaRootObjectId => Some(access::provider(hwnd, wp, lp)),
            WM_CLOSE => { with(|a| a.quit()); DONE }
            WM_QUERYENDSESSION => { with(|a| a.autosave_books()); Some(LRESULT(1)) }
            _ => None,
        }
    }
}
