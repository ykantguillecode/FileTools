//! Resumable downloads with the system curl.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use filetools_core::sys;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    /// Names the partial file, so it must not be reused while one is on disk.
    pub id: u64,
    pub url: String,
    pub dir: PathBuf,
    pub state: State,
    pub error: Option<String>,
    pub saved: Option<PathBuf>,
}

/// Accept an http(s) address with a host and without embedded credentials.
pub fn parse_url(text: &str) -> Result<String, String> {
    let url = text.trim();
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("the address contains spaces".to_owned());
    }
    let (scheme, rest) = url.split_once("://").unwrap_or_default();
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err("only http and https addresses can be downloaded".to_owned());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // It would end up saved with the queue.
    if authority.contains('@') {
        return Err("addresses with a user name or password are not supported".to_owned());
    }
    if authority.is_empty() || authority.starts_with(':') || authority.contains('\\') {
        return Err("the address has no valid host".to_owned());
    }
    Ok(url.to_owned())
}

/// Download `item` into its folder, resuming an earlier attempt when the server
/// lets us, and return the published file. Cancelling keeps the partial file.
///
/// `data` holds the response headers between attempts.
pub fn fetch(
    curl: &Path,
    item: &Item,
    data: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    // Never recreated: it may be a drive that is not plugged in.
    if !item.dir.is_dir() {
        return Err(format!("the folder {} is missing", item.dir.display()));
    }
    fs::create_dir_all(data)
        .map_err(|error| format!("could not create {}: {error}", data.display()))?;
    let part = part_path(item);
    let headers = headers_path(item, data);

    let have = fs::metadata(&part).map(|meta| meta.len()).ok();
    let known = Response::read(&headers);
    if have.is_none() || have != known.total {
        // shortcut: a curl orphaned by a crash may still be writing to `part`;
        // lock it if that ever happens in practice.
        let resume = known.validator.filter(|_| {
            have.is_some_and(|have| have > 0 && known.total.is_none_or(|total| have < total))
        });
        let resumed = resume.is_some();
        match transfer(curl, item, data, resume, cancel) {
            Err(error) if resumed && error.contains("curl: (33)") => {
                transfer(curl, item, data, None, cancel)?;
            }
            other => other?,
        }
    }

    let response = Response::read(&headers);
    // curl writes nothing at all for an empty body.
    if !part.exists() {
        fs::File::create(&part)
            .map_err(|error| format!("could not write {}: {error}", part.display()))?;
    }
    let size = fs::metadata(&part).map(|meta| meta.len()).unwrap_or(0);
    if response.total.is_some_and(|total| total != size) {
        return Err("the downloaded file has the wrong size".to_owned());
    }
    let name = file_name(response.disposition.as_deref(), &item.url);
    let saved = sys::publish(&part, &item.dir.join(name), false)?;
    let _ = fs::remove_file(headers);
    Ok(saved)
}

/// Bytes on disk and the expected total, if the server announced it.
pub fn progress(item: &Item, data: &Path) -> (u64, Option<u64>) {
    let have = fs::metadata(part_path(item)).map_or(0, |meta| meta.len());
    (have, Response::read(&headers_path(item, data)).total)
}

/// Delete what an unfinished download left behind.
pub fn discard(item: &Item, data: &Path) {
    let _ = fs::remove_file(part_path(item));
    let _ = fs::remove_file(headers_path(item, data));
}

fn part_path(item: &Item) -> PathBuf {
    // Next to the destination, so publishing is a rename.
    item.dir.join(format!(".filetools-{}.part", item.id))
}

fn headers_path(item: &Item, data: &Path) -> PathBuf {
    data.join(format!("{}.headers", item.id))
}

/// One curl run: from scratch, or appending if `resume` holds a validator.
fn transfer(
    curl: &Path,
    item: &Item,
    data: &Path,
    resume: Option<String>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut command = sys::command(curl);
    command
        // `-q` only works as the first argument.
        .args(["-q", "-sS", "--fail", "--location", "--max-redirs", "10"])
        .args(["--globoff", "--proto", "=http,https"])
        .args(["--proto-redir", "=http,https", "--connect-timeout", "30"])
        .args(["--speed-limit", "1", "--speed-time", "60"]);
    match resume {
        Some(validator) => {
            command.args(["-C", "-", "-H", &format!("If-Range: {validator}")]);
        }
        None => {
            discard(item, data);
            command.arg("-D").arg(headers_path(item, data));
        }
    }
    command.arg("-o").arg(part_path(item));
    command.args(["--url", &item.url]);
    sys::run_capture_with_cancel(command, cancel).map(drop)
}

