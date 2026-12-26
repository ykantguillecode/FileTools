use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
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
    pub ocr_langs: Vec<String>,
}

impl Toolchain {
    pub fn detect() -> Self {
        let tesseract = find_program(&["tesseract"]);
        let ocr_langs = tesseract
            .as_deref()
            .map(list_tesseract_langs)
            .unwrap_or_default();

        Self {
            markitdown: find_program(&["markitdown"]),
            tesseract,
            uv: find_program(&["uv"]),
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

/// Run a command and return its stdout, turning a non-zero exit into a short,
/// human-readable error built from stderr.
pub fn run(command: Command) -> Result<String, String> {
    let (stdout, _) = run_capture(command)?;
    Ok(stdout)
}

pub fn run_capture(mut command: Command) -> Result<(String, String), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command
        .output()
        .map_err(|error| format!("could not start {program}: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let detail = concise(&stderr);
        return Err(if detail.is_empty() {
            format!("{program} exited with {}", output.status)
        } else {
            detail
        });
    }
    Ok((stdout, stderr))
}

/// Like [`run_capture`], but kills the child as soon as the job is cancelled,
/// so a long conversion stops when the user asks it to.
pub fn run_capture_with_cancel(
    mut command: Command,
    cancel: &AtomicBool,
) -> Result<(String, String), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("could not start {program}: {error}"))?;

    let stdout = read_pipe(child.stdout.take());
    let stderr = read_pipe(child.stderr.take());

    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::ctx::CANCELLED.to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("could not wait for {program}: {error}"));
            }
        }
    };

    let stdout = stdout
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stderr = stderr
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout).into_owned();
    let stderr = String::from_utf8_lossy(&stderr).into_owned();

    if !status.success() {
        let detail = concise(&stderr);
        return Err(if detail.is_empty() {
            format!("{program} exited with {status}")
        } else {
            detail
        });
    }
    Ok((stdout, stderr))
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

pub fn unique_path(path: PathBuf, overwrite: bool) -> PathBuf {
    if overwrite || !path.exists() {
        return path;
    }
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_owned());
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().into_owned());
    for index in 2..1000 {
        let name = match &extension {
            Some(ext) => format!("{stem} ({index}).{ext}"),
            None => format!("{stem} ({index})"),
        };
        let candidate = path.with_file_name(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    path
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

pub fn write_text(path: &Path, text: &str) -> Result<(), String> {
    ensure_parent(path)?;
    std::fs::write(path, text)
        .map_err(|error| format!("could not write {}: {error}", path.display()))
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

/// Replace characters that are not allowed in a file name.
pub fn sanitise(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '-',
            other => other,
        })
        .collect();
    cleaned.trim().trim_matches('.').to_owned()
}
