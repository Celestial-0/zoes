//! The bot panel over plain data: which of a bot's activity is happening now, up next, this week or earlier, how
//! each reads and where a row goes when pressed; what its Library shows and asks pocketd for; and whether the panel
//! shows its home or a worker's log.

use crate::bots::memory::logic::{Scope, scope_label};
use agents::bots::{ActivityEntry, LibraryEntry, LibraryPage, Suggestion};
use ui::StepMark;

/// Below this window width the panel hides; ⌥⌘0 still opens it over the chat.
pub(crate) const FITS_FROM: f32 = 1180.;
/// How many of the Earlier lines show before Show more.
pub(crate) const EARLIER_SHOWN: usize = 3;
const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 1440 * MINUTE_MS;
const WEEK_MS: i64 = 7 * DAY_MS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Now,
    UpNext,
    Done,
}

/// The colour of a row's state word and its dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Working,
    Needs,
    Failed,
    Done,
    Quiet,
}

/// Where a row goes: a ticket on the Board, the session a run or hand-off ran in, or a worker's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Open {
    Ticket(String),
    Chat(String),
    Log(String),
}

/// Where a suggestion's evidence shows best: the failed worker's log, else its ticket, else the session it failed in.
pub(crate) fn evidence(s: &Suggestion) -> Option<Open> {
    [(&s.task_id, Open::Log as fn(String) -> Open), (&s.ticket_id, Open::Ticket), (&s.agent_id, Open::Chat)]
        .into_iter()
        .find(|(id, _)| !id.is_empty())
        .map(|(id, open)| open(id.clone()))
}

/// What Ask bot tells the bot: the failure and where its evidence is, for the bot to take up as it takes any work.
pub(crate) fn ask_text(s: &Suggestion) -> String {
    let mut text = format!("A review of your work found: {}.", s.title);
    if !s.why.is_empty() {
        text += &format!("\nWhat failed: {}", s.why);
    }
    let refs: Vec<String> = [("worker", &s.task_id), ("ticket", &s.ticket_id), ("session", &s.agent_id)]
        .into_iter()
        .filter(|(_, id)| !id.is_empty())
        .map(|(what, id)| format!("{what} {id}"))
        .collect();
    if !refs.is_empty() {
        text += &format!("\nEvidence: {}", refs.join(", "));
    }
    text + "\nLook into it and take the next step."
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub id: String,
    pub title: String,
    pub word: &'static str,
    pub tone: Tone,
    pub open: Option<Open>,
    /// A worker's pull request: `owner/name` and number.
    pub pr: Option<(String, u32)>,
    pub at: i64,
}

pub(crate) fn word(e: &ActivityEntry) -> (&'static str, Tone) {
    match (e.kind.as_str(), e.state.as_str()) {
        ("ticket", "todo") => ("To do", Tone::Quiet),
        ("ticket", "queued") => ("Queued", Tone::Quiet),
        ("ticket", "closed") if e.closed_why == "merged" => ("Merged", Tone::Done),
        ("ticket", "closed") => ("Closed", Tone::Quiet),
        ("ticket", _) => match e.status.as_str() {
            "starting" | "working" => ("Working", Tone::Working),
            "needsYou" | "stopped" => ("Needs you", Tone::Needs),
            "failed" => ("Failed", Tone::Failed),
            "done" => ("Done", Tone::Done),
            _ => ("In review", Tone::Quiet),
        },
        ("run", "working") => ("Working", Tone::Working),
        ("run", "done") => ("Done", Tone::Done),
        ("run", "quiet") => ("Nothing new", Tone::Quiet),
        ("run", "failed") => ("Failed", Tone::Failed),
        ("run", "held") => ("Held", Tone::Quiet),
        ("worker", "queued") => ("Queued", Tone::Quiet),
        ("worker", "starting" | "working") => ("Working", Tone::Working),
        ("worker", "completed") => ("Done", Tone::Done),
        ("worker", "failed") => ("Failed", Tone::Failed),
        ("worker", "cancelled") => ("Stopped", Tone::Quiet),
        ("worker", _) => ("Worker", Tone::Quiet),
        ("handoff", "answered") => ("Answered", Tone::Done),
        ("handoff", "noanswer") => ("No answer", Tone::Quiet),
        ("handoff", _) => ("Handed off", Tone::Quiet),
        _ => ("Memory", Tone::Quiet),
    }
}

