//! Windows services behind plain functions: pictures, clipboard, OCR, speech, printing, file dialogs, theme.
use std::ffi::c_void;
use std::time::Duration;
use windows::core::{w, Interface, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Res<T> = Result<T, String>;
pub fn e(x: impl std::fmt::Display) -> String { x.to_string() }

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn from_wide(b: &[u16]) -> String { String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]) }
/// Seconds of local time, for the days of the history.
pub fn now() -> u64 { unsafe { let t = windows::Win32::System::SystemInformation::GetLocalTime(); let mut f = Default::default(); let _ = windows::Win32::System::Time::SystemTimeToFileTime(&t, &mut f); ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) / 10_000_000 } }
/// The memory that only this program uses, in bytes.
pub fn memory() -> usize {
    use windows::Win32::System::ProcessStatus::*;
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    unsafe { let _ = GetProcessMemoryInfo(windows::Win32::System::Threading::GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32); }
    c.PagefileUsage
}
pub fn ticks() -> u64 { unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } }

/// One request over HTTPS, only when the reader asks for it. It carries no name and no identifier of this computer.
pub fn fetch(host: &str, path: &str, accept: &str) -> Res<Vec<u8>> {
    use windows::Win32::Networking::WinHttp::*;
    struct H(*mut c_void);
    impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { let _ = WinHttpCloseHandle(self.0); } } } }
    let ok = |h: *mut c_void| if h.is_null() { Err("No connection to the register".to_string()) } else { Ok(H(h)) };
    let lost = |_| "The register did not answer. Is this computer online?".to_string();
    let (host, path, accept) = (wide(host), wide(path), wide(&format!("Accept: {accept}")));
    unsafe {
        let s = ok(WinHttpOpen(w!("QuietReader"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        let _ = WinHttpSetTimeouts(s.0, 8000, 8000, 8000, 12000);
        let c = ok(WinHttpConnect(s.0, PCWSTR(host.as_ptr()), 443, 0))?;
        let r = ok(WinHttpOpenRequest(c.0, w!("GET"), PCWSTR(path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        WinHttpSendRequest(r.0, Some(&accept[..accept.len() - 1]), None, 0, 0, 0).map_err(lost)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(lost)?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as *mut c_void), &mut n, std::ptr::null_mut()).map_err(lost)?;
        match code { 200 => {} 404 => return Err("The register does not know this number".into()), _ => return Err(format!("The register answered with error {code}. Try again later.")) }
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as *mut c_void, b.len() as u32, &mut n).map_err(lost)?;
            if n == 0 { return Ok(out); }
            out.extend(&b[..n as usize]);
            if out.len() > 4 << 20 { return Err("The answer of the register is too long".into()); }
        }
    }
}

pub fn wic() -> windows::core::Result<IWICImagingFactory> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}
fn frame(f: &IWICImagingFactory, bytes: &[u8]) -> windows::core::Result<IWICBitmapFrameDecode> {
    unsafe {
        let s = SHCreateMemStream(Some(bytes)).ok_or(windows::core::Error::from(E_OUTOFMEMORY))?;
        f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)
    }
}
/// Decodes to `format`, scaled down (never up) to fit the box.
pub fn decode(bytes: &[u8], format: &GUID, max_w: u32, max_h: u32) -> windows::core::Result<(IWICFormatConverter, u32, u32)> {
    unsafe {
        let f = wic()?;
        let fr = frame(&f, bytes)?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h)?;
        let k = (max_w as f64 / w as f64).min(max_h as f64 / h as f64).min(1.0);
        let (tw, th) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
        let s = f.CreateBitmapScaler()?;
        s.Initialize(&fr, tw, th, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&s, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        Ok((c, tw, th))
    }
}
fn save_png(f: &IWICImagingFactory, src: &IWICBitmapSource) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let out = SHCreateMemStream(None).ok_or(windows::core::Error::from(E_OUTOFMEMORY))?;
        let enc = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&out, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        enc.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or(windows::core::Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.WriteSource(src, std::ptr::null())?;
        fr.Commit()?;
        enc.Commit()?;
        let mut st = STATSTG::default();
        out.Stat(&mut st, STATFLAG_NONAME)?;
        out.Seek(0, STREAM_SEEK_SET, None)?;
        let mut v = vec![0u8; st.cbSize as usize];
        let mut n = 0;
        out.Read(v.as_mut_ptr() as *mut c_void, v.len() as u32, Some(&mut n)).ok()?;
        v.truncate(n as usize);
        Ok(v)
    }
}
pub fn encode_png(bgra: &[u8], w: u32, h: u32) -> windows::core::Result<Vec<u8>> {
    let f = wic()?;
    let b = unsafe { f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, bgra)? };
    save_png(&f, &b.cast()?)
}
/// Any picture Windows can read, as PNG.
pub fn to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let (c, ..) = decode(bytes, &GUID_WICPixelFormat32bppBGRA, 16_000, 16_000).ok()?;
    save_png(&wic().ok()?, &c.cast().ok()?).ok()
}

