//! `wall-bridge-tray.exe`: the tray icon next to the engine (airuleset house-stack, Tray).
//! Status in the tooltip and the first menu line, Open wall-bridge, Copy URL, Exit (ends the tray
//! only; the engine keeps running). The icon itself is wstack's.
//!
//! `--end` ends the icon that runs in this session; the installer calls it as the desktop user.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    shell::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("wall-bridge-tray runs on Windows only");
    std::process::ExitCode::FAILURE
}

#[cfg(windows)]
mod shell {
    use std::process::ExitCode;
    use tracing::{error, info, warn};
    use wb_tray::url::{dashboard_url, LOCAL_URL};
    use wb_tray::view::{icon_pixel, view, Light, Status, View, ICON_SIZE};
    use wstack_tray::{ask, copy, open, own_address, Picture, Shown, Tray};

    /// A session has one icon of this name.
    const NAME: &str = "wall-bridge-tray";

    fn shown(v: View) -> Shown {
        Shown {
            picture: Picture::draw(ICON_SIZE, |x, y| icon_pixel(v.light, x, y)),
            line: v.line,
        }
    }

    pub fn run() -> ExitCode {
        let dir =
            std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into()))
                .join("WallBridge")
                .join("logs");
        let _ = std::fs::create_dir_all(&dir);
        let (writer, _guard) =
            tracing_appender::non_blocking(tracing_appender::rolling::daily(&dir, "tray.log"));
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(writer)
            .init();

        if std::env::args().nth(1).as_deref() == Some("--end") {
            return match wstack_tray::end(NAME) {
                Ok(there_was_one) => {
                    info!(there_was_one, "asked the icon of this session to end");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    error!(err = %e, "the icon of this session did not end");
                    ExitCode::FAILURE
                }
            };
        }
        info!(version = env!("CARGO_PKG_VERSION"), "tray starting");

        let status_url = format!("{LOCAL_URL}api/status");
        let mut told = None;
        let look = move || {
            let status = ask::<Status>(&status_url);
            let problem = status.as_ref().err().map(ToString::to_string);
            if problem != told {
                if let Some(err) = &problem {
                    warn!(err, "no status from the engine");
                }
                told = problem;
            }
            shown(view(status.ok().as_ref()))
        };
        // Until the first answer nobody knows how the engine is.
        let first = View {
            light: Light::Grey,
            line: "wall-bridge: …".into(),
        };
        let ended = Tray::new(NAME, shown(first))
            .line("Otvoriť wall-bridge", || open(LOCAL_URL))
            .line("Kopírovať URL", || copy(&dashboard_url(own_address())))
            .gap()
            .end("Koniec (iba ikona)")
            .run(look);
        match ended {
            Ok(why) => {
                info!(?why, "the tray ends, the engine keeps running");
                ExitCode::SUCCESS
            }
            Err(e) => {
                error!(err = %e, "the tray ends");
                ExitCode::FAILURE
            }
        }
    }
}
