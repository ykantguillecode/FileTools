use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// Look for an executable on `PATH`, then in the usual per-user install spots.
/// Desktop launches often have a shorter `PATH` than a terminal, which is why
/// the extra directories are searched even when they are not listed.
pub fn find_program(names: &[&str]) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".cargo/bin"));
    }
    dirs.push(PathBuf::from("/usr/local/bin"));
    dirs.push(PathBuf::from("/usr/bin"));
    dirs.push(PathBuf::from("/bin"));
    dirs.push(PathBuf::from("/opt/homebrew/bin"));

    for dir in dirs {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            #[cfg(windows)]
            {
                let candidate = dir.join(format!("{name}.exe"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[derive(Clone, Default)]
pub struct Toolchain {
    pub markitdown: Option<PathBuf>,
    pub tesseract: Option<PathBuf>,
    pub uv: Option<PathBuf>,
    pub python: Option<PathBuf>,
    pub pdftotext: Option<PathBuf>,
    pub pdftoppm: Option<PathBuf>,
    pub pdftocairo: Option<PathBuf>,
    pub pdfinfo: Option<PathBuf>,
    pub pdfunite: Option<PathBuf>,
    pub pdfseparate: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub yt_dlp: Option<PathBuf>,
    pub node: Option<PathBuf>,
    pub deno: Option<PathBuf>,
    pub curl: Option<PathBuf>,
    /// The yt-dlp that would run (installed or through uv) accepts `--js-runtimes`.
    pub yt_dlp_js: bool,
    pub ocr_langs: Vec<String>,
}

impl Toolchain {
    pub fn detect() -> Self {
        let tesseract = find_program(&["tesseract"]);
        let ocr_langs = tesseract
            .as_deref()
            .map(list_tesseract_langs)
            .unwrap_or_default();

        let uv = find_program(&["uv"]);
        let yt_dlp = find_program(&["yt-dlp"]);
        // uv fetches a current release. Versions are dates, so they sort as text.
        let yt_dlp_js = match &yt_dlp {
            Some(program) => command(program)
                .arg("--version")
                .output()
                .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() >= "2025.11.12"),
            None => uv.is_some(),
        };

        Self {
            ffmpeg: find_program(&["ffmpeg"]),
            yt_dlp,
            node: find_program(&["node", "nodejs"]),
            deno: find_program(&["deno"]),
            curl: find_program(&["curl"]),
            yt_dlp_js,
            markitdown: find_program(&["markitdown"]),
            tesseract,
            uv,
            python: find_program(&["python3", "python"]),
            pdftotext: find_program(&["pdftotext"]),
            pdftoppm: find_program(&["pdftoppm"]),
            pdftocairo: find_program(&["pdftocairo"]),
            pdfinfo: find_program(&["pdfinfo"]),
            pdfunite: find_program(&["pdfunite"]),
            pdfseparate: find_program(&["pdfseparate"]),
            ocr_langs,
        }
    }

    pub fn has_markitdown(&self) -> bool {
        self.markitdown.is_some() || self.python.is_some()
    }

    pub fn has_poppler(&self) -> bool {
        self.pdfinfo.is_some() && self.pdftoppm.is_some() && self.pdftotext.is_some()
    }

    pub fn has_python_tools(&self) -> bool {
        self.uv.is_some() || self.python.is_some()
    }
}

fn list_tesseract_langs(tesseract: &Path) -> Vec<String> {
    let mut command = command(tesseract);
    command.arg("--list-langs");
    let Ok(output) = command.output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let text = if text.trim().is_empty() {
        String::from_utf8_lossy(&output.stderr).into_owned()
    } else {
        text.into_owned()
    };
    text.lines()
        .skip(1)
        .map(str::trim)
        .filter(|line| {
            !line.is_empty() && line.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .map(str::to_owned)
        .collect()
}

pub fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

/// Spawn with piped output in its own process group, so that cancelling also
/// kills whatever the child started (uv → Python, yt-dlp → ffmpeg).
fn spawn_group(command: &mut Command) -> Result<Child, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    command.spawn().map_err(|error| {
        format!(
            "could not start {}: {error}",
            command.get_program().to_string_lossy()
        )
    })
}

fn kill_group(child: &mut Child) {
    #[cfg(unix)]
    // SAFETY: plain syscall; the child is not reaped yet, so its pid is still ours.
    unsafe {
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn wait_or_cancel(
    child: &mut Child,
    program: &str,
    cancel: &AtomicBool,
) -> Result<ExitStatus, String> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill_group(child);
            return Err(crate::ctx::CANCELLED.to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(error) => {
                kill_group(child);
                return Err(format!("could not wait for {program}: {error}"));
            }
        }
    }
}

/// A short, human-readable error built from stderr.
fn exit_error(program: &str, status: ExitStatus, stderr: &str) -> String {
    let detail = concise(stderr);
    if detail.is_empty() {
        format!("{program} exited with {status}")
    } else {
        detail
    }
}

/// Run a command and keep stdout and stderr, killing its process group as soon
/// as the job is cancelled.
pub fn run_capture_with_cancel(
    mut command: Command,
    cancel: &AtomicBool,
) -> Result<(String, String), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = spawn_group(&mut command)?;

    let stdout = read_pipe(child.stdout.take());
    let stderr = read_pipe(child.stderr.take());
    let status = wait_or_cancel(&mut child, &program, cancel)?;

    let stdout = stdout
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout).into_owned();
    let stderr = String::from_utf8_lossy(&stderr).into_owned();

    if !status.success() {
        return Err(exit_error(&program, status, &stderr));
    }
    Ok((stdout, stderr))
}

/// Like [`run_capture_with_cancel`], but hands over stdout and stderr line by
/// line as they arrive. Returns the last lines of stderr.
pub fn run_lines_with_cancel(
    mut command: Command,
    cancel: &AtomicBool,
    mut on_line: impl FnMut(&str),
) -> Result<String, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = spawn_group(&mut command)?;
    let (sender, receiver) = channel();
    send_lines(child.stdout.take(), false, sender.clone());
    send_lines(child.stderr.take(), true, sender);

    let mut tail = VecDeque::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill_group(&mut child);
            return Err(crate::ctx::CANCELLED.to_owned());
        }
        match receiver.recv_timeout(Duration::from_millis(50)) {
            Ok((is_stderr, line)) => {
                on_line(&line);
                if is_stderr {
                    tail.push_back(line);
                    if tail.len() > 40 {
                        tail.pop_front();
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = wait_or_cancel(&mut child, &program, cancel)?;
    let tail = Vec::from(tail).join("\n");
    if !status.success() {
        return Err(exit_error(&program, status, &tail));
    }
    Ok(tail)
}

fn send_lines<R: Read + Send + 'static>(
    pipe: Option<R>,
    is_stderr: bool,
    sender: Sender<(bool, String)>,
) {
    let Some(pipe) = pipe else { return };
    std::thread::spawn(move || {
        for line in BufReader::new(pipe).split(b'\n') {
            let Ok(line) = line else { break };
            let line = String::from_utf8_lossy(&line)
                .trim_end_matches('\r')
                .to_owned();
            if sender.send((is_stderr, line)).is_err() {
                break;
            }
        }
    });
}

fn read_pipe<R: Read + Send + 'static>(
    pipe: Option<R>,
) -> Option<std::thread::JoinHandle<Vec<u8>>> {
    pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = pipe.read_to_end(&mut buffer);
            buffer
        })
    })
}

