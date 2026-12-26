use std::path::{Path, PathBuf};
use std::process::Command;

use filetools_core::{Ctx, sys};

pub fn page_count(file: &Path, ctx: &Ctx) -> Result<u32, String> {
    let pdfinfo = ctx.program(ctx.toolchain.pdfinfo.as_deref(), "pdfinfo (poppler)")?;
    let mut command = sys::command(&pdfinfo);
    command.arg(file);
    let output = sys::run(command)?;
    output
        .lines()
        .find_map(|line| line.strip_prefix("Pages:"))
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|pages| *pages > 0)
        .ok_or_else(|| format!("could not read the page count of {}", sys::file_name(file)))
}

/// Parse `1-4, 7, 12-` into page numbers, clamped to the document.
pub fn page_selection(range: &str, count: u32) -> Result<Vec<u32>, String> {
    let range = range.trim();
    if range.is_empty() {
        return Ok((1..=count).collect());
    }

    let mut pages = Vec::new();
    for part in range.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (start, end) = match part.split_once('-') {
            Some((start, end)) => {
                let start = if start.trim().is_empty() {
                    1
                } else {
                    start
                        .trim()
                        .parse::<u32>()
                        .map_err(|_| format!("“{part}” is not a page range."))?
                };
                let end = if end.trim().is_empty() {
                    count
                } else {
                    end.trim()
                        .parse::<u32>()
                        .map_err(|_| format!("“{part}” is not a page range."))?
                };
                (start, end)
            }
            None => {
                let page = part
                    .parse::<u32>()
                    .map_err(|_| format!("“{part}” is not a page number."))?;
                (page, page)
            }
        };
        if start == 0 || end < start {
            return Err(format!("“{part}” is not a page range."));
        }
        for page in start..=end.min(count) {
            if page >= 1 {
                pages.push(page);
            }
        }
    }

    pages.sort_unstable();
    pages.dedup();
    if pages.is_empty() {
        Err(format!(
            "That page range selects nothing in a {count}-page PDF."
        ))
    } else {
        Ok(pages)
    }
}

pub fn to_text(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let pdftotext = ctx.program(ctx.toolchain.pdftotext.as_deref(), "pdftotext (poppler)")?;
    let target = ctx.output(file, "txt");
    sys::ensure_parent(&target)?;
    ctx.checkpoint()?;

    // Only a real range needs a page count (and the pdfinfo process behind it).
    let range = ctx.opts.page_range.trim();
    let runs = if range.is_empty() {
        None
    } else {
        let count = page_count(file, ctx)?;
        let selection = page_selection(range, count)?;
        let runs = page_runs(&selection);
        if runs.len() == 1 && runs[0] == (1, count) {
            None
        } else {
            Some(runs)
        }
    };

    match runs {
        // Whole document in one call.
        None => {
            let mut command = text_command(&pdftotext, ctx.opts.layout);
            command.arg(file).arg(&target);
            ctx.run(command)?;
        }
        // pdftotext only takes one consecutive -f/-l window, so a sparse
        // selection is extracted run by run and joined. `1,3` must never widen
        // to `1-3`.
        Some(runs) => {
            let temporary = tempfile::tempdir()
                .map_err(|error| format!("could not create a temp folder: {error}"))?;
            let mut combined = Vec::new();
            for (index, &(first, last)) in runs.iter().enumerate() {
                ctx.checkpoint()?;
                ctx.progress(
                    index as f32 / runs.len() as f32,
                    format!("Pages {first}-{last}"),
                );
                let part = temporary.path().join(format!("part{index}.txt"));
                let mut command = text_command(&pdftotext, ctx.opts.layout);
                command
                    .arg("-f")
                    .arg(first.to_string())
                    .arg("-l")
                    .arg(last.to_string())
                    .arg(file)
                    .arg(&part);
                ctx.run(command)?;
                let bytes = std::fs::read(&part).map_err(|error| {
                    format!("pdftotext wrote nothing for pages {first}-{last}: {error}")
                })?;
                combined.extend_from_slice(&bytes);
            }
            std::fs::write(&target, &combined)
                .map_err(|error| format!("could not write {}: {error}", target.display()))?;
        }
    }

    if !target.exists() {
        return Err(
            "pdftotext wrote nothing. The PDF may have no text layer — try OCR PDF.".to_owned(),
        );
    }
    ctx.progress(1.0, "Text extracted");
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

fn text_command(pdftotext: &Path, layout: bool) -> Command {
    let mut command = sys::command(pdftotext);
    command.arg("-enc").arg("UTF-8");
    if layout {
        command.arg("-layout");
    }
    command
}

/// Group an ascending page selection into consecutive runs, so `1,3` stays two
/// runs instead of becoming `1-3`.
fn page_runs(pages: &[u32]) -> Vec<(u32, u32)> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for &page in pages {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == page => *last = page,
            _ => runs.push((page, page)),
        }
    }
    runs
}

