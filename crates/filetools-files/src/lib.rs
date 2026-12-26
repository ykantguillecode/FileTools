use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use filetools_core::{Ctx, sys};

pub fn checksums(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let target = ctx.out_named("SHA256SUMS.txt");
    let mut manifest = String::new();

    for (index, file) in files.iter().enumerate() {
        ctx.checkpoint()?;
        ctx.progress(
            index as f32 / files.len().max(1) as f32,
            format!("Hashing {}", sys::file_name(file)),
        );
        let hash = hash_file(file)?;
        manifest.push_str(&format!("{hash}  {}\n", sys::file_name(file)));
    }

    sys::write_text(&target, &manifest)?;
    ctx.progress(1.0, "Manifest written");
    ctx.info(format!(
        "{} hash{} → {}",
        files.len(),
        if files.len() == 1 { "" } else { "es" },
        sys::file_name(&target)
    ));
    Ok(vec![target])
}

pub fn duplicates(files: &[PathBuf], ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for file in files {
        if let Ok(metadata) = std::fs::metadata(file) {
            by_size
                .entry(metadata.len())
                .or_default()
                .push(file.clone());
        }
    }

    let mut groups: Vec<(u64, Vec<PathBuf>)> = Vec::new();
    let mut hashed = 0usize;

    for (size, candidates) in by_size {
        if candidates.len() < 2 {
            continue;
        }
        let mut by_hash: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for file in candidates {
            ctx.checkpoint()?;
            hashed += 1;
            ctx.progress(
                hashed as f32 / files.len().max(1) as f32,
                format!("Comparing {}", sys::file_name(&file)),
            );
            let hash = blake_hash(&file)?;
            by_hash
                .entry(hash.to_hex().to_string())
                .or_default()
                .push(file);
        }
        for (_, copies) in by_hash {
            if copies.len() > 1 {
                groups.push((size, copies));
            }
        }
    }

    groups.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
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

    let target = ctx.out_named("duplicates.txt");
    sys::write_text(&target, &report)?;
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
        if !claimed.insert(new.clone()) || (new.exists() && !files.contains(new)) {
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

pub fn hash_file(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("could not read {}: {error}", sys::file_name(path)))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("could not read {}: {error}", sys::file_name(path)))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn blake_hash(path: &Path) -> Result<blake3::Hash, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("could not read {}: {error}", sys::file_name(path)))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("could not read {}: {error}", sys::file_name(path)))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize())
}
