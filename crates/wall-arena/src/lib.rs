//! Reads what was made in Resolume Arena, so that nobody has to measure a stage twice.

mod preset;

pub use preset::{Stage, stage};

#[derive(Debug, thiserror::Error)]
pub enum ArenaError {
    #[error("toto nie je súbor z Areny: {0}")]
    File(#[from] roxmltree::Error),
    #[error("v súbore nie je žiadny výstup s panelmi")]
    Empty,
}