fn theme_flag(name: PCWSTR) -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut c_void), Some(&mut n)); }
    v != 0
}
pub fn system_light() -> bool { theme_flag(w!("AppsUseLightTheme")) }
pub fn transparency() -> bool { theme_flag(w!("EnableTransparency")) }
pub fn motion() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut c_void), Default::default()); }
    on.as_bool()
}
pub fn high_contrast() -> bool {
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as *mut c_void), Default::default()).is_ok() && h.dwFlags.contains(HCF_HIGHCONTRASTON) }
}

pub fn open(target: &str) -> bool {
    let t = wide(target);
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL).0 as isize > 32 }
}
/// Lets the user choose another program for a file.
pub fn open_as(p: &std::path::Path) -> bool { let t = wide(&p.to_string_lossy()); unsafe { ShellExecuteW(None, w!("openas"), PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL).0 as isize > 32 } }
/// A Windows file dialog. `types` pairs a label with a pattern.
pub fn pick_file(hwnd: HWND, save: Option<&str>, types: &[(&str, &str)]) -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    unsafe {
        let d: IFileDialog = if save.is_some() { CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?.cast().ok()? }
            else { CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?.cast().ok()? };
        let w: Vec<(Vec<u16>, Vec<u16>)> = types.iter().map(|t| (wide(t.0), wide(t.1))).collect();
        let f: Vec<COMDLG_FILTERSPEC> = w.iter().map(|t| COMDLG_FILTERSPEC { pszName: PCWSTR(t.0.as_ptr()), pszSpec: PCWSTR(t.1.as_ptr()) }).collect();
        // No file types: a folder is wanted.
        if types.is_empty() { d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS).ok()?; } else { d.SetFileTypes(&f).ok()?; }
        if let Some(n) = save {
            let n = wide(n);
            d.SetFileName(PCWSTR(n.as_ptr())).ok()?;
            let ext = wide(types[0].1.trim_start_matches("*."));
            d.SetDefaultExtension(PCWSTR(ext.as_ptr())).ok()?;
        }
        d.Show(Some(hwnd)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s.map(Into::into)
    }
}

struct Open;
impl Open {
    fn new(hwnd: HWND) -> Option<Open> {
        // Another program may hold the clipboard for a moment.
        for i in 0..12 {
            if unsafe { OpenClipboard(Some(hwnd)) }.is_ok() { return Some(Open); }
            std::thread::sleep(Duration::from_millis(4 + i * 3));
        }
        None
    }
}
impl Drop for Open { fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; } }
fn put(f: u32, data: &[u8]) -> windows::core::Result<()> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1))?;
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() { let _ = GlobalFree(Some(h)); return Err(E_OUTOFMEMORY.into()); }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(h);
        if let Err(x) = SetClipboardData(f, Some(HANDLE(h.0))) { let _ = GlobalFree(Some(h)); return Err(x); }
        Ok(())
    }
}
fn png_to_dib(png: &[u8]) -> windows::core::Result<Vec<u8>> {
    let (c, w, h) = decode(png, &GUID_WICPixelFormat32bppBGRA, u32::MAX, u32::MAX)?;
    let row = w as usize * 4;
    let mut px = vec![0u8; row * h as usize];
    unsafe { c.CopyPixels(std::ptr::null(), row as u32, &mut px)?; }
    let head = BITMAPINFOHEADER { biSize: 40, biWidth: w as i32, biHeight: h as i32, biPlanes: 1, biBitCount: 32, biSizeImage: px.len() as u32, ..Default::default() };
    let mut out = Vec::with_capacity(40 + px.len());
    out.extend(unsafe { std::slice::from_raw_parts(&head as *const _ as *const u8, 40) });
    for r in px.chunks_exact(row).rev() { out.extend(r); } // bitmaps on the clipboard are stored bottom row first
    Ok(out)
}
pub fn cf_html(fragment: &str) -> Vec<u8> {
    let head = |a: usize, b: usize, c: usize, d: usize| format!("Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n");
    let n = head(0, 0, 0, 0).len();
    let (pre, post) = ("<html><body><!--StartFragment-->", "<!--EndFragment--></body></html>");
    let s = n + pre.len();
    let f = s + fragment.len();
    format!("{}{pre}{fragment}{post}", head(n, f + post.len(), s, f)).into_bytes()
}

