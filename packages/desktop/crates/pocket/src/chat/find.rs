//! The chat's find bar: what it looks for, where that shows, and which place is current.

use std::ops::Range;
use std::time::{Duration, Instant};

/// How long the current match takes to settle from its pop to its resting shade.
pub(super) const POP: Duration = Duration::from_millis(260);

/// One place the query shows: the row, and the range of the text that row searches.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Hit {
    pub(super) row: usize,
    pub(super) range: Range<usize>,
}

#[derive(Default)]
pub(super) struct Find {
    pub(super) query: String,
    pub(super) hits: Vec<Hit>,
    current: usize,
    /// Folds opened to show a match, shut again when the bar closes.
    pub(super) opened: Vec<String>,
    /// When the current match was first painted: it pops once from then.
    pub(super) landed: Option<Instant>,
    /// Counts each search and step, so what was painted for an older one shows as stale.
    pub(super) version: u64,
}

impl Find {
    /// Looks for `query` in each row's text and makes the first match current.
    pub(super) fn search<S: AsRef<str>>(&mut self, query: &str, texts: impl IntoIterator<Item = (usize, S)>) {
        self.query = query.to_string();
        self.current = 0;
        self.landed = None;
        self.research(0, texts);
    }

    /// Rows are searched in order. Keep the matches before the first changed row,
    /// including their byte offsets, and keep the current ordinal where possible.
    pub(super) fn research<S: AsRef<str>>(&mut self, from: usize, texts: impl IntoIterator<Item = (usize, S)>) {
        self.hits.truncate(self.hits.partition_point(|hit| hit.row < from));
        let needle = self.query.trim();
        for (row, text) in texts {
            self.hits.extend(matches(text.as_ref(), needle).into_iter().map(|range| Hit { row, range }));
        }
        self.current = self.current.min(self.hits.len().saturating_sub(1));
        self.version += 1;
    }

    /// Moves to the next match, or the previous one, wrapping at either end.
    pub(super) fn step(&mut self, down: bool) {
        let n = self.hits.len();
        if n == 0 {
            return;
        }
        self.current = if down { (self.current + 1) % n } else { (self.current + n - 1) % n };
        self.landed = None;
        self.version += 1;
    }

    /// Whether `query` is what was last searched for.
    pub(super) fn holds(&self, query: &str) -> bool {
        self.version > 0 && self.query == query
    }

    pub(super) fn current(&self) -> Option<&Hit> {
        self.hits.get(self.current)
    }

    /// The matches in `row`, each with whether it's the current one.
    pub(super) fn in_row(&self, row: usize) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
        let current = self.current;
        let start = self.hits.partition_point(|h| h.row < row);
        self.hits[start..].iter().take_while(move |h| h.row == row).enumerate().map(move |(i, h)| (h.range.clone(), start + i == current))
    }

    /// "3 of 12", "No results" once something is typed, or nothing.
    pub(super) fn count(&self) -> Option<String> {
        match self.hits.len() {
            _ if self.query.trim().is_empty() => None,
            0 => Some("No results".into()),
            n => Some(format!("{} of {n}", self.current + 1)),
        }
    }

    /// How far the current match's pop has to go, 1 when it starts and 0 once it's over.
    pub(super) fn pop(&self, now: Instant) -> f32 {
        self.landed.map_or(0., |at| 1. - (now.saturating_duration_since(at).as_secs_f32() / POP.as_secs_f32()).min(1.))
    }
}

