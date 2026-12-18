//! The Task Inbox (bot.tasks.v1): a row per worker a bot delegated, each task's detail, activity and comments, and the
//! owner's comments on their way. Holds only what pocketd sent for the requests still current.

use crate::Outbox;
use crate::bots::BotError;
use crate::delegations::{Delegation, WorkStep};
use serde::Deserialize;
use std::collections::HashMap;

pub(crate) const CAP: &str = "bot.tasks.v1";
/// How many rows, events or comments a page asks for.
pub const PAGE: u32 = 50;
/// pocketd's code for a task the bot no longer has.
const GONE: &str = "not_found";
const UNSENT: &str = "Not sent";

#[derive(Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum TaskGroup {
    #[default]
    Needs,
    Working,
    Todo,
    Done,
    Failed,
    Stopped,
}

impl TaskGroup {
    pub const ORDER: [TaskGroup; 6] = [Self::Needs, Self::Working, Self::Todo, Self::Done, Self::Failed, Self::Stopped];

    pub fn wire(self) -> &'static str {
        match self {
            Self::Needs => "needs",
            Self::Working => "working",
            Self::Todo => "todo",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Needs => "Needs you",
            Self::Working => "Working",
            Self::Todo => "To do",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct TaskCounts {
    pub needs: u32,
    pub working: u32,
    pub todo: u32,
    pub done: u32,
    pub failed: u32,
    pub stopped: u32,
}

impl TaskCounts {
    pub fn get(&self, group: TaskGroup) -> u32 {
        match group {
            TaskGroup::Needs => self.needs,
            TaskGroup::Working => self.working,
            TaskGroup::Todo => self.todo,
            TaskGroup::Done => self.done,
            TaskGroup::Failed => self.failed,
            TaskGroup::Stopped => self.stopped,
        }
    }

    pub fn total(&self) -> u32 {
        TaskGroup::ORDER.iter().map(|g| self.get(*g)).sum()
    }
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TaskRow {
    pub task_id: String,
    pub title: String,
    pub group: TaskGroup,
    /// Unix ms.
    pub created_at: i64,
    pub preview: String,
    /// Unix ms; 0 when pocketd gave none.
    pub updated_at: i64,
    pub agent: String,
    pub branch: String,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TaskDetail {
    pub delegation: Delegation,
    pub brief: String,
    /// Every step of the worker's latest task list, unlike the delegation's last five.
    pub steps: Vec<WorkStep>,
    pub comment_count: u32,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TaskEvent {
    pub id: String,
    /// Unix ms.
    pub time: i64,
    /// created, queued, started, step, tool, question, permission, answer, comment, done, failed or stopped.
    pub kind: String,
    pub title: String,
    pub text: String,
    pub file: String,
    pub result: String,
    pub request_id: String,
}

impl TaskEvent {
    pub fn in_progress(&self) -> bool {
        matches!(self.result.as_str(), "open" | "running")
    }
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct TaskComment {
    pub id: String,
    /// "owner" or "bot".
    pub author_kind: String,
    pub author_id: String,
    pub text: String,
    /// Unix ms.
    pub created_at: i64,
}

/// A bot.tasks.v1 reply, or pocketd's word that something a client may show changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    List {
        request: String,
        bot: String,
        counts: TaskCounts,
        rows: Vec<TaskRow>,
        cursor: Option<String>,
    },
    Detail {
        request: String,
        bot: String,
        task: String,
        detail: Box<TaskDetail>,
    },
    Activity {
        request: String,
        bot: String,
        task: String,
        events: Vec<TaskEvent>,
        cursor: Option<String>,
    },
    Comments {
        request: String,
        bot: String,
        task: String,
        comments: Vec<TaskComment>,
        cursor: Option<String>,
    },
    Comment {
        request: String,
        bot: String,
        task: String,
        comment: TaskComment,
    },
    /// `task` is empty for a change to the whole bot; `sections` empty for all of them.
    Changed {
        bot: String,
        task: String,
        sections: Vec<String>,
    },
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Frame {
    id: String,
    bot_id: String,
    task_id: String,
    counts: TaskCounts,
    rows: Vec<TaskRow>,
    cursor: Option<String>,
    events: Vec<TaskEvent>,
    comments: Vec<TaskComment>,
    comment: TaskComment,
    sections: Vec<String>,
    #[serde(flatten)]
    detail: TaskDetail,
}

pub(crate) fn decode(kind: &str, raw: &str) -> Option<Reply> {
    if !matches!(kind, "bot.tasks.list" | "bot.task.detail" | "bot.task.activity" | "bot.task.comments" | "bot.task.comment" | "bot.tasks.changed") {
        return None;
    }
    let f: Frame = serde_json::from_str(raw).ok()?;
    let cursor = f.cursor.filter(|c| !c.is_empty());
    let (request, bot, task) = (f.id, f.bot_id, f.task_id);
    Some(match kind {
        "bot.tasks.list" => Reply::List { request, bot, counts: f.counts, rows: f.rows, cursor },
        "bot.task.detail" => Reply::Detail { request, bot, task, detail: Box::new(f.detail) },
        "bot.task.activity" => Reply::Activity { request, bot, task, events: f.events, cursor },
        "bot.task.comments" => Reply::Comments { request, bot, task, comments: f.comments, cursor },
        "bot.task.comment" => Reply::Comment { request, bot, task, comment: f.comment },
        _ => Reply::Changed { bot, task, sections: f.sections },
    })
}

/// One bot's inbox as far as it was read.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct BotTasks {
    /// None until read; its `needs` is the Chat badge.
    pub counts: Option<TaskCounts>,
    /// None for All tasks.
    pub filter: Option<TaskGroup>,
    /// In pocketd's order: by group, then newest first.
    pub rows: Vec<TaskRow>,
    /// The first page for `filter` came.
    pub listed: bool,
    /// Some while more rows can be read.
    pub cursor: Option<String>,
    /// The task whose detail is kept up to date.
    pub selected: Option<String>,
    pub tasks: HashMap<String, TaskState>,
    /// The last read of the list failed: what is shown may be old.
    pub stale: bool,
}

/// What of a task can be read on its own, and fail on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Detail,
    Activity,
    Comments,
}

/// One task as far as it was read.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct TaskState {
    pub detail: Option<TaskDetail>,
    /// Newest first.
    pub events: Vec<TaskEvent>,
    pub events_cursor: Option<String>,
    /// Newest first.
    pub comments: Vec<TaskComment>,
    pub comments_cursor: Option<String>,
    /// The owner's comments not saved yet, oldest first.
    pub outgoing: Vec<Outgoing>,
    /// pocketd no longer has the task.
    pub gone: bool,
    /// The sections whose last read failed, as when the host holding the task can't be reached: what they show may be old.
    pub failed: Vec<Section>,
}

impl TaskState {
    pub fn stale(&self) -> bool {
        !self.failed.is_empty()
    }

    fn read(&mut self, s: Section) {
        self.failed.retain(|f| *f != s);
    }
}

/// An owner's comment on its way; pocketd saves one per id however often it is sent.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Outgoing {
    pub id: String,
    pub text: String,
    /// Why it wasn't saved; None while it is sending.
    pub failed: Option<String>,
}

/// What a request in flight asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ask {
    Counts(String),
    List(String, Option<TaskGroup>),
    /// The page after the list read by request `base`.
    More {
        bot: String,
        filter: Option<TaskGroup>,
        base: u64,
    },
    Task {
        bot: String,
        task: String,
        section: Section,
        older: bool,
    },
    Comment {
        bot: String,
        task: String,
        comment: String,
    },
}

