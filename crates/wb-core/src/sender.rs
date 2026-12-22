//! Spout sender watch: decides when to open, re-open or hold the sender.
//!
//! The MVP kept a dead shared handle after an Arena restart (frozen picture, `new=0`).
//! Here a changed handle re-opens, a missing sender holds the last picture, and a static
//! scene (alive, no new pictures) is never treated as a loss.
//!
//! An unchanged handle is never opened again on a timer (#34): every `OpenSharedResource`
//! of Arena's 7680x1080 texture stays allocated in the driver (+33 MB per open, SNV
//! 18.12.2026). An Arena restart removes the sender mapping (Hold, then a fresh Open) or
//! changes the handle (Reopen). A listed sender with no new picture for a while is
//! refreshed instead ([`SenderAction::Refresh`]): the reader drops its probe state and
//! mutex handle but keeps the texture, which costs no GPU memory.
//!
//! The same holds after a failed open or probe ([`SenderWatch::forget`]): the handle is
//! opened again at the next check, but a failure that repeats on it backs off from
//! [`FAILURE_REOPEN_MS`] to [`FAILURE_REOPEN_MAX_MS`] instead of costing 33 MB per check.

use serde::Serialize;

/// Refresh a listed sender after this long without a new picture (stuck reader state behind
/// a live name), then back off (see [`STALL_REFRESH_MAX_MS`]). Harmless for a static scene:
/// the last picture stays on the wall.
pub const STALL_REFRESH_MS: u64 = 10_000;
/// Each stall refresh doubles the gap to the next, up to this. Arena publishes no Spout
/// frame counter (SNV 30.10.2026), so a static scene looks like a stall.
pub const STALL_REFRESH_MAX_MS: u64 = 300_000;

/// Gap before the second re-open of a handle that failed again; it doubles with each
/// further failure. The first re-open after a failure waits only for the next check.
pub const FAILURE_REOPEN_MS: u64 = 1_000;
/// Longest gap between re-opens of a handle that keeps failing.
pub const FAILURE_REOPEN_MAX_MS: u64 = 300_000;

/// Gap after the last open before a handle that failed `failures` times in a row is
/// opened again.
fn failure_gap_ms(failures: u32) -> u64 {
    match failures {
        0 | 1 => 0,
        n => (FAILURE_REOPEN_MS << (n - 2).min(16)).min(FAILURE_REOPEN_MAX_MS),
    }
}

