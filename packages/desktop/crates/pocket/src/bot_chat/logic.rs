//! The bot chat over plain data: its rows with day lines and the "New messages" line, how times and sizes read, what
//! a message quotes, the suggestions over the composer, and its text split into prose and code.

use agents::bots::thread::{Entry, Kind, Via};
use chrono::{Local, TimeZone};

pub(super) const CONTENT_WIDTH: f32 = 960.;

pub(super) const ACTIVITY_DELAY: std::time::Duration = std::time::Duration::from_millis(750);

#[derive(Default)]
pub(super) struct Activity {
    pub started: Option<std::time::Instant>,
    fallback: &'static str,
    progress: String,
}

impl Activity {
    pub fn update(&mut self, items: &[agents::Item]) -> bool {
        use std::hash::{BuildHasher, RandomState};
        const LABELS: [&str; 10] = [
            "Working on it…",
            "Thinking it through…",
            "Checking the details…",
            "Putting things together…",
            "Taking a closer look…",
            "Making sense of it…",
            "Looking into it…",
            "Mulling it over…",
            "Connecting the dots…",
            "Tiny gears turning…",
        ];
        let new = self.started.is_none();
        if new {
            self.started = Some(std::time::Instant::now());
            let mut choices = LABELS.iter().copied().filter(|s| *s != self.fallback);
            let index = RandomState::new().hash_one(()) as usize % choices.clone().count();
            self.fallback = choices.nth(index).unwrap_or(LABELS[0]);
        }
        let turn = items
            .iter()
            .rev()
            .filter(|i| i.parent_tool_use_id.as_deref().is_none_or(str::is_empty))
            .take_while(|i| !matches!(i.kind.as_str(), "result" | "chat_break"));
        let task = turn.clone().find(|i| i.kind == "tasks").and_then(|i| i.items.iter().find(|t| t.status == "in_progress"));
        let tool = turn.filter_map(|i| i.call.as_ref()).find(|c| c.is_running());
        self.progress = if let Some(task) = task {
            task.text.clone()
        } else if let Some(call) = tool {
            match call.detail.kind.as_str() {
                "read" => "Reading a file…",
                "edit" | "write" => "Updating files…",
                "shell" => "Using the terminal…",
                "search" | "glob" | "grep" => "Searching…",
                "task" => "Working with a subagent…",
                _ => "Using a tool…",
            }
            .into()
        } else {
            String::new()
        };
        new
    }

    pub fn label(&self, report: &str) -> Option<String> {
        if self.started?.elapsed() < ACTIVITY_DELAY {
            return None;
        }
        let text = [report, &self.progress, self.fallback].into_iter().map(str::trim).find(|t| !t.is_empty())?;
        Some(text.lines().next()?.chars().take(80).collect())
    }
}

