//! An agent's Design tools on this desktop: which chat each open design is bound to, the pictures it asks for of a
//! revision, and the activity its pointer follows. The decisions are in `agents::design::agent` and `follow`.

use super::pane::{Slot, front_design};
use crate::desktop::Desktop;
use agents::design::Pending;
use agents::design::agent::{Activity, Answer, DEADLINE_MARGIN_MS, Incoming, Measured, Rect, Review, Shot, Shown, Verdict, Viewport, judge};
use gpui_kit::{App, AppContext as _, Context, Task, Window};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A picture over this size is refused by pocketd, so none is made.
const MAX_PICTURE: u64 = 32 << 20;

/// A capture of one viewport gets no longer than this, whatever the review's deadline allows.
const CAPTURE_WITHIN: Duration = Duration::from_secs(15);

struct Entry {
    design: String,
    /// The connection the bind was last sent on, if it was.
    sent: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Binds {
    by_chat: HashMap<String, Entry>,
    accepted: HashSet<(String, String)>,
    /// Elements picked before pocketd answered, by chat and design: another project's source must not reach a chat it refuses.
    held: HashMap<(String, String), Vec<web::Element>>,
}

impl Binds {
    /// The owner put `design` beside `chat`: it is told to pocketd again, even if it was before, as another desktop or the agent may have moved the binding.
    ///
    /// Returns the designs whose waiting elements this drops: their bind may never be sent now.
    pub(crate) fn want(&mut self, chat: &str, design: &str) -> Vec<String> {
        self.by_chat.insert(chat.into(), Entry { design: design.into(), sent: None });
        self.drop_held(|c, d, _| c == chat && d != design)
    }

    fn drop_held(&mut self, mut gone: impl FnMut(&str, &str, &mut Vec<web::Element>) -> bool) -> Vec<String> {
        self.held.extract_if(|(chat, design), elements| gone(chat, design, elements)).map(|((_, design), _)| design).collect()
    }

    pub(crate) fn waits(&self, design: &str) -> bool {
        self.held.keys().any(|(_, d)| d == design)
    }

    /// Every element that waits, for a pocketd that takes no binds: none is coming.
    fn release(&mut self) -> Vec<(String, Vec<web::Element>)> {
        self.held.drain().map(|((chat, _), elements)| (chat, elements)).collect()
    }

    /// Gives `send` each bind connection `generation` hasn't had, until it takes no more.
    fn flush(&mut self, generation: u64, mut send: impl FnMut(&str, &str) -> bool) {
        for (chat, design) in self.pending(generation) {
            if !send(&chat, &design) {
                break;
            }
            self.sent(&chat, generation);
        }
    }

    /// The binds not yet sent on connection `generation`: all of them again after a reconnect.
    pub(crate) fn pending(&self, generation: u64) -> Vec<(String, String)> {
        let mut due: Vec<_> = self.by_chat.iter().filter(|(_, e)| e.sent != Some(generation)).map(|(c, e)| (c.clone(), e.design.clone())).collect();
        due.sort();
        due
    }

    pub(crate) fn sent(&mut self, chat: &str, generation: u64) {
        if let Some(e) = self.by_chat.get_mut(chat) {
            e.sent = Some(generation);
        }
    }

    /// The element, when `chat` may have it now.
    pub(crate) fn pick(&mut self, chat: &str, design: &str, element: web::Element) -> Option<web::Element> {
        let pair = (chat.to_string(), design.to_string());
        if self.accepted.contains(&pair) {
            return Some(element);
        }
        self.held.entry(pair).or_default().push(element);
        None
    }

    fn accepted(&mut self, chat: &str, design: &str) -> Vec<web::Element> {
        let pair = (chat.to_string(), design.to_string());
        let held = self.held.remove(&pair).unwrap_or_default();
        self.accepted.insert(pair);
        held
    }

    /// Returns the designs whose waiting elements are all of an older revision, and so are dropped.
    pub(crate) fn retire(&mut self, latest: impl Fn(&str, &str) -> Option<i64>) -> Vec<String> {
        self.drop_held(|_, _, elements| {
            super::chip::retire(elements, &latest);
            elements.is_empty()
        })
    }

    /// pocketd refused: the chat isn't bound to it, and isn't asked again.
    pub(crate) fn refused(&mut self, chat: &str, design: &str) {
        let pair = (chat.to_string(), design.to_string());
        self.accepted.remove(&pair);
        self.held.remove(&pair);
        if self.by_chat.get(chat).is_some_and(|e| e.design == design) {
            self.by_chat.remove(chat);
        }
    }

