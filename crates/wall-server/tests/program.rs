//! The program itself, as it is started on the computer of the wall.

mod folder;

use folder::{ffmpeg, folder};
use std::fs;
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const SOON: Duration = Duration::from_secs(30);

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wall-server"))
}

/// It is gone with the test.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn it_runs_until_it_is_asked_to_end_and_writes_its_log() {
    let dir = folder();
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let mut command = program();
    command.arg("--data").arg(dir.path());
    command.args(["--port", &port.to_string()]);
    command.arg("--ffmpeg").arg(ffmpeg());
    let mut running = Running(command.spawn().unwrap());

    let end = Instant::now() + SOON;
    let url = |path: &str| format!("http://127.0.0.1:{port}{path}");
    while ureq::get(url("/api/status")).call().is_err() {
        let ended = running.0.try_wait().unwrap();
        assert!(ended.is_none() && Instant::now() < end, "{ended:?}");
        sleep(Duration::from_millis(50));
    }
    ureq::post(url("/api/v1/stop")).send_empty().unwrap();
    let ended = loop {
        if let Some(ended) = running.0.try_wait().unwrap() {
            break ended;
        }
        assert!(Instant::now() < end, "it does not end");
        sleep(Duration::from_millis(50));
    };
    assert!(ended.success(), "{ended:?}");
    let logs = fs::read_dir(dir.path().join("logs")).unwrap();
    let logs = logs.map(|log| fs::read_to_string(log.unwrap().path()).unwrap());
    let log = logs.collect::<String>();
    assert!(
        log.contains("listens") && log.contains("the wall ends"),
        "{log}"
    );
}

#[test]
fn it_says_how_it_is_started() {
    let ended = program().stderr(Stdio::piped()).output().unwrap();
    assert!(!ended.status.success());
    let said = String::from_utf8(ended.stderr).unwrap();
    assert!(
        said.contains("--data is missing") && said.contains("--ffmpeg"),
        "{said}"
    );
}
