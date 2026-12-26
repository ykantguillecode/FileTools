use std::path::{Path, PathBuf};

use filetools_core::{Ctx, sys};

/// Decode bytes as UTF-8 when possible, otherwise ask chardetng for the most
/// likely legacy encoding. Returns the text and the encoding name to show.
pub fn decode(bytes: &[u8]) -> (String, String) {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (text.to_owned(), "UTF-8".to_owned());
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let encoding = detector.guess(None, chardetng::Utf8Detection::Allow);
    let (text, _, _) = encoding.decode(bytes);
    (text.into_owned(), encoding.name().to_owned())
}

pub fn read_text(path: &Path) -> Result<(String, String), String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("could not read {}: {error}", path.display()))?;
    if bytes.iter().take(4096).any(|byte| *byte == 0) {
        return Err(format!(
            "{} does not look like a text file",
            sys::file_name(path)
        ));
    }
    // Valid UTF-8 (the common case) is moved, not copied.
    Ok(match String::from_utf8(bytes) {
        Ok(text) => (text, "UTF-8".to_owned()),
        Err(error) => decode(error.as_bytes()),
    })
}

pub fn to_utf8(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let (text, encoding) = read_text(file)?;
    let target = ctx.output_suffixed(file, "utf8", "txt");
    let target = ctx.write_text(&target, &text)?;
    let note = if encoding == "UTF-8" {
        format!(
            "{} was already UTF-8 → {}",
            sys::file_name(file),
            sys::file_name(&target)
        )
    } else {
        format!(
            "{} ({encoding}) → {} (UTF-8)",
            sys::file_name(file),
            sys::file_name(&target)
        )
    };
    ctx.info(note);
    Ok(vec![target])
}

pub fn clean(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let (text, _) = read_text(file)?;
    let normalised = text.replace("\r\n", "\n").replace('\r', "\n");

    let mut lines: Vec<&str> = Vec::new();
    let mut previous_blank = false;
    for line in normalised.lines() {
        let line = line.trim_end();
        let blank = line.is_empty();
        if blank && previous_blank {
            continue;
        }
        lines.push(line);
        previous_blank = blank;
    }
    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }

    let mut cleaned = lines.join("\n");
    cleaned.push('\n');
    let target = ctx.output_suffixed(file, "clean", "txt");
    let target = ctx.write_text(&target, &cleaned)?;
    ctx.info(format!(
        "{} → {}",
        sys::file_name(file),
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

pub fn find_replace(file: &Path, ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    if ctx.opts.find.is_empty() {
        return Err("Enter something to find.".to_owned());
    }
    let regex = ctx.opts.regex()?;
    let (text, _) = read_text(file)?;
    let name = sys::file_name(file);

    let matches: Vec<_> = regex.find_iter(&text).collect();
    if matches.is_empty() {
        ctx.note(format!("{name}: no matches"));
        return Ok(Vec::new());
    }

    if ctx.opts.preview {
        for m in matches.iter().take(3) {
            let line_number = text[..m.start()].matches('\n').count() + 1;
            let line = text.lines().nth(line_number - 1).unwrap_or("").trim();
            let excerpt: String = line.chars().take(96).collect();
            ctx.note(format!("{name}:{line_number}: {excerpt}"));
        }
        let more = matches.len().saturating_sub(3);
        ctx.info(format!(
            "{name}: {} match{}{}",
            matches.len(),
            if matches.len() == 1 { "" } else { "es" },
            if more > 0 {
                format!(" ({more} more)")
            } else {
                String::new()
            }
        ));
        return Ok(Vec::new());
    }

    let replaced = if ctx.opts.use_regex {
        regex
            .replace_all(&text, ctx.opts.replace.as_str())
            .into_owned()
    } else {
        regex
            .replace_all(&text, regex::NoExpand(&ctx.opts.replace))
            .into_owned()
    };

    let extension = file
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_else(|| "txt".to_owned());
    let target = ctx.output_suffixed(file, "replaced", &extension);
    let target = ctx.write_text(&target, &replaced)?;
    ctx.info(format!(
        "{name}: {} replacement{} → {}",
        matches.len(),
        if matches.len() == 1 { "" } else { "s" },
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

#[cfg(test)]
mod tests {
    use super::*;
    use filetools_core::ctx::claim_inputs;
    use filetools_core::options::Options;
    use filetools_core::sys::Toolchain;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn preview_cuts_long_accented_lines_safely() {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join("notas.txt");
        // Byte 96 falls inside an "á".
        std::fs::write(&input, format!("a{}\n", "á".repeat(100))).unwrap();
        let opts = Options {
            find: "á".to_owned(),
            preview: true,
            ..Options::default()
        };
        let toolchain = Toolchain::default();
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(&[]);
        let mut emit = |_| {};
        let mut ctx = Ctx::new(
            &opts,
            directory.path().to_path_buf(),
            &toolchain,
            &cancel,
            &claimed,
            &mut emit,
        );
        assert!(find_replace(&input, &mut ctx).unwrap().is_empty());
    }
}
