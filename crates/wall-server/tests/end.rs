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
        let names = threads.map(|one| fs::read_to_string(one.unwrap().path().join("comm")));
        // One may have ended since the folder was read.
        let names = names.filter_map(Result::ok);
        let names: Vec<String> = names.map(|name| name.trim().to_owned()).collect();
        let ours = |name: &&String| ["wall", "send", "stills"].contains(&name.as_str());
        assert_eq!(names.iter().find(ours), None, "{names:?}");
    }
}
