//! A settled worker's session read back: its goal, how it ended, and what its log shows went wrong, each finding
//! pointing at the items it was read from. Only what the items say is reported; nothing is counted, timed or
//! guessed beyond them, and credentials are redacted from every line.

use crate::bots::thread::asked;
use crate::delegations::Delegation;
use crate::{Detail, Item};
use regex::Regex;
use std::sync::LazyLock;

const LESSON_MAX: usize = 300;
/// pocketd refuses a lesson quoting more of the owner than this.
const QUOTE_MAX: usize = 1000;
const OUTPUT_MAX: usize = 160;
const EVIDENCE_MAX: usize = 600;
const NO_LOG: &str = "No log for this session: nothing to review";
const APPROVAL_WORDS: [&str; 25] = [
    "yes", "y", "yep", "ok", "okay", "sure", "go", "ahead", "approved", "approve", "proceed", "continue", "lgtm", "please", "thanks", "thank", "you", "do",
    "it", "good", "looks", "great", "perfect", "ship", "fine",
];

/// The same shapes pocketd redacts from a timeline (timeline/context.go).
static CREDENTIALS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?im)(?:^.*(?:password|api[_-]?key|token|secret|authorization)["']?\s*[:=][^\n]*|bearer[ \t]+[^\s]+|(?:sk-|ghp_|github_pat_)[a-zA-Z0-9_-]{16,}|(?s:-----BEGIN [^-]*PRIVATE KEY-----.*?(?:-----END [^-]*PRIVATE KEY-----|\z)))"#,
    )
    .expect("credentials pattern")
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Failed,
    Repeated,
    Succeeded,
    Approval,
    Denied,
    Correction,
    NoLog,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Failed => "Attempt failed",
            Kind::Repeated => "Repeated failure",
            Kind::Succeeded => "Then it worked",
            Kind::Approval => "Approval",
            Kind::Denied => "Denied",
            Kind::Correction => "Correction",
            Kind::NoLog => "Missing log",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// The items it was read from, in log order; none when the log is missing.
    pub item_ids: Vec<String>,
    /// Unix ms of the first of them.
    pub at: i64,
    pub kind: Kind,
    pub text: String,
    /// Each of its items as the log has it, redacted, one line per item.
    pub evidence: Vec<String>,
    /// Read from the log, as against inferred. Every finding is.
    pub observed: bool,
}

/// An owner's correction worded as a fact to keep; `from` is the item it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Lesson {
    pub text: String,
    pub quote: String,
    pub from: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recommendation {
    pub text: String,
    pub lesson: Option<Lesson>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    pub goal: String,
    pub status: String,
    /// What the delegation says it found, else the error its log ends on.
    pub summary: String,
    pub findings: Vec<Finding>,
    pub recommendations: Vec<Recommendation>,
}

pub fn redact(text: &str) -> String {
    CREDENTIALS.replace_all(text, "[redacted]").into_owned()
}

fn one_line(text: &str, max: usize) -> String {
    let line = redact(text).split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > max { format!("{}…", line.chars().take(max - 1).collect::<String>()) } else { line }
}

fn is_approval(text: &str) -> bool {
    let lowered = text.to_lowercase();
    let mut words = lowered.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).peekable();
    words.peek().is_some() && words.all(|w| APPROVAL_WORDS.contains(&w))
}

/// What a tool call acted on, so the same call failing twice groups.
fn acted_on(d: &Detail) -> String {
    let named = [&d.command, &d.path, &d.query, &d.name].into_iter().find(|t| !t.trim().is_empty()).cloned();
    named.or_else(|| (!d.input.is_null()).then(|| d.input.to_string())).unwrap_or_default()
}

fn shown(tool: &str, target: &str) -> String {
    if target.is_empty() { tool.to_string() } else { format!("{tool} {}", one_line(target, 80)) }
}

/// `item` as the log has it, in one redacted line.
fn cited(item: &Item) -> String {
    match (item.kind.as_str(), &item.call) {
        ("tool", Some(c)) => {
            let output = c.output.as_deref().map(|o| one_line(o, EVIDENCE_MAX)).filter(|o| !o.is_empty());
            format!("{} → {}{}", shown(&c.name, &acted_on(&c.detail)), c.status, output.map(|o| format!(": {o}")).unwrap_or_default())
        }
        ("ask", _) => format!("Asked to run {} → {}", one_line(&asked(item), EVIDENCE_MAX), item.answer),
        ("user", _) => format!("Owner: {}", one_line(&item.text, EVIDENCE_MAX)),
        _ => one_line(&item.text, EVIDENCE_MAX),
    }
}

