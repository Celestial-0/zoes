use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The Bots sidebar as this desktop arranges it; pocketd keeps which folder each bot is in.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq, Clone)]
#[serde(default)]
pub struct Bots {
    pub enabled: bool,
    /// The bot pinned on top; `None` pins the oldest.
    pub main: Option<String>,
    /// Bot ids in the order the sidebar lists them; a bot missing here follows, oldest first.
    pub order: Vec<String>,
    /// Folder ids in the order the sidebar lists them; a folder missing here follows, oldest first.
    pub folders: Vec<String>,
    /// Folders shown shut.
    pub folded: BTreeSet<String>,
    /// The bots' welcome was shown on this desktop.
    pub welcomed: bool,
}
