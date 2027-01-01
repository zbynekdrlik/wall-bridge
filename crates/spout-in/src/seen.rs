//! What a reader is asked for, and what it tells.

use std::time::Instant;

/// A slice of the sender's picture, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Crop {
    /// The part of the slice that lies in a picture of this size (`None` = nothing does).
    pub fn within(&self, width: u32, height: u32) -> Option<Crop> {
        let w = self.width.min(width.saturating_sub(self.x));
        let h = self.height.min(height.saturating_sub(self.y));
        (w > 0 && h > 0).then_some(Crop {
            width: w,
            height: h,
            ..*self
        })
    }
}

/// What the sender has published at one check.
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

/// One look at the sender's texture: the GPU did it some time between `asked` and `read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// Counts the times a texture was opened or read afresh; looks of different ones cannot be
    /// compared.
    pub opening: u64,
    pub asked: Instant,
    pub read: Instant,
}

/// What one `Reader::poll` call spent its time on, in µs. 0 = the step did not run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PollSteps {
    /// Waits for the sender's mutex (before a look).
    pub lock_us: u64,
    /// Queueing the reader's own copy of the picture and the look at it.
    pub ask_us: u64,
    /// The `Flush` after it.
    pub ask_flush_us: u64,
    /// The `Map` of the look's answer (it never waits for the GPU).
    pub map_us: u64,
    /// Queueing the copy of a new picture to the texture the caller names.
    pub copy_us: u64,
    /// The `Flush` after a new picture's copy.
    pub copy_flush_us: u64,
}
