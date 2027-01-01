//! `wall-bridge-tray --root FOLDER`: the icon beside the clock, with the settings of the program that
//! runs from the same folder. `--end` ends the one of this session, which an installer needs. The
//! program goes on without it.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    shell::main()
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("wall-bridge-tray runs on Windows only");
    ExitCode::FAILURE
}

#[cfg(windows)]
mod shell {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;
    use std::sync::Mutex;
    use tracing::{error, info};
    use tracing_appender::rolling::{Builder, Rotation};
    use wall_tray::{Place, picture, place};
    use wstack_tray::Application;

    /// A session has one icon of this name.
    const NAME: &str = "wall-bridge-tray";

    pub fn main() -> ExitCode {
        let given: Vec<String> = std::env::args().skip(1).collect();
        let given: Vec<&str> = given.iter().map(String::as_str).collect();
        let done = match given[..] {
            ["--end"] => wstack_tray::end(NAME).map(|_| ()),
            ["--root", root] => show(&PathBuf::from(root)),
            _ => Err(io::Error::other("--root FOLDER or --end is missing")),
        };
        match done {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                error!(%why, "the icon ends");
                eprintln!("{why}");
                ExitCode::FAILURE
            }
        }
    }

    fn show(root: &Path) -> io::Result<()> {
        let files = Builder::new()
            .rotation(Rotation::DAILY)
            .filename_prefix("tray")
            .filename_suffix("log")
            .max_log_files(14)
            .build(root.join("logs"));
        // Without a log the icon is still useful.
        if let Ok(files) = files {
            let log = tracing_subscriber::fmt().with_ansi(false);
            log.with_writer(Mutex::new(files)).init();
        }
        let config = std::fs::read_to_string(root.join("config.toml")).unwrap_or_default();
        let Place { server, page } = place(&config);
        info!(
            version = env!("CARGO_PKG_VERSION"),
            server, page, "the icon starts"
        );
        Application {
            name: "wall-bridge",
            program: NAME,
            server: &server,
            page: page.as_deref(),
            picture,
        }
        .run()
    }
}
