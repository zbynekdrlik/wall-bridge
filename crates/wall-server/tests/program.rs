//! The program itself, as it is started on the computer of the wall.

mod folder;
#[cfg(unix)]
mod ndi;

use folder::{ffmpeg, folder};
use std::fs;
use std::io::Write;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const SOON: Duration = Duration::from_secs(30);

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_wall-bridge"))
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
    let root = tempfile::tempdir().unwrap();
    fs::rename(folder().keep(), root.path().join("wall")).unwrap();
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let ffmpeg = ffmpeg();
    // The library lies in the folder, and what the program sends stays out of the sound's network.
    #[cfg(unix)]
    let ndi = {
        ndi::build(&root.path().join("ndi.so"), root.path());
        let source = root.path().join("source");
        let ndi = "[ndi]\nlibrary = 'ndi.so'\nkeep_off = '10.0.0.0/8'";
        format!("{ndi}\nname = '{}'\n", source.display())
    };
    #[cfg(windows)]
    let ndi = "";
    let config = format!("port = {port}\nffmpeg = '{}'\n{ndi}", ffmpeg.display());
    fs::write(root.path().join("config.toml"), config).unwrap();
    let mut command = program();
    command.arg("--root").arg(root.path());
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
    #[cfg(unix)]
    {
        let sent = fs::read_to_string(root.path().join("source")).unwrap();
        assert!(sent.starts_with("not in 10.0.0.0/8\n"), "{sent}");
        assert!(sent.ends_with("end\n"), "{sent}");
    }
    let log = log(root.path());
    assert!(
        log.contains("listens") && log.contains("the wall ends"),
        "{log}"
    );
}

fn log(root: &Path) -> String {
    let logs = fs::read_dir(root.join("logs")).unwrap();
    let logs = logs.map(|log| fs::read_to_string(log.unwrap().path()).unwrap());
    logs.collect()
}

#[test]
fn a_mistake_in_the_settings_ends_the_start_and_is_in_the_log() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("config.toml"), "prot = 1").unwrap();
    let mut command = program();
    command.arg("--root").arg(root.path());
    let ended = command.stderr(Stdio::piped()).output().unwrap();
    assert!(!ended.status.success());
    let said = String::from_utf8(ended.stderr).unwrap();
    for text in [said, log(root.path())] {
        assert!(
            text.contains("prot") && text.contains("config.toml"),
            "{text}"
        );
    }
}

#[test]
fn the_token_of_cloudflare_is_kept_and_a_wrong_one_is_told() {
    let root = tempfile::tempdir().unwrap();
    let give = |token: &str| {
        let mut command = program();
        command.arg("--root").arg(root.path());
        command.arg("--cloudflare-token").stdin(Stdio::piped());
        let pipes = command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut running = pipes.spawn().unwrap();
        let mut to = running.stdin.take().unwrap();
        writeln!(to, "{token}").unwrap();
        drop(to);
        let ended = running.wait_with_output().unwrap();
        let said = [ended.stdout, ended.stderr].concat();
        (ended.status.success(), String::from_utf8(said).unwrap())
    };
    let kept = root.path().join("tls/cloudflare-token.sealed");
    let token = "t".repeat(40);
    // Not the folder of the program: a wrong one is a slip of who types it.
    let (is_kept, said) = give(&token);
    assert!(!is_kept && !kept.exists(), "{said}");
    assert!(said.contains("config.toml"), "{said}");
    fs::write(root.path().join("config.toml"), "").unwrap();
    let (is_kept, said) = give("two words");
    assert!(!is_kept && !kept.exists(), "{said}");
    assert!(!said.is_empty() && !said.contains("two words"), "{said}");
    let (is_kept, said) = give(&token);
    assert!(is_kept && kept.exists(), "{said}");
    assert!(said.contains("the token is kept"), "{said}");
}

#[test]
fn it_says_how_it_is_started_and_which_version_it_is() {
    let ended = program().stderr(Stdio::piped()).output().unwrap();
    assert!(!ended.status.success());
    let said = String::from_utf8(ended.stderr).unwrap();
    assert!(
        said.contains("--root is missing") && said.contains("/api/v1/stop"),
        "{said}"
    );
    let ended = program().arg("--version").output().unwrap();
    assert!(ended.status.success());
    let said = String::from_utf8(ended.stdout).unwrap();
    assert_eq!(said.trim(), env!("CARGO_PKG_VERSION"));
}
