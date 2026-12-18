//! What the Tasks page decides without GPUI: the groups and their order, the list's sections, which task stays
//! selected as the list changes, and how wide each pane is.

use agents::bots::tasks::TaskGroup;
use agents::delegations::{Delegation, WorkStep};
use theme::Token;

/// Linear's status symbol for a group, so each reads apart without colour.
pub(crate) fn icon(g: TaskGroup) -> &'static str {
    match g {
        TaskGroup::Needs => "task-needs",
        TaskGroup::Working => "task-working",
        TaskGroup::Todo => "task-todo",
        TaskGroup::Done => "task-done",
        TaskGroup::Failed => "status-needs",
        TaskGroup::Stopped => "task-stopped",
    }
}

pub(crate) fn color(g: TaskGroup) -> Token {
    match g {
        TaskGroup::Needs => Token::new(0xd64d13ff, 0xfc7840ff),
        TaskGroup::Working => Token::new(0xa86a00ff, 0xf2c94cff),
        TaskGroup::Todo => Token::new(0x858993ff, 0xbec2c8ff),
        TaskGroup::Done => Token::new(0x5e6ad2ff, 0x828bf3ff),
        TaskGroup::Failed => Token::new(0xcd2b31ff, 0xe5484dff),
        TaskGroup::Stopped => Token::fixed(0x95a2b3ff),
    }
}

/// The detail's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    Overview,
    Activity,
    Comments,
}

impl Section {
    pub(crate) const ALL: [Section; 3] = [Section::Overview, Section::Activity, Section::Comments];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Section::Overview => "Overview",
            Section::Activity => "Activity",
            Section::Comments => "Comments",
        }
    }
}

/// One line of the list: a group's heading with its count, or the row at that index of the loaded rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    Heading(TaskGroup),
    Row(usize),
}

/// The list's lines: each group with rows under its heading, in the groups' order, keeping the rows' own order inside
/// a group. Empty groups are left out.
pub(crate) fn lines(groups: &[TaskGroup]) -> Vec<Line> {
    let mut out = Vec::new();
    for g in TaskGroup::ORDER {
        let mut rows = groups.iter().enumerate().filter(|(_, r)| **r == g).map(|(i, _)| Line::Row(i)).peekable();
        if rows.peek().is_some() {
            out.push(Line::Heading(g));
            out.extend(rows);
        }
    }
    out
}

/// The tasks before and after `selected`, in the order the list shows them.
pub(crate) fn neighbours<'a>(shown: &[&'a str], selected: &str) -> (Option<&'a str>, Option<&'a str>) {
    let Some(i) = shown.iter().position(|t| *t == selected) else { return (None, None) };
    (i.checked_sub(1).map(|j| shown[j]), shown.get(i + 1).copied())
}

/// The task to show once the list changed from `before` to `now`. The selection stays unless it `left` the filter, as
/// a decision moves a task out of Needs you, so a task opened from the Chat or on a later page keeps its place. One
/// that left hands over to the row that took its place, else the first; none leaves the empty state.
pub(crate) fn reselect(before: &[&str], now: &[&str], selected: Option<&str>, left: bool) -> Option<String> {
    if let Some(s) = selected.filter(|s| now.contains(s) || !left) {
        return Some(s.to_string());
    }
    let at = selected.and_then(|s| before.iter().position(|t| *t == s));
    let after = at.and_then(|i| before[i + 1..].iter().find(|t| now.contains(t)));
    after.or(now.first()).map(|t| t.to_string())
}

/// The group a task's own record puts it in, for a task the loaded rows don't hold. pocketd's grouping decides the
/// list; this mirrors its rules in their order.
pub(crate) fn group_of(d: &Delegation, asking: bool) -> TaskGroup {
    match d.status.as_str() {
        "completed" => TaskGroup::Done,
        "failed" => TaskGroup::Failed,
        "cancelled" => TaskGroup::Stopped,
        _ if asking || (d.status == "queued" && d.queued_for == "start") => TaskGroup::Needs,
        "queued" => TaskGroup::Todo,
        _ => TaskGroup::Working,
    }
}

/// Below this width the list and the detail take turns, with Back between them.
pub(crate) const NARROW: f32 = 700.;

/// The list's width beside the detail, in a page `width` wide.
pub(crate) fn list_width(width: f32) -> f32 {
    match width {
        w if w <= 880. => 270.,
        w if w <= 1030. => 290.,
        w => (w * 0.29).clamp(300., 376.),
    }
}

/// The detail's padding at that page width, across then down.
pub(crate) fn detail_padding(width: f32) -> (f32, f32) {
    match width {
        w if w <= 880. => (14., 12.),
        w if w <= 1030. => (18., 14.),
        _ => (24., 16.),
    }
}