fn format(n: PCWSTR) -> u32 { unsafe { RegisterClipboardFormatW(n) } }
/// Text, with an HTML version for programs that take one.
pub fn copy_text(hwnd: HWND, text: &str, html: Option<&str>) -> Res<()> {
    let _open = Open::new(hwnd).ok_or("Another program is using the clipboard")?;
    unsafe { EmptyClipboard().map_err(e)?; }
    put(13, &wide(&text.replace("\r\n", "\n").replace('\n', "\r\n")).iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>()).map_err(e)?;
    if let Some(h) = html { put(format(w!("HTML Format")), &cf_html(h)).map_err(e)?; }
    Ok(())
}
pub fn copy_png(hwnd: HWND, png: &[u8]) -> Res<()> {
    let dib = png_to_dib(png).map_err(e)?;
    let _open = Open::new(hwnd).ok_or("Another program is using the clipboard")?;
    unsafe { EmptyClipboard().map_err(e)?; }
    put(8, &dib).map_err(e)?;
    put(format(w!("PNG")), png).map_err(e)
}
pub fn png_of(px: &[u32], w: u32, h: u32) -> Res<Vec<u8>> { encode_png(&px.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>(), w, h).map_err(e) }

/// A name for a file that says nothing about it: the hash of its size, start and end.
pub fn fingerprint(p: &std::path::Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let n = f.metadata().ok()?.len();
    let mut b = n.to_le_bytes().to_vec();
    (&mut f).take(65536).read_to_end(&mut b).ok()?;
    if n > 131072 { f.seek(SeekFrom::End(-65536)).ok()?; }
    f.read_to_end(&mut b).ok()?;
    digest(&b)
}
pub fn digest(b: &[u8]) -> Option<String> {
    let mut h = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut h).ok().ok()?; }
    Some(h[..16].iter().map(|x| format!("{x:02x}")).collect())
}

/// Replaces a file in one step, so a crash or a full disk never leaves half a document.
pub fn replace_file(new: &std::path::Path, old: &std::path::Path) -> Res<()> {
    use windows::Win32::Storage::FileSystem::*;
    let (n, o) = (wide(&new.to_string_lossy()), wide(&old.to_string_lossy()));
    // ReplaceFile keeps the permissions and creation date of the old file.
    unsafe { ReplaceFileW(PCWSTR(o.as_ptr()), PCWSTR(n.as_ptr()), None, REPLACEFILE_IGNORE_MERGE_ERRORS, None, None).or_else(|_| MoveFileExW(PCWSTR(n.as_ptr()), PCWSTR(o.as_ptr()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)).map_err(e) }
}

/// The words of a picture with their boxes, line by line, in pixels.
pub type Words = Vec<Vec<(String, crate::glass::Rect)>>;
pub fn ocr(png: &[u8], lang: &str) -> Res<Words> {
    use windows::{Globalization::Language, Graphics::Imaging::BitmapDecoder, Media::Ocr::OcrEngine, Storage::Streams::*};
    let run = || -> windows::core::Result<Words> {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let s = InMemoryRandomAccessStream::new()?;
        let w = DataWriter::CreateDataWriter(&s)?;
        w.WriteBytes(png)?;
        w.StoreAsync()?.join()?;
        w.DetachStream()?;
        s.Seek(0)?;
        let bmp = BitmapDecoder::CreateAsync(&s)?.join()?.GetSoftwareBitmapAsync()?.join()?;
        let engine = if lang.is_empty() { OcrEngine::TryCreateFromUserProfileLanguages()? } else { OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&windows::core::HSTRING::from(lang))?)? };
        let r = engine.RecognizeAsync(&bmp)?.join()?;
        let mut out = vec![];
        for l in r.Lines()? {
            let mut line = vec![];
            for w in l.Words()? { let b = w.BoundingRect()?; line.push((w.Text()?.to_string_lossy(), crate::glass::Rect::new(b.X, b.Y, b.Width, b.Height))); }
            out.push(line);
        }
        Ok(out)
    };
    run().map_err(|x| format!("Text recognition is not available: {}", x.message()))
}
/// Languages whose text recognition is installed: tag and name.
pub fn ocr_languages() -> Vec<(String, String)> {
    use windows::Media::Ocr::OcrEngine;
    OcrEngine::AvailableRecognizerLanguages().map(|l| l.into_iter().filter_map(|x| Some((x.LanguageTag().ok()?.to_string_lossy(), x.DisplayName().ok()?.to_string_lossy()))).collect()).unwrap_or_default()
}

