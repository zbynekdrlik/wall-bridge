//! Which of the textures a new picture may be written into.
//!
//! Two drive the card: Direct3D 11 writes a texture, wgpu draws from it. A texture is written again
//! only when nobody can still be drawing from it, and the one with the newest picture is never
//! chosen, because that is the one somebody will ask for next. Nobody waits for the card here: when
//! no texture is free, the picture is taken a little later.

/// What is known about one texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// The number of the picture in it. They are counted from 1; 0 is none.
    pub picture: u64,
    /// Work that draws from it is not finished.
    pub in_use: bool,
}

/// The newest picture that the card has written completely: all up to `done` are.
pub fn newest(slots: &[Slot], done: u64) -> Option<usize> {
    let whole = |slot: &&(usize, Slot)| (1..=done).contains(&slot.1.picture);
    let slots: Vec<(usize, Slot)> = slots.iter().copied().enumerate().collect();
    let best = slots.iter().filter(whole).max_by_key(|slot| slot.1.picture);
    best.map(|slot| slot.0)
}

/// The texture for the next picture: the one with the oldest, when nobody needs it.
pub fn free(slots: &[Slot], done: u64) -> Option<usize> {
    let newest = newest(slots, done);
    let may = |(at, slot): &(usize, Slot)| {
        // One that the card is still writing will be the newest in a moment.
        Some(*at) != newest && !slot.in_use && slot.picture <= done
    };
    let slots = slots.iter().copied().enumerate().filter(may);
    slots.min_by_key(|slot| slot.1.picture).map(|slot| slot.0)
}
