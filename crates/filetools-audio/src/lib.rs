use std::path::{Path, PathBuf};

use filetools_core::Ctx;

pub fn convert(_file: &Path, _ctx: &mut Ctx) -> Result<Vec<PathBuf>, String> {
    Err("Audio conversion is not implemented yet.".to_owned())
}
