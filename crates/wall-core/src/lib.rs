//! The rules of the wall: its scenes, its look, what is prepared for a day, and what is seen at a
//! moment. It knows no file, no clock and no graphics card.

mod arrangement;
mod day;
mod effect;
mod layout;
mod look;
mod mix;
mod moves;
mod paint;
mod pattern;
mod play;
mod prepared;
mod ramp;
mod said;
mod scene;
mod show;
mod stage;
mod tone;

pub use arrangement::{Arrangement, Part};
pub use day::{Day, NoDay};
pub use effect::{Blend, Flip, Form, Gradient, Mask, MaskBy, OfLayer, Shape};
pub use layout::{
    Backdrop, LARGEST, Laid, Layout, Lies, Output, Panel, Spot, To, Turn, Unfit, Window,
};
pub use look::{Across, Colour, Down, Look, Outline, Shadow, Style};
pub use mix::Mix;
pub use moves::{How, Move, Moved, Of};
pub use paint::{Bloom, COLOURS, Clear, Coarse, Grain, Paint, Sweep, Vignette};
pub use pattern::shade;
pub use play::{End, Play, Way};
pub use prepared::{Chosen, Days, Prepared};
pub use said::Said;
pub use scene::{CROPPED, Element, Fit, Place, Scene, Source, Words, Wrong};
pub use show::{Change, Layer, Show, Swap, behind, in_order, is_key, key_for};
pub use stage::{Shown, Stage, is_alike};
pub use tone::{Step, Tone, steps};

/// A screen of the wall in the hall is this wide. Its lengths are in these points, from the top left corner.
pub const SCREEN: f32 = 860.0;
/// Three screens beside each other.
pub const CANVAS: [f32; 2] = [3.0 * SCREEN, 360.0];
