use std::io::Write;
use std::path::{Path, PathBuf};

use filetools_core::{Ctx, sys};
use image::{DynamicImage, ImageFormat};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Png,
    Jpeg,
    Webp,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }
}

pub fn ocr(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let tesseract = ctx.program(ctx.toolchain.tesseract.as_deref(), "Tesseract")?;
    let language = if ctx.opts.ocr_lang.trim().is_empty() {
        "eng".to_owned()
    } else {
        ctx.opts.ocr_lang.trim().to_owned()
    };

    let mut command = sys::command(&tesseract);
    command
        .arg(file)
        .arg("stdout")
        .arg("-l")
        .arg(&language)
        .arg("--psm")
        .arg(ctx.opts.ocr_psm.clamp(0, 13).to_string());
    let text = ctx.run(command)?;

    if text.trim().is_empty() {
        return Err("Tesseract found no text in this image.".to_owned());
    }

    let target = ctx.output(file, "txt");
    sys::write_text(&target, text.trim_end())?;
    ctx.info(format!(
        "{} → {} ({language})",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

pub fn convert(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let image = image::open(file).map_err(|error| format!("could not read the image: {error}"))?;
    let image = limit_size(image, ctx.opts.max_dimension);
    let format = match ctx.opts.image_format {
        filetools_core::options::OutFormat::Keep => format_from_path(file),
        filetools_core::options::OutFormat::Png => Format::Png,
        filetools_core::options::OutFormat::Jpeg => Format::Jpeg,
        filetools_core::options::OutFormat::Webp => Format::Webp,
        other => return Err(format!("{} output is not implemented yet.", other.label())),
    };

    let target = ctx.output(file, format.extension());
    save(image, format, ctx.opts.quality, &target)?;
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

pub fn resize(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    if ctx.opts.resize_limit < 32 {
        return Err("Choose a maximum side of at least 32 pixels.".to_owned());
    }
    let image = image::open(file).map_err(|error| format!("could not read the image: {error}"))?;
    let format = format_from_path(file);
    let image = limit_size(image, ctx.opts.resize_limit);

    let target = ctx.output(file, format.extension());
    save(image, format, ctx.opts.quality, &target)?;
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

fn format_from_path(path: &Path) -> Format {
    match path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => Format::Jpeg,
        Some("webp") => Format::Webp,
        _ => Format::Png,
    }
}

fn limit_size(image: DynamicImage, limit: u32) -> DynamicImage {
    if limit == 0 {
        return image;
    }
    let (width, height) = (image.width(), image.height());
    let longest = width.max(height);
    if longest <= limit {
        return image;
    }
    let scale = limit as f32 / longest as f32;
    let new_width = ((width as f32 * scale).round() as u32).max(1);
    let new_height = ((height as f32 * scale).round() as u32).max(1);
    image.resize(new_width, new_height, image::imageops::FilterType::Lanczos3)
}

fn save(image: DynamicImage, format: Format, quality: u8, target: &Path) -> Result<(), String> {
    sys::ensure_parent(target)?;
    match format {
        Format::Jpeg => {
            let rgb = image.to_rgb8();
            let file = std::fs::File::create(target)
                .map_err(|error| format!("could not write {}: {error}", target.display()))?;
            let mut writer = std::io::BufWriter::new(file);
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut writer,
                quality.clamp(40, 100),
            );
            encoder
                .encode_image(&rgb)
                .map_err(|error| format!("could not encode JPEG: {error}"))?;
            writer
                .flush()
                .map_err(|error| format!("could not write {}: {error}", target.display()))?;
            Ok(())
        }
        Format::Png => image
            .save_with_format(target, ImageFormat::Png)
            .map_err(|error| format!("could not write {}: {error}", target.display())),
        Format::Webp => image
            .save_with_format(target, ImageFormat::WebP)
            .map_err(|error| format!("could not write {}: {error}", target.display())),
    }
}
