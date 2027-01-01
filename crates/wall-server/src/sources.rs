use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The other programs, from the file `sources.toml`. It counts from the next start on.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sources {
    /// The address of the WebSocket on which Presenter tells what is on. Without one nobody asks it.
    pub presenter: Option<String>,
    /// The same for the words of SongPlayer.
    pub songplayer: Option<String>,
    /// The Spout senders, by the names that their pictures have in the scenes.
    pub pictures: BTreeMap<String, String>,
}
