//! What stands in for the library that sends over the network. It is built here, for which Windows has
//! no compiler at hand.

use std::path::Path;
use std::process::Command;

/// What can be received from it lies in the folder `sources`.
pub fn build(library: &Path, sources: &Path) {
    let code = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ndi/ndi.c");
    let mut compiler = Command::new("cc");
    compiler.args(["-shared", "-fPIC", "-pthread"]);
    compiler.arg(format!("-DSOURCES={:?}", sources.display().to_string()));
    let built = compiler.arg("-o").arg(library).arg(code).status().unwrap();
    assert!(built.success());
}