impl Ask {
    fn bot(&self) -> &str {
        match self {
            Ask::Counts(bot) | Ask::List(bot, _) | Ask::More { bot, .. } | Ask::Task { bot, .. } | Ask::Comment { bot, .. } => bot,
        }
    }

    fn task(&self) -> &str {
        match self {
            Ask::Task { task, .. } | Ask::Comment { task, .. } => task,
            _ => "",
        }
    }
}

/// What a reply fills, to tell an older reply from a newer one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Slot {
    Counts,
    Rows,
    Task(Section),
}

/// Every bot's inbox read so far, and which one pocketd keeps this client told of.
#[derive(Default, Debug)]
pub struct Tasks {
    pub bots: HashMap<String, BotTasks>,
    /// The bot on screen; pocketd's changes to others are ignored.
    pub watching: Option<String>,
    /// Whether its rows are on screen, or only its counts.
    rows_watched: bool,
    /// Each request in flight, by id, with the order it was sent in.
    sent: HashMap<String, (u64, Ask)>,
    last: u64,
    /// The request each slot shows the answer of, by bot and task ("" for the bot's own).
    shown: HashMap<(String, String, Slot), u64>,
    /// What to read again at the next `refresh`.
    due: Vec<Ask>,
}

impl Tasks {
    pub fn needs(&self, bot: &str) -> Option<u32> {
        self.bots.get(bot)?.counts.map(|c| c.needs)
    }

    /// Reads bot `bot`'s counts, for its Chat badge, and keeps them current.
    pub fn watch(&mut self, o: &Outbox, bot: &str) {
        (self.watching, self.rows_watched) = (Some(bot.into()), false);
        self.send(o, Ask::Counts(bot.into()));
    }

    /// Reads the first page of bot `bot`'s tasks in `filter` and keeps it current; a new filter starts the list over.
    pub fn open(&mut self, o: &Outbox, bot: &str, filter: Option<TaskGroup>) {
        (self.watching, self.rows_watched) = (Some(bot.into()), true);
        let b = self.bots.entry(bot.into()).or_default();
        if b.filter != filter {
            if filter.is_some_and(|g| !b.rows.iter().any(|r| Some(&r.task_id) == b.selected.as_ref() && r.group == g)) {
                b.selected = None;
            }
            *b = BotTasks { filter, counts: b.counts, selected: b.selected.take(), tasks: std::mem::take(&mut b.tasks), ..Default::default() };
        }
        self.send(o, Ask::List(bot.into(), filter));
    }

    /// Reads the next page of rows, unless there is none or it is on its way.
    pub fn more(&mut self, o: &Outbox, bot: &str) {
        let Some(b) = self.bots.get(bot).filter(|b| b.cursor.is_some()) else { return };
        let base = self.shown_of(bot, "", Slot::Rows);
        self.send_once(o, Ask::More { bot: bot.into(), filter: b.filter, base });
    }

    pub fn clear_selection(&mut self, bot: &str) {
        if let Some(b) = self.bots.get_mut(bot) {
            b.selected = None;
        }
    }

    /// Reads task `task`'s detail and newest activity and comments, and keeps them current.
    pub fn select(&mut self, o: &Outbox, bot: &str, task: &str) {
        self.bots.entry(bot.into()).or_default().selected = Some(task.into());
        for section in [Section::Detail, Section::Activity, Section::Comments] {
            self.send(o, Ask::Task { bot: bot.into(), task: task.into(), section, older: false });
        }
    }

