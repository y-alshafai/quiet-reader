// stet - A PostScript Interpreter
// Copyright (c) 2026 Scott Bowman
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Embedded resource files for the stet facade crate.
//!
//! All PostScript resources (init scripts, encodings, fonts, etc.) are compiled
//! into the binary via `include_bytes!()`, eliminating the need for a
//! `resources/` directory at runtime.

use stet_core::file_store::FileStore;

/// Embedded CC0-licensed CMYK ICC profile for CMYK→sRGB conversion. Not
/// Ghostscript's profile of the same name; see `LICENSE-CMYK-PROFILE`.
pub const DEFAULT_CMYK_ICC: &[u8] = include_bytes!("../resources/default_cmyk.icc");

/// All embedded resource entries: (relative_path, data).
const ENTRIES: &[(&str, &[u8])] = &[
    // Init scripts
    (
        "Init/sysdict.ps",
        include_bytes!("../resources/Init/sysdict.ps"),
    ),
    (
        "Init/resourcecategories.ps",
        include_bytes!("../resources/Init/resourcecategories.ps"),
    ),
    (
        "Init/fontcategory.ps",
        include_bytes!("../resources/Init/fontcategory.ps"),
    ),
    (
        "Init/fontmapping.ps",
        include_bytes!("../resources/Init/fontmapping.ps"),
    ),
    (
        "Init/pdfextensions.ps",
        include_bytes!("../resources/Init/pdfextensions.ps"),
    ),
    // Encodings
    (
        "Encoding/StandardEncoding.ps",
        include_bytes!("../resources/Encoding/StandardEncoding.ps"),
    ),
    (
        "Encoding/ISOLatin1Encoding.ps",
        include_bytes!("../resources/Encoding/ISOLatin1Encoding.ps"),
    ),
    (
        "Encoding/SymbolEncoding.ps",
        include_bytes!("../resources/Encoding/SymbolEncoding.ps"),
    ),
    // ProcSet
    (
        "ProcSet/CIDInit.ps",
        include_bytes!("../resources/ProcSet/CIDInit.ps"),
    ),
    (
        "ProcSet/FontSetInit.ps",
        include_bytes!("../resources/ProcSet/FontSetInit.ps"),
    ),
    (
        "ProcSet/ColorRendering.ps",
        include_bytes!("../resources/ProcSet/ColorRendering.ps"),
    ),
    // ColorRendering
    (
        "ColorRendering/DefaultColorRendering.ps",
        include_bytes!("../resources/ColorRendering/DefaultColorRendering.ps"),
    ),
    // CMap
    (
        "CMap/Identity-H.ps",
        include_bytes!("../resources/CMap/Identity-H.ps"),
    ),
    (
        "CMap/Identity-V.ps",
        include_bytes!("../resources/CMap/Identity-V.ps"),
    ),
    // ColorSpace
    (
        "ColorSpace/DefaultCMYK.ps",
        include_bytes!("../resources/ColorSpace/DefaultCMYK.ps"),
    ),
    (
        "ColorSpace/DefaultGray.ps",
        include_bytes!("../resources/ColorSpace/DefaultGray.ps"),
    ),
    (
        "ColorSpace/DefaultRGB.ps",
        include_bytes!("../resources/ColorSpace/DefaultRGB.ps"),
    ),
    // OutputDevice
    (
        "OutputDevice/png.ps",
        include_bytes!("../resources/OutputDevice/png.ps"),
    ),
    (
        "OutputDevice/null.ps",
        include_bytes!("../resources/OutputDevice/null.ps"),
    ),
    (
        "OutputDevice/pdf.ps",
        include_bytes!("../resources/OutputDevice/pdf.ps"),
    ),
    (
        "OutputDevice/viewer.ps",
        include_bytes!("../resources/OutputDevice/viewer.ps"),
    ),
    // FontSet
    (
        "FontSet/NimbusRoman-Regular-CFF.ps",
        include_bytes!("../resources/FontSet/NimbusRoman-Regular-CFF.ps"),
    ),
];

/// Register all embedded resource files into the FileStore's virtual filesystem.
///
/// Maps paths like "Init/sysdict.ps" and "resources/Init/sysdict.ps"
/// (both with and without the "resources/" prefix) so that `run` and
/// `.loadfont` can find them.
pub fn register_all(files: &mut FileStore) {
    for &(path, data) in ENTRIES {
        files.add_embedded_file(path, data);
        let full_path = format!("resources/{}", path);
        files.add_embedded_file(&full_path, data);
    }
    let fonts = std::sync::OnceLock::new();
    files.set_embedded_provider(Some(Box::new(move |path| {
        let name = path.strip_prefix("resources/").unwrap_or(path).strip_prefix("Font/")?;
        fonts.get_or_init(unpack_fonts).iter().find(|f| f.0 == name).map(|f| f.1.clone())
    })));
}

/// The 35 fonts as they were before `pack-fonts.py` took their two layers of scrambling off.
pub fn unpack_fonts() -> Vec<(String, std::sync::Arc<[u8]>)> {
    use std::io::Read;
    let mut b = vec![];
    let r = lzma_rust2::LzmaReader::new_mem_limit(&include_bytes!("../fonts.lzma")[..], u32::MAX, None);
    r.and_then(|mut r| r.read_to_end(&mut b)).expect("the packed fonts are part of the program");
    let (mut out, mut b) = (vec![], &b[..]);
    while let [n, rest @ ..] = b {
        let (name, rest) = rest.split_at(*n as usize);
        let (sizes, rest) = rest.split_at(12);
        let [head, private, tail] = [0, 4, 8].map(|i| u32::from_le_bytes(sizes[i..i + 4].try_into().unwrap()) as usize);
        let mut f = rest[..head + private + tail].to_vec();
        let p = &mut f[head..head + private];
        let mut i = 0;
        while i < p.len() {
            // " 123 RD " or " 123 -| " comes before the bytes of a glyph.
            let digits = if p[i] == b' ' { p[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count() } else { 0 };
            let after = i + 1 + digits;
            if digits > 0 && (p[after..].starts_with(b" RD ") || p[after..].starts_with(b" -| ")) {
                let n = p[i + 1..after].iter().fold(0, |n, c| n * 10 + (c - b'0') as usize);
                scramble(&mut p[after + 4..after + 4 + n], 4330);
                i = after + 4 + n;
            } else {
                i += 1;
            }
        }
        scramble(p, 55665);
        out.push((String::from_utf8_lossy(name).into_owned(), f.into()));
        b = &rest[head + private + tail..];
    }
    out
}
fn scramble(b: &mut [u8], mut r: u16) {
    for c in b {
        *c ^= (r >> 8) as u8;
        r = (*c as u16).wrapping_add(r).wrapping_mul(52845).wrapping_add(22719);
    }
}