/// What the Windows side read for the sender at one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SenderSeen {
    /// Shared texture handle from the 280 B `SharedTextureInfo` mapping.
    pub handle: u32,
    pub width: u32,
    pub height: u32,
    /// The name is in the `SpoutSenderNames` list. Informational: another process's Spout
    /// clean-up can drop a live sender's name (SNV 20.11.2026), so the mapping decides.
    pub listed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderAction {
    /// Nothing to do.
    Keep,
    /// No texture open yet: open this handle.
    Open(u32),
    /// The open handle is stale (Arena restarted): open this one instead.
    Reopen(u32),
    /// No new picture for a while: reset the reader's probe state and mutex handle, keep the
    /// open texture (#34). An unchanged handle names the texture already open: a held handle
    /// value did not come back for a new texture (SNV experiment 18.12.2026, 0 of 500, #34).
    Refresh,
    /// The sender is gone: keep the last picture on the wall and wait.
    Hold,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SenderState {
    pub name: String,
    /// A texture is open and read. False before the first open, while the sender is gone
    /// (Hold), and after a failed open or probe until the handle is opened again: up to
    /// [`FAILURE_REOPEN_MAX_MS`] while the same handle keeps failing. The wall keeps its last
    /// picture meanwhile. Health `ok` requires it, so the SNV e2e (`e2e/snv/verify.ps1`)
    /// waits for it (180 s): only a handle that fails again and again outlasts that wait.
    pub connected: bool,
    pub width: u32,
    pub height: u32,
    /// The name is in `SpoutSenderNames` (false while connected = read by its mapping only).
    pub listed: bool,
    /// Time since the last new picture; `None` before the first one.
    pub last_picture_age_ms: Option<u64>,
}

pub struct SenderWatch {
    name: String,
    open: Option<u32>,
    connected: bool,
    listed: bool,
    size: (u32, u32),
    last_picture_ms: Option<u64>,
    /// Start of the current stall clock (last new picture, open or refresh).
    stall_since_ms: Option<u64>,
    /// Gap until the next stall refresh.
    stall_gap_ms: u64,
    /// A refresh or opening a forgotten handle again resets the reader's samples, so its
    /// next picture is not a new one.
    resample_pending: bool,
    /// The handle dropped by [`SenderWatch::forget`].
    forgotten: Option<u32>,
    /// Failed opens or probes of the same handle since its last real picture.
    failures: u32,
    /// When a handle was last opened.
    last_open_ms: u64,
}

impl SenderWatch {
    pub fn new(name: &str) -> SenderWatch {
        SenderWatch {
            name: name.to_string(),
            open: None,
            connected: false,
            listed: false,
            size: (0, 0),
            last_picture_ms: None,
            stall_since_ms: None,
            stall_gap_ms: STALL_REFRESH_MS,
            resample_pending: false,
            forgotten: None,
            failures: 0,
            last_open_ms: 0,
        }
    }

    /// A new picture arrived (called by the engine for every one, between checks).
    pub fn picture(&mut self, now_ms: u64) {
        if self.resample_pending {
            self.resample_pending = false;
            return;
        }
        self.last_picture_ms = Some(now_ms);
        self.failures = 0;
        self.restart_stall_clock(now_ms);
    }

    fn restart_stall_clock(&mut self, now_ms: u64) {
        self.stall_since_ms = Some(now_ms);
        self.stall_gap_ms = STALL_REFRESH_MS;
    }

    /// The engine could not open the handle or a probe failed: drop it, so a later check
    /// opens the sender again (backing off while the same handle keeps failing).
    pub fn forget(&mut self) {
        if let Some(h) = self.open.take() {
            self.forgotten = Some(h);
            self.failures += 1;
        }
        self.connected = false;
    }

    /// The engine made a new graphics device; nothing is open on it. The failures were the old
    /// device's, so the handle is opened at the next check without a back-off.
    pub fn device_replaced(&mut self) {
        self.forget();
        self.failures = 0;
    }

    /// One check. `seen` is `None` when the sender's mapping cannot be read. A readable
    /// mapping is a live sender, listed or not.
    pub fn tick(&mut self, now_ms: u64, seen: Option<SenderSeen>) -> SenderAction {
        match seen {
            Some(s) => {
                self.listed = s.listed;
                self.size = (s.width, s.height);
                let action = match self.open {
                    None => {
                        let again = self.forgotten == Some(s.handle);
                        if again
                            && now_ms.saturating_sub(self.last_open_ms)
                                < failure_gap_ms(self.failures)
                        {
                            return SenderAction::Keep;
                        }
                        if again {
                            // Opening a failed handle again continues the stall back-off.
                            self.stall_since_ms = Some(now_ms);
                        } else {
                            self.failures = 0;
                            self.restart_stall_clock(now_ms);
                        }
                        self.forgotten = None;
                        self.resample_pending = again;
                        SenderAction::Open(s.handle)
                    }
                    // A new handle is a new texture: its first picture counts as a real one.
                    Some(h) if h != s.handle => {
                        self.failures = 0;
                        self.resample_pending = false;
                        self.restart_stall_clock(now_ms);
                        SenderAction::Reopen(s.handle)
                    }
                    // Same handle: keep the open texture, static scene or not (#34), and
                    // refresh the reader when no new picture came for a while.
                    Some(_) => {
                        let since = self.stall_since_ms.unwrap_or(now_ms);
                        if now_ms.saturating_sub(since) < self.stall_gap_ms {
                            return SenderAction::Keep;
                        }
                        self.stall_since_ms = Some(now_ms);
                        self.resample_pending = true;
                        self.stall_gap_ms = (self.stall_gap_ms * 2).min(STALL_REFRESH_MAX_MS);
                        return SenderAction::Refresh;
                    }
                };
                self.open = Some(s.handle);
                self.connected = true;
                self.last_open_ms = now_ms;
                action
            }
            None => {
                self.connected = false;
                self.listed = false;
                // Forget the handle: whatever comes back is opened fresh.
                self.open = None;
                self.forgotten = None;
                self.failures = 0;
                SenderAction::Hold
            }
        }
    }

    pub fn state(&self, now_ms: u64) -> SenderState {
        SenderState {
            name: self.name.clone(),
            connected: self.connected,
            listed: self.listed,
            width: self.size.0,
            height: self.size.1,
            last_picture_age_ms: self.last_picture_ms.map(|t| now_ms.saturating_sub(t)),
        }
    }
}