    pub fn older_activity(&mut self, o: &Outbox, bot: &str, task: &str) {
        if self.task(bot, task).is_some_and(|t| t.events_cursor.is_some()) {
            self.send_once(o, Ask::Task { bot: bot.into(), task: task.into(), section: Section::Activity, older: true });
        }
    }

    pub fn older_comments(&mut self, o: &Outbox, bot: &str, task: &str) {
        if self.task(bot, task).is_some_and(|t| t.comments_cursor.is_some()) {
            self.send_once(o, Ask::Task { bot: bot.into(), task: task.into(), section: Section::Comments, older: true });
        }
    }

    /// Posts the owner's comment under a new id, which it returns; none for blank text.
    pub fn post(&mut self, o: &Outbox, bot: &str, task: &str, text: &str) -> Option<String> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let id = crate::ids::comment_id();
        self.task_mut(bot, task).outgoing.push(Outgoing { id: id.clone(), text: text.into(), failed: None });
        self.send(o, Ask::Comment { bot: bot.into(), task: task.into(), comment: id.clone() });
        Some(id)
    }

    /// Sends a comment that failed again, under the same id.
    pub fn retry(&mut self, o: &Outbox, bot: &str, task: &str, comment: &str) {
        let Some(c) = self.task_mut(bot, task).outgoing.iter_mut().find(|c| c.id == comment && c.failed.is_some()) else { return };
        c.failed = None;
        self.send(o, Ask::Comment { bot: bot.into(), task: task.into(), comment: comment.into() });
    }

    /// Drops a comment that failed, giving back its text.
    pub fn discard(&mut self, bot: &str, task: &str, comment: &str) -> Option<String> {
        let out = &mut self.task_mut(bot, task).outgoing;
        let i = out.iter().position(|c| c.id == comment && c.failed.is_some())?;
        Some(out.remove(i).text)
    }

    /// Stops keeping any bot current.
    pub fn leave(&mut self, o: &Outbox) {
        if let Some(bot) = self.watching.take() {
            o.bot_tasks_unwatch(&bot);
        }
        self.due.clear();
    }

    /// Sends what changes or a reconnect left to read again of the bot on screen: a read of another would make pocketd
    /// watch that one instead.
    pub fn refresh(&mut self, o: &Outbox) {
        if let Some(bot) = self.watching.clone().filter(|_| self.rows_watched)
            && let Some(b) = self.bots.get(&bot)
            && b.listed
            && !b.stale
            && b.cursor.is_some()
            && b.selected.as_ref().is_some_and(|id| !b.rows.iter().any(|r| r.task_id == *id) && !b.tasks.get(id).is_some_and(|t| t.gone))
        {
            self.more(o, &bot);
        }
        for ask in std::mem::take(&mut self.due) {
            if self.watching.as_deref() == Some(ask.bot()) {
                self.send(o, ask);
            }
        }
    }

    /// The link came back: pocketd forgot what this client watched and what it was sent.
    pub fn reconnected(&mut self) {
        self.sent.clear();
        for c in self.bots.values_mut().flat_map(|b| b.tasks.values_mut()).flat_map(|t| t.outgoing.iter_mut()) {
            c.failed.get_or_insert_with(|| UNSENT.into());
        }
        if let Some(bot) = self.watching.clone() {
            self.due_all(&bot, "", &[]);
        }
    }

    /// Takes a refusal of one of its requests; false when the request was none of them.
    pub fn refused(&mut self, e: &BotError) -> bool {
        let Some((seq, ask)) = self.sent.remove(&e.request) else { return false };
        let newer = |slot| seq > self.shown_of(ask.bot(), ask.task(), slot);
        let (rows, counts) = (newer(Slot::Rows), newer(Slot::Counts));
        let section = match &ask {
            Ask::Task { section, .. } => Some((*section, newer(Slot::Task(*section)))),
            _ => None,
        };
        let b = self.bots.entry(ask.bot().into()).or_default();
        match ask {
            Ask::Counts(_) => b.stale |= counts,
            Ask::List(..) | Ask::More { .. } => b.stale |= rows,
            Ask::Comment { task, comment, .. } => {
                let message = if e.message.is_empty() { UNSENT.into() } else { e.message.clone() };
                if let Some(c) = b.tasks.entry(task).or_default().outgoing.iter_mut().find(|c| c.id == comment) {
                    c.failed = Some(message);
                }
            }
            Ask::Task { task, .. } => {
                let t = b.tasks.entry(task).or_default();
                t.gone |= e.code == GONE;
                if let Some((s, true)) = section
                    && !t.failed.contains(&s)
                {
                    t.failed.push(s);
                }
            }
        }
        true
    }

    pub fn apply(&mut self, r: Reply) {
        match r {
            Reply::Changed { bot, task, sections } => {
                if self.watching.as_deref() == Some(bot.as_str()) {
                    self.due_all(&bot, &task, &sections);
                }
            }
            Reply::Comment { request, bot, task, comment } => {
                self.sent.remove(&request);
                let t = self.task_mut(&bot, &task);
                t.outgoing.retain(|c| c.id != comment.id);
                merge(&mut t.comments, &mut None, vec![comment], None, true);
            }
            Reply::List { request, bot, counts, rows, cursor } => {
                let Some((seq, ask)) = self.answered(&request, &bot, "") else { return };
                let fresh = self.newer(&bot, "", Slot::Counts, seq);
                let b = self.bots.entry(bot.clone()).or_default();
                if fresh {
                    b.counts = Some(counts);
                }
                match ask {
                    Ask::List(_, filter) if self.bots[&bot].filter == filter && self.newer(&bot, "", Slot::Rows, seq) => {
                        let b = self.bots.get_mut(&bot).expect("listed bot");
                        (b.rows, b.cursor, b.listed, b.stale) = (rows, cursor, true, false);
                    }
                    Ask::More { filter, base, .. } if self.bots[&bot].filter == filter && self.shown_of(&bot, "", Slot::Rows) == base => {
                        let b = self.bots.get_mut(&bot).expect("listed bot");
                        let fresh: Vec<_> = rows.into_iter().filter(|r| !b.rows.iter().any(|x| x.task_id == r.task_id)).collect();
                        b.rows.extend(fresh);
                        b.cursor = cursor;
                    }
                    _ => {}
                }
            }
            Reply::Detail { request, bot, task, detail } => {
                let Some((seq, _)) = self.answered(&request, &bot, &task) else { return };
                if self.newer(&bot, &task, Slot::Task(Section::Detail), seq) {
                    let t = self.task_mut(&bot, &task);
                    (t.detail, t.gone) = (Some(*detail), false);
                    t.read(Section::Detail);
                }
            }
            Reply::Activity { request, bot, task, events, cursor } => {
                let Some((seq, Ask::Task { older, .. })) = self.answered(&request, &bot, &task) else { return };
                if older || self.newer(&bot, &task, Slot::Task(Section::Activity), seq) {
                    let t = self.task_mut(&bot, &task);
                    if !older && cursor.is_none() {
                        t.events = events;
                        t.events_cursor = None;
                    } else {
                        merge(&mut t.events, &mut t.events_cursor, events, cursor, older);
                    }
                    if t.events.iter().any(|e| matches!(e.kind.as_str(), "started" | "done" | "stopped" | "failed")) {
                        t.events.retain(|e| e.kind != "queued");
                    }
                    t.read(Section::Activity);
                }
            }
            Reply::Comments { request, bot, task, comments, cursor } => {
                let Some((seq, Ask::Task { older, .. })) = self.answered(&request, &bot, &task) else { return };
                if older || self.newer(&bot, &task, Slot::Task(Section::Comments), seq) {
                    let t = self.task_mut(&bot, &task);
                    t.outgoing.retain(|c| !comments.iter().any(|x| x.id == c.id));
                    merge(&mut t.comments, &mut t.comments_cursor, comments, cursor, older);
                    t.read(Section::Comments);
                }
            }
        }
    }

    /// The request `request` answered, if it is in flight and asked of this bot and task.
    fn answered(&mut self, request: &str, bot: &str, task: &str) -> Option<(u64, Ask)> {
        let (_, ask) = self.sent.get(request)?;
        if ask.bot() != bot || ask.task() != task {
            return None;
        }
        self.sent.remove(request)
    }

    fn shown_of(&self, bot: &str, task: &str, slot: Slot) -> u64 {
        self.shown.get(&(bot.into(), task.into(), slot)).copied().unwrap_or_default()
    }

    /// Whether request `seq` came after what `slot` shows; it shows it from now on if so.
    fn newer(&mut self, bot: &str, task: &str, slot: Slot, seq: u64) -> bool {
        let shown = self.shown.entry((bot.into(), task.into(), slot)).or_default();
        let newer = seq > *shown;
        if newer {
            *shown = seq;
        }
        newer
    }

    fn task(&self, bot: &str, task: &str) -> Option<&TaskState> {
        self.bots.get(bot)?.tasks.get(task)
    }

    fn task_mut(&mut self, bot: &str, task: &str) -> &mut TaskState {
        self.bots.entry(bot.into()).or_default().tasks.entry(task.into()).or_default()
    }

    /// Notes what a change to `task` of `bot` (the whole bot for "") makes worth reading again: its counts only while
    /// only they are on screen.
    fn due_all(&mut self, bot: &str, task: &str, sections: &[String]) {
        let has = |s: &str| sections.is_empty() || sections.iter().any(|x| x == s);
        let mut due = Vec::new();
        if !self.rows_watched {
            due.push(Ask::Counts(bot.into()));
        } else {
            let b = self.bots.entry(bot.into()).or_default();
            if has("list") {
                due.push(Ask::List(bot.into(), b.filter));
            }
            if let Some(t) = b.selected.clone().filter(|t| task.is_empty() || t == task) {
                for (name, section) in [("detail", Section::Detail), ("activity", Section::Activity), ("comments", Section::Comments)] {
                    if has(name) {
                        due.push(Ask::Task { bot: bot.into(), task: t.clone(), section, older: false });
                    }
                }
            }
        }
        for ask in due {
            if !self.due.contains(&ask) {
                self.due.push(ask);
            }
        }
    }

    fn send_once(&mut self, o: &Outbox, ask: Ask) {
        if !self.sent.values().any(|(_, a)| *a == ask) {
            self.send(o, ask);
        }
    }

    fn send(&mut self, o: &Outbox, ask: Ask) {
        let b = self.bots.entry(ask.bot().into()).or_default();
        let task = |t: &str| b.tasks.get(t);
        let id = match &ask {
            Ask::Counts(bot) => o.bot_tasks_list(bot, None, None, true),
            Ask::List(bot, filter) => o.bot_tasks_list(bot, *filter, None, false),
            Ask::More { bot, filter, .. } => o.bot_tasks_list(bot, *filter, b.cursor.as_deref(), false),
            Ask::Task { bot, task: t, section: Section::Detail, .. } => o.bot_task_detail(bot, t),
            Ask::Task { bot, task: t, section: Section::Activity, older } => {
                o.bot_task_activity(bot, t, task(t).and_then(|s| s.events_cursor.as_deref()).filter(|_| *older))
            }
            Ask::Task { bot, task: t, section: Section::Comments, older } => {
                o.bot_task_comments(bot, t, task(t).and_then(|s| s.comments_cursor.as_deref()).filter(|_| *older))
            }
            Ask::Comment { bot, task: t, comment } => {
                let Some(c) = task(t).and_then(|s| s.outgoing.iter().find(|c| c.id == *comment)) else { return };
                o.bot_task_comment(bot, t, comment, &c.text)
            }
        };
        self.last += 1;
        self.sent.insert(id, (self.last, ask));
    }
}