/// The section an entry sits in: where pocketd's bucket puts it, else by its kind and state, as an older pocketd's;
/// memory changes sit in none.
pub(crate) fn section(e: &ActivityEntry) -> Option<Section> {
    match e.bucket.as_str() {
        "now" => return Some(Section::Now),
        "next" => return Some(Section::UpNext),
        "done" => return Some(Section::Done),
        _ => {}
    }
    match (e.kind.as_str(), e.state.as_str()) {
        ("memory", _) => None,
        ("ticket", "todo" | "queued") | ("handoff", "sent") => Some(Section::UpNext),
        ("run", "working") | ("worker", "starting" | "working") => Some(Section::Now),
        ("run", "held") | ("worker", "queued") => Some(Section::UpNext),
        ("ticket", "live") if matches!(word(e).1, Tone::Working | Tone::Needs) => Some(Section::Now),
        _ => Some(Section::Done),
    }
}

fn line(e: &ActivityEntry) -> Line {
    let (word, tone) = word(e);
    let open = match e.kind.as_str() {
        "ticket" if !e.ticket_id.is_empty() => Some(Open::Ticket(e.ticket_id.clone())),
        _ if !e.agent_id.is_empty() => Some(Open::Chat(e.agent_id.clone())),
        _ => None,
    };
    let title = if e.title.trim().is_empty() { word.to_string() } else { e.title.clone() };
    Line { id: e.id.clone(), title, word, tone, open, pr: e.pr.as_ref().map(|p| (p.repo.clone(), p.number)), at: e.at }
}

/// The entries of `section`, newest first.
pub(crate) fn lines(entries: &[ActivityEntry], of: Section) -> Vec<Line> {
    let mut picked: Vec<&ActivityEntry> = entries.iter().filter(|e| section(e) == Some(of)).collect();
    picked.sort_by_key(|e| std::cmp::Reverse(e.at));
    picked.into_iter().map(line).collect()
}

/// The done lines of the last seven days, and those before them, each newest first.
pub(crate) fn done_by_week(entries: &[ActivityEntry], now_ms: i64) -> (Vec<Line>, Vec<Line>) {
    lines(entries, Section::Done).into_iter().partition(|l| l.at > now_ms - WEEK_MS)
}

/// How long ago `at` was, in its largest whole unit: "now", "5m", "3h", "2d" or "1w".
pub(crate) fn age(at: i64, now_ms: i64) -> String {
    let ago = (now_ms - at).max(0);
    match ago {
        a if a < MINUTE_MS => "now".into(),
        a if a < 60 * MINUTE_MS => format!("{}m", a / MINUTE_MS),
        a if a < DAY_MS => format!("{}h", a / (60 * MINUTE_MS)),
        a if a < WEEK_MS => format!("{}d", a / DAY_MS),
        a => format!("{}w", a / WEEK_MS),
    }
}

/// A line's mark, as the chat's worker steps draw it; none for work under way, which spins.
pub(crate) fn mark(tone: Tone) -> Option<StepMark> {
    match tone {
        Tone::Working => None,
        Tone::Needs => Some(StepMark::Look),
        Tone::Failed => Some(StepMark::Failed),
        Tone::Done => Some(StepMark::Done),
        Tone::Quiet => Some(StepMark::Next),
    }
}

/// The Library's segmented control: everything, or only its images, links or files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Filter {
    #[default]
    All,
    Images,
    Links,
    Files,
}

impl Filter {
    pub(crate) const ALL: [Filter; 4] = [Filter::All, Filter::Images, Filter::Links, Filter::Files];

    pub(crate) fn wire(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::Images => "images",
            Filter::Links => "links",
            Filter::Files => "files",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Images => "Images",
            Filter::Links => "Links",
            Filter::Files => "Files",
        }
    }
}

/// What the Library asks for: one bot's entries of one filter and search, in one order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Query {
    pub(crate) bot: String,
    pub(crate) filter: Filter,
    pub(crate) search: String,
    pub(crate) oldest_first: bool,
}

impl Query {
    pub(crate) fn order(&self) -> &'static str {
        if self.oldest_first { "oldest" } else { "newest" }
    }
}

/// The Library as pocketd paged it in: the entries of `query` so far, and the request whose page it waits on.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Shelf {
    pub(crate) query: Query,
    pub(crate) entries: Vec<LibraryEntry>,
    pub(crate) more: bool,
    asked: Option<String>,
    /// Whether `entries` answer `query` yet; until then the Library shows the last answer's, or nothing.
    pub(crate) loaded: bool,
}

impl Shelf {
    /// Whether the Library must ask afresh to show `query`: it shows another bot, filter, search or order.
    pub(crate) fn stale(&self, query: &Query) -> bool {
        self.query != *query || (!self.loaded && self.asked.is_none())
    }

