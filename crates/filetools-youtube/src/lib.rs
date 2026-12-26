use std::path::{Path, PathBuf};
use std::process::Command;

use filetools_core::options::AudioFormat;
use filetools_core::{CANCELLED, Ctx, sys};

const BAD_LINK: &str = "That is not a YouTube video or playlist link.";

/// Validate a pasted link and rebuild it as a canonical YouTube URL.
pub fn parse_link(link: &str) -> Result<String, String> {
    canonical(link.trim()).ok_or_else(|| BAD_LINK.to_owned())
}

fn canonical(link: &str) -> Option<String> {
    if link.contains(|c: char| c.is_whitespace() || c.is_control() || c == '\\' || c == '@') {
        return None;
    }
    let rest = match link.split_once("://") {
        Some((scheme, rest))
            if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") =>
        {
            rest
        }
        Some(_) => return None,
        None => link,
    };
    let rest = rest.split('#').next()?;
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = path.trim_end_matches('/');
    let param = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
    };

    // A port stays part of the host, so it matches nothing here.
    let video = match host.to_ascii_lowercase().as_str() {
        "youtu.be" => path,
        "youtube.com"
        | "www.youtube.com"
        | "m.youtube.com"
        | "music.youtube.com"
        | "www.youtube-nocookie.com" => match path.split_once('/') {
            Some(("shorts" | "live" | "embed", id)) => id,
            None if path == "watch" => param("v")?,
            None if path == "playlist" => {
                let list = param("list")?;
                return is_id(list, 2..=64)
                    .then(|| format!("https://www.youtube.com/playlist?list={list}"));
            }
            _ => return None,
        },
        _ => return None,
    };
    is_id(video, 11..=11).then(|| format!("https://www.youtube.com/watch?v={video}"))
}

