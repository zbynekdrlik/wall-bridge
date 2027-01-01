//! What stands in for the library that sends over the network. It is built here, for which Windows has
//! no compiler at hand.

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn library(dir: &Path) -> PathBuf {
    let library = dir.join("ndi.so");
    let code = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ndi/ndi.c");
    let mut compiler = Command::new("cc");
    compiler.args(["-shared", "-fPIC", "-pthread", "-o"]);
    let built = compiler.arg(&library).arg(code).status().unwrap();
    assert!(built.success());
    library
}
