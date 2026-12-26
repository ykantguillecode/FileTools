use std::ffi::OsString;
use std::path::{Path, PathBuf};

use filetools_core::options::AudioFormat;
use filetools_core::{Ctx, ffmpeg, sys};

pub fn convert(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let probe = ffmpeg::probe(ctx, file)?;
    if !probe.audio {
        return Err("This file has no audio track.".to_owned());
    }
    let format = ctx.opts.audio_format;
    let rate = ctx.opts.audio_bitrate.clamp(32, 320);
    let (extension, codec): (&str, &[&str]) = match format {
        AudioFormat::Mp3 => ("mp3", &["libmp3lame", "-id3v2_version", "3"]),
        AudioFormat::M4a => ("m4a", &["aac", "-movflags", "+faststart"]),
        AudioFormat::Opus => ("opus", &["libopus"]),
        AudioFormat::Ogg => ("ogg", &["libvorbis"]),
        AudioFormat::Flac => ("flac", &["flac"]),
        AudioFormat::Wav => ("wav", &["pcm_s16le"]),
    };

    let mut args: Vec<OsString> = vec!["-i".into(), ffmpeg::file_arg(file)];
    // Ogg containers keep their tags on the audio stream, not the file.
    let extension_in = file.extension().unwrap_or_default().to_ascii_lowercase();
    let tags = match extension_in.to_str() {
        Some("ogg" | "oga" | "opus") => "0:s:a:0",
        _ => "0",
    };
    args.extend(["-map", "0:a:0", "-vn", "-map_metadata", tags, "-c:a"].map(Into::into));
    args.extend(codec.iter().map(Into::into));
    let rate = match format {
        AudioFormat::Flac | AudioFormat::Wav => None,
        AudioFormat::Opus => Some(["-b:a".to_owned(), format!("{}k", rate.min(256))]),
        // libvorbis refuses high bitrates on mono or low-rate input; a quality
        // level with about the same size always works.
        AudioFormat::Ogg => Some(["-q:a".to_owned(), vorbis_quality(rate).to_string()]),
        _ => Some(["-b:a".to_owned(), format!("{rate}k")]),
    };
    args.extend(rate.into_iter().flatten().map(Into::into));

    let target = ctx.output(file, extension);
    let target = ffmpeg::run(ctx, args, probe.duration, &target, (0.0, 1.0))?;
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

fn vorbis_quality(kbit: u32) -> u32 {
    match kbit {
        ..=128 => 4,
        129..=192 => 6,
        193..=256 => 8,
        _ => 9,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use filetools_core::ctx::claim_inputs;
    use filetools_core::options::Options;
    use filetools_core::sys::Toolchain;

    use super::*;

    #[test]
    fn keeps_tags_from_ogg_streams() {
        let Some(program) = sys::find_program(&["ffmpeg"]) else {
            eprintln!("skipped: ffmpeg is not installed");
            return;
        };
        let directory = tempfile::tempdir().unwrap();
        let toolchain = Toolchain {
            ffmpeg: Some(program.clone()),
            ..Toolchain::default()
        };
        for name in ["a.opus", "b.ogg"] {
            let input = directory.path().join(name);
            let status = sys::command(&program)
                .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=1"])
                .args(["-metadata", "title=Kept"])
                .arg(&input)
                .status()
                .unwrap();
            assert!(status.success());
            let opts = Options::default();
            let cancel = AtomicBool::new(false);
            let claimed = claim_inputs(std::slice::from_ref(&input));
            let mut emit = |_| {};
            let out = directory.path().to_path_buf();
            let mut ctx = Ctx::new(&opts, out, &toolchain, &cancel, &claimed, &mut emit);
            let output = convert(&input, &mut ctx).unwrap().remove(0);
            let probe = sys::command(&program)
                .args(["-hide_banner", "-i"])
                .arg(&output)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&probe.stderr);
            assert!(text.contains("Kept"), "{name}: {text}");
        }
    }

    #[test]
    fn converts_to_every_format() {
        let Some(program) = sys::find_program(&["ffmpeg"]) else {
            eprintln!("skipped: ffmpeg is not installed");
            return;
        };
        let directory = tempfile::tempdir().unwrap();
        // A colon in the name must not be read as a protocol.
        let input = directory.path().join("a: tone.wav");
        let status = sys::command(&program)
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=2"])
            .arg(ffmpeg::file_arg(&input))
            .status()
            .unwrap();
        assert!(status.success());
        let toolchain = Toolchain {
            ffmpeg: Some(program),
            ..Toolchain::default()
        };

        for format in AudioFormat::ALL {
            let opts = Options {
                audio_format: format,
                audio_bitrate: 320,
                ..Options::default()
            };
            let cancel = AtomicBool::new(false);
            let claimed = claim_inputs(std::slice::from_ref(&input));
            let mut emit = |_| {};
            let out = directory.path().to_path_buf();
            let mut ctx = Ctx::new(&opts, out, &toolchain, &cancel, &claimed, &mut emit);
            let files = convert(&input, &mut ctx).unwrap();
            assert_ne!(files[0], input);
            let probe = ffmpeg::probe(&mut ctx, &files[0]).unwrap();
            assert!(probe.audio, "{format:?}");
            assert!((probe.duration.unwrap() - 2.0).abs() < 0.2, "{format:?}");
        }
        // Only the input and six outputs: no temp folders left.
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 7);
    }
}
