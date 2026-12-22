//! Keeps Arena's BugSplat crash folders before BugSplat posts and deletes them (#39).
//!
//! A BELOW_NORMAL helper thread looks once a second. A session folder that holds a crash
//! (`wb_core::crash_keep::crash_time`) is mirrored into `<archive>\<app>\<guid>\`, again while a
//! file still changes. At the first sight of a crash it also copies Arena's log, which the
//! relaunch ~10 s later rewrites, and Arena's newest `temp_*.mem.txt`. The newest
//! [`KEEP_CRASHES`] crash copies stay.
//!
//! The engine runs in `Resolume`'s session as that user, so `%TEMP%` and `%LOCALAPPDATA%` are
//! Arena's.

use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use wb_core::crash_keep::{
    crash_time, mem_txt_of, to_copy, to_prune, worth_keeping, FileStamp, KEEP_CRASHES,
};
use wb_core::scene::LogTail;

pub use wb_core::crash_keep::ARENA_LOG_COPY;

/// How often BugSplat's folders are read. A crash folder lives ~30 s.
pub const PASS_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
pub struct Paths {
    /// `%TEMP%\BugSplat`
    pub bugsplat: PathBuf,
    /// `%TEMP%`, where Arena writes `temp_*.mem.txt`.
    pub temp: PathBuf,
    /// `%LOCALAPPDATA%\Resolume Arena\Resolume Arena log.txt`
    pub arena_log: PathBuf,
    /// `C:\ProgramData\WallBridge\crashes\arena`. The keep owns this folder: the pass prunes
    /// every crash copy in it beyond the newest few.
    pub archive: PathBuf,
}

impl Paths {
    /// Arena's folders of the user the engine runs as. `None` without `%LOCALAPPDATA%`.
    pub fn of_this_user(archive: PathBuf) -> Option<Paths> {
        let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
        let temp = std::env::temp_dir();
        Some(Paths {
            bugsplat: temp.join("BugSplat"),
            temp,
            arena_log: local.join("Resolume Arena").join("Resolume Arena log.txt"),
            archive,
        })
    }
}

/// What one pass did. Names are `<app>/<guid>` and `<app>/<guid>/<file>`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pass {
    pub new_crashes: Vec<String>,
    pub copied: Vec<String>,
    pub pruned: Vec<String>,
    /// One failed step each; the pass goes on, and the next pass tries again.
    pub errors: Vec<String>,
}

/// One look at BugSplat's folders and the archive.
pub fn pass(p: &Paths, keep: usize) -> Pass {
    let mut out = Pass::default();
    for app in subdirs(&p.bugsplat, &mut out) {
        for session in subdirs(&app, &mut out) {
            let files = match stamps(&session) {
                Ok(f) => f,
                // BugSplat deleted it between the listing and now.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => {
                    out.errors.push(format!("{}: {e}", session.display()));
                    continue;
                }
            };
            if let Some(crashed_ms) = crash_time(&files) {
                keep_crash(p, &app, &session, &files, crashed_ms, keep, &mut out);
            }
        }
    }
    prune(&p.archive, keep, &mut out);
    out
}

fn keep_crash(
    p: &Paths,
    app: &Path,
    session: &Path,
    files: &[FileStamp],
    crashed_ms: u64,
    keep: usize,
    out: &mut Pass,
) {
    let rel = format!("{}/{}", name_of(app), name_of(session));
    let dst = p.archive.join(name_of(app)).join(name_of(session));
    if !dst.is_dir() {
        if !worth_keeping(&archived(&p.archive, out), &rel, crashed_ms, keep) {
            return;
        }
        if let Err(e) = fs::create_dir_all(&dst) {
            out.errors.push(format!("{}: {e}", dst.display()));
            return;
        }
        out.new_crashes.push(rel.clone());
    }
    let kept = stamps(&dst).unwrap_or_default();
    // Arena's own notes of this crash, once each: the relaunch rewrites the log.
    if !kept.iter().any(|k| k.name == ARENA_LOG_COPY) && p.arena_log.is_file() {
        copy_into(&p.arena_log, &dst.join(ARENA_LOG_COPY), &rel, out);
    }
    match stamps(&p.temp) {
        Ok(temp) => {
            if let Some(m) = mem_txt_of(&temp, crashed_ms) {
                if !kept.iter().any(|k| k.name == m.name) {
                    copy_into(&p.temp.join(&m.name), &dst.join(&m.name), &rel, out);
                }
            }
        }
        Err(e) => out.errors.push(format!("{}: {e}", p.temp.display())),
    }
    for f in to_copy(files, &kept) {
        copy_into(&session.join(&f.name), &dst.join(&f.name), &rel, out);
    }
}

/// The crashes in the archive for the scene reconnect: `<app>/<guid>` and the crash time.
pub fn kept_crashes(archive: &Path) -> Result<Vec<(String, u64)>, String> {
    let mut out = Pass::default();
    let kept = archived(archive, &mut out);
    match out.errors.into_iter().next() {
        Some(e) => Err(e),
        None => Ok(kept),
    }
}