pub fn to_svg(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let pdftocairo = ctx.program(ctx.toolchain.pdftocairo.as_deref(), "pdftocairo (poppler)")?;
    let count = page_count(file, ctx)?;
    let selection = page_selection(&ctx.opts.page_range, count)?;
    let mut outputs = Vec::new();

    for (index, page) in selection.iter().enumerate() {
        ctx.checkpoint()?;
        ctx.progress(
            index as f32 / selection.len() as f32,
            format!("Page {page} of {count}"),
        );
        let target = if selection.len() == 1 {
            ctx.output(file, "svg")
        } else {
            ctx.output_suffixed(file, &format!("p{page}"), "svg")
        };
        sys::ensure_parent(&target)?;
        let mut command = sys::command(&pdftocairo);
        command
            .arg("-svg")
            .arg("-f")
            .arg(page.to_string())
            .arg("-l")
            .arg(page.to_string())
            .arg(file)
            .arg(&target);
        ctx.run(command)?;
        if target.exists() {
            outputs.push(target);
        }
    }

    ctx.progress(1.0, "SVGs written");
    Ok(outputs)
}

pub fn to_images(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let pdftoppm = ctx.program(ctx.toolchain.pdftoppm.as_deref(), "pdftoppm (poppler)")?;
    let count = page_count(file, ctx)?;
    let selection = page_selection(&ctx.opts.page_range, count)?;
    let jpeg = matches!(
        ctx.opts.image_format,
        filetools_core::options::OutFormat::Jpeg
    );
    let extension = if jpeg { "jpg" } else { "png" };
    let temporary =
        tempfile::tempdir().map_err(|error| format!("could not create a temp folder: {error}"))?;
    let mut outputs = Vec::new();

    for (index, page) in selection.iter().enumerate() {
        ctx.checkpoint()?;
        ctx.progress(
            index as f32 / selection.len() as f32,
            format!("Page {page} of {count}"),
        );
        let rendered = render_page(
            &pdftoppm,
            file,
            *page,
            ctx.opts.dpi,
            jpeg,
            ctx.opts.quality,
            temporary.path(),
        )?;
        let target = if selection.len() == 1 {
            ctx.output(file, extension)
        } else {
            ctx.output_suffixed(file, &format!("p{page}"), extension)
        };
        sys::ensure_parent(&target)?;
        std::fs::copy(&rendered, &target)
            .map_err(|error| format!("could not write {}: {error}", target.display()))?;
        outputs.push(target);
    }

    ctx.progress(1.0, "Pages rendered");
    Ok(outputs)
}

