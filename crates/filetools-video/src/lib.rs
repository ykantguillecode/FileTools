use std::ffi::OsString;
use std::path::{Path, PathBuf};

use filetools_core::options::{VideoFormat, VideoQuality};
use filetools_core::{CANCELLED, Ctx, ffmpeg, sys};

pub fn convert(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let probe = ffmpeg::probe(ctx, file)?;
    if !probe.video {
        return Err("This file has no video track.".to_owned());
    }
    let format = ctx.opts.video_format;
    let extension = match format {
        VideoFormat::Mp4 => "mp4",
        VideoFormat::Mkv => "mkv",
        VideoFormat::Mov => "mov",
        VideoFormat::Webm => "webm",
        VideoFormat::Gif => "gif",
    };
    let target = ctx.output(file, extension);
    let input: [OsString; 2] = ["-i".into(), ffmpeg::file_arg(file)];

    let target = if format == VideoFormat::Gif {
        // Two passes: the one-pass `split` filter buffers the whole clip in RAM.
        const SCALE: &str = "fps=12,scale=min(640\\,iw):-2:flags=lanczos";
        let temp = ctx.temp_dir()?;
        let palette = temp.path().join("palette.png");
        let mut args = input.to_vec();
        args.extend(["-map", "0:V:0", "-vf"].map(Into::into));
        args.push(format!("{SCALE},palettegen").into());
        args.extend(["-frames:v", "1", "-update", "1"].map(Into::into));
        ffmpeg::run(ctx, args, probe.duration, &palette, (0.0, 0.3))?;

        let mut args = input.to_vec();
        args.extend(["-i".into(), ffmpeg::file_arg(&palette), "-lavfi".into()]);
        args.push(format!("[0:V:0]{SCALE}[x];[x][1:v]paletteuse").into());
        ffmpeg::run(ctx, args, probe.duration, &target, (0.3, 1.0))?
    } else {
        let copy = ctx.opts.video_copy && format != VideoFormat::Webm;
        let mut args = input.to_vec();
        args.extend(["-map", "0:V:0", "-map", "0:a?", "-sn", "-dn"].map(Into::into));
        args.extend(["-map_metadata", "0"].map(Into::into));
        if copy {
            args.extend(["-c", "copy"].map(Into::into));
        } else {
            encode_args(ctx, format, &mut args);
        }
        if matches!(format, VideoFormat::Mp4 | VideoFormat::Mov) {
            args.extend(["-movflags", "+faststart"].map(Into::into));
        }
        ffmpeg::run(ctx, args, probe.duration, &target, (0.0, 1.0)).map_err(|error| {
            if copy && error != CANCELLED {
                format!("{error} Turn off 'no re-encode' for this file.")
            } else {
                error
            }
        })?
    };

    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

fn encode_args(ctx: &Ctx, format: VideoFormat, args: &mut Vec<OsString>) {
    let webm = format == VideoFormat::Webm;
    let crf = match (ctx.opts.video_quality, webm) {
        (VideoQuality::High, false) => "18",
        (VideoQuality::Balanced, false) => "23",
        (VideoQuality::Small, false) => "28",
        (VideoQuality::High, true) => "24",
        (VideoQuality::Balanced, true) => "32",
        (VideoQuality::Small, true) => "38",
    };
    let codec: &[&str] = if webm {
        &[
            "-c:v",
            "libvpx-vp9",
            "-b:v",
            "0",
            "-row-mt",
            "1",
            "-deadline",
            "good",
            "-cpu-used",
            "4",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "libopus",
            "-b:a",
            "128k",
        ]
    } else {
        &[
            "-c:v", "libx264", "-preset", "medium", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a",
            "192k",
        ]
    };
    args.extend(codec.iter().map(Into::into));
    args.extend(["-crf", crf, "-vf"].map(Into::into));
    // H.264 needs even dimensions.
    args.push(match ctx.opts.video_height {
        0 => "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
        height => format!("scale=-2:trunc(min({height}\\,ih)/2)*2").into(),
    });
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use filetools_core::Event;
    use filetools_core::ctx::claim_inputs;
    use filetools_core::options::Options;
    use filetools_core::sys::Toolchain;

    use super::*;

    #[test]
    fn converts_copies_and_cancels() {
        let Some(program) = sys::find_program(&["ffmpeg"]) else {
            eprintln!("skipped: ffmpeg is not installed");
            return;
        };
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("clip.mkv");
        let status = sys::command(&program)
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=s=321x241:d=2",
            ])
            .args(["-f", "lavfi", "-i", "sine=duration=2", "-c:v", "libx264"])
            .args(["-pix_fmt", "yuv444p", "-c:a", "aac"])
            .arg(&input)
            .status()
            .unwrap();
        assert!(status.success());
        let toolchain = Toolchain {
            ffmpeg: Some(program),
            ..Toolchain::default()
        };

        let run = |opts: Options, cancelled: bool| {
            let cancel = AtomicBool::new(false);
            let claimed = claim_inputs(std::slice::from_ref(&input));
            let mut progress = 0.0f32;
            let mut emit = |event| {
                if let Event::Progress { fraction, .. } = event {
                    progress = progress.max(fraction);
                    if cancelled {
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            };
            let out = directory.path().join("out");
            let mut ctx = Ctx::new(&opts, out, &toolchain, &cancel, &claimed, &mut emit);
            let result = convert(&input, &mut ctx);
            if let Ok(files) = &result {
                assert!(ffmpeg::probe(&mut ctx, &files[0]).unwrap().video);
                assert!(progress > 0.5, "progress {progress}");
            }
            result
        };

        for format in VideoFormat::ALL {
            let opts = Options {
                video_format: format,
                video_height: if format == VideoFormat::Mkv { 120 } else { 0 },
                ..Options::default()
            };
            run(opts, false).unwrap_or_else(|error| panic!("{format:?}: {error}"));
        }
        let copy = Options {
            video_copy: true,
            ..Options::default()
        };
        run(copy, false).unwrap();

        let before = std::fs::read_dir(directory.path().join("out"))
            .unwrap()
            .count();
        // A cancel that lands after ffmpeg has already exited is still a success,
        // so only the files on disk are checked then.
        let cancelled = run(Options::default(), true);
        let after = std::fs::read_dir(directory.path().join("out"))
            .unwrap()
            .count();
        match cancelled {
            Err(error) => {
                assert_eq!(error, CANCELLED);
                assert_eq!(after, before, "a partial file or temp folder was left");
            }
            Ok(_) => assert_eq!(after, before + 1),
        }
    }
}
