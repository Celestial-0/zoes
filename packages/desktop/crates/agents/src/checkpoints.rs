//! Each chat turn's checkpoints, which pocketd keeps: what a turn changed, and taking a chat back to before a prompt.

use serde::Deserialize;
use std::collections::{HashMap, HashSet};

/// The capability of a pocketd that keeps checkpoints and rewinds its chats.
pub const CHECKPOINT_CAP: &str = "checkpoint.v1";

pub(crate) const LIST: &str = "checkpoints-";
pub(crate) const PREVIEW: &str = "rwpreview-";
pub(crate) const REWIND: &str = "rewind-";

/// One chat turn: the work tree when its prompt, the user item at `item_seq`, went out, and when the turn ended.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Turn {
    pub item_seq: i64,
    /// The work tree's top folder, on the machine that runs the session.
    pub top: String,
    pub start: String,
    /// "" while the turn runs, or when its end couldn't be captured.
    pub end: String,
    pub files: usize,
    pub added: usize,
    pub removed: usize,
    /// `captured`, or `partial` when the end is missing.
    pub status: String,
    pub at: i64,
}

impl Turn {
    /// The range its diff reads, `start..end`; none until its end is captured.
    pub fn range(&self) -> Option<String> {
        (!self.end.is_empty() && !self.start.is_empty()).then(|| format!("{}..{}", self.start, self.end))
    }
}

/// What taking a chat back to before the prompt at `item_seq` would do to its files.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Preview {
    pub agent_id: String,
    pub item_seq: i64,
    /// Every file that would go back.
    pub paths: Vec<String>,
    /// Of those, the ones changed since this session last wrote them.
    pub edited: Vec<String>,
    /// Of those, the ones another session changed since.
    pub others: Vec<String>,
    /// Files too large to keep, which can't go back.
    pub skipped: Vec<String>,
    /// Commits made since the prompt; they stay.
    pub commits: usize,
    /// Whether the files can go back; `reason` says why not.
    pub files: bool,
    pub reason: String,
}

impl Preview {
    /// The sheet's words on what a rewind with files does, and what it warns of.
    pub fn summary(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.files {
            lines.push(format!("{}. Files can't go back, but the chat can.", self.reason.trim_end_matches('.')));
            return lines;
        }
        lines.push(match self.paths.len() {
            0 => "No file changed from this message on, so only the chat goes back.".into(),
            1 => format!("With files, {} goes back to how it was before this message.", self.paths[0]),
            n => format!("With files, {n} files this chat changed go back to how they were before this message."),
        });
        lines.push("Files this chat didn't change are left as they are.".into());
        if !self.edited.is_empty() {
            lines.push(format!("Changed since by you or another tool, and overwritten: {}.", list(&self.edited)));
        }
        if !self.others.is_empty() {
            lines.push(format!("Also changed since by another chat: {}.", list(&self.others)));
        }
        match self.commits {
            0 => {}
            1 => lines.push("1 commit made after this message stays; its changes come back as uncommitted.".into()),
            n => lines.push(format!("{n} commits made after this message stay; their changes come back as uncommitted.")),
        }
        if !self.skipped.is_empty() {
            lines.push(format!("Too large to keep, so left as they are: {}.", list(&self.skipped)));
        }
        lines
    }
}

/// A few paths, then how many more.
fn list(paths: &[String]) -> String {
    const SHOWN: usize = 3;
    let mut out = paths.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", ");
    if paths.len() > SHOWN {
        out.push_str(&format!(" and {} more", paths.len() - SHOWN));
    }
    out
}

/// What a rewind did: the prompt it took back, for the composer, and the files it put back.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Rewound {
    pub agent_id: String,
    /// The prompt the chat went back to before, from the request's id.
    #[serde(skip)]
    pub item_seq: i64,
    pub prompt: String,
    pub restored: Vec<String>,
    pub removed: Vec<String>,
}

/// Each chat's turns as pocketd lists them, by the chat's agent id, oldest first.
#[derive(Default, Debug)]
pub struct Checkpoints {
    by_agent: HashMap<String, Vec<Turn>>,
    /// The chats whose turns were asked for on this connection.
    asked: HashSet<String>,
}

impl Checkpoints {
    pub fn of(&self, agent: &str) -> &[Turn] {
        self.by_agent.get(agent).map_or(&[], Vec::as_slice)
    }

    /// The turn the prompt at `item_seq` started.
    pub fn turn(&self, agent: &str, item_seq: i64) -> Option<&Turn> {
        self.of(agent).iter().find(|t| t.item_seq == item_seq)
    }

    /// Takes `agent`'s turns whole, as `checkpoint.list` answers.
    pub fn replace(&mut self, agent: &str, mut turns: Vec<Turn>) {
        turns.sort_by_key(|t| t.item_seq);
        self.by_agent.insert(agent.to_string(), turns);
    }

