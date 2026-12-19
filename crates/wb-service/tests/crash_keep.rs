//! The crash keep on a real filesystem: BugSplat's layout in a scratch `%TEMP%`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};
use wb_service::crash_keep::{pass, Paths, ARENA_LOG_COPY};

struct Scratch {
    root: PathBuf,
    paths: Paths,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("wb-crash-keep-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let temp = root.join("Temp");
        let paths = Paths {
            bugsplat: temp.join("BugSplat"),
            temp: temp.clone(),
            arena_log: root.join("Resolume Arena").join("Resolume Arena log.txt"),
            archive: root.join("crashes"),
        };
        fs::create_dir_all(&temp).unwrap();
        Scratch { root, paths }
    }

    /// A BugSplat session folder as Arena's start leaves it.
    fn session(&self, guid: &str) -> PathBuf {
        let dir = self.paths.bugsplat.join("Arena-7.28.1.26535").join(guid);
        fs::create_dir_all(&dir).unwrap();
        write(
            &dir.join("BugSplat.log"),
            b"InitializeCrashFolder complete",
            1_000,
        );
        write(&dir.join("BugSplatCrashData.json"), b"{}", 1_000);
        dir
    }

    fn kept(&self, guid: &str) -> PathBuf {
        self.paths.archive.join("Arena-7.28.1.26535").join(guid)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write(p: &Path, bytes: &[u8], modified_s: u64) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, bytes).unwrap();
    let f = fs::File::options().write(true).open(p).unwrap();
    f.set_modified(UNIX_EPOCH + Duration::from_secs(1_790_000_000 + modified_s))
        .unwrap();
}

fn files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn no_bugsplat_folder_is_no_crash() {
    let s = Scratch::new("none");
    assert_eq!(pass(&s.paths, 10), Default::default());
    assert!(!s.paths.archive.exists());
}

#[test]
fn a_crash_is_kept_with_arenas_notes_and_outlives_bugsplats_upload() {
    let s = Scratch::new("crash");
    s.session("RUNNING");
    let crashed = s.session("081FC335");
    write(&crashed.join("crash.dmp"), &[7u8; 4096], 2_000);
    write(&s.paths.arena_log, b"arena line before the crash\n", 1_990);
    write(&s.paths.temp.join("temp_57c59a9c.mem.txt"), b"older", 500);
    write(
        &s.paths.temp.join("temp_e5534c1a.mem.txt"),
        b"free 8235 MB",
        1_995,
    );

    let p = pass(&s.paths, 10);
    assert_eq!(p.new_crashes, ["Arena-7.28.1.26535/081FC335"]);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert_eq!(
        files(&s.kept("081FC335")),
        [
            "BugSplat.log",
            "BugSplatCrashData.json",
            "crash.dmp",
            ARENA_LOG_COPY,
            "temp_e5534c1a.mem.txt"
        ]
    );
    assert_eq!(
        fs::read(s.kept("081FC335").join("crash.dmp")).unwrap(),
        [7u8; 4096]
    );
    assert_eq!(
        fs::read(s.kept("081FC335").join(ARENA_LOG_COPY)).unwrap(),
        b"arena line before the crash\n"
    );
    // The running session's folder is no crash.
    assert!(!s.kept("RUNNING").exists());

    // Nothing changed: nothing is copied again.
    assert_eq!(pass(&s.paths, 10), Default::default());

    // The relaunch posts and deletes the folder and rewrites the log: the copies stay.
    fs::remove_dir_all(&crashed).unwrap();
    write(&s.paths.arena_log, b"new start\n", 3_000);
    assert_eq!(pass(&s.paths, 10), Default::default());
    assert_eq!(
        fs::read(s.kept("081FC335").join(ARENA_LOG_COPY)).unwrap(),
        b"arena line before the crash\n"
    );
    assert_eq!(files(&s.kept("081FC335")).len(), 5);
}

#[test]
fn a_dump_still_being_written_is_copied_again_until_complete() {
    let s = Scratch::new("growing");
    let crashed = s.session("G1");
    write(&crashed.join("crash.dmp"), &[1u8; 100], 2_000);
    let first = pass(&s.paths, 10);
    assert!(first
        .copied
        .contains(&"Arena-7.28.1.26535/G1/crash.dmp".to_string()));

    write(&crashed.join("crash.dmp"), &[2u8; 300], 2_001);
    let second = pass(&s.paths, 10);
    assert!(second.new_crashes.is_empty());
    assert_eq!(second.copied, ["Arena-7.28.1.26535/G1/crash.dmp"]);
    assert_eq!(
        fs::read(s.kept("G1").join("crash.dmp")).unwrap(),
        [2u8; 300]
    );
    // No `.part` file is left behind.
    assert!(!files(&s.kept("G1")).iter().any(|f| f.ends_with(".part")));
}

#[test]
fn only_the_newest_crash_copies_stay() {
    let s = Scratch::new("prune");
    for (guid, at) in [("OLD", 2_000), ("MID", 3_000), ("NEW", 4_000)] {
        let dir = s.session(guid);
        write(&dir.join("crash.dmp"), b"dump", at);
    }
    let p = pass(&s.paths, 2);
    assert_eq!(p.new_crashes.len(), 3);
    assert_eq!(p.pruned, ["Arena-7.28.1.26535/OLD"]);
    assert!(!s.kept("OLD").exists());
    assert!(s.kept("MID").exists() && s.kept("NEW").exists());
}

/// Arena holds its log open for writing while it runs (on SNV it reads only with a shared
/// `FileStream`); the keep must read it then.
#[cfg(windows)]
#[test]
fn arenas_log_is_copied_while_arena_holds_it_open_for_writing() {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    let s = Scratch::new("shared");
    let crashed = s.session("G1");
    write(&crashed.join("crash.dmp"), b"dump", 2_000);
    fs::create_dir_all(s.paths.arena_log.parent().unwrap()).unwrap();
    // Arena's own share mode: read + write, no delete.
    let mut held = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0x1 | 0x2)
        .open(&s.paths.arena_log)
        .unwrap();
    held.write_all(b"held line\n").unwrap();
    held.flush().unwrap();

    let p = pass(&s.paths, 10);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    assert_eq!(
        fs::read(s.kept("G1").join(ARENA_LOG_COPY)).unwrap(),
        b"held line\n"
    );
    drop(held);
}