fn found(item: &Item, kind: Kind, text: String) -> Finding {
    Finding { item_ids: vec![item.id.clone()], at: item.ts, kind, text, evidence: vec![cited(item)], observed: true }
}

/// `d`'s session read from `items` (seq order): those between when it was created and when it settled.
pub fn review(d: &Delegation, items: &[Item]) -> Review {
    let items: Vec<&Item> = items.iter().filter(|i| i.ts >= d.created_at && (d.settled_at == 0 || i.ts <= d.settled_at)).collect();
    let brief = items.iter().position(|i| i.kind == "user");
    let goal = brief.map_or_else(|| d.title.clone(), |b| one_line(&items[b].text, LESSON_MAX));
    let summary =
        if d.summary.is_empty() { items.iter().rev().find(|i| !i.error.is_empty()).map(|i| i.error.clone()).unwrap_or_default() } else { d.summary.clone() };
    let mut review = Review { goal, status: d.status.clone(), summary: one_line(&summary, LESSON_MAX), findings: Vec::new(), recommendations: Vec::new() };
    if items.is_empty() {
        review.findings.push(Finding { item_ids: Vec::new(), at: 0, kind: Kind::NoLog, text: NO_LOG.into(), evidence: Vec::new(), observed: true });
        return review;
    }

    let mut found_at: Vec<(usize, Finding)> = Vec::new();
    let mut failures: Vec<((&str, String), Vec<usize>)> = Vec::new();
    for (ix, item) in items.iter().enumerate() {
        match (item.kind.as_str(), &item.call) {
            ("tool", Some(call)) if call.status == "error" => {
                let key = (call.name.as_str(), acted_on(&call.detail));
                match failures.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, at)) => at.push(ix),
                    None => failures.push((key, vec![ix])),
                }
            }
            ("ask", _) if matches!(item.answer.as_str(), "once" | "always") => {
                let text = format!("Allowed {}: {}", item.answer, one_line(&asked(item), 120));
                found_at.push((ix, found(item, Kind::Approval, text)));
            }
            ("ask", _) if item.answer == "denied" => {
                found_at.push((ix, found(item, Kind::Denied, format!("Denied: {}", one_line(&asked(item), 120)))));
            }
            ("user", _) if Some(ix) != brief && item.origin.is_empty() && !is_approval(&item.text) => {
                let said = one_line(&item.text, LESSON_MAX);
                found_at.push((ix, found(item, Kind::Correction, format!("Owner said: {said}"))));
                review.recommendations.push(Recommendation {
                    text: format!("Remember: {said}"),
                    lesson: Some(Lesson { text: said, quote: redact(item.text.trim()).chars().take(QUOTE_MAX).collect(), from: item.id.clone() }),
                });
            }
            _ => {}
        }
    }

    for ((tool, target), at) in &failures {
        let first = items[at[0]];
        let what = shown(tool, target);
        let (kind, mut text) = if at.len() > 1 {
            review.recommendations.push(Recommendation { text: format!("Find out why {what} keeps failing before running it again"), lesson: None });
            (Kind::Repeated, format!("Repeated failure ×{}: {what}", at.len()))
        } else {
            (Kind::Failed, format!("Failed: {what}"))
        };
        if let Some(output) = first.call.as_ref().and_then(|c| c.output.as_deref()).map(|o| one_line(o, OUTPUT_MAX)).filter(|o| !o.is_empty()) {
            text = format!("{text} ({output})");
        }
        let item_ids = at.iter().map(|&i| items[i].id.clone()).collect();
        let evidence = at.iter().map(|&i| cited(items[i])).collect();
        found_at.push((at[0], Finding { item_ids, at: first.ts, kind, text, evidence, observed: true }));
        let last = at[at.len() - 1];
        let worked = items
            .iter()
            .enumerate()
            .skip(last + 1)
            .find(|(_, i)| i.call.as_ref().is_some_and(|c| c.status == "ok" && c.name == *tool && acted_on(&c.detail) == *target));
        if let Some((ix, item)) = worked {
            found_at.push((ix, found(item, Kind::Succeeded, format!("Then it worked: {what}"))));
        }
    }
    found_at.sort_by_key(|(ix, _)| *ix);
    review.findings = found_at.into_iter().map(|(_, f)| f).collect();
    review
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn items(v: serde_json::Value) -> Vec<Item> {
        serde_json::from_value(v).unwrap()
    }

    fn worker() -> Delegation {
        Delegation {
            task_id: "t1".into(),
            child_id: "w1".into(),
            title: "Fix the cart".into(),
            status: "completed".into(),
            created_at: 100,
            settled_at: 900,
            summary: "Fixed it".into(),
            ..Default::default()
        }
    }

    fn kinds(r: &Review) -> Vec<Kind> {
        r.findings.iter().map(|f| f.kind).collect()
    }

    fn user(id: &str, ts: i64, text: &str) -> serde_json::Value {
        json!({"id": id, "ts": ts, "kind": "user", "text": text})
    }

    fn bash(id: &str, ts: i64, command: &str, status: &str, output: &str) -> serde_json::Value {
        json!({"id": id, "ts": ts, "kind": "tool", "call": {"toolUseId": id, "name": "Bash", "status": status, "output": output, "detail": {"kind": "bash", "command": command}}})
    }

    #[test]
    fn two_failed_attempts_then_a_working_one_read_in_order_with_their_items() {
        let r = review(
            &worker(),
            &items(json!([
                user("u1", 100, "Fix the cart total"),
                bash("t1", 200, "cargo test", "error", "assertion failed"),
                bash("t2", 300, "cargo build", "error", "no such crate"),
                bash("t3", 400, "cargo test", "ok", "ok"),
            ])),
        );
        assert_eq!((r.goal.as_str(), r.status.as_str(), r.summary.as_str()), ("Fix the cart total", "completed", "Fixed it"));
        assert_eq!(kinds(&r), [Kind::Failed, Kind::Failed, Kind::Succeeded]);
        assert_eq!(r.findings[0].item_ids, ["t1"]);
        assert_eq!(r.findings[1].item_ids, ["t2"]);
        assert_eq!(r.findings[2].item_ids, ["t3"]);
        assert_eq!(r.findings[0].text, "Failed: Bash cargo test (assertion failed)");
        assert_eq!(r.findings[0].evidence, ["Bash cargo test → error: assertion failed"]);
        assert_eq!(r.findings[2].evidence, ["Bash cargo test → ok: ok"]);
        assert_eq!(r.findings[0].at, 200);
        assert!(r.findings.iter().all(|f| f.observed));
        assert!(r.recommendations.is_empty(), "a failure seen once backs no recommendation");
    }

    #[test]
    fn the_same_call_failing_twice_is_one_repeated_failure_listing_each_item() {
        let r = review(
            &worker(),
            &items(json!([
                user("u1", 100, "Fix the cart total"),
                bash("t1", 200, "cargo test", "error", "boom"),
                bash("t2", 300, "cargo test", "error", "boom"),
                bash("t3", 400, "cargo test", "error", "boom"),
            ])),
        );
        assert_eq!(kinds(&r), [Kind::Repeated]);
        assert_eq!(r.findings[0].item_ids, ["t1", "t2", "t3"]);
        assert_eq!(r.findings[0].evidence.len(), 3, "each attempt shows its own line");
        assert!(r.findings[0].text.starts_with("Repeated failure ×3: Bash cargo test"));
        assert_eq!(r.recommendations.len(), 1);
        assert_eq!(r.recommendations[0].lesson, None, "a repeated failure is advice, not a lesson to remember");
    }

    #[test]
    fn an_approval_is_not_a_correction_but_a_later_owner_message_is() {
        let r = review(
            &worker(),
            &items(json!([
                user("u1", 100, "Fix the cart total"),
                {"id": "a1", "ts": 200, "kind": "ask", "toolName": "Bash", "answer": "once", "detail": {"command": "rm build"}},
                {"id": "a2", "ts": 250, "kind": "ask", "toolName": "Bash", "answer": "denied", "detail": {"command": "git push"}},
                user("u2", 300, "Yes, go ahead!"),
                user("u2b", 350, "Looks good, thanks"),
                user("u3", 400, "Always add a regression test\nfor bug fixes"),
            ])),
        );
        assert_eq!(kinds(&r), [Kind::Approval, Kind::Denied, Kind::Correction]);
        assert_eq!(r.findings[0].text, "Allowed once: rm build");
        assert_eq!(r.findings[2].item_ids, ["u3"]);
        assert_eq!(r.findings[1].evidence, ["Asked to run git push → denied"]);
        assert_eq!(r.findings[2].evidence, ["Owner: Always add a regression test for bug fixes"]);
        let lesson = r.recommendations[0].lesson.as_ref().unwrap();
        assert_eq!(
            (lesson.text.as_str(), lesson.quote.as_str(), lesson.from.as_str()),
            ("Always add a regression test for bug fixes", "Always add a regression test\nfor bug fixes", "u3")
        );
    }

    #[test]
    fn a_message_pocketd_wrote_is_not_a_correction() {
        let r =
            review(&worker(), &items(json!([user("u1", 100, "Fix it"), {"id": "u2", "ts": 200, "kind": "user", "origin": "question", "text": "Use pnpm"}])));
        assert!(r.findings.is_empty());
    }

    #[test]
    fn a_session_with_no_log_says_so_and_recommends_nothing() {
        let r = review(&worker(), &[]);
        assert_eq!(kinds(&r), [Kind::NoLog]);
        assert_eq!(r.findings[0].text, "No log for this session: nothing to review");
        assert!(r.findings[0].item_ids.is_empty() && r.findings[0].observed);
        assert!(r.recommendations.is_empty());
        let other_session = items(json!([user("u1", 10, "Earlier session"), user("u2", 1000, "Later session")]));
        assert_eq!(kinds(&review(&worker(), &other_session)), [Kind::NoLog], "items outside the worker's span are not its log");
    }

    #[test]
    fn a_clean_session_ends_without_findings_or_recommendations() {
        let r = review(
            &worker(),
            &items(json!([user("u1", 100, "Fix it"), bash("t1", 200, "cargo test", "ok", "ok"), {"id": "b1", "ts": 300, "kind": "assistant", "text": "Done"}])),
        );
        assert!(r.findings.is_empty() && r.recommendations.is_empty());
    }

    #[test]
    fn a_failed_worker_without_a_summary_reads_the_error_its_log_ends_on() {
        let d = Delegation { status: "failed".into(), summary: String::new(), ..worker() };
        let r = review(&d, &items(json!([user("u1", 100, "Fix it"), {"id": "r1", "ts": 200, "kind": "result", "error": "rate limited"}])));
        assert_eq!((r.status.as_str(), r.summary.as_str()), ("failed", "rate limited"));
    }

    #[test]
    fn credentials_never_reach_a_finding_a_lesson_or_the_goal() {
        let r = review(
            &worker(),
            &items(json!([
                user("u1", 100, "Deploy with ghp_abcdefghijklmnopqrstuvwxyz0123"),
                bash("t1", 200, "curl -H 'Authorization: Bearer abc123def456' https://x", "error", "denied for sk-abcdefghijklmnopqrstuv"),
                user("u2", 300, "Never use password=hunter2 in scripts"),
            ])),
        );
        let all = format!("{r:?}");
        for secret in ["ghp_abcdef", "abc123def456", "sk-abcdef", "hunter2"] {
            assert!(!all.contains(secret), "{secret} leaked: {all}");
        }
        assert!(all.contains("[redacted]"));
    }

    #[test]
    fn a_private_key_block_is_redacted_whole() {
        assert_eq!(redact("key -----BEGIN RSA PRIVATE KEY-----\nMIIabc\n-----END RSA PRIVATE KEY----- end"), "key [redacted] end");
    }

    #[test]
    fn a_correction_is_clipped_to_one_line_of_at_most_300_characters() {
        let r = review(&worker(), &items(json!([user("u1", 100, "Fix it"), user("u2", 200, &"word ".repeat(200))])));
        let lesson = r.recommendations[0].lesson.as_ref().unwrap();
        assert_eq!(lesson.text.chars().count(), 300);
        assert!(!lesson.text.contains('\n') && lesson.text.ends_with('…'));
    }
}
