//! Small JSON files that survive a power cut.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// A power cut leaves the old file or the new one, never half of it.
pub fn write_atomic(path: &Path, file: &impl serde::Serialize) -> io::Result<()> {
    let part = path.with_extension("json.part");
    let mut f = fs::File::create(&part)?;
    f.write_all(&serde_json::to_vec_pretty(file)?)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&part, path)
}
