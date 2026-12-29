//! Turns any supported file into something MuPDF opens: the file itself, or bytes made from it.
use crate::sys::{e, Res};
use std::io::{Cursor, Read, Write};
use std::path::Path;

pub enum Source { File, Bytes(Vec<u8>, &'static str) }

/// Label, extensions. Used by the Open dialog, folder search and the README.
pub const KINDS: [(&str, &str); 6] = [
    ("PDF and pages", "pdf ai fdf pclm xps oxps svg djvu djv ps eps dvi"),
    ("E-books", "epub kepub mobi azw azw3 azw4 prc kf8 pdb updb fb2 fbz lit lrf lrs rb snb tcr pml pmlz chm htmlz txtz oeb opf"),
    ("Comics and archives", "cbz cbr cb7 cbt cbc zip rar 7z tar"),
    ("Office", "docx xlsx pptx doc dot xls xlt ppt pps pot hwpx odt rtf"),
    ("Text", "txt text log nfo md markdown textile csv json tex html htm xhtml xhtm xml"),
    ("Images", "png jpg jpeg jpe jfif gif bmp dib tif tiff webp heic heif avif jxl ico dds jp2 j2k jpx jxr hdp wdp jb2 jbig2 psd pnm pbm pgm ppm pam pfm pkm"),
];
pub fn all_types() -> Vec<&'static str> { KINDS.iter().flat_map(|k| k.1.split(' ')).collect() }
pub fn known(ext: &str) -> bool { KINDS.iter().any(|k| k.1.split(' ').any(|x| x == ext)) }
/// Pages that are pictures keep their colours in the dark and sepia page modes.
pub fn is_picture(ext: &str) -> bool { [2, 5].iter().any(|i| KINDS[*i].1.split(' ').any(|x| x == ext)) }

pub fn ext_of(p: &Path) -> String {
    let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    if n.ends_with(".fb2.zip") { return "fbz".into(); }
    if n.ends_with(".kepub.epub") { return "kepub".into(); }
    n.rsplit_once('.').map_or(String::new(), |x| x.1.into())
}

/// The real type when the first bytes say so, or the extension.
fn sniff(head: &[u8], ext: &str) -> String {
    let at = |i: usize, s: &[u8]| head.get(i..i + s.len()) == Some(s);
    let zip = at(0, b"PK\x03\x04");
    if at(60, b"BOOKMOBI") { return if ext == "azw4" { "azw4" } else { "mobi" }.into(); }
    if head.windows(5).take(1024).any(|w| w == b"%PDF-") { return "pdf".into(); }
    if at(0, b"Rar!\x1a\x07") { return "cbr".into(); }
    if at(0, b"7z\xbc\xaf\x27\x1c") { return "cb7".into(); }
    if at(0, b"AT&TFORM") { return "djvu".into(); }
    if at(0, b"ITSF") { return "chm".into(); }
    if at(0, b"ITOLITLS") { return "lit".into(); }
    if at(0, b"{\\rtf") { return "rtf".into(); }
    if at(0, b"%!PS") || at(0, b"\x04%!PS") || at(0, b"\xc5\xd0\xd3\xc6") { return "ps".into(); }
    if zip && at(30, b"mimetypeapplication/epub+zip") && ext != "kepub" { return "epub".into(); }
    if zip && at(30, b"mimetypeapplication/vnd.oasis.opendocument.text") { return "odt".into(); }
    if zip && matches!(ext, "cbr" | "cb7" | "rar" | "7z") { return "cbz".into(); }
    if zip && ext == "fb2" { return "fbz".into(); }
    ext.into()
}

pub fn load(path: &Path) -> Res<Source> {
    let mut head = vec![];
    std::fs::File::open(path).map_err(e)?.take(4096).read_to_end(&mut head).map_err(e)?;
    if head.is_empty() { return Err("This file is empty".into()); }
    let ext = sniff(&head, &ext_of(path));
    if let Some(who) = lock(path, &head, &ext) { return Err(format!("This book is locked by {who}, and only that shop's own app can open it.")); }
    let read = || std::fs::read(path).map_err(e);
    Ok(match ext.as_str() {
        "pdf" | "ai" | "epub" | "kepub" | "xps" | "oxps" | "svg" | "hwpx" | "html" | "htm" | "xhtml" | "xhtm" | "xml" | "txt" | "text" | "log" if ext_of(path) == ext => Source::File,
        "pdf" => Source::Bytes(read()?, "application/pdf"),
        "epub" | "kepub" => Source::Bytes(read()?, "application/epub+zip"),
        "azw4" => {
            let b = read()?;
            let find = |n: &[u8]| b.windows(n.len()).position(|w| w == n);
            let (from, to) = (find(b"%PDF").ok_or("There is no PDF inside this AZW4 file")?, b.windows(5).rposition(|w| w == b"%%EOF").map_or(b.len(), |i| i + 5));
            Source::Bytes(b.get(from..to).ok_or("The PDF inside this AZW4 file is damaged")?.to_vec(), "application/pdf")
        }
        "djvu" | "djv" => {
            let doc = djvu_rs::DjVuDocument::parse(&read()?).map_err(e)?;
            Source::Bytes(djvu_rs::pdf::djvu_to_pdf(&doc, &Default::default()).map_err(e)?, "application/pdf")
        }
        "cbz" | "zip" | "cbr" | "rar" | "cb7" | "7z" | "cbt" | "tar" | "cbc" => Source::Bytes(comic(read()?, &ext)?, "application/x-cbz"),
        "ico" if let Some(b) = icon(&read()?) => Source::Bytes(b, "image/png"),
        "ps" | "eps" => Source::Bytes(postscript(&read()?)?, "application/pdf"),
        "dvi" => Source::Bytes(dvi(path)?, "application/pdf"),
        "docx" | "xlsx" | "pptx" | "doc" | "dot" | "xls" | "xlt" | "ppt" | "pps" | "pot" => Source::Bytes(office(read()?, &ext)?.into_bytes(), "application/xhtml+xml"),
        "odt" => Source::Bytes(odt(&read()?)?.into_bytes(), "application/xhtml+xml"),
        "webp" | "heic" | "heif" | "avif" | "jxl" | "ico" | "dds" | "dib" => Source::Bytes(picture(&read()?).ok_or(if ext == "jxl" { "This picture is damaged and cannot be read" } else { "Windows has no decoder for this picture. The free image extensions in the Microsoft Store add one" })?, "image/png"),
        "nfo" | "textile" | "csv" | "json" | "tex" => Source::Bytes(read()?, "a.txt"),
        "fb2" | "mobi" | "azw" | "azw3" | "prc" | "kf8" | "pdb" | "updb" | "fbz" | "lit" | "lrf" | "lrs" | "rb" | "snb" | "tcr" | "pml" | "pmlz" | "chm" | "htmlz" | "txtz" | "oeb" | "opf" | "rtf" | "md" | "markdown" => {
            let b = read()?;
            Source::Bytes(book(&b, &ext)?, "application/epub+zip")
        }
        _ if known(&ext) => Source::File,
        "" => return Err("This file has no extension, and its type is not recognised".into()),
        _ => return Err(format!(".{ext} files are not supported")),
    })
}

/// Who locked a book with DRM. The lock is only recognised, never opened.
fn lock(path: &Path, head: &[u8], ext: &str) -> Option<&'static str> {
    if head.starts_with(b"\xeaDRMION\xee") || head.starts_with(b"TPZ") { return Some("Amazon Kindle"); }
    if ext == "acsm" { return Some("Adobe Digital Editions"); }
    if ext == "mobi" {
        // The encryption field of the first record: 0 means a free book.
        use std::io::{Seek, SeekFrom};
        let from = u32::from_be_bytes(head.get(78..82)?.try_into().ok()?) as u64 + 12;
        let (mut f, mut b) = (std::fs::File::open(path).ok()?, [0u8; 2]);
        f.seek(SeekFrom::Start(from)).ok()?;
        f.read_exact(&mut b).ok()?;
        return (b != [0, 0]).then_some("Amazon Kindle");
    }
    if !matches!(ext, "epub" | "kepub" | "ibooks") { return None; }
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    if z.index_for_name("META-INF/license.lcpl").is_some() { return Some("Readium LCP"); }
    if z.index_for_name("META-INF/sinf.xml").is_some() { return Some("Apple Books"); }
    let mut x = String::new();
    z.by_name("META-INF/encryption.xml").ok()?.take(1 << 24).read_to_string(&mut x).ok()?;
    locks_text(&x).then(|| if z.index_for_name("META-INF/rights.xml").is_some() { "Adobe Digital Editions" } else { "a shop's DRM" })
}
/// Many free books scramble only their fonts, which is not a lock.
fn locks_text(x: &str) -> bool { x.split("EncryptedData").any(|d| d.contains("CipherReference") && !d.contains("http://www.idpf.org/2008/embedding") && !d.contains("http://ns.adobe.com/pdf/enc#RC")) }

/// JPEG XL has its own decoder here; for the others Windows has one.
fn picture(b: &[u8]) -> Option<Vec<u8>> {
    if b.starts_with(b"\xff\x0a") || b.starts_with(b"\0\0\0\x0cJXL ") { return std::panic::catch_unwind(|| jxl(b)).ok()?; }
    crate::sys::to_png(b)
}
fn jxl(b: &[u8]) -> Option<Vec<u8>> {
    let mut i = jxl_oxide::JxlImage::builder().read(Cursor::new(b)).ok()?;
    i.request_color_encoding(jxl_oxide::EnumColourEncoding::srgb(jxl_oxide::RenderingIntent::Relative));
    let f = i.render_frame(0).ok()?;
    let mut s = f.stream();
    let (w, h, n) = (s.width(), s.height(), s.channels() as usize);
    if n == 0 || w as u64 * h as u64 > 200_000_000 { return None; }
    let mut px = vec![0u8; w as usize * h as usize * n];
    s.write_to_buffer(&mut px);
    let out: Vec<u8> = px.chunks_exact(n).flat_map(|p| match n { 1 => [p[0], p[0], p[0], 255], 2 => [p[0], p[0], p[0], p[1]], 3 => [p[2], p[1], p[0], 255], _ => [p[2], p[1], p[0], p[3]] }).collect();
    crate::sys::encode_png(&out, w, h).ok()
}

/// PostScript is a program, so it runs without access to the user's files.
fn postscript(b: &[u8]) -> Res<Vec<u8>> {
    std::panic::catch_unwind(|| {
        let mut i = stet::Interpreter::builder().safer().suppress_output().keep_partial_pages().build();
        // A program may run for ever.
        i.context().set_timeout(Some(std::time::Duration::from_secs(60)));
        let pdf = i.render_to_pdf(b, 300.0).map_err(e)?;
        if pdf.is_empty() { Err("There are no pages in this PostScript file".into()) } else { Ok(pdf) }
    }).unwrap_or_else(|_| Err("This PostScript file is damaged and cannot be read".into()))
}

/// Word, Excel and PowerPoint, old and new. MuPDF opens the new ones too, but loses their tables, bold letters and pictures.
fn office(b: Vec<u8>, ext: &str) -> Res<String> {
    use office_oxide::{ir_render::{HtmlOptions, ImageEmbed}, Document, DocumentFormat as F};
    let f = match ext { "docx" => F::Docx, "xlsx" => F::Xlsx, "pptx" => F::Pptx, "doc" | "dot" => F::Doc, "xls" | "xlt" => F::Xls, _ => F::Ppt };
    let html = std::panic::catch_unwind(|| Document::from_reader(Cursor::new(b), f).map(|d| d.to_html_with(HtmlOptions { image_embed: ImageEmbed::Base64 }))).ok().and_then(Result::ok).ok_or("This Office file is damaged or has a password")?;
    // A new slide or sheet starts a new page.
    let page = if matches!(f, F::Doc | F::Docx) { "" } else { "hr{border:0;page-break-after:always}" };
    Ok(format!("<html><head><style>table{{border-collapse:collapse}}td,th{{border:1px solid #888;padding:4px}}td p,th p{{margin:0}}p{{margin:0 0 .6em}}{page}</style></head><body>{}</body></html>", rtl(&sizes(&html, if matches!(f, F::Ppt | F::Pptx) { 24.0 } else { 11.0 }))))
}
/// Sizes in points become parts of the reader's own letter size. `base` is the usual size. Headings keep theirs.
fn sizes(html: &str, base: f32) -> String {
    let mut it = html.split("font-size:");
    let mut out = it.next().unwrap_or("").to_string();
    let (mut head, mut before) = (false, out.clone());
    for p in it {
        let last = |t: &str| (1..7).filter_map(|n| before.rfind(&format!("<{t}h{n}"))).max();
        let (open, close) = (last(""), last("/"));
        if open.is_some() || close.is_some() { head = open > close; }
        let n = p.split_once("pt").and_then(|(n, rest)| Some((n.parse::<f32>().ok()?, rest))).filter(|_| before.rfind('<') > before.rfind('>'));
        let rest = match n { Some((_, rest)) if head => { out += "font-size:1em"; rest } Some((n, rest)) => { out += &format!("font-size:{:.2}em", (n / base).clamp(0.6, 3.0)); rest } None => { out += "font-size:"; p } };
        out += rest;
        before = p.into();
    }
    out
}
/// Arabic and Hebrew paragraphs start on the right.
fn rtl(html: &str) -> String {
    let mut it = html.split("<p>");
    let mut out = it.next().unwrap_or("").to_string();
    for p in it { out += if crate::text::is_rtl(p.split("</p>").next().unwrap_or("")) { "<p dir=\"rtl\">" } else { "<p>" }; out += p; }
    out
}

/// A DVI file needs the fonts of a TeX system, and that system brings the converter too.
fn dvi(path: &Path) -> Res<Vec<u8>> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).chain(["LOCALAPPDATA", "ProgramFiles"].iter().filter_map(|v| Some(Path::new(&std::env::var_os(v)?).join(if *v == "LOCALAPPDATA" { "Programs/MiKTeX/miktex/bin/x64" } else { "MiKTeX/miktex/bin/x64" }))))
        .filter(|d| d.is_absolute()).map(|d| d.join("dvipdfmx.exe")).find(|p| p.is_file()).ok_or("A DVI file needs the fonts of a TeX system. Install MiKTeX or TeX Live, then open it again")?;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let out = std::env::temp_dir().join(format!("quiet-reader-{}-{}.pdf", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let mut run = std::process::Command::new(exe).arg("-q").arg("-o").arg(&out).arg(path).current_dir(std::env::temp_dir()).creation_flags(0x0800_0000).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map_err(e)?;
    for _ in 0..600 { if run.try_wait().map_err(e)?.is_some() { break; } std::thread::sleep(std::time::Duration::from_millis(100)); }
    if run.try_wait().map_err(e)?.is_none() { let _ = run.kill(); let _ = run.wait(); }
    let b = std::fs::read(&out);
    let _ = std::fs::remove_file(&out);
    b.ok().filter(|b| b.starts_with(b"%PDF")).ok_or("The TeX system could not convert this DVI file".into())
}

fn book(b: &[u8], ext: &str) -> Res<Vec<u8>> {
    use eruditio::{EruditioParser, Format, Pipeline};
    // A damaged book must give a message, not end the program.
    std::panic::catch_unwind(|| {
        let mut book = EruditioParser::parse(&mut Cursor::new(b), Some(ext)).map_err(e)?;
        let pics: Vec<String> = book.manifest.iter().filter(|i| i.href.starts_with("images/")).map(|i| i.href.clone()).collect();
        let covers: Vec<(String, String)> = book.manifest.iter().filter(|i| i.href.ends_with(".svg")).filter_map(|i| {
            let t = i.data.as_text().map(String::from).or_else(|| Some(String::from_utf8_lossy(i.data.as_bytes()?).into_owned()))?;
            Some((format!("src=\"{}\"", i.href), format!("src=\"{}\"", pics.get(kindle_picture(&t)?)?)))
        }).collect();
        if !covers.is_empty() { for i in book.manifest.iter_mut() { if let eruditio::domain::ManifestData::Text(t) = &mut i.data { for (a, b) in &covers { if t.contains(a) { *t = t.replace(a, b); } } } } }
        let mut out = vec![];
        Pipeline::new().write(Format::Epub, &book, &mut out).map_err(e)?;
        Ok(out)
    }).unwrap_or_else(|_| Err("This book is damaged and cannot be read".into()))
}

/// Kindle wraps a cover in a drawing that only names a picture, which the library leaves out. The place of that picture, counted from 0.
fn kindle_picture(svg: &str) -> Option<usize> {
    let mut l = svg.split("kindle:embed:").skip(1);
    let code = l.next()?;
    if l.next().is_some() { return None; }
    usize::from_str_radix(code.split(|c: char| !c.is_ascii_alphanumeric()).next()?, 32).ok()?.checked_sub(1)
}

// ---------------------------------------------------------------- comics

const MAX: u64 = 4 << 30; // an unpacked archive larger than this is refused

type Files = Vec<(String, Vec<u8>)>;
fn unpack(b: Vec<u8>, ext: &str) -> Res<Files> {
    let want = |n: &str| { let x = ext_of(Path::new(n)); !n.contains("__MACOSX") && (is_picture(&x) || x == "pdf") };
    let mut out: Files = vec![];
    let mut total = 0u64;
    let mut room = |n: u64| { total += n; if total > MAX { Err("This archive is too large to open".to_string()) } else { Ok(()) } };
    match ext {
        "cbr" | "rar" => {
            let mut a = rar_reader::Archive::new(Cursor::new(b)).map_err(e)?;
            let names: Vec<String> = a.entries().iter().map(|x| x.name.to_string()).collect();
            for (i, n) in names.into_iter().enumerate() { if want(&n) { let d = a.extract_to_vec(i).map_err(e)?; room(d.len() as u64)?; out.push((n, d)); } }
        }
        "cb7" | "7z" => {
            let mut a = sevenz_rust2::ArchiveReader::new(Cursor::new(b), sevenz_rust2::Password::empty()).map_err(e)?;
            let mut bad = None;
            a.for_each_entries(|f, r| {
                if !f.is_directory() && want(f.name()) {
                    if let Err(x) = room(f.size()) { bad = Some(x); return Ok(false); }
                    let mut d = vec![];
                    r.take(MAX).read_to_end(&mut d)?;
                    out.push((f.name().to_string(), d));
                } else { std::io::copy(r, &mut std::io::sink())?; }
                Ok(true)
            }).map_err(e)?;
            if let Some(x) = bad { return Err(x); }
        }
        "cbt" | "tar" => {
            // Tar is 512-byte headers, each followed by its file.
            let text = |b: &[u8]| String::from_utf8_lossy(b).trim_end_matches('\0').trim().to_string();
            let mut i = 0;
            while let Some(h) = b.get(i..i + 512) {
                if h[0] == 0 { break; }
                let n = usize::from_str_radix(text(&h[124..136]).trim_matches(['\0', ' ']), 8).map_err(|_| "This archive is damaged")?;
                let d = b.get(i + 512..i + 512 + n).ok_or("This archive is damaged")?;
                let name = text(&h[..100]);
                if matches!(h[156], 0 | b'0') && want(&name) { out.push((name, d.to_vec())); }
                i += 512 + n.div_ceil(512) * 512;
            }
        }
        _ => {
            let mut a = zip::ZipArchive::new(Cursor::new(b)).map_err(e)?;
            for i in 0..a.len() {
                let f = a.by_index(i).map_err(e)?;
                let n = f.name().to_string();
                if f.is_dir() || !want(&n) { continue; }
                room(f.size())?;
                let mut d = vec![];
                f.take(MAX).read_to_end(&mut d).map_err(e)?;
                out.push((n, d));
            }
        }
    }
    Ok(out)
}

/// Any comic archive as a plain CBZ with its pages in reading order.
fn comic(b: Vec<u8>, ext: &str) -> Res<Vec<u8>> {
    let mut files = unpack(b, ext)?;
    files.sort_by_cached_key(|f| natural(&f.0));
    // A collection (CBC) holds whole comics.
    let mut flat: Files = vec![];
    for (n, d) in files {
        let x = ext_of(Path::new(&n));
        if matches!(x.as_str(), "cbz" | "cbr" | "cb7" | "cbt" | "zip" | "rar" | "7z" | "tar") {
            let mut inner = unpack(d, &sniff_archive(&x))?;
            inner.sort_by_cached_key(|f| natural(&f.0));
            flat.extend(inner.into_iter().filter(|f| !matches!(ext_of(Path::new(&f.0)).as_str(), "cbz" | "cbr" | "cb7" | "cbt" | "zip" | "rar" | "7z" | "tar" | "pdf")));
        } else if x != "pdf" { flat.push((n, d)); }
    }
    if flat.is_empty() { return Err("There are no pictures in this archive".into()); }
    // Formats that only Windows decodes become PNG, a few at a time.
    std::thread::scope(|s| for part in { let n = flat.len().div_ceil(4); flat.chunks_mut(n) } {
        s.spawn(move || for (n, d) in part { if matches!(ext_of(Path::new(n)).as_str(), "webp" | "avif" | "heic" | "heif" | "jxl" | "ico") && let Some(p) = picture(d) { *d = p; n.push_str(".png"); } });
    });
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (i, (n, d)) in flat.iter().enumerate() {
        z.start_file(format!("{i:06}.{}", ext_of(Path::new(n))), opt).map_err(e)?;
        z.write_all(d).map_err(e)?;
    }
    Ok(z.finish().map_err(e)?.into_inner())
}
fn sniff_archive(x: &str) -> String { match x { "rar" => "cbr", "7z" => "cb7", "tar" => "cbt", "zip" => "cbz", x => x }.into() }

/// "page 10" after "page 9".
pub fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out = vec![];
    let mut it = s.chars().peekable();
    while it.peek().is_some() {
        let mut t = String::new();
        while let Some(c) = it.next_if(|c| !c.is_ascii_digit()) { t.extend(c.to_lowercase()); }
        let mut n = 0u64;
        while let Some(c) = it.next_if(|c| c.is_ascii_digit()) { n = n.saturating_mul(10).saturating_add(c as u64 - 48); }
        out.push((n, t));
    }
    // Text before the number decides first.
    out.into_iter().map(|(n, t)| (0, t, n)).flat_map(|(z, t, n)| [(z, t), (n, String::new())]).collect()
}