/// Reads one sentence at a time with a Windows voice and calls `next` when it ends.
pub struct Voice { player: windows::Media::Playback::MediaPlayer, synth: windows::Media::SpeechSynthesis::SpeechSynthesizer }
impl Voice {
    pub fn new(next: impl Fn() + Send + Sync + 'static) -> Res<Voice> {
        use windows::Media::{Playback::*, SpeechSynthesis::*};
        let run = || -> windows::core::Result<Voice> {
            let v = Voice { player: MediaPlayer::new()?, synth: SpeechSynthesizer::new()? };
            v.player.CommandManager()?.SetIsEnabled(false)?; // no media card in Windows with the text of the document
            v.player.MediaEnded(&windows::Foundation::TypedEventHandler::new(move |_, _| { next(); Ok(()) }))?;
            Ok(v)
        };
        run().map_err(|x| format!("Reading aloud is not available: {}", x.message()))
    }
    pub fn voices() -> Vec<(String, String, String)> {
        use windows::Media::SpeechSynthesis::SpeechSynthesizer;
        SpeechSynthesizer::AllVoices().map(|v| v.into_iter().filter_map(|x| Some((x.Id().ok()?.to_string_lossy(), x.DisplayName().ok()?.to_string_lossy(), x.Language().ok()?.to_string_lossy()))).collect()).unwrap_or_default()
    }
    /// `chosen` is used when it speaks the language of the text.
    pub fn say(&self, text: &str, lang: &str, chosen: &str, rate: f64) -> Res<()> {
        use windows::Media::{Core::MediaSource, SpeechSynthesis::SpeechSynthesizer};
        let run = || -> windows::core::Result<bool> {
            let mut pick = None;
            for v in SpeechSynthesizer::AllVoices()? { if v.Language()?.to_string_lossy().to_lowercase().starts_with(lang) && (pick.is_none() || v.Id()? == chosen) { pick = Some(v); } }
            let Some(v) = pick else { return Ok(false) };
            self.synth.SetVoice(&v)?;
            self.synth.Options()?.SetSpeakingRate(rate)?;
            let s = self.synth.SynthesizeTextToStreamAsync(&windows::core::HSTRING::from(text))?.join()?;
            self.player.SetSource(&MediaSource::CreateFromStream(&s, &s.ContentType()?)?)?;
            self.player.Play()?;
            Ok(true)
        };
        match run() { Ok(true) => Ok(()), Ok(false) => Err(format!("Windows has no {} voice. Add one in Settings, Time & language, Speech", match lang { "ar" => "Arabic", "fr" => "French", _ => "English" })), Err(x) => Err(format!("Reading aloud stopped: {}", x.message())) }
    }
}
impl Drop for Voice { fn drop(&mut self) { let _ = self.player.Close(); } }

/// The Windows print dialog. Gives the printer, the first and last page (from 1) and the copies.
pub fn print_dialog(hwnd: HWND, pages: u32, now: u32) -> Option<(isize, Vec<(u32, u32)>, u32)> {
    use windows::Win32::UI::Controls::Dialogs::*;
    let mut r = [PRINTPAGERANGE { nFromPage: now, nToPage: now }; 16];
    let mut p = PRINTDLGEXW { lStructSize: size_of::<PRINTDLGEXW>() as u32, hwndOwner: hwnd, Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOSELECTION, nPageRanges: 0, nMaxPageRanges: 16, lpPageRanges: r.as_mut_ptr(), nMinPage: 1, nMaxPage: pages, nCopies: 1, nStartPage: START_PAGE_GENERAL, ..Default::default() };
    unsafe {
        PrintDlgExW(&mut p).ok()?;
        for h in [p.hDevMode, p.hDevNames] { let _ = GlobalFree(Some(h)); }
        if p.dwResultAction != PD_RESULT_PRINT || p.hDC.is_invalid() { return None; }
        let list = if (p.Flags & PD_CURRENTPAGE).0 != 0 { vec![(now, now)] } else if (p.Flags & PD_PAGENUMS).0 != 0 { r[..p.nPageRanges as usize].iter().map(|r| (r.nFromPage.clamp(1, pages), r.nToPage.clamp(1, pages))).collect() } else { vec![(1, pages)] };
        Some((p.hDC.0 as isize, list, p.nCopies.max(1)))
    }
}

