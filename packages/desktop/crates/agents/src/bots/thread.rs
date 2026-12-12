//! A bot's chat as its conversation reads: the owner's messages and the bot's replies, the cards it shows (workers,
//! what they delivered, a question, a file, a connector or automation it asks for, a bot it proposes), and the lines
//! that say what happened. Tool calls, thinking and todos stay out of it.

use crate::Item;
use crate::bots::PrRef;
use crate::delegations::Delegation;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    /// The seq of the item it shows, for placing the "New messages" line.
    pub seq: i64,
    /// Unix ms.
    pub at: i64,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Owner {
        text: String,
    },
    Bot {
        text: String,
        /// What set its turn going, when not the owner.
        via: Option<Via>,
        /// Still streaming.
        live: bool,
    },
    /// A line saying what happened, `icon` before it; `text` may hold `**bold**`.
    Act {
        icon: &'static str,
        text: String,
    },
    /// The bot worked this long on a turn with tool calls.
    Worked {
        ms: i64,
    },
    /// Where one of its earlier home chats ends and the next starts.
    NewChat,
    /// The workers the bot started together, by task id.
    Workers {
        tasks: Vec<String>,
    },
    /// A worker finished, failed or asks.
    Delivered {
        outcome: Outcome,
        title: String,
        question: String,
        task_id: String,
        child_id: String,
        pr: Option<PrRef>,
    },
    /// The bot asks the owner, with options to pick.
    Question {
        question: String,
        options: Vec<String>,
        open: bool,
    },
    Failed {
        text: String,
    },
    Connector {
        name: String,
        reason: String,
    },
    File {
        bot_id: String,
        file_id: String,
        name: String,
        size: u64,
    },
    Proposal {
        draft: String,
    },
    Automation {
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Via {
    /// An automation woke it: the first line of the wake's prompt.
    Wake(String),
    /// Another bot handed the work over.
    HandOff(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed,
    Asks,
}

/// What pocketd's wake prompt says to open a reply with when it found nothing (automation.QuietAsk).
const QUIET_ASK: &str = "starts with “Quiet:”";
/// Shorter turns don't say how long the bot worked.
const WORKED_FROM_MS: i64 = 10_000;

/// The draft a proposal call made: its result's `draftId`, else the first `drf_` token in it.
pub fn draft_id(output: &str) -> Option<String> {
    let parsed = serde_json::from_str::<Value>(output.trim()).ok().and_then(|v| v.get("draftId").and_then(Value::as_str).map(str::to_string));
    parsed.or_else(|| output.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).find(|t| t.starts_with("drf_") && t.len() > 4).map(str::to_string))
}

/// Replies this close together are one message streamed in parts; further apart, each is its own.
const JOIN_WITHIN_MS: i64 = 5_000;

fn quiet(prompt: &str, reply: &str) -> bool {
    let reply = reply.trim();
    let says = reply.get(..5).is_some_and(|w| w.eq_ignore_ascii_case("quiet")) && reply[5..].starts_with(':') && !reply.contains('\n');
    says && prompt.contains(QUIET_ASK)
}

fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let line = line.trim_start_matches('#').trim();
    if line.chars().count() > 60 { format!("{}…", line.chars().take(59).collect::<String>()) } else { line.to_string() }
}

