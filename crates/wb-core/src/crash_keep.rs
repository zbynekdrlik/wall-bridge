//! Which of Arena's BugSplat crash folders to keep (#39).
//!
//! BugSplat makes a session folder `%TEMP%\BugSplat\<app>-<version>\<guid>\` at every Arena start.
//! It holds only [`SESSION_FILES`] until a crash adds the dump. At the next start BugSplat posts
//! every other session folder to Resolume and deletes it (~30 s after the crash on 19.12.2026),
//! so the engine copies a crash folder into its own archive as soon as it sees one.

/// Files BugSplat writes into every session folder at Arena's start.
pub const SESSION_FILES: [&str; 2] = ["BugSplat.log", "BugSplatCrashData.json"];

/// Crash copies kept in the archive; older ones are deleted.
pub const KEEP_CRASHES: usize = 10;

/// A file as listed in a folder: its name, size and last write (Unix ms).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    pub name: String,
    pub len: u64,
    pub modified_ms: u64,
}

/// A session folder holds a crash once it has any file besides BugSplat's own.
pub fn is_crash(files: &[FileStamp]) -> bool {
    files.iter().any(|f| {
        !SESSION_FILES
            .iter()
            .any(|s| s.eq_ignore_ascii_case(&f.name))
    })
}

/// The source files to copy: each one whose copy is missing or differs in size or time. A dump
/// still being written changes, so it is copied again until it is complete.
pub fn to_copy<'a>(src: &'a [FileStamp], kept: &[FileStamp]) -> Vec<&'a FileStamp> {
    src.iter()
        .filter(|f| {
            !kept.iter().any(|k| {
                k.name.eq_ignore_ascii_case(&f.name)
                    && k.len == f.len
                    && k.modified_ms == f.modified_ms
            })
        })
        .collect()
}

/// The archived crashes to delete so that the newest `keep` stay. `kept` holds each crash's
/// name and its [`crash_time`]; equal times go by name, so every pass picks the same ones.
pub fn to_prune(kept: &[(String, u64)], keep: usize) -> Vec<String> {
    let mut by_age: Vec<&(String, u64)> = kept.iter().collect();
    by_age.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    by_age
        .into_iter()
        .skip(keep)
        .map(|(name, _)| name.clone())
        .collect()
}

/// The name of Arena's log copied at the crash, inside the crash copy.
pub const ARENA_LOG_COPY: &str = "kept-arena-log.txt";

/// Arena writes its memory note seconds from the dump; one further away is another crash's.
pub const MEM_TXT_WITHIN_MS: u64 = 60_000;

/// Arena writes `%TEMP%\temp_<hex>.mem.txt` (free system and video memory) at each crash.
fn is_mem_txt(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("temp_") && n.ends_with(".mem.txt")
}

/// When Arena crashed (Unix ms): the newest file of the crash itself. BugSplat's session files
/// and Arena's notes do not count; they can change long after the crash.
pub fn crash_time(files: &[FileStamp]) -> Option<u64> {
    files
        .iter()
        .filter(|f| {
            f.name != ARENA_LOG_COPY && !is_mem_txt(&f.name) && is_crash(std::slice::from_ref(f))
        })
        .map(|f| f.modified_ms)
        .max()
}

/// Whether a crash not in the archive yet belongs there: not when [`to_prune`] would delete it
/// at once. A pruned crash whose BugSplat folder stays is therefore not copied again.
pub fn worth_keeping(kept: &[(String, u64)], name: &str, crashed_ms: u64, keep: usize) -> bool {
    let mut all = kept.to_vec();
    all.push((name.to_string(), crashed_ms));
    !to_prune(&all, keep).iter().any(|n| n == name)
}

/// Arena's memory note of the crash at `crashed_ms`: the nearest one within
/// [`MEM_TXT_WITHIN_MS`].
pub fn mem_txt_of(temp: &[FileStamp], crashed_ms: u64) -> Option<&FileStamp> {
    temp.iter()
        .filter(|f| is_mem_txt(&f.name))
        .map(|f| (f.modified_ms.abs_diff(crashed_ms), f))
        .filter(|(d, _)| *d <= MEM_TXT_WITHIN_MS)
        .min_by_key(|(d, _)| *d)
        .map(|(_, f)| f)
}
