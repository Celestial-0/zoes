//! The bot chat over plain data: its rows with day lines and the "New messages" line, how times and sizes read, what
//! a message quotes, the suggestions over the composer, and its text split into prose and code.

use agents::bots::thread::{Entry, Kind, Via};
use chrono::{Local, TimeZone};

/// The chat column's width in a pane `pane` wide: 80% of it, but the whole pane up to 640 so a narrow one isn't squeezed.
pub(crate) fn column_width(pane: f32) -> f32 {
    (pane * 0.8).max(pane.min(640.))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Row {
    Day(String),
    /// A quiet label over a message after a long gap: "Yesterday 6:40 PM".
    Time(String),
    /// This many older days, folded behind one button.
    Earlier(usize),
    NewMessages,
    Entry(Entry, Run),
    /// A message the owner sent that pocketd hasn't echoed yet.
    Sending(String, Run),
}

/// Where a message sits in a run from one side: after one from the same side, and before one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Run {
    pub join: bool,
    pub lead: bool,
}

impl Row {
    pub(crate) fn key(&self) -> String {
        match self {
            Row::Day(d) => format!("day-{d}"),
            Row::Time(t) => format!("time-{t}"),
            Row::Earlier(_) => "earlier".into(),
            Row::NewMessages => "new-messages".into(),
            Row::Entry(e, _) => e.id.clone(),
            Row::Sending(t, _) => format!("sending-{t}"),
        }
    }
}

/// Messages further apart than this get a time label over the later one.
const TIME_GAP_MS: i64 = 60 * 60 * 1000;
/// Messages from one side closer than this hug.
const HUG_MS: i64 = 5 * 60 * 1000;
/// How many of the latest days show before the rest fold.
const KEEP_DAYS: usize = 2;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Owner,
    Bot,
}

/// Which side a message speaks from; a report from another bot, a card or a line hugs nothing.
fn side(kind: &Kind) -> Option<Side> {
    match kind {
        Kind::Owner { .. } => Some(Side::Owner),
        Kind::Bot { via: Some(Via::Report(_)), .. } => None,
        Kind::Bot { .. } => Some(Side::Bot),
        _ => None,
    }
}

/// Whether reactions sit on the bubble's left corner: the owner's bubble is on the right, so its badges hang off its left.
pub(crate) fn badges_left(kind: &Kind) -> bool {
    matches!(kind, Kind::Owner { .. })
}

/// "6:40 PM".
fn clock_12(ms: i64) -> String {
    local(ms).map(|t| t.format("%-I:%M %p").to_string()).unwrap_or_default()
}

/// The bot side's messages the rows hold, newest first.
fn said(rows: &[Row]) -> impl Iterator<Item = &Entry> {
    rows.iter().rev().filter_map(|r| match r {
        Row::Entry(e, _) if !matches!(e.kind, Kind::Owner { .. }) && shows(e) => Some(e),
        _ => None,
    })
}

/// How many messages the bot side sent after `after` (Unix ms): what the "N new messages" pill counts. Older history
/// paged or unfolded in never counts.
pub(crate) fn news(rows: &[Row], after: i64) -> usize {
    said(rows).filter(|e| e.at > after).count()
}

/// When the bot side's newest message was sent, 0 if it said nothing.
pub(crate) fn newest(rows: &[Row]) -> i64 {
    said(rows).map(|e| e.at).max().unwrap_or(0)
}

fn local(ms: i64) -> Option<chrono::DateTime<Local>> {
    Local.timestamp_millis_opt(ms).single()
}

/// "Today", "Yesterday", the weekday within a week, else "Dec 6".
pub(crate) fn day(ms: i64, now: i64) -> String {
    let (Some(at), Some(now)) = (local(ms), local(now)) else { return String::new() };
    let days = (now.date_naive() - at.date_naive()).num_days();
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => at.format("%a").to_string(),
        _ => at.format("%b %-d").to_string(),
    }
}

/// "9:02".
pub(crate) fn clock(ms: i64) -> String {
    local(ms).map(|t| t.format("%-H:%M").to_string()).unwrap_or_default()
}

/// "3m 07s".
pub(crate) fn duration(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    format!("{}m {:02}s", s / 60, s % 60)
}

