//! What a device's apps log, and why they crashed.

use crate::api;
use crate::events::Events;
use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
            Level::Fatal => "fatal",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Line {
    /// Milliseconds since 1970.
    pub at: i64,
    pub level: Level,
    pub app: String,
    pub tag: String,
    pub text: String,
}

impl Line {
    fn says(&self, what: &str) -> bool {
        what.is_empty() || [&self.tag, &self.app, &self.text].iter().any(|t| t.to_lowercase().contains(what))
    }
}

/// An app that died, or stopped answering.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Crash {
    pub id: String,
    pub at: i64,
    pub app: String,
    pub hang: bool,
    pub what: String,
    /// The app's own code nearest to it.
    pub r#where: String,
    pub stack: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Logged {
    pub lines: Vec<Line>,
    /// How many came too fast to send.
    pub dropped: usize,
    /// Why the log ended.
    pub error: String,
}

/// Follows the log of `app`, or of the whole device for "", from `least` up, until what it returns is dropped. `tell`
/// runs on a background thread, with None where the log starts over.
pub fn watch(page: &str, device: &str, app: &str, least: Level, tell: impl Fn(Option<Logged>) + Send + 'static) -> Events {
    Events::open(page.to_string(), route(device, app, least), None, tell)
}

fn route(device: &str, app: &str, least: Level) -> String {
    format!("api/devices/{device}/logs?app={}&level={}", api::escaped(app), least.name())
}

/// The crashes the device still knows of, the newest first.
pub fn crashes(page: &str, device: &str) -> Result<Vec<Crash>, String> {
    let body = api::call(page, "GET", &format!("api/devices/{device}/crashes"), b"")?;
    serde_json::from_slice::<Option<Vec<Crash>>>(&body).map(Option::unwrap_or_default).map_err(|e| e.to_string())
}

/// The last lines of a log, and those of them that say what is looked for.
#[derive(Default)]
pub struct Log {
    all: VecDeque<Line>,
    shown: VecDeque<Line>,
    query: String,
    missed: usize,
}

/// The most lines kept.
const KEPT: usize = 5000;

/// What adding lines did to those shown: how many went from the front, and how many came at the end.
#[derive(Debug, PartialEq)]
pub struct Change {
    pub gone: usize,
    pub new: usize,
}

impl Log {
    pub fn shown(&self) -> &VecDeque<Line> {
        &self.shown
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn clear(&mut self) {
        self.all.clear();
        self.shown.clear();
        self.missed = 0;
    }

    /// Counts lines the device wrote faster than they could be sent, which the log doesn't have.
    pub fn miss(&mut self, lines: usize) {
        self.missed += lines;
    }

    /// How many lines the log doesn't have since it was last cleared.
    pub fn missed(&self) -> usize {
        self.missed
    }

    pub fn add(&mut self, lines: Vec<Line>) -> Change {
        let mut change = Change { gone: 0, new: 0 };
        for line in lines {
            if line.says(&self.query) {
                self.shown.push_back(line.clone());
                change.new += 1;
            }
            self.all.push_back(line);
        }
        while self.all.len() > KEPT {
            if self.all.pop_front().is_some_and(|l| l.says(&self.query)) {
                self.shown.pop_front();
                // One that came and went in the same batch was never shown.
                if self.shown.len() < change.new { change.new -= 1 } else { change.gone += 1 }
            }
        }
        change
    }

    /// Shows only the lines that say `what`, ignoring case. False when it is what was looked for already.
    pub fn look_for(&mut self, what: &str) -> bool {
        let what = what.trim().to_lowercase();
        if what == self.query {
            return false;
        }
        self.query = what;
        self.shown = self.all.iter().filter(|l| l.says(&self.query)).cloned().collect();
        true
    }

    /// The last `n` lines shown, as a chat gets them.
    pub fn tail(&self, n: usize) -> String {
        let from = self.shown.len().saturating_sub(n);
        self.shown
            .range(from..)
            .map(|l| format!("{} {}: {}", l.level.name(), if l.tag.is_empty() { &l.app } else { &l.tag }, l.text))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Line {
        Line { tag: "Shop".into(), text: text.into(), level: Level::Info, ..Line::default() }
    }

    #[test]
    fn a_log_shows_the_lines_that_say_what_is_looked_for() {
        let mut log = Log::default();
        assert_eq!(log.add(vec![line("Signed in"), line("Cart is empty")]), Change { gone: 0, new: 2 });
        assert!(log.look_for(" CART "));
        assert!(!log.look_for("cart"));
        assert_eq!(log.tail(9), "info Shop: Cart is empty");
        assert_eq!(log.add(vec![line("Signed out"), line("Cart opened")]), Change { gone: 0, new: 1 });
        assert_eq!(log.tail(1), "info Shop: Cart opened");
        log.look_for("shop");
        assert_eq!(log.shown().len(), 4);
    }

    #[test]
    fn lines_that_came_too_fast_are_counted_until_the_log_is_cleared() {
        let mut log = Log::default();
        log.add(vec![line("Signed in")]);
        log.miss(3);
        log.miss(2);
        assert_eq!(log.missed(), 5);
        log.clear();
        assert_eq!((log.missed(), log.is_empty()), (0, true));
    }

    #[test]
    fn an_app_goes_into_the_logs_route_as_a_querys_value() {
        assert_eq!(route("mac~U1", "com.shop&level=fatal #1", Level::Warn), "api/devices/mac~U1/logs?app=com.shop%26level%3Dfatal%20%231&level=warn");
        assert_eq!(route("U1", "", Level::Debug), "api/devices/U1/logs?app=&level=debug");
    }

    #[test]
    fn the_oldest_lines_go_once_there_are_too_many() {
        let mut log = Log::default();
        log.look_for("odd");
        let lines = |n: usize| (0..n).map(|i| line(if i % 2 == 1 { "odd" } else { "even" })).collect::<Vec<_>>();
        assert_eq!(log.add(lines(KEPT)), Change { gone: 0, new: KEPT / 2 });
        assert_eq!(log.add(lines(10)), Change { gone: 5, new: 5 });
        assert_eq!(log.shown().len(), KEPT / 2);
        let change = log.add(lines(KEPT + 20));
        assert_eq!(change, Change { gone: KEPT / 2, new: KEPT / 2 });
        assert_eq!(log.shown().len(), KEPT / 2);
    }

    #[test]
    fn crashes_and_lines_are_read_as_zoes_device_writes_them() {
        let c: Crash =
            serde_json::from_str(r#"{"id":"1","at":5,"app":"dev.zoes.demo","what":"divide by zero","where":"Cart.total","stack":["Cart.total"]}"#).unwrap();
        assert_eq!((c.r#where.as_str(), c.hang, c.stack.len()), ("Cart.total", false, 1));
        let l: Logged = serde_json::from_str(r#"{"lines":[{"at":5,"level":"warn","text":"x"}],"dropped":2}"#).unwrap();
        assert_eq!((l.lines[0].level, l.dropped, l.error.as_str()), (Level::Warn, 2, ""));
        assert!(Level::Error > Level::Warn);
    }
}
