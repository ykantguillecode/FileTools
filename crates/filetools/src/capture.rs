//! Screen area capture, with each system's own selector.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{SystemTime, UNIX_EPOCH};

/// Let the user select part of the screen and return it as an image file, or
/// `None` if they cancel. Blocks until then: call it off the UI thread. `cancel`
/// ends the wait on Windows, where the snipping tool reports nothing.
///
/// The file is normally inside `dir`. The desktop portal chooses its own place,
/// possibly the user's Pictures folder, so only delete what is inside `dir`.
pub fn area(dir: &Path, cancel: &AtomicBool) -> Result<Option<PathBuf>, String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    take(dir.join(format!("screen-{nanos}.png")), cancel)
}

/// Run a screenshot program that writes `file`; no file means cancelled.
#[cfg(not(windows))]
fn run(program: &Path, args: &[&str], file: PathBuf) -> Result<Option<PathBuf>, String> {
    let output = filetools_core::sys::command(program)
        .args(args)
        .arg(&file)
        .output()
        .map_err(|error| format!("could not start {}: {error}", program.display()))?;
    if std::fs::metadata(&file).is_ok_and(|file| file.len() > 0) {
        return Ok(Some(file));
    }
    let error = filetools_core::sys::concise(&String::from_utf8_lossy(&output.stderr));
    let lower = error.to_lowercase();
    if output.status.success()
        || error.is_empty()
        || lower.contains("cancel")
        || lower.contains("abort")
    {
        Ok(None)
    } else {
        Err(error)
    }
}

#[cfg(target_os = "macos")]
fn take(file: PathBuf, _cancel: &AtomicBool) -> Result<Option<PathBuf>, String> {
    run(Path::new("/usr/sbin/screencapture"), &["-i", "-x"], file)
}

#[cfg(windows)]
fn take(file: PathBuf, cancel: &AtomicBool) -> Result<Option<PathBuf>, String> {
    use std::time::{Duration, Instant};

    let failed = |error: arboard::Error| format!("could not read the clipboard: {error}");
    let mut clipboard = arboard::Clipboard::new().map_err(failed)?;
    let before = clipboard.get_image().ok().map(|image| image.bytes);
    opener::open("ms-screenclip:")
        .map_err(|error| format!("could not open the screen snipping tool: {error}"))?;

    // A dismissed snipping tool looks like a slow user: wait for the limit.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60)
        && !cancel.load(std::sync::atomic::Ordering::Relaxed)
    {
        std::thread::sleep(Duration::from_millis(300));
        let Ok(image) = clipboard.get_image() else {
            continue;
        };
        if before.as_ref() == Some(&image.bytes) {
            continue;
        }
        image::RgbaImage::from_raw(
            image.width as u32,
            image.height as u32,
            image.bytes.into_owned(),
        )
        .ok_or("the clipboard image is incomplete")?
        .save(&file)
        .map_err(|error| format!("could not write {}: {error}", file.display()))?;
        return Ok(Some(file));
    }
    Ok(None)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn take(file: PathBuf, _cancel: &AtomicBool) -> Result<Option<PathBuf>, String> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let find = |name: &str| filetools_core::sys::find_program(&[name]);
    match program(&desktop, wayland, find) {
        Some((program, args)) => run(&program, args, file),
        None => portal().map_err(|error| format!("could not take a screenshot: {error}")),
    }
}

/// The screenshot program to use and its arguments; `None` means the portal.
#[cfg(not(any(windows, target_os = "macos")))]
fn program(
    desktop: &str,
    wayland: bool,
    find: impl Fn(&str) -> Option<PathBuf>,
) -> Option<(PathBuf, &'static [&'static str])> {
    // KDE's portal offers no area selection.
    if desktop.split(':').any(|name| name == "KDE")
        && let Some(spectacle) = find("spectacle")
    {
        return Some((spectacle, &["-i", "-b", "-n", "-r", "-o"]));
    }
    if wayland {
        return None;
    }
    let tools: [(&str, &'static [&'static str]); 3] = [
        ("gnome-screenshot", &["-a", "-f"]),
        ("maim", &["-s"]),
        ("scrot", &["-s"]),
    ];
    tools
        .into_iter()
        .find_map(|(name, args)| Some((find(name)?, args)))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn portal() -> zbus::Result<Option<PathBuf>> {
    use std::collections::HashMap;
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    const DESTINATION: &str = "org.freedesktop.portal.Desktop";
    let connection = Connection::session()?;
    let sender = connection
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let token = format!("filetools{}", std::process::id());
    // Subscribe before asking so a fast answer is not lost.
    let request = Proxy::new(
        &connection,
        DESTINATION,
        format!("/org/freedesktop/portal/desktop/request/{sender}/{token}"),
        "org.freedesktop.portal.Request",
    )?;
    let mut responses = request.receive_signal("Response")?;

    let options = HashMap::from([
        ("handle_token", Value::from(token.as_str())),
        ("interactive", Value::from(true)),
    ]);
    let _: OwnedObjectPath = Proxy::new(
        &connection,
        DESTINATION,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
    )?
    .call("Screenshot", &("", options))?;

    let failed = |message: &str| zbus::Error::Failure(message.to_owned());
    let message = responses
        .next()
        .ok_or_else(|| failed("the portal did not answer"))?;
    let (code, mut results) = message
        .body()
        .deserialize::<(u32, HashMap<String, OwnedValue>)>()?;
    match code {
        0 => results
            .remove("uri")
            .and_then(|uri| String::try_from(uri).ok())
            .and_then(|uri| path_from_uri(&uri))
            .map(Some)
            .ok_or_else(|| failed("the portal returned no file")),
        1 => Ok(None),
        _ => Err(failed("the portal refused")),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn path_from_uri(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;

    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let bytes: Vec<u8> = percent_encoding::percent_decode_str(path).collect();
    path.starts_with('/')
        .then(|| std::ffi::OsString::from_vec(bytes).into())
}

#[cfg(all(test, not(any(windows, target_os = "macos"))))]
mod tests {
    use super::*;

    #[test]
    fn portal_uris_become_paths() {
        assert_eq!(
            path_from_uri("file:///home/a/Screen%20%C3%B1%23.png"),
            Some(PathBuf::from("/home/a/Screen ñ#.png"))
        );
        assert_eq!(
            path_from_uri("file://localhost/a.png"),
            Some(PathBuf::from("/a.png"))
        );
        assert_eq!(path_from_uri("file://host/a.png"), None);
        assert_eq!(path_from_uri("https://a/b.png"), None);
    }

    #[test]
    fn the_desktop_picks_the_screenshot_program() {
        let all = |name: &str| Some(PathBuf::from(name));
        let picked = |desktop, wayland, find: &dyn Fn(&str) -> Option<PathBuf>| {
            program(desktop, wayland, find).map(|(program, _)| program)
        };
        let path = |name: &str| Some(PathBuf::from(name));
        assert_eq!(picked("KDE", true, &all), path("spectacle"));
        assert_eq!(picked("GNOME", true, &all), None);
        assert_eq!(picked("GNOME", false, &all), path("gnome-screenshot"));
        let scrot = |name: &str| (name == "scrot").then(|| PathBuf::from(name));
        assert_eq!(picked("KDE", false, &scrot), path("scrot"));
        assert_eq!(picked("XFCE", false, &|_| None), None);
    }
}
