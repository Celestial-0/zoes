//! Generic bots as pocketd's bots.v2 sends them: the list, the drafts bots proposed, each bot's skills and the bot files a client read, and the replies to the bot requests this client sent.

pub mod review;
pub mod tasks;
pub mod thread;

use crate::Event;
use crate::ids::BOT;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

pub const BOT_EXISTS: &str = "bot_exists";
pub const UNKNOWN_BOT: &str = "unknown_bot";
pub const STALE_FILE: &str = "stale_file";
pub const DRAFT_GONE: &str = "draft_gone";
pub const OWN_LOGIN_NOT_ACKNOWLEDGED: &str = "own_login_not_acknowledged";
pub const UNKNOWN_FACT: &str = "unknown_fact";
pub const UNKNOWN_MEMORY_ENTRY: &str = "unknown_memory_entry";
pub const NOT_UNDOABLE: &str = "not_undoable";
/// The codes only a bots.v2 verb is refused with, so an error carrying one is a bot reply whatever its id.
const CODES: [&str; 8] = [BOT_EXISTS, UNKNOWN_BOT, STALE_FILE, DRAFT_GONE, OWN_LOGIN_NOT_ACKNOWLEDGED, UNKNOWN_FACT, UNKNOWN_MEMORY_ENTRY, NOT_UNDOABLE];

/// A bot's rule for taking hand-offs: the bot `from` hands it work `about`, and wants an answer within `answer_within_hours`.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct BotWake {
    pub from: String,
    pub about: String,
    pub answer_within_hours: u32,
    pub enabled: bool,
}

/// Where a new bot's hidden first turn stands: its Home chat starting, the turn sent, answered, or failed because the
/// harness didn't start or the turn ended with no reply. None for a bot with no kickoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kickoff {
    None,
    Starting,
    Running,
    Replied,
    StartFailed,
    NoReply,
}

/// A bot as pocketd's `bot.list` sends it.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct BotInfo {
    pub id: String,
    pub name: String,
    /// The project's path; empty for a bot of no project.
    pub project: String,
    pub template: String,
    pub model: String,
    pub effort: String,
    /// The harness it runs on; empty is claude, see `harness`.
    pub agent: String,
    /// The harnesses of the workers it may start; empty is its own only.
    pub workers: Vec<String>,
    /// Its mode: ask, edits, auto or full.
    pub access: String,
    pub github_identity: String,
    pub paused: bool,
    /// Its home chat; empty until it first opens. pocketd sends none for a bot on a host: `Agents` fills it from
    /// `home_agent_id`.
    pub terminal_id: String,
    /// The linked host it runs on; empty is this computer.
    pub host: String,
    /// Its home chat on that host, a tagged session id (`devbox/a9`).
    pub home_agent_id: String,
    /// Why its host can't be reached; empty while it can.
    pub host_error: String,
    /// `face:<eyes>:<tone>` as the New bot dialog writes it, an emoji from older clients, or empty.
    pub avatar: String,
    /// Until the turn answering the owner's first message ends.
    pub first_run: bool,
    /// Where its hidden first turn stands: starting, running, replied, start_failed or no_reply; empty for none.
    pub kickoff: String,
    /// Why a start_failed or no_reply kickoff failed.
    pub kickoff_error: String,
    pub connectors: Vec<String>,
    pub created_at: i64,
    /// Where a ticket it files lands: never, todo or queued.
    pub code_work: String,
    /// How many of its tickets may be open at once.
    pub open_at_once: u32,
    /// The changes to a ticket it filed that don't wake it: merged, failed, closed.
    pub ticket_quiet: Vec<String>,
    /// The ticket wake keeps a run that found nothing out of the Home chat.
    pub ticket_only_found: bool,
    /// It may file Board tickets; off, its code work goes to the workers it starts.
    pub tickets: bool,
    /// The bots whose hand-offs it takes.
    pub bot_wakes: Vec<BotWake>,
    /// Its chat has items the owner hasn't read; the first is `unread_item_id` of home chat `unread_agent_id`.
    pub unread: bool,
    pub unread_agent_id: String,
    pub unread_item_id: String,
    /// In the sidebar's pinned strip; `pinned_at` (unix ms) orders the strip oldest first.
    pub pinned: bool,
    pub pinned_at: i64,
    /// What it is for: SOUL.md's first paragraph.
    pub job: String,
    /// Its turns and workers under way.
    pub running: u32,
    /// What it waits on its owner for; empty when nothing.
    pub needs: String,
    /// The projects it works in, by path, in order; `project` is the first.
    pub projects: Vec<String>,
    /// How its new work starts: `now`, or `ask` (an older pocketd sends none).
    pub new_work: String,
    /// pocketd reads its work for failures worth a next step: its activity's suggestions.
    pub reviews: bool,
    /// Globs, relative to a project, that its edits keep to; empty is anywhere.
    pub folders: Vec<String>,
    /// The commands it runs without asking, a trailing `*` covering the rest of the line.
    pub allow: Vec<String>,
}

/// A pull request a worker opened, as pocketd names it.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PrRef {
    /// `owner/name`.
    pub repo: String,
    pub number: u32,
}

/// One of a bot's home chats in a `bot.timeline` page; its item ids and seqs are its own.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct BotChat {
    pub agent_id: String,
    pub started_at: i64,
    pub items: Vec<crate::Item>,
}

/// What of a bot's earlier home chats this client holds, oldest first, and whether pocketd has more before them.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct History {
    pub chats: Vec<BotChat>,
    pub has_older: bool,
    /// Bumped each time a page lands, so the chat refolds only when it moved.
    pub generation: u64,
}

impl History {
    /// Puts an older page in front of what is held; a chat the page ends inside joins its rest.
    pub fn prepend(&mut self, mut chats: Vec<BotChat>, has_older: bool) {
        if let (Some(last), Some(first)) = (chats.last_mut(), self.chats.first_mut())
            && last.agent_id == first.agent_id
        {
            last.items.append(&mut first.items);
            self.chats.remove(0);
        }
        chats.append(&mut self.chats);
        self.chats = chats;
        self.has_older = has_older;
        self.generation += 1;
    }

