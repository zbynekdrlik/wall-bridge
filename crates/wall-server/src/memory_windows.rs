//! See `memory`.

use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::GetCurrentProcess;

pub fn used() -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let to = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
    // SAFETY: `counters` is as large as `size` says and lives as long as the call.
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), to, size) }.ok()?;
    Some(counters.PrivateUsage as u64 >> 20)
}
