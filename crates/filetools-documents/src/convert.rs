use std::path::{Path, PathBuf};

use filetools_core::{CANCELLED, Ctx, sys};

pub fn to_markdown(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let target = ctx.output(file, "md");
    let text = run_markitdown(file, ctx)?;
    if text.trim().is_empty() {
        return Err("MarkItDown found no text. If this is a scan, run OCR PDF first.".to_owned());
    }
    let target = ctx.write_text(&target, &text)?;
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

fn run_markitdown(file: &Path, ctx: &mut Ctx) -> Result<String, String> {
    let mut command = if let Some(binary) = &ctx.toolchain.markitdown {
        let mut command = sys::command(binary);
        command.arg(file);
        command
    } else if let Some(python) = &ctx.toolchain.python {
        let mut command = sys::command(python);
        command.args(["-m", "markitdown"]).arg(file);
        command
    } else {
        return Err("MarkItDown was not found. Install it with `sudo apt install pipx && pipx install \"markitdown[all]\"`, then press Check again.".to_owned());
    };
    command.current_dir(
        file.parent()
            .filter(|parent| parent.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(".")),
    );

    let (stdout, stderr) = ctx.run_capture(command)?;
    if !stderr.trim().is_empty() {
        ctx.note(sys::concise(&stderr));
    }
    Ok(stdout)
}

pub fn pdf_to_docx(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let target = ctx.output(file, "docx");
    let temporary = ctx.temp_dir()?;
    let part = temporary.path().join("document.docx");
    let mut args: Vec<String> = vec![file.display().to_string(), part.display().to_string()];
    // Only a real range needs a page count (and the pdfinfo process behind it).
    let range = ctx.opts.page_range.trim();
    if !range.is_empty() {
        let pages = crate::pdf::page_count(file, ctx)?;
        let selection = crate::pdf::page_selection(range, pages)?;
        let (first, last) = docx_page_span(&selection, pages)?;
        args.push(first.to_string());
        args.push(last.to_string());
    }

    ctx.checkpoint()?;
    run_python_script("pdf_to_docx.py", PDF_DOCX_SCRIPT, &["pdf2docx"], &args, ctx)?;

    if !part.exists() {
        return Err(
            "pdf2docx did not produce a document. The PDF may be damaged or password protected."
                .to_owned(),
        );
    }
    let target = ctx.publish(&part, &target)?;
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

/// pdf2docx converts a single consecutive span, so a sparse selection such as
/// `1,3` is rejected rather than silently widening to `1-3`.
pub fn docx_page_span(selection: &[u32], pages: u32) -> Result<(u32, u32), String> {
    let Some(&first) = selection.first() else {
        return Err(format!(
            "That page range selects nothing in a {pages}-page PDF."
        ));
    };
    let last = selection[selection.len() - 1];
    if selection.windows(2).any(|pair| pair[1] != pair[0] + 1) {
        let listed = selection
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        return Err(format!(
            "PDF to DOCX converts one consecutive run of pages, so “{listed}” cannot be used here. Enter a single consecutive range, or convert the pages separately."
        ));
    }
    Ok((first, last))
}

pub fn images_to_pdf(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let target = ctx.output_suffixed(&files[0], "images", "pdf");
    let temporary = ctx.temp_dir()?;
    let part = temporary.path().join("images.pdf");
    let mut args = vec![part.display().to_string()];
    for (index, file) in files.iter().enumerate() {
        ctx.checkpoint()?;
        args.push(file.display().to_string());
        ctx.progress(
            index as f32 / files.len() as f32,
            format!("Adding {}", sys::file_name(file)),
        );
    }

    run_python_script(
        "images_to_pdf.py",
        IMAGES_TO_PDF_SCRIPT,
        &["pymupdf"],
        &args,
        ctx,
    )?;

    if !part.exists() {
        return Err("The PDF was not created. Check that every image can be opened.".to_owned());
    }
    let target = ctx.publish(&part, &target)?;
    ctx.progress(1.0, "PDF built");
    ctx.info(format!(
        "{} images → {}",
        files.len(),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

fn run_python_script(
    name: &str,
    source: &str,
    dependencies: &[&str],
    args: &[String],
    ctx: &mut Ctx,
) -> Result<(), String> {
    let script = script_path(name, source)?;

    let mut command = if let Some(uv) = &ctx.toolchain.uv {
        let mut command = sys::command(uv);
        command.arg("run").arg("--quiet");
        for dependency in dependencies {
            command.arg("--with").arg(dependency);
        }
        command.arg("python").arg(&script);
        command
    } else if let Some(python) = &ctx.toolchain.python {
        let mut command = sys::command(python);
        command.arg(&script);
        command
    } else {
        return Err("Neither uv nor Python was found. Install uv from https://docs.astral.sh/uv and press Check again.".to_owned());
    };

    command.args(args);
    match ctx.run_capture(command) {
        Ok((_, stderr)) => {
            if !stderr.trim().is_empty() {
                ctx.note(sys::concise(&stderr));
            }
            Ok(())
        }
        Err(error) if error == CANCELLED => Err(CANCELLED.to_owned()),
        Err(error) => Err(format!("the Python converter failed: {error}")),
    }
}

fn script_path(name: &str, source: &str) -> Result<PathBuf, String> {
    let directory = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("filetools/scripts");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("could not create {}: {error}", directory.display()))?;
    let path = directory.join(name);
    // Atomic: parallel jobs must never run a half-written script.
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    if current != source {
        sys::write_atomic(&path, source.as_bytes())?;
    }
    Ok(path)
}

const PDF_DOCX_SCRIPT: &str = include_str!("../scripts/pdf_to_docx.py");
const IMAGES_TO_PDF_SCRIPT: &str = include_str!("../scripts/images_to_pdf.py");
