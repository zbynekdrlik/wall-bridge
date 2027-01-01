use crate::Words;
use std::collections::BTreeMap;

/// What the other programs say now. What nobody has said yet is empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Said(BTreeMap<Words, String>);

impl Said {
    pub fn get(&self, which: Words) -> &str {
        self.0.get(&which).map_or("", |text| text)
    }

    /// Spaces around a text are none of it, and a text of nothing else is empty.
    pub fn set(&mut self, which: Words, text: &str) {
        self.0.insert(which, text.trim().into());
    }
}
