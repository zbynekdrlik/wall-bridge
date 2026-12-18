//! Spout sender watch: decides when to open, re-open or hold the sender.
//!
//! The MVP kept a dead shared handle after an Arena restart (frozen picture, `new=0`).
//! Here a changed handle re-opens, a missing sender holds the last picture, and a static
//! scene (alive, no new pictures) is never treated as a loss.
//!
//! An unchanged handle is never opened again on a timer (#34): every `OpenSharedResource`
//! of Arena's 7680x1080 texture stays allocated in the driver (+33 MB per open, SNV
//! 18.12.2026). An Arena restart removes the sender mapping (Hold, then a fresh Open) or
//! changes the handle (Reopen).

use serde::Serialize;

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
    /// The sender is gone: keep the last picture on the wall and wait.
    Hold,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SenderState {
    pub name: String,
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
    /// Opening the same handle again resets the reader's samples, so its next picture is
    /// not a new one.
    resample_pending: bool,
    /// The handle dropped by [`SenderWatch::forget`].
    forgotten: Option<u32>,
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
            resample_pending: false,
            forgotten: None,
        }
    }

    /// A new picture arrived (called by the engine for every one, between checks).
    pub fn picture(&mut self, now_ms: u64) {
        if self.resample_pending {
            self.resample_pending = false;
            return;
        }
        self.last_picture_ms = Some(now_ms);
    }

    /// The engine could not open the handle or a probe failed: drop it, so the next check
    /// opens the sender again.
    pub fn forget(&mut self) {
        self.forgotten = self.open.take();
        self.connected = false;
    }

    /// One check. `seen` is `None` when the sender's mapping cannot be read. A readable
    /// mapping is a live sender, listed or not.
    pub fn tick(&mut self, _now_ms: u64, seen: Option<SenderSeen>) -> SenderAction {
        match seen {
            Some(s) => {
                self.connected = true;
                self.listed = s.listed;
                self.size = (s.width, s.height);
                match self.open {
                    None => {
                        self.open = Some(s.handle);
                        self.resample_pending = self.forgotten.take() == Some(s.handle);
                        SenderAction::Open(s.handle)
                    }
                    // A new handle is a new texture: its first picture counts as a real one.
                    Some(h) if h != s.handle => {
                        self.open = Some(s.handle);
                        self.resample_pending = false;
                        SenderAction::Reopen(s.handle)
                    }
                    // Same handle: keep the open texture, static scene or not (#34).
                    Some(_) => SenderAction::Keep,
                }
            }
            None => {
                self.connected = false;
                self.listed = false;
                // Forget the handle: whatever comes back is opened fresh.
                self.open = None;
                self.forgotten = None;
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