/// "4m", "2h", "3d": how long ago `from` (ms) was at `now`.
pub(crate) fn since(from: i64, now: i64) -> String {
    let s = ((now - from) / 1000).max(0);
    match s {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3600),
        s => format!("{}d", s / 86_400),
    }
}

/// Whether a message is long enough to fold behind Show more.
pub(crate) fn long(text: &str) -> bool {
    text.lines().count() > 14 || text.chars().count() > 1400
}

pub(crate) fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{} KB", (b as f64 / 1024.).round()),
        b => format!("{:.1} MB", b as f64 / 1_048_576.),
    }
}

fn shows(e: &Entry) -> bool {
    !matches!(e.kind, Kind::Workers { .. } | Kind::NewChat)
}

/// The entries as rows: a day line where the day changes, a time label after a long gap, the owner's unsent messages
/// last, and the "New messages" line over the first entry at or after `unread` (an item id). All but the latest
/// `KEEP_DAYS` days, and the days from the first unread on, fold behind one row until `unfold`.
pub(crate) fn rows(entries: &[Entry], sending: &[String], unread: Option<&str>, now: i64, unfold: bool) -> Vec<Row> {
    let mut out = Vec::with_capacity(entries.len() + 8);
    let mut last_day = String::new();
    let unread_seq = unread.and_then(|id| entries.iter().find(|e| e.id == id || e.id.starts_with(&format!("{id}-"))).map(|e| e.seq));
    let mut days: Vec<String> = Vec::new();
    for e in entries.iter().filter(|e| shows(e)) {
        let d = day(e.at, now);
        if !d.is_empty() && days.last() != Some(&d) {
            days.push(d);
        }
    }
    let first_unread = unread_seq.and_then(|s| entries.iter().find(|e| e.seq >= s && shows(e))).map(|e| day(e.at, now));
    let keep_from = days.len().saturating_sub(KEEP_DAYS).min(first_unread.and_then(|d| days.iter().position(|x| *x == d)).unwrap_or(usize::MAX));
    let folded = if unfold { 0 } else { keep_from };
    if folded > 0 {
        out.push(Row::Earlier(folded));
    }
    let mut divided = false;
    let mut shown_days = 0;
    let mut prev: Option<i64> = None;
    for e in entries {
        let d = day(e.at, now);
        let new_day = shows(e) && !d.is_empty() && d != last_day;
        if new_day {
            shown_days += 1;
        }
        if shown_days <= folded {
            if new_day {
                last_day = d;
            }
            continue;
        }
        if new_day {
            // A chat's first day reads only once there is more than one.
            if !last_day.is_empty() || days.len() > 1 {
                out.push(Row::Day(d.clone()));
            }
            last_day = d;
        } else if shows(e) && prev.is_some_and(|at| e.at - at >= TIME_GAP_MS) {
            out.push(Row::Time(format!("{d} {}", clock_12(e.at))));
        }
        if !divided && unread_seq.is_some_and(|s| e.seq >= s) && !matches!(e.kind, Kind::Owner { .. }) {
            out.push(Row::NewMessages);
            divided = true;
        }
        let me = side(&e.kind);
        let join = me.is_some() && matches!(out.last(), Some(Row::Entry(p, _)) if side(&p.kind) == me && e.at - p.at <= HUG_MS);
        if join && let Some(Row::Entry(_, run)) = out.last_mut() {
            run.lead = true;
        }
        if shows(e) {
            prev = Some(e.at);
        }
        out.push(Row::Entry(e.clone(), Run { join, lead: false }));
    }
    for t in sending {
        let join = matches!(out.last(), Some(Row::Entry(e, _)) if matches!(e.kind, Kind::Owner { .. })) || matches!(out.last(), Some(Row::Sending(..)));
        match out.last_mut() {
            Some(Row::Entry(_, run) | Row::Sending(_, run)) if join => run.lead = true,
            _ => {}
        }
        out.push(Row::Sending(t.clone(), Run { join, lead: false }));
    }
    out
}

/// The owner's messages pocketd hasn't echoed yet: each sent text with no owner entry of that text since it was sent.
pub(crate) fn unsent(sent: &[(String, usize)], entries: &[Entry]) -> Vec<String> {
    sent.iter()
        .filter(|(text, from)| !entries.iter().skip(*from).any(|e| matches!(&e.kind, Kind::Owner { text: t, .. } if t.trim() == text.trim())))
        .map(|(t, _)| t.clone())
        .collect()
}

