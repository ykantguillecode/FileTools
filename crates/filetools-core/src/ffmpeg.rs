//! Shared FFmpeg probing and running.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use crate::{CANCELLED, Ctx, sys};

/// What `ffmpeg -i` says about a file.
#[derive(Debug, Default, PartialEq)]
pub struct Probe {
    /// Seconds.
    pub duration: Option<f64>,
    pub audio: bool,
    /// Cover art does not count.
    pub video: bool,
}

/// `file:path`, so a colon in a name is never read as a protocol.
pub fn file_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("file:");
    arg.push(path);
    arg
}

fn program(ctx: &Ctx) -> Result<std::path::PathBuf, String> {
    ctx.program(ctx.toolchain.ffmpeg.as_deref(), "ffmpeg")
}

pub fn probe(ctx: &mut Ctx, path: &Path) -> Result<Probe, String> {
    let mut command: Command = sys::command(&program(ctx)?);
    command.args(["-hide_banner", "-i"]).arg(file_arg(path));
    let mut text = String::new();
    // ffmpeg exits 1 without an output file, by design.
    let result = ctx.run_lines(command, |_, line| {
        text.push_str(line);
        text.push('\n');
    });
    if result.as_ref().is_err_and(|error| error == CANCELLED) {
        return Err(CANCELLED.to_owned());
    }
    let probe = parse(&text);
    if !probe.audio && !probe.video {
        let detail = result.err().unwrap_or_default();
        return Err(format!("ffmpeg found no audio or video here. {detail}"));
    }
    Ok(probe)
}

fn parse(text: &str) -> Probe {
    let mut probe = Probe::default();
    // Only stream and duration lines; metadata values can contain anything.
    for line in text.lines().map(str::trim_start) {
        if let Some(rest) = line.strip_prefix("Duration: ") {
            probe.duration = rest.split(',').next().and_then(|time| {
                time.split(':').try_fold(0.0, |total, part| {
                    part.parse::<f64>().ok().map(|part| total * 60.0 + part)
                })
            });
        } else if line.starts_with("Stream #") {
            probe.audio |= line.contains(": Audio:");
            probe.video |= line.contains(": Video:") && !line.contains("(attached pic)");
        }
    }
    probe
}

/// Run ffmpeg with `args` (inputs and codec options) and move the result to
/// `target`, which the caller has claimed. Progress is reported within `span`.
/// A failed or cancelled run leaves no file behind.
pub fn run(
    ctx: &mut Ctx,
    args: Vec<OsString>,
    duration: Option<f64>,
    target: &Path,
    span: (f32, f32),
) -> Result<(), String> {
    let ffmpeg = program(ctx)?;
    let temp = ctx.temp_dir()?;
    let mut name = OsString::from("out.");
    name.push(target.extension().unwrap_or_default());
    let partial = temp.path().join(name);

    let mut command = sys::command(&ffmpeg);
    command
        .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(["-nostats", "-progress", "pipe:1", "-y"])
        .args(args)
        .arg(file_arg(&partial));
    ctx.run_lines(command, |ctx, line| {
        let done = line
            .strip_prefix("out_time_us=")
            .and_then(|us| us.parse::<f64>().ok());
        if let (Some(done), Some(total)) = (done, duration.filter(|total| *total > 0.0)) {
            let fraction = (done / 1e6 / total).clamp(0.0, 1.0) as f32;
            ctx.progress(span.0 + (span.1 - span.0) * fraction, "Converting");
        }
    })?;

    sys::ensure_parent(target)?;
    std::fs::rename(&partial, target)
        .map_err(|error| format!("could not write {}: {error}", target.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_probe_output() {
        let text = "Input #0, mp3, from 'a':\n  title : x: Video: y\n  Duration: 01:02:03.50, start: 0\n  \
                    Stream #0:0: Audio: mp3, 44100 Hz\n  Stream #0:1: Video: png, rgb24 (attached pic)\n";
        let probe = parse(text);
        assert_eq!(probe.duration, Some(3723.5));
        assert!(probe.audio && !probe.video);
        assert_eq!(parse("  Duration: N/A, bitrate: N/A").duration, None);
    }
}