pub fn concise(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let start = lines.len().saturating_sub(4);
    lines[start..].join(" ")
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// `name (index).ext`
pub fn numbered(path: &Path, index: u64) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_owned());
    path.with_file_name(match path.extension() {
        Some(ext) => format!("{stem} ({index}).{}", ext.to_string_lossy()),
        None => format!("{stem} ({index})"),
    })
}

pub fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    Ok(())
}

/// Move a finished `part` to `target` and return where it landed. Unless
/// `overwrite` is set, a file that appeared at `target` in the meantime is kept
/// and the next free numbered name is used.
pub fn publish(part: &Path, target: &Path, overwrite: bool) -> Result<PathBuf, String> {
    ensure_parent(target)?;
    let failed =
        |path: &Path, error: std::io::Error| format!("could not write {}: {error}", path.display());
    let mut path = target.to_path_buf();
    if overwrite {
        if let Ok(old) = std::fs::metadata(&path) {
            let _ = std::fs::set_permissions(part, old.permissions());
        }
    } else {
        // `create_new` reserves the name atomically; the rename then fills it.
        let mut index = 1;
        while let Err(error) = std::fs::File::create_new(&path) {
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(failed(&path, error));
            }
            index += 1;
            path = numbered(target, index);
        }
    }
    std::fs::rename(part, &path).map_err(|error| {
        if !overwrite {
            let _ = std::fs::remove_file(&path);
        }
        failed(&path, error)
    })?;
    Ok(path)
}

/// Replace `path` in one step: a failed write leaves the old content intact.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    // Write through a symlink rather than replacing it.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let failed = |error: std::io::Error| format!("could not write {}: {error}", path.display());
    ensure_parent(&path)?;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    let temp = tempfile::Builder::new()
        .prefix(".filetools-")
        .tempdir_in(parent.unwrap_or(Path::new(".")))
        .map_err(failed)?;
    let part = temp.path().join("part");
    std::fs::write(&part, bytes).map_err(failed)?;
    publish(&part, &path, true).map(drop)
}

pub fn reveal(path: &Path) {
    let target = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| path.to_path_buf())
    };
    let _ = opener::open(target);
}

/// Open a file with the desktop's default program.
pub fn open(path: &Path) {
    let _ = opener::open(path);
}

/// Replace characters that are not allowed in a file name.
pub fn sanitise(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            control if control.is_control() => '-',
            other => other,
        })
        .collect();
    cleaned.trim().trim_matches('.').to_owned()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn cancel_kills_grandchildren() {
        let cancel = AtomicBool::new(false);
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 30 & echo $!; wait"]);
        let mut pid = String::new();
        let result = run_lines_with_cancel(command, &cancel, |line| {
            pid = line.to_owned();
            cancel.store(true, Ordering::Relaxed);
        });
        assert_eq!(result.unwrap_err(), crate::CANCELLED);

        // Gone, or a zombie waiting for init.
        let dead = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .map_or(true, |stat| stat.contains(") Z"))
        });
        assert!(dead, "sleep {pid} survived the cancel");
    }
}
