<div align="center">

<img src="assets/icons/filetools.svg" alt="FileTools logo" width="128">

<h1 align="center">FileTools</h1>

<p>Convert and process PDFs, images, audio, video and text on your own computer, without uploading anything.</p>

<p>
<a href="https://github.com/ykantguillecode/FileTools/actions/workflows/ci.yml"><img src="https://github.com/ykantguillecode/FileTools/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
<a href="https://github.com/ykantguillecode/FileTools/releases"><img src="https://img.shields.io/github/v/release/ykantguillecode/FileTools?include_prereleases" alt="Latest release"></a>
<a href="LICENSE"><img src="https://img.shields.io/github/license/ykantguillecode/FileTools" alt="License"></a>
</p>

</div>

<p align="center"><img src="docs/screenshot-light.png" alt="FileTools main window" width="800"></p>

## Features

A desktop app written in Rust with egui, with local tools for PDF documents, images, audio, video, text and files. Jobs run in the background and can be cancelled. Only the two download tools (files and YouTube) use the network.

| Category | Tool | Input | Output | Requires |
|---|---|---|---|---|
| PDF | PDF to Markdown | PDF | Markdown (.md) | MarkItDown |
| PDF | PDF to DOCX | PDF | Word (.docx) | uv or Python |
| PDF | PDF to Text | PDF | Text (.txt) | pdftotext (poppler) |
| PDF | PDF to SVG | PDF | SVG, one file per page | pdftocairo (poppler) |
| PDF | PDF to Images | PDF | PNG or JPEG | pdftoppm and pdfinfo (poppler) |
| PDF | OCR PDF | PDF | PDF with a text layer, and .txt | Tesseract, pdftoppm, pdfinfo, pdfunite |
| PDF | Merge PDFs | PDF | PDF | pdfunite (poppler) |
| PDF | Split PDF | PDF | PDF, by pages or by blocks | pdfseparate, pdfunite, pdfinfo |
| PDF | Rotate PDF | PDF | PDF | None |
| Images | Image to Text | PNG, JPEG, TIFF, BMP, WebP | Text (.txt) | Tesseract |
| Images | Screen to Text | Screen region | Editable text, copied to the clipboard | Tesseract |
| Images | Convert Images | PNG, JPEG, WebP, TIFF, BMP, GIF, ICO, AVIF | PNG, JPEG, WebP, GIF, BMP, TIFF, ICO, AVIF | None (AVIF needs ffmpeg; 5.1 or later to save it) |
| Images | Resize Images | PNG, JPEG, WebP, TIFF, BMP, GIF, ICO, AVIF | Same format, capped at a maximum side | None (AVIF needs ffmpeg; 5.1 or later to save it) |
| Images | Images to PDF | PNG, JPEG, WebP, TIFF, BMP | PDF, one A4 page per image | uv or Python |
| Documents | Document to Markdown | DOCX, PPTX, XLSX, XLS, HTML, EPUB, CSV, JSON, XML, TXT, MD, MSG, ZIP | Markdown (.md) | MarkItDown |
| Text | Fix Text Encoding | TXT, MD, CSV, JSON, XML, HTML, SRT, LOG | UTF-8 (.txt) | None |
| Text | Clean Up Text | TXT, MD, CSV, JSON, XML, HTML, SRT, LOG | Text (.txt) | None |
| Text | Find and Replace | TXT, MD, CSV, JSON, XML, HTML, SRT, LOG | Text (.txt), literal or regex | None |
| Files | Rename Files | Any | Renamed files | None |
| Files | SHA-256 Checksums | Any | SHA256SUMS.txt | None |
| Files | Find Duplicates | Any | duplicates.txt | None |
| Audio | Convert Audio | MP3, WAV, FLAC, OGG, OPUS, M4A, AAC, WMA, AIFF, and the audio of MP4, MKV, MOV, WebM, AVI | MP3, M4A, Opus, OGG, FLAC, WAV | ffmpeg |
| Video | Convert Video | MP4, MKV, MOV, WebM, AVI, M4V, MPG, WMV, FLV, TS, GIF | MP4, MKV, MOV, WebM, GIF | ffmpeg |
| Download | YouTube Download | YouTube link | Video or audio | ffmpeg, and yt-dlp or uv |
| Download | Download Files | HTTP or HTTPS links | Files, with queue, pause and resume | curl |