/// `items` (seq order) folded into the bot chat's entries; `delegations` place the workers where they started.
pub fn fold(items: &[Item], delegations: &[Delegation]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut tools: HashMap<String, usize> = HashMap::new();
    let (mut via, mut prompt, mut busy, mut open) = (None::<Via>, String::new(), false, false);
    let mut joinable = false;
    for item in items.iter().filter(|i| i.parent_tool_use_id.as_deref().is_none_or(str::is_empty)) {
        let entry = |kind: Kind| Entry { id: item.id.clone(), seq: item.seq, at: item.ts, kind };
        let before = out.len();
        match item.kind.as_str() {
            "chat_break" => {
                out.push(entry(Kind::NewChat));
                (via, busy, open) = (None, false, false);
            }
            "user" => {
                (busy, open) = (false, true);
                prompt = item.text.clone();
                via = None;
                if item.is_handoff() {
                    let from = if item.from.is_empty() { "A bot".to_string() } else { item.from.clone() };
                    out.push(entry(Kind::Act { icon: "corner-down-right", text: format!("**{from}** handed this over: {}", first_line(&item.text)) }));
                    via = Some(Via::HandOff(from));
                } else if item.origin == "wake" {
                    via = Some(Via::Wake(first_line(&item.text)));
                } else if item.origin.is_empty() {
                    out.push(entry(Kind::Owner { text: item.text.clone() }));
                }
            }
            "assistant" if item.text.trim().is_empty() || quiet(&prompt, &item.text) => {}
            "assistant" => {
                if joinable
                    && let Some(Entry { kind: Kind::Bot { text, .. }, at, .. }) = out.last_mut()
                    && item.ts - *at <= JOIN_WITHIN_MS
                {
                    text.push_str("\n\n");
                    text.push_str(item.text.trim());
                } else {
                    out.push(entry(Kind::Bot { text: item.text.trim().to_string(), via: via.take(), live: false }));
                }
            }
            "tool" => {
                busy = true;
                let Some(call) = &item.call else { continue };
                let key = if call.tool_use_id.is_empty() { item.id.clone() } else { call.tool_use_id.clone() };
                let kind = if call.name == "AskUserQuestion" {
                    let q = call.detail.questions();
                    q.first().map(|q| Kind::Question {
                        question: q.question.clone(),
                        options: q.options.iter().map(|o| o.label.clone()).collect(),
                        open: call.status == "running",
                    })
                } else if call.name.ends_with("propose_bot") && call.status != "error" {
                    call.output.as_deref().and_then(draft_id).map(|draft| Kind::Proposal { draft })
                } else if call.name.ends_with("__schedule_task") && call.status == "ok" {
                    let saved = call.output.as_deref().and_then(|o| serde_json::from_str::<Value>(o.trim()).ok());
                    saved.and_then(|v| v.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(|id| Kind::Automation { id: id.to_string() }))
                } else {
                    None
                };
                if let Some(kind) = kind {
                    match tools.get(&key) {
                        Some(&ix) => out[ix].kind = kind,
                        None => {
                            tools.insert(key, out.len());
                            out.push(entry(kind));
                        }
                    }
                }
            }
            "delivery" => {
                let outcome = match item.outcome.as_str() {
                    "failed" => Outcome::Failed,
                    "asks" => Outcome::Asks,
                    _ => Outcome::Done,
                };
                let at = |list: &[String], i: usize| list.get(i).cloned().unwrap_or_default();
                for i in 0..item.child_ids.len() {
                    let task_id = at(&item.task_ids, i);
                    let pr = item.prs.iter().find(|p| p.task_id == task_id).map(|p| PrRef { repo: p.repo.clone(), number: p.number });
                    out.push(Entry {
                        id: format!("{}-{i}", item.id),
                        seq: item.seq,
                        at: item.ts,
                        kind: Kind::Delivered {
                            outcome,
                            title: at(&item.titles, i),
                            question: item.question.clone(),
                            task_id,
                            child_id: item.child_ids[i].clone(),
                            pr,
                        },
                    });
                }
            }
            "connector_request" => out.push(entry(Kind::Connector { name: item.name.clone(), reason: item.reason.clone() })),
            "file" => out.push(entry(Kind::File { bot_id: item.bot_id.clone(), file_id: item.file_id.clone(), name: item.name.clone(), size: item.size })),
            "notice" if item.created => out.push(entry(Kind::Act { icon: "sparkle", text: item.text.clone() })),
            "notice" if item.text.starts_with("Switched from ") => out.push(entry(Kind::Act { icon: "replace", text: item.text.clone() })),
            "notice" if !item.error.is_empty() => out.push(entry(Kind::Failed { text: item.error.clone() })),
            "notice" if !item.text.trim().is_empty() => out.push(entry(Kind::Act { icon: "info", text: item.text.clone() })),
            "result" => {
                if !item.ok && !item.error.is_empty() {
                    out.push(entry(Kind::Failed { text: item.error.clone() }));
                } else if busy && item.duration_ms >= WORKED_FROM_MS {
                    out.push(entry(Kind::Worked { ms: item.duration_ms }));
                }
                (busy, open, via) = (false, false, None);
            }
            _ => {}
        }
        // Replies run together into one message until something else shows between them.
        joinable = match out.get(before..).and_then(<[Entry]>::last) {
            Some(Entry { kind: Kind::Bot { .. }, .. }) => true,
            Some(_) => false,
            None => joinable && item.kind != "user",
        };
    }
    if open && let Some(Entry { kind: Kind::Bot { live, .. }, .. }) = out.last_mut() {
        *live = true;
    }
    place_workers(&mut out, delegations);
    out
}