    /// Takes one turn, as `checkpoint.update` pushes it.
    pub fn update(&mut self, agent: &str, turn: Turn) {
        let turns = self.by_agent.entry(agent.to_string()).or_default();
        match turns.binary_search_by_key(&turn.item_seq, |t| t.item_seq) {
            Ok(i) => turns[i] = turn,
            Err(i) => turns.insert(i, turn),
        }
    }

    /// Drops the turns from the prompt at `item_seq` on, as a rewind there does.
    pub fn cut(&mut self, agent: &str, item_seq: i64) {
        if let Some(turns) = self.by_agent.get_mut(agent) {
            turns.retain(|t| t.item_seq < item_seq);
        }
    }

    /// Whether `agent`'s turns are to be asked for now: once a connection, for a chat on screen.
    pub fn ask(&mut self, agent: &str) -> bool {
        !self.asked.contains(agent) && self.asked.insert(agent.to_string())
    }

    /// A pocketd that said hello again is asked anew for the turns of its chats, `source` being a host's id, `None` this Mac's.
    pub fn reconnected(&mut self, source: Option<&str>) {
        let mine = |id: &str| id.split_once('/').map(|(h, _)| h) == source;
        self.asked.retain(|a| !mine(a));
    }

    /// The turns of the chats in the work tree `top`, by chat, for the Changes panel's scope menu.
    pub fn in_tree<'a>(&'a self, top: &'a str) -> impl Iterator<Item = (&'a str, &'a Turn)> + 'a {
        self.by_agent.iter().flat_map(move |(agent, turns)| turns.iter().filter(move |t| t.top == top).map(move |t| (agent.as_str(), t)))
    }
}

