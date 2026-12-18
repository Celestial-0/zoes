//! A bot's chat as its conversation reads: the owner's messages and the bot's replies, the cards it shows (workers,
//! what they delivered, a question, a file, a connector or automation it asks for, a bot it proposes), and the lines
//! that say what happened. Tool calls, thinking and todos stay out of it.

use crate::bots::PrRef;
use crate::delegations::Delegation;
use crate::{Item, ItemFile};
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
    /// The items joined into it after its own, whose marks show on it.
    pub joined: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Owner {
        text: String,
        reply: Option<Quote>,
        files: Vec<ItemFile>,
    },
    Bot {
        text: String,
        /// What set its turn going, when not the owner.
        via: Option<Via>,
        /// Still streaming.
        live: bool,
        /// Its turn was stopped.
        stopped: bool,
    },
    /// Bot `bot` (an id) stopped this chat's turn.
    StoppedBy {
        bot: String,
    },
    /// This bot handed work to bot `to` (an id), told `brief`; `state` is working, done, failed or stopped.
    HandOff {
        task_id: String,
        to: String,
        brief: String,
        state: String,
        started_at: i64,
    },
    /// Work another bot handed this one: `from` is its name, `bot` its id when pocketd said it.
    Brief {
        from: String,
        bot: Option<String>,
        brief: String,
    },
    /// A line saying what happened, `icon` before it; `text` may hold `**bold**`.
    Act {
        icon: &'static str,
        text: String,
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
    /// The bot asks the owner its questions, each with options to pick; `output` holds the answers once given.
    Question {
        questions: Vec<crate::Question>,
        output: String,
        open: bool,
    },
    /// A permission the bot asks for: what it would run, the answer once given ("once", "always", "denied", "gone"),
    /// and its place among those open, when several are.
    Ask {
        request_id: String,
        command: String,
        answer: String,
        of: Option<(u32, u32)>,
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
    /// A bot this one made with `create_bot`, and the first message it sent it.
    Messaged {
        bot_id: String,
        name: String,
        text: String,
    },
    Automation {
        id: String,
    },
}

/// The message an owner's message replies to: its entry's id, which may not be loaded, and a line of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub id: String,
    pub snippet: String,
    /// The chat and item it replies to as pocketd names them, which `id` may have been joined away from.
    pub to: (String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Via {
    /// An automation woke it: the first line of the wake's prompt.
    Wake(String),
    /// Another bot handed the work over.
    HandOff(String),
    /// Another bot reports back on work handed to it: its id.
    Report(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    Failed,
    Asks,
}

/// What pocketd's wake prompt says to open a reply with when it found nothing (automation.QuietAsk).
const QUIET_ASK: &str = "starts with “Quiet:”";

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

/// What an ask would do, as its card shows it: the command, else the path, query or name it acts on.
pub fn asked(item: &Item) -> String {
    let d = &item.detail;
    [&d.command, &d.path, &d.query, &d.name].into_iter().find(|t| !t.trim().is_empty()).cloned().unwrap_or_else(|| item.tool_name.clone())
}

/// `items` (seq order) folded into the bot chat's entries; `delegations` place the workers where they started.
pub fn fold(items: &[Item], delegations: &[Delegation]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut delivered = std::collections::HashSet::new();
    let mut tools: HashMap<String, usize> = HashMap::new();
    let (mut via, mut prompt, mut open) = (None::<Via>, String::new(), false);
    let mut joinable = false;
    // Which entry each item shows in, so a reply finds the message it answers even when joined into one before it.
    let mut shown_in: HashMap<String, String> = HashMap::new();
    let mut turn = 0;
    for item in items.iter().filter(|i| i.parent_tool_use_id.as_deref().is_none_or(str::is_empty)) {
        let entry = |kind: Kind| Entry { id: item.id.clone(), seq: item.seq, at: item.ts, kind, joined: Vec::new() };
        let before = out.len();
        match item.kind.as_str() {
            "chat_break" => {
                out.push(entry(Kind::NewChat));
                (via, open) = (None, false);
            }
            "user" => {
                open = true;
                prompt = item.text.clone();
                via = None;
                turn = out.len();
                if item.is_handoff() {
                    let from = if item.from.is_empty() { "A bot".to_string() } else { item.from.clone() };
                    match item.via.as_ref().filter(|v| v.kind == "handoff") {
                        // The brief card says who handed it over, so the reply needs no line saying so.
                        Some(v) => out.push(entry(Kind::Brief { from, bot: Some(v.from.clone()), brief: v.brief.clone() })),
                        // A hand-off to a bot on a linked host comes with no via.
                        None => {
                            out.push(entry(Kind::Act { icon: "corner-down-right", text: format!("**{from}** handed this over: {}", first_line(&item.text)) }));
                            via = Some(Via::HandOff(from));
                        }
                    }
                } else if item.origin == "wake" {
                    via = (!item.text.starts_with("Delegated task ") && !item.text.starts_with("Delegated tasks ")).then(|| Via::Wake(first_line(&item.text)));
                } else if item.origin.is_empty() {
                    let reply = item.reply_to.as_ref().map(|r| {
                        let earlier = format!("{}:{}", r.agent_id, r.item_id);
                        let id = shown_in.get(&earlier).or_else(|| shown_in.get(&r.item_id)).cloned().unwrap_or(earlier);
                        Quote { id, snippet: r.snippet.clone(), to: (r.agent_id.clone(), r.item_id.clone()) }
                    });
                    out.push(entry(Kind::Owner { text: item.text.clone(), reply, files: item.files.clone() }));
                }
            }
            "report" if !item.text.trim().is_empty() => {
                let from = item.via.as_ref().map(|v| v.from.clone()).unwrap_or_default();
                out.push(entry(Kind::Bot { text: item.text.trim().to_string(), via: Some(Via::Report(from)), live: false, stopped: false }));
            }
            "handoff" => out.push(entry(Kind::HandOff {
                task_id: item.task_id.clone(),
                to: item.to.clone(),
                brief: item.brief.clone(),
                state: item.state.clone(),
                started_at: item.started_at,
            })),
            "assistant" if item.text.trim().is_empty() || quiet(&prompt, &item.text) => {}
            "assistant" => {
                if joinable
                    && let Some(Entry { kind: Kind::Bot { text, .. }, at, joined, .. }) = out.last_mut()
                    && item.ts - *at <= JOIN_WITHIN_MS
                {
                    text.push_str("\n\n");
                    text.push_str(item.text.trim());
                    joined.push(item.id.clone());
                } else {
                    out.push(entry(Kind::Bot { text: item.text.trim().to_string(), via: via.take(), live: false, stopped: false }));
                }
            }
            "tool" => {
                let Some(call) = &item.call else { continue };
                let key = if call.tool_use_id.is_empty() { item.id.clone() } else { call.tool_use_id.clone() };
                let kind = if call.name == "AskUserQuestion" {
                    let questions = call.detail.questions();
                    (!questions.is_empty()).then(|| Kind::Question {
                        questions,
                        output: if call.status == "ok" { call.output.clone().unwrap_or_default() } else { String::new() },
                        open: call.status == "running",
                    })
                } else if (call.name.ends_with("propose_bot") || call.name.ends_with("suggest_memory")) && call.status != "error" {
                    call.output.as_deref().and_then(draft_id).map(|draft| Kind::Proposal { draft })
                } else if call.name.ends_with("__create_bot") && call.status == "ok" {
                    let made = call.output.as_deref().and_then(|o| serde_json::from_str::<Value>(o.trim()).ok());
                    let input = &call.detail.input;
                    made.and_then(|v| v.get("botId").and_then(Value::as_str).map(str::to_string)).map(|bot_id| Kind::Messaged {
                        bot_id,
                        name: input.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
                        text: input.get("firstMessage").and_then(Value::as_str).unwrap_or_default().to_string(),
                    })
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
                    if outcome != Outcome::Asks && !task_id.is_empty() && !delivered.insert(task_id.clone()) {
                        continue;
                    }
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
                        joined: Vec::new(),
                    });
                }
            }
            "ask" => out.push(entry(Kind::Ask {
                request_id: item.request_id.clone(),
                command: asked(item),
                answer: item.answer.clone(),
                of: item.of.map(|o| (o.n, o.total)),
            })),
            "connector_request" => out.push(entry(Kind::Connector { name: item.name.clone(), reason: item.reason.clone() })),
            "file" => out.push(entry(Kind::File { bot_id: item.bot_id.clone(), file_id: item.file_id.clone(), name: item.name.clone(), size: item.size })),
            "notice" if item.created => out.push(entry(Kind::Act { icon: "sparkle", text: item.text.clone() })),
            "notice" if item.is_harness_switch() => (via, open, joinable) = (None, false, false),
            "notice" if !item.error.is_empty() => out.push(entry(Kind::Failed { text: item.error.clone() })),
            "notice" if !item.text.trim().is_empty() => out.push(entry(Kind::Act { icon: "info", text: item.text.clone() })),
            "result" => {
                if let Some(stopped) = &item.stopped {
                    let from = turn.min(out.len());
                    match out[from..].iter_mut().rev().find_map(|e| match &mut e.kind {
                        Kind::Bot { stopped, via, .. } if !matches!(via, Some(Via::Report(_))) => Some(stopped),
                        _ => None,
                    }) {
                        Some(said) => *said = true,
                        None => out.push(entry(Kind::Act { icon: "stop", text: "Stopped".into() })),
                    }
                    if stopped.by != "owner" && !stopped.by.is_empty() {
                        out.push(entry(Kind::StoppedBy { bot: stopped.by.clone() }));
                    }
                } else if !item.ok && !item.error.is_empty() {
                    out.push(entry(Kind::Failed { text: item.error.clone() }));
                }
                (open, via) = (false, None);
            }
            _ => {}
        }
        if let Some(e) = out.get(before..).and_then(<[Entry]>::last).or_else(|| out.last().filter(|_| joinable && item.kind == "assistant")) {
            shown_in.insert(item.id.clone(), e.id.clone());
        }
        // Replies run together into one message until something else shows between them.
        joinable = match out.get(before..).and_then(<[Entry]>::last) {
            Some(Entry { kind: Kind::Bot { via, .. }, .. }) => !matches!(via, Some(Via::Report(_))),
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
    for d in crate::delegations::threads(delegations) {
        let ix = out.iter().position(|e| e.at > d.created_at || matches!(&e.kind,Kind::Delivered{task_id,..} if *task_id==d.task_id)).unwrap_or(out.len());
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
            joined: Vec::new(),
        };
        out.insert(ix, entry);
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, Quote, Via, draft_id, fold};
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
    fn repeated_delivery_keeps_the_request_and_one_result_per_task() {
        let events = items(json!([
            {"kind":"delivery","outcome":"asks","taskIds":["t"],"childIds":["w"]},
            {"kind":"delivery","outcome":"done","taskIds":["t"],"childIds":["w"]},
            {"kind":"delivery","outcome":"done","taskIds":["t"],"childIds":["w"]},
            {"kind":"delivery","outcome":"done","taskIds":["follow"],"childIds":["w"]}
        ]));
        let entries = fold(&events, &[]);
        assert_eq!(entries.len(), 3);
        assert!(matches!(entries[0].kind, Kind::Delivered { outcome: super::Outcome::Asks, .. }));
        assert!(matches!(&entries[2].kind,Kind::Delivered{task_id,..} if task_id=="follow"));
    }

    #[test]
    fn worker_reports_do_not_repeat_the_internal_wake_prompt() {
        let events = items(json!([
            {"kind":"user","origin":"wake","text":"Delegated task t reached a terminal state."},
            {"kind":"assistant","text":"Finished."},
            {"kind":"result","ok":true}
        ]));
        assert!(matches!(&fold(&events, &[])[0].kind, Kind::Bot { via: None, text, .. } if text == "Finished."));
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
        assert_eq!(kinds.len(), 1);
        assert_eq!(
            kinds[0],
            &Kind::Bot { text: "Reading.\n\n3 new issues.".into(), via: Some(Via::Wake("Morning bug digest".into())), live: false, stopped: false }
        );
    }

    #[test]
    fn the_draft_id_comes_from_the_tools_result_or_the_first_draft_token_in_it() {
        assert_eq!(draft_id(r#"{"draftId":"drf_ab12"}"#), Some("drf_ab12".into()));
        assert_eq!(draft_id("Proposed drf_zz9 for the owner."), Some("drf_zz9".into()));
        assert_eq!(draft_id("no draft here"), None);
    }

    #[test]
    fn a_suggested_lesson_shows_as_a_proposal_unless_the_call_failed() {
        let call = |status: &str| {
            fold(
                &items(
                    json!([{"kind": "tool", "call": {"toolUseId": "t1", "name": "mcp__zoes__suggest_memory", "status": status, "output": "{\"draftId\":\"drf_m1\",\"status\":\"open\"}"}}]),
                ),
                &[],
            )
        };
        assert_eq!(call("ok")[0].kind, Kind::Proposal { draft: "drf_m1".into() });
        assert!(call("error").is_empty());
    }

    #[test]
    fn a_reply_points_at_the_message_its_item_was_joined_into() {
        let t = fold(
            &items(json!([
                {"kind": "assistant", "id": "b1", "ts": 1000, "text": "Two failures."},
                {"kind": "assistant", "id": "b2", "ts": 2000, "text": "Opened #809."},
                {"kind": "result", "ok": true},
                {"kind": "user", "id": "u1", "text": "Why?", "replyTo": {"agentId": "a1", "itemId": "b2", "snippet": "Opened #809."}},
                {"kind": "user", "id": "u2", "text": "And?", "replyTo": {"agentId": "a0", "itemId": "x9", "snippet": "Gone"}},
            ])),
            &[],
        );
        let replies: Vec<Option<Quote>> = t.iter().filter_map(|e| if let Kind::Owner { reply, .. } = &e.kind { Some(reply.clone()) } else { None }).collect();
        assert_eq!(t[0].joined, ["b2"], "a mark on the joined item still finds the message");
        assert_eq!(replies[0], Some(Quote { id: "b1".into(), snippet: "Opened #809.".into(), to: ("a1".into(), "b2".into()) }));
        assert_eq!(
            replies[1],
            Some(Quote { id: "a0:x9".into(), snippet: "Gone".into(), to: ("a0".into(), "x9".into()) }),
            "one not loaded is named as the merged chat would name it"
        );
    }

    #[test]
    fn a_stopped_turn_marks_its_last_reply_and_a_bot_that_stopped_it_says_so() {
        let t = fold(
            &items(json!([
                {"kind": "user", "text": "Look at the"},
                {"kind": "assistant", "text": "Looking at the"},
                {"kind": "result", "ok": false, "stopped": {"by": "bot-echo"}},
                {"kind": "user", "text": "Again"},
                {"kind": "result", "ok": false, "stopped": {"by": "owner"}},
            ])),
            &[],
        );
        let kinds: Vec<&Kind> = t.iter().map(|e| &e.kind).collect();
        assert!(matches!(kinds[1], Kind::Bot { stopped: true, .. }));
        assert_eq!(kinds[2], &Kind::StoppedBy { bot: "bot-echo".into() });
        assert_eq!(kinds[4], &Kind::Act { icon: "stop", text: "Stopped".into() }, "a turn stopped before it said anything still says it stopped");
        assert_eq!(kinds.len(), 5);
    }

    #[test]
    fn hand_offs_show_as_a_line_a_brief_and_a_report_from_the_other_bot() {
        let t = fold(
            &items(json!([
                {"kind": "handoff", "id": "h1", "taskId": "task2", "to": "bot-2", "brief": "Review PR 809", "state": "working", "startedAt": 8},
                {"kind": "report", "text": "Looks good.", "via": {"kind": "report", "from": "bot-2", "taskId": "task2"}},
                {"kind": "user", "origin": "handoff", "from": "Reviewer", "text": "Check the sitemap", "via": {"kind": "handoff", "from": "bot-3", "brief": "Check the sitemap"}},
                {"kind": "user", "origin": "handoff", "from": "Far", "text": "From a host"},
            ])),
            &[],
        );
        let kinds: Vec<&Kind> = t.iter().map(|e| &e.kind).collect();
        assert_eq!(
            kinds[0],
            &Kind::HandOff { task_id: "task2".into(), to: "bot-2".into(), brief: "Review PR 809".into(), state: "working".into(), started_at: 8 }
        );
        assert_eq!(kinds[1], &Kind::Bot { text: "Looks good.".into(), via: Some(Via::Report("bot-2".into())), live: false, stopped: false });
        assert_eq!(kinds[2], &Kind::Brief { from: "Reviewer".into(), bot: Some("bot-3".into()), brief: "Check the sitemap".into() });
        assert!(matches!(kinds[3], Kind::Act { text, .. } if text.starts_with("**Far** handed this over")), "a linked host's hand-off has no via");
    }

    #[test]
    fn another_bots_report_neither_takes_in_the_next_reply_nor_takes_the_stop() {
        let t = fold(
            &items(json!([
                {"kind": "user", "text": "Go"},
                {"kind": "report", "ts": 1000, "text": "Looks good.", "via": {"kind": "report", "from": "bot-2"}},
                {"kind": "assistant", "ts": 1500, "text": "Thanks, merging."},
                {"kind": "user", "text": "Again"},
                {"kind": "report", "ts": 3000, "text": "Done.", "via": {"kind": "report", "from": "bot-2"}},
                {"kind": "result", "ok": false, "stopped": {"by": "owner"}},
            ])),
            &[],
        );
        let kinds: Vec<&Kind> = t.iter().map(|e| &e.kind).collect();
        assert!(matches!(kinds[1], Kind::Bot { text, .. } if text == "Looks good."));
        assert!(matches!(kinds[2], Kind::Bot { text, via: None, .. } if text == "Thanks, merging."));
        assert!(matches!(kinds[4], Kind::Bot { stopped: false, .. }));
        assert_eq!(kinds[5], &Kind::Act { icon: "stop", text: "Stopped".into() });
    }

    #[test]
    fn a_bots_asks_show_their_command_answer_and_place() {
        let raw: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../pocketd/internal/proto/testdata/golden/server/bot_timeline_work.json")).unwrap();
        let list: Vec<Item> = serde_json::from_value(raw["chats"][0]["items"].clone()).unwrap();
        let asks: Vec<Kind> = fold(&list, &[]).into_iter().map(|e| e.kind).filter(|k| matches!(k, Kind::Ask { .. })).collect();
        assert_eq!(
            asks,
            [
                Kind::Ask { request_id: "r1".into(), command: "make deploy".into(), answer: String::new(), of: Some((1, 2)) },
                Kind::Ask { request_id: "r0".into(), command: "git status".into(), answer: "always".into(), of: None },
            ]
        );
    }

    #[test]
    fn a_question_keeps_every_question_and_its_answers_once_given() {
        let q = |status: &str| {
            json!({"kind": "tool", "call": {"toolUseId": "t1", "name": "AskUserQuestion", "status": status, "output": "\"A?\"=\"x\"", "detail": {"kind": "other", "input": {"questions": [
                {"question": "A?", "options": [{"label": "x"}]},
                {"question": "B?", "options": [{"label": "y"}, {"label": "z"}], "multiSelect": true}
            ]}}}})
        };
        let open = fold(&items(json!([q("running")])), &[]);
        let Kind::Question { questions, output, open } = &open[0].kind else { panic!("no question") };
        assert_eq!((questions.len(), questions[1].multi_select, output.as_str(), *open), (2, true, "", true));
        let done = fold(&items(json!([q("ok")])), &[]);
        assert!(matches!(&done[0].kind, Kind::Question { output, open: false, .. } if output == "\"A?\"=\"x\""));
    }
}
