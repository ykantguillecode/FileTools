use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use filetools_core::options::Options;
use filetools_core::{Ctx, parallel, sys};

/// `pdfunite` holds every input open, so merge at most this many per call.
const UNITE_BATCH: usize = 200;

/// Move a finished file from the scratch folder to its real name, so a failed
/// or cancelled run never leaves (or overwrites with) a partial output.
pub(crate) fn publish(part: &Path, target: &Path) -> Result<(), String> {
    std::fs::rename(part, target)
        .map_err(|error| format!("could not write {}: {error}", target.display()))
}

pub fn page_count(file: &Path, ctx: &Ctx) -> Result<u32, String> {
    let pdfinfo = ctx.program(ctx.toolchain.pdfinfo.as_deref(), "pdfinfo (poppler)")?;
    let mut command = sys::command(&pdfinfo);
    command.arg(file);
    let output = ctx.run(command)?;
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
    ctx.checkpoint()?;
    let temporary = ctx.temp_dir()?;
    let part = temporary.path().join("text.txt");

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
            command.arg(file).arg(&part);
            ctx.run(command)?;
        }
        // pdftotext only takes one consecutive -f/-l window, so a sparse
        // selection is extracted run by run and joined. `1,3` must never widen
        // to `1-3`.
        Some(runs) => {
            let mut combined = Vec::new();
            for (index, &(first, last)) in runs.iter().enumerate() {
                ctx.checkpoint()?;
                ctx.progress(
                    index as f32 / runs.len() as f32,
                    format!("Pages {first}-{last}"),
                );
                let piece = temporary.path().join(format!("part{index}.txt"));
                let mut command = text_command(&pdftotext, ctx.opts.layout);
                command
                    .arg("-f")
                    .arg(first.to_string())
                    .arg("-l")
                    .arg(last.to_string())
                    .arg(file)
                    .arg(&piece);
                ctx.run(command)?;
                let bytes = std::fs::read(&piece).map_err(|error| {
                    format!("pdftotext wrote nothing for pages {first}-{last}: {error}")
                })?;
                combined.extend_from_slice(&bytes);
            }
            std::fs::write(&part, &combined)
                .map_err(|error| format!("could not write {}: {error}", target.display()))?;
        }
    }

    if !part.exists() {
        return Err(
            "pdftotext wrote nothing. The PDF may have no text layer — try OCR PDF.".to_owned(),
        );
    }
    publish(&part, &target)?;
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
    let temporary = ctx.temp_dir()?;
    let cancel = ctx.cancel_flag();

    let parts = parallel(
        &selection,
        ctx.workers,
        cancel,
        |_, &page| {
            let part = temporary.path().join(format!("page{page}.svg"));
            let mut command = sys::command(&pdftocairo);
            command
                .arg("-svg")
                .arg("-f")
                .arg(page.to_string())
                .arg("-l")
                .arg(page.to_string())
                .arg(file)
                .arg(&part);
            sys::run_capture_with_cancel(command, cancel)?;
            Ok(part)
        },
        |done| {
            ctx.progress(
                done as f32 / selection.len() as f32,
                format!("{done} of {} pages", selection.len()),
            )
        },
    )?;

    let mut outputs = Vec::new();
    for (&page, part) in selection.iter().zip(&parts) {
        if !part.exists() {
            continue;
        }
        let target = page_target(ctx, file, page, selection.len(), "svg");
        publish(part, &target)?;
        outputs.push(target);
    }

    ctx.progress(1.0, "SVGs written");
    Ok(outputs)
}

fn page_target(ctx: &Ctx, file: &Path, page: u32, pages: usize, extension: &str) -> PathBuf {
    if pages == 1 {
        ctx.output(file, extension)
    } else {
        ctx.output_suffixed(file, &format!("p{page}"), extension)
    }
}

pub fn to_images(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let pdftoppm = ctx.program(ctx.toolchain.pdftoppm.as_deref(), "pdftoppm (poppler)")?;
    let count = page_count(file, ctx)?;
    let selection = page_selection(&ctx.opts.page_range, count)?;
    let opts = ctx.opts;
    let jpeg = matches!(opts.image_format, filetools_core::options::OutFormat::Jpeg);
    let extension = if jpeg { "jpg" } else { "png" };
    let temporary = ctx.temp_dir()?;
    let cancel = ctx.cancel_flag();

    let rendered = parallel(
        &selection,
        ctx.workers,
        cancel,
        |_, &page| render_page(opts, cancel, &pdftoppm, file, page, jpeg, temporary.path()),
        |done| {
            ctx.progress(
                done as f32 / selection.len() as f32,
                format!("{done} of {} pages", selection.len()),
            )
        },
    )?;

    let mut outputs = Vec::new();
    for (&page, image) in selection.iter().zip(&rendered) {
        let target = page_target(ctx, file, page, selection.len(), extension);
        publish(image, &target)?;
        outputs.push(target);
    }

    ctx.progress(1.0, "Pages rendered");
    Ok(outputs)
}

