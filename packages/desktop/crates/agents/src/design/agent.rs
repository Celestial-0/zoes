//! What an agent's Design tools ask of this desktop (`design-agent.v1`): to show where it is working, and to look at a
//! revision and say what it sees. pocketd sends these only to the one desktop that bound the chat's design.

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};

/// The capability of a pocketd that routes an agent's Design tools to a desktop. It is offered, and asked for, only on top of `design.v1`.
pub const CAP: &str = "design-agent.v1";

/// A review asks for at most this many viewports.
pub const MAX_VIEWPORTS: usize = 4;

/// A review measures at most this many selectors.
pub const MAX_TARGETS: usize = 8;

/// The largest side of a viewport this desktop renders, in CSS pixels.
pub const MAX_SIDE: u32 = 4096;

/// A reason is at most this many characters.
const MAX_REASON: usize = 200;

/// How many finished or replaced operations of a chat are remembered, to drop their late events.
const REMEMBERED: usize = 32;

/// How long before a review's deadline it is answered with what there is, so the answer is not late.
pub const DEADLINE_MARGIN_MS: i64 = 1_500;

#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// A request to capture one revision at some viewports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub id: String,
    pub agent_id: String,
    pub design_id: String,
    pub content_rev: i64,
    pub viewports: Vec<Viewport>,
    pub targets: Vec<String>,
    /// Unix milliseconds.
    pub deadline: i64,
}

/// Where an operation is. The last three end it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Inspect,
    Edit,
    Saved,
    Done,
    Failed,
    Cancelled,
    /// A phase a newer pocketd added: dropped.
    Unknown,
}

impl Phase {
    fn parse(phase: &str) -> Self {
        match phase {
            "inspect" => Self::Inspect,
            "edit" => Self::Edit,
            "saved" => Self::Saved,
            "done" => Self::Done,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Unknown,
        }
    }

    pub fn ends(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// What an agent is doing to a design right now. Transient: nothing keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub host_id: String,
    pub design_id: String,
    pub content_rev: i64,
    pub agent_id: String,
    pub operation_id: String,
    pub seq: u64,
    pub phase: Phase,
    /// The selector the call named, not yet found in the page.
    pub selector: Option<String>,
}

/// A frame pocketd sent for this capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    Review(Review),
    /// The review with this id is over: nothing more is wanted of it, and it gets no answer.
    Cancel(String),
    Activity(Activity),
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Target {
    selector: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Frame {
    id: String,
    agent_id: String,
    design_id: String,
    content_rev: i64,
    viewports: Vec<Viewport>,
    targets: Vec<String>,
    deadline: i64,
    host_id: String,
    operation_id: String,
    seq: u64,
    phase: String,
    target: Option<Target>,
}

/// A selector pocketd would pass on: short, with no control characters.
fn fit_selector(selector: &str) -> bool {
    !selector.is_empty() && selector.len() <= 1024 && !selector.chars().any(char::is_control)
}

pub(crate) fn decode(kind: &str, raw: &str) -> Option<crate::Event> {
    if !matches!(kind, "design.review" | "design.reviewCancel" | "design.activity") {
        return None;
    }
    let f: Frame = serde_json::from_str(raw).ok()?;
    let incoming = match kind {
        "design.review" if !f.id.is_empty() => Incoming::Review(Review {
            id: f.id,
            agent_id: f.agent_id,
            design_id: f.design_id,
            content_rev: f.content_rev,
            viewports: f.viewports,
            targets: f.targets.into_iter().take(MAX_TARGETS).collect(),
            deadline: f.deadline,
        }),
        "design.reviewCancel" if !f.id.is_empty() => Incoming::Cancel(f.id),
        "design.activity" if !f.agent_id.is_empty() && !f.operation_id.is_empty() => Incoming::Activity(Activity {
            host_id: f.host_id,
            design_id: f.design_id,
            content_rev: f.content_rev,
            agent_id: f.agent_id,
            operation_id: f.operation_id,
            seq: f.seq,
            phase: Phase::parse(&f.phase),
            selector: f.target.map(|t| t.selector).filter(|s| fit_selector(s)),
        }),
        _ => return None,
    };
    Some(crate::Event::DesignAgent(incoming))
}

/// The frame that binds the chat `agent_id` to the design shown, and makes this desktop where its reviews and activity go.
pub(crate) fn bind_frame(request: &str, design_id: &str, agent_id: &str) -> Value {
    json!({"type": "design.bind", "id": request, "designId": design_id, "agentId": agent_id})
}

/// An element's bounds in CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What one selector matched in a capture; `rect` is set only for one match, from the page's top left.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub selector: String,
    pub matches: u32,
    pub rect: Option<Rect>,
}

/// One viewport's picture: a PNG file on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub viewport: Viewport,
    pub path: String,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub targets: Vec<Measured>,
}