/// "3 of 5" for a task's checklist; none when only tool activity is known, so no total is made up.
pub(crate) fn progress(steps: &[WorkStep]) -> Option<String> {
    (!steps.is_empty()).then(|| format!("{} of {}", steps.iter().filter(|s| s.state == "done").count(), steps.len()))
}

/// Whether an event shows its detail: as the owner set it, else the newest event and any decision still open.
pub(crate) fn event_open(set: Option<bool>, index: usize, pending: bool) -> bool {
    set.unwrap_or(index == 0 || pending)
}

#[cfg(test)]
mod task_inbox {
    use super::*;

    #[test]
    fn groups_show_in_the_inbox_order_and_empty_ones_are_left_out() {
        use TaskGroup::*;
        let rows = [Done, Needs, Done, Working];
        assert_eq!(lines(&rows), [Line::Heading(Needs), Line::Row(1), Line::Heading(Working), Line::Row(3), Line::Heading(Done), Line::Row(0), Line::Row(2)]);
        assert!(lines(&[]).is_empty());
    }

    #[test]
    fn to_do_working_needs_you_and_done_have_symbols_of_their_own() {
        let icons: std::collections::HashSet<_> = TaskGroup::ORDER.map(icon).into();
        assert_eq!(icons.len(), TaskGroup::ORDER.len());
    }

    #[test]
    fn previous_and_next_stop_at_the_ends_of_the_list() {
        let shown = ["a", "b", "c"];
        assert_eq!(neighbours(&shown, "a"), (None, Some("b")));
        assert_eq!(neighbours(&shown, "b"), (Some("a"), Some("c")));
        assert_eq!(neighbours(&shown, "c"), (Some("b"), None));
        assert_eq!(neighbours(&shown, "gone"), (None, None));
    }

    #[test]
    fn a_decision_keeps_the_task_selected_in_all_tasks() {
        assert_eq!(reselect(&["a", "b", "c"], &["b", "c", "a"], Some("a"), false).as_deref(), Some("a"));
    }

    #[test]
    fn a_task_leaving_a_filtered_list_hands_selection_to_the_next_row() {
        assert_eq!(reselect(&["a", "b", "c"], &["a", "c"], Some("b"), true).as_deref(), Some("c"));
        assert_eq!(reselect(&["a", "b"], &["a"], Some("b"), true).as_deref(), Some("a"), "the last row falls back to the first");
        assert_eq!(reselect(&["a"], &[], Some("a"), true), None, "an emptied filter shows its empty state");
        assert_eq!(reselect(&[], &["x"], None, false).as_deref(), Some("x"));
    }

    #[test]
    fn a_task_beyond_the_first_page_or_opened_from_the_chat_stays_selected_as_the_list_reloads() {
        assert_eq!(reselect(&["a", "b", "older"], &["a", "b"], Some("older"), false).as_deref(), Some("older"));
        assert_eq!(reselect(&[], &["a"], Some("deep"), false).as_deref(), Some("deep"));
    }

    #[test]
    fn a_tasks_own_record_groups_it_as_pocketd_does() {
        let d = |status: &str, queued_for: &str| Delegation { status: status.into(), queued_for: queued_for.into(), ..Default::default() };
        assert_eq!(group_of(&d("completed", ""), false), TaskGroup::Done);
        assert_eq!(group_of(&d("failed", ""), true), TaskGroup::Failed);
        assert_eq!(group_of(&d("cancelled", ""), false), TaskGroup::Stopped);
        assert_eq!(group_of(&d("queued", "start"), false), TaskGroup::Needs);
        assert_eq!(group_of(&d("queued", "slot"), false), TaskGroup::Todo);
        assert_eq!(group_of(&d("working", ""), true), TaskGroup::Needs);
        assert_eq!(group_of(&d("starting", ""), false), TaskGroup::Working);
    }

    #[test]
    fn the_list_narrows_with_the_page_before_it_takes_turns_with_the_detail() {
        assert_eq!(list_width(1400.), 376.);
        assert_eq!(list_width(1100.), 319.);
        assert_eq!(list_width(1000.), 290.);
        assert_eq!(list_width(800.), 270.);
        assert_eq!(detail_padding(1200.), (24., 16.));
        assert_eq!(detail_padding(800.), (14., 12.));
    }

    #[test]
    fn progress_counts_finished_steps_and_says_nothing_without_a_checklist() {
        let s = |t: &str, st: &str| WorkStep { text: t.into(), state: st.into() };
        assert_eq!(progress(&[s("a", "done"), s("b", "cur"), s("c", "todo")]).as_deref(), Some("1 of 3"));
        assert_eq!(progress(&[]), None);
    }

    #[test]
    fn the_newest_event_and_open_decisions_start_expanded_until_the_owner_folds_them() {
        assert!(event_open(None, 0, false));
        assert!(event_open(None, 4, true));
        assert!(!event_open(None, 2, false));
        assert!(!event_open(Some(false), 0, true));
        assert!(event_open(Some(true), 3, false));
    }
}
