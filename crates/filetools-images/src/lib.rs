use std::io::Write;
use std::path::{Path, PathBuf};

use filetools_core::options::OutFormat;
use filetools_core::{Ctx, ffmpeg, sys};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage};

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
    let image = load(file, ctx)?;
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
    let image = load(file, ctx)?;
    let image = limit_size(image, ctx.opts.resize_limit);
    write(file, image, format_from_path(file), ctx)
}

fn write(
    file: &Path,
    image: DynamicImage,
    format: OutFormat,
    ctx: &mut Ctx,
) -> Result<Vec<PathBuf>, String> {
    let extension = match format {
        OutFormat::Keep | OutFormat::Png => "png",
        OutFormat::Jpeg => "jpg",
        OutFormat::Webp => "webp",
        OutFormat::Gif => "gif",
        OutFormat::Bmp => "bmp",
        OutFormat::Tiff => "tiff",
        OutFormat::Ico => "ico",
        OutFormat::Avif => "avif",
    };
    let target = ctx.output(file, extension);
    save(image, format, &target, ctx)?;
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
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

/// Decode an image the right way up. AVIF goes through ffmpeg.
fn load(file: &Path, ctx: &mut Ctx) -> Result<DynamicImage, String> {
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
    ffmpeg::run(ctx, args, None, &png, (0.0, 1.0))?;
    decode(&png)
}

fn decode(file: &Path) -> Result<DynamicImage, String> {
    let read = || -> image::ImageResult<DynamicImage> {
        let mut decoder = ImageReader::open(file)?
            .with_guessed_format()?
            .into_decoder()?;
        // Phone photos are stored sideways with an EXIF tag.
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Ok(image)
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
) -> Result<(), String> {
    sys::ensure_parent(target)?;
    let failed = |error: String| format!("could not write {}: {error}", target.display());
    let quality = ctx.opts.quality.clamp(40, 100);
    let (image, format) = match format {
        OutFormat::Jpeg => {
            let file = std::fs::File::create(target).map_err(|error| failed(error.to_string()))?;
            let mut writer = std::io::BufWriter::new(file);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality)
                .encode_image(&on_white(image))
                .map_err(|error| failed(error.to_string()))?;
            return writer.flush().map_err(|error| failed(error.to_string()));
        }
        OutFormat::Avif => {
            let temp = ctx.temp_dir()?;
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
        .save_with_format(target, format)
        .map_err(|error| failed(error.to_string()))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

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
            let image = decode(&output).unwrap();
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
            assert_eq!(decode(&back).unwrap().width(), 600);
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
        let image = decode(&path).unwrap();
        assert_eq!((image.width(), image.height()), (20, 40));
    }
}