/// What the saved headers say about the file.
#[derive(Default)]
struct Response {
    total: Option<u64>,
    /// For `If-Range`: a strong ETag or, failing that, `Last-Modified`.
    validator: Option<String>,
    disposition: Option<String>,
}

impl Response {
    fn read(path: &Path) -> Self {
        let bytes = fs::read(path).unwrap_or_default();
        Self::parse(&String::from_utf8_lossy(&bytes))
    }

    fn parse(text: &str) -> Self {
        // Redirects leave one block each; only the last describes the file.
        let block = text.rfind("\nHTTP/").map_or(text, |at| &text[at + 1..]);
        let status = block.split_whitespace().nth(1).unwrap_or_default();
        if !status.starts_with('2') {
            return Self::default();
        }
        let header = |name: &str| {
            block.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case(name).then(|| value.trim())
            })
        };
        Self {
            total: header("content-length")
                .filter(|_| header("content-encoding").is_none())
                .and_then(|value| value.parse().ok()),
            validator: header("etag")
                .filter(|tag| !tag.starts_with("W/"))
                .or_else(|| header("last-modified"))
                .map(str::to_owned),
            disposition: header("content-disposition").map(str::to_owned),
        }
    }
}

/// `filename*`, `filename`, the last segment of the address or `download`.
fn file_name(disposition: Option<&str>, url: &str) -> String {
    let decode = |text: &str| percent_decode_str(text).decode_utf8_lossy().into_owned();
    let mut extended = None;
    let mut plain = None;
    let mut rest = disposition.unwrap_or_default();
    while !rest.is_empty() {
        // Split at the next `;` that is not inside quotes.
        let mut quoted = false;
        let mut escaped = false;
        let end = rest
            .find(|c| {
                let split = c == ';' && !quoted;
                quoted ^= c == '"' && !escaped;
                escaped = c == '\\' && quoted && !escaped;
                split
            })
            .unwrap_or(rest.len());
        if let Some((key, value)) = rest[..end].split_once('=') {
            let (key, value) = (key.trim(), value.trim());
            if key.eq_ignore_ascii_case("filename*") {
                extended = value
                    .split_once("''")
                    .filter(|(charset, _)| charset.eq_ignore_ascii_case("utf-8"))
                    .map(|(_, name)| decode(name));
            } else if key.eq_ignore_ascii_case("filename") {
                let inner = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
                let value = inner.unwrap_or(value);
                plain = Some(value.replace("\\\"", "\"").replace("\\\\", "\\"));
            }
        }
        rest = rest.get(end + 1..).unwrap_or_default();
    }

    let path = url.split(['?', '#']).next().unwrap_or_default();
    let segment = path
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .and_then(|(_, path)| path.rsplit('/').find(|part| !part.is_empty()))
        .map(decode);

    [extended, plain, segment]
        .into_iter()
        .flatten()
        .map(|name| safe_name(&name))
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| "download".to_owned())
}

