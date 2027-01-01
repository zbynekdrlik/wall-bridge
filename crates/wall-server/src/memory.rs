/// The memory that only this program has, in megabytes.
#[cfg(windows)]
pub fn used() -> Option<u64> {
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let to = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
    // SAFETY: `counters` is as large as `size` says and lives as long as the call.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), to, size) }.ok()?;
    Some(counters.PrivateUsage as u64 >> 20)
}

#[cfg(not(windows))]
pub fn used() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("RssAnon:"))?;
    let kilobytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kilobytes >> 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_taken_is_counted_in_megabytes() {
        let before = used().unwrap();
        let taken = vec![1_u8; 200 << 20];
        let grown = used().unwrap().saturating_sub(before);
        // Other tests may run beside this one.
        assert!((190..400).contains(&grown), "{grown} {}", taken.len());
    }
}
