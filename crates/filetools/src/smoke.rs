//! End-to-end checks for the converters, run with `cargo test`.
//!
//! Each test builds a small PDF (and a rendered PNG) in a temp folder, then runs
//! the same code path the app uses. Tests skip themselves when a backend is not
//! installed, so the suite stays useful on a minimal machine.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::jobs;
use filetools_core::Ctx;
use filetools_core::Event;
use filetools_core::ctx::claim_inputs;
use filetools_core::options::Options;
use filetools_core::sys::Toolchain;

fn toolchain() -> Toolchain {
    Toolchain::detect()
}

/// A PDF with one page of real text, built with lopdf.
fn sample_pdf(path: &Path) {
    sample_pdf_pages(path, 1);
}

/// A PDF with `pages` pages, each carrying its own page number in the text.
fn sample_pdf_pages(path: &Path, pages: u32) {
    use lopdf::content::{Content, Operation};
    use lopdf::{Document, Object, Stream, dictionary};

    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
    });
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font_id },
    });
    let mut kids = Vec::new();
    for page in 1..=pages {
        let label = format!("FileTools test page {page}");
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 26.into()]),
                Operation::new("Td", vec![72.into(), 700.into()]),
                Operation::new("Tj", vec![Object::string_literal(label)]),
                Operation::new("Td", vec![0.into(), (-36).into()]),
                Operation::new("Tj", vec![Object::string_literal("Hello PDF tools")]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id =
            document.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        kids.push(page_id.into());
    }
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => pages as i64,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    document.save(path).unwrap();
}

struct Run {
    options: Options,
    toolchain: Toolchain,
    cancel: AtomicBool,
    logs: Vec<String>,
}

impl Run {
    fn new(options: Options) -> Self {
        Self {
            options,
            toolchain: toolchain(),
            cancel: AtomicBool::new(false),
            logs: Vec::new(),
        }
    }

    fn one(&mut self, tool: crate::catalog::Tool, file: &Path, out: &Path) -> Vec<PathBuf> {
        let mut logs = Vec::new();
        let claimed = claim_inputs(&[]);
        let result = {
            let mut emit = |event: Event| {
                if let Event::Log(_, text) = event {
                    logs.push(text);
                }
            };
            let mut ctx = Ctx::new(
                &self.options,
                out.to_path_buf(),
                &self.toolchain,
                &self.cancel,
                &claimed,
                &mut emit,
            );
            jobs::run_one(tool, file, &mut ctx)
        };
        self.logs.extend(logs.iter().cloned());
        result
            .unwrap_or_else(|error| panic!("{} failed: {error}\nlogs: {logs:#?}", tool.meta().name))
    }

    fn group(&mut self, tool: crate::catalog::Tool, files: &[PathBuf], out: &Path) -> Vec<PathBuf> {
        let mut logs = Vec::new();
        let claimed = claim_inputs(&[]);
        let result = {
            let mut emit = |event: Event| {
                if let Event::Log(_, text) = event {
                    logs.push(text);
                }
            };
            let mut ctx = Ctx::new(
                &self.options,
                out.to_path_buf(),
                &self.toolchain,
                &self.cancel,
                &claimed,
                &mut emit,
            );
            jobs::run_group(tool, files, &mut ctx)
        };
        self.logs.extend(logs.iter().cloned());
        result
            .unwrap_or_else(|error| panic!("{} failed: {error}\nlogs: {logs:#?}", tool.meta().name))
    }
}

fn workspace() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn pdf_tools_produce_files() {
    use crate::catalog::Tool;

    let directory = workspace();
    let source = directory.path().join("sample.pdf");
    sample_pdf(&source);
    let out = directory.path().join("out");
    std::fs::create_dir_all(&out).unwrap();

    let mut run = Run::new(Options {
        dpi: 150,
        ..Options::default()
    });

    let text = run.one(Tool::PdfToText, &source, &out);
    let body = std::fs::read_to_string(&text[0]).unwrap();
    assert!(body.contains("FileTools"), "pdftotext output: {body:?}");

    let svg = run.one(Tool::PdfToSvg, &source, &out);
    assert!(std::fs::metadata(&svg[0]).unwrap().len() > 500);

    let images = run.one(Tool::PdfToImages, &source, &out);
    assert!(images[0].exists());

    let rotated = run.one(Tool::RotatePdf, &source, &out);
    let document = lopdf::Document::load(&rotated[0]).unwrap();
    let page = document.get_pages().into_values().next().unwrap();
    let rotation = document
        .get_object(page)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Rotate")
        .unwrap()
        .as_i64()
        .unwrap();
    assert_eq!(rotation, 90);

    let merged = run.group(Tool::MergePdf, &[source.clone(), source.clone()], &out);
    let merged_document = lopdf::Document::load(&merged[0]).unwrap();
    assert_eq!(merged_document.get_pages().len(), 2);

    let parts = run.one(Tool::SplitPdf, &source, &out);
    assert_eq!(parts.len(), 1);
}