fn render_page(
    opts: &Options,
    cancel: &AtomicBool,
    pdftoppm: &Path,
    source: &Path,
    page: u32,
    jpeg: bool,
    directory: &Path,
) -> Result<PathBuf, String> {
    let prefix = directory.join(format!("page{page}"));
    let mut command = sys::command(pdftoppm);
    command
        .arg("-r")
        .arg(opts.dpi.clamp(50, 600).to_string())
        .arg("-f")
        .arg(page.to_string())
        .arg("-l")
        .arg(page.to_string())
        .arg("-singlefile");
    if jpeg {
        command
            .arg("-jpeg")
            .arg("-jpegopt")
            .arg(format!("quality={}", opts.quality.clamp(35, 100)));
    } else {
        command.arg("-png");
    }
    command.arg(source).arg(&prefix);
    sys::run_capture_with_cancel(command, cancel)?;

    let image = prefix.with_extension(if jpeg { "jpg" } else { "png" });
    if image.exists() {
        Ok(image)
    } else {
        Err(format!("pdftoppm rendered no image for page {page}."))
    }
}

/// Join `sources` into `target`, in batches so thousands of files do not run
/// into the open-file limit. Intermediate parts go into `scratch`.
fn unite(
    ctx: &Ctx,
    pdfunite: &Path,
    sources: &[PathBuf],
    scratch: &Path,
    target: &Path,
) -> Result<(), String> {
    let join = |inputs: &[PathBuf], output: &Path| {
        let mut command = sys::command(pdfunite);
        command.args(inputs).arg(output);
        ctx.run(command).map(drop)
    };
    let mut queue = sources.to_vec();
    let mut round = 0;
    while queue.len() > UNITE_BATCH {
        let mut next = Vec::new();
        for (index, batch) in queue.chunks(UNITE_BATCH).enumerate() {
            if let [single] = batch {
                next.push(single.clone());
                continue;
            }
            let output = scratch.join(format!("unite{round}-{index}.pdf"));
            join(batch, &output)?;
            next.push(output);
        }
        queue = next;
        round += 1;
    }
    let part = scratch.join("united.pdf");
    join(&queue, &part)?;
    publish(&part, target)
}

pub fn merge(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    if files.len() < 2 {
        return Err("Add at least two PDFs to merge.".to_owned());
    }
    let pdfunite = ctx.program(ctx.toolchain.pdfunite.as_deref(), "pdfunite (poppler)")?;
    let target = ctx.output_suffixed(&files[0], "merged", "pdf");
    let temporary = ctx.temp_dir()?;
    unite(ctx, &pdfunite, files, temporary.path(), &target)?;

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
    let temporary = ctx.temp_dir()?;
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

        let sources: Vec<PathBuf> = group
            .iter()
            .map(|page| temporary.path().join(format!("page-{page}.pdf")))
            .collect();

        if sources.len() == 1 {
            publish(&sources[0], &name)?;
        } else {
            let pdfunite = ctx.program(ctx.toolchain.pdfunite.as_deref(), "pdfunite (poppler)")?;
            unite(ctx, &pdfunite, &sources, temporary.path(), &name)?;
        }
        outputs.push(name);
    }

    ctx.progress(1.0, "Split");
    Ok(outputs)
}