fn is_id(text: &str, length: std::ops::RangeInclusive<usize>) -> bool {
    length.contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Download one canonical URL from [`parse_link`], carried as a path because
/// jobs take paths. Report each finished file with [`Ctx::written`] as it lands,
/// so it survives a cancel, and return an empty list.
pub fn download(url: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let url = parse_link(url.to_str().ok_or(BAD_LINK)?)?;
    ctx.checkpoint()?;
    let temp = ctx.temp_dir()?;
    let command = command(&url, temp.path(), ctx)?;
    let inside = temp.path().canonicalize().map_err(|e| e.to_string())?;

    let mut saved = 0usize;
    let mut move_error = None;
    let video = !ctx.opts.yt_audio;
    ctx.progress(0.0, "Contacting YouTube");
    let result = ctx.run_lines(command, |ctx, line| {
        if let Some(path) = line.strip_prefix("ftfile|") {
            match keep(Path::new(path), &inside, ctx) {
                Ok(()) => saved += 1,
                Err(error) => move_error = Some(error),
            }
        } else if let Some((fraction, label)) = line
            .strip_prefix("ftprog|")
            .and_then(|fields| progress(fields, video))
        {
            ctx.progress(fraction, label);
        }
    });

    if let Some(error) = move_error {
        return Err(error);
    }
    match result {
        Err(error) if error == CANCELLED => Err(error),
        Err(error) if saved > 0 => {
            ctx.warn(format!("Some items failed: {error}"));
            Ok(Vec::new())
        }
        Err(error) if error.contains("[youtube") => {
            Err(format!("{error} YouTube changes often; update yt-dlp."))
        }
        Err(error) => Err(error),
        Ok(_) if saved == 0 => Err("yt-dlp downloaded nothing.".to_owned()),
        Ok(_) => Ok(Vec::new()),
    }
}

fn command(url: &str, temp: &Path, ctx: &Ctx) -> Result<Command, String> {
    let tools = ctx.toolchain;
    let ffmpeg = ctx.program(tools.ffmpeg.as_deref(), "ffmpeg")?;
    let mut command = match &tools.yt_dlp {
        Some(program) => sys::command(program),
        None => {
            let mut command = sys::command(&ctx.program(tools.uv.as_deref(), "yt-dlp")?);
            command.args([
                "tool",
                "run",
                "--quiet",
                "--from",
                "yt-dlp[default]",
                "yt-dlp",
            ]);
            command
        }
    };
    command.env("PYTHONUTF8", "1");
    command.args([
        "--ignore-config",
        "--newline",
        "--progress",
        "--color",
        "never",
    ]);
    command.arg("--no-mtime");
    command.arg(if url.contains("/playlist?") {
        "--yes-playlist"
    } else {
        "--no-playlist"
    });
    if let (None, Some(node), true) = (&tools.deno, &tools.node, tools.yt_dlp_js) {
        let mut runtime = std::ffi::OsString::from("node:");
        runtime.push(node);
        command.arg("--js-runtimes").arg(runtime);
    }
    command.arg("--ffmpeg-location").arg(ffmpeg);
    command.arg("-P").arg(temp);
    command.args(["-o", "%(title).150B [%(id)s].%(ext)s"]);
    command.args([
        "--progress-template",
        "download:ftprog|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|\
         %(progress.total_bytes_estimate)s|%(info.playlist_index)s|%(info.playlist_count)s|%(info.vcodec)s",
        "--print",
        "after_move:ftfile|%(filepath)s",
    ]);

    if ctx.opts.yt_audio {
        let format = match ctx.opts.audio_format {
            AudioFormat::Mp3 => "mp3",
            AudioFormat::M4a => "m4a",
            AudioFormat::Opus => "opus",
            AudioFormat::Ogg => "vorbis",
            AudioFormat::Flac => "flac",
            AudioFormat::Wav => "wav",
        };
        command.args(["-f", "bestaudio/best", "-x", "--audio-format", format]);
        command.arg("--audio-quality");
        let rate = ctx.opts.audio_bitrate.clamp(32, 320);
        // libvorbis refuses high bitrates on mono input, so use its quality scale.
        command.arg(match (ctx.opts.audio_format, rate) {
            (AudioFormat::Ogg, ..=128) => "4".to_owned(),
            (AudioFormat::Ogg, ..=192) => "6".to_owned(),
            (AudioFormat::Ogg, _) => "8".to_owned(),
            _ => format!("{rate}K"),
        });
        command.arg("--embed-metadata");
    } else {
        // `res` is the shorter side, so vertical videos keep their quality. It
        // prefers the largest size within the limit.
        let res = match ctx.opts.yt_height {
            0 => "res".to_owned(),
            height => format!("res:{height}"),
        };
        command.args(["-f", "bv*+ba/b", "-S"]);
        command.arg(format!("{res},vcodec:h264,acodec:aac"));
        command.args(["--merge-output-format", "mp4"]);
    }
    command.arg("--").arg(url);
    Ok(command)
}

/// Move a finished download out of the temp folder.
fn keep(path: &Path, inside: &Path, ctx: &mut Ctx) -> Result<(), String> {
    let real = path
        .canonicalize()
        .map_err(|error| format!("could not find the download {}: {error}", path.display()))?;
    let name = match real.file_name().and_then(|name| name.to_str()) {
        Some(name) if real.starts_with(inside) => name.to_owned(),
        _ => return Err(format!("unexpected download path: {}", path.display())),
    };
    let target = ctx.publish(&real, &ctx.out_named(&name))?;
    ctx.info(format!("Saved {}", sys::file_name(&target)));
    ctx.written(target);
    Ok(())
}

/// `downloaded|total|estimate|item|items|vcodec`, with `NA` for unknown values.
/// A video comes as two streams, so the video one fills 90 % and the audio one
/// the rest, instead of the bar running twice.
fn progress(fields: &str, video: bool) -> Option<(f32, String)> {
    let audio_track = video && fields.ends_with("|none");
    let mut fields = fields.split('|').map(|field| field.parse::<f64>().ok());
    let mut next = || fields.next().flatten();
    let (done, total, estimate, item, items) = (next(), next(), next(), next(), next());
    let part = match (done, total.or(estimate)) {
        (Some(done), Some(total)) if total > 0.0 => (done / total).min(1.0),
        _ => 0.0,
    };
    let part = match (video, audio_track) {
        (false, _) => part,
        (true, false) => part * 0.9,
        (true, true) => 0.9 + part * 0.1,
    };
    let (fraction, label) = match (item, items) {
        (Some(item), Some(items)) if items > 1.0 => (
            (item - 1.0 + part) / items,
            format!("Downloading {item} of {items}"),
        ),
        _ => (part, "Downloading".to_owned()),
    };
    Some((fraction as f32, label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuilds_good_links() {
        let watch = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
        for link in [
            " https://www.youtube.com/watch?v=jNQXAC9IVRw&list=PL123&t=3 ",
            "youtube.com/watch?app=desktop&v=jNQXAC9IVRw",
            "http://youtu.be/jNQXAC9IVRw?si=x",
            "https://m.youtube.com/shorts/jNQXAC9IVRw/",
            "https://music.youtube.com/live/jNQXAC9IVRw",
            "https://www.youtube-nocookie.com/embed/jNQXAC9IVRw#x",
        ] {
            assert_eq!(parse_link(link).as_deref(), Ok(watch), "{link}");
        }
        assert_eq!(
            parse_link("youtube.com/playlist?list=PL_a-1").as_deref(),
            Ok("https://www.youtube.com/playlist?list=PL_a-1")
        );
    }

    #[test]
    fn rejects_everything_else() {
        for link in [
            "",
            "--exec=rm -rf ~",
            "--exec=id",
            "jNQXAC9IVRw",
            "https://youtube.com.evil.com/watch?v=jNQXAC9IVRw",
            "https://youtube.com@evil.com/watch?v=jNQXAC9IVRw",
            "https://evil.com/?u=youtube.com/watch?v=jNQXAC9IVRw",
            "https://youtube.com:8080/watch?v=jNQXAC9IVRw",
            "https://youtube.com\\@evil.com/watch?v=jNQXAC9IVRw",
            "ftp://youtube.com/watch?v=jNQXAC9IVRw",
            "file:///etc/passwd",
            "https://youtube.com/watch?v=short",
            "https://youtube.com/watch?v=jNQXAC9IVR;",
            "https://youtube.com/playlist?list=a$(id)",
            "https://youtube.com/@channel",
        ] {
            assert!(parse_link(link).is_err(), "{link}");
        }
    }

    #[test]
    fn limits_resolution_by_the_shorter_side() {
        use std::sync::atomic::AtomicBool;

        use filetools_core::ctx::claim_inputs;
        use filetools_core::options::Options;
        use filetools_core::sys::Toolchain;

        let opts = Options {
            yt_height: 720,
            ..Options::default()
        };
        let toolchain = Toolchain {
            ffmpeg: Some("ffmpeg".into()),
            yt_dlp: Some("yt-dlp".into()),
            ..Toolchain::default()
        };
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(&[]);
        let mut emit = |_| {};
        let ctx = Ctx::new(
            &opts,
            "out".into(),
            &toolchain,
            &cancel,
            &claimed,
            &mut emit,
        );
        let command = command("url", Path::new("temp"), &ctx).unwrap();
        let args: Vec<_> = command.get_args().filter_map(|a| a.to_str()).collect();
        assert!(args.contains(&"res:720,vcodec:h264,acodec:aac"), "{args:?}");
        assert!(!args.iter().any(|a| a.contains("height")), "{args:?}");
    }

    #[test]
    fn reads_progress_lines() {
        let at = |fields, video| progress(fields, video).unwrap().0;
        assert_eq!(at("50|100|NA|NA|NA|none", false), 0.5);
        assert_eq!(at("50|NA|200.0|2|4|none", false), 0.3125);
        assert_eq!(at("NA|NA|NA|NA|NA|NA", false), 0.0);
        assert_eq!(at("100|100|NA|NA|NA|avc1", true), 0.9);
        assert!((at("50|100|NA|NA|NA|none", true) - 0.95).abs() < 1e-6);
    }

    /// Needs the network, ffmpeg and yt-dlp or uv. Downloads stay in
    /// `FILETOOLS_YT_DIR` when set.
    #[test]
    #[ignore]
    fn downloads_and_cancels_for_real() {
        use std::sync::atomic::{AtomicBool, Ordering};

        use filetools_core::Event;
        use filetools_core::ctx::claim_inputs;
        use filetools_core::options::Options;
        use filetools_core::sys::Toolchain;

        let temp = tempfile::tempdir().unwrap();
        let out = std::env::var_os("FILETOOLS_YT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| temp.path().to_path_buf());
        let toolchain = Toolchain::detect();
        let url = Path::new("https://www.youtube.com/watch?v=jNQXAC9IVRw");

        // `cancel_at`: cancel once this label of progress shows up.
        let run = |audio: bool, folder: &str, cancel_at: Option<&str>| {
            let opts = Options {
                yt_audio: audio,
                ..Options::default()
            };
            let cancel = AtomicBool::new(false);
            let claimed = claim_inputs(&[]);
            let mut written = Vec::new();
            let mut emit = |event| match event {
                Event::Written(path) => written.push(path),
                Event::Progress {
                    label, fraction, ..
                } => {
                    println!("{label} {fraction:.2}");
                    if cancel_at == Some(label.as_str()) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                Event::Log(level, message) => println!("{level:?}: {message}"),
                _ => {}
            };
            let dir = out.join(folder);
            let mut ctx = Ctx::new(&opts, dir, &toolchain, &cancel, &claimed, &mut emit);
            download(url, &mut ctx).map(|_| written)
        };

        for (audio, folder) in [(true, "mp3"), (false, "video")] {
            let written = run(audio, folder, None).unwrap();
            assert_eq!(written.len(), 1);
            assert!(std::fs::metadata(&written[0]).unwrap().len() > 10_000);
        }
        assert_eq!(
            run(false, "cancel", Some("Downloading")).unwrap_err(),
            CANCELLED
        );
        assert_eq!(std::fs::read_dir(out.join("cancel")).unwrap().count(), 0);
    }
}