/// A name every system accepts, at most 150 bytes long.
fn safe_name(name: &str) -> String {
    let mut name = sys::sanitise(name);
    if name.len() > 150 {
        // Keep a reasonable extension.
        let dot = name.rfind('.').filter(|dot| name.len() - dot <= 16);
        let extension = dot.map_or_else(String::new, |dot| name.split_off(dot));
        let mut end = 150 - extension.len();
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        name.push_str(&extension);
        name = sys::sanitise(&name);
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| matches!(c, '1'..='9')));
    if device {
        name.insert(0, '_');
    }
    name
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;

    #[derive(Clone)]
    struct Served {
        body: Vec<u8>,
        etag: &'static str,
        ranges: bool,
        /// Send only this much, then hang.
        stall_at: Option<usize>,
    }

    impl Served {
        fn new(body: Vec<u8>) -> Self {
            Self {
                body,
                etag: "\"one\"",
                ranges: true,
                stall_at: None,
            }
        }
    }

    type Shared<T> = Arc<Mutex<T>>;

    /// A one-file HTTP server; also records the `Range` of every request.
    fn serve(served: Served) -> (String, Shared<Served>, Shared<Vec<Option<usize>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
        let served = Arc::new(Mutex::new(served));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (shared, log) = (served.clone(), seen.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let served = shared.lock().unwrap().clone();
                let log = log.clone();
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                    let first = lines.next().unwrap().unwrap();
                    let (mut range, mut if_range) = (None, None);
                    for line in lines.map(Result::unwrap) {
                        if line.is_empty() {
                            break;
                        }
                        if let Some(value) = line.strip_prefix("Range: bytes=") {
                            range = value.trim_end_matches('-').parse::<usize>().ok();
                        }
                        if let Some(value) = line.strip_prefix("If-Range: ") {
                            if_range = Some(value.to_owned());
                        }
                    }
                    log.lock().unwrap().push(range);
                    if first.contains("/missing") {
                        let _ = stream
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\nno");
                        return;
                    }
                    let from = range
                        .filter(|_| served.ranges)
                        .filter(|_| if_range.is_none_or(|tag| tag == served.etag));
                    let status = match from {
                        Some(from) => format!(
                            "206 Partial Content\r\nContent-Range: bytes {from}-{}/{}",
                            served.body.len() - 1,
                            served.body.len()
                        ),
                        None => "200 OK".to_owned(),
                    };
                    let body = &served.body[from.unwrap_or(0)..];
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status}\r\nETag: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        served.etag,
                        body.len()
                    );
                    let _ = stream.write_all(&body[..served.stall_at.unwrap_or(body.len())]);
                    if served.stall_at.is_some() {
                        std::thread::sleep(Duration::from_secs(30));
                    }
                });
            }
        });
        (url, served, seen)
    }

    fn item(url: &str, dir: &Path) -> Item {
        Item {
            id: 1,
            url: url.to_owned(),
            dir: dir.to_path_buf(),
            state: State::Queued,
            error: None,
            saved: None,
        }
    }

    fn bytes(seed: u8) -> Vec<u8> {
        (0..1_000_000u32).map(|i| (i % 251) as u8 ^ seed).collect()
    }

    /// Start a download, cancel it half way and return the bytes kept.
    fn interrupt(curl: &Path, item: &Item, data: &Path) -> u64 {
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..500 {
                    if progress(item, data).0 > 0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                cancel.store(true, Ordering::Relaxed);
            });
            let result = fetch(curl, item, data, &cancel);
            assert_eq!(result.unwrap_err(), filetools_core::CANCELLED);
        });
        let (have, total) = progress(item, data);
        assert_eq!(total, Some(1_000_000));
        assert!(have > 0 && have < 1_000_000);
        have
    }

    /// Interrupt, change the server, resume: returns the `Range`s requested.
    fn resume_after(change: impl FnOnce(&mut Served)) -> Option<(u64, Vec<Option<usize>>)> {
        let curl = sys::find_program(&["curl"])?;
        let mut first = Served::new(bytes(0));
        first.stall_at = Some(500_000);
        let (url, served, seen) = serve(first);
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let item = item(&url, temp.path());
        let have = interrupt(&curl, &item, &data);

        let expected = {
            let mut served = served.lock().unwrap();
            served.stall_at = None;
            change(&mut served);
            served.body.clone()
        };
        let saved = fetch(&curl, &item, &data, &AtomicBool::new(false)).unwrap();
        assert_eq!(saved, temp.path().join("file.bin"));
        assert!(fs::read(saved).unwrap() == expected);
        assert!(!part_path(&item).exists() && !headers_path(&item, &data).exists());
        let seen = seen.lock().unwrap().clone();
        Some((have, seen))
    }

    #[test]
    fn resumes_where_it_stopped() {
        let Some((have, seen)) = resume_after(|_| {}) else {
            return;
        };
        assert_eq!(seen, [None, Some(have as usize)]);
    }

    #[test]
    fn restarts_when_the_file_changed() {
        let changed = |served: &mut Served| {
            served.body = bytes(7);
            served.etag = "\"two\"";
        };
        let Some((have, seen)) = resume_after(changed) else {
            return;
        };
        assert_eq!(seen, [None, Some(have as usize), None]);
    }

    #[test]
    fn restarts_without_range_support() {
        let Some((have, seen)) = resume_after(|served| served.ranges = false) else {
            return;
        };
        assert_eq!(seen, [None, Some(have as usize), None]);
    }

    #[test]
    fn errors_empty_files_and_existing_names() {
        let Some(curl) = sys::find_program(&["curl"]) else {
            return;
        };
        let (url, served, seen) = serve(Served::new(b"new".to_vec()));
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let cancel = AtomicBool::new(false);

        let missing = item(&url.replace("file.bin", "missing"), temp.path());
        assert!(fetch(&curl, &missing, &data, &cancel).is_err());
        discard(&missing, &data);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1); // `data`

        fs::write(temp.path().join("file.bin"), "old").unwrap();
        let again = item(&url, temp.path());
        let saved = fetch(&curl, &again, &data, &cancel).unwrap();
        assert_eq!(saved, temp.path().join("file (2).bin"));
        assert_eq!(fs::read(temp.path().join("file.bin")).unwrap(), b"old");

        served.lock().unwrap().body.clear();
        let saved = fetch(&curl, &again, &data, &cancel).unwrap();
        assert_eq!(fs::metadata(saved).unwrap().len(), 0);

        // A complete partial file is published without asking the server.
        fs::write(part_path(&again), "done").unwrap();
        fs::write(
            headers_path(&again, &data),
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\n",
        )
        .unwrap();
        let requests = seen.lock().unwrap().len();
        let saved = fetch(&curl, &again, &data, &cancel).unwrap();
        assert_eq!(fs::read(saved).unwrap(), b"done");
        assert_eq!(seen.lock().unwrap().len(), requests);

        let gone = item(&url, &temp.path().join("usb"));
        assert!(fetch(&curl, &gone, &data, &cancel).is_err());
        assert!(!gone.dir.exists());
    }

    #[test]
    fn addresses() {
        for good in [
            "http://a.org",
            " HTTPS://a.org:8/x?y=@ ",
            "http://[::1]:80/",
        ] {
            assert_eq!(parse_url(good).unwrap(), good.trim());
        }
        for bad in [
            "a.org/x",
            "ftp://a.org",
            "file:///etc/passwd",
            "http://",
            "http:///x",
            "http://:80",
            "http://me:secret@a.org",
            "http://a.org/x y",
            "http://a.org/\u{7}",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn names() {
        let url = "http://a.org/dir/my%20file.zip?token=1#top";
        for (header, name) in [
            (None, "my file.zip"),
            (Some("attachment; filename=\"a;b.txt\""), "a;b.txt"),
            (Some("attachment; filename=plain.txt"), "plain.txt"),
            (
                Some("attachment; filename=x; filename*=UTF-8''%C3%B1.txt"),
                "ñ.txt",
            ),
            (Some("attachment; filename=\"../../x\""), "-..-x"),
            (Some("attachment; filename=CON.txt"), "_CON.txt"),
            (Some("attachment; filename=com1"), "_com1"),
            (Some("attachment; filename=\"..\""), "my file.zip"),
        ] {
            assert_eq!(file_name(header, url), name, "{header:?}");
        }
        assert_eq!(file_name(None, "http://a.org/a%2Fb"), "a-b");
        assert_eq!(file_name(None, "http://a.org/"), "download");
        let long = file_name(None, &format!("http://a.org/{}.tar", "ñ".repeat(200)));
        assert!(long.len() <= 150 && long.ends_with("ñ.tar"));
    }

    #[test]
    fn headers_of_the_last_response() {
        let text = "HTTP/1.1 302 Found\r\nContent-Length: 9\r\n\r\n\
                    HTTP/2 200 \r\netag: W/\"x\"\r\nlast-modified: then\r\ncontent-length: 5\r\n\r\n";
        let response = Response::parse(text);
        assert_eq!(response.total, Some(5));
        assert_eq!(response.validator.as_deref(), Some("then"));
    }
}
