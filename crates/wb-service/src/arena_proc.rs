//! Which Arena process runs, and how the last one ended (#39).

use std::mem::size_of;
use wb_core::scene::{ArenaId, Ended, Seen};
use windows::core::Result;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_FILES, FILETIME, HANDLE, WAIT_TIMEOUT,
};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, ProcessPowerThrottling,
    SetProcessInformation, WaitForSingleObject, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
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
    ended: Option<Ended>,
}

impl ArenaProc {
    /// The running Arena, if any, and how the one before it ended; `Err` when that could not be
    /// read. An Arena that still shows its crash window is running.
    pub fn look(&mut self) -> std::result::Result<Seen, String> {
        if let Some((id, h)) = &self.known {
            if unsafe { WaitForSingleObject(h.0, 0) } == WAIT_TIMEOUT {
                return Ok(Seen {
                    running: Some(*id),
                    ended: self.ended,
                });
            }
            let mut exit_code = 0;
            match unsafe { GetExitCodeProcess(h.0, &mut exit_code) } {
                Ok(()) => {
                    self.ended = Some(Ended {
                        arena: *id,
                        exit_code,
                    })
                }
                Err(e) => tracing::warn!(arena = ?id, err = ?e, "arena's exit code not readable"),
            }
            self.known = None;
        }
        self.known = newest(EXE).map_err(|e| format!("{EXE} lookup: {e}"))?;
        if let Some((id, _)) = &self.known {
            match keep_speed(id.pid) {
                Ok(()) => tracing::info!(arena = ?id, "arena keeps its speed without the focus"),
                Err(e) => {
                    tracing::warn!(arena = ?id, err = ?e, "arena slows down without the focus")
                }
            }
        }
        Ok(Seen {
            running: self.known.as_ref().map(|(id, _)| *id),
            ended: self.ended,
        })
    }
}

/// Keeps a process at full speed also while another window is the active one. Windows gives a
/// program that is not in focus a lower quality of service and may ignore its timer requests:
/// Arena, receiving NDI, then lost 22 to 31 refreshes a minute instead of 1 to 2 (#55,
/// 26.12.2026). It holds until the process ends.
fn keep_speed(pid: u32) -> Result<()> {
    let decided = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    let size = size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
    let at = std::ptr::from_ref(&decided).cast();
    unsafe {
        let h = Handle(OpenProcess(PROCESS_SET_INFORMATION, false, pid)?);
        SetProcessInformation(h.0, ProcessPowerThrottling, at, size)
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
    use windows::Win32::System::Threading::GetProcessInformation;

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

    #[test]
    fn a_process_without_the_active_window_keeps_its_speed() {
        // Windows slows a program whose window is not the active one: Arena lost 22 to 31
        // refreshes a minute instead of 1 to 2 (#55).
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let h = Handle(unsafe { OpenProcess(access, false, child.id()) }.unwrap());
        let read = || {
            let mut t = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ..Default::default()
            };
            let size = size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32;
            let at = std::ptr::from_mut(&mut t).cast();
            unsafe { GetProcessInformation(h.0, ProcessPowerThrottling, at, size) }.unwrap();
            (t.ControlMask, t.StateMask)
        };
        assert_eq!(read(), (0, 0), "Windows decides");
        let set = keep_speed(child.id());
        let after = read();
        drop(child.stdin.take());
        child.wait().unwrap();
        set.unwrap();
        // Both are decided, and both are off: full speed, and its timer is honoured.
        let both = PROCESS_POWER_THROTTLING_EXECUTION_SPEED
            | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
        assert_eq!(after, (both, 0));
        assert!(keep_speed(0).is_err(), "no such process");
    }

    #[test]
    fn tells_how_a_process_ended() {
        // 0xC0000409, as Arena ends after a crash inside the graphics driver.
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "pause & exit -1073740791"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        let h = Handle(unsafe { OpenProcess(access, false, child.id()) }.unwrap());
        let arena = ArenaId {
            pid: child.id(),
            started_ms: 1,
        };
        let mut p = ArenaProc {
            known: Some((arena, h)),
            ended: None,
        };
        let seen = p.look().unwrap();
        assert_eq!((seen.running, seen.ended), (Some(arena), None));
        // Closing its input ends the pause.
        drop(child.stdin.take());
        child.wait().unwrap();
        let ended = Some(Ended {
            arena,
            exit_code: 0xC000_0409,
        });
        assert_eq!(p.look().unwrap().ended, ended);
        assert_eq!(p.look().unwrap().ended, ended, "until the next one ends");
    }
}
