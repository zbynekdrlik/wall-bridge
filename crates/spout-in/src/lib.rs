//! Takes the pictures that other programs on the same Windows computer share over Spout.
//!
//! A sender puts its name into a list in shared memory, and beside it the handle and the size of a
//! texture on the graphics card. [`Reader`] opens that texture, copies what is in it, and says
//! whether it is a new picture.
//!
//! What is decided is in [`wire`], [`gate`] and [`seen`], which call nothing of Windows, so every
//! system tests them.

pub mod gate;
pub mod seen;
pub mod wire;

#[cfg(windows)]
pub mod look;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
pub mod shader;

#[cfg(windows)]
pub use reader::{Probe, Reader, list_senders, read_info};
pub use seen::{Crop, Look, PollSteps, SenderSeen};