    pub(crate) fn design_of(&self, chat: &str) -> Option<&str> {
        self.by_chat.get(chat).map(|e| e.design.as_str())
    }

    /// Returns the closed designs whose waiting elements are dropped.
    pub(crate) fn keep_open(&mut self, open: impl Fn(&str) -> bool) -> Vec<String> {
        self.by_chat.retain(|_, e| open(&e.design));
        self.accepted.retain(|(_, design)| open(design));
        self.drop_held(|_, design, _| !open(design))
    }
}

#[derive(PartialEq)]
struct Pairing {
    tree: String,
    slot: Slot,
    chat: Option<String>,
}

enum Job {
    /// The pane is behind the revision asked for: asked again when it moves, and answered at the deadline.
    Waiting {
        review: Review,
        _due: Task<()>,
    },
    Running {
        _task: Task<()>,
    },
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) binds: Binds,
    paired: Option<Pairing>,
    reviews: HashMap<String, Job>,
}

impl State {
    /// The link dropped: nothing more is answered, as pocketd ended every review with it.
    pub(crate) fn link_down(&mut self) {
        self.reviews.clear();
    }
}

/// Whether activity from a daemon with host id `host` is about a design opened as `pane`'s host.
pub(super) fn host_matches(pane: &str, host: &str) -> bool {
    pane == "local" || host.is_empty() || pane == host
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// What a viewport's capture says of itself: its file, its size in pixels, and what each selector asked for matched, in order.
pub(super) fn shot_of(viewport: &Viewport, path: &Path, size: (u32, u32), targets: &[String], measures: &[web::design::Measure]) -> Shot {
    let measured = |(i, selector): (usize, &String)| {
        let m = measures.get(i);
        Measured {
            selector: selector.clone(),
            matches: m.map_or(0, |m| m.matches),
            rect: m.and_then(|m| m.extent).map(|e| Rect { x: e.x, y: e.y, width: e.width, height: e.height }),
        }
    };
    Shot {
        viewport: viewport.clone(),
        path: path.to_string_lossy().into_owned(),
        pixel_width: size.0,
        pixel_height: size.1,
        targets: targets.iter().enumerate().map(measured).collect(),
    }
}

/// A folder of this run's pictures: nothing else of the user's, and private to them.
fn run_dir(id: &str) -> PathBuf {
    static RUNS: AtomicU64 = AtomicU64::new(0);
    let safe: String = id.chars().filter(char::is_ascii_alphanumeric).take(24).collect();
    std::env::temp_dir().join(format!("zoes-design-review-{}-{}-{safe}", std::process::id(), RUNS.fetch_add(1, Ordering::Relaxed)))
}

fn make_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

impl Desktop {
    /// The chat a design shown beside it belongs to: the one a pick would go to.
    pub(crate) fn design_chat(&self, cx: &App) -> Option<String> {
        if self.agents.observe_only() {
            return None;
        }
        let choices = self.chat_choices(cx);
        self.chat_target(&choices, cx).filter(|t| self.agents.get(t).is_some())
    }

    /// Binds `slot`'s design to `agent`'s chat, telling pocketd now, or once it is back: the agent's next call acts on it.
    pub(crate) fn design_bind_beside(&mut self, slot: &Slot, agent: &str, cx: &mut Context<Self>) {
        let dropped = self.browsers.design.update(cx, |d, _| d.agent.binds.want(agent, &slot.1));
        self.picks_dropped(&dropped, "The element wasn't added: its chat moved on to another design. Pick it again.", cx);
        self.flush_binds(cx);
    }

    /// Says why on the pane of each of `designs`, or in the library when it is closed.
    pub(super) fn picks_dropped(&mut self, designs: &[String], why: &str, cx: &mut Context<Self>) {
        let state = self.browsers.design.clone();
        for id in designs {
            let editor = state.read(cx).editor_of(id).and_then(|s| state.read(cx).editors.get(&s).cloned());
            match editor {
                Some(editor) => editor.update(cx, |e, cx| {
                    e.notice = Some(why.into());
                    cx.notify();
                }),
                None => state.update(cx, |d, cx| d.said(why, cx)),
            }
        }
    }

    pub(super) fn give_picks(&mut self, chat: &str, elements: Vec<web::Element>, cx: &mut Context<Self>) {
        if elements.is_empty() {
            return;
        }
        self.chat_draft_edit(chat, cx, |d| {
            for element in elements {
                d.pick_element(element);
            }
        });
    }

    /// pocketd may offer designs without their agent tools: nothing answers a bind there, so picks don't wait for one.
    pub(super) fn takes_no_binds(&self) -> bool {
        self.agents.design.online() && !self.agents.design_agent.offered()
    }

    pub(super) fn pick_wait(&self, design: &str, cx: &App) -> Option<&'static str> {
        self.browsers
            .design
            .read(cx)
            .agent
            .binds
            .waits(design)
            .then(|| if self.agents.design.online() { "Adding to chat…" } else { "Offline. Added to chat when the connection returns." })
    }

    /// Runs every frame, as the tabs and what decides the chat change from many places.
    pub(crate) fn pair_design(&mut self, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        if design.read(cx).editors.is_empty() {
            return;
        }
        let Some(tree) = self.session_tree(cx) else { return };
        let was = design.read(cx).agent.paired.as_ref();
        let Some(slot) = self.workspaces.read(cx).get(&tree).and_then(|w| front_design(w, was.map(|p| &p.slot))) else { return };
        if !design.read(cx).editors.contains_key(&slot) {
            return;
        }
        let now = Pairing { tree, slot, chat: self.design_chat(cx) };
        if was == Some(&now) {
            return;
        }
        if let Some(chat) = &now.chat
            && design.read(cx).agent.binds.design_of(chat) != Some(now.slot.1.as_str())
        {
            self.design_bind_beside(&now.slot, chat, cx);
        }
        design.update(cx, |d, _| d.agent.paired = Some(now));
    }

    fn flush_binds(&mut self, cx: &mut Context<Self>) {
        if !self.agents.design.online() {
            return;
        }
        let generation = self.agents.design.generation();
        let design = self.browsers.design.clone();
        design.update(cx, |d, _| {
            d.agent.binds.flush(generation, |chat, id| {
                let ask = self.agents.design_bind(id, chat);
                if let Some(ask) = &ask {
                    self.outbox.local.design(ask);
                }
                ask.is_some()
            });
        });
    }

    /// Sends the binds pocketd hasn't got on this connection, takes what pocketd asked of this desktop, and settles reviews that were waiting.
    pub(crate) fn design_agent_pump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        let open: Vec<String> = design.read(cx).editors.keys().map(|(_, id)| id.clone()).collect();
        let dropped = design.update(cx, |d, _| d.agent.binds.keep_open(|id| open.iter().any(|o| o == id)));
        self.picks_dropped(&dropped, "The element wasn't added to the chat: its design was closed first.", cx);
        if self.takes_no_binds() {
            for (chat, elements) in design.update(cx, |d, _| d.agent.binds.release()) {
                self.give_picks(&chat, elements, cx);
            }
        }
        self.flush_binds(cx);
        for incoming in self.agents.design_agent.take() {
            match incoming {
                Incoming::Activity(a) => self.follow_activity(&a, cx),
                Incoming::Review(review) => self.judge_review(review, false, window, cx),
                Incoming::Cancel(id) => design.update(cx, |d, _| _ = d.agent.reviews.remove(&id)),
            }
        }
        let waiting: Vec<Review> =
            design.read(cx).agent.reviews.values().filter_map(|j| if let Job::Waiting { review, .. } = j { Some(review.clone()) } else { None }).collect();
        for review in waiting {
            self.judge_review(review, false, window, cx);
        }
    }

    /// The link dropped: reviews end unanswered and every pane lets go of its agent.
    pub(crate) fn design_agent_down(&mut self, cx: &mut Context<Self>) {
        self.browsers.design.update(cx, |d, _| d.agent.link_down());
    }

    fn follow_activity(&mut self, a: &Activity, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        if design.read(cx).agent.binds.design_of(&a.agent_id) != Some(a.design_id.as_str()) {
            return;
        }
        let held = self.held_designs(cx);
        let Some(slot) = design.read(cx).editor_of(&a.design_id).filter(|s| held.contains(s) && host_matches(&s.0, &a.host_id)) else { return };
        let Some(editor) = design.read(cx).editors.get(&slot).cloned() else { return };
        let provider = self.agents.get(&a.agent_id).map(|s| s.provider.clone()).unwrap_or_default();
        editor.update(cx, |e, cx| e.agent_activity(a, &provider, cx));
    }

    fn shown(&self, design_id: &str, cx: &App) -> Option<Shown> {
        let design = self.browsers.design.read(cx);
        let presented = self.presented_designs(cx);
        let editor = design.editor_of(design_id).filter(|s| presented.contains(s)).and_then(|s| design.editors.get(&s))?;
        Some(Shown { rev: editor.read(cx).rev() })
    }

    fn judge_review(&mut self, review: Review, last: bool, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown(&review.design_id, cx);
        match judge(&review, shown, web::design::SUPPORTED, last) {
            Verdict::Reply(answer) => self.answer_review(&review.id, &answer, cx),
            Verdict::Wait => self.wait_for_review(review, cx),
            Verdict::Capture => self.capture_review(review, window, cx),
        }
    }

    fn wait_for_review(&mut self, review: Review, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        if matches!(design.read(cx).agent.reviews.get(&review.id), Some(Job::Waiting { .. })) {
            return;
        }
        let id = review.id.clone();
        let wait = Duration::from_millis((review.deadline - DEADLINE_MARGIN_MS - now_ms()).max(0) as u64);
        let due = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |d, cx| d.review_due(&id, cx)).ok();
        });
        design.update(cx, |d, _| _ = d.agent.reviews.insert(review.id.clone(), Job::Waiting { review, _due: due }));
    }

    /// The deadline of a waiting review is near: it is answered with what there is.
    fn review_due(&mut self, id: &str, cx: &mut Context<Self>) {
        let review = match self.browsers.design.read(cx).agent.reviews.get(id) {
            Some(Job::Waiting { review, .. }) => review.clone(),
            _ => return,
        };
        let shown = self.shown(&review.design_id, cx);
        let verdict = judge(&review, shown, web::design::SUPPORTED, true);
        match verdict {
            Verdict::Reply(answer) => self.answer_review(id, &answer, cx),
            Verdict::Wait | Verdict::Capture => {
                self.answer_review(id, &Answer::unavailable(&review.design_id, review.content_rev, "The design wasn't ready in time"), cx)
            }
        }
    }

    fn answer_review(&mut self, id: &str, answer: &Answer, cx: &mut Context<Self>) {
        self.browsers.design.update(cx, |d, _| _ = d.agent.reviews.remove(id));
        if self.agents.design_agent_offered() && self.agents.design.online() {
            self.outbox.local.design_review_result(id, answer);
        }
    }

    fn capture_review(&mut self, review: Review, window: &mut Window, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        let source =
            design.read(cx).editor_of(&review.design_id).and_then(|s| design.read(cx).editors.get(&s).cloned()).and_then(|e| e.read(cx).review_source());
        let Some((binding, doc, parent)) = source else {
            return self.answer_review(
                &review.id,
                &Answer::unavailable(&review.design_id, review.content_rev, "This design can't be shown in this window"),
                cx,
            );
        };
        let id = review.id.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let dir = run_dir(&review.id);
            let made = {
                let dir = dir.clone();
                cx.background_spawn(async move { make_dir(&dir) }).await
            };
            let answer = match made {
                Err(e) => Answer::unavailable(&review.design_id, review.content_rev, &format!("The pictures can't be kept: {e}")),
                Ok(()) => {
                    let mut shots = Vec::new();
                    let mut failure = None;
                    for (i, viewport) in review.viewports.iter().enumerate() {
                        let left = review.deadline - now_ms();
                        if left <= 0 {
                            failure = Some("The review ran out of time".to_string());
                            break;
                        }
                        let mut request = web::design::CaptureRequest::new(web::design::Viewport { width: viewport.width, height: viewport.height });
                        request.timeout = Duration::from_millis(left as u64).min(CAPTURE_WITHIN);
                        request.targets = review.targets.clone();
                        let capture = match web::design::capture(&parent, binding.clone(), &doc, request).await {
                            Ok(c) => c,
                            Err(e) => {
                                failure = Some(e.to_string());
                                break;
                            }
                        };
                        let path = dir.join(format!("review-{}.png", i + 1));
                        let (target, png) = (path.clone(), capture.png);
                        let written =
                            cx.background_spawn(async move { std::fs::write(&target, &png).and_then(|()| std::fs::metadata(&target)).map(|m| m.len()) }).await;
                        match written {
                            Ok(len) if len <= MAX_PICTURE => {
                                shots.push(shot_of(viewport, &path, (capture.width, capture.height), &review.targets, &capture.measures))
                            }
                            Ok(_) => {
                                failure = Some("The picture is too large to hand over".to_string());
                                break;
                            }
                            Err(e) => {
                                failure = Some(format!("The pictures can't be kept: {e}"));
                                break;
                            }
                        }
                    }
                    match failure {
                        Some(why) => Answer::unavailable(&review.design_id, review.content_rev, &why),
                        None => Answer::Ok { design_id: review.design_id.clone(), content_rev: review.content_rev, shots },
                    }
                }
            };
            this.update(cx, |d, cx| d.answer_review(&review.id, &answer, cx)).ok();
        });
        design.update(cx, |d, _| _ = d.agent.reviews.insert(id, Job::Running { _task: task }));
    }

    pub(super) fn design_bound(&mut self, pending: &Pending, refused: Option<String>, cx: &mut Context<Self>) {
        let Pending::Bind { design_id, agent_id } = pending else { return };
        let design = self.browsers.design.clone();
        let Some(why) = refused else {
            let held = design.update(cx, |d, _| d.agent.binds.accepted(agent_id, design_id));
            return self.give_picks(agent_id, held, cx);
        };
        design.update(cx, |d, _| d.agent.binds.refused(agent_id, design_id));
        self.chat_draft_edit(agent_id, cx, |d| super::chip::retire(&mut d.elements, |_, design| (design == design_id).then_some(i64::MAX)));
        self.picks_dropped(std::slice::from_ref(design_id), &why, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use web::design::{Extent, Measure};

    fn viewport(name: &str) -> Viewport {
        Viewport { name: name.into(), width: 390, height: 844 }
    }

    #[test]
    fn a_design_put_beside_a_chat_is_sent_once_per_connection_and_again_after_a_reconnect() {
        let mut b = Binds::default();
        b.want("a1", "d1");
        assert_eq!(b.pending(1), [("a1".to_string(), "d1".to_string())]);
        b.sent("a1", 1);
        assert!(b.pending(1).is_empty());
        assert_eq!(b.pending(3).len(), 1, "a new connection has no binds");
    }

    #[test]
    fn a_bind_is_sent_as_soon_as_it_is_wanted_and_one_that_cant_go_waits() {
        let mut b = Binds::default();
        let mut sent = Vec::new();
        b.want("a1", "d1");
        b.flush(1, |chat, design| {
            sent.push((chat.to_string(), design.to_string()));
            true
        });
        assert_eq!(sent, [("a1".to_string(), "d1".to_string())]);
        assert!(b.pending(1).is_empty());
        b.want("a1", "d2");
        b.flush(1, |_, _| false);
        assert_eq!(b.pending(1), [("a1".to_string(), "d2".to_string())]);
    }

    #[test]
    fn putting_the_design_beside_the_chat_again_sends_it_again() {
        let mut b = Binds::default();
        b.want("a1", "d1");
        b.sent("a1", 0);
        b.want("a1", "d1");
        assert_eq!(b.pending(0).len(), 1, "the agent may have bound another design since");
    }

    #[test]
    fn a_chat_has_one_design_and_the_newest_is_the_one_sent() {
        let mut b = Binds::default();
        b.want("a1", "d1");
        b.want("a1", "d2");
        assert_eq!(b.pending(1), [("a1".to_string(), "d2".to_string())]);
        assert_eq!((b.design_of("a1"), b.design_of("a2")), (Some("d2"), None));
    }

    #[test]
    fn a_refused_bind_is_dropped_but_a_refusal_of_an_older_one_leaves_the_newer() {
        let mut b = Binds::default();
        b.want("a1", "d1");
        b.refused("a1", "d0");
        assert_eq!(b.design_of("a1"), Some("d1"));
        b.refused("a1", "d1");
        assert_eq!(b.design_of("a1"), None);
    }

    #[test]
    fn a_bind_of_a_design_that_is_not_open_any_more_is_forgotten() {
        let mut b = Binds::default();
        b.want("a1", "d1");
        b.want("a2", "d2");
        b.keep_open(|d| d == "d2");
        assert_eq!((b.design_of("a1"), b.design_of("a2")), (None, Some("d2")));
    }

    fn element(selector: &str) -> web::Element {
        web::Element {
            url: super::super::chip::url("h1", "d1", 3),
            selector: selector.into(),
            name: selector.into(),
            text: String::new(),
            html: String::new(),
            width: 1,
            height: 1,
        }
    }

    #[test]
    fn an_element_waits_for_pocketd_to_accept_the_bind_and_the_next_ones_go_at_once() {
        let mut b = Binds::default();
        assert_eq!(b.pick("a1", "d1", element("h1")), None);
        assert_eq!(b.accepted("a1", "d2"), []);
        assert_eq!(b.accepted("a1", "d1"), [element("h1")]);
        assert_eq!(b.pick("a1", "d1", element("p")), Some(element("p")));
        assert_eq!(b.pick("a2", "d1", element("p")), None, "another chat may be of another project");
    }

    #[test]
    fn a_refused_bind_drops_the_elements_that_waited_and_holds_the_next() {
        let mut b = Binds::default();
        b.accepted("a1", "d1");
        b.refused("a1", "d1");
        assert_eq!(b.pick("a1", "d1", element("h1")), None);
        b.refused("a1", "d1");
        assert_eq!(b.accepted("a1", "d1"), []);
    }

    #[test]
    fn an_element_that_waited_through_a_new_revision_is_dropped() {
        let mut b = Binds::default();
        b.pick("a1", "d1", element("h1"));
        assert!(b.retire(|_, _| Some(3)).is_empty() && b.waits("d1"));
        assert_eq!(b.retire(|_, _| Some(4)), ["d1"]);
        assert!(!b.waits("d1"));
        assert_eq!(b.accepted("a1", "d1"), []);
    }

    #[test]
    fn a_wait_ends_and_is_named_when_its_chat_wants_another_design_or_its_design_closes() {
        let mut b = Binds::default();
        for (chat, design) in [("a1", "d1"), ("a2", "d1"), ("a3", "d3")] {
            assert!(b.want(chat, design).is_empty());
            b.pick(chat, design, element("h1"));
        }
        assert!(b.want("a1", "d1").is_empty(), "the same design again");
        assert_eq!(b.want("a1", "d2"), ["d1"]);
        assert!(b.waits("d1"), "the other chat still waits for it");
        assert_eq!(b.keep_open(|d| d != "d3"), ["d3"]);
        assert!(b.keep_open(|d| d != "d3").is_empty(), "said once");
        assert_eq!((b.accepted("a1", "d1"), b.accepted("a2", "d1")), (vec![], vec![element("h1")]));
    }

    #[test]
    fn a_pocketd_that_takes_no_binds_lets_every_waiting_element_go_to_its_chat() {
        let mut b = Binds::default();
        b.pick("a1", "d1", element("h1"));
        b.pick("a1", "d1", element("p"));
        assert_eq!(b.release(), [("a1".to_string(), vec![element("h1"), element("p")])]);
        assert!(!b.waits("d1"));
    }

    #[test]
    fn activity_from_this_mac_matches_a_design_of_its_own_host_or_one_with_no_host_on_record() {
        assert!(host_matches("local", "h1") && host_matches("h1", "h1") && host_matches("h1", ""));
        assert!(!host_matches("h2", "h1"));
    }

    #[test]
    fn a_capture_says_what_each_selector_asked_for_matched_in_the_order_asked() {
        let targets = ["#hero".to_string(), ".cta".to_string(), ".row".to_string()];
        let measures = [
            Measure { matches: 1, extent: Some(Extent { x: 0., y: 64., width: 390., height: 120. }) },
            Measure { matches: 0, extent: None },
            Measure { matches: 4, extent: None },
        ];
        let s = shot_of(&viewport("phone"), Path::new("/tmp/r/review-2.png"), (390, 844), &targets, &measures);
        assert_eq!((s.path.as_str(), s.pixel_width, s.pixel_height, s.viewport.name.as_str()), ("/tmp/r/review-2.png", 390, 844, "phone"));
        assert_eq!(
            s.targets.iter().map(|t| (t.selector.as_str(), t.matches, t.rect.is_some())).collect::<Vec<_>>(),
            [("#hero", 1, true), (".cta", 0, false), (".row", 4, false)]
        );
        assert_eq!(s.targets[0].rect, Some(Rect { x: 0., y: 64., width: 390., height: 120. }));
    }

    #[test]
    fn a_capture_with_fewer_measures_than_selectors_counts_the_rest_as_misses() {
        let targets = ["#a".to_string(), "#b".to_string()];
        let s = shot_of(&viewport("phone"), Path::new("/x.png"), (1, 1), &targets, &[Measure { matches: 1, extent: None }]);
        assert_eq!(s.targets[1].matches, 0);
    }

    #[test]
    fn a_run_gets_a_folder_of_its_own_named_by_nothing_but_letters_and_digits() {
        let (a, b) = (run_dir("r1/../../etc"), run_dir("r1/../../etc"));
        assert_ne!(a, b);
        let name = a.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("zoes-design-review-") && name.ends_with("r1etc") && !name.contains('/'));
        assert_eq!(a.parent(), Some(std::env::temp_dir().as_path()));
    }
}
