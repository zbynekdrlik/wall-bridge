//! The rules of the wall: its scenes, its look, and what is prepared for a day. It knows no file, no
//! clock and no graphics card.

mod day;
mod look;
mod prepared;
mod scene;

pub use day::{Day, NoDay};
pub use look::{Across, Colour, Down, Look, Outline, Shadow, Style};
pub use prepared::{Chosen, Days, Prepared};
pub use scene::{Element, Fit, Paint, Place, Scene, Source, Vignette, Words, Wrong};

/// A screen of the wall is this wide. All lengths are in these points, from the top left corner.
pub const SCREEN: f32 = 860.0;
/// Three screens beside each other.
pub const CANVAS: [f32; 2] = [3.0 * SCREEN, 360.0];