fn render_page(
    pdftoppm: &Path,
    source: &Path,
    page: u32,
    dpi: u32,
    jpeg: bool,
    quality: u8,
    directory: &Path,
) -> Result<PathBuf, String> {
    let prefix = directory.join(format!("page{page:04}"));
    let mut command = sys::command(pdftoppm);
    command
        .arg("-r")
        .arg(dpi.clamp(50, 600).to_string())
        .arg("-f")
        .arg(page.to_string())
        .arg("-l")
        .arg(page.to_string());
    if jpeg {
        command
            .arg("-jpeg")
            .arg("-jpegopt")
            .arg(format!("quality={}", quality.clamp(35, 100)));
    } else {
        command.arg("-png");
    }
    command.arg(source).arg(&prefix);
    sys::run(command)?;

    let stem = format!("page{page:04}");
    for entry in std::fs::read_dir(directory)
        .map_err(|error| format!("could not read the temp folder: {error}"))?
    {
        let entry = entry.map_err(|error| format!("could not read the temp folder: {error}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&stem) {
            return Ok(entry.path());
        }
    }
    Err(format!("pdftoppm rendered no image for page {page}."))
}

pub fn merge(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    if files.len() < 2 {
        return Err("Add at least two PDFs to merge.".to_owned());
    }
    let pdfunite = ctx.program(ctx.toolchain.pdfunite.as_deref(), "pdfunite (poppler)")?;
    let target = ctx.output_suffixed(&files[0], "merged", "pdf");
    sys::ensure_parent(&target)?;

    let mut command = sys::command(&pdfunite);
    for file in files {
        command.arg(file);
    }
    command.arg(&target);
    ctx.run(command)?;

    ctx.progress(1.0, "Merged");
    ctx.info(format!(
        "{} PDFs → {}",
        files.len(),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

pub fn split(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let pdfseparate = ctx.program(
        ctx.toolchain.pdfseparate.as_deref(),
        "pdfseparate (poppler)",
    )?;
    let count = page_count(file, ctx)?;
    let temporary =
        tempfile::tempdir().map_err(|error| format!("could not create a temp folder: {error}"))?;
    let pattern = temporary.path().join("page-%d.pdf");

    let mut command = sys::command(&pdfseparate);
    command.arg(file).arg(&pattern);
    ctx.run(command)?;

    let chunk = ctx.opts.split_every.max(1) as usize;
    let pages: Vec<u32> = (1..=count).collect();
    let chunks: Vec<&[u32]> = pages.chunks(chunk).collect();
    let mut outputs = Vec::new();

    for (index, group) in chunks.iter().enumerate() {
        ctx.checkpoint()?;
        ctx.progress(
            index as f32 / chunks.len() as f32,
            format!("Part {} of {}", index + 1, chunks.len()),
        );
        let first = group[0];
        let last = group[group.len() - 1];
        let name = if chunks.len() == 1 {
            ctx.output(file, "pdf")
        } else if first == last {
            ctx.output_suffixed(file, &format!("p{first}"), "pdf")
        } else {
            ctx.output_suffixed(file, &format!("p{first}-{last}"), "pdf")
        };
        sys::ensure_parent(&name)?;

        let sources: Vec<PathBuf> = group
            .iter()
            .map(|page| temporary.path().join(format!("page-{page}.pdf")))
            .collect();

        if sources.len() == 1 {
            std::fs::copy(&sources[0], &name)
                .map_err(|error| format!("could not write {}: {error}", name.display()))?;
        } else {
            let pdfunite = ctx.program(ctx.toolchain.pdfunite.as_deref(), "pdfunite (poppler)")?;
            let mut command = sys::command(&pdfunite);
            for source in &sources {
                command.arg(source);
            }
            command.arg(&name);
            sys::run(command)?;
        }
        outputs.push(name);
    }

    ctx.progress(1.0, "Split");
    Ok(outputs)
}

pub fn rotate(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let target = ctx.output(file, "pdf");
    sys::ensure_parent(&target)?;
    let angle = match ctx.opts.rotation {
        90 | 180 | 270 => ctx.opts.rotation,
        other => return Err(format!("{other}° is not a rotation FileTools supports.")),
    };

    let mut document = lopdf::Document::load(file)
        .map_err(|error| format!("could not open {}: {error}", sys::file_name(file)))?;
    let pages = document.get_pages();
    for (_, page_id) in pages {
        let Ok(dictionary) = document
            .get_object_mut(page_id)
            .and_then(|object| object.as_dict_mut())
        else {
            continue;
        };
        let current = dictionary
            .get(b"Rotate")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        let next = (current + angle as i64).rem_euclid(360);
        if next == 0 {
            dictionary.remove(b"Rotate");
        } else {
            dictionary.set("Rotate", next);
        }
    }
    document
        .save(&target)
        .map_err(|error| format!("could not save {}: {error}", target.display()))?;

    ctx.progress(1.0, "Rotated");
    ctx.info(format!(
        "{} → {} ({}°)",
        sys::file_name(file),
        sys::file_name(&target),
        angle
    ));
    Ok(vec![target])
}

pub fn ocr(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let pdftoppm = ctx.program(ctx.toolchain.pdftoppm.as_deref(), "pdftoppm (poppler)")?;
    let tesseract = ctx.program(ctx.toolchain.tesseract.as_deref(), "Tesseract")?;
    let count = page_count(file, ctx)?;
    let selection = page_selection(&ctx.opts.page_range, count)?;
    let temporary =
        tempfile::tempdir().map_err(|error| format!("could not create a temp folder: {error}"))?;
    let language = if ctx.opts.ocr_lang.trim().is_empty() {
        "eng".to_owned()
    } else {
        ctx.opts.ocr_lang.trim().to_owned()
    };

    let mut text = String::new();
    let mut page_pdfs = Vec::new();

    for (index, page) in selection.iter().enumerate() {
        ctx.checkpoint()?;
        ctx.progress(
            index as f32 / selection.len() as f32,
            format!("Reading page {page} of {count}"),
        );

        let image = render_page(
            &pdftoppm,
            file,
            *page,
            ctx.opts.dpi,
            false,
            100,
            temporary.path(),
        )?;
        let base = temporary.path().join(format!("ocr{page:04}"));

        let mut command = sys::command(&tesseract);
        command
            .arg(&image)
            .arg(&base)
            .arg("-l")
            .arg(&language)
            .arg("--psm")
            .arg(ctx.opts.ocr_psm.clamp(0, 13).to_string());
        if ctx.opts.ocr_pdf {
            command.arg("txt").arg("pdf");
        } else {
            command.arg("txt");
        }
        ctx.run(command)?;

        let _ = std::fs::remove_file(&image);

        let page_text = std::fs::read_to_string(base.with_extension("txt")).unwrap_or_default();
        text.push_str(page_text.trim_end());
        text.push_str("\n\n");

        if ctx.opts.ocr_pdf {
            let page_pdf = base.with_extension("pdf");
            if page_pdf.exists() {
                page_pdfs.push(page_pdf);
            }
        }
    }

    let mut outputs = Vec::new();

    if ctx.opts.ocr_text && !text.trim().is_empty() {
        let text_target = ctx.output_suffixed(file, "ocr", "txt");
        sys::write_text(&text_target, text.trim_end())?;
        outputs.push(text_target);
    }

    if ctx.opts.ocr_pdf && !page_pdfs.is_empty() {
        let pdf_target = ctx.output_suffixed(file, "ocr", "pdf");
        sys::ensure_parent(&pdf_target)?;
        if page_pdfs.len() == 1 {
            std::fs::copy(&page_pdfs[0], &pdf_target)
                .map_err(|error| format!("could not write {}: {error}", pdf_target.display()))?;
        } else {
            let pdfunite = ctx.program(ctx.toolchain.pdfunite.as_deref(), "pdfunite (poppler)")?;
            let mut command = sys::command(&pdfunite);
            for page_pdf in &page_pdfs {
                command.arg(page_pdf);
            }
            command.arg(&pdf_target);
            sys::run(command)?;
        }
        outputs.push(pdf_target);
    }

    ctx.progress(1.0, "OCR finished");
    ctx.info(format!(
        "{}: {} page{} read with {language}",
        sys::file_name(file),
        selection.len(),
        if selection.len() == 1 { "" } else { "s" }
    ));
    Ok(outputs)
}