/// What this desktop tells pocketd of a review.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Ok { design_id: String, content_rev: i64, shots: Vec<Shot> },
    /// The desktop shows another revision, `content_rev`.
    Stale { design_id: String, content_rev: i64 },
    Unavailable { design_id: String, content_rev: i64, reason: String },
}

impl Answer {
    pub fn unavailable(design_id: &str, content_rev: i64, reason: &str) -> Self {
        Self::Unavailable { design_id: design_id.into(), content_rev, reason: reason.chars().take(MAX_REASON).collect() }
    }

    /// The `design.reviewResult` frame answering the review `id`.
    pub fn frame(&self, id: &str) -> Value {
        match self {
            Self::Ok { design_id, content_rev, shots } => json!({
                "type": "design.reviewResult", "id": id, "status": "ok", "designId": design_id, "contentRev": content_rev,
                "captures": shots.iter().map(shot).collect::<Vec<_>>(),
            }),
            Self::Stale { design_id, content_rev } => {
                json!({"type": "design.reviewResult", "id": id, "status": "stale", "designId": design_id, "contentRev": content_rev})
            }
            Self::Unavailable { design_id, content_rev, reason } => json!({
                "type": "design.reviewResult", "id": id, "status": "unavailable", "designId": design_id, "contentRev": content_rev, "reason": reason,
            }),
        }
    }
}

/// A whole number goes out as one, so a box reads `"x":0`, not `"x":0.0`.
fn number(v: f64) -> Value {
    if v.fract() == 0. && v.abs() < 1e9 { json!(v as i64) } else { json!(v) }
}

fn shot(s: &Shot) -> Value {
    let mut c = json!({
        "viewport": {"name": s.viewport.name, "width": s.viewport.width, "height": s.viewport.height},
        "path": s.path, "pixelWidth": s.pixel_width, "pixelHeight": s.pixel_height,
    });
    if !s.targets.is_empty() {
        c["targets"] = s
            .targets
            .iter()
            .map(|t| {
                let mut m = json!({"selector": t.selector, "matches": t.matches});
                if let (Some(r), 1) = (t.rect, t.matches) {
                    m["box"] = json!({"x": number(r.x), "y": number(r.y), "width": number(r.width), "height": number(r.height)});
                }
                m
            })
            .collect();
    }
    c
}

/// What this desktop shows of the design a review names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub rev: i64,
}

/// What a review comes to given what is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// The exact revision is held: take the pictures.
    Capture,
    /// The pane is behind the revision asked for and may still catch up: ask again when it moves, or at the deadline.
    Wait,
    Reply(Answer),
}

