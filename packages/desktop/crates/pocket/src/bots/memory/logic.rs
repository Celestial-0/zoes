//! What the Memory view shows, over plain data: facts by state, their meta line, the actions each row offers, and
//! how a history entry reads.

use crate::automations::logic::clock;
use agents::bots::{Fact, MemoryEntry, Merged};
use chrono::{DateTime, TimeZone};

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Sections<'a> {
    pub(crate) new: Vec<&'a Fact>,
    pub(crate) kept: Vec<&'a Fact>,
    pub(crate) archived: Vec<&'a Fact>,
}

/// New facts newest first, so the latest sits on top; Kept and Archived by their latest change.
pub(crate) fn sections(facts: &[Fact]) -> Sections<'_> {
    let of = |state: &str| facts.iter().filter(|f| f.state == state).collect::<Vec<_>>();
    let (mut new, mut kept, mut archived) = (of("new"), of("kept"), of("archived"));
    new.sort_by_key(|f| std::cmp::Reverse(f.created_at));
    kept.sort_by_key(|f| std::cmp::Reverse(f.changed_at));
    archived.sort_by_key(|f| std::cmp::Reverse(f.changed_at));
    Sections { new, kept, archived }
}

fn day<Tz: TimeZone>(ms: i64, tz: &Tz) -> chrono::NaiveDate {
    DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(tz).date_naive()
}

fn date<Tz: TimeZone>(ms: i64, tz: &Tz) -> String {
    day(ms, tz).format("%b %-d").to_string()
}

/// After the source chip: a New fact from today by its time, any other by its date.
pub(crate) fn when<Tz: TimeZone>(f: &Fact, now: i64, tz: &Tz) -> String {
    if f.state == "new" && day(f.created_at, tz) == day(now, tz) {
        return clock(f.created_at, tz);
    }
    date(if f.state == "new" { f.created_at } else { f.changed_at }, tz)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Keep,
    Archive,
    Edit,
    Forget,
}

impl Action {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Action::Keep => "Keep",
            Action::Archive => "Archive",
            Action::Edit => "Edit…",
            Action::Forget => "Forget",
        }
    }
}

/// A New row's buttons, or a Kept or Archived row's ⋯ menu.
pub(crate) fn actions(state: &str) -> &'static [Action] {
    match state {
        "new" => &[Action::Keep, Action::Archive],
        "kept" => &[Action::Edit, Action::Archive, Action::Forget],
        _ => &[Action::Keep, Action::Forget],
    }
}

/// The change as a line; a fact archived or forgotten is marked "−".
pub(crate) fn entry_title(e: &MemoryEntry) -> String {
    match e.change.as_str() {
        "kept" => format!("Kept \u{201c}{}\u{201d}", e.text),
        "archived" | "forgotten" => format!("\u{2212} {}", e.text),
        _ => e.text.clone(),
    }
}

/// A tidy-up's merge as two lines: the lines it took in joined by " + ", then what they became.
pub(crate) fn merge_lines(m: &Merged) -> (String, String) {
    (m.from.join(" + "), format!("\u{2192} {}", m.into))
}

/// The note under a tidy-up's lists, counting its lines as its title does.
pub(crate) fn tidy_undo_note(e: &MemoryEntry) -> String {
    format!("One Undo puts all {} lines back as they were.", e.merged.len() + e.archived.len())
}