/// Text with its markdown taken out, on one line, for a quote or a preview.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with("```") || l.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) && !l.is_empty() {
            continue;
        }
        let l = l.trim_start_matches(['#', '>', '-', '*']).trim_start();
        let l = l.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(". ");
        if !out.is_empty() && !l.is_empty() {
            out.push(' ');
        }
        out.push_str(&l.replace(['`', '*', '|'], ""));
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A message as a reply or quote names it: up to `n` characters of its plain text.
pub(crate) fn excerpt(text: &str, n: usize) -> String {
    let t = plain(text);
    if t.chars().count() > n { format!("{}…", t.chars().take(n - 1).collect::<String>()) } else { t }
}

/// What the owner sends with a reply or quote above it.
pub(crate) fn with_quote(text: &str, quoted: Option<&str>) -> String {
    match quoted {
        Some(q) => format!("> {}\n\n{text}", q.replace('\n', " ")),
        None => text.to_string(),
    }
}

/// What an empty chat says under the bot's name: its job, then where its work goes.
pub(crate) fn empty_line(job: &str) -> String {
    const HOW: &str = "Write below; it works in its own worktrees and reports back here.";
    let job = job.split_whitespace().collect::<Vec<_>>().join(" ");
    if job.is_empty() { HOW.to_string() } else { format!("{}. {HOW}", job.trim_end_matches('.')) }
}

/// The chips in an empty chat, by the bot's template and job, as the prototype's SUGGEST.
pub(crate) fn suggestions(template: &str, job: &str) -> Vec<&'static str> {
    let key = format!("{template} {job}").to_lowercase();
    let pick = |words: &[&str]| words.iter().any(|w| key.contains(w));
    if pick(&["review"]) {
        vec!["Review PR #712", "What did you flag this week?"]
    } else if pick(&["triage", "sentry", "bug"]) {
        vec!["Fix the flaky checkout test", "What came in overnight?"]
    } else if pick(&["ci", "medic"]) {
        vec!["/fix-ci", "Why did main go red?"]
    } else if pick(&["depend", "garden", "bump"]) {
        vec!["Bump serde in every crate", "What is out of date?"]
    } else if pick(&["changelog", "release", "scribe"]) {
        vec!["Draft the changelog for 0.1.89"]
    } else if pick(&["issue", "linear", "picker"]) {
        vec!["Pick up ZOE-214"]
    } else {
        vec!["What did my agents do overnight?", "Who is working on what?"]
    }
}

/// A piece of message text: prose to lay out as markdown, or a fenced code block.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Part {
    Prose(String),
    Code { lang: String, code: String },
}

/// `text` split at its fenced code blocks; an unclosed fence runs to the end.
pub(crate) fn parts(text: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut prose = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let t = line.trim_start();
        if let Some(lang) = t.strip_prefix("```") {
            if !prose.trim().is_empty() {
                out.push(Part::Prose(std::mem::take(&mut prose)));
            }
            prose.clear();
            let mut code = Vec::new();
            for l in lines.by_ref() {
                if l.trim_start().starts_with("```") {
                    break;
                }
                code.push(l);
            }
            out.push(Part::Code { lang: lang.trim().to_string(), code: code.join("\n") });
        } else {
            prose.push_str(line);
            prose.push('\n');
        }
    }
    if !prose.trim().is_empty() {
        out.push(Part::Prose(prose));
    }
    out
}

