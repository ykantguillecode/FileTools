use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use filetools_core::options::OutFormat;
use filetools_core::{Ctx, ffmpeg, sys};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage};

pub fn ocr(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let tesseract = ctx.program(ctx.toolchain.tesseract.as_deref(), "Tesseract")?;
    let language = language(&ctx.opts.ocr_lang).to_owned();
    let psm = ctx.opts.ocr_psm;
    let text = read_text(&tesseract, file, &language, psm, ctx.cancel_flag())?;

    let target = ctx.output(file, "txt");
    let target = ctx.write_text(&target, &text)?;
    ctx.info(format!(
        "{} → {} ({language})",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

fn language(lang: &str) -> &str {
    match lang.trim() {
        "" => "eng",
        lang => lang,
    }
}

/// The text Tesseract reads in `file`, without trailing blank space.
pub fn read_text(
    tesseract: &Path,
    file: &Path,
    lang: &str,
    psm: u32,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let mut command = sys::command(tesseract);
    // Files already run in parallel; stop each tesseract from doing so too.
    command
        .env("OMP_THREAD_LIMIT", "1")
        .arg(file)
        .arg("stdout")
        .arg("-l")
        .arg(language(lang))
        .arg("--psm")
        .arg(psm.clamp(0, 13).to_string());
    let (text, _) = sys::run_capture_with_cancel(command, cancel)?;

    let text = text.trim_end();
    if text.is_empty() {
        return Err("Tesseract found no text in this image.".to_owned());
    }
    Ok(text.to_owned())
}

pub fn convert(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let (image, _) = load(file, ctx)?;
    let image = limit_size(image, ctx.opts.max_dimension);
    let format = match ctx.opts.image_format {
        OutFormat::Keep => format_from_path(file),
        format => format,
    };
    write(file, image, format, ctx)
}

pub fn resize(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    if ctx.opts.resize_limit < 32 {
        return Err("Choose a maximum side of at least 32 pixels.".to_owned());
    }
    let (image, rotated) = load(file, ctx)?;
    let limit = ctx.opts.resize_limit;
    let format = format_from_path(file);
    if rotated || image.width().max(image.height()) > limit {
        return write(file, limit_size(image, limit), format, ctx);
    }
    // Nothing to change: copy the bytes, so nothing is re-encoded or lost.
    let target = ctx.output(file, extension_for(format));
    let temp = ctx.temp_dir()?;
    let part = temp.path().join("copy");
    std::fs::copy(file, &part)
        .map_err(|error| format!("could not copy {}: {error}", sys::file_name(file)))?;
    let target = ctx.publish(&part, &target)?;
    Ok(written(file, target, ctx))
}

fn extension_for(format: OutFormat) -> &'static str {
    match format {
        OutFormat::Keep | OutFormat::Png => "png",
        OutFormat::Jpeg => "jpg",
        OutFormat::Webp => "webp",
        OutFormat::Gif => "gif",
        OutFormat::Bmp => "bmp",
        OutFormat::Tiff => "tiff",
        OutFormat::Ico => "ico",
        OutFormat::Avif => "avif",
    }
}

fn written(file: &Path, target: PathBuf, ctx: &mut Ctx) -> Vec<PathBuf> {
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    vec![target]
}

fn write(
    file: &Path,
    image: DynamicImage,
    format: OutFormat,
    ctx: &mut Ctx,
) -> Result<Vec<PathBuf>, String> {
    let target = ctx.output(file, extension_for(format));
    let target = save(image, format, &target, ctx)?;
    Ok(written(file, target, ctx))
}

fn extension_of(path: &Path) -> String {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn format_from_path(path: &Path) -> OutFormat {
    match extension_of(path).as_str() {
        "jpg" | "jpeg" => OutFormat::Jpeg,
        "webp" => OutFormat::Webp,
        "gif" => OutFormat::Gif,
        "bmp" => OutFormat::Bmp,
        "tif" | "tiff" => OutFormat::Tiff,
        "ico" => OutFormat::Ico,
        "avif" => OutFormat::Avif,
        _ => OutFormat::Png,
    }
}

/// Decode an image the right way up, and say whether that took a rotation.
/// AVIF goes through ffmpeg.
fn load(file: &Path, ctx: &mut Ctx) -> Result<(DynamicImage, bool), String> {
    if extension_of(file) != "avif" {
        return decode(file);
    }
    let temp = ctx.temp_dir()?;
    let png = temp.path().join("in.png");
    let args = vec![
        "-i".into(),
        ffmpeg::file_arg(file),
        "-frames:v".into(),
        "1".into(),
        "-update".into(),
        "1".into(),
    ];
    let png = ffmpeg::run(ctx, args, None, &png, (0.0, 1.0))?;
    decode(&png)
}

fn decode(file: &Path) -> Result<(DynamicImage, bool), String> {
    let read = || -> image::ImageResult<(DynamicImage, bool)> {
        let mut decoder = ImageReader::open(file)?
            .with_guessed_format()?
            .into_decoder()?;
        // Phone photos are stored sideways with an EXIF tag.
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Ok((image, orientation != Orientation::NoTransforms))
    };
    read().map_err(|error| format!("could not read the image: {error}"))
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

/// For formats without transparency.
fn on_white(image: DynamicImage) -> DynamicImage {
    if !image.color().has_alpha() {
        return DynamicImage::ImageRgb8(image.into_rgb8());
    }
    let image = image.into_rgba8();
    let mut white = RgbaImage::from_pixel(image.width(), image.height(), Rgba([255; 4]));
    image::imageops::overlay(&mut white, &image, 0, 0);
    DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(white).into_rgb8())
}

/// 8-bit RGB or RGBA, which every encoder accepts.
fn plain(image: DynamicImage) -> DynamicImage {
    if image.color().has_alpha() {
        DynamicImage::ImageRgba8(image.into_rgba8())
    } else {
        DynamicImage::ImageRgb8(image.into_rgb8())
    }
}

fn save(
    image: DynamicImage,
    format: OutFormat,
    target: &Path,
    ctx: &mut Ctx,
) -> Result<PathBuf, String> {
    let temp = ctx.temp_dir()?;
    let part = temp.path().join("out");
    let failed = |error: String| format!("could not write {}: {error}", target.display());
    let quality = ctx.opts.quality.clamp(40, 100);
    let (image, format) = match format {
        OutFormat::Jpeg => {
            let file = std::fs::File::create(&part).map_err(|error| failed(error.to_string()))?;
            let mut writer = std::io::BufWriter::new(file);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality)
                .encode_image(&on_white(image))
                .map_err(|error| failed(error.to_string()))?;
            writer.flush().map_err(|error| failed(error.to_string()))?;
            return ctx.publish(&part, target);
        }
        OutFormat::Avif => {
            let png = temp.path().join("in.png");
            // libaom would drop the alpha channel, so flatten first.
            on_white(image)
                .save_with_format(&png, ImageFormat::Png)
                .map_err(|error| failed(error.to_string()))?;
            let mut args = vec!["-i".into(), ffmpeg::file_arg(&png)];
            args.extend(
                [
                    "-frames:v",
                    "1",
                    "-c:v",
                    "libaom-av1",
                    "-still-picture",
                    "1",
                ]
                .map(Into::into),
            );
            args.extend(["-cpu-used", "6", "-pix_fmt", "yuv420p", "-crf"].map(Into::into));
            args.push((63 - quality / 2).to_string().into());
            return ffmpeg::run(ctx, args, None, target, (0.0, 1.0));
        }
        OutFormat::Keep | OutFormat::Png => (image, ImageFormat::Png),
        OutFormat::Webp => (plain(image), ImageFormat::WebP),
        OutFormat::Gif => (plain(image), ImageFormat::Gif),
        OutFormat::Bmp => (plain(image), ImageFormat::Bmp),
        OutFormat::Tiff => (plain(image), ImageFormat::Tiff),
        OutFormat::Ico => {
            let image = limit_size(image, 256);
            (
                DynamicImage::ImageRgba8(image.into_rgba8()),
                ImageFormat::Ico,
            )
        }
    };
    image
        .save_with_format(&part, format)
        .map_err(|error| failed(error.to_string()))?;
    ctx.publish(&part, target)
}

#[cfg(test)]
mod tests {
    use filetools_core::ctx::claim_inputs;
    use filetools_core::options::Options;
    use filetools_core::sys::Toolchain;

    use super::*;

    fn run(file: &Path, format: OutFormat, toolchain: &Toolchain) -> PathBuf {
        let opts = Options {
            image_format: format,
            ..Options::default()
        };
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(&[file.to_path_buf()]);
        let mut emit = |_| {};
        let out = file.parent().unwrap().to_path_buf();
        let mut ctx = Ctx::new(&opts, out, toolchain, &cancel, &claimed, &mut emit);
        convert(file, &mut ctx).unwrap().remove(0)
    }

    #[test]
    fn converts_between_formats() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("big.png");
        // Fully transparent, wider than ICO allows.
        DynamicImage::ImageRgba8(RgbaImage::new(600, 300))
            .save(&input)
            .unwrap();
        let toolchain = Toolchain {
            ffmpeg: sys::find_program(&["ffmpeg"]),
            ..Toolchain::default()
        };
        use OutFormat::{Avif, Bmp, Gif, Ico, Jpeg, Keep, Png, Tiff, Webp};
        for format in [Png, Jpeg, Webp, Gif, Bmp, Tiff, Ico] {
            let output = run(&input, format, &toolchain);
            let image = decode(&output).unwrap().0;
            let width = if format == Ico { 256 } else { 600 };
            assert_eq!(image.width(), width, "{format:?}");
            if format == Jpeg {
                assert_eq!(image.to_rgb8().get_pixel(0, 0).0, [255; 3]);
            }
            // "Keep" keeps the format it was given.
            let kept = run(&output, Keep, &toolchain);
            assert_eq!(extension_of(&kept), extension_of(&output));
        }
        if toolchain.ffmpeg.is_some() {
            let avif = run(&input, Avif, &toolchain);
            let back = run(&avif, Png, &toolchain);
            assert_eq!(decode(&back).unwrap().0.width(), 600);
        } else {
            eprintln!("AVIF skipped: ffmpeg is not installed");
        }
    }

    #[test]
    fn applies_exif_orientation() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("photo.jpg");
        DynamicImage::new_rgb8(40, 20).save(&path).unwrap();
        let jpeg = std::fs::read(&path).unwrap();
        // APP1 segment with a TIFF header and Orientation = 6 (rotate 90).
        let exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let tagged = [&jpeg[..2], exif, &jpeg[2..]].concat();
        std::fs::write(&path, tagged).unwrap();
        let (image, rotated) = decode(&path).unwrap();
        assert!(rotated);
        assert_eq!((image.width(), image.height()), (20, 40));
    }

    #[test]
    fn resize_copies_images_already_within_the_limit() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("small.jpg");
        DynamicImage::new_rgb8(40, 20).save(&input).unwrap();
        let opts = Options::default();
        let toolchain = Toolchain::default();
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(std::slice::from_ref(&input));
        let mut emit = |_| {};
        let out = directory.path().join("out");
        let mut ctx = Ctx::new(&opts, out, &toolchain, &cancel, &claimed, &mut emit);
        let output = resize(&input, &mut ctx).unwrap().remove(0);
        assert_eq!(
            std::fs::read(output).unwrap(),
            std::fs::read(&input).unwrap()
        );
    }

    #[test]
    fn failed_encode_keeps_the_existing_file() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("kept.webp");
        std::fs::write(&target, b"old").unwrap();
        let opts = Options {
            overwrite: true,
            ..Options::default()
        };
        let toolchain = Toolchain::default();
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(&[]);
        let mut emit = |_| {};
        let out = directory.path().to_path_buf();
        let mut ctx = Ctx::new(&opts, out, &toolchain, &cancel, &claimed, &mut emit);
        // WebP cannot be wider than 16383 pixels.
        let huge = DynamicImage::new_rgb8(20000, 1);
        assert!(save(huge, OutFormat::Webp, &target, &mut ctx).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"old");
    }

    #[test]
    fn reads_the_text_in_a_png() {
        let Some(tesseract) = sys::find_program(&["tesseract"]) else {
            eprintln!("OCR skipped: Tesseract is not installed");
            return;
        };
        // "HELLO" as 5x7 block letters, one byte per row.
        let glyphs: [[u8; 7]; 5] = [
            [17, 17, 17, 31, 17, 17, 17],
            [31, 16, 16, 30, 16, 16, 31],
            [16, 16, 16, 16, 16, 16, 31],
            [16, 16, 16, 16, 16, 16, 31],
            [14, 17, 17, 17, 17, 17, 14],
        ];
        let image = image::GrayImage::from_fn(440, 140, |x, y| {
            let (x, y) = (x.wrapping_sub(40) / 12, y.wrapping_sub(28) / 12);
            let ink = (x / 6 < 5 && x % 6 < 5 && y < 7)
                && glyphs[(x / 6) as usize][y as usize] & (16 >> (x % 6)) != 0;
            image::Luma([if ink { 0 } else { 255 }])
        });
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("hello.png");
        image.save(&path).unwrap();
        let cancel = AtomicBool::new(false);
        let text = read_text(&tesseract, &path, "", 7, &cancel).unwrap();
        assert_eq!(text, "HELLO");
    }
}