/// Main chat has two 16px insets on each side, while a thread has one.
pub(crate) fn column_width(pane: f32) -> f32 {
    pane.min(CONTENT_WIDTH + 64.)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Row {
    Day(String),
    /// A quiet label over a message after a long gap: "Yesterday 6:40 PM".
    Time(String),
    /// This many older days, folded behind one button.
    Earlier(usize),
    NewMessages,
    WelcomeTime(String),
    Role,
    RoleAnswer(String),
    Entry(Entry, Run),
    /// Keep the same space above the composer when the dots disappear.
    Typing {
        active: bool,
    },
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
            Row::WelcomeTime(text) => format!("welcome-{text}"),
            Row::Role => "role".into(),
            Row::RoleAnswer(answer) => format!("role-{answer}"),
            Row::NewMessages => "new-messages".into(),
            Row::Entry(e, _) => e.id.clone(),
            Row::Typing { .. } => "typing".into(),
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

/// "6:40 PM".
pub(super) fn clock_12(ms: i64) -> String {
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
pub(crate) fn rows(entries: &[Entry], sending: &[Entry], unread: Option<&str>, now: i64, unfold: bool) -> Vec<Row> {
    let mut out = Vec::with_capacity(entries.len() + 8);
    let mut last_day = String::new();
    let unread_seq = unread.and_then(|id| entries.iter().find(|e| e.id == id || e.id.starts_with(&format!("{id}-"))).map(|e| e.seq));
    let mut days: Vec<String> = Vec::new();
    for e in entries.iter().chain(sending).filter(|e| shows(e)) {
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
    for e in entries.iter().chain(sending) {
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
    out
}

pub(super) const ROLE_PREFIX: &str = "Vai trò chính: ";
pub(super) const TRY: &str = "Chỉ muốn thử trước";

pub(super) fn onboarding(rows: &mut Vec<Row>, offer: bool, now: i64) {
    let Some(start) = rows.iter().rposition(|row| matches!(row, Row::Entry(Entry { kind: Kind::Act { icon: "sparkle", .. }, .. }, _))) else {
        if let Some(Row::Entry(e, _)) = rows.first() {
            rows.insert(0, Row::WelcomeTime(format!("{} {}", day(e.at, now), clock_12(e.at))));
        }
        return;
    };
    if let Row::Entry(e, _) = &rows[start] {
        rows[start] = Row::WelcomeTime(format!("{} {}", day(e.at, now), clock_12(e.at)));
    }
    let mut greeting = None;
    for (i, row) in rows.iter_mut().enumerate().skip(start + 1) {
        let text = match row {
            Row::Entry(Entry { kind: Kind::Bot { live: false, text, .. }, .. }, _) if greeting.is_none() => {
                if let Some((first, rest)) = text.split_once('\n')
                    && first.contains('👋')
                {
                    *text = format!("{}  \n{}", first.trim_end(), rest.trim_start());
                }
                greeting = Some(i);
                continue;
            }
            Row::Entry(Entry { kind: Kind::Owner { text, .. }, .. }, _) => text,
            _ => continue,
        };
        if greeting.is_some()
            && let Some(answer) = text.strip_prefix(ROLE_PREFIX).or_else(|| (text == TRY).then_some(TRY))
        {
            *row = Row::RoleAnswer(answer.into());
        }
        return;
    }
    if let Some(i) = greeting
        && offer
    {
        rows.insert(i + 1, Row::Role);
    }
}

pub(super) fn last_owner(entries: &[Entry]) -> Option<String> {
    entries.iter().rev().find(|e| matches!(e.kind, Kind::Owner { .. })).map(|e| e.id.clone())
}

/// Pair each queued message with at most one local preview, including when the same text was sent twice.
pub(super) fn pending_messages<'a>(sent: &'a [Entry], queue: &[agents::queue::Entry], now: i64) -> std::borrow::Cow<'a, [Entry]> {
    if queue.is_empty() {
        return sent.into();
    }
    let mut local = sent.to_vec();
    let mut messages = Vec::new();
    for q in queue.iter().filter(|q| q.origin == "user") {
        if let Some(i) = local.iter().position(|e| matches!(&e.kind, Kind::Owner { text, .. } if text == &q.text)) {
            messages.push(local.remove(i));
        } else {
            messages.push(Entry {
                id: format!("sending-queue-{}", q.id),
                seq: 0,
                at: now,
                joined: vec![],
                kind: Kind::Owner { text: q.text.clone(), reply: None, files: vec![] },
            });
        }
    }
    messages.extend(local);
    messages.into()
}

/// Match only new owner items. Paging older history or finishing a streamed reply can change the entry count.
pub(super) fn echoes(after: &mut Option<String>, entries: &[Entry], pending: &mut Vec<Entry>, mut matched: impl FnMut(String, &str)) {
    if pending.is_empty() {
        return;
    }
    let start = after.as_ref().and_then(|id| entries.iter().rposition(|e| &e.id == id)).map_or(0, |i| i + 1);
    if let Some(id) = last_owner(&entries[start..]) {
        *after = Some(id);
    }
    for e in &entries[start..] {
        if let Kind::Owner { text, files, .. } = &e.kind
            && let Some(i) = pending.iter().position(|p| {
                matches!(&p.kind, Kind::Owner { text: sent, files: attached, .. }
                if text.trim() == sent.trim() && files.len() == attached.len())
            })
        {
            matched(pending.remove(i).id, &e.id);
        }
    }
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
    use super::{Part, Row, Run, column_width, empty_line, linked, newest, news, parts, picked, rows, trigger};
    use agents::bots::thread::{Entry, Kind, Via};
    use chrono::{Local, TimeZone};

    const MIN: i64 = 60 * 1000;

    fn at(day: u32, h: u32, m: u32) -> i64 {
        Local.with_ymd_and_hms(2026, 12, day, h, m, 0).unwrap().timestamp_millis()
    }

    fn owner(id: &str, at: i64) -> Entry {
        Entry { id: id.into(), seq: at, at, kind: Kind::Owner { text: id.into(), reply: None, files: vec![] }, joined: vec![] }
    }

    #[test]
    fn reconnect_shows_queued_text_once_per_send_and_preserves_local_previews() {
        let queue = ["user", "wake", "user"].map(|origin| agents::queue::Entry { origin: origin.into(), text: "same".into(), ..Default::default() });
        let sent = [owner("same", 1), owner("new", 2)];
        let pending = super::pending_messages(&sent, &queue, 3);
        assert_eq!(pending.len(), 3);
        assert_eq!(pending[0], sent[0]);
        assert_eq!(pending[2], sent[1]);
        assert_eq!(super::pending_messages(&[], &queue, 4).len(), 2);
        assert!(super::pending_messages(&[], &[], 5).is_empty());
    }

    fn bot(id: &str, at: i64) -> Entry {
        Entry { id: id.into(), seq: at, at, kind: Kind::Bot { text: id.into(), via: None, live: false, stopped: false }, joined: vec![] }
    }

    fn runs(rows: &[Row]) -> Vec<(String, bool, bool)> {
        rows.iter().filter_map(|r| if let Row::Entry(e, Run { join, lead }) = r { Some((e.id.clone(), *join, *lead)) } else { None }).collect()
    }

    #[test]
    fn each_echo_replaces_one_send_even_when_text_repeats_and_history_grows() {
        let same = |id: &str| Entry { id: id.into(), ..owner("same", 1) };
        let mut sent = vec![same("first"), same("second")];
        let mut matched = Vec::new();
        let mut record = |from: String, to: &str| matched.push((from, to.to_owned()));
        let first = [same("older"), same("original"), same("echo1")];
        let mut after = Some("original".to_string());
        super::echoes(&mut after, &first, &mut sent, &mut record);
        assert_eq!(sent, [same("second")]);
        super::echoes(&mut after, &first, &mut sent, &mut record);
        assert_eq!(sent.len(), 1);
        super::echoes(&mut after, &[same("echo1"), same("echo2")], &mut sent, &mut record);
        assert!(sent.is_empty());
        assert_eq!(matched, [("first".into(), "echo1".into()), ("second".into(), "echo2".into())]);
    }

    #[test]
    fn only_the_kickoff_reply_offers_roles_and_a_pick_stays_compact_after_echo() {
        use super::{ROLE_PREFIX, TRY, onboarding};
        let t = at(15, 9, 0);
        let created = Entry { kind: Kind::Act { icon: "sparkle", text: "Bot created".into() }, ..bot("c", t) };
        let hello = bot("hello", t);
        let view = |entries: &[Entry], sent: &[String], offer| {
            let pending = sent.iter().map(|s| owner(s, t)).collect::<Vec<_>>();
            let mut r = rows(entries, &pending, None, t, false);
            onboarding(&mut r, offer, t);
            r
        };
        let start = [created.clone(), hello.clone()];
        assert!(matches!(view(&start, &[], true).last(), Some(Row::Role)));
        assert!(!view(&start, &[], false).contains(&Row::Role));
        assert!(!view(&start, &["normal message".into()], true).contains(&Row::Role));
        for answer in ["Review code", "Custom role", TRY] {
            let text = if answer == TRY { TRY.into() } else { format!("{ROLE_PREFIX}{answer}") };
            let pending = view(&start, std::slice::from_ref(&text), true);
            let sent = view(&[created.clone(), hello.clone(), owner(&text, t)], &[], false);
            assert_eq!(pending, sent);
            assert_eq!(sent.last(), Some(&Row::RoleAnswer(answer.into())));
        }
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
        let r = rows(&[owner("o", t)], &[owner("Sending", t)], None, t, false);
        assert!(matches!((&r[0], &r[1]), (Row::Entry(_, Run { lead: true, .. }), Row::Entry(Entry { kind: Kind::Owner { .. }, .. }, Run { join: true, .. }))));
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
    fn a_hand_off_says_how_long_ago_it_started_in_its_largest_unit() {
        assert_eq!((super::since(0, 59_000), super::since(0, 4 * 60_000), super::since(0, 2 * 3_600_000)), ("59s".into(), "4m".into(), "2h".into()));
    }

    #[test]
    fn the_new_messages_pill_counts_only_what_the_bot_side_said() {
        let t = at(15, 9, 0);
        let shown = rows(&[bot("a", t), owner("o", t + 1), bot("b", t + 2)], &[owner("x", t + 2)], None, t + 2, false);
        assert_eq!(news(&shown, 0), 2);
        assert_eq!(news(&shown, t), 1, "what was already seen, or older history revealed, doesn't count");
        assert_eq!(newest(&shown), t + 2);
    }

    #[test]
    fn the_chat_column_caps_content_at_960_and_fits_narrow_panes() {
        assert_eq!(column_width(1500.) - 64., 960.);
        assert_eq!(column_width(960.), 960.);
        assert_eq!(column_width(832.), 832.);
        assert_eq!(column_width(700.), 700.);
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
