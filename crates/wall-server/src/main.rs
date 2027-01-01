//! `wall-bridge`, see `USAGE`. On Windows it has no console of its own.
#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, bail};
use std::fs::OpenOptions;
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tokio::net::TcpListener;
use tracing::error;
use tracing_appender::rolling::{Builder, Rotation};
use wall_core::Day;
use wall_server::config::Config;
use wall_server::{Settings, run};
use wstack_https::{Store, Token};

const USAGE: &str = "\
wall-bridge --root FOLDER [--cloudflare-token] | --version

Draws the scenes of the wall from FOLDER/wall and sends them over NDI, as FOLDER/config.toml says. Its
log is in FOLDER/logs, its page and its API are at the port. Do not kill it: POST /api/v1/stop from the
same computer ends it.

With --cloudflare-token it keeps the token that comes over the standard input in FOLDER/tls and ends. With
it the program gets the certificate for the public name in FOLDER/config.toml. On Windows only the user who
gives it can open it again, so that has to be the one who runs the program.";

/// Days of the log that are kept.
const LOGS: usize = 14;

/// Beside the log: why the program broke down.
const BROKEN: &str = "broken.log";

#[derive(Debug, PartialEq)]
enum Asked {
    Version,
    Run(PathBuf),
    KeepToken(PathBuf),
}

fn read(given: impl IntoIterator<Item = String>) -> anyhow::Result<Asked> {
    let given: Vec<String> = given.into_iter().collect();
    let given: Vec<&str> = given.iter().map(String::as_str).collect();
    match given[..] {
        ["--version"] => Ok(Asked::Version),
        ["--root", root] => Ok(Asked::Run(root.into())),
        ["--root", root, "--cloudflare-token"] => Ok(Asked::KeepToken(root.into())),
        [] => bail!("--root is missing"),
        // Without what was given: there may be a token in it.
        _ => bail!("it is not started like this"),
    }
}

fn today() -> Day {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    today.parse().expect("the day of the clock is a day")
}

fn main() -> ExitCode {
    let root = match read(std::env::args().skip(1)) {
        Ok(Asked::Run(root)) => root,
        Ok(Asked::Version) => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(Asked::KeepToken(root)) => {
            return match keep_token(&root) {
                Ok(()) => ExitCode::SUCCESS,
                Err(why) => {
                    eprintln!("{why}");
                    ExitCode::FAILURE
                }
            };
        }
        Err(why) => {
            eprintln!("{why:#}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let logs = root.join("logs");
    let done = log(&logs).and_then(|_log| {
        tell_what_breaks(logs.join(BROKEN));
        let done = serve(&root);
        if let Err(why) = &done {
            error!("{why:#}");
        }
        done
    });
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why:#}");
            ExitCode::FAILURE
        }
    }
}

/// What only the user of the program can read.
fn secrets(root: &Path) -> PathBuf {
    root.join("tls")
}

/// Not as an argument, which every user of the computer could see.
fn keep_token(root: &Path) -> Result<(), String> {
    let config = root.join("config.toml");
    if !config.is_file() {
        return Err(format!("{} is not there", config.display()));
    }
    let token = Token::read(std::io::stdin().lock())?;
    Store::new(&secrets(root)).keep_token(&token)?;
    println!("the token is kept");
    Ok(())
}

fn serve(root: &Path) -> anyhow::Result<()> {
    let config = Config::read(root)?;
    if let Some(keep_off) = config.ndi.as_ref().and_then(|ndi| ndi.keep_off.as_ref()) {
        // SAFETY: there is only the thread that writes the log, and that reads no such variable.
        unsafe { std::env::set_var("NSTACK_KEEP_OFF", keep_off) };
    }
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let address = SocketAddr::from((Ipv4Addr::UNSPECIFIED, config.port));
        let listener = TcpListener::bind(address).await;
        let listener = listener.with_context(|| format!("port {}", config.port))?;
        let stop = async {
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        let settings = Settings {
            data: root.join("wall"),
            secrets: secrets(root),
            config,
            today,
        };
        run(settings, listener, stop).await
    })
}

/// Into files only: writing to a console can hold up who draws.
fn log(folder: &Path) -> anyhow::Result<tracing_appender::non_blocking::WorkerGuard> {
    std::fs::create_dir_all(folder).with_context(|| folder.display().to_string())?;
    let files = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("wall")
        .filename_suffix("log")
        .max_log_files(LOGS)
        .build(folder)?;
    let (writer, guard) = tracing_appender::non_blocking(files);
    tracing_subscriber::fmt()
        .with_env_filter("info,wall_server=debug,wgpu_hal=warn,wgpu_core=warn,naga=warn")
        .with_ansi(false)
        .with_writer(writer)
        .init();
    Ok(guard)
}

/// The program ends at once when something in it breaks. The thread that writes the log ends with it, so
/// the reason goes into a file of its own, and there before anything else.
fn tell_what_breaks(file: PathBuf) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |what| {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let (thread, version) = (std::thread::current(), env!("CARGO_PKG_VERSION"));
        let thread = thread.name().unwrap_or("?");
        let line = format!("{now} {version} {thread}: {what}\n");
        let to = OpenOptions::new().create(true).append(true).open(&file);
        // Nobody is left who could be told that this failed.
        let _ = to.and_then(|mut to| to.write_all(line.as_bytes()));
        before(what);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_it_broke_down_is_in_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(BROKEN);
        tell_what_breaks(file.clone());
        for why in ["first", "second"] {
            let thread = std::thread::Builder::new().name("wall".into());
            let broke = thread.spawn(move || panic!("the {why} reason")).unwrap();
            assert!(broke.join().is_err());
        }
        let said = std::fs::read_to_string(file).unwrap();
        for what in [
            "the first reason",
            "the second reason",
            "main.rs",
            " wall: ",
        ] {
            assert!(said.contains(what), "{what}: {said}");
        }
    }

    #[test]
    fn what_is_asked_for_is_understood() {
        let asked = |line: &str| {
            let given = line.split_whitespace().map(String::from);
            read(given).map_err(|why| why.to_string())
        };
        assert_eq!(asked("--version"), Ok(Asked::Version));
        assert_eq!(asked("--root r"), Ok(Asked::Run("r".into())));
        let token = asked("--root r --cloudflare-token");
        assert_eq!(token, Ok(Asked::KeepToken("r".into())));
        for (line, what) in [
            ("", "--root is missing"),
            ("--root", "it is not started like this"),
            ("--data d", "it is not started like this"),
            // Who gives the token so should not have it on the screen too.
            (
                "--root r --cloudflare-token t",
                "it is not started like this",
            ),
        ] {
            assert_eq!(asked(line).unwrap_err(), what);
        }
    }
}
