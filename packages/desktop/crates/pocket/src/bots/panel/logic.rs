//! The Activity panel over plain data: which of a bot's activity is happening now, up next or done, how each reads,
//! and where a row goes when pressed.

use agents::bots::ActivityEntry;

/// Below this window width the panel hides; ⌥⌘0 still opens it over the chat.
pub(crate) const FITS_FROM: f32 = 1180.;
/// How many done entries the panel lists.
pub(crate) const DONE_SHOWN: usize = 8;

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

/// Where a row goes: a ticket on the Board, or the session a run or hand-off ran in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Open {
    Ticket(String),
    Chat(String),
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
    Line { id: e.id.clone(), title, word, tone, open, pr: e.pr.as_ref().map(|p| (p.repo.clone(), p.number)) }
}

/// The entries of `section`, newest first; Done keeps only the latest few.
pub(crate) fn lines(entries: &[ActivityEntry], of: Section) -> Vec<Line> {
    let mut picked: Vec<&ActivityEntry> = entries.iter().filter(|e| section(e) == Some(of)).collect();
    picked.sort_by_key(|e| std::cmp::Reverse(e.at));
    if of == Section::Done {
        picked.truncate(DONE_SHOWN);
    }
    picked.into_iter().map(line).collect()
}

/// Whether the panel shows: the owner's choice, and only where it fits beside the chat unless they opened it there.
pub(crate) fn shows(open: Option<bool>, width: f32) -> bool {
    open.unwrap_or(width >= FITS_FROM)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn done_lists_only_the_latest_few() {
        let entries: Vec<_> = (0..20).map(|i| entry(&format!("r{i}"), "run", "done", i)).collect();
        let done = lines(&entries, Section::Done);
        assert_eq!(done.len(), DONE_SHOWN);
        assert_eq!(done[0].id, "r19");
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
}