    /// Where the next older page starts: before the lowest seq of the oldest chat held.
    pub fn cursor(&self) -> Option<(&str, i64)> {
        let first = self.chats.first()?;
        Some((first.agent_id.as_str(), first.items.iter().map(|i| i.seq).min()?))
    }
}

/// A folder of bots in the sidebar, as `group.list` sends it. A bot sits in one folder at most.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    pub created_at: i64,
}

impl BotInfo {
    /// Where its kickoff stands, read from the wire.
    pub fn kickoff(&self) -> Kickoff {
        match self.kickoff.as_str() {
            "starting" => Kickoff::Starting,
            "running" => Kickoff::Running,
            "replied" => Kickoff::Replied,
            "start_failed" => Kickoff::StartFailed,
            "no_reply" => Kickoff::NoReply,
            _ => Kickoff::None,
        }
    }

    pub fn harness(&self) -> &str {
        if self.agent.is_empty() { "claude" } else { &self.agent }
    }

    /// A pocketd from before tickets sends no code work: its bots file into To do, three at once, as a new bot does.
    fn with_ticket_defaults(mut self) -> Self {
        if self.code_work.is_empty() {
            self.code_work = "todo".into();
        }
        if self.open_at_once == 0 {
            self.open_at_once = 3;
        }
        if self.new_work.is_empty() {
            self.new_work = "ask".into();
        }
        self
    }
}

/// What a bot proposed and waits on the owner: a bot or a skill. `bot_id` is the bot that proposed it (the wire's
/// `proposerBotId`; for a skill also the bot that gets it); `body` the proposal, the one of the wire's `bot` or
/// `skill` that is set; `result` the ids accept made.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Draft {
    pub id: String,
    pub bot_id: String,
    pub kind: String,
    pub body: Value,
    pub status: String,
    pub why: String,
    pub result: DraftResult,
    pub created_at: i64,
    pub expires_at: i64,
}

/// The ids `draft.accept` made: the new bots.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct DraftResult {
    pub bot_ids: Vec<String>,
}

/// A draft as `draft.list` sends it: the body's one set field sits beside the others.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct WireDraft {
    id: String,
    kind: String,
    proposer_bot_id: String,
    status: String,
    why: String,
    bot: Option<Value>,
    skill: Option<Value>,
    memory: Option<Value>,
    result: DraftResult,
    created_at: i64,
    expires_at: i64,
}

impl From<WireDraft> for Draft {
    fn from(d: WireDraft) -> Self {
        let body = d.bot.or(d.skill).or(d.memory).unwrap_or_default();
        Draft {
            id: d.id,
            bot_id: d.proposer_bot_id,
            kind: d.kind,
            body,
            status: d.status,
            why: d.why,
            result: d.result,
            created_at: d.created_at,
            expires_at: d.expires_at,
        }
    }
}

/// One of a bot's skills; `approved` while its file still has the sha the owner approved.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Skill {
    pub name: String,
    pub sha: String,
    pub approved: bool,
}

/// One fact of a bot's memory, a line of its MEMORY.md unless archived. `state` is new, kept or archived.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Fact {
    pub id: String,
    pub text: String,
    pub state: String,
    pub source: FactSource,
    /// The Project it applies to; empty for every Project the bot works in.
    pub project: String,
    pub created_at: i64,
    pub changed_at: i64,
}

/// Where a fact came from: `kind` is chat, run, ticket, bot (another bot) or owner; `label` names it.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct FactSource {
    pub kind: String,
    pub label: String,
}

/// Lines of a memory a tidy-up made one: the texts it took in and the text it made.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Merged {
    pub from: Vec<String>,
    pub into: String,
}

/// One change to a fact; `undoable` while it is the latest change to its fact. The nightly tidy-up is one entry,
/// change `tidied` by actor `tidy`, with no `fact_id`: `text` says what it did, `merged` and `archived` which lines,
/// and `undoable` is whether each is still the latest change to its fact.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct MemoryEntry {
    pub id: String,
    pub fact_id: String,
    pub change: String,
    pub actor: String,
    pub text: String,
    pub at: i64,
    pub undoable: bool,
    pub merged: Vec<Merged>,
    pub archived: Vec<String>,
}

/// What `bot.memory.set` does to a fact.
#[derive(Clone, Debug, PartialEq)]
pub enum FactChange {
    Keep,
    Archive,
    Text(String),
    /// A Project id, or empty for every Project.
    Project(String),
    Forget,
}

/// One line of a bot's activity. `id` is "<kind>:<source id>", `kind` ticket, run, handoff, worker or memory. A worker's
/// `state` is its task's status (queued, starting, working, completed, failed, cancelled). `state` is a ticket's Board
/// state (todo, queued, live, closed, with `status` and `closed_why`), a run's (working, done, quiet, failed), a hand-off's
/// (sent, answered, noanswer) or a memory change. A run says what woke it in `trigger`, the wake to run again in
/// `automation_id`, its session in `agent_id` and when it ended in `ended_at` (0 while it works). `undo` is the memory
/// history entry `bot.memory.undo` takes.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    pub kind: String,
    pub at: i64,
    pub title: String,
    pub state: String,
    pub detail: String,
    pub ticket_id: String,
    pub number: i64,
    pub status: String,
    pub closed_why: String,
    pub trigger: String,
    pub automation_id: String,
    pub agent_id: String,
    pub ended_at: i64,
    pub undo: String,
    /// Where the panel lists it: now, next or done; empty from an older pocketd, which leaves it to the kind and state.
    pub bucket: String,
    /// A worker's pull request.
    pub pr: Option<PrRef>,
    /// The facts a worker's preamble quoted.
    pub recalled: Vec<Recalled>,
}

/// A fact quoted to a worker: its text and scope as they were then.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Recalled {
    pub id: String,
    pub text: String,
    pub project: String,
    pub source: FactSource,
}

