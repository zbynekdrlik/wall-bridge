//! `QueryPerformanceCounter`: one clock for all processes of the PC (#33).

#[cfg(windows)]
pub fn now() -> i64 {
    let mut t = 0;
    // Cannot fail since Windows XP.
    let _ = unsafe { windows::Win32::System::Performance::QueryPerformanceCounter(&mut t) };
    t
}

/// The counter at `t`, a moment ago.
pub fn at(t: std::time::Instant) -> i64 {
    // In this order an interruption between the two reads makes it too late, never too early.
    let ago = t.elapsed();
    now() - (ago.as_nanos() as i128 * hz() as i128 / 1_000_000_000) as i64
}

/// Ticks per second.
#[cfg(windows)]
pub fn hz() -> i64 {
    let mut f = 0;
    let _ = unsafe { windows::Win32::System::Performance::QueryPerformanceFrequency(&mut f) };
    f
}

/// Off Windows (tests, the dashboard's fixture): ns since the first call.
#[cfg(not(windows))]
pub fn now() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos() as i64
}

#[cfg(not(windows))]
pub fn hz() -> i64 {
    1_000_000_000
}