/// Each run of delegations that starts between the same two entries, as one Workers entry there.
fn place_workers(out: &mut Vec<Entry>, delegations: &[Delegation]) {
    let mut at: Vec<(usize, Vec<&Delegation>)> = Vec::new();
    for d in delegations {
        let ix = out.iter().position(|e| e.at > d.created_at && !matches!(e.kind, Kind::Delivered { .. })).unwrap_or(out.len());
        match at.last_mut() {
            Some((i, group)) if *i == ix => group.push(d),
            _ => at.push((ix, vec![d])),
        }
    }
    for (ix, group) in at.into_iter().rev() {
        let seq = ix.checked_sub(1).and_then(|i| out.get(i)).map_or(0, |e| e.seq);
        let entry = Entry {
            id: format!("workers-{}", group[0].task_id),
            seq,
            at: group[0].created_at,
            kind: Kind::Workers { tasks: group.iter().map(|d| d.task_id.clone()).collect() },
        };
        out.insert(ix, entry);
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Via, draft_id, fold};
    use crate::Item;
    use serde_json::json;

    fn items(v: serde_json::Value) -> Vec<Item> {
        let mut list: Vec<Item> = serde_json::from_value(v).unwrap();
        for (i, it) in list.iter_mut().enumerate() {
            it.seq = i as i64;
            if it.id.is_empty() {
                it.id = format!("i{i}");
            }
        }
        list
    }

    #[test]
    fn a_wake_heads_the_reply_and_tool_calls_stay_out_of_sight() {
        let t = fold(
            &items(json!([
                {"kind": "user", "origin": "wake", "text": "Morning bug digest\n\nRead Sentry."},
                {"kind": "assistant", "text": "Reading."},
                {"kind": "tool", "call": {"toolUseId": "t1", "name": "Bash", "status": "ok"}},
                {"kind": "assistant", "text": "3 new issues."},
                {"kind": "result", "ok": true, "durationMs": 20000},
            ])),
            &[],
        );
        let kinds: Vec<&Kind> = t.iter().map(|e| &e.kind).collect();
        assert_eq!(kinds.len(), 2);
        assert_eq!(kinds[0], &Kind::Bot { text: "Reading.\n\n3 new issues.".into(), via: Some(Via::Wake("Morning bug digest".into())), live: false });
        assert_eq!(kinds[1], &Kind::Worked { ms: 20000 });
    }

    #[test]
    fn the_draft_id_comes_from_the_tools_result_or_the_first_draft_token_in_it() {
        assert_eq!(draft_id(r#"{"draftId":"drf_ab12"}"#), Some("drf_ab12".into()));
        assert_eq!(draft_id("Proposed drf_zz9 for the owner."), Some("drf_zz9".into()));
        assert_eq!(draft_id("no draft here"), None);
    }
}