/// A next step a review of a bot's work found: a failure nobody has taken up. `id` names its evidence ("worker:<task>",
/// "run:<run>", "ticket:<ticket>/<session>"), so new evidence is a new suggestion; `bot.suggestion.dismiss` takes it.
/// `at` is when it failed. `why` says what failed; `agent_id` is the session it failed in, `task_id` the worker whose
/// log shows it, `ticket_id` its ticket.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Suggestion {
    pub id: String,
    pub at: i64,
    pub title: String,
    pub why: String,
    pub agent_id: String,
    pub task_id: String,
    pub ticket_id: String,
}

/// A bot's facts and its latest changes, newest first, as its last `bot.memory` said.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Memory {
    pub facts: Vec<Fact>,
    pub history: Vec<MemoryEntry>,
}

/// A file in a bot's folder as pocketd last read or wrote it; `revision` is what a write must name as its base.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct BotFile {
    pub bot_id: String,
    pub path: String,
    pub content: String,
    pub revision: String,
}

/// pocketd refused the bot request `request`; `code` is one of the consts above, or empty for a plain refusal.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct BotError {
    pub request: String,
    pub code: String,
    pub message: String,
    pub detail: Value,
}

/// A bot the owner asks pocketd to make; only what they gave is sent.
#[derive(Serialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewBot {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// One sentence on what it does; SOUL.md's first paragraph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github_identity: Option<String>,
    /// The owner read the own-login warning; pocketd refuses own login without it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ack_own_login: bool,
    /// The automation the bot is made from: it becomes the bot's wake.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automation_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
}

/// The fields of a bot a `bot.update` changes; a field left `None` stays.
#[derive(Serialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BotPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Replaces the list whole; `Some(vec![])` is the bot's own harness only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub github_identity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_work: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_at_once: Option<u32>,
    /// Replaces the list whole; `Some(vec![])` wakes the bot on every change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket_quiet: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket_only_found: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tickets: Option<bool>,
    /// Replaces the list whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_wakes: Option<Vec<BotWake>>,
    /// Moves it to this linked host; empty is this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
    /// Replaces the list whole; the first becomes `project`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projects: Option<Vec<String>>,
    /// Rewrites only SOUL.md's first paragraph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_work: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviews: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folders: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow: Option<Vec<String>>,
}

/// Something kept from a bot's chat, as `bot.library` lists it: an image, link, file or pinned message of item
/// `item_id` of home chat `agent_id`. `id` names the entry the next page starts after.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct LibraryEntry {
    pub id: i64,
    /// image, link, file or pin.
    pub kind: String,
    pub title: String,
    pub url: String,
    pub file_id: String,
    pub at: i64,
    pub agent_id: String,
    pub item_id: String,
}

/// A page of a bot's Library, answering the `bot.library` of request `id`.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct LibraryPage {
    pub id: String,
    pub bot_id: String,
    pub entries: Vec<LibraryEntry>,
    pub has_more: bool,
}

/// The owner's reactions on item `item_id` of home chat `agent_id`, and whether it is pinned to the Library.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Mark {
    pub agent_id: String,
    pub item_id: String,
    pub reactions: Vec<String>,
    pub pinned: bool,
}

/// What to check before merging a worker's PR, as `bot.proof` answers; with a `problem` only `pr` is known, if that.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Proof {
    pub id: String,
    pub commit: String,
    pub revision: String,
    pub gate: String,
    pub patches: Vec<ProofFile>,
    pub merged: bool,
    pub bot_id: String,
    pub task_id: String,
    /// Where `gh.pr.merge` merges it.
    pub tree: String,
    /// "missing", "signedOut", "noRemote", "noPR" or "failed".
    pub problem: String,
    pub pr: Option<ProofPr>,
    pub checks: Option<Checks>,
    pub mergeable: String,
    /// Commits its base has and it hasn't.
    pub behind: u32,
    pub diff: Option<crate::delegations::WorkDiff>,
    pub flags: Vec<Flag>,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ProofFile {
    pub filename: String,
    pub previous_filename: String,
    pub patch: String,
    pub status: String,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct ProofPr {
    pub repo: String,
    pub number: u32,
    pub title: String,
    pub url: String,
    pub base: String,
    pub head: String,
}

#[derive(Deserialize, Default, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Checks {
    pub passed: u32,
    pub failed: u32,
    pub pending: u32,
}

/// A red flag before merging: a test the PR skips (`text`), or files outside the bot's folders (`paths`).
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Flag {
    /// "skipped-test" or "outside-folders".
    pub kind: String,
    pub text: String,
    pub paths: Vec<String>,
}

/// Everything bots.v2 keeps on this Mac's pocketd, each list as last sent whole.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Roster {
    pub bots: Vec<BotInfo>,
    pub groups: Vec<Group>,
    pub drafts: Vec<Draft>,
    /// Each bot's skills as its last `bot.skills` said, by bot id.
    pub skills: HashMap<String, Vec<Skill>>,
    /// The memory of each bot asked for, by bot id.
    pub memory: HashMap<String, Memory>,
    /// The activity of each bot asked for, by bot id.
    pub activity: HashMap<String, Arc<[ActivityEntry]>>,
    /// What a review of each bot asked for suggests, newest first, by bot id.
    pub suggestions: HashMap<String, Arc<[Suggestion]>>,
    /// The bot files read or written, by bot id and path.
    pub files: HashMap<(String, String), BotFile>,
    /// Each bot's earlier home chats asked for, by bot id.
    pub history: HashMap<String, History>,
    /// The owner's reactions and pins in each bot's chat, by bot id, as its last `bot.marks` said.
    pub marks: HashMap<String, Vec<Mark>>,
    /// Whether a `bot.list` came yet, so no bots can tell empty from not loaded.
    pub listed: bool,
}

impl Roster {
    pub fn bot(&self, id: &str) -> Option<&BotInfo> {
        self.bots.iter().find(|b| b.id == id)
    }

