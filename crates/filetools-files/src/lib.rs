use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use filetools_core::{CANCELLED, Ctx, parallel, sys};

/// How much of a file is compared before reading all of it.
const HEAD: u64 = 64 * 1024;

/// Run `hash` over `files` in parallel. A file that cannot be read yields its
/// own error instead of stopping the rest; only cancelling stops the job.
fn hash_all<T: Sync, H: Send>(
    files: &[T],
    ctx: &mut Ctx,
    verb: &str,
    hash: impl Fn(&T, &AtomicBool) -> Result<H, String> + Sync,
) -> Result<Vec<Result<H, String>>, String> {
    let cancel = ctx.cancel_flag();
    parallel(
        files,
        ctx.workers,
        cancel,
        |_, file| match hash(file, cancel) {
            Err(error) if error == CANCELLED => Err(error),
            result => Ok(result),
        },
        |done| {
            ctx.progress(
                done as f32 / files.len() as f32,
                format!("{verb} {done} of {}", files.len()),
            )
        },
    )
}

pub fn checksums(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let hashes = hash_all(files, ctx, "Hashed", |file, cancel| hash_file(file, cancel))?;
    let mut manifest = String::new();
    let mut hashed = 0usize;
    for (file, hash) in files.iter().zip(hashes) {
        match hash {
            Ok(hash) => {
                hashed += 1;
                manifest.push_str(&format!("{hash}  {}\n", sys::file_name(file)));
            }
            Err(error) => {
                ctx.warn(format!("Skipped: {error}"));
                // `sha256sum -c` ignores comment lines.
                manifest.push_str(&format!("# skipped: {}\n", sys::file_name(file)));
            }
        }
    }
    if hashed == 0 {
        return Err("None of the files could be read.".to_owned());
    }

    let target = ctx.out_named("SHA256SUMS.txt");
    let target = ctx.write_text(&target, &manifest)?;
    ctx.progress(1.0, "Manifest written");
    ctx.info(format!(
        "{hashed} hash{} → {}",
        if hashed == 1 { "" } else { "es" },
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

pub fn duplicates(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let mut skipped = Vec::new();
    let mut by_size: BTreeMap<u64, Vec<&PathBuf>> = BTreeMap::new();
    for file in files {
        match std::fs::metadata(file) {
            Ok(metadata) => by_size.entry(metadata.len()).or_default().push(file),
            Err(error) => skipped.push((
                file,
                format!("could not read {}: {error}", sys::file_name(file)),
            )),
        }
    }
    let candidates: Vec<(u64, &PathBuf)> = by_size
        .into_iter()
        .filter(|(_, same)| same.len() > 1)
        .flat_map(|(size, same)| same.into_iter().map(move |file| (size, file)))
        .collect();

    // First the head of every candidate, then the whole file only where those match.
    let heads = hash_all(&candidates, ctx, "Compared", |(_, file), cancel| {
        blake_hash(file, HEAD, cancel)
    })?;
    let mut by_head: HashMap<(u64, [u8; 32]), Vec<&PathBuf>> = HashMap::new();
    for (&(size, file), head) in candidates.iter().zip(heads) {
        match head {
            Ok(head) => by_head.entry((size, head.into())).or_default().push(file),
            Err(error) => skipped.push((file, error)),
        }
    }

    // Keyed so that iteration goes from the largest size down.
    let mut by_hash: BTreeMap<(Reverse<u64>, [u8; 32]), Vec<&PathBuf>> = BTreeMap::new();
    let mut long = Vec::new();
    for ((size, head), same) in by_head {
        if same.len() < 2 {
            continue;
        }
        if size <= HEAD {
            by_hash.insert((Reverse(size), head), same);
        } else {
            long.extend(same.into_iter().map(|file| (size, file)));
        }
    }
    // `by_head` is unordered; keep the report stable.
    long.sort_unstable();
    let full = hash_all(&long, ctx, "Read", |(_, file), cancel| {
        blake_hash(file, u64::MAX, cancel)
    })?;
    for (&(size, file), hash) in long.iter().zip(full) {
        match hash {
            Ok(hash) => by_hash
                .entry((Reverse(size), hash.into()))
                .or_default()
                .push(file),
            Err(error) => skipped.push((file, error)),
        }
    }

    let groups: Vec<(u64, Vec<&PathBuf>)> = by_hash
        .into_iter()
        .filter(|(_, group)| group.len() > 1)
        .map(|((Reverse(size), _), group)| (size, group))
        .collect();
    let copies: usize = groups.iter().map(|(_, group)| group.len()).sum();
    let reclaimable: u64 = groups
        .iter()
        .map(|(size, group)| size * (group.len() as u64 - 1))
        .sum();

    let mut report = String::new();
    if groups.is_empty() {
        report.push_str("No duplicate files found.\n");
    } else {
        report.push_str(&format!(
            "{} group{} · {} copies · {} reclaimable\n\n",
            groups.len(),
            if groups.len() == 1 { "" } else { "s" },
            copies,
            sys::human_size(reclaimable)
        ));
        for (index, (size, group)) in groups.iter().enumerate() {
            report.push_str(&format!(
                "Group {} — {} files, {} each\n",
                index + 1,
                group.len(),
                sys::human_size(*size)
            ));
            for file in group {
                report.push_str(&format!("  {}\n", file.display()));
            }
            report.push('\n');
        }
    }
    if !skipped.is_empty() {
        report.push_str("\nSkipped (could not be read):\n");
        for (file, error) in &skipped {
            ctx.warn(format!("Skipped: {error}"));
            report.push_str(&format!("  {}\n", file.display()));
        }
    }

    let target = ctx.out_named("duplicates.txt");
    let target = ctx.write_text(&target, &report)?;
    ctx.progress(1.0, "Comparison finished");

    if groups.is_empty() {
        ctx.info("No duplicates found.");
    } else {
        ctx.info(format!(
            "{} groups, {} copies, {} reclaimable → {}",
            groups.len(),
            copies,
            sys::human_size(reclaimable),
            sys::file_name(&target)
        ));
    }
    Ok(vec![target])
}

pub fn rename(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    if ctx.opts.find.is_empty() {
        return Err("Enter the text to replace in the file names.".to_owned());
    }
    let regex = ctx.opts.regex()?;

    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
    for file in files {
        let Some(stem) = file
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
        else {
            continue;
        };
        let new_stem = if ctx.opts.use_regex {
            regex
                .replace_all(&stem, ctx.opts.replace.as_str())
                .into_owned()
        } else {
            stem.replace(&ctx.opts.find, &ctx.opts.replace)
        };
        let new_stem = sys::sanitise(&new_stem);
        if new_stem.is_empty() || new_stem == stem {
            continue;
        }
        let name = match file.extension() {
            Some(extension) => format!("{new_stem}.{}", extension.to_string_lossy()),
            None => new_stem,
        };
        plan.push((file.clone(), file.with_file_name(name)));
    }

    if plan.is_empty() {
        ctx.note("No file name matched the pattern.");
        return Ok(Vec::new());
    }

    let mut claimed: HashSet<PathBuf> = files.iter().cloned().collect();
    let mut outputs = Vec::new();

    for (index, (old, new)) in plan.iter().enumerate() {
        ctx.checkpoint()?;
        ctx.progress(index as f32 / plan.len() as f32, sys::file_name(old));
        if !claimed.insert(new.clone()) || new.exists() {
            ctx.warn(format!(
                "{} → {} skipped: the name is already taken.",
                sys::file_name(old),
                sys::file_name(new)
            ));
            continue;
        }
        if ctx.opts.preview {
            ctx.info(format!("{} → {}", sys::file_name(old), sys::file_name(new)));
        } else {
            std::fs::rename(old, new)
                .map_err(|error| format!("could not rename {}: {error}", sys::file_name(old)))?;
            outputs.push(new.clone());
            ctx.info(format!("{} → {}", sys::file_name(old), sys::file_name(new)));
        }
    }

    if ctx.opts.preview {
        ctx.info(format!(
            "Preview only: {} rename{} ready. Turn off Preview to apply.",
            plan.len(),
            if plan.len() == 1 { "" } else { "s" }
        ));
    }

    Ok(outputs)
}

/// Feed up to `limit` bytes of a file to `update`, checking for cancellation
/// between chunks.
fn read_chunks(
    path: &Path,
    limit: u64,
    cancel: &AtomicBool,
    mut update: impl FnMut(&[u8]),
) -> Result<(), String> {
    let failed = |error| format!("could not read {}: {error}", sys::file_name(path));
    let mut file = std::fs::File::open(path).map_err(failed)?.take(limit);
    let mut buffer = vec![0u8; limit.min(1024 * 1024) as usize];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.to_owned());
        }
        match file.read(&mut buffer).map_err(failed)? {
            0 => return Ok(()),
            read => update(&buffer[..read]),
        }
    }
}