trait Keyed {
    fn key(&self) -> (i64, &str);
}

impl Keyed for TaskEvent {
    fn key(&self) -> (i64, &str) {
        (self.time, &self.id)
    }
}

impl Keyed for TaskComment {
    fn key(&self) -> (i64, &str) {
        (self.created_at, &self.id)
    }
}

/// Takes a page into a newest-first list by id. A newest page that leaves a gap before what was held starts the list
/// over; one that overlaps it keeps the older pages and their cursor, unless it reaches as far back as they do.
fn merge<T: Keyed>(have: &mut Vec<T>, cursor: &mut Option<String>, page: Vec<T>, next: Option<String>, older: bool) {
    let gap = next.is_some() && page.last().zip(have.first()).is_some_and(|(oldest, newest)| oldest.key() > newest.key());
    if have.is_empty() || gap {
        (*have, *cursor) = (page, next);
    } else {
        if older || page.last().zip(have.last()).is_some_and(|(oldest, held)| oldest.key() <= held.key()) {
            *cursor = next;
        }
        have.retain(|x| !page.iter().any(|p| p.key().1 == x.key().1));
        have.extend(page);
    }
    have.sort_by(|a, b| b.key().cmp(&a.key()));
}

#[cfg(test)]
mod task_inbox {
    /// pocketd's golden frame `$name`, read from a file one folder below the crate's `src`.
    macro_rules! golden {
        ($name:literal) => {
            include_str!(concat!("../../../../../pocketd/internal/proto/testdata/golden/", $name))
        };
    }

