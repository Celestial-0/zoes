//! The bot chat over plain data: its rows with day lines and the "New messages" line, how times and sizes read, what
//! a message quotes, the suggestions over the composer, and its text split into prose and code.

use agents::bots::thread::{Entry, Kind};
use chrono::{Local, TimeZone};

/// The chat column's width in a pane `pane` wide: 80% of it, but the whole pane up to 640 so a narrow one isn't squeezed.
pub(crate) fn column_width(pane: f32) -> f32 {
    (pane * 0.8).max(pane.min(640.))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Row {
    Day(String),
    NewMessages,
    Entry(Entry),
    /// A message the owner sent that pocketd hasn't echoed yet.
    Sending(String),
}

impl Row {
    pub(crate) fn key(&self) -> String {
        match self {
            Row::Day(d) => format!("day-{d}"),
            Row::NewMessages => "new-messages".into(),
            Row::Entry(e) => e.id.clone(),
            Row::Sending(t) => format!("sending-{t}"),
        }
    }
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

/// The entries as rows: a day line where the day changes, the owner's unsent messages last, and the "New messages"
/// line over the first entry at or after `unread` (an item id).
pub(crate) fn rows(entries: &[Entry], sending: &[String], unread: Option<&str>, now: i64) -> Vec<Row> {
    let mut out = Vec::with_capacity(entries.len() + 8);
    let mut last_day = String::new();
    let unread_seq = unread.and_then(|id| entries.iter().find(|e| e.id == id || e.id.starts_with(&format!("{id}-"))).map(|e| e.seq));
    let mut divided = false;
    for e in entries {
        let d = day(e.at, now);
        if shows(e) && !d.is_empty() && d != last_day {
            // A chat's first day reads only once there is more than one.
            if !last_day.is_empty() || entries.iter().any(|x| day(x.at, now) != d) {
                out.push(Row::Day(d.clone()));
            }
            last_day = d;
        }
        if !divided && unread_seq.is_some_and(|s| e.seq >= s) && !matches!(e.kind, Kind::Owner { .. }) {
            out.push(Row::NewMessages);
            divided = true;
        }
        out.push(Row::Entry(e.clone()));
    }
    out.extend(sending.iter().map(|t| Row::Sending(t.clone())));
    out
}

/// The owner's messages pocketd hasn't echoed yet: each sent text with no owner entry of that text since it was sent.
pub(crate) fn unsent(sent: &[(String, usize)], entries: &[Entry]) -> Vec<String> {
    sent.iter()
        .filter(|(text, from)| !entries.iter().skip(*from).any(|e| matches!(&e.kind, Kind::Owner { text: t } if t.trim() == text.trim())))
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
    use super::{Part, column_width, empty_line, linked, parts, picked, trigger};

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