pub fn rotate(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let target = ctx.output(file, "pdf");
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
    let temporary = ctx.temp_dir()?;
    let part = temporary.path().join("rotated.pdf");
    document
        .save(&part)
        .map_err(|error| format!("could not save {}: {error}", target.display()))?;
    publish(&part, &target)?;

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
    let opts = ctx.opts;
    let temporary = ctx.temp_dir()?;
    let cancel = ctx.cancel_flag();
    let language = if opts.ocr_lang.trim().is_empty() {
        "eng".to_owned()
    } else {
        opts.ocr_lang.trim().to_owned()
    };

    let pages = parallel(
        &selection,
        ctx.workers,
        cancel,
        |_, &page| {
            let image = render_page(opts, cancel, &pdftoppm, file, page, false, temporary.path())?;
            let base = temporary.path().join(format!("ocr{page}"));

            let mut command = sys::command(&tesseract);
            // Pages already run in parallel; stop each tesseract from doing so too.
            command
                .env("OMP_THREAD_LIMIT", "1")
                .arg(&image)
                .arg(&base)
                .arg("-l")
                .arg(&language)
                .arg("--psm")
                .arg(opts.ocr_psm.clamp(0, 13).to_string())
                .arg("txt");
            if opts.ocr_pdf {
                command.arg("pdf");
            }
            sys::run_capture_with_cancel(command, cancel)?;
            let _ = std::fs::remove_file(&image);

            let text = std::fs::read_to_string(base.with_extension("txt")).unwrap_or_default();
            let pdf = Some(base.with_extension("pdf")).filter(|pdf| opts.ocr_pdf && pdf.exists());
            Ok((text, pdf))
        },
        |done| {
            ctx.progress(
                done as f32 / selection.len() as f32,
                format!("Read {done} of {} pages", selection.len()),
            )
        },
    )?;

    let mut text = String::new();
    let mut page_pdfs = Vec::new();
    for (page_text, page_pdf) in pages {
        text.push_str(page_text.trim_end());
        text.push_str("\n\n");
        page_pdfs.extend(page_pdf);
    }

    let mut outputs = Vec::new();

    if ctx.opts.ocr_text && !text.trim().is_empty() {
        let text_target = ctx.output_suffixed(file, "ocr", "txt");
        sys::write_text(&text_target, text.trim_end())?;
        outputs.push(text_target);
    }

    if ctx.opts.ocr_pdf && !page_pdfs.is_empty() {
        let pdf_target = ctx.output_suffixed(file, "ocr", "pdf");
        if page_pdfs.len() == 1 {
            publish(&page_pdfs[0], &pdf_target)?;
        } else {
            let pdfunite = ctx.program(ctx.toolchain.pdfunite.as_deref(), "pdfunite (poppler)")?;
            unite(ctx, &pdfunite, &page_pdfs, temporary.path(), &pdf_target)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use filetools_core::ctx::claim_inputs;
    use filetools_core::sys::Toolchain;
    use lopdf::content::{Content, Operation};
    use lopdf::{Document, Object, Stream, dictionary};

    /// A PDF whose page N reads "PAGE N".
    fn numbered_pdf(path: &Path, pages: u32) {
        let mut document = Document::with_version("1.5");
        let tree = document.new_object_id();
        let font = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let mut kids: Vec<Object> = Vec::new();
        for page in 1..=pages {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 36.into()]),
                    Operation::new("Td", vec![40.into(), 100.into()]),
                    Operation::new("Tj", vec![Object::string_literal(format!("PAGE {page}"))]),
                    Operation::new("ET", vec![]),
                ],
            };
            let stream =
                document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
            let id = document.add_object(dictionary! {
                "Type" => "Page", "Parent" => tree, "Contents" => stream,
                "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            });
            kids.push(id.into());
        }
        document.objects.insert(
            tree,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Count" => pages, "Kids" => kids,
            }),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        document.trailer.set("Root", catalog);
        document.save(path).unwrap();
    }

    fn run<R>(out: &Path, opts: &Options, test: impl FnOnce(&mut Ctx) -> R) -> R {
        let toolchain = Toolchain::detect();
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(&[]);
        let mut emit = |_| {};
        let mut ctx = Ctx::new(
            opts,
            out.to_path_buf(),
            &toolchain,
            &cancel,
            &claimed,
            &mut emit,
        );
        ctx.workers = 4;
        test(&mut ctx)
    }

    #[test]
    fn parallel_pages_keep_their_order() {
        let tools = Toolchain::detect();
        if !tools.has_poppler() || tools.tesseract.is_none() || tools.pdfunite.is_none() {
            eprintln!("skipped: needs poppler and tesseract");
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("book.pdf");
        numbered_pdf(&input, 30);
        let opts = Options {
            dpi: 100,
            ..Options::default()
        };
        let out = directory.path().join("out");

        let images = run(&out, &opts, |ctx| to_images(&input, ctx)).unwrap();
        let names: Vec<_> = images.iter().map(|path| sys::file_name(path)).collect();
        let expected: Vec<_> = (1..=30).map(|page| format!("book-p{page}.png")).collect();
        assert_eq!(names, expected);

        let outputs = run(&out, &opts, |ctx| ocr(&input, ctx)).unwrap();
        let text = std::fs::read_to_string(&outputs[0]).unwrap();
        let read: Vec<u32> = text
            .lines()
            .filter_map(|line| line.trim().strip_prefix("PAGE ")?.parse().ok())
            .collect();
        assert_eq!(read, (1..=30).collect::<Vec<_>>());
        assert_eq!(Document::load(&outputs[1]).unwrap().get_pages().len(), 30);
        // No scratch folder left behind.
        assert!(std::fs::read_dir(&out).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with('.')
        }));
    }

    #[test]
    fn unites_more_files_than_one_batch() {
        if Toolchain::detect().pdfunite.is_none() {
            eprintln!("skipped: needs pdfunite");
            return;
        }
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("one.pdf");
        numbered_pdf(&first, 1);
        let files: Vec<PathBuf> = (0..450)
            .map(|index| {
                let path = directory.path().join(format!("{index}.pdf"));
                std::fs::copy(&first, &path).unwrap();
                path
            })
            .collect();
        let out = directory.path().join("out");

        let merged = run(&out, &Options::default(), |ctx| merge(&files, ctx)).unwrap();
        assert_eq!(Document::load(&merged[0]).unwrap().get_pages().len(), 450);
    }
}
