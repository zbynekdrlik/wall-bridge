//! What the preset page saves, and when the edited preset was changed by someone else (#40).

use crate::preset::Preset;

/// The list was saved from another browser since the page read it.
pub const STALE: &str = "Presety medzitým zmenil niekto iný. Načítali sa znova, tvoja úprava \
                         ostala. Skontroluj ju a ulož ešte raz.";

/// The active preset is kept as it last ran, so its edit is saved only by switching it on.
pub const ACTIVE_CHANGED: &str = "Tento preset je zapnutý, jeho zmena sa uloží až zapnutím. \
                                  Použi „Uložiť a zapnúť“, alebo ho duplikuj.";

/// What happened to the edited preset since the page opened it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    Changed,
    Gone,
}

impl Moved {
    /// Said instead of saving; the next save goes through.
    pub fn text(self) -> &'static str {
        match self {
            Moved::Changed => {
                "Tento preset medzitým zmenil niekto iný. Ak uložíš ešte raz, jeho zmenu prepíšeš."
            }
            Moved::Gone => {
                "Tento preset medzitým niekto zmazal. Ak uložíš ešte raz, vznikne ako nový."
            }
        }
    }
}

/// `origin` = the preset as it was when it was opened.
pub fn moved(presets: &[Preset], origin: &Preset) -> Option<Moved> {
    match presets.iter().find(|p| p.name == origin.name) {
        None => Some(Moved::Gone),
        Some(p) if p != origin => Some(Moved::Changed),
        Some(_) => None,
    }
}

/// The list to save: the draft in the place of the preset it was opened from, or at the end
/// when it is a new one.
pub fn with_draft(
    presets: &[Preset],
    origin: Option<&Preset>,
    draft: &Preset,
) -> Result<Vec<Preset>, Moved> {
    let mut next = presets.to_vec();
    let Some(origin) = origin else {
        next.push(draft.clone());
        return Ok(next);
    };
    if let Some(m) = moved(presets, origin) {
        return Err(m);
    }
    for p in next.iter_mut().filter(|p| p.name == origin.name) {
        *p = draft.clone();
    }
    Ok(next)
}
