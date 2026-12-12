use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_LIMIT: usize = 4;
pub const MAX_COMMENT: usize = 8000;

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub author: String,
    pub body: String,
    pub created_at: i64,
    #[serde(default)]
    pub files: Vec<CommentFile>,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CommentFile {
    pub id: i64,
    pub name: String,
    pub size: usize,
    #[serde(default)]
    pub storage_key: String,
}

#[derive(Serialize)]
pub struct CommentFileUpload {
    pub name: String,
    pub stored: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Todo,
    Queued,
    Live,
    Closed,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Starting,
    Working,
    NeedsYou,
    Done,
    Failed,
    Stopped,
    Idle,
    /// No session yet, or a status a newer pocketd added.
    #[default]
    #[serde(other)]
    None,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ClosedWhy {
    Merged,
    Deleted,
    /// By the user, or a reason a newer pocketd added.
    #[default]
    #[serde(other)]
    Closed,
}

#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Ticket {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub provider: String,
    pub folder: String,
    #[serde(default)]
    pub base: String,
    pub state: State,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub terminal_id: String,
    #[serde(default)]
    pub worktree: String,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub changed_at: i64,
    #[serde(default)]
    pub closed_at: i64,
    #[serde(default)]
    pub closed_why: ClosedWhy,
    /// Its short ID on the Board; 0 until a pocketd that numbers tickets has seen it.
    #[serde(default)]
    pub number: u64,
    /// 1 (urgent) to 4 (low); 0 is none.
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub labels: Vec<String>,
    /// The column picked by hand, shown in place of the one its state gives.
    #[serde(default)]
    pub picked: String,
    /// The bot that filed it; empty for one the owner filed.
    #[serde(default)]
    pub filed_by: String,
    /// The filing bot's name when it filed, kept after the bot is deleted.
    #[serde(default)]
    pub filed_by_name: String,
    /// When the filing bot's run began, in ms.
    #[serde(default)]
    pub filed_run_at: i64,
}

/// Something done to a ticket: renamed, description edited, or moved to a status.
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TicketEvent {
    pub id: i64,
    pub actor: String,
    pub kind: String,
    #[serde(default)]
    pub value: String,
    pub created_at: i64,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// What `board.save` carries; no `id` creates.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct TicketDraft {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    pub prompt: String,
    pub provider: String,
    pub folder: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub base: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub priority: u8,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

#[derive(Serialize)]
pub struct TicketRun {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub effort: String,
    pub access: String,
    pub plan: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pr: String,
    pub local: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub tickets: Vec<Ticket>,
    pub limit: usize,
    /// The labels the owner made, with their colors; empty from a pocketd that keeps none.
    pub labels: Vec<Label>,
}

pub const MAX_LABEL: usize = 40;

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Label {
    pub name: String,
    pub color: String,
}

impl Default for Board {
    fn default() -> Self {
        Self { tickets: Vec::new(), limit: DEFAULT_LIMIT, labels: Vec::new() }
    }
}

impl Board {
    pub fn get(&self, id: &str) -> Option<&Ticket> {
        self.tickets.iter().find(|t| t.id == id)
    }
}
