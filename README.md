# Quiet Reader

Quiet Reader is a small, fast reader for Windows 11 on ARM. It opens PDF files, e-books, comics, DjVu, Office documents, text and pictures in one glass window. The pages are drawn by MuPDF, the engine that SumatraPDF also uses. It is written in Rust and is 100% native ARM64, with no emulation.

Everything stays on your PC. There is no account or telemetry. The program goes online only when you press "Look up online" for a reference: it sends the DOI, arXiv number or ISBN, and nothing else, to doi.org or openlibrary.org. "Look up in Wiktionary" opens your browser.

![Quiet Reader in the light theme with the contents of a report beside its page](docs/light.png)

<p>
  <img src="docs/dark.png" width="49%" alt="The dark theme">
  <img src="docs/notes.png" width="49%" alt="A marked sentence and the list of notes">
</p>

![The reference of a document, with its DOI, authors, title and year, and the finished reference below](docs/reference.png)

The report in these pictures is invented.

## Download

Both forms are on the [Releases](https://github.com/y-alshafai/quiet-reader/releases) page. They hold the same program and need Windows 11 on an ARM PC.

- **Installer** (`Setup.exe`): for you alone, without administrator rights, with a Start menu entry and an uninstaller. Uninstalling keeps your marks and settings unless you say otherwise.
- **Portable** (`Portable.zip`): extract it to a folder you will keep and open `QuietReader.exe`. Make a folder named `data` beside it, and it leaves nothing on the PC.

The program is not signed, so Windows may ask you to confirm. The checksums are in the SHA256 file.

## Make it yours

![A report open twice, one view above the other, with the menu of the views](docs/look.png)

- **Compact or roomy.** The compact window leaves more room for the page. Settings, Look, has both.
- **Your toolbar.** Right-click it to remove a button, or to choose any of the 82 commands as a button.
- **Six palettes**, each light and dark, four page colours, and the side panel on the left or on the right.
- **Two views of one document**, side by side (Ctrl+\) or one above the other (Ctrl+Shift+\). Pull the line between them to share the room; a double click makes them equal. They can change places and scroll together, which helps to compare two editions. The button of the toolbar has all of it.
- **Your colours, meanings and keys**, as described below.

## Nothing to save

The program never asks whether to save. When you close a document or the window, new marks are written into the PDF, and a short message says "Saved automatically". The marks are added to the end of the file whenever the PDF allows it, so its original bytes stay. In Settings, Memory, you can also have them written at once, or only with Ctrl+S: then they stay in the memory and the PDF stays as it is. If a PDF cannot be changed, because it is locked or another program changed it, its marks are kept in the memory and the message says so.

## Use

Press F1 for help and Ctrl+K for every command and its keys.

- **See a reference without leaving the page.** Rest the pointer on `[12]`, `(Rivers, 2019)`, `Figure 3` or a link. A small window shows what it points to, and a click goes there. Alt+Left brings you back.
- **Mark with a meaning.** Select text and press a number: main idea, evidence, definition, doubt, to quote. In Settings, or with a right-click on a colour, you change the colours and their meanings, remove them, or add more, up to nine. In a PDF they are normal highlights that other programs can read, saved by themselves. For other formats they stay in the memory and follow the words when you change the letter size.
- **Change a mark at any time.** Click it, and a small bar changes its colour, turns it into an underline, adds a note, copies or deletes it. The number keys do the same. Pull its ends to make it longer or shorter. Ctrl+click or Ctrl+A in the notes list takes several marks at once. Ctrl+Z and Ctrl+Y undo and redo every change.
- **Mark while you read.** Alt+1 takes the highlighter. Everything you select is marked in its colour until you press Esc.
- **Quote with the full reference.** Select text and press Ctrl+Shift+C. You get the quotation, the citation with its page, and the full reference, ready to paste into Word with its italics. The page is the number printed on the page when the PDF knows it. In an e-book the chapter takes its place. Choose APA, MLA, Chicago (notes or dates) or ISO 690 in Settings.
- **Complete a reference once.** Ctrl+Shift+E opens the reference of the document. Give its DOI, arXiv number or ISBN and press Enter to fill it in, or type it yourself. Check it before you save, because the registers contain mistakes. Ctrl+Shift+A copies the citation alone and Ctrl+Shift+R the reference alone. BibTeX and RIS copies go into Zotero, Mendeley or LaTeX.
- **Put a note anywhere.** Ctrl+M, or a right-click on the page, places a sticky note. In a PDF, other programs can read it too.
- **Tag and find your notes.** Give a mark tags, or write `#method` in its note. The list of notes has a search field and a list of tags.
- **Take your notes out.** Export them to Word or Markdown, sorted by colour, with citations and the full reference. One command gathers the notes of all open documents in one Word file.
- **Copy a table as a table.** Choose the area tool and draw around it. Paste it into Excel or Word.
- **Go back to what you read.** The History tab (Ctrl+H) lists the documents you opened last, by day, with the page you reached. Ctrl+Shift+O opens the last closed one again.
- **Keep a page.** Ctrl+D bookmarks it. Bookmarks stand above the contents.
- **Find in everything.** Search one document, all open tabs, or a whole folder. Accents and Arabic vowel signs do not matter.
- **Read scans.** Text recognition by Windows makes scanned pages searchable for as long as the document is open.
- **Listen.** F8 reads aloud with the voices of Windows and shows the sentence.
- **Read in comfort.** White, warm, dark or green pages, two views, book view, right to left, and your own letters and spacing for e-books. F7 dims everything but the lines around the pointer, and F9 scrolls by itself.
- **Use your own keys.** Right-click a command in the Ctrl+K list, then press the new keys.

## Your memory is safe, even when the document is gone

Quiet Reader keeps what you know about a document apart from the document: marks, notes and tags, bookmarks, the last page and view, the reference, title, author and number of pages, and when you read it. Your colours, their meanings and the history are kept with them. This is the **memory**.

![A new copy of a deleted PDF is opened, and its mark and bookmark are back](docs/memory.png)

- **It comes back by itself.** Delete, move or rename a document, and its memory stays untouched. Open the same document again, from any folder or as a new download, and your page, bookmarks and marks are there. The reader knows it by its content, not by its name.
- **PDF files too.** A mark is in the memory at once, even before you save, so a crash does not lose it. When a new copy of a PDF lacks your marks, they are shown on its pages again. The file itself stays unchanged until you add a mark of your own or press Ctrl+S, and Ctrl+Z takes them back out.
- **In a folder that you choose.** Settings, Memory, Change. Everything moves there, each copy is checked, and only then the old one is removed. If the folder already holds a memory, the two are joined.
- **On several computers.** Choose a folder on a USB stick, or one that OneDrive or a similar service keeps in step, and choose the same folder on the other computer. Use it on one computer at a time. If the folder cannot be reached, the reader tells you, works on, and joins the new notes when it is back.
- **A list of all it knows.** Ctrl+Shift+M shows every document in the memory, also those whose file is gone. Search by name or by words from your notes, open it, export its marks to Word or Markdown, or delete it.
- **Another edition.** Open the new edition, choose the old one in the list and copy its memory. Each mark looks for its words in the new text. Those that find none are kept in the memory.

A document is known by its bytes, by the bytes of its earlier versions, or by the start of its text (for fixed pages also the last page and the number of pages). So a scan without text that another program has changed may not be known again. Then use the list. The memory is not encrypted: each document has one readable JSON file in `documents`.

## Formats

| Kind | Files |
|---|---|
| Documents | PDF, AI, FDF, XPS, OXPS, DjVu, SVG, PostScript (PS, EPS), DVI, DOCX, XLSX, PPTX, DOC, XLS, PPT, HWPX, ODT, RTF |
| E-books | EPUB, KEPUB, MOBI, AZW, AZW3, AZW4, PRC, FB2, FBZ, LIT, LRF, RB, SNB, TCR, PML, PDB, CHM, HTMLZ, TXTZ, OEB, OPF |
| Comics | CBZ, CBR, CB7, CBT, CBC, ZIP, RAR, 7Z, TAR |
| Text | TXT, MD, HTML, CSV, LOG, JSON, TeX source |
| Pictures | PNG, JPEG, GIF, BMP, TIFF, WebP, HEIC, AVIF, JPEG XL, JPEG 2000, ICO, PSD, PNM and others. A few need the free image extensions of Windows |

It does not open books locked with DRM. It tells you which shop locked the book and offers to open it in another app. PDF files with a password open when you type it. DVI needs a TeX system such as MiKTeX or TeX Live on the PC. Office files show their text and pictures, not their exact page layout.

## Privacy

The history keeps the names and places of the last 300 files you opened, on this PC only. Remove one, empty it, or turn it off in Settings, and nothing more is kept. The memory holds the titles and places of your documents while the history is on, and only their content numbers when it is off. It holds the words that you marked. You can turn off the last page, delete one document from the memory, or forget everything with one command.

Settings and memory are in `%APPDATA%\Quiet Reader`, in the folder that you chose, or in a folder named `data` beside the program.

## Build

See [BUILDING.md](BUILDING.md).

## Licence

GNU Affero General Public License 3.0 or later, as MuPDF requires. See [LICENSE](LICENSE) and [ThirdPartyNotices.txt](ThirdPartyNotices.txt). If you give the program to someone, give them this source code too.
