# FileTools

<p align="center">
  <img src="assets/icons/filetools.svg" alt="Logo de FileTools" width="128">
</p>

> **Convert and process PDFs, images, audio, video and text on your own computer, without uploading anything.**

**[⬇ Download the latest release](https://github.com/ykantguillecode/FileTools/releases/latest)** · Alpha. Built for Linux; Windows and macOS builds are untested.

<p align="center"><img src="docs/screenshot-light.png" alt="FileTools main window" width="800"></p>

FileTools es una aplicación de escritorio (pensada para Linux; hay paquetes para Windows y macOS sin probar a mano), escrita en Rust con egui, que reúne herramientas locales para documentos PDF, imágenes, audio, vídeo, texto y ficheros. Los trabajos se ejecutan en segundo plano y pueden cancelarse. Solo las dos herramientas de descarga (ficheros y YouTube) usan la red.

## Tema oscuro

![Tema oscuro](docs/screenshot-dark.png)

La aplicación sigue el tema del sistema.

## Herramientas

| Categoría | Herramienta | Entrada | Salida | Requiere |
|---|---|---|---|---|
| PDF | PDF to Markdown | PDF | Markdown (.md) | MarkItDown |
| PDF | PDF to DOCX | PDF | Word (.docx) | uv o Python |
| PDF | PDF to Text | PDF | Texto (.txt) | pdftotext (poppler) |
| PDF | PDF to SVG | PDF | SVG, una página por fichero | pdftocairo (poppler) |
| PDF | PDF to Images | PDF | PNG o JPEG | pdftoppm y pdfinfo (poppler) |
| PDF | OCR PDF | PDF | PDF con capa de texto y .txt | Tesseract, pdftoppm, pdfinfo, pdfunite |
| PDF | Merge PDFs | PDF | PDF | pdfunite (poppler) |
| PDF | Split PDF | PDF | PDF, por páginas o por bloques | pdfseparate, pdfunite, pdfinfo |
| PDF | Rotate PDF | PDF | PDF | Ninguno |
| Images | Image to Text | PNG, JPEG, TIFF, BMP, WebP | Texto (.txt) | Tesseract |
| Images | Screen to Text | Zona de la pantalla | Texto editable, copiado al portapapeles | Tesseract |
| Images | Convert Images | PNG, JPEG, WebP, TIFF, BMP, GIF, ICO, AVIF | PNG, JPEG, WebP, GIF, BMP, TIFF, ICO, AVIF | Ninguno (AVIF necesita ffmpeg; para guardarlo, 5.1 o posterior) |
| Images | Resize Images | PNG, JPEG, WebP, TIFF, BMP, GIF, ICO, AVIF | Mismo formato, con lado máximo | Ninguno (AVIF necesita ffmpeg; para guardarlo, 5.1 o posterior) |
| Images | Images to PDF | PNG, JPEG, WebP, TIFF, BMP | PDF, una página A4 por imagen | uv o Python |
| Documents | Document to Markdown | DOCX, PPTX, XLSX, XLS, HTML, EPUB, CSV, JSON, XML, TXT, MD, MSG, ZIP | Markdown (.md) | MarkItDown |
| Text | Fix Text Encoding | TXT, MD, CSV, JSON, XML, HTML, SRT, LOG | UTF-8 (.txt) | Ninguno |
| Text | Clean Up Text | TXT, MD, CSV, JSON, XML, HTML, SRT, LOG | Texto (.txt) | Ninguno |
| Text | Find and Replace | TXT, MD, CSV, JSON, XML, HTML, SRT, LOG | Texto (.txt), literal o regex | Ninguno |
| Files | Rename Files | Cualquiera | Ficheros renombrados | Ninguno |
| Files | SHA-256 Checksums | Cualquiera | SHA256SUMS.txt | Ninguno |
| Files | Find Duplicates | Cualquiera | duplicates.txt | Ninguno |
| Audio | Convert Audio | MP3, WAV, FLAC, OGG, OPUS, M4A, AAC, WMA, AIFF, y el audio de MP4, MKV, MOV, WebM, AVI | MP3, M4A, Opus, OGG, FLAC, WAV | ffmpeg |
| Video | Convert Video | MP4, MKV, MOV, WebM, AVI, M4V, MPG, WMV, FLV, TS, GIF | MP4, MKV, MOV, WebM, GIF | ffmpeg |
| Download | YouTube Download | Enlace de YouTube | Vídeo o audio | ffmpeg, y yt-dlp o uv |
| Download | Download Files | Enlaces HTTP o HTTPS | Ficheros, con cola, pausa y reanudación | curl |

Las herramientas de la categoría Files y Text no necesitan ningún programa externo. Las que indican ffmpeg, poppler, Tesseract, MarkItDown, uv o yt-dlp muestran en la interfaz qué falta antes de ejecutarse.

## Instalación

Los paquetes `.deb`, `.rpm`, `.AppImage`, el instalador de Windows y el `.dmg` de macOS están en [releases](https://github.com/ykantguillecode/FileTools/releases).

El paquete `.deb` se genera con `packaging/build-deb.sh` (ver más abajo) y queda en `dist/` con el nombre `filetools_<versión>_<arquitectura>.deb`. Para instalarlo:

```sh
sudo apt install ./dist/<fichero>.deb
```

Sustituye `<fichero>` por el nombre que aparezca en `dist/`. Con la versión actual del workspace el nombre es `filetools_1.0.0~alpha.2_<arquitectura>.deb`.

## Abrir ficheros desde el gestor de ficheros

«Convert with FileTools» abre la app con los ficheros cargados y la herramienta elegida. El `.deb` y el `.rpm` instalan la entrada en Dolphin, Nemo y Nautilus (este último necesita `python3-nautilus`); el instalador de Windows la añade al menú contextual; en macOS se activa con «File > Add to Finder menu». **El AppImage no instala menús.** Solo se abre una ventana: un segundo arranque entrega sus ficheros a la que ya está abierta.

## Dependencias

Dependencias obligatorias. El paquete `.deb` las declara en `Depends`:

- `curl`
- `ffmpeg`
- `poppler-utils`
- `tesseract-ocr` y `tesseract-ocr-eng`
- `libegl1` y `libxkbcommon-x11-0`, además de las bibliotecas compartidas que enlaza el binario

Dependencias opcionales. El paquete las declara en `Recommends`:

- `python3`
- `python3-nautilus`, para el menú contextual de Nautilus
- `yt-dlp`, necesario para la descarga de YouTube si no se usa uv

Otras dependencias opcionales, que no instala el paquete:

- **uv**: se usa si está instalado para ejecutar los conversores en Python (PDF a DOCX e imágenes a PDF) y, si no hay yt-dlp, para ejecutar yt-dlp.
- **MarkItDown**: se busca como comando `markitdown` o como módulo `python3 -m markitdown`. Se instala por separado.

Si falta una dependencia, la herramienta correspondiente lo indica y muestra el comando de instalación sugerido.

## Compilación y pruebas

Requiere un toolchain de Rust con la edición 2024.

```sh
cargo build --release -p filetools   # binario en target/release/filetools
cargo run -p filetools               # ejecutar desde el código
cargo fmt
cargo clippy --workspace
cargo test --workspace
packaging/build-deb.sh               # genera dist/*.deb
```

`scripts/render-icon.sh` regenera los PNG del icono a partir de `assets/icons/filetools.svg`. Usa `uv run` con `cairosvg`, que uv descarga la primera vez.

## Estructura del workspace

| Crate | Contenido |
|---|---|
| `filetools` | Aplicación: interfaz egui, tema, cola de trabajos y catálogo de herramientas |
| `filetools-core` | Opciones, procesos externos, contexto de trabajo, FFmpeg, ejecución en paralelo y detección de herramientas |
| `filetools-documents` | PDF y conversión de documentos; incluye los scripts Python `pdf_to_docx.py` e `images_to_pdf.py` |
| `filetools-images` | Conversión, redimensionado y OCR de imágenes |
| `filetools-text` | Codificación, limpieza y buscar y reemplazar en texto |
| `filetools-files` | Renombrado, sumas SHA-256 y búsqueda de duplicados |
| `filetools-audio` | Conversión de audio |
| `filetools-video` | Conversión de vídeo |
| `filetools-youtube` | Descarga de vídeo o audio desde enlaces de YouTube |
| `filetools-download` | Descargas reanudables con el curl del sistema |

Cada crate de dominio depende de `filetools-core`. La aplicación depende de todos los dominios. Los dominios no dependen entre sí.

## Privacidad

Los ficheros se procesan en el equipo. La aplicación no envía ficheros a ningún servicio.

Solo usan la red las herramientas de descarga, y solo cuando se les pide: YouTube Download ejecuta yt-dlp contra YouTube, y Download Files ejecuta curl contra las direcciones pegadas. La cola se guarda en `downloads.json`, en la carpeta de datos de la aplicación, con las direcciones completas (incluidos los tokens que lleven); al reabrir, lo pendiente aparece en pausa.

Algunos conversores en Python se ejecutan con `uv run --with <paquete>`: pdf2docx y PyMuPDF para las herramientas de PDF a DOCX e imágenes a PDF. La primera vez que se usan, uv descarga esos paquetes desde su índice. Lo mismo ocurre con yt-dlp cuando no está instalado y se ejecuta con `uv tool run`. Si se instalan los paquetes por adelantado, o si se usa `python3` sin uv, no hay descarga.

## Uso

Descarga solo contenido sobre el que tengas derechos.

## Licencia

FileTools se distribuye bajo la [GNU General Public License v3.0 o posterior](LICENSE) (GPL-3.0-or-later). Las fuentes Inter Display se incluyen bajo la licencia SIL Open Font License 1.1 (`assets/fonts/OFL-1.1.txt`).