/// Decides a review. `last` is the moment to give up waiting.
pub fn judge(review: &Review, shown: Option<Shown>, renders: bool, last: bool) -> Verdict {
    let (design, rev) = (review.design_id.as_str(), review.content_rev);
    let no = |reason| Verdict::Reply(Answer::unavailable(design, rev, reason));
    let Some(shown) = shown else { return no("This design isn't open in a Design pane") };
    if !renders {
        return no("This desktop can't render designs");
    }
    let sizes = review.viewports.iter().all(|v| (1..=MAX_SIDE).contains(&v.width) && (1..=MAX_SIDE).contains(&v.height));
    if review.viewports.is_empty() || review.viewports.len() > MAX_VIEWPORTS || !sizes {
        return no("This review asks for a viewport this desktop can't render");
    }
    match shown.rev {
        r if r == rev => Verdict::Capture,
        r if r > rev || last => Verdict::Reply(Answer::Stale { design_id: design.into(), content_rev: r }),
        _ => Verdict::Wait,
    }
}

#[derive(Default)]
struct Track {
    /// The operation the chat is in: its id, the last seq seen, and whether it ended.
    current: Option<(String, u64, bool)>,
    retired: VecDeque<String>,
}

/// Which activity is taken: per chat, the newest operation; within it, a seq above the last, until it ends.
#[derive(Default)]
pub struct Gate {
    chats: HashMap<String, Track>,
}

impl Gate {
    pub fn admit(&mut self, a: &Activity) -> bool {
        if a.phase == Phase::Unknown || a.seq == 0 {
            return false;
        }
        let track = self.chats.entry(a.agent_id.clone()).or_default();
        if track.retired.contains(&a.operation_id) {
            return false;
        }
        match &mut track.current {
            Some((id, last, ended)) if *id == a.operation_id => {
                if *ended || a.seq <= *last {
                    return false;
                }
                (*last, *ended) = (a.seq, a.phase.ends());
            }
            current => {
                if let Some((old, ..)) = current.replace((a.operation_id.clone(), a.seq, a.phase.ends())) {
                    track.retired.push_back(old);
                    if track.retired.len() > REMEMBERED {
                        track.retired.pop_front();
                    }
                }
            }
        }
        true
    }
}

/// What pocketd sent for this capability, until the desktop takes it. Nothing is kept across a connection.
#[derive(Default)]
pub struct Inbox {
    offered: bool,
    gate: Gate,
    queue: VecDeque<Incoming>,
}

impl Inbox {
    /// A pocketd said hello: this is offered when it lists the capability with Design.
    pub fn connected(&mut self, caps: &[String]) {
        let has = |cap: &str| caps.iter().any(|c| c == cap);
        *self = Self { offered: has(super::DESIGN_CAP) && has(CAP), ..Self::default() };
    }

    pub fn link_down(&mut self) {
        *self = Self::default();
    }

    /// Whether `design.bind` and `design.reviewResult` may be sent: pocketd refuses them otherwise.
    pub fn offered(&self) -> bool {
        self.offered
    }

    pub fn push(&mut self, incoming: Incoming) {
        let take = match &incoming {
            _ if !self.offered => false,
            Incoming::Activity(a) => self.gate.admit(a),
            Incoming::Review(_) | Incoming::Cancel(_) => true,
        };
        if take {
            self.queue.push_back(incoming);
        }
    }