/// Who changed it and when: "CI Watch · run Dec 1 9:00 · Dec 1 09:00", "You archived · Nov 30 18:20".
pub(crate) fn entry_meta<Tz: TimeZone>(e: &MemoryEntry, bot: &str, facts: &[Fact], tz: &Tz) -> String {
    let at = format!("{} {}", date(e.at, tz), clock(e.at, tz));
    if e.actor == "tidy" {
        return format!("Tidy-up · {at}");
    }
    if e.actor == "bot" {
        let source = facts.iter().find(|f| f.id == e.fact_id).map(|f| f.source.label.as_str()).filter(|l| !l.is_empty());
        return match source {
            Some(s) => format!("{bot} · {s} · {at}"),
            None => format!("{bot} · {at}"),
        };
    }
    let who = match e.change.as_str() {
        "archived" => "You archived",
        "forgotten" => "You forgot",
        "edited" => "You edited",
        _ => "You",
    };
    format!("{who} · {at}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use agents::bots::FactSource;
    use chrono::FixedOffset;

    fn tz() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn at(d: u32, h: u32) -> i64 {
        tz().with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap().timestamp_millis()
    }

    fn fact(id: &str, state: &str, created_at: i64, changed_at: i64) -> Fact {
        Fact {
            id: id.into(),
            text: format!("fact {id}"),
            state: state.into(),
            source: FactSource { kind: "run".into(), label: "run Dec 1 9:00".into() },
            created_at,
            changed_at,
        }
    }

    fn entry(change: &str, actor: &str) -> MemoryEntry {
        MemoryEntry {
            id: "e1".into(),
            fact_id: "a".into(),
            change: change.into(),
            actor: actor.into(),
            text: "Never merge".into(),
            at: at(1, 9),
            undoable: true,
            ..Default::default()
        }
    }

    #[test]
    fn facts_group_by_state_with_the_newest_new_one_on_top() {
        let facts = [fact("a", "new", 1, 9), fact("b", "kept", 2, 3), fact("c", "new", 5, 5), fact("d", "kept", 1, 8), fact("e", "archived", 1, 1)];
        let s = sections(&facts);
        let ids = |v: &[&Fact]| v.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        assert_eq!(
            (ids(&s.new), ids(&s.kept), ids(&s.archived)),
            (vec!["c".to_string(), "a".into()], vec!["d".to_string(), "b".into()], vec!["e".to_string()])
        );
    }

    #[test]
    fn a_new_fact_from_today_shows_its_time_and_any_other_its_date() {
        let now = at(2, 12);
        assert_eq!(when(&fact("a", "new", at(2, 9), at(2, 9)), now, &tz()), "09:00");
        assert_eq!(when(&fact("a", "new", at(1, 9), at(1, 9)), now, &tz()), "Dec 1");
        assert_eq!(when(&fact("a", "kept", at(2, 9), at(2, 10)), now, &tz()), "Dec 2");
    }

    #[test]
    fn a_new_row_keeps_or_archives_and_a_kept_one_edits_archives_or_forgets() {
        assert_eq!(actions("new"), [Action::Keep, Action::Archive]);
        assert_eq!(actions("kept"), [Action::Edit, Action::Archive, Action::Forget]);
        assert_eq!(actions("archived"), [Action::Keep, Action::Forget]);
    }

    #[test]
    fn a_merge_reads_as_the_lines_taken_in_then_the_line_they_became() {
        let m = Merged {
            from: vec!["Never merge without asking".into(), "Don't merge even when CI is green".into()],
            into: "Never merge, even when CI is green; ask first".into(),
        };
        assert_eq!(
            merge_lines(&m),
            (
                "Never merge without asking + Don't merge even when CI is green".to_string(),
                "\u{2192} Never merge, even when CI is green; ask first".to_string()
            )
        );
    }

    #[test]
    fn a_tidy_ups_undo_note_counts_its_merges_and_archived_lines() {
        let tidy = MemoryEntry { merged: vec![Merged::default(); 3], archived: vec![String::new(); 9], ..Default::default() };
        assert_eq!(tidy_undo_note(&tidy), "One Undo puts all 12 lines back as they were.");
    }

    #[test]
    fn a_history_entry_marks_removals_and_says_who_changed_it() {
        let facts = [fact("a", "kept", 1, 2)];
        assert_eq!(entry_title(&entry("archived", "owner")), "\u{2212} Never merge");
        assert_eq!(entry_title(&entry("kept", "owner")), "Kept \u{201c}Never merge\u{201d}");
        assert_eq!(entry_meta(&entry("archived", "owner"), "CI Watch", &facts, &tz()), "You archived · Dec 1 09:00");
        assert_eq!(entry_meta(&entry("added", "bot"), "CI Watch", &facts, &tz()), "CI Watch · run Dec 1 9:00 · Dec 1 09:00");
        assert_eq!(entry_meta(&entry("added", "bot"), "CI Watch", &[], &tz()), "CI Watch · Dec 1 09:00");
        assert_eq!(entry_meta(&entry("tidied", "tidy"), "CI Watch", &facts, &tz()), "Tidy-up · Dec 1 09:00");
    }
}
