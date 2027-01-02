//! `wall_fixture PORT`: the program with a folder of its own that is gone when it ends, for the tests
//! of the page in a browser.

#[path = "../tests/arena/mod.rs"]
mod arena;
#[path = "../tests/folder/mod.rs"]
mod folder;
#[path = "../tests/ndi/mod.rs"]
mod ndi;

use folder::{SCENE, folder};
use gpu_card::Still;
use std::fs;
use tokio::net::TcpListener;
use wall_server::config::{Config, Ndi};
use wall_server::{Settings, run};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // What went wrong on a computer that nobody can look at stands in its log.
    tracing_subscriber::fmt().with_ansi(false).init();
    let port = std::env::args().nth(1).unwrap_or_default();
    let dir = folder();
    // One that nobody prepares in the tests.
    let scene = SCENE.replace("Kázeň", "Oznamy").replace("20", "30");
    fs::write(dir.path().join("scenes/oznamy.toml"), scene)?;
    let fonts = dir.path().join("fonts");
    fs::copy(fonts.join("Anton-Regular.ttf"), fonts.join("Druhe.ttf"))?;
    // A mask: its left half is white and its right half black.
    let rgba = (0..32 * 4).flat_map(|at| [[255; 4], [0, 0, 0, 255]][usize::from(at % 32 >= 16)]);
    let mask = Still {
        width: 32,
        height: 4,
        rgba: rgba.collect(),
    };
    mask.write_png(fs::File::create(dir.path().join("media/maska.png"))?)?;
    // A camera in the network, all of it green.
    let (library, cameras) = (dir.path().join("ndi.so"), dir.path().join("cameras"));
    fs::create_dir(&cameras)?;
    fs::write(cameras.join("KAMERA (stred)"), "0 255 0")?;
    ndi::build(&library, &cameras);
    // And an Arena with a film on its disk.
    let arena = arena::arena(dir.path());
    fs::copy(
        dir.path().join("media/green.mov"),
        dir.path().join("disk/Filmy/zelená.mov"),
    )?;
    let settings = Settings {
        data: dir.path().into(),
        secrets: dir.path().join("tls"),
        config: Config {
            ffmpeg: folder::ffmpeg(),
            arena,
            ndi: Some(Ndi {
                name: dir.path().join("sent").display().to_string(),
                library,
                port: 6060,
                keep_off: None,
            }),
            ..Config::default()
        },
        today: || {
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            today.parse().expect("the day of the clock is a day")
        },
    };
    // Every address: the page is also opened by the address of the computer, as its users do.
    let listener = TcpListener::bind(format!("0.0.0.0:{port}")).await?;
    run(settings, listener, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await
}