/// How much of the end of Arena's log is read. Its quit writes ~2 KB.
const LOG_TAIL_BYTES: u64 = 32 * 1024;

/// The end of Arena's log, or of a kept copy, while Arena may hold it open.
pub fn log_tail(log: &Path) -> io::Result<LogTail> {
    let mut f = open_shared(log)?;
    let m = f.metadata()?;
    f.seek(SeekFrom::Start(m.len().saturating_sub(LOG_TAIL_BYTES)))?;
    let mut bytes = Vec::new();
    f.take(LOG_TAIL_BYTES).read_to_end(&mut bytes)?;
    Ok(LogTail {
        text: String::from_utf8_lossy(&bytes).into_owned(),
        modified_ms: unix_ms(m.modified()?),
    })
}

/// The crashes in the archive, `<app>/<guid>`, each with its time.
fn archived(archive: &Path, out: &mut Pass) -> Vec<(String, u64)> {
    let mut kept = Vec::new();
    for app in subdirs(archive, out) {
        for crash in subdirs(&app, out) {
            let at = crash_time(&stamps(&crash).unwrap_or_default()).unwrap_or(0);
            kept.push((format!("{}/{}", name_of(&app), name_of(&crash)), at));
        }
    }
    kept
}

fn prune(archive: &Path, keep: usize, out: &mut Pass) {
    let kept = archived(archive, out);
    for rel in to_prune(&kept, keep) {
        match fs::remove_dir_all(archive.join(&rel)) {
            Ok(()) => out.pruned.push(rel),
            Err(e) => out.errors.push(format!("{rel}: {e}")),
        }
    }
}

/// The folders in `dir`; none when it does not exist.
fn subdirs(dir: &Path, out: &mut Pass) -> Vec<PathBuf> {
    match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
        Err(e) => {
            out.errors.push(format!("{}: {e}", dir.display()));
            vec![]
        }
    }
}

fn stamps(dir: &Path) -> io::Result<Vec<FileStamp>> {
    let mut v = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        let m = e.metadata()?;
        if !m.is_file() {
            continue;
        }
        v.push(FileStamp {
            name: e.file_name().to_string_lossy().into_owned(),
            len: m.len(),
            modified_ms: unix_ms(m.modified()?),
        });
    }
    Ok(v)
}

pub(crate) fn unix_ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn copy_into(from: &Path, to: &Path, rel: &str, out: &mut Pass) {
    match copy_shared(from, to) {
        Ok(()) => out.copied.push(format!("{rel}/{}", name_of(to))),
        Err(e) => out.errors.push(format!("{}: {e}", from.display())),
    }
}

/// Copies a file another process may hold open for writing (Arena's log, a dump being written)
/// and gives the copy the source's write time, so the next pass sees it as kept. It writes a
/// `.part` file first: a copy cut short never replaces a complete one.
fn copy_shared(from: &Path, to: &Path) -> io::Result<()> {
    let mut src = open_shared(from)?;
    let modified = src.metadata()?.modified()?;
    let part = to.with_file_name(format!("{}.part", name_of(to)));
    let written = (|| {
        let mut dst = fs::File::create(&part)?;
        io::copy(&mut src, &mut dst)?;
        // Whole milliseconds: the listing compares times in ms.
        let ms = Duration::from_millis(unix_ms(modified));
        dst.set_modified(UNIX_EPOCH + ms)
    })();
    match written {
        Ok(()) => fs::rename(&part, to),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

#[cfg(windows)]
fn open_shared(p: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_SHARE_DELETE: u32 = 0x4;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(p)
}

#[cfg(not(windows))]
fn open_shared(p: &Path) -> io::Result<fs::File> {
    fs::File::open(p)
}

/// The helper thread: a pass every [`PASS_EVERY`], each finding logged. An error is logged
/// when it first shows, not every second.
pub fn run(paths: Paths) {
    tracing::info!(
        bugsplat = %paths.bugsplat.display(),
        arena_log = %paths.arena_log.display(),
        archive = %paths.archive.display(),
        keep = KEEP_CRASHES,
        "arena crash keep watching"
    );
    let mut last_errors: Vec<String> = Vec::new();
    loop {
        let p = pass(&paths, KEEP_CRASHES);
        for c in &p.new_crashes {
            tracing::warn!(crash = %c, "arena crash seen, keeping its BugSplat folder");
        }
        for f in &p.copied {
            tracing::info!(file = %f, "arena crash file kept");
        }
        for r in &p.pruned {
            tracing::info!(crash = %r, "old arena crash copy removed");
        }
        for e in p.errors.iter().filter(|e| !last_errors.contains(e)) {
            tracing::warn!(err = %e, "arena crash keep");
        }
        last_errors = p.errors;
        std::thread::sleep(PASS_EVERY);
    }
}