/// Prose with `#123` pull request refs and `@Name` mentions of known bots made links the chat draws as such.
pub(crate) fn linked(prose: &str, bots: &[(String, String)], repo: Option<&str>) -> String {
    let mut out = String::with_capacity(prose.len() + 32);
    let mut code = false;
    let chars: Vec<char> = prose.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let boundary = i == 0 || matches!(chars[i - 1], ' ' | '(' | '\n' | '\t');
        if c == '`' {
            code = !code;
        }
        if !code && boundary && c == '#' {
            let digits: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
            let after = chars.get(i + 1 + digits.len()).copied();
            if (3..=5).contains(&digits.len()) && after.is_none_or(|c| !c.is_alphanumeric()) {
                let url = repo.map_or_else(|| format!("pr:{digits}"), |r| format!("https://github.com/{r}/pull/{digits}"));
                out.push_str(&format!("[#{digits}]({url})"));
                i += 1 + digits.len();
                continue;
            }
        }
        if !code && boundary && c == '@' {
            let name: String = chars[i + 1..].iter().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_')).collect();
            if let Some((id, real)) = bots.iter().find(|(_, n)| n.eq_ignore_ascii_case(&name)).filter(|_| !name.is_empty()) {
                out.push_str(&format!("[@{real}](bot:{id})"));
                i += 1 + name.chars().count();
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// The `@` or `/` word the caret sits at the end of, and what follows it.
pub(crate) fn trigger(text: &str) -> Option<(char, String)> {
    let word = text.rsplit([' ', '\n']).next()?;
    let mut chars = word.chars();
    let c = chars.next().filter(|c| matches!(c, '@' | '/'))?;
    Some((c, chars.as_str().to_string()))
}

/// `text` with its trailing `@`/`/` word replaced by `pick` and a space.
pub(crate) fn picked(text: &str, pick: &str) -> String {
    let cut = text.rfind([' ', '\n']).map_or(0, |i| i + 1);
    format!("{}{pick} ", &text[..cut])
}

#[cfg(test)]
mod tests {
    use super::{Part, Row, Run, badges_left, column_width, empty_line, linked, newest, news, parts, picked, rows, trigger};
    use agents::bots::thread::{Entry, Kind, Via};
    use chrono::{Local, TimeZone};

    const MIN: i64 = 60 * 1000;

    fn at(day: u32, h: u32, m: u32) -> i64 {
        Local.with_ymd_and_hms(2026, 12, day, h, m, 0).unwrap().timestamp_millis()
    }

    fn owner(id: &str, at: i64) -> Entry {
        Entry { id: id.into(), seq: at, at, kind: Kind::Owner { text: id.into(), reply: None, files: vec![] }, joined: vec![] }
    }

    fn bot(id: &str, at: i64) -> Entry {
        Entry { id: id.into(), seq: at, at, kind: Kind::Bot { text: id.into(), via: None, live: false, stopped: false }, joined: vec![] }
    }

    fn runs(rows: &[Row]) -> Vec<(String, bool, bool)> {
        rows.iter().filter_map(|r| if let Row::Entry(e, Run { join, lead }) = r { Some((e.id.clone(), *join, *lead)) } else { None }).collect()
    }

    #[test]
    fn back_to_back_messages_from_one_side_hug_and_a_card_or_the_other_side_breaks_the_run() {
        let t = at(15, 9, 0);
        let workers = Entry { id: "w".into(), seq: t + 3 * MIN, at: t + 3 * MIN, kind: Kind::Workers { tasks: vec![] }, joined: vec![] };
        let report = Entry { kind: Kind::Bot { text: "r".into(), via: Some(Via::Report("b2".into())), live: false, stopped: false }, ..bot("r", t + 5 * MIN) };
        let e = [
            bot("b1", t),
            bot("b2", t + MIN),
            owner("o1", t + 2 * MIN),
            workers,
            bot("b3", t + 4 * MIN),
            report,
            bot("b4", t + 6 * MIN),
            bot("b5", t + 20 * MIN),
        ];
        let r = rows(&e, &[], None, t, false);
        let want = [
            ("b1", false, true),
            ("b2", true, false),
            ("o1", false, false),
            ("w", false, false),
            ("b3", false, false),
            ("r", false, false),
            ("b4", false, false),
            ("b5", false, false),
        ];
        assert_eq!(runs(&r), want.map(|(i, j, l)| (i.to_string(), j, l)), "b5 comes too long after b4 to hug it");
        let r = rows(&[owner("o", t)], &["Sending".into()], None, t, false);
        assert!(matches!((&r[0], &r[1]), (Row::Entry(_, Run { lead: true, .. }), Row::Sending(_, Run { join: true, .. }))));
    }

    #[test]
    fn a_long_gap_in_one_day_gets_a_time_label_and_a_new_day_only_its_day_line() {
        let r = rows(&[bot("a", at(15, 9, 0)), bot("b", at(15, 9, 59)), bot("c", at(15, 18, 40)), bot("d", at(16, 7, 0))], &[], None, at(16, 8, 0), false);
        let labels: Vec<&Row> = r.iter().filter(|r| !matches!(r, Row::Entry(..))).collect();
        assert_eq!(labels, [&Row::Day("Yesterday".into()), &Row::Time("Yesterday 6:40 PM".into()), &Row::Day("Today".into())]);
    }

    #[test]
    fn older_days_fold_behind_one_row_unless_unread_or_unfolded() {
        let e = [bot("mon", at(14, 9, 0)), bot("tue", at(15, 9, 0)), bot("wed", at(16, 9, 0)), bot("thu", at(17, 9, 0))];
        let now = at(17, 10, 0);
        let r = rows(&e, &[], None, now, false);
        assert_eq!(r[0], Row::Earlier(2));
        assert_eq!(runs(&r).iter().map(|(i, ..)| i.as_str()).collect::<Vec<_>>(), ["wed", "thu"]);
        let r = rows(&e, &[], Some("tue"), now, false);
        assert_eq!(r[0], Row::Earlier(1), "the day of the first unread stays out");
        assert!(r.contains(&Row::NewMessages));
        let r = rows(&e, &[], None, now, true);
        assert_eq!(runs(&r).len(), 4);
        assert!(!r.iter().any(|r| matches!(r, Row::Earlier(_))));
        assert!(!rows(&e[2..], &[], None, now, false).iter().any(|r| matches!(r, Row::Earlier(_))), "two days fold nothing");
    }

    #[test]
    fn a_message_folds_past_fourteen_lines_or_1400_characters() {
        assert!(!super::long(&"line\n".repeat(14)));
        assert!(super::long(&"line\n".repeat(15)));
        assert!(super::long(&"x".repeat(1401)));
    }

    #[test]
    fn a_hand_off_says_how_long_ago_it_started_in_its_largest_unit() {
        assert_eq!((super::since(0, 59_000), super::since(0, 4 * 60_000), super::since(0, 2 * 3_600_000)), ("59s".into(), "4m".into(), "2h".into()));
    }

    #[test]
    fn badges_hang_off_the_owners_bubble_on_the_left_and_the_bots_on_the_right() {
        assert!(badges_left(&owner("o", 0).kind));
        assert!(!badges_left(&bot("b", 0).kind));
    }

    #[test]
    fn the_new_messages_pill_counts_only_what_the_bot_side_said() {
        let t = at(15, 9, 0);
        let shown = rows(&[bot("a", t), owner("o", t + 1), bot("b", t + 2)], &["x".into()], None, t + 2, false);
        assert_eq!(news(&shown, 0), 2);
        assert_eq!(news(&shown, t), 1, "what was already seen, or older history revealed, doesn't count");
        assert_eq!(newest(&shown), t + 2);
    }

    #[test]
    fn the_chat_column_takes_four_fifths_of_a_wide_pane_and_all_of_a_narrow_one() {
        assert_eq!(column_width(1500.), 1200.);
        assert_eq!(column_width(700.), 640.);
        assert_eq!(column_width(500.), 500.);
    }

    #[test]
    fn an_empty_chat_says_the_bots_job_then_where_its_work_goes() {
        assert_eq!(
            empty_line("Reviews pull requests\nthat ask for it"),
            "Reviews pull requests that ask for it. Write below; it works in its own worktrees and reports back here."
        );
        assert_eq!(empty_line("Watches CI."), "Watches CI. Write below; it works in its own worktrees and reports back here.");
        assert_eq!(empty_line("  "), "Write below; it works in its own worktrees and reports back here.");
    }

    #[test]
    fn text_splits_at_its_code_fences_and_refs_and_mentions_become_links() {
        let p = parts("Look:\n\n```rust\nfn a() {}\n```\nDone.");
        assert_eq!(p, vec![Part::Prose("Look:\n\n".into()), Part::Code { lang: "rust".into(), code: "fn a() {}".into() }, Part::Prose("Done.\n".into())]);
        let bots = [("b1".to_string(), "Patch".to_string())];
        assert_eq!(linked("On #709, @patch can help. `#123`", &bots, None), "On [#709](pr:709), [@Patch](bot:b1) can help. `#123`");
        assert_eq!(trigger("ask @Pa"), Some(('@', "Pa".into())));
        assert_eq!(picked("ask @Pa", "@Patch"), "ask @Patch ");
    }
}
