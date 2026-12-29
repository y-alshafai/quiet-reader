# Build Quiet Reader

You need an ARM64 Windows 11 PC, Git for Windows, Rust and LLVM-MinGW:

```powershell
winget install Git.Git Rustlang.Rustup MartinStorsjo.LLVM-MinGW.UCRT
```

`package` also needs Inno Setup 6 (`winget install JRSoftware.InnoSetup`). Set `INNO_SETUP` to its folder if it is in an unusual place.

MuPDF is built from source, which needs two more files in `%USERPROFILE%\.cargo\quiet-reader-tools`:

- `make.exe`: a copy of `mingw32-make.exe` from the `bin` folder of LLVM-MinGW.
- `clang\native\libclang.dll`: from the `libclang` 18.1.1 wheel for `win_arm64` on PyPI (a wheel is a ZIP).

Then, in this folder:

```powershell
.\build.ps1 test
.\build.ps1 build --release
.\build.ps1 package
```

The first build compiles MuPDF. `package` writes the portable ZIP, the installer and their SHA-256 to `dist`. `installer.iss` describes the installer. Other build output goes to `%USERPROFILE%\.cargo\target-quiet-reader`, or to `CARGO_TARGET_DIR` if you set it.

For quick work on the code, set `CARGO_PROFILE_RELEASE_LTO=off` and `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` and always build with `--release`. Changing these compiles MuPDF again.

`quiet-reader [-page N] [files]` opens files. `--data <folder>` runs a separate copy with its own settings. `--register` and `--unregister` change the Open with menu and end; the installer uses them.

Five tests run only when asked, with `.\build.ps1 test --release '--' --ignored <name>`:

| Test | Job |
|---|---|
| `make_samples` | Writes a small book in each e-book format to the folder in `MAKE` |
| `probe` | Opens the files in `PROBE` (separated by `;`) and reports pages, time and text. `OUT` saves pictures |
| `copies` | Checks copying on a clipboard of its own |
| `speaks` | Checks reading aloud, muted |
| `prints_to` | Prints two pages of the file in `PRINT` to a PDF in the temporary folder |

## Code

| File | Job |
|---|---|
| `src/main.rs` | Window, single instance, file dialogs |
| `src/ui.rs` | Tabs, commands, keyboard, mouse, notes |
| `src/paint.rs` | Draws the window |
| `src/view.rs` | Page layout, zoom, scrolling, the store of drawn pages |
| `src/doc.rs` | One thread per document: MuPDF, search, marks, saving, printing |
| `src/memory.rs` | What is known about each document, in the folder that the user chose |
| `src/formats.rs` | Turns other formats into ones MuPDF reads |
| `src/text.rs` | Selection, search, references, tables |
| `src/cite.rs` | Citations, the full reference, BibTeX, RIS, the look-up |
| `src/theme.rs` | Settings and colours |
| `src/gfx.rs`, `src/glass.rs` | Drawing on the graphics chip, and the liquid glass effect |
| `src/sys.rs` | Clipboard, text recognition, voice, Windows settings |
| `src/access.rs` | Screen reader announcements |

`vendor/stet` is stet 0.13.0, which draws PostScript, with one change: its fonts are packed in `fonts.lzma`. `vendor/stet/pack-fonts.py` makes that file.

`assets/make.mjs` rebuilds the icon from `assets/icon.svg`.