    /// Starts over on `query`, waiting on request `asked` for its first page.
    pub(crate) fn restart(&mut self, query: Query, asked: String) {
        if query.bot != self.query.bot {
            self.entries.clear();
        }
        *self = Self { query, entries: std::mem::take(&mut self.entries), more: false, asked: Some(asked), loaded: false };
    }

    /// The entry the next page starts after, while more follow and no page is asked for.
    pub(crate) fn next_after(&self) -> Option<i64> {
        (self.loaded && self.more && self.asked.is_none()).then(|| self.entries.last().map(|e| e.id)).flatten()
    }

    pub(crate) fn asking(&mut self, request: String) {
        self.asked = Some(request);
    }

    /// Takes a page if it answers the request the shelf waits on; an older one, for a query since changed, is dropped.
    pub(crate) fn apply(&mut self, page: &LibraryPage) -> bool {
        if self.asked.as_deref() != Some(page.id.as_str()) {
            return false;
        }
        if self.loaded {
            self.entries.extend(page.entries.iter().cloned());
        } else {
            self.entries = page.entries.clone();
        }
        (self.more, self.asked, self.loaded) = (page.has_more, None, true);
        true
    }

    /// Asks afresh next time the Library shows, as pocketd keeps what the chat adds without saying so.
    pub(crate) fn forget(&mut self) {
        (self.asked, self.loaded) = (None, false);
    }

    /// A refused request lets the next scroll or change ask again.
    pub(crate) fn refused(&mut self, request: &str) -> bool {
        let mine = self.asked.as_deref() == Some(request);
        if mine {
            self.asked = None;
            self.more = false;
            self.loaded = true;
        }
        mine
    }
}

/// Whether the panel shows: the owner's choice, and only where it fits beside the chat unless they opened it there.
pub(crate) fn shows(open: Option<bool>, width: f32) -> bool {
    open.unwrap_or(width >= FITS_FROM)
}

pub(super) fn can_bring(branch: &str, repo: &git::Repo) -> bool {
    repo.branch == branch && repo.base.as_deref().is_some_and(|base| git::github::base_branch(base) != branch)
}

/// A note a worker's preamble quoted, as its log lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Note {
    pub(crate) text: String,
    pub(crate) source: String,
    pub(crate) scope: String,
}