    /// The folder bot `id` sits in, if any.
    pub fn group_of(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.members.iter().any(|m| m == id))
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Frame {
    id: String,
    bots: Vec<BotInfo>,
    groups: Vec<Group>,
    drafts: Vec<WireDraft>,
    bot_id: String,
    skills: Vec<Skill>,
    facts: Vec<Fact>,
    history: Vec<MemoryEntry>,
    entries: Vec<ActivityEntry>,
    suggestions: Vec<Suggestion>,
    path: String,
    content: String,
    revision: String,
    chats: Vec<BotChat>,
    has_older: bool,
    file_id: String,
    name: String,
    data: String,
    code: String,
    message: String,
    detail: Value,
    turns: u32,
    workers: u32,
    queued: u32,
    marks: Vec<Mark>,
    text: String,
}

/// The event a bots.v2 frame of type `kind` makes, or none when it is no bots.v2 frame.
pub(crate) fn decode(kind: &str, raw: &str) -> Option<Event> {
    if let Some(reply) = tasks::decode(kind, raw) {
        return Some(Event::BotTasks(reply));
    }
    if !matches!(
        kind,
        "bot.list"
            | "group.list"
            | "draft.list"
            | "bot.skills"
            | "bot.memory"
            | "bot.activity"
            | "bot.file"
            | "bot.timeline"
            | "bot.attachment"
            | "bots.stopped"
            | "bot.marks"
            | "bot.proof"
            | "bot.library"
            | "bot.notice"
            | "ack"
            | "error"
    ) {
        return None;
    }
    if kind == "bot.proof" {
        return serde_json::from_str(raw).ok().map(Event::BotProof);
    }
    if kind == "bot.library" {
        return serde_json::from_str(raw).ok().map(Event::BotLibrary);
    }
    let f: Frame = serde_json::from_str(raw).ok()?;
    match kind {
        "bot.list" => Some(Event::BotList(f.bots.into_iter().map(BotInfo::with_ticket_defaults).collect())),
        "group.list" => Some(Event::GroupList(f.groups)),
        "draft.list" => Some(Event::DraftList(f.drafts.into_iter().map(Draft::from).collect())),
        "bot.skills" => Some(Event::BotSkills { bot: f.bot_id, skills: f.skills }),
        "bot.memory" => Some(Event::BotMemory { bot: f.bot_id, memory: Memory { facts: f.facts, history: f.history } }),
        "bot.activity" => Some(Event::BotActivity { bot: f.bot_id, entries: f.entries, suggestions: f.suggestions }),
        "bot.file" => Some(Event::BotFile { request: f.id, file: BotFile { bot_id: f.bot_id, path: f.path, content: f.content, revision: f.revision } }),
        "bot.timeline" => Some(Event::BotTimeline { bot: f.bot_id, chats: f.chats, has_older: f.has_older }),
        "bot.attachment" => {
            use base64::Engine as _;
            let data = base64::engine::general_purpose::STANDARD.decode(f.data.as_bytes()).ok()?;
            Some(Event::BotAttachment { bot: f.bot_id, file_id: f.file_id, name: f.name, data })
        }
        "bot.marks" => Some(Event::BotMarks { bot: f.bot_id, marks: f.marks }),
        "bot.notice" => Some(Event::BotNotice { bot: f.bot_id, text: f.text }),
        "bots.stopped" => Some(Event::BotsStopped { request: f.id, turns: f.turns, workers: f.workers, queued: f.queued }),
        "ack" if f.id.starts_with(BOT) => Some(Event::BotDone(f.id)),
        "error" if f.id.starts_with(BOT) || CODES.contains(&f.code.as_str()) => {
            Some(Event::BotError(BotError { request: f.id, code: f.code, message: f.message, detail: f.detail }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Summary};

    fn decoded(raw: &str) -> Option<Event> {
        let kind = serde_json::from_str::<serde_json::Value>(raw).unwrap()["type"].as_str().unwrap().to_string();
        decode(&kind, raw)
    }

    #[test]
    fn a_bot_list_becomes_the_bots_with_what_a_bot_left_out_empty() {
        let Some(Event::BotList(bots)) = decoded(golden_text!("server/bot_list.json")) else { panic!("no bots") };
        assert_eq!(bots.len(), 2);
        assert_eq!((bots[0].id.as_str(), bots[0].name.as_str(), bots[0].terminal_id.as_str(), bots[0].paused), ("bot-1", "Tech Lead", "t1", true));
        assert_eq!((bots[1].project.as_str(), bots[1].access.as_str(), bots[1].avatar.as_str()), ("", "ask", ""));
        let Some(Event::BotList(bots)) = decoded(
            r#"{"type":"bot.list","bots":[{"id":"bot-3","name":"SEO watcher","access":"ask","avatar":"🔎","firstRun":true,"connectors":["linear"],"createdAt":3}]}"#,
        ) else {
            panic!("no bots")
        };
        assert_eq!((bots[0].avatar.as_str(), bots[0].first_run, bots[0].connectors.as_slice()), ("🔎", true, ["linear".to_string()].as_slice()));
    }

    #[test]
    fn a_group_list_becomes_the_folders_with_their_members() {
        let Some(Event::GroupList(groups)) = decoded(golden_text!("server/group_list.json")) else { panic!("no groups") };
        assert_eq!((groups[0].id.as_str(), groups[0].members.as_slice()), ("team-a1b2c3", ["bot-1".to_string(), "bot-2".to_string()].as_slice()));
        assert_eq!((groups[1].name.as_str(), groups[1].members.len()), ("Scouts", 0));
        let roster = Roster { groups, ..Default::default() };
        assert_eq!(roster.group_of("bot-2").map(|g| g.name.as_str()), Some("Crew"));
        assert!(roster.group_of("bot-9").is_none());
    }

    #[test]
    fn a_bot_says_whether_it_may_file_tickets_and_a_patch_sends_only_that() {
        let Some(Event::BotList(bots)) = decoded(r#"{"type":"bot.list","bots":[{"id":"b","name":"B","access":"ask","createdAt":1,"tickets":true}]}"#) else {
            panic!("no bots")
        };
        assert!(bots[0].tickets);
        let patch = BotPatch { tickets: Some(false), ..Default::default() };
        assert_eq!(serde_json::to_value(&patch).unwrap(), serde_json::json!({"tickets": false}));
    }

    #[test]
    fn a_bot_list_carries_where_its_tickets_land_and_which_ticket_changes_stay_quiet() {
        let Some(Event::BotList(bots)) = decoded(
            r#"{"type":"bot.list","bots":[{"id":"bot-3","name":"CI Watch","access":"ask","createdAt":3,"codeWork":"queued","openAtOnce":5,"ticketQuiet":["closed"],"ticketOnlyFound":true}]}"#,
        ) else {
            panic!("no bots")
        };
        assert_eq!((bots[0].code_work.as_str(), bots[0].open_at_once, bots[0].ticket_quiet.as_slice()), ("queued", 5, ["closed".to_string()].as_slice()));
        assert!(bots[0].ticket_only_found);
    }

    #[test]
    fn a_bots_harness_decodes_and_a_switch_is_sent_as_the_golden_does() {
        let Some(Event::BotList(bots)) = decoded(golden_text!("server/bot_list_harness.json")) else { panic!("no bots") };
        assert_eq!((bots[0].harness(), bots[0].workers.clone()), ("codex", vec!["codex".to_string(), "claude".to_string()]));
        assert_eq!(BotInfo::default().harness(), "claude");
        let patch = BotPatch { agent: Some("codex".into()), workers: Some(bots[0].workers.clone()), ..Default::default() };
        assert_eq!(serde_json::to_value(patch).unwrap(), golden!("client/bot_update_harness.json")["patch"]);
    }

    #[test]
    fn a_bots_hand_off_rules_decode_from_the_list_and_a_patch_sends_them_as_the_golden_does() {
        let Some(Event::BotList(bots)) = decoded(include_str!("../../../../pocketd/internal/proto/testdata/golden/server/bot_list.json")) else {
            panic!("no bots")
        };
        let rules = vec![BotWake { from: "bot-2".into(), about: "a test that fails after a bump".into(), answer_within_hours: 24, enabled: true }];
        assert_eq!(bots[0].bot_wakes, rules);
        let patch = BotPatch { bot_wakes: Some(rules), ..Default::default() };
        let want: serde_json::Value =
            serde_json::from_str(include_str!("../../../../pocketd/internal/proto/testdata/golden/client/bot_update_bot_wakes.json")).unwrap();
        assert_eq!(serde_json::to_value(&patch).unwrap(), want["patch"]);
    }

    #[test]
    fn a_bot_from_a_pocketd_before_tickets_files_into_to_do_three_at_once() {
        let Some(Event::BotList(bots)) = decoded(r#"{"type":"bot.list","bots":[{"id":"bot-1","name":"Scout"}]}"#) else { panic!("no bots") };
        assert_eq!((bots[0].code_work.as_str(), bots[0].open_at_once), ("todo", 3));
    }

    #[test]
    fn a_patch_sends_an_empty_quiet_list_but_leaves_out_one_it_does_not_change() {
        let wake_on_all = BotPatch { ticket_quiet: Some(vec![]), ..Default::default() };
        assert_eq!(serde_json::to_value(&wake_on_all).unwrap(), serde_json::json!({"ticketQuiet": []}));
        let found = BotPatch { ticket_only_found: Some(true), ..Default::default() };
        let want: serde_json::Value =
            serde_json::from_str(include_str!("../../../../pocketd/internal/proto/testdata/golden/client/bot_update_ticket_only_found.json")).unwrap();
        assert_eq!(serde_json::to_value(&found).unwrap(), want["patch"]);
        let landing = BotPatch { code_work: Some("queued".into()), open_at_once: Some(4), ..Default::default() };
        assert_eq!(serde_json::to_value(&landing).unwrap(), serde_json::json!({"codeWork": "queued", "openAtOnce": 4}));
    }

    #[test]
    fn drafts_skills_and_a_file_each_decode_to_their_event() {
        let Some(Event::DraftList(drafts)) = decoded(
            r#"{"type":"draft.list","drafts":[{"id":"drf_1","kind":"bot","proposerBotId":"bot-1","status":"accepted","why":"a launch needs a writer","bot":{"name":"Copywriter"},"result":{"botIds":["bot-7"]},"createdAt":1,"expiresAt":2}]}"#,
        ) else {
            panic!("no drafts")
        };
        assert_eq!((drafts[0].bot_id.as_str(), drafts[0].kind.as_str(), drafts[0].body["name"].as_str()), ("bot-1", "bot", Some("Copywriter")));
        assert_eq!((drafts[0].why.as_str(), drafts[0].result.bot_ids.as_slice()), ("a launch needs a writer", ["bot-7".to_string()].as_slice()));
        let Some(Event::BotSkills { bot, skills }) =
            decoded(r#"{"type":"bot.skills","botId":"bot-1","skills":[{"name":"deploy","sha":"ab","approved":true}]}"#)
        else {
            panic!("no skills")
        };
        assert_eq!((bot.as_str(), skills[0].approved), ("bot-1", true));
        let Some(Event::BotFile { request, file }) =
            decoded(r##"{"type":"bot.file","id":"botreq-3","botId":"bot-1","path":"SOUL.md","content":"# Soul","revision":"r2"}"##)
        else {
            panic!("no file")
        };
        assert_eq!((request.as_str(), file.path.as_str(), file.revision.as_str()), ("botreq-3", "SOUL.md", "r2"));
    }

    #[test]
    fn a_bot_memory_carries_its_facts_and_which_changes_can_be_undone() {
        let Some(Event::BotMemory { bot, memory }) = decoded(golden_text!("server/bot_memory.json")) else { panic!("no memory") };
        assert_eq!((bot.as_str(), memory.facts.len()), ("bot-1", 3));
        assert_eq!((memory.facts[0].state.as_str(), memory.facts[0].source.label.as_str()), ("new", "run Dec 1 9:00"));
        let undoable: Vec<bool> = memory.history.iter().map(|e| e.undoable).collect();
        assert_eq!(undoable, [true, true, false]);
    }

    #[test]
    fn a_fact_carries_its_project_and_one_of_every_project_has_none() {
        let Some(Event::BotMemory { memory, .. }) = decoded(golden_text!("server/bot_memory.json")) else { panic!("no memory") };
        assert_eq!((memory.facts[0].project.as_str(), memory.facts[2].project.as_str()), ("", "p1"));
    }

    #[test]
    fn a_memory_draft_carries_its_text_quote_and_the_fact_it_replaces() {
        let Some(Event::DraftList(drafts)) = decoded(golden_text!("server/draft_list.json")) else { panic!("no drafts") };
        let d = drafts.iter().find(|d| d.kind == "memory").expect("a memory draft");
        let said = |k: &str| d.body[k].as_str().unwrap_or_default().to_string();
        assert_eq!(
            (said("text"), said("project"), said("previous"), said("quote")),
            ("Indent with two spaces".into(), "p1".into(), "Indent with tabs".into(), "no, always indent with two spaces".into())
        );
        assert_eq!((d.bot_id.as_str(), d.status.as_str()), ("bot-1", "open"));
    }

    #[test]
    fn a_tidy_up_is_one_history_entry_naming_its_merges_and_archived_lines() {
        let Some(Event::BotMemory { memory, .. }) = decoded(golden_text!("server/bot_memory_tidied.json")) else { panic!("no memory") };
        let tidy = &memory.history[0];
        assert_eq!((tidy.change.as_str(), tidy.actor.as_str(), tidy.fact_id.as_str(), tidy.undoable), ("tidied", "tidy", "", true));
        assert_eq!(tidy.text, "Tidied 2 lines: 1 merged, 1 moved to archive");
        assert_eq!(tidy.merged.len(), 1);
        assert_eq!(tidy.merged[0].from.len(), 2);
        assert_eq!(tidy.merged[0].into, "Never merge, even when CI is green; ask first");
        assert_eq!(tidy.archived, ["CI uses Node 18"]);
    }

    #[test]
    fn a_bots_activity_carries_each_entry_with_what_its_kind_needs() {
        let Some(Event::BotActivity { bot, entries, suggestions }) = decoded(golden_text!("server/bot_activity.json")) else { panic!("no activity") };
        assert!(suggestions.is_empty());
        assert_eq!((bot.as_str(), entries.len()), ("bot-1", 6));
        let kinds: Vec<&str> = entries.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["memory", "run", "ticket", "handoff", "run", "ticket"]);
        assert_eq!((entries[0].undo.as_str(), entries[0].detail.as_str()), ("mch-3", "run Dec 1 9:00"));
        assert_eq!((entries[1].trigger.as_str(), entries[1].agent_id.as_str(), entries[1].ended_at), ("ticket", "a1", 5));
        assert_eq!((entries[2].ticket_id.as_str(), entries[2].number, entries[2].status.as_str()), ("t-42", 42, "idle"));
        assert_eq!(entries[4].automation_id, "auto-1");
        assert_eq!(entries[5].closed_why, "closed");
    }

    #[test]
    fn a_bot_on_a_host_says_where_its_home_chat_is_and_why_its_host_cant_be_reached() {
        let Some(Event::BotList(bots)) = decoded(golden_text!("server/bot_list_host.json")) else { panic!("no bots") };
        assert_eq!((bots[0].home_agent_id.as_str(), bots[0].terminal_id.as_str()), ("devbox/a9", ""));
        assert!(!bots[0].host.is_empty());
        assert!(bots.iter().any(|b| b.host_error == "Couldn't reach devbox"));
    }

    #[test]
    fn a_bot_list_carries_its_pin_job_and_work_under_way() {
        let Some(Event::BotList(bots)) = decoded(
            r#"{"type":"bot.list","bots":[{"id":"b","name":"B","pinned":true,"pinnedAt":7,"job":"Reviews PRs.","running":2,"needs":"Wants to run the migration"}]}"#,
        ) else {
            panic!("no bots")
        };
        let b = &bots[0];
        assert_eq!((b.pinned, b.pinned_at, b.job.as_str(), b.running, b.needs.as_str()), (true, 7, "Reviews PRs.", 2, "Wants to run the migration"));
    }

    #[test]
    fn a_bot_of_the_design_carries_its_projects_new_work_folders_and_rules_and_an_older_one_asks() {
        let Some(Event::BotList(bots)) = decoded(golden_text!("server/bot_list_design.json")) else { panic!("no bots") };
        let b = &bots[0];
        assert_eq!(b.projects, ["/Users/me/dev/zoes", "/Users/me/dev/site", "/Users/me/dev/docs"]);
        assert_eq!((b.new_work.as_str(), b.folders.as_slice(), b.allow.len()), ("now", ["apps/web/**".to_string()].as_slice(), 2));
        let Some(Event::BotList(bots)) = decoded(golden_text!("server/bot_list.json")) else { panic!("no bots") };
        assert_eq!(bots[0].new_work, "ask");
    }

    #[test]
    fn a_library_page_carries_its_entries_and_whether_more_follow() {
        let Some(Event::BotLibrary(p)) = decoded(golden_text!("server/bot_library.json")) else { panic!("no library") };
        assert_eq!((p.id.as_str(), p.bot_id.as_str(), p.has_more), ("lb", "bot-1", true));
        let kinds: Vec<_> = p.entries.iter().map(|e| (e.id, e.kind.as_str())).collect();
        assert_eq!(kinds, [(9, "pin"), (8, "link"), (7, "image")]);
        assert_eq!((p.entries[1].url.as_str(), p.entries[2].file_id.as_str()), ("https://example.com/rankings", "f4k2"));
        let Some(Event::BotLibrary(p)) = decoded(golden_text!("server/bot_library_empty.json")) else { panic!("no library") };
        assert!(p.entries.is_empty() && !p.has_more);
    }

    #[test]
    fn a_proof_carries_its_pr_checks_and_flags_and_a_problem_alone() {
        let Some(Event::BotProof(p)) = decoded(golden_text!("server/bot_proof.json")) else { panic!("no proof") };
        assert_eq!((p.task_id.as_str(), p.tree.as_str(), p.behind), ("task1", "/w/fix", 2));
        assert_eq!(p.pr.as_ref().map(|pr| (pr.number, pr.base.as_str())), Some((809, "main")));
        assert_eq!(p.checks, Some(Checks { passed: 11, failed: 1, pending: 0 }));
        assert_eq!(p.flags.iter().map(|f| f.kind.as_str()).collect::<Vec<_>>(), ["skipped-test", "outside-folders"]);
        assert!(!p.flags[1].paths.is_empty());
        let Some(Event::BotProof(p)) = decoded(golden_text!("server/bot_proof_problem.json")) else { panic!("no proof") };
        assert_eq!((p.problem.as_str(), p.pr), ("noPR", None));
    }

    #[test]
    fn a_notice_names_its_bot() {
        let Some(Event::BotNotice { bot, text }) = decoded(golden_text!("server/bot_notice.json")) else { panic!("no notice") };
        assert_eq!((bot.as_str(), text.as_str()), ("bot-1", "Saved to Scout's settings"));
    }

    #[test]
    fn a_stop_says_what_it_stopped() {
        let Some(Event::BotsStopped { request, turns, workers, queued }) =
            decoded(r#"{"type":"bots.stopped","id":"botreq-1","turns":1,"workers":2,"queued":3}"#)
        else {
            panic!("no stop")
        };
        assert_eq!((request.as_str(), turns, workers, queued), ("botreq-1", 1, 2, 3));
    }

    #[test]
    fn a_bot_list_says_what_of_a_bots_chat_is_unread() {
        let Some(Event::BotList(bots)) = decoded(golden_text!("server/bot_list.json")) else { panic!("no bots") };
        assert!(!bots[0].unread);
        assert_eq!((bots[1].unread, bots[1].unread_agent_id.as_str(), bots[1].unread_item_id.as_str()), (true, "a1", "i4"));
    }

    #[test]
    fn a_bot_timeline_is_its_chats_oldest_first_and_whether_more_came_before() {
        let Some(Event::BotTimeline { bot, chats, has_older }) = decoded(golden_text!("server/bot_timeline.json")) else { panic!("no page") };
        assert_eq!((bot.as_str(), has_older, chats.len()), ("bot-1", true, 2));
        assert_eq!((chats[1].agent_id.as_str(), chats[1].started_at, chats[1].items[0].text.as_str()), ("a2", 5, "hello"));
        let Some(Event::BotTimeline { chats, has_older, .. }) = decoded(golden_text!("server/bot_timeline_empty.json")) else { panic!("no page") };
        assert!(chats.is_empty() && !has_older);
    }

    #[test]
    fn bot_marks_carry_each_items_reactions_and_pin() {
        let Some(Event::BotMarks { bot, marks }) = decoded(golden_text!("server/bot_marks.json")) else { panic!("no marks") };
        assert_eq!(bot, "bot-1");
        let m = Mark { agent_id: "a1".into(), item_id: "i3".into(), reactions: vec!["👍".into(), "🎉".into()], pinned: false };
        assert_eq!(marks[0], m);
        assert!(marks[1].pinned && marks[1].reactions.is_empty());
        let Some(Event::BotMarks { marks, .. }) = decoded(golden_text!("server/bot_marks_empty.json")) else { panic!("no marks") };
        assert!(marks.is_empty());
    }

    #[test]
    fn a_timelines_items_carry_their_reply_files_stop_hand_off_and_report() {
        let Some(Event::BotTimeline { chats, .. }) = decoded(golden_text!("server/bot_timeline_reply.json")) else { panic!("no page") };
        let reply = chats[0].items[0].reply_to.clone().unwrap();
        assert_eq!((reply.agent_id.as_str(), reply.item_id.as_str(), reply.snippet.as_str()), ("a1", "i4", "I'd drop the old sitemap"));
        let Some(Event::BotTimeline { chats, .. }) = decoded(golden_text!("server/bot_timeline_files.json")) else { panic!("no page") };
        let files = &chats[0].items[0].files;
        assert_eq!((files[0].kind.as_str(), files[0].width, files[0].height), ("image", 640, 400));
        assert_eq!((files[1].name.as_str(), files[1].kind.as_str(), files[1].width), ("export.csv", "file", 0));
        assert_eq!(chats[0].items[1].stopped.as_ref().map(|s| s.by.as_str()), Some("owner"));
        let Some(Event::BotTimeline { chats, .. }) = decoded(golden_text!("server/bot_timeline_work.json")) else { panic!("no page") };
        let hand = &chats[0].items[2];
        assert_eq!(
            (hand.to.as_str(), hand.brief.as_str(), hand.state.as_str(), hand.started_at, hand.task_id.as_str()),
            ("bot-2", "Review PR 809", "done", 8, "task2")
        );
        let report = chats[0].items[3].via.clone().unwrap();
        assert_eq!((report.kind.as_str(), report.from.as_str()), ("report", "bot-2"));
        let brief = chats[0].items[4].via.clone().unwrap();
        assert_eq!((brief.kind.as_str(), brief.brief.as_str()), ("handoff", "Check the sitemap"));
    }

    #[test]
    fn an_older_page_goes_in_front_and_a_chat_it_ends_inside_joins_its_rest() {
        let chat = |agent: &str, seqs: &[i64]| BotChat {
            agent_id: agent.into(),
            items: seqs.iter().map(|&seq| crate::Item { id: format!("i{seq}"), seq, ..Default::default() }).collect(),
            ..Default::default()
        };
        let mut h = History::default();
        h.prepend(vec![chat("a2", &[3, 4])], true);
        assert_eq!(h.cursor(), Some(("a2", 3)));
        h.prepend(vec![chat("a1", &[8, 9]), chat("a2", &[1, 2])], false);
        let held: Vec<(&str, Vec<i64>)> = h.chats.iter().map(|c| (c.agent_id.as_str(), c.items.iter().map(|i| i.seq).collect())).collect();
        assert_eq!(held, [("a1", vec![8, 9]), ("a2", vec![1, 2, 3, 4])]);
        assert_eq!((h.has_older, h.generation), (false, 2));
    }

    #[test]
    fn a_bot_attachment_carries_the_files_bytes() {
        let Some(Event::BotAttachment { bot, file_id, name, data }) = decoded(golden_text!("server/bot_attachment.json")) else { panic!("no file") };
        assert_eq!((bot.as_str(), file_id.as_str(), name.as_str(), data.as_slice()), ("bot-1", "F4K2", "report.pdf", b"%PDF-".as_slice()));
    }

    #[test]
    fn a_bots_activity_carries_its_suggestions_with_their_evidence() {
        let Some(Event::BotActivity { suggestions, .. }) = decoded(golden_text!("server/bot_activity_suggestions.json")) else { panic!("no activity") };
        let ids: Vec<&str> = suggestions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["worker:task-5", "ticket:t-7/a7"]);
        let worker = &suggestions[0];
        assert_eq!((worker.at, worker.why.as_str(), worker.task_id.as_str(), worker.agent_id.as_str()), (9, "go test ./... exited 1", "task-5", "a5"));
        assert_eq!(suggestions[1].ticket_id, "t-7");
    }

    #[test]
    fn a_workers_activity_carries_its_bucket_and_pr() {
        let Some(Event::BotActivity { entries, .. }) = decoded(golden_text!("server/bot_activity_work.json")) else { panic!("no activity") };
        let buckets: Vec<&str> = entries.iter().map(|e| e.bucket.as_str()).collect();
        assert_eq!(buckets, ["done", "next", "now"]);
        assert_eq!((entries[0].kind.as_str(), entries[0].state.as_str(), entries[0].agent_id.as_str()), ("worker", "completed", "a2"));
        assert_eq!(entries[0].pr, Some(PrRef { repo: "acme/site".into(), number: 7 }));
        assert_eq!(entries[1].pr, None);
    }

    #[test]
    fn a_workers_entry_lists_the_notes_its_preamble_quoted() {
        let Some(Event::BotActivity { entries, .. }) = decoded(golden_text!("server/bot_activity_work.json")) else { panic!("no activity") };
        let notes = &entries[0].recalled;
        assert_eq!(notes.len(), 1);
        assert_eq!((notes[0].text.as_str(), notes[0].project.as_str(), notes[0].source.label.as_str()), ("Keep the sidebar on the left", "p1", "home chat"));
        assert!(entries[1].recalled.is_empty());
    }

    #[test]
    fn only_replies_to_a_bot_request_or_with_a_bot_code_are_taken() {
        assert!(matches!(decoded(r#"{"type":"ack","id":"botreq-1"}"#), Some(Event::BotDone(id)) if id == "botreq-1"));
        let Some(Event::BotError(e)) = decoded(r#"{"type":"error","id":"botreq-2","code":"stale_file","message":"changed","detail":"r3"}"#) else {
            panic!("no error")
        };
        assert_eq!((e.request.as_str(), e.code.as_str(), e.detail.as_str()), ("botreq-2", STALE_FILE, Some("r3")));
        assert!(matches!(decoded(r#"{"type":"error","id":"x-1","code":"unknown_bot","message":"no"}"#), Some(Event::BotError(_))));
        assert!(decoded(r#"{"type":"ack","id":"board-1"}"#).is_none());
        assert!(decoded(r#"{"type":"error","id":"teamreq-1","message":"no"}"#).is_none());
        assert!(decoded(r#"{"type":"agent.list","agents":[]}"#).is_none());
    }

    #[test]
    fn a_session_names_the_bot_it_runs_for_by_id() {
        let run: Summary = serde_json::from_str(r#"{"id":"a1","bot":{"role":"pm","name":"PM","botId":"bot-1"}}"#).unwrap();
        assert_eq!(run.bot.map(|b| b.bot_id), Some("bot-1".to_string()));
        let older: Summary = serde_json::from_str(r#"{"id":"a2","bot":{"role":"pm","name":"PM"}}"#).unwrap();
        assert_eq!(older.bot.map(|b| b.bot_id), Some(String::new()));
    }

    #[test]
    fn an_automation_names_the_bot_it_runs_as_and_none_from_an_older_pocketd() {
        let base = r#""id":"au1","name":"Weekly SEO report","prompt":"report","provider":"claude","folder":"/w","schedule":{"kind":"webhook"},"enabled":true"#;
        let own: crate::automations::Automation = serde_json::from_str(&format!(r#"{{{base},"botId":"bot-1"}}"#)).unwrap();
        assert_eq!(own.bot_id, "bot-1");
        let older: crate::automations::Automation = serde_json::from_str(&format!("{{{base}}}")).unwrap();
        assert_eq!(older.bot_id, "");
    }

    #[test]
    fn the_roster_finds_a_bot_by_id() {
        let roster = Roster { bots: vec![BotInfo { id: "bot-1".into(), name: "Scout".into(), ..Default::default() }], ..Default::default() };
        assert_eq!(roster.bot("bot-1").map(|b| b.name.as_str()), Some("Scout"));
        assert!(roster.bot("bot-2").is_none());
    }

    #[test]
    fn a_bot_reads_its_kickoff_from_the_wire_and_an_unknown_one_as_none() {
        let of = |k: &str| BotInfo { kickoff: k.into(), ..Default::default() }.kickoff();
        assert_eq!(
            ["starting", "running", "replied", "start_failed", "no_reply", "", "later"].map(of),
            [Kickoff::Starting, Kickoff::Running, Kickoff::Replied, Kickoff::StartFailed, Kickoff::NoReply, Kickoff::None, Kickoff::None]
        );
    }
}