/// The largest picture of an icon, when it is a PNG. Windows decodes the older kind.
fn icon(b: &[u8]) -> Option<Vec<u8>> {
    let n = |i: usize| b.get(i..i + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap()) as usize);
    let best = (0..*b.get(4)? as usize).map(|i| 6 + 16 * i).max_by_key(|i| n(i + 8))?;
    b.get(n(best + 12)..n(best + 12).checked_add(n(best + 8))?).filter(|x| x.starts_with(b"\x89PNG")).map(|x| x.to_vec())
}

// ---------------------------------------------------------------- OpenDocument text

fn xml_text(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }

/// OpenDocument text as XHTML with its headings, paragraphs, lists, tables, links and pictures.
fn odt(b: &[u8]) -> Res<String> {
    use std::fmt::Write;
    let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(e)?;
    let mut part = |n: &str| -> Res<Vec<u8>> { let mut d = vec![]; z.by_name(n).map_err(e)?.take(MAX).read_to_end(&mut d).map_err(e)?; Ok(d) };
    let xml = String::from_utf8_lossy(&part("content.xml")?).into_owned();
    let body = xml.find("<office:text").map_or("", |i| &xml[i..]);
    let mut out = String::from("<html><head><style>table{border-collapse:collapse}td{border:1px solid #888;padding:4px}p{margin:0 0 .6em}</style></head><body>");
    let attr = |tag: &str, k: &str| tag.find(&format!("{k}=\"")).and_then(|i| { let s = &tag[i + k.len() + 2..]; s.find('"').map(|j| s[..j].to_string()) });
    let mut skip = 0; // inside tracked changes, notes of the author or form data
    for piece in body.split('<').skip(1) {
        let Some((tag, text)) = piece.split_once('>') else { continue };
        let close = tag.starts_with('/');
        let empty = tag.ends_with('/');
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
        if matches!(name, "text:tracked-changes" | "office:annotation" | "office:forms" | "text:sequence-decls") && !empty { if close { skip -= 1; if skip == 0 { out += text; } continue; } else { skip += 1; } }
        if skip > 0 { continue; }
        let html = match name {
            "text:p" => "p", "text:list" => "ul", "text:list-item" => "li", "table:table" => "table", "table:table-row" => "tr", "table:table-cell" => "td", "text:span" => "span", "text:note-citation" => "sup",
            "text:h" => { // the end tag has no level, so headings are closed by matching the last open one
                if close { let i = out.rfind("<h").unwrap_or(0); let l = out[i..].chars().nth(2).unwrap_or('1'); let _ = write!(out, "</h{l}>"); }
                else { let l = attr(tag, "text:outline-level").and_then(|x| x.parse::<u8>().ok()).unwrap_or(1).clamp(1, 6); let _ = write!(out, "<h{l}>"); }
                ""
            }
            "text:a" => { if close { out += "</a>"; } else { let _ = write!(out, "<a href=\"{}\">", attr(tag, "xlink:href").unwrap_or_default()); } "" }
            "text:line-break" => { out += "<br/>"; "" }
            "text:tab" => { out += "&#160;&#160;&#160; "; "" }
            "text:s" => { out += &"&#160;".repeat(attr(tag, "text:c").and_then(|x| x.parse().ok()).unwrap_or(1usize).min(200)); "" }
            "draw:image" if !close => {
                if let Some(d) = attr(tag, "xlink:href").and_then(|h| part(&h).ok()).and_then(|d| if d.starts_with(b"\x89PNG") || d.starts_with(b"\xff\xd8") { Some(d) } else { crate::sys::to_png(&d) }) {
                    let _ = write!(out, "<img src=\"data:image/{};base64,{}\"/>", if d[0] == 0x89 { "png" } else { "jpeg" }, base64(&d));
                }
                ""
            }
            _ => "",
        };
        if !html.is_empty() { let _ = write!(out, "<{}{html}{}>", if close { "/" } else { "" }, if empty { "/" } else { "" }); }
        out += text;
    }
    Ok(rtl(&out) + "</body></html>")
}
fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).flat_map(|c| { let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32; (0..4).map(move |i| if i > c.len() { '=' } else { A[(n >> (18 - 6 * i) & 63) as usize] as char }) }).collect()
}