    pub fn take(&mut self) -> Vec<Incoming> {
        self.queue.drain(..).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Event;

    macro_rules! golden_text {
        ($name:literal) => {
            include_str!(concat!("../../../../../pocketd/internal/proto/testdata/golden/", $name))
        };
    }

    const ONE: &str = "0194b3a0-0000-7000-8000-000000000001";

    fn incoming(kind: &str, raw: &str) -> Incoming {
        match decode(kind, raw) {
            Some(Event::DesignAgent(i)) => i,
            _ => panic!("not a design agent frame"),
        }
    }

    fn activity(op: &str, seq: u64, phase: Phase) -> Activity {
        Activity {
            host_id: "h1".into(),
            design_id: ONE.into(),
            content_rev: 8,
            agent_id: "a1".into(),
            operation_id: op.into(),
            seq,
            phase,
            selector: None,
        }
    }

    fn review() -> Review {
        let Incoming::Review(r) = incoming("design.review", golden_text!("server/design_review.json")) else { panic!("no review") };
        r
    }

    fn viewport(name: &str, width: u32, height: u32) -> Viewport {
        Viewport { name: name.into(), width, height }
    }

    #[test]
    fn the_golden_review_decodes_with_its_viewports_targets_and_deadline() {
        let r = review();
        assert_eq!((r.id.as_str(), r.agent_id.as_str(), r.design_id.as_str(), r.content_rev), ("r1", "a1", ONE, 8));
        assert_eq!(r.viewports, [viewport("desktop", 1280, 860), viewport("phone", 390, 844)]);
        assert_eq!((r.targets.as_slice(), r.deadline), (["#hero".to_string(), ".cta".to_string()].as_slice(), 1797651030000));
    }

    #[test]
    fn the_golden_cancel_names_the_review_it_ends() {
        assert_eq!(incoming("design.reviewCancel", golden_text!("server/design_review_cancel.json")), Incoming::Cancel("r1".into()));
    }

    #[test]
    fn the_golden_activity_decodes_with_its_target_and_without_one_when_done() {
        let Incoming::Activity(a) = incoming("design.activity", golden_text!("server/design_activity.json")) else { panic!("no activity") };
        assert_eq!((a.host_id.as_str(), a.operation_id.as_str(), a.seq, a.phase, a.content_rev), ("h1", "op1", 2, Phase::Edit, 8));
        assert_eq!(a.selector.as_deref(), Some("#hero h1"));
        let Incoming::Activity(done) = incoming("design.activity", golden_text!("server/design_activity_done.json")) else { panic!("no activity") };
        assert_eq!((done.seq, done.phase, done.content_rev, done.selector), (4, Phase::Done, 9, None));
    }

    #[test]
    fn a_selector_pocketd_would_not_pass_on_names_no_target() {
        let raw = |selector: &str| format!(r#"{{"type":"design.activity","agentId":"a1","operationId":"o","seq":1,"phase":"inspect","target":{{"selector":{selector}}}}}"#);
        for bad in [r#""""#.to_string(), r#""a\nb""#.to_string(), format!("\"{}\"", "a".repeat(1025))] {
            let Incoming::Activity(a) = incoming("design.activity", &raw(&bad)) else { panic!("no activity") };
            assert_eq!(a.selector, None, "{bad:.20}");
        }
    }

    #[test]
    fn only_the_design_agent_frames_are_read() {
        assert!(decode("design.list", golden_text!("server/design_review.json")).is_none());
        assert!(decode("design.review", r#"{"type":"design.review"}"#).is_none());
    }

    #[test]
    fn bind_sends_the_golden_frame() {
        let strip = |mut v: Value| {
            v.as_object_mut().unwrap().remove("id");
            v
        };
        let golden: Value = serde_json::from_str(include_str!("../../../../../pocketd/internal/proto/testdata/golden/client/design_bind.json")).unwrap();
        assert_eq!(strip(bind_frame("x", ONE, "a1")), strip(golden));
    }

    fn shots() -> Vec<Shot> {
        vec![
            Shot {
                viewport: viewport("desktop", 1280, 860),
                path: "/home/me/.zoes/shots/review-1.png".into(),
                pixel_width: 2560,
                pixel_height: 1720,
                targets: vec![
                    Measured { selector: "#hero".into(), matches: 1, rect: Some(Rect { x: 0., y: 64., width: 1280., height: 320. }) },
                    Measured { selector: ".cta".into(), matches: 0, rect: None },
                ],
            },
            Shot {
                viewport: viewport("phone", 390, 844),
                path: "/home/me/.zoes/shots/review-2.png".into(),
                pixel_width: 780,
                pixel_height: 1688,
                targets: vec![],
            },
        ]
    }

    fn golden_value(name: &str) -> Value {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../pocketd/internal/proto/testdata/golden/");
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}{name}")).unwrap()).unwrap()
    }

    #[test]
    fn every_answer_is_the_golden_frame() {
        let ok = Answer::Ok { design_id: ONE.into(), content_rev: 8, shots: shots() };
        assert_eq!(ok.frame("r1"), golden_value("client/design_review_result.json"));
        let unavailable = Answer::unavailable(ONE, 8, "This design isn't open in a Design pane");
        assert_eq!(unavailable.frame("r2"), golden_value("client/design_review_result_unavailable.json"));
        let stale = Answer::Stale { design_id: ONE.into(), content_rev: 9 };
        assert_eq!(stale.frame("r3"), golden_value("client/design_review_result_stale.json"));
    }

    #[test]
    fn a_box_is_sent_only_for_a_single_match_and_a_fraction_stays_a_fraction() {
        let mut s = shots();
        s[0].targets = vec![
            Measured { selector: ".a".into(), matches: 2, rect: Some(Rect { x: 1., y: 1., width: 1., height: 1. }) },
            Measured { selector: ".b".into(), matches: 1, rect: Some(Rect { x: 0.5, y: 2., width: 3., height: 4. }) },
        ];
        let frame = Answer::Ok { design_id: ONE.into(), content_rev: 8, shots: s }.frame("r");
        let targets = &frame["captures"][0]["targets"];
        assert!(targets[0].get("box").is_none());
        assert_eq!(targets[1]["box"], json!({"x": 0.5, "y": 2, "width": 3, "height": 4}));
    }

    #[test]
    fn a_reason_is_cut_to_what_pocketd_takes() {
        let Answer::Unavailable { reason, .. } = Answer::unavailable(ONE, 1, &"é".repeat(300)) else { panic!("no reason") };
        assert_eq!(reason.chars().count(), 200);
    }

    #[test]
    fn a_review_of_the_revision_held_is_captured() {
        assert_eq!(judge(&review(), Some(Shown { rev: 8 }), true, false), Verdict::Capture);
    }

    #[test]
    fn a_review_of_a_design_that_is_not_open_is_unavailable_and_says_so() {
        let Verdict::Reply(Answer::Unavailable { reason, .. }) = judge(&review(), None, true, false) else { panic!("not unavailable") };
        assert_eq!(reason, "This design isn't open in a Design pane");
    }

    #[test]
    fn a_review_on_a_build_that_cannot_render_is_unavailable_even_for_the_revision_held() {
        assert!(matches!(judge(&review(), Some(Shown { rev: 8 }), false, false), Verdict::Reply(Answer::Unavailable { .. })));
    }

    #[test]
    fn a_pane_ahead_of_the_review_is_stale_with_its_own_revision_at_once() {
        assert_eq!(judge(&review(), Some(Shown { rev: 9 }), true, false), Verdict::Reply(Answer::Stale { design_id: ONE.into(), content_rev: 9 }));
    }

    #[test]
    fn a_pane_behind_the_review_waits_for_the_save_to_arrive_and_is_stale_only_at_the_deadline() {
        assert_eq!(judge(&review(), Some(Shown { rev: 7 }), true, false), Verdict::Wait);
        assert_eq!(judge(&review(), Some(Shown { rev: 7 }), true, true), Verdict::Reply(Answer::Stale { design_id: ONE.into(), content_rev: 7 }));
    }

    #[test]
    fn a_viewport_too_large_or_too_many_are_refused_not_attempted() {
        let mut r = review();
        r.viewports = vec![viewport("huge", MAX_SIDE + 1, 800)];
        assert!(matches!(judge(&r, Some(Shown { rev: 8 }), true, false), Verdict::Reply(Answer::Unavailable { .. })));
        r.viewports = vec![viewport("zero", 0, 800)];
        assert!(matches!(judge(&r, Some(Shown { rev: 8 }), true, false), Verdict::Reply(Answer::Unavailable { .. })));
        r.viewports = (0..=MAX_VIEWPORTS).map(|i| viewport(&format!("v{i}"), 100, 100)).collect();
        assert!(matches!(judge(&r, Some(Shown { rev: 8 }), true, false), Verdict::Reply(Answer::Unavailable { .. })));
        r.viewports.clear();
        assert!(matches!(judge(&r, Some(Shown { rev: 8 }), true, false), Verdict::Reply(Answer::Unavailable { .. })));
    }

    #[test]
    fn an_event_whose_seq_is_not_above_the_last_of_its_operation_is_dropped() {
        let mut g = Gate::default();
        assert!(g.admit(&activity("op1", 1, Phase::Inspect)));
        assert!(g.admit(&activity("op1", 3, Phase::Edit)));
        assert!(!g.admit(&activity("op1", 2, Phase::Edit)));
        assert!(!g.admit(&activity("op1", 3, Phase::Edit)));
        assert!(g.admit(&activity("op1", 4, Phase::Saved)));
    }

    #[test]
    fn nothing_follows_the_end_of_an_operation() {
        let mut g = Gate::default();
        assert!(g.admit(&activity("op1", 1, Phase::Inspect)));
        assert!(g.admit(&activity("op1", 2, Phase::Done)));
        assert!(!g.admit(&activity("op1", 3, Phase::Edit)));
        assert!(!g.admit(&activity("op1", 4, Phase::Failed)));
        assert!(g.admit(&activity("op2", 1, Phase::Cancelled)), "an operation may end in its first event");
        assert!(!g.admit(&activity("op2", 2, Phase::Edit)));
    }

    #[test]
    fn a_new_operation_replaces_the_chats_and_the_old_ones_late_events_are_dropped() {
        let mut g = Gate::default();
        assert!(g.admit(&activity("op1", 1, Phase::Inspect)));
        assert!(g.admit(&activity("op2", 1, Phase::Inspect)));
        assert!(!g.admit(&activity("op1", 2, Phase::Edit)), "op1 was replaced");
        assert!(g.admit(&activity("op2", 2, Phase::Done)));
        assert!(g.admit(&activity("op3", 1, Phase::Inspect)));
        assert!(!g.admit(&activity("op2", 3, Phase::Edit)));
    }

    #[test]
    fn chats_do_not_share_operations() {
        let mut g = Gate::default();
        let mut other = activity("op1", 1, Phase::Inspect);
        other.agent_id = "a2".into();
        assert!(g.admit(&activity("op1", 1, Phase::Inspect)));
        assert!(g.admit(&other));
    }

    #[test]
    fn a_seq_of_zero_and_a_phase_from_the_future_are_dropped() {
        let mut g = Gate::default();
        assert!(!g.admit(&activity("op1", 0, Phase::Inspect)));
        assert!(!g.admit(&activity("op1", 1, Phase::Unknown)));
        assert!(g.admit(&activity("op1", 1, Phase::Inspect)));
    }

    #[test]
    fn the_inbox_takes_nothing_without_the_capability_and_forgets_everything_when_the_link_drops() {
        let mut i = Inbox::default();
        i.push(Incoming::Cancel("r1".into()));
        assert!(i.take().is_empty() && !i.offered());
        i.connected(&[super::super::DESIGN_CAP.into()]);
        i.push(Incoming::Cancel("r1".into()));
        assert!(i.take().is_empty(), "design.v1 alone does not offer it");
        i.connected(&[super::super::DESIGN_CAP.into(), CAP.into()]);
        assert!(i.offered());
        i.push(Incoming::Activity(activity("op1", 1, Phase::Inspect)));
        i.push(Incoming::Activity(activity("op1", 1, Phase::Inspect)));
        i.push(Incoming::Cancel("r1".into()));
        assert_eq!(i.take().len(), 2, "the repeat of a seq is dropped");
        i.push(Incoming::Cancel("r2".into()));
        i.link_down();
        assert!(i.take().is_empty() && !i.offered());
    }

    #[test]
    fn the_capability_alone_without_design_is_not_offered() {
        let mut i = Inbox::default();
        i.connected(&[CAP.into()]);
        assert!(!i.offered());
    }
}
