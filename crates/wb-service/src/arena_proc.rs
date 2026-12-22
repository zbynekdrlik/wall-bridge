//! Which Arena process runs (#39).

use std::mem::size_of;
use wb_core::scene::ArenaId;
use windows::core::Result;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_FILES, FILETIME, HANDLE, WAIT_TIMEOUT,
};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};

const EXE: &str = "Arena.exe";

/// 1601 to 1970 in FILETIME's 100 ns steps.
const UNIX_EPOCH_FILETIME: u64 = 116_444_736_000_000_000;

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Follows one Arena process by its handle and lists the processes only when none is known.
#[derive(Default)]
pub struct ArenaProc {
    known: Option<(ArenaId, Handle)>,
}

impl ArenaProc {
    /// The running Arena, `None` when there is none, `Err` when that could not be read. An
    /// Arena that still shows its crash window is running.
    pub fn current(&mut self) -> std::result::Result<Option<ArenaId>, String> {
        if let Some((id, h)) = &self.known {
            if unsafe { WaitForSingleObject(h.0, 0) } == WAIT_TIMEOUT {
                return Ok(Some(*id));
            }
        }
        self.known = newest(EXE).map_err(|e| format!("{EXE} lookup: {e}"))?;
        Ok(self.known.as_ref().map(|(id, _)| *id))
    }
}

/// The running process of this exe name that started last.
fn newest(exe: &str) -> Result<Option<(ArenaId, Handle)>> {
    let mut found: Option<(ArenaId, Handle)> = None;
    for pid in pids(exe)? {
        let h = Handle(unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )?
        });
        if unsafe { WaitForSingleObject(h.0, 0) } != WAIT_TIMEOUT {
            continue; // ended, only a handle keeps it listed
        }
        let (mut start, mut exit, mut kernel, mut user) = <(FILETIME, _, _, _)>::default();
        unsafe { GetProcessTimes(h.0, &mut start, &mut exit, &mut kernel, &mut user)? };
        let t = (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime);
        let id = ArenaId {
            pid,
            started_ms: t.saturating_sub(UNIX_EPOCH_FILETIME) / 10_000,
        };
        if found
            .as_ref()
            .is_none_or(|(f, _)| id.started_ms > f.started_ms)
        {
            found = Some((id, h));
        }
    }
    Ok(found)
}

fn pids(exe: &str) -> Result<Vec<u32>> {
    let snap = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut e = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut pids = Vec::new();
    let mut next = unsafe { Process32FirstW(snap.0, &mut e) };
    while next.is_ok() {
        let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
        if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case(exe) {
            pids.push(e.th32ProcessID);
        }
        next = unsafe { Process32NextW(snap.0, &mut e) };
    }
    match next {
        Err(err) if err.code() != ERROR_NO_MORE_FILES.to_hresult() => Err(err),
        _ => Ok(pids),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_running_process_with_its_start_time() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().into_owned();
        let (id, _h) = newest(&name).unwrap().expect("this test process");
        assert_eq!(id.pid, std::process::id());
        let now = crate::crash_keep::unix_ms(std::time::SystemTime::now());
        assert!(
            id.started_ms <= now && now - id.started_ms < 600_000,
            "started {} now {now}",
            id.started_ms
        );
        assert!(newest("no-such-program.exe").unwrap().is_none());
    }
}
