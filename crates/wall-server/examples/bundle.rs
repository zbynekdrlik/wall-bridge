//! Writes the scripts that install the program into the folder of its bundle. CI runs it.

fn main() -> std::io::Result<()> {
    let bundle = std::env::args_os()
        .nth(1)
        .expect("the folder of the bundle");
    wstack_install::write(bundle.as_ref(), env!("CARGO_PKG_VERSION"))
}