    use super::*;
    use crate::Outbox;
    use serde_json::{Value, json};
    use std::sync::mpsc::{Receiver, channel};

    fn outbox() -> (Outbox, Receiver<Value>) {
        let (tx, rx) = channel();
        (Outbox(tx), rx)
    }

    fn reply(raw: Value) -> Reply {
        decode(raw["type"].as_str().unwrap(), &raw.to_string()).unwrap()
    }

    fn row(id: &str, group: &str) -> Value {
        json!({"taskId": id, "title": id, "group": group, "createdAt": 1, "preview": ""})
    }

    fn list(id: &Value, rows: Vec<Value>, needs: u32, cursor: Option<&str>) -> Reply {
        reply(json!({"type": "bot.tasks.list", "id": id, "botId": "bot-1", "counts": {"needs": needs, "working": 1}, "rows": rows, "cursor": cursor}))
    }

    fn event(id: &str, time: i64) -> Value {
        json!({"id": id, "time": time, "kind": "step", "title": id})
    }

    fn activity(id: &Value, events: Vec<Value>, cursor: Option<&str>) -> Reply {
        reply(json!({"type": "bot.task.activity", "id": id, "botId": "bot-1", "taskId": "t1", "events": events, "cursor": cursor}))
    }

    /// The first frame of type `kind` sent, dropping all the others sent.
    fn sent(rx: &Receiver<Value>, kind: &str) -> Value {
        rx.try_iter().collect::<Vec<_>>().into_iter().find(|m| m["type"] == kind).unwrap()
    }

    fn ids(t: &Tasks) -> Vec<&str> {
        t.bots["bot-1"].tasks["t1"].events.iter().map(|e| e.id.as_str()).collect()
    }

    fn error(request: &Value, code: &str) -> BotError {
        BotError { request: request.as_str().unwrap().into(), code: code.into(), message: String::new(), detail: Value::Null }
    }

    #[test]
    fn a_reply_frame_carries_its_request_bot_task_and_cursor() {
        let r = reply(
            json!({"type": "bot.task.comments", "id": "botreq-1", "botId": "b", "taskId": "t", "comments": [{"id": "c1", "authorKind": "bot", "text": "hi", "createdAt": 5}], "cursor": ""}),
        );
        let Reply::Comments { request, bot, task, comments, cursor } = r else { panic!("not comments") };
        assert_eq!((request.as_str(), bot.as_str(), task.as_str(), comments[0].author_kind.as_str(), cursor), ("botreq-1", "b", "t", "bot", None));
        let detail = reply(
            json!({"type": "bot.task.detail", "id": "r", "botId": "b", "taskId": "t", "delegation": {"taskId": "t", "status": "working"}, "brief": "Fix it", "steps": [{"text": "a", "state": "done"}], "commentCount": 2}),
        );
        let Reply::Detail { detail, .. } = detail else { panic!("not detail") };
        assert_eq!((detail.delegation.task_id.as_str(), detail.brief.as_str(), detail.steps.len(), detail.comment_count), ("t", "Fix it", 1, 2));
        assert_eq!(reply(json!({"type": "bot.tasks.changed", "botId": "b"})), Reply::Changed { bot: "b".into(), task: String::new(), sections: vec![] });
        assert!(decode("bot.list", "{}").is_none());
    }