Tools in the Files and Text categories need no external program. Those that list ffmpeg, poppler, Tesseract, MarkItDown, uv or yt-dlp show in the interface what is missing before they run.

The app follows the system theme.

![Dark theme](docs/screenshot-dark.png)

## Install

The `.deb`, `.rpm` and `.AppImage` packages, the Windows installer and the macOS `.dmg` are on the [releases page](https://github.com/ykantguillecode/FileTools/releases).

The `.deb` package is generated with `packaging/build-deb.sh` (see [Build from source](#build-from-source)) and is written to `dist/` as `filetools_<version>_<architecture>.deb`. To install it:

```sh
sudo apt install ./dist/<file>.deb
```

Replace `<file>` with the name that appears in `dist/`. With the current workspace version the name is `filetools_1.0.0~alpha.3_<architecture>.deb`.

### Dependencies

Required. The `.deb` package declares them in `Depends`:

- `curl`
- `ffmpeg`
- `poppler-utils`
- `tesseract-ocr` and `tesseract-ocr-eng`
- `libegl1` and `libxkbcommon-x11-0`, plus the shared libraries the binary links against

Optional. The package declares them in `Recommends`:

- `python3`
- `python3-nautilus`, for the Nautilus context menu
- `yt-dlp`, needed for YouTube downloads if uv is not used

Other optional dependencies, which the package does not install:

- **uv**: used if installed to run the Python converters (PDF to DOCX and images to PDF) and, if there is no yt-dlp, to run yt-dlp.
- **MarkItDown**: looked up as the `markitdown` command or the `python3 -m markitdown` module. Installed separately.

If a dependency is missing, the tool that needs it says so and shows the suggested install command.

## Usage

Only download content you have the rights to.

### Open files from the file manager

"Convert with FileTools" opens the app with the files loaded and the tool chosen. The `.deb` and `.rpm` install the entry in Dolphin, Nemo and Nautilus (the latter needs `python3-nautilus`); the Windows installer adds it to the context menu; on macOS you enable it with "File > Add to Finder menu". **The AppImage installs no menus.** Only one window is opened: a second launch hands its files to the one already open.

## Build from source

Requires a Rust toolchain with edition 2024.

```sh
cargo build --release -p filetools   # binary in target/release/filetools
cargo run -p filetools               # run from source
cargo fmt
cargo clippy --workspace
cargo test --workspace
packaging/build-deb.sh               # generates dist/*.deb
```

`scripts/render-icon.sh` regenerates the icon PNGs from `assets/icons/filetools.svg`. It uses `uv run` with `cairosvg`, which uv downloads the first time.

### Workspace layout

| Crate | Contents |
|---|---|
| `filetools` | Application: egui interface, theme, job queue and tool catalog |
| `filetools-core` | Options, external processes, job context, FFmpeg, parallel execution and tool detection |
| `filetools-documents` | PDF and document conversion; includes the Python scripts `pdf_to_docx.py` and `images_to_pdf.py` |
| `filetools-images` | Image conversion, resizing and OCR |
| `filetools-text` | Text encoding, cleanup, and find and replace |
| `filetools-files` | Renaming, SHA-256 checksums and duplicate search |
| `filetools-audio` | Audio conversion |
| `filetools-video` | Video conversion |
| `filetools-youtube` | Video or audio download from YouTube links |
| `filetools-download` | Resumable downloads with the system curl |

Each domain crate depends on `filetools-core`. The application depends on all the domains. The domains do not depend on each other.

## Privacy

Files are processed on your computer. The app sends no files to any service.

Only the download tools use the network, and only when asked: YouTube Download runs yt-dlp against YouTube, and Download Files runs curl against the pasted addresses. The queue is saved in `downloads.json`, in the app's data folder, with the full addresses (including any tokens they carry); on reopening, pending items appear paused.

Some Python converters run with `uv run --with <package>`: pdf2docx and PyMuPDF for the PDF to DOCX and images to PDF tools. The first time they are used, uv downloads those packages from its index. The same happens with yt-dlp when it is not installed and runs with `uv tool run`. If you install the packages beforehand, or use `python3` without uv, nothing is downloaded.

## Status and limitations

Alpha. Built for Linux. There are Windows and macOS packages, but they have not been tested by hand.

## License

FileTools is distributed under the [GNU General Public License v3.0 or later](LICENSE) (GPL-3.0-or-later). The Inter Display fonts are included under the SIL Open Font License 1.1 (`assets/fonts/OFL-1.1.txt`).
