//! `wall-server`, see `--help`.

use anyhow::{Context, bail};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use tokio::net::TcpListener;
use tracing::error;
use tracing_appender::rolling::{Builder, Rotation};
use wall_core::Day;
use wall_server::{Settings, run};

const USAGE: &str = "\
wall-server --data FOLDER [--ndi NAME --library FILE] [--card PART_OF_ITS_NAME] [--port 8930]
            [--ffmpeg FILE]

Draws the scenes of the wall from FOLDER and sends them over NDI. Its page and its API are at the
port, its log is in FOLDER/logs. Do not kill it: POST /api/v1/stop from the same computer ends it.";

/// Days of the log that are kept.
const LOGS: usize = 14;

struct Args {
    settings: Settings,
    port: u16,
}

impl Args {
    fn read(given: impl IntoIterator<Item = String>) -> anyhow::Result<Args> {
        let mut given = given.into_iter();
        let (mut data, mut name, mut library, mut card) = (None, None, None, None);
        let (mut port, mut ffmpeg) = (8930, PathBuf::from("ffmpeg"));
        while let Some(what) = given.next() {
            let Some(value) = given.next() else {
                bail!("{what} says nothing");
            };
            match what.as_str() {
                "--data" => data = Some(PathBuf::from(value)),
                "--ndi" => name = Some(value),
                "--library" => library = Some(PathBuf::from(value)),
                "--card" => card = Some(value),
                "--ffmpeg" => ffmpeg = value.into(),
                "--port" => port = value.parse().context("--port")?,
                _ => bail!("{what} is not known"),
            }
        }
        let ndi = match (name, library) {
            (Some(name), Some(library)) => Some((name, library)),
            (None, None) => None,
            _ => bail!("--ndi and --library belong together"),
        };
        Ok(Args {
            settings: Settings {
                data: data.context("--data is missing")?,
                ndi,
                ffmpeg,
                card,
                today,
            },
            port,
        })
    }
}

fn today() -> Day {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    today.parse().expect("the day of the clock is a day")
}

fn main() -> ExitCode {
    let args = match Args::read(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(why) => {
            eprintln!("{why:#}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match serve(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why:#}");
            ExitCode::FAILURE
        }
    }
}

fn serve(args: Args) -> anyhow::Result<()> {
    let _log = log(&args.settings.data.join("logs"))?;
    let runtime = tokio::runtime::Runtime::new()?;
    let done = runtime.block_on(async {
        let address = SocketAddr::from((Ipv4Addr::UNSPECIFIED, args.port));
        let listener = TcpListener::bind(address).await;
        let listener = listener.with_context(|| format!("port {}", args.port))?;
        let stop = async {
            if tokio::signal::ctrl_c().await.is_err() {
                std::future::pending::<()>().await;
            }
        };
        run(args.settings, listener, stop).await
    });
    if let Err(why) = &done {
        error!("{why:#}");
    }
    done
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

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Args, String> {
        let given = line.split_whitespace().map(String::from);
        Args::read(given).map_err(|why| format!("{why:#}"))
    }

    #[test]
    fn all_that_is_given_is_taken() {
        let Args { settings, port } =
            read("--data d --ndi WALL --library l.dll --card 4060 --ffmpeg f.exe --port 18930")
                .unwrap();
        assert_eq!(settings.data, Path::new("d"));
        assert_eq!(settings.ndi, Some(("WALL".into(), "l.dll".into())));
        assert_eq!(settings.card.as_deref(), Some("4060"));
        assert_eq!(settings.ffmpeg, Path::new("f.exe"));
        assert_eq!(port, 18930);

        let Args { settings, port } = read("--data d").unwrap();
        assert_eq!((settings.ndi, settings.card), (None, None));
        assert_eq!((&*settings.ffmpeg, port), (Path::new("ffmpeg"), 8930));
    }

    #[test]
    fn what_is_wrong_is_told() {
        for (line, what) in [
            ("", "--data is missing"),
            ("--data", "--data says nothing"),
            ("--data d --ndi WALL", "belong together"),
            ("--data d --library l.dll", "belong together"),
            ("--data d --port x", "--port"),
            ("--data d --x y", "--x is not known"),
        ] {
            let why = read(line).err().unwrap();
            assert!(why.contains(what), "{line}: {why}");
        }
    }
}
