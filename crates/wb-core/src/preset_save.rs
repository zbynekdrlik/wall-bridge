//! What the preset page saves, and when the edited preset was changed by someone else (#40).

use crate::preset::Preset;

/// The list was saved from another browser since the page read it.
pub const STALE: &str = "Presety medzitým zmenil niekto iný. Načítali sa znova, tvoja úprava \
                         ostala. Skontroluj ju a ulož ešte raz.";

/// The active preset is kept as it last ran, so its edit is saved only by switching it on.
pub const ACTIVE_CHANGED: &str = "Tento preset je zapnutý, jeho zmena sa uloží až zapnutím. \
                                  Použi „Uložiť a zapnúť“, alebo ho duplikuj.";