#[test]
fn markitdown_and_docx_run() {
    use crate::catalog::Tool;

    let toolchain = toolchain();
    if !toolchain.has_markitdown() {
        eprintln!("skipping: MarkItDown not installed");
        return;
    }

    let directory = workspace();
    let source = directory.path().join("sample.pdf");
    sample_pdf(&source);
    let out = directory.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let mut run = Run::new(Options::default());

    let markdown = run.one(Tool::PdfToMarkdown, &source, &out);
    let body = std::fs::read_to_string(&markdown[0]).unwrap();
    assert!(
        body.to_lowercase().contains("filetools"),
        "MarkItDown output: {body:?}"
    );

    if toolchain.has_python_tools() {
        let docx = run.one(Tool::PdfToDocx, &source, &out);
        assert!(std::fs::metadata(&docx[0]).unwrap().len() > 2_000);
    }
}

#[test]
fn image_tools_produce_files() {
    use crate::catalog::Tool;

    let directory = workspace();
    let source_pdf = directory.path().join("sample.pdf");
    sample_pdf(&source_pdf);
    let out = directory.path().join("out");
    std::fs::create_dir_all(&out).unwrap();

    let mut run = Run::new(Options {
        dpi: 200,
        ..Options::default()
    });
    let rendered = run.one(Tool::PdfToImages, &source_pdf, &out);
    let png = rendered[0].clone();

    let size = image::image_dimensions(&png).unwrap();
    assert!(size.0 > 500 && size.1 > 500);

    let converted = run.one(
        Tool::ConvertImages,
        &png,
        &directory.path().join("converted"),
    );
    assert_eq!(converted[0].extension().unwrap().to_string_lossy(), "png");

    let mut resize_options = Options {
        resize_limit: 200,
        ..Options::default()
    };
    resize_options.overwrite = true;
    let mut resized_run = Run::new(resize_options);
    let resized = resized_run.one(Tool::ResizeImages, &png, &directory.path().join("resized"));
    let dimensions = image::image_dimensions(&resized[0]).unwrap();
    assert_eq!(dimensions.0.max(dimensions.1), 200);

    if toolchain().tesseract.is_some() {
        let text = run.one(Tool::ImageOcr, &png, &directory.path().join("ocr"));
        let body = std::fs::read_to_string(&text[0]).unwrap();
        assert!(
            body.to_lowercase().contains("filetools"),
            "Tesseract output: {body:?}"
        );
    }

    if toolchain().has_python_tools() {
        let pdf = run.group(
            Tool::ImagesToPdf,
            &[png.clone(), png.clone()],
            &directory.path().join("album"),
        );
        let document = lopdf::Document::load(&pdf[0]).unwrap();
        assert_eq!(document.get_pages().len(), 2);
    }
}