    #[test]
    fn a_count_only_read_sets_the_badge_without_touching_loaded_rows() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.open(&o, "bot-1", None);
        let first = rx.try_recv().unwrap();
        t.apply(list(&first["id"], vec![row("a", "needs")], 1, None));
        t.watch(&o, "bot-1");
        let count = rx.try_recv().unwrap();
        assert_eq!((count["countOnly"].clone(), count.get("limit")), (json!(true), None));
        t.apply(list(&count["id"], vec![], 3, None));
        assert_eq!((t.needs("bot-1"), t.bots["bot-1"].rows.len()), (Some(3), 1));
    }

    #[test]
    fn a_reply_to_a_superseded_filter_is_ignored_and_a_new_filter_starts_over() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.open(&o, "bot-1", None);
        let all = rx.try_recv().unwrap();
        t.open(&o, "bot-1", Some(TaskGroup::Done));
        let done = rx.try_recv().unwrap();
        assert_eq!((all.get("group"), done["group"].clone(), done["limit"].clone()), (None, json!("done"), json!(PAGE)));
        t.apply(list(&all["id"], vec![row("a", "needs")], 1, None));
        assert!(!t.bots["bot-1"].listed);
        t.apply(list(&done["id"], vec![row("b", "done")], 1, Some("c2")));
        let b = &t.bots["bot-1"];
        assert_eq!((b.rows[0].task_id.as_str(), b.rows[0].group, b.cursor.as_deref()), ("b", TaskGroup::Done, Some("c2")));
    }

    #[test]
    fn a_refresh_loads_back_to_the_selected_row() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.open(&o, "bot-1", None);
        let first = sent(&rx, "bot.tasks.list");
        t.apply(list(&first["id"], vec![row("a", "needs"), row("b", "done")], 1, None));
        t.select(&o, "bot-1", "b");
        t.open(&o, "bot-1", None);
        let again = sent(&rx, "bot.tasks.list");
        t.apply(list(&again["id"], vec![row("c", "needs"), row("a", "needs")], 2, Some("next")));
        t.refresh(&o);
        let more = sent(&rx, "bot.tasks.list");
        assert_eq!(more["cursor"], "next");
        t.apply(list(&more["id"], vec![row("b", "done")], 2, Some("older")));
        t.refresh(&o);
        assert!(rx.try_recv().is_err());
        assert_eq!(t.bots["bot-1"].rows[2].task_id, "b");
    }

    #[test]
    fn more_rows_append_once_and_ask_once() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.open(&o, "bot-1", None);
        let first = rx.try_recv().unwrap();
        t.apply(list(&first["id"], vec![row("a", "needs")], 1, Some("c1")));
        t.more(&o, "bot-1");
        t.more(&o, "bot-1");
        let next = rx.try_recv().unwrap();
        assert!(rx.try_recv().is_err());
        assert_eq!(next["cursor"], json!("c1"));
        t.apply(list(&next["id"], vec![row("a", "needs"), row("b", "done")], 1, None));
        let b = &t.bots["bot-1"];
        assert_eq!((b.rows.iter().map(|r| r.task_id.as_str()).collect::<Vec<_>>(), b.cursor.clone()), (vec!["a", "b"], None));
    }

    #[test]
    fn a_change_to_the_watched_bot_reads_its_list_and_the_selected_tasks_sections_again() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.open(&o, "bot-1", None);
        t.select(&o, "bot-1", "t1");
        rx.try_iter().for_each(drop);
        t.apply(Reply::Changed { bot: "bot-1".into(), task: "t1".into(), sections: vec!["list".into(), "comments".into()] });
        t.apply(Reply::Changed { bot: "bot-1".into(), task: "t1".into(), sections: vec!["comments".into()] });
        t.apply(Reply::Changed { bot: "bot-2".into(), task: String::new(), sections: vec![] });
        t.apply(Reply::Changed { bot: "bot-1".into(), task: "t2".into(), sections: vec!["detail".into()] });
        t.refresh(&o);
        t.refresh(&o);
        let kinds: Vec<_> = rx.try_iter().map(|m| m["type"].as_str().unwrap().to_string()).collect();
        assert_eq!(kinds, ["bot.tasks.list", "bot.task.comments"]);
    }

    #[test]
    fn the_chat_badge_reads_only_counts_when_a_change_comes() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.select(&o, "bot-1", "t1");
        t.watch(&o, "bot-1");
        rx.try_iter().for_each(drop);
        t.apply(Reply::Changed { bot: "bot-1".into(), task: "t1".into(), sections: vec![] });
        t.refresh(&o);
        assert_eq!(rx.try_recv().unwrap()["countOnly"], json!(true));
        assert!(rx.try_recv().is_err());
        t.leave(&o);
        assert_eq!(rx.try_recv().unwrap()["unwatch"], true);
        t.apply(Reply::Changed { bot: "bot-1".into(), task: String::new(), sections: vec![] });
        t.refresh(&o);
        assert!(rx.try_recv().is_err());
        t.watch(&o, "bot-1");
        t.apply(Reply::Changed { bot: "bot-1".into(), task: String::new(), sections: vec![] });
        t.watch(&o, "bot-2");
        rx.try_iter().for_each(drop);
        t.refresh(&o);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn starting_a_worker_removes_the_queue_event_from_the_open_timeline() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.select(&o, "bot-1", "t1");
        let first = sent(&rx, "bot.task.activity");
        let queued = json!({"id":"queue", "time":1, "kind":"queued", "title":"Waiting for you to start it"});
        t.apply(activity(&first["id"], vec![queued, event("created", 1)], None));
        t.select(&o, "bot-1", "t1");
        let next = sent(&rx, "bot.task.activity");
        let started = json!({"id":"start", "time":2, "kind":"started", "title":"Started"});
        t.apply(activity(&next["id"], vec![started, event("created", 1)], None));
        assert_eq!(ids(&t), ["start", "created"]);
    }

    #[test]
    fn a_newer_page_merges_by_id_and_keeps_older_pages_unless_it_leaves_a_gap() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.select(&o, "bot-1", "t1");
        let first = sent(&rx, "bot.task.activity");
        t.apply(activity(&first["id"], vec![event("e3", 3), event("e2", 2)], Some("old")));
        t.older_activity(&o, "bot-1", "t1");
        let older = rx.try_recv().unwrap();
        assert_eq!(older["cursor"], json!("old"));
        t.apply(activity(&older["id"], vec![event("e1", 1)], None));
        t.select(&o, "bot-1", "t1");
        let again = sent(&rx, "bot.task.activity");
        assert_eq!(again.get("cursor"), None);
        t.apply(activity(&again["id"], vec![event("e4", 4), event("e3", 3)], Some("x")));
        assert_eq!(ids(&t), ["e4", "e3", "e2", "e1"]);
        assert_eq!(t.bots["bot-1"].tasks["t1"].events_cursor, None);
        t.select(&o, "bot-1", "t1");
        let far = sent(&rx, "bot.task.activity");
        t.apply(activity(&far["id"], vec![event("e9", 9), event("e8", 8)], Some("c8")));
        assert_eq!((ids(&t), t.bots["bot-1"].tasks["t1"].events_cursor.as_deref()), (vec!["e9", "e8"], Some("c8")));
    }

    #[test]
    fn a_comment_retried_keeps_its_id_and_its_reply_settles_it_once() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        assert_eq!(t.post(&o, "bot-1", "t1", "  "), None);
        let id = t.post(&o, "bot-1", "t1", " Ship it ").unwrap();
        let sent = rx.try_recv().unwrap();
        assert_eq!((sent["type"].clone(), sent["commentId"].clone(), sent["text"].clone()), (json!("bot.task.comment"), json!(id), json!("Ship it")));
        assert!(t.refused(&error(&sent["id"], "internal")));
        assert_eq!(t.bots["bot-1"].tasks["t1"].outgoing[0].failed.as_deref(), Some(UNSENT));
        t.retry(&o, "bot-1", "t1", &id);
        let again = rx.try_recv().unwrap();
        assert_eq!((again["commentId"].clone(), again["id"] != sent["id"]), (json!(id), true));
        let saved = |request: &Value| {
            reply(
                json!({"type": "bot.task.comment", "id": request, "botId": "bot-1", "taskId": "t1", "comment": {"id": id, "authorKind": "owner", "text": "Ship it", "createdAt": 7}}),
            )
        };
        t.apply(saved(&again["id"]));
        t.apply(saved(&sent["id"]));
        let task = &t.bots["bot-1"].tasks["t1"];
        assert_eq!((task.outgoing.len(), task.comments.len()), (0, 1));
    }

    #[test]
    fn a_comment_listed_after_a_reconnect_is_saved_and_a_page_after_a_lone_comment_keeps_its_cursor() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        let id = t.post(&o, "bot-1", "t1", "hi").unwrap();
        let comment = |id: &str, at: i64| json!({"id": id, "authorKind": "owner", "authorId": "owner", "text": "hi", "createdAt": at});
        t.reconnected();
        t.select(&o, "bot-1", "t1");
        let again = sent(&rx, "bot.task.comments");
        t.apply(reply(json!({"type": "bot.task.comment", "id": "botreq-late", "botId": "bot-1", "taskId": "t1", "comment": comment("c-saved", 3)})));
        let raw = json!({"type": "bot.task.comments", "id": again["id"], "botId": "bot-1", "taskId": "t1", "comments": [comment(&id, 5), comment("c-saved", 3), comment("c0", 1)], "cursor": "c0"});
        t.apply(reply(raw));
        let task = &t.bots["bot-1"].tasks["t1"];
        assert_eq!((task.outgoing.len(), task.comments.len(), task.comments_cursor.as_deref()), (0, 3, Some("c0")));
    }

    #[test]
    fn a_reconnect_fails_comments_in_flight_and_reads_the_watched_bot_again() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.open(&o, "bot-1", None);
        t.select(&o, "bot-1", "t1");
        let id = t.post(&o, "bot-1", "t1", "hello").unwrap();
        let list_id = rx.try_recv().unwrap()["id"].clone();
        rx.try_iter().for_each(drop);
        t.reconnected();
        t.apply(list(&list_id, vec![row("a", "needs")], 1, None));
        assert!(!t.bots["bot-1"].listed);
        assert_eq!(t.bots["bot-1"].tasks["t1"].outgoing[0].failed.as_deref(), Some(UNSENT));
        assert_eq!(t.discard("bot-1", "t1", &id).as_deref(), Some("hello"));
        t.refresh(&o);
        let kinds: Vec<_> = rx.try_iter().map(|m| m["type"].as_str().unwrap().to_string()).collect();
        assert_eq!(kinds, ["bot.tasks.list", "bot.task.detail", "bot.task.activity", "bot.task.comments"]);
    }

    #[test]
    fn a_task_read_that_fails_is_stale_and_one_pocketd_lost_is_gone() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.select(&o, "bot-1", "t1");
        let sent: Vec<Value> = rx.try_iter().collect();
        assert!(t.refused(&error(&sent[0]["id"], "unavailable")));
        t.apply(activity(&sent[1]["id"], vec![event("e1", 1)], None));
        let task = &t.bots["bot-1"].tasks["t1"];
        assert_eq!((task.failed.as_slice(), task.gone), ([Section::Detail].as_slice(), false));
        assert!(t.refused(&error(&sent[2]["id"], GONE)));
        assert!(t.bots["bot-1"].tasks["t1"].gone);
        assert!(!t.refused(&error(&json!("botreq-other"), GONE)));
    }

    #[test]
    fn changes_in_flight_never_starve_the_list_and_an_older_reply_never_overwrites_a_newer() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.open(&o, "bot-1", None);
        let first = rx.try_recv().unwrap();
        t.apply(Reply::Changed { bot: "bot-1".into(), task: String::new(), sections: vec!["list".into()] });
        t.refresh(&o);
        let second = rx.try_recv().unwrap();
        t.apply(list(&first["id"], vec![row("a", "needs")], 1, None));
        assert_eq!(t.bots["bot-1"].rows.len(), 1);
        t.apply(Reply::Changed { bot: "bot-1".into(), task: String::new(), sections: vec!["list".into()] });
        t.refresh(&o);
        let third = rx.try_recv().unwrap();
        t.apply(list(&third["id"], vec![row("a", "done"), row("b", "needs")], 1, None));
        t.apply(list(&second["id"], vec![], 0, None));
        assert_eq!((t.bots["bot-1"].rows.len(), t.needs("bot-1")), (2, Some(1)));
    }

    #[test]
    fn a_reply_naming_another_bot_or_task_than_its_request_is_ignored() {
        let (o, rx) = outbox();
        let mut t = Tasks::default();
        t.select(&o, "bot-1", "t1");
        let asked = sent(&rx, "bot.task.activity");
        let wrong = json!({"type": "bot.task.activity", "id": asked["id"], "botId": "bot-1", "taskId": "t2", "events": [event("e1", 1)]});
        t.apply(reply(wrong));
        t.apply(activity(&asked["id"], vec![event("e2", 2)], None));
        assert_eq!(ids(&t), ["e2"]);
        assert!(!t.bots["bot-1"].tasks.contains_key("t2"));
    }

    #[test]
    fn the_server_goldens_decode() {
        let Some(Reply::List { rows, counts, cursor, .. }) = decode("bot.tasks.list", golden!("server/bot_tasks_list.json")) else { panic!("no list") };
        assert_eq!(
            (rows.len(), rows[0].group, rows[0].branch.as_str(), counts.total(), cursor.as_deref()),
            (2, TaskGroup::Needs, "fix-uploads", 10, Some("c2"))
        );
        let Some(Reply::List { rows, counts, .. }) = decode("bot.tasks.list", golden!("server/bot_tasks_list_count.json")) else { panic!("no count") };
        assert_eq!((rows.len(), counts.needs), (0, 1));
        let Some(Reply::Detail { detail, .. }) = decode("bot.task.detail", golden!("server/bot_task_detail.json")) else { panic!("no detail") };
        let ask = detail.delegation.ask.as_ref().map(|a| a.request_id.as_str());
        assert_eq!((detail.steps.len(), detail.delegation.steps.len(), ask, detail.comment_count), (2, 1, Some("r1"), 3));
        let Some(Reply::Activity { events, cursor, .. }) = decode("bot.task.activity", golden!("server/bot_task_activity.json")) else { panic!("no activity") };
        assert_eq!((events[0].request_id.as_str(), events[2].file.as_str(), cursor.as_deref()), ("r1", "src/upload.go", Some("c3")));
        let raw = golden!("server/bot_task_comments.json");
        let frame: crate::event::Frame = serde_json::from_str(raw).unwrap();
        let Some(crate::Event::BotTasks(Reply::Comments { comments, cursor, .. })) = crate::bots::decode(&frame.kind, raw) else { panic!("no comments") };
        assert_eq!((comments[0].author_kind.as_str(), comments.len(), cursor), ("bot", 2, None));
        let Some(Reply::Comment { comment, task, .. }) = decode("bot.task.comment", golden!("server/bot_task_comment.json")) else { panic!("no comment") };
        assert_eq!((comment.id.as_str(), task.as_str()), ("cm-1", "task1"));
        let changed = decode("bot.tasks.changed", golden!("server/bot_tasks_changed.json"));
        assert_eq!(changed, Some(Reply::Changed { bot: "bot-1".into(), task: "task1".into(), sections: vec!["list".into(), "comments".into()] }));
        let all = decode("bot.tasks.changed", golden!("server/bot_tasks_changed_all.json"));
        assert_eq!(all, Some(Reply::Changed { bot: "bot-1".into(), task: String::new(), sections: vec![] }));
    }

    #[test]
    fn groups_show_in_the_inbox_order_with_their_labels() {
        let labels: Vec<_> = TaskGroup::ORDER.iter().map(|g| (g.wire(), g.label())).collect();
        assert_eq!(labels[0], ("needs", "Needs you"));
        assert_eq!(labels[2], ("todo", "To do"));
        let counts = TaskCounts { needs: 2, done: 3, ..Default::default() };
        assert_eq!((counts.get(TaskGroup::Done), counts.total()), (3, 5));
    }
}
