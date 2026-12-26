use std::path::{Path, PathBuf};

use filetools_core::Ctx;

/// Validate a pasted link and rebuild it as a canonical YouTube URL.
pub fn parse_link(_link: &str) -> Result<String, String> {
    Err("YouTube download is not implemented yet.".to_owned())
}

/// Download one canonical URL from [`parse_link`], carried as a path because
/// jobs take paths. Report each finished file with [`Ctx::written`] as it lands,
/// so it survives a cancel, and return an empty list.
pub fn download(_url: &Path, _ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    Err("YouTube download is not implemented yet.".to_owned())
}
