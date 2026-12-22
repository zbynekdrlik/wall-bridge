//! "Show numbers on the outputs" (#40): which number an output shows, for how long, and the
//! picture of it. Pure; the engine's worker only presents what [`Turn`] says.

use crate::preset::MAX_OUTPUTS;
use crate::preset_edit::same_display;

/// How long the numbers stay on an output.
pub const SHOW_MS: u64 = 5_000;

/// BGRA, as the ring slots.
pub const BACKGROUND: [u8; 4] = [0xda, 0x69, 0x09, 0xff];
pub const DIGIT: [u8; 4] = [0xff; 4];

/// 1 to 4 (the card drives no more outputs), rows from the top; the highest of the five bits is
/// the left column.
const GLYPHS: [[u8; ROWS]; MAX_OUTPUTS] = [
    [
        0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ],
    [
        0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
    ],
    [
        0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110,
    ],
    [
        0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
    ],
];
const COLUMNS: usize = 5;
const ROWS: usize = 7;

/// One press of the button.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// The displays in the order of the cards on the page, so an output shows the number that
    /// its card has there, also while another preset than the running one is edited.
    pub cards: Vec<String>,
    pub asked_ms: u64,
}

impl Request {
    /// The number for this display: `None` when it has no card, or the request is too old.
    pub fn number_for(&self, monitor: &str, now_ms: u64) -> Option<usize> {
        if now_ms.saturating_sub(self.asked_ms) >= SHOW_MS {
            return None;
        }
        self.cards
            .iter()
            .take(MAX_OUTPUTS)
            .position(|c| !c.is_empty() && same_display(c, monitor))
            .map(|i| i + 1)
    }
}

/// What a worker does at a vblank while numbers are wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The number's picture is still being made: pictures go on as usual.
    Normal,
    /// Present the number.
    Show,
    /// The number stays; a new picture is not presented.
    Hold,
    /// Time is up: present the current picture again, the numbers are over.
    Restore,
    /// Over without the number having been shown.
    Drop,
}

/// The numbers on one output, from the request to the normal picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    ends_ms: u64,
    on: bool,
}

impl Turn {
    pub fn new(asked_ms: u64) -> Turn {
        Turn {
            ends_ms: asked_ms + SHOW_MS,
            on: false,
        }
    }

    /// The button was pressed again: a number that is on stays until the new one replaces it.
    pub fn again(&mut self, asked_ms: u64) {
        self.ends_ms = asked_ms + SHOW_MS;
    }

    /// `ready` = the number's picture was finished since the last vblank.
    pub fn on_vblank(&mut self, now_ms: u64, ready: bool) -> Step {
        if now_ms >= self.ends_ms {
            return if self.on { Step::Restore } else { Step::Drop };
        }
        if ready {
            // The full time counts from here, not from the request.
            self.on = true;
            self.ends_ms = now_ms + SHOW_MS;
            return Step::Show;
        }
        if self.on {
            Step::Hold
        } else {
            Step::Normal
        }
    }
}

/// BGRA rows of `number` (1 to 4), centred and as large as fits with a margin.
pub fn picture(number: usize, width: usize, height: usize) -> Vec<u8> {
    // A margin of one cell on each side.
    let cell = (width / (COLUMNS + 2)).min(height / (ROWS + 2));
    let left = (width - cell * COLUMNS) / 2;
    let top = (height - cell * ROWS) / 2;
    let bar = DIGIT.repeat(cell);
    let mut out = BACKGROUND.repeat(width * height);
    for (r, bits) in GLYPHS[number - 1].iter().enumerate() {
        for c in (0..COLUMNS).filter(|c| (bits >> (COLUMNS - 1 - c)) & 1 == 1) {
            for y in top + r * cell..top + (r + 1) * cell {
                let start = (y * width + left + c * cell) * 4;
                out[start..start + bar.len()].copy_from_slice(&bar);
            }
        }
    }
    out
}
