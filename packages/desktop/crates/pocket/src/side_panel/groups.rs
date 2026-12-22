use crate::status::Status;
use std::collections::HashSet;

/// The Sessions tab's groups, in the order they show.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Group {
    NeedsYou,
    Working,
    Failed,
    New,
    Done,
}

impl Group {
    const ORDER: [Group; 5] = [Group::NeedsYou, Group::Working, Group::Failed, Group::New, Group::Done];

    pub(crate) fn of(status: Status) -> Group {
        match status {
            Status::NeedsYou => Group::NeedsYou,
            Status::Working => Group::Working,
            Status::Failed => Group::Failed,
            Status::Idle => Group::New,
            Status::Done => Group::Done,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Group::NeedsYou => "Needs you",
            Group::Working => "Working",
            Group::Failed => "Failed",
            Group::New => "New",
            Group::Done => "Done",
        }
    }
}

/// A session's row in the Sessions tab.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Row {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) provider: String,
    /// Its agent's name, which search reads beside the title and branch.
    pub(crate) agent: String,
    pub(crate) status: Status,
    pub(crate) pinned: bool,
    pub(crate) added: usize,
    pub(crate) removed: usize,
    pub(crate) branch: String,
    pub(crate) when: String,
    pub(crate) selected: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Entry {
    Head { group: Group, count: usize, folded: bool },
    Row(Row),
}

/// What a line of the list is, apart from what it says, so the list is laid out again only when its lines change.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Key {
    Head(Group),
    Row(String),
}

impl Entry {
    pub(crate) fn key(&self) -> Key {
        match self {
            Entry::Head { group, .. } => Key::Head(*group),
            Entry::Row(r) => Key::Row(r.id.clone()),
        }
    }
}

fn matches(row: &Row, query: &str) -> bool {
    query.is_empty() || format!("{} {} {}", row.title, row.branch, row.agent).to_lowercase().contains(query)
}

/// `rows` under their groups' heads, pinned first in each: only those `query` matches, and none of a group with none.
/// A folded group shows only its head, unless a query is typed, when it shows its matches still.
pub(crate) fn entries(rows: Vec<Row>, query: &str, folded: &HashSet<Group>) -> Vec<Entry> {
    let query = query.trim().to_lowercase();
    let mut out = Vec::new();
    for group in Group::ORDER {
        let mut members: Vec<&Row> = rows.iter().filter(|r| Group::of(r.status) == group && matches(r, &query)).collect();
        if members.is_empty() {
            continue;
        }
        members.sort_by_key(|r| !r.pinned);
        let folded = folded.contains(&group);
        out.push(Entry::Head { group, count: members.len(), folded });
        if !folded || !query.is_empty() {
            out.extend(members.into_iter().map(|r| Entry::Row(r.clone())));
        }
    }
    out
}

/// How long ago a session moved, as its row says it: "now", "4m", "1h", "Yesterday".
pub(crate) fn when(ms: i64, now: i64) -> String {
    match crate::util::ago(ms, now) {
        a if a == i18n::t("yesterday") => i18n::t("Yesterday").into(),
        a => a,
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Group, Row, entries, when};
    use crate::status::Status;
    use std::collections::HashSet;

    fn row(id: &str, status: Status) -> Row {
        Row {
            id: id.into(),
            title: format!("Fix {id}"),
            provider: "claude".into(),
            agent: "Claude Code".into(),
            status,
            pinned: false,
            added: 0,
            removed: 0,
            branch: format!("fix/{id}"),
            when: String::new(),
            selected: false,
        }
    }

    fn lines(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| match e {
                Entry::Head { group, count, .. } => format!("{}:{count}", group.label()),
                Entry::Row(r) => r.id.clone(),
            })
            .collect()
    }

    fn rows() -> Vec<Row> {
        vec![row("a", Status::Done), row("b", Status::Working), row("c", Status::NeedsYou), row("d", Status::Idle), row("e", Status::Failed)]
    }

    #[test]
    fn groups_come_in_their_fixed_order_and_empty_ones_are_left_out() {
        assert_eq!(lines(&entries(rows(), "", &HashSet::new())), ["Needs you:1", "c", "Working:1", "b", "Failed:1", "e", "New:1", "d", "Done:1", "a"]);
        assert_eq!(lines(&entries(vec![row("a", Status::Done)], "", &HashSet::new())), ["Done:1", "a"]);
    }

    #[test]
    fn an_idle_session_is_new_and_a_failed_one_stays_apart_from_done() {
        assert_eq!([Group::of(Status::Idle), Group::of(Status::Failed), Group::of(Status::Done)], [Group::New, Group::Failed, Group::Done]);
    }

    #[test]
    fn pinned_sessions_lead_their_group_in_their_own_order() {
        let pinned = |id: &str| Row { pinned: true, ..row(id, Status::Working) };
        let list = vec![row("a", Status::Working), pinned("b"), row("c", Status::Working), pinned("d")];
        assert_eq!(lines(&entries(list, "", &HashSet::new())), ["Working:4", "b", "d", "a", "c"]);
    }

    #[test]
    fn search_reads_title_branch_and_agent_and_hides_groups_left_empty() {
        assert_eq!(lines(&entries(rows(), "FIX/B", &HashSet::new())), ["Working:1", "b"]);
        assert_eq!(lines(&entries(rows(), "claude", &HashSet::new())).len(), 10);
        assert!(entries(rows(), "nothing", &HashSet::new()).is_empty());
    }

    #[test]
    fn a_folded_group_keeps_its_head_but_shows_its_matches_while_searching() {
        let folded = HashSet::from([Group::Working]);
        assert_eq!(lines(&entries(rows(), "", &folded))[2..4], ["Working:1", "Failed:1"]);
        assert_eq!(lines(&entries(rows(), "fix b", &folded)), ["Working:1", "b"]);
    }

    #[test]
    fn a_session_from_yesterday_says_so_in_a_capital() {
        let now = 3 * 24 * 60 * 60_000;
        assert_eq!(when(now - 30 * 60 * 60_000, now), "Yesterday");
        assert_eq!(when(now - 4 * 60_000, now), "4m");
    }
}