/// A Word file made of (style, text) paragraphs. Used to export notes.
pub fn docx(paras: &[(&str, String)]) -> Res<Vec<u8>> {
    let mut body = String::new();
    for (style, t) in paras {
        let p = match *style { "h1" => "<w:spacing w:after=\"160\"/>", "h2" => "<w:keepNext/><w:spacing w:before=\"320\" w:after=\"80\"/>", "quote" => "<w:spacing w:after=\"60\"/><w:ind w:left=\"360\"/><w:jc w:val=\"both\"/>", _ => "<w:spacing w:after=\"160\"/><w:ind w:left=\"360\"/><w:jc w:val=\"both\"/>" };
        let r = match *style { "h1" => "<w:b/><w:sz w:val=\"36\"/><w:szCs w:val=\"36\"/>", "h2" => "<w:b/><w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/>", "quote" => "<w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/>", _ => "<w:i/><w:color w:val=\"485A72\"/><w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/>" };
        let rtl = crate::text::is_rtl(t);
        body += &format!("<w:p><w:pPr>{}{p}</w:pPr><w:r><w:rPr>{r}{}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", if rtl { "<w:bidi/>" } else { "" }, if rtl { "<w:rtl/>" } else { "" }, xml_text(t));
    }
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (n, t) in [
        ("[Content_Types].xml", format!("{head}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>")),
        ("_rels/.rels", format!("{head}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"r1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>")),
        ("word/document.xml", format!("{head}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>")),
    ] {
        z.start_file(n, zip::write::SimpleFileOptions::default()).map_err(e)?;
        z.write_all(t.as_bytes()).map_err(e)?;
    }
    Ok(z.finish().map_err(e)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_fonts_come_back_whole() {
        let f = stet::embedded_resources::unpack_fonts();
        // FNV of the 35 files as stet ships them
        let h = f.iter().flat_map(|f| f.1.iter()).fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
        assert_eq!((f.len(), h), (35, 0xc595beab1098b9fb));
    }
    fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, d) in files { z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(d).unwrap(); }
        z.finish().unwrap().into_inner()
    }
    #[test]
    fn comic_pages_are_in_reading_order() {
        let b = zipped(&[("p10.png", b"c"), ("p9.png", b"b"), ("notes.txt", b"x"), ("cover.jpg", b"a")]);
        let mut z = zip::ZipArchive::new(Cursor::new(comic(b, "cbz").unwrap())).unwrap();
        let got: Vec<String> = (0..z.len()).map(|i| { let mut s = String::new(); z.by_index(i).unwrap().read_to_string(&mut s).unwrap(); s }).collect();
        assert_eq!(got, ["a", "b", "c"]);
        assert!(comic(zipped(&[("a.txt", b"x")]), "zip").is_err());
    }
    #[test]
    fn types_come_from_the_content() {
        assert_eq!(sniff(b"junk%PDF-1.7", "txt"), "pdf");
        assert_eq!(sniff(b"PK\x03\x04", "cbr"), "cbz");
        assert_eq!(sniff(b"hello", "txt"), "txt");
        assert_eq!(sniff(b"%!PS-Adobe-3.0", "txt"), "ps");
        let one = |a: &str| format!("<EncryptedData><EncryptionMethod Algorithm=\"{a}\"/><CipherReference URI=\"x\"/></EncryptedData>");
        assert!(!locks_text(&one("http://www.idpf.org/2008/embedding")) && locks_text(&one("http://www.w3.org/2001/04/xmlenc#aes128-cbc")));
        assert_eq!(ext_of(Path::new("A.FB2.zip")), "fbz");
    }
    #[test]
    fn opendocument_keeps_its_structure() {
        let x = "<office:text><text:h text:outline-level=\"2\">T</text:h><text:p>a<text:s text:c=\"2\"/>b</text:p><office:annotation>no</office:annotation></office:text>";
        let h = odt(&zipped(&[("content.xml", x.as_bytes())])).unwrap();
        assert!(h.contains("<h2>T</h2><p>a&#160;&#160;b</p>") && !h.contains("no"));
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"M"), "TQ==");
    }
    #[test]
    fn arabic_paragraphs_start_on_the_right() {
        assert_eq!(rtl("<h1>x</h1><p>abc</p><p>\u{647}\u{630}\u{627} \u{646}\u{635}</p>"), "<h1>x</h1><p>abc</p><p dir=\"rtl\">\u{647}\u{630}\u{627} \u{646}\u{635}</p>");
        assert_eq!(sizes(r#"<h1><span style="font-size:14pt">a</span></h1><p><span style="font-size:22pt">b</span> font-size:9pt</p>"#, 11.0), r#"<h1><span style="font-size:1em">a</span></h1><p><span style="font-size:2.00em">b</span> font-size:9pt</p>"#);
        assert_eq!(["<image xlink:href=\"kindle:embed:000A?mime=image/jpeg\"/>", "<path/>", "kindle:embed:0001 kindle:embed:0002", "kindle:embed:0000"].map(kindle_picture), [Some(9), None, None, None]);
        assert_eq!(icon(b"\0\0\x01\0\x09"), None);
        assert!(postscript(b"%!PS\nshowpage").is_ok_and(|b| b.starts_with(b"%PDF")));
    }
    /// `MAKE=<folder>` writes a small book in every format that the e-book library can write, to open with the probe.
    #[test]
    #[ignore]
    fn make_samples() {
        use eruditio::{EruditioParser, Format::*, Pipeline};
        let dir = std::path::PathBuf::from(std::env::var("MAKE").unwrap());
        let html = "<html><head><title>Small book</title></head><body><h1>First chapter</h1><p>The caf\u{e9} by the sea was quiet.</p><h1>Second chapter</h1><p>The end of the small book.</p></body></html>";
        let book = EruditioParser::parse(&mut Cursor::new(html.as_bytes()), Some("html")).unwrap();
        for (f, x) in [(Mobi, "mobi"), (Azw3, "azw3"), (Prc, "prc"), (Fb2, "fb2"), (Fbz, "fbz"), (Txtz, "txtz"), (Tcr, "tcr"), (Rtf, "rtf"), (Htmlz, "htmlz"), (Pdb, "pdb"), (Pml, "pml"), (Pmlz, "pmlz"), (Lit, "lit"), (Snb, "snb"), (Rb, "rb"), (Kepub, "kepub"), (Oeb, "oeb"), (Lrf, "lrf")] {
            let mut out = vec![];
            match Pipeline::new().write(f, &book, &mut out) { Ok(_) => std::fs::write(dir.join(format!("made.{x}")), out).unwrap(), Err(x2) => println!("{x} cannot be written: {x2}") }
        }
    }
}
