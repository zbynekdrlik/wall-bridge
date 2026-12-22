use wb_core::crash_keep::{
    crash_time, is_crash, mem_txt_of, to_copy, to_prune, worth_keeping, FileStamp, ARENA_LOG_COPY,
};

fn f(name: &str, len: u64, modified_ms: u64) -> FileStamp {
    FileStamp {
        name: name.into(),
        len,
        modified_ms,
    }
}

fn names(v: &[&FileStamp]) -> Vec<String> {
    v.iter().map(|f| f.name.clone()).collect()
}

#[test]
fn a_session_folder_with_only_bugsplats_own_files_is_no_crash() {
    assert!(!is_crash(&[]));
    assert!(!is_crash(&[
        f("BugSplat.log", 4382, 1),
        f("BugSplatCrashData.json", 301, 1)
    ]));
    // Windows names are case-insensitive.
    assert!(!is_crash(&[f("bugsplat.LOG", 1, 1)]));
}

#[test]
fn any_other_file_makes_the_folder_a_crash() {
    assert!(is_crash(&[
        f("BugSplat.log", 4382, 1),
        f("BugSplatCrashData.json", 301, 1),
        f("4e1c.dmp", 9_000_000, 2),
    ]));
    assert!(is_crash(&[f("crash.dmp", 1, 1)]));
}

#[test]
fn copies_each_file_whose_copy_is_missing_or_differs_in_size_or_time() {
    let src = [
        f("same", 10, 100),
        f("longer", 21, 200),
        f("newer", 30, 301),
        f("missing", 5, 5),
    ];
    let kept = [
        f("same", 10, 100),
        f("longer", 20, 200),
        f("newer", 30, 300),
        f("only-in-the-copy", 1, 1),
    ];
    assert_eq!(names(&to_copy(&src, &kept)), ["longer", "newer", "missing"]);
    assert!(to_copy(&src, &src).is_empty());
    // A copy that only differs in case is the same file on Windows.
    assert!(to_copy(&[f("Crash.DMP", 1, 1)], &[f("crash.dmp", 1, 1)]).is_empty());
}

#[test]
fn prune_leaves_the_newest_crashes() {
    let kept = vec![
        ("x".to_string(), 5),
        ("y".to_string(), 9),
        ("z".to_string(), 7),
        ("w".to_string(), 1),
    ];
    assert_eq!(to_prune(&kept, 2), ["x", "w"]);
    assert_eq!(to_prune(&kept, 0), ["y", "z", "x", "w"]);
    assert!(to_prune(&kept, 4).is_empty());
    assert!(to_prune(&kept, 10).is_empty());
    // Equal times: by name, so a pass always prunes the same one.
    let tie = vec![("b".to_string(), 5), ("a".to_string(), 5)];
    assert_eq!(to_prune(&tie, 1), ["b"]);
}

#[test]
fn the_crash_time_is_that_of_the_crash_files_alone() {
    assert_eq!(
        crash_time(&[
            f("BugSplat.log", 1, 90),
            f("crash.dmp", 1, 20),
            f("crash.xml", 1, 30),
            f(ARENA_LOG_COPY, 1, 95),
            f("temp_e5534c1a.mem.txt", 1, 99),
        ]),
        Some(30)
    );
    assert_eq!(crash_time(&[f("BugSplat.log", 1, 90)]), None);
}

#[test]
fn a_crash_the_pruning_would_delete_is_not_worth_keeping() {
    let kept = [("a".to_string(), 5), ("c".to_string(), 9)];
    assert!(!worth_keeping(&kept, "b", 4, 2));
    assert!(worth_keeping(&kept, "b", 6, 2));
    assert!(worth_keeping(&kept, "b", 4, 3));
    // Equal times go by name, as in the pruning.
    assert!(!worth_keeping(&kept, "b", 5, 2));
}

#[test]
fn the_memory_note_is_the_nearest_one_within_a_minute() {
    let temp = [
        f("temp_8a0b98fa.mem.txt", 1, 100_000),
        f("TEMP_57C59A9C.MEM.TXT", 1, 162_000),
        f("other.txt", 1, 150_000),
        f("temp_x.txt", 1, 150_000),
        f("x.mem.txt", 1, 150_000),
    ];
    let at = |ms| mem_txt_of(&temp, ms).map(|f| f.name.as_str());
    assert_eq!(at(150_000), Some("TEMP_57C59A9C.MEM.TXT"));
    assert_eq!(at(110_000), Some("temp_8a0b98fa.mem.txt"));
    assert_eq!(at(222_000), Some("TEMP_57C59A9C.MEM.TXT"));
    assert_eq!(at(222_001), None);
}