/// The item seq a prompt's item id names, `i<seq>`.
pub fn item_seq(item_id: &str) -> Option<i64> {
    item_id.strip_prefix('i')?.parse().ok()
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Frame {
    id: String,
    agent_id: String,
    turns: Vec<Turn>,
    turn: Turn,
    message: String,
}

/// The event a checkpoint frame of `kind` makes, `raw` being the whole frame.
pub(crate) fn decode(kind: &str, raw: &str) -> Option<crate::Event> {
    use crate::Event;
    if !matches!(kind, "checkpoint.list" | "checkpoint.update" | "checkpoint.preview" | "checkpoint.rewind" | "error") {
        return None;
    }
    let f: Frame = serde_json::from_str(raw).ok()?;
    let agent_in = |prefix: &str| f.id.strip_prefix(prefix).map(|rest| rest.split_once(':').map_or(rest, |(_, agent)| agent).to_string());
    match kind {
        "checkpoint.list" => Some(Event::Checkpoints { agent: f.agent_id, turns: f.turns }),
        "checkpoint.update" => Some(Event::Checkpoint { agent: f.agent_id, turn: f.turn }),
        "checkpoint.preview" => {
            let p: Preview = serde_json::from_str(raw).ok()?;
            Some(Event::RewindPreview { agent: p.agent_id.clone(), preview: Ok(p) })
        }
        "checkpoint.rewind" => {
            let mut r: Rewound = serde_json::from_str(raw).ok()?;
            r.item_seq = f.id.strip_prefix(REWIND).and_then(|rest| rest.split_once(':')).and_then(|(seq, _)| seq.parse().ok()).unwrap_or_default();
            Some(Event::Rewound { agent: r.agent_id.clone(), rewound: Ok(r) })
        }
        _ => {
            if let Some(agent) = agent_in(PREVIEW) {
                return Some(Event::RewindPreview { agent, preview: Err(f.message) });
            }
            agent_in(REWIND).map(|agent| Event::Rewound { agent, rewound: Err(f.message) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Outbox};
    use serde_json::Value;

    macro_rules! golden_text {
        ($name:literal) => {
            include_str!(concat!("../../../../pocketd/internal/proto/testdata/golden/", $name))
        };
    }

    fn turn(seq: i64) -> Turn {
        Turn { item_seq: seq, top: "/w".into(), start: format!("s{seq}"), end: format!("e{seq}"), files: 1, status: "captured".into(), ..Default::default() }
    }

    #[test]
    fn a_list_and_its_updates_keep_the_turns_in_order() {
        let mut c = Checkpoints::default();
        c.replace("a1", vec![turn(9), turn(4)]);
        c.update("a1", turn(12));
        c.update("a1", Turn { files: 3, ..turn(9) });
        assert_eq!(c.of("a1").iter().map(|t| (t.item_seq, t.files)).collect::<Vec<_>>(), [(4, 1), (9, 3), (12, 1)]);
        c.cut("a1", 9);
        assert_eq!(c.of("a1").iter().map(|t| t.item_seq).collect::<Vec<_>>(), [4]);
    }

    #[test]
    fn a_chats_turns_are_asked_for_once_a_connection() {
        let mut c = Checkpoints::default();
        assert!(c.ask("a1") && c.ask("devbox/b1"));
        assert!(!c.ask("a1"));
        c.reconnected(Some("devbox"));
        assert!(c.ask("devbox/b1") && !c.ask("a1"));
    }

    #[test]
    fn a_turn_without_its_end_has_no_diff() {
        assert_eq!(turn(4).range().as_deref(), Some("s4..e4"));
        assert_eq!(Turn { end: String::new(), ..turn(4) }.range(), None);
    }

    #[test]
    fn a_prompts_item_id_names_its_seq() {
        assert_eq!((item_seq("i42"), item_seq("x42"), item_seq("i")), (Some(42), None, None));
    }

    #[test]
    fn pocketds_checkpoint_frames_decode_as_their_events() {
        let list = decode("checkpoint.list", golden_text!("server/checkpoint_list.json"));
        assert!(matches!(&list, Some(Event::Checkpoints { agent, turns }) if agent == "a1" && turns.len() == 2 && turns[1].status == "partial"));
        let update = decode("checkpoint.update", golden_text!("server/checkpoint_update.json"));
        assert!(matches!(&update, Some(Event::Checkpoint { agent, turn }) if agent == "a1" && turn.item_seq == 9 && turn.added == 2));
        let preview = decode("checkpoint.preview", golden_text!("server/checkpoint_preview.json"));
        assert!(matches!(&preview, Some(Event::RewindPreview { preview: Ok(p), .. }) if p.edited == ["a.go"] && p.commits == 2 && p.files));
        let rewound = decode("checkpoint.rewind", golden_text!("server/checkpoint_rewind.json"));
        assert!(matches!(&rewound, Some(Event::Rewound { rewound: Ok(r), .. }) if r.prompt == "Now add tests" && r.removed == ["b.go"]));
        let raw = golden_text!("server/checkpoint_rewind.json").replace(r#""c5""#, r#""rewind-9:a1""#);
        assert!(matches!(decode("checkpoint.rewind", &raw), Some(Event::Rewound { rewound: Ok(r), .. }) if r.item_seq == 9));
    }

    #[test]
    fn a_refused_preview_or_rewind_names_its_chat() {
        let preview = decode("error", r#"{"type":"error","id":"rwpreview-9:devbox/a1","message":"no"}"#);
        assert!(matches!(&preview, Some(Event::RewindPreview { agent, preview: Err(m) }) if agent == "devbox/a1" && m == "no"));
        let rewind = decode("error", r#"{"type":"error","id":"rewind-9:a1","message":"busy"}"#);
        assert!(matches!(&rewind, Some(Event::Rewound { agent, rewound: Err(m) }) if agent == "a1" && m == "busy"));
        assert!(decode("error", r#"{"type":"error","id":"prompt-1","message":"x"}"#).is_none());
    }

    #[test]
    fn the_outbox_asks_as_pocketds_goldens_read() {
        let (tx, rx) = std::sync::mpsc::channel::<Value>();
        let out = Outbox::from(tx);
        out.checkpoints("a1");
        out.rewind_preview("a1", 9);
        out.rewind("a1", 9, true);
        out.rewind("a1", 9, false);
        let sent: Vec<Value> = rx.try_iter().collect();
        let golden = |raw: &str| serde_json::from_str::<Value>(raw).unwrap();
        let same = |m: &Value, g: Value| ["type", "agentId", "itemSeq", "files"].iter().all(|k| m[k] == g[k]);
        assert!(same(&sent[0], golden(golden_text!("client/checkpoint_list.json"))));
        assert!(same(&sent[1], golden(golden_text!("client/checkpoint_preview.json"))));
        assert!(same(&sent[2], golden(golden_text!("client/checkpoint_rewind.json"))) || sent[2]["files"] == true);
        assert_eq!((sent[2]["files"].clone(), sent[3]["files"].clone()), (Value::Bool(true), Value::Bool(false)));
    }

    #[test]
    fn the_sheet_says_what_goes_back_and_warns_of_others_work() {
        let p = Preview {
            paths: vec!["a.go".into(), "b.go".into()],
            edited: vec!["a.go".into()],
            others: vec!["b.go".into()],
            commits: 2,
            files: true,
            ..Default::default()
        };
        assert_eq!(
            p.summary(),
            [
                "With files, 2 files this chat changed go back to how they were before this message.",
                "Files this chat didn't change are left as they are.",
                "Changed since by you or another tool, and overwritten: a.go.",
                "Also changed since by another chat: b.go.",
                "2 commits made after this message stay; their changes come back as uncommitted.",
            ]
        );
        let branch = Preview { files: false, reason: "The branch changed from main to fix since this message".into(), ..Default::default() };
        assert_eq!(branch.summary(), ["The branch changed from main to fix since this message. Files can't go back, but the chat can."]);
        let many =
            Preview { paths: (0..5).map(|i| format!("f{i}")).collect(), edited: (0..5).map(|i| format!("f{i}")).collect(), files: true, ..Default::default() };
        assert!(many.summary()[2].ends_with("f0, f1, f2 and 2 more."));
    }
}
