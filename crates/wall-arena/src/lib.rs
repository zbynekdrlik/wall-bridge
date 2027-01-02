//! Reads what was made in Resolume Arena, so that nobody has to measure a stage twice.

mod chain;
mod colour;
mod deck;
mod place;
mod preset;
mod scenes;
mod source;
mod value;
mod xml;

pub use preset::{Slices, Stage, stage};
pub use scenes::{Deck, Listed, deck, decks};
pub use source::Letters;

#[derive(Debug, thiserror::Error)]
pub enum ArenaError {
    #[error("toto nie je súbor z Areny: {0}")]
    File(#[from] roxmltree::Error),
    #[error("v súbore nie je žiadny výstup s panelmi")]
    Empty,
    #[error("v súbore nie je žiadny deck")]
    NoDecks,
}
