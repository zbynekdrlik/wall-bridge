//! What the program leaves behind when it ends. Alone in its process: the programs of other tests have threads too.

#![cfg(target_os = "linux")]

mod folder;

use folder::folder;
use std::fs;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use wall_server::config::Config;
use wall_server::{Settings, run};

/// The name of a thread. None when it has ended: the system lists it a while longer, also after somebody has
/// waited for it.
fn goes_on(stat: &str) -> Option<String> {
    const ENDS: u32 = 4;
    let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
    let flags: u32 = rest.split_whitespace().nth(6)?.parse().ok()?;
    (flags & ENDS == 0).then(|| name.to_owned())
}

/// What still closes its card when the program ends falls over, and the program with it: the system takes
/// the library away under it.
#[test]
fn nothing_goes_on_when_it_has_ended() {
    let dir = folder();
    // It is a matter of milliseconds, so one time says little.
    for _ in 0..8 {
        let settings = Settings {
            data: dir.path().into(),
            secrets: dir.path().join("tls"),
            config: Config {
                ffmpeg: folder::ffmpeg(),
                ..Config::default()
            },
            today: || "2027-01-02".parse().unwrap(),
        };
        let (stop, stopped) = oneshot::channel();
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            // It ends when a still is drawn.
            let asked = tokio::task::spawn_blocking(move || {
                let end = Instant::now() + Duration::from_secs(20);
                let url = format!("http://{address}/api/v1/still/2027-01-03/modra");
                while let Err(wrong) = ureq::get(&url).call() {
                    assert!(Instant::now() < end, "{wrong}");
                }
                stop.send(()).unwrap();
            });
            let stopped = async {
                let _ = stopped.await;
            };
            run(settings, listener, stopped).await.unwrap();
            asked.await.unwrap();
        });
        let threads = fs::read_dir("/proc/self/task").unwrap();
        let stats = threads.map(|one| fs::read_to_string(one.unwrap().path().join("stat")));
        // One may have ended since the folder was read.
        let names: Vec<String> = stats.filter_map(|stat| goes_on(&stat.ok()?)).collect();
        let ours = |name: &&String| ["wall", "send", "stills"].contains(&name.as_str());
        assert_eq!(names.iter().find(ours), None, "{names:?}");
        // The test itself goes on, so they are read well.
        assert!(!names.is_empty());
    }
}