pub fn paste_text(hwnd: HWND) -> Option<String> {
    let _open = Open::new(hwnd)?;
    unsafe {
        let h = HGLOBAL(GetClipboardData(13).ok()?.0);
        let p = GlobalLock(h) as *const u16;
        if p.is_null() { return None; }
        let t = from_wide(std::slice::from_raw_parts(p, GlobalSize(h) / 2));
        let _ = GlobalUnlock(h);
        Some(t)
    }
}
/// Puts the program in the "Open with" menu of Windows, for this user only.
fn menu_key(exe: &std::path::Path) -> String { format!("Software\\Classes\\Applications\\{}", exe.file_name().unwrap_or_default().to_string_lossy()) }
pub fn unregister() -> Res<()> {
    let k = wide(&menu_key(&std::env::current_exe().map_err(e)?));
    unsafe {
        let r = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()));
        if r != ERROR_FILE_NOT_FOUND { r.ok().map_err(e)?; }
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}
pub fn register(types: &[&str]) -> Res<()> {
    let exe = std::env::current_exe().map_err(e)?;
    let base = menu_key(&exe);
    let set = |key: String, name: &str, v: &str| -> Res<()> { let (k, n, v) = (wide(&key), wide(name), wide(v)); unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(n.as_ptr()), REG_SZ.0, Some(v.as_ptr() as *const _), v.len() as u32 * 2) }.ok().map_err(e) };
    set(format!("{base}\\shell\\open\\command"), "", &format!("\"{}\" \"%1\"", exe.display()))?;
    set(base.clone(), "FriendlyAppName", "Quiet Reader")?;
    for t in types { set(format!("{base}\\SupportedTypes"), &format!(".{t}"), "")?; }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None); }
    Ok(())
}

/// Every installed font: its name in Windows and its file.
pub fn fonts() -> Vec<(String, std::path::PathBuf)> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default()).join("Fonts");
    let mut out = vec![];
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        unsafe {
            let mut k = HKEY::default();
            if RegOpenKeyExW(root, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts"), None, KEY_READ, &mut k).is_err() { continue; }
            for i in 0.. {
                let (mut n, mut nl, mut v, mut vl) = ([0u16; 512], 512u32, [0u16; 1024], 2048u32);
                let r = RegEnumValueW(k, i, Some(windows::core::PWSTR(n.as_mut_ptr())), &mut nl, None, None, Some(v.as_mut_ptr() as *mut u8), Some(&mut vl));
                if r == ERROR_MORE_DATA { continue; }
                if r.is_err() { break; }
                // A plain file name is in the Fonts folder, a font of one user has its full path.
                out.push((from_wide(&n), dir.join(from_wide(&v))));
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Muted, so it can run at any time.
    #[test]
    #[ignore]
    fn speaks_and_says_when_it_is_done() {
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let v = Voice::new(move || { let _ = tx.lock().unwrap().send(()); }).unwrap();
        v.player.SetIsMuted(true).unwrap();
        println!("{:?}", Voice::voices().iter().map(|v| (&v.1, &v.2)).collect::<Vec<_>>());
        v.say("One.", "en", "", 2.0).unwrap();
        rx.recv_timeout(Duration::from_secs(20)).unwrap();
    }
    /// Runs on a window station of its own, so the real clipboard is never touched. Run alone: `--ignored copies`.
    #[test]
    #[ignore]
    fn copies_text_and_tables() {
        unsafe extern "system" { fn CreateWindowStationW(n: *const u16, f: u32, a: u32, s: *const c_void) -> isize; fn SetProcessWindowStation(h: isize) -> i32; }
        unsafe { let h = CreateWindowStationW(std::ptr::null(), 0, 0x37f, std::ptr::null()); assert!(h != 0 && SetProcessWindowStation(h) != 0); }
        let none = HWND::default();
        copy_text(none, "caf\u{e9} \u{643}\u{62a}\u{627}\u{628}", Some("<table><tr><td>caf\u{e9}</td></tr></table>")).unwrap();
        assert_eq!(paste_text(none).as_deref(), Some("caf\u{e9} \u{643}\u{62a}\u{627}\u{628}"));
        let html = String::from_utf8(cf_html("<b>\u{e9}</b>")).unwrap();
        let n = |k: &str| html.split(k).nth(1).unwrap()[..10].parse::<usize>().unwrap();
        assert_eq!(&html[n("StartFragment:")..n("EndFragment:")], "<b>\u{e9}</b>");
    }
}