#[test]
fn ocr_pdf_writes_searchable_copy() {
    use crate::catalog::Tool;

    if toolchain().tesseract.is_none() {
        eprintln!("skipping: Tesseract not installed");
        return;
    }

    let directory = workspace();
    let source = directory.path().join("sample.pdf");
    sample_pdf(&source);
    let out = directory.path().join("out");
    std::fs::create_dir_all(&out).unwrap();

    let mut run = Run::new(Options {
        dpi: 300,
        ..Options::default()
    });
    let outputs = run.one(Tool::OcrPdf, &source, &out);
    assert_eq!(outputs.len(), 2);

    let text = outputs
        .iter()
        .find(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .expect("text output");
    let body = std::fs::read_to_string(text).unwrap();
    assert!(
        body.to_lowercase().contains("test page"),
        "OCR text: {body:?}"
    );

    let pdf = outputs
        .iter()
        .find(|path| path.extension().is_some_and(|extension| extension == "pdf"))
        .expect("PDF output");
    assert!(std::fs::metadata(pdf).unwrap().len() > 1_000);
}

#[test]
fn text_and_file_tools_work() {
    use crate::catalog::Tool;

    let directory = workspace();
    let out = directory.path().join("out");
    std::fs::create_dir_all(&out).unwrap();

    let latin1 = directory.path().join("latin1.txt");
    std::fs::write(&latin1, b"Caf\xe9  \r\n\r\n\r\nlast line  \r\n").unwrap();
    let mut run = Run::new(Options::default());

    let encoded = run.one(Tool::EncodeText, &latin1, &out);
    let text = std::fs::read_to_string(&encoded[0]).unwrap();
    assert!(text.contains("Café"), "decoded: {text:?}");

    let cleaned = run.one(Tool::CleanText, &latin1, &out);
    let text = std::fs::read_to_string(&cleaned[0]).unwrap();
    assert_eq!(text, "Café\n\nlast line\n");

    let replace_options = Options {
        find: "line".to_owned(),
        replace: "row".to_owned(),
        preview: false,
        ..Options::default()
    };
    let mut replace_run = Run::new(replace_options);
    let replaced = replace_run.one(Tool::FindReplace, &latin1, &out);
    let text = std::fs::read_to_string(&replaced[0]).unwrap();
    assert!(text.contains("last row"), "replaced: {text:?}");

    let rename_options = Options {
        find: "latin1".to_owned(),
        replace: "utf8-sample".to_owned(),
        preview: false,
        ..Options::default()
    };
    let mut rename_run = Run::new(rename_options);
    rename_run.group(Tool::RenameFiles, std::slice::from_ref(&latin1), &out);
    let renamed = directory.path().join("utf8-sample.txt");
    assert!(renamed.exists(), "expected {renamed:?}");

    let hashes = run.group(Tool::Checksums, std::slice::from_ref(&renamed), &out);
    let manifest = std::fs::read_to_string(&hashes[0]).unwrap();
    assert!(manifest.contains("utf8-sample.txt"));

    let copy = directory.path().join("copy.txt");
    std::fs::copy(&renamed, &copy).unwrap();
    let report = run.group(Tool::FindDuplicates, &[renamed, copy], &out);
    let body = std::fs::read_to_string(&report[0]).unwrap();
    assert!(body.contains("Group 1"), "report: {body:?}");
}

#[test]
fn page_ranges_parse() {
    use filetools_documents::pdf::page_selection;

    assert_eq!(page_selection("", 5).unwrap(), vec![1, 2, 3, 4, 5]);
    assert_eq!(page_selection("2-3, 5", 5).unwrap(), vec![2, 3, 5]);
    assert_eq!(page_selection("4-", 5).unwrap(), vec![4, 5]);
    assert_eq!(page_selection("1-3, 2-4", 5).unwrap(), vec![1, 2, 3, 4]);
    assert_eq!(page_selection("5, 1, 5, 3", 5).unwrap(), vec![1, 3, 5]);
    assert!(page_selection("9", 5).is_err());
    assert!(page_selection("3-1", 5).is_err());
    assert!(page_selection("abc", 5).is_err());
}

#[test]
fn sparse_page_range_extracts_only_selected_pages() {
    use crate::catalog::Tool;

    if toolchain().pdftotext.is_none() {
        eprintln!("skipping: pdftotext not installed");
        return;
    }

    let directory = workspace();
    let source = directory.path().join("pages.pdf");
    sample_pdf_pages(&source, 3);
    let out = directory.path().join("out");
    std::fs::create_dir_all(&out).unwrap();

    let mut run = Run::new(Options {
        page_range: "1,3".to_owned(),
        ..Options::default()
    });
    let text = run.one(Tool::PdfToText, &source, &out);
    let body = std::fs::read_to_string(&text[0]).unwrap();
    assert!(body.contains("test page 1"), "pdftotext output: {body:?}");
    assert!(body.contains("test page 3"), "pdftotext output: {body:?}");
    assert!(!body.contains("test page 2"), "page 2 leaked: {body:?}");
}

#[cfg(unix)]
#[test]
fn cancelling_stops_a_running_command() {
    let cancel = std::sync::atomic::AtomicBool::new(true);
    let mut command = std::process::Command::new("sleep");
    command.arg("5");

    let started = std::time::Instant::now();
    let result = filetools_core::sys::run_capture_with_cancel(command, &cancel);

    assert_eq!(result.unwrap_err(), filetools_core::CANCELLED);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "cancel took {:?}",
        started.elapsed()
    );
}

#[test]
fn docx_page_span_rejects_sparse_ranges() {
    use filetools_documents::convert::docx_page_span;

    assert_eq!(docx_page_span(&[2, 3, 4], 5).unwrap(), (2, 4));
    assert_eq!(docx_page_span(&[1, 2, 3], 3).unwrap(), (1, 3));
    let error = docx_page_span(&[1, 3, 5], 7).unwrap_err();
    assert!(error.contains("consecutive"), "message: {error}");
    assert!(error.contains("1,3,5"), "message: {error}");
    assert!(
        !error.contains("1-5") && !error.contains("1-7"),
        "message must not suggest a wider range: {error}"
    );
}