pub fn hash_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    read_chunks(path, u64::MAX, cancel, |chunk| hasher.update(chunk))?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// BLAKE3 of the first `limit` bytes.
pub fn blake_hash(path: &Path, limit: u64, cancel: &AtomicBool) -> Result<blake3::Hash, String> {
    let mut hasher = blake3::Hasher::new();
    read_chunks(path, limit, cancel, |chunk| {
        hasher.update(chunk);
    })?;
    Ok(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use filetools_core::ctx::claim_inputs;
    use filetools_core::options::Options;
    use filetools_core::sys::Toolchain;

    #[test]
    fn same_size_different_content_is_not_a_duplicate() {
        let directory = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = directory.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let big = vec![7u8; 200_000];
        let mut tail = big.clone();
        *tail.last_mut().unwrap() = 8;
        let mut files = vec![
            write("big-a", &big),
            write("big-b", &big),
            write("big-tail", &tail),
            write("small-a", b"abc"),
            write("small-b", b"abd"),
        ];
        files.push(directory.path().join("missing"));
        let opts = Options::default();
        let toolchain = Toolchain::default();
        let cancel = AtomicBool::new(false);
        let claimed = claim_inputs(&files);
        let mut emit = |_| {};
        let out = directory.path().join("out");
        let mut ctx = Ctx::new(&opts, out, &toolchain, &cancel, &claimed, &mut emit);
        ctx.workers = 4;

        let report = std::fs::read_to_string(&duplicates(&files, &mut ctx).unwrap()[0]).unwrap();
        assert!(report.starts_with("1 group · 2 copies"), "{report}");
        assert!(report.contains("big-a") && report.contains("big-b"));
        assert!(!report.contains("big-tail") && !report.contains("small-"));
        assert!(report.contains("Skipped") && report.contains("missing"));
        // An unreadable file is listed, not fatal.
        let manifest = std::fs::read_to_string(&checksums(&files, &mut ctx).unwrap()[0]).unwrap();
        assert!(manifest.contains("# skipped: missing"));
    }
}