/// The notes the worker of `task` (session `child`) was given, per its entry in the bot's activity; none when the
/// activity has no such entry yet.
pub(crate) fn given_notes(entries: &[ActivityEntry], task: &str, child: &str, scopes: &[Scope]) -> Option<Vec<Note>> {
    let worker = entries.iter().find(|e| e.kind == "worker" && (e.id == format!("worker:{task}") || (!child.is_empty() && e.agent_id == child)))?;
    Some(
        worker
            .recalled
            .iter()
            .map(|r| Note {
                text: r.text.clone(),
                source: if r.source.label.is_empty() { r.source.kind.clone() } else { r.source.label.clone() },
                scope: scope_label(&r.project, scopes),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bring_requires_the_worker_branch_and_a_different_base() {
        let mut repo = git::Repo { branch: "fix/cart".into(), base: Some("origin/main".into()), ..Default::default() };
        assert!(can_bring("fix/cart", &repo));
        assert!(!can_bring("fix/login", &repo));
        repo.base = Some("origin/fix/cart".into());
        assert!(!can_bring("fix/cart", &repo));
        repo.base = None;
        assert!(!can_bring("fix/cart", &repo));
    }

    fn entry(id: &str, kind: &str, state: &str, at: i64) -> ActivityEntry {
        ActivityEntry { id: id.into(), kind: kind.into(), state: state.into(), at, title: id.into(), ..Default::default() }
    }

    #[test]
    fn a_working_run_is_now_a_queued_ticket_up_next_and_a_finished_run_done() {
        let entries = [
            entry("run1", "run", "working", 3),
            entry("t1", "ticket", "queued", 2),
            entry("run0", "run", "done", 1),
            entry("mem", "memory", "", 4),
            entry("h1", "handoff", "sent", 5),
        ];
        let ids = |s| lines(&entries, s).into_iter().map(|l| l.id).collect::<Vec<_>>();
        assert_eq!(ids(Section::Now), ["run1"]);
        assert_eq!(ids(Section::UpNext), ["h1", "t1"]);
        assert_eq!(ids(Section::Done), ["run0"]);
    }

    #[test]
    fn a_live_ticket_that_needs_you_is_now_and_one_in_review_is_done() {
        let needs = ActivityEntry { status: "needsYou".into(), ..entry("t1", "ticket", "live", 1) };
        let review = ActivityEntry { status: "review".into(), ..entry("t2", "ticket", "live", 1) };
        assert_eq!(section(&needs), Some(Section::Now));
        assert_eq!(section(&review), Some(Section::Done));
    }

    #[test]
    fn done_work_splits_into_this_week_and_earlier_and_keeps_it_all() {
        let day = DAY_MS;
        let now = 100 * day;
        let entries: Vec<_> = (0..20).map(|i| entry(&format!("r{i}"), "run", "done", now - i * day - 1)).collect();
        let (week, earlier) = done_by_week(&entries, now);
        assert_eq!(week.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["r0", "r1", "r2", "r3", "r4", "r5", "r6"]);
        assert_eq!((earlier.len(), earlier[0].id.as_str()), (13, "r7"));
    }

    #[test]
    fn an_age_reads_in_its_largest_whole_unit() {
        let now = 1_000 * WEEK_MS;
        let ago = |ms: i64| age(now - ms, now);
        assert_eq!([ago(30_000), ago(5 * MINUTE_MS), ago(3 * 60 * MINUTE_MS), ago(2 * DAY_MS), ago(15 * DAY_MS)], ["now", "5m", "3h", "2d", "2w"]);
        assert_eq!(age(now + 5_000, now), "now");
    }

    #[test]
    fn each_tone_has_the_mark_a_worker_step_of_its_state_has() {
        assert_eq!(mark(Tone::Done), Some(StepMark::Done));
        assert_eq!(mark(Tone::Failed), Some(StepMark::Failed));
        assert_eq!(mark(Tone::Needs), Some(StepMark::Look));
        assert_eq!(mark(Tone::Working), None);
    }

    fn page(id: &str, ids: &[i64], has_more: bool) -> LibraryPage {
        let entries = ids.iter().map(|&i| LibraryEntry { id: i, kind: "link".into(), ..Default::default() }).collect();
        LibraryPage { id: id.into(), bot_id: "b".into(), entries, has_more }
    }

    fn query(bot: &str, filter: Filter, search: &str) -> Query {
        Query { bot: bot.into(), filter, search: search.into(), oldest_first: false }
    }

    #[test]
    fn the_library_pages_in_after_its_last_entry_until_none_follow() {
        let mut shelf = Shelf::default();
        let all = query("b", Filter::All, "");
        assert!(shelf.stale(&all));
        shelf.restart(all.clone(), "r1".into());
        assert_eq!(shelf.next_after(), None);
        assert!(shelf.apply(&page("r1", &[9, 8, 7], true)));
        assert!(!shelf.stale(&all));
        assert_eq!(shelf.next_after(), Some(7));
        shelf.asking("r2".into());
        assert_eq!(shelf.next_after(), None);
        assert!(shelf.apply(&page("r2", &[6], false)));
        assert_eq!(shelf.entries.iter().map(|e| e.id).collect::<Vec<_>>(), [9, 8, 7, 6]);
        assert_eq!(shelf.next_after(), None);
    }

    #[test]
    fn a_page_for_a_search_since_changed_is_dropped_and_a_new_search_starts_over() {
        let mut shelf = Shelf::default();
        shelf.restart(query("b", Filter::All, "rank"), "r1".into());
        let links = query("b", Filter::Links, "rank");
        assert!(shelf.stale(&links));
        shelf.restart(links, "r2".into());
        assert!(!shelf.apply(&page("r1", &[1], false)));
        assert!(shelf.apply(&page("r2", &[2], false)));
        assert_eq!(shelf.entries.iter().map(|e| e.id).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn another_bots_library_never_shows_the_last_ones_entries() {
        let mut shelf = Shelf::default();
        shelf.restart(query("a", Filter::All, ""), "r1".into());
        shelf.apply(&page("r1", &[1], false));
        shelf.restart(query("b", Filter::All, ""), "r2".into());
        assert!(shelf.entries.is_empty());
    }

    #[test]
    fn a_refused_page_stops_paging_without_a_new_query_asking_again() {
        let mut shelf = Shelf::default();
        let all = query("b", Filter::All, "");
        shelf.restart(all.clone(), "r1".into());
        assert!(!shelf.refused("other"));
        assert!(shelf.refused("r1"));
        assert!(!shelf.stale(&all));
        assert_eq!(shelf.next_after(), None);
    }

    #[test]
    fn a_ticket_opens_on_the_board_and_a_run_in_its_chat() {
        let t = ActivityEntry { ticket_id: "tk".into(), ..entry("t", "ticket", "todo", 1) };
        let r = ActivityEntry { agent_id: "a1".into(), ..entry("r", "run", "done", 1) };
        assert_eq!(lines(&[t], Section::UpNext)[0].open, Some(Open::Ticket("tk".into())));
        assert_eq!(lines(&[r], Section::Done)[0].open, Some(Open::Chat("a1".into())));
    }

    #[test]
    fn pocketds_bucket_places_an_entry_and_a_worker_reads_by_its_task_and_carries_its_pr() {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../../pocketd/internal/proto/testdata/golden/server/bot_activity_work.json")).unwrap();
        let entries: Vec<ActivityEntry> = serde_json::from_value(golden["entries"].clone()).unwrap();
        let ids = |s| lines(&entries, s).into_iter().map(|l| (l.id, l.word)).collect::<Vec<_>>();
        assert_eq!(ids(Section::Now), [("handoff:task-2".to_string(), "Handed off")]);
        assert_eq!(ids(Section::UpNext), [("worker:task-4".to_string(), "Queued")]);
        let done = lines(&entries, Section::Done);
        assert_eq!((done[0].word, done[0].pr.clone(), done[0].open.clone()), ("Done", Some(("acme/site".into(), 7)), Some(Open::Chat("a2".into()))));
        let held = entry("r", "run", "held", 1);
        assert_eq!((section(&held), word(&held).0), (Some(Section::UpNext), "Held"));
    }

    #[test]
    fn the_panel_shows_from_1180_points_unless_the_owner_chose() {
        assert!(!shows(None, 1100.));
        assert!(shows(None, 1180.));
        assert!(shows(Some(true), 900.));
        assert!(!shows(Some(false), 1400.));
    }

    fn failed_worker() -> Suggestion {
        Suggestion {
            id: "worker:w1".into(),
            at: 5,
            title: "Worker failed: Fix the login".into(),
            why: "go test ./... exited 1".into(),
            agent_id: "s1".into(),
            task_id: "w1".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_suggestion_opens_the_worker_log_first_then_its_ticket_then_its_session() {
        let mut s = failed_worker();
        assert_eq!(evidence(&s), Some(Open::Log("w1".into())));
        s.task_id.clear();
        s.ticket_id = "t1".into();
        assert_eq!(evidence(&s), Some(Open::Ticket("t1".into())));
        s.ticket_id.clear();
        assert_eq!(evidence(&s), Some(Open::Chat("s1".into())));
        s.agent_id.clear();
        assert_eq!(evidence(&s), None);
    }

    #[test]
    fn ask_bot_carries_the_failure_and_its_evidence() {
        assert_eq!(
            ask_text(&failed_worker()),
            "A review of your work found: Worker failed: Fix the login.\nWhat failed: go test ./... exited 1\nEvidence: worker w1, session s1\nLook into it and take the next step."
        );
        let bare = Suggestion { title: "Run failed: Nightly".into(), ..Default::default() };
        assert_eq!(ask_text(&bare), "A review of your work found: Run failed: Nightly.\nLook into it and take the next step.");
    }

    #[test]
    fn a_worker_lists_the_notes_its_preamble_quoted_with_their_source_and_scope() {
        let json = serde_json::json!([
            {"id": "worker:t1", "kind": "worker", "agentId": "w1", "recalled": [
                {"id": "m1", "text": "Keep tabs", "project": "p1", "source": {"kind": "chat", "label": "chat Dec 1"}},
                {"id": "m2", "text": "Ask first", "source": {"kind": "owner"}}
            ]},
            {"id": "worker:t2", "kind": "worker", "agentId": "w2"}
        ]);
        let entries: Vec<ActivityEntry> = serde_json::from_value(json).unwrap();
        let scopes = [Scope { id: "p1".into(), name: "app".into() }];
        let note = |text: &str, source: &str, scope: &str| Note { text: text.into(), source: source.into(), scope: scope.into() };
        assert_eq!(given_notes(&entries, "t1", "w1", &scopes), Some(vec![note("Keep tabs", "chat Dec 1", "app"), note("Ask first", "owner", "All projects")]));
        assert_eq!(given_notes(&entries, "t2", "w2", &scopes), Some(vec![]), "a worker that was given none says so");
        assert_eq!(given_notes(&entries, "t3", "w3", &scopes), None, "a worker the activity doesn't list yet says nothing");
    }
}