/// Each place `needle` shows in `hay`, ignoring case, as byte ranges of `hay`.
pub(super) fn matches(hay: &str, needle: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut at = 0;
    if hay.is_ascii() && needle.is_ascii() {
        while let Some(candidate) = hay.as_bytes().get(at..at + needle.len()) {
            if candidate.eq_ignore_ascii_case(needle.as_bytes()) {
                out.push(at..at + needle.len());
                at += needle.len();
            } else {
                at += 1;
            }
        }
        return out;
    }
    while at < hay.len() {
        match starts_with_folded(&hay[at..], needle) {
            Some(len) => {
                out.push(at..at + len);
                at += len;
            }
            None => at += hay[at..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

/// The length of `hay`'s start that reads as `needle` with case ignored, if it does.
fn starts_with_folded(hay: &str, needle: &str) -> Option<usize> {
    let mut chars = hay.char_indices();
    for n in needle.chars() {
        let (_, h) = chars.next()?;
        if !h.to_lowercase().eq(n.to_lowercase()) {
            return None;
        }
    }
    Some(chars.next().map_or(hay.len(), |(i, _)| i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(query: &str, rows: &[&str]) -> Find {
        let mut f = Find::default();
        f.search(query, rows.iter().enumerate().map(|(i, t)| (i, *t)));
        f
    }

    #[test]
    fn a_match_ignores_case_and_reports_where_it_shows() {
        assert_eq!(matches("The Payload and the payload", "payload"), [4..11, 20..27]);
    }

    #[test]
    fn a_match_after_wide_characters_keeps_byte_offsets() {
        assert_eq!(matches("Đã gửi payload", "PAYLOAD"), vec![11..18]);
    }

    #[test]
    fn matches_dont_overlap() {
        assert_eq!(matches("aaaa", "aa"), [0..2, 2..4]);
    }

    #[test]
    fn stepping_wraps_at_either_end() {
        let mut f = find("x", &["x x", "x"]);
        assert_eq!(f.count().as_deref(), Some("1 of 3"));
        f.step(false);
        assert_eq!(f.current(), Some(&Hit { row: 1, range: 0..1 }));
        f.step(true);
        assert_eq!(f.count().as_deref(), Some("1 of 3"));
    }

    #[test]
    fn a_query_found_nowhere_says_so_and_an_empty_one_says_nothing() {
        assert_eq!(find("zzz", &["abc"]).count().as_deref(), Some("No results"));
        assert_eq!(find("  ", &["abc"]).count(), None);
    }

    #[test]
    fn a_row_lists_its_own_matches_and_marks_the_current_one() {
        let mut f = find("a", &["a", "ba a"]);
        f.step(true);
        assert_eq!(f.in_row(1).collect::<Vec<_>>(), [(1..2, true), (3..4, false)]);
    }

    #[test]
    fn looking_again_keeps_the_current_match_while_it_still_exists() {
        let mut f = find("a", &["a a a"]);
        f.step(true);
        f.step(true);
        f.research(0, [(0, "a a")]);
        assert_eq!(f.count().as_deref(), Some("2 of 2"));
    }

    #[test]
    fn editing_inserting_and_removing_rows_keeps_the_same_matches_as_a_full_search() {
        let mut live = find(" k ", &["K K", "empty", "ok", "k"]);
        live.step(false);
        for (from, rows) in [
            (2, vec!["K K", "empty", "ok K", "🦀k"]),
            (4, vec!["K K", "empty", "ok K", "🦀k", "kKK"]),
            (2, vec!["K K", "empty"]),
            (0, vec!["no hits"]),
            (0, vec!["k", "K", "k"]),
        ] {
            let previous = live.current;
            live.research(from, rows.iter().enumerate().skip(from));
            let mut full = find(" k ", &rows);
            full.current = previous.min(full.hits.len().saturating_sub(1));
            assert_eq!(live.hits, full.hits);
            assert_eq!(live.count(), full.count());
            assert_eq!(live.current(), full.current());
            for row in 0..=rows.len() {
                let expected =
                    full.hits.iter().enumerate().filter(|(_, h)| h.row == row).map(|(i, h)| (h.range.clone(), i == full.current)).collect::<Vec<_>>();
                assert_eq!(live.in_row(row).collect::<Vec<_>>(), expected);
            }
        }
    }

    #[test]
    fn the_pop_fades_from_full_to_nothing() {
        let mut f = Find::default();
        let now = Instant::now();
        assert_eq!(f.pop(now), 0.);
        f.landed = Some(now);
        assert_eq!(f.pop(now), 1.);
        assert_eq!(f.pop(now + POP), 0.);
    }

    #[test]
    fn the_same_query_is_held_after_a_step_and_another_one_isnt() {
        let mut f = Find::default();
        assert!(!f.holds(""));
        f.search("ab", [(0, "ab ab")]);
        f.step(true);
        assert!(f.holds("ab") && !f.holds("abc"));
    }
}
