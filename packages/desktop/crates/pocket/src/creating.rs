mod sky;

use crate::desktop::Desktop;
use crate::desktop::chrome::{CARD_RADIUS, Screen};
use crate::util::basename;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::*;

/// A create's steps in the order pocketd runs them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Step {
    Prepare,
    Verify,
    Fetch,
    Worktree,
    Copy,
    Setup,
    Agent,
}

impl Step {
    const ALL: [Step; 7] = [Step::Prepare, Step::Verify, Step::Fetch, Step::Worktree, Step::Copy, Step::Setup, Step::Agent];

    fn wire(self) -> &'static str {
        match self {
            Step::Prepare => "prepare",
            Step::Verify => "verify",
            Step::Fetch => "fetch",
            Step::Worktree => "worktree",
            Step::Copy => "copy",
            Step::Setup => "setup",
            Step::Agent => "agent",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Step::Prepare => "Preparing",
            Step::Verify => "Checking branch name",
            Step::Fetch => "Fetching latest changes",
            Step::Worktree => "Creating git worktree",
            Step::Copy => "Copying configuration",
            Step::Setup => "Setting up",
            Step::Agent => "Starting agent",
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Mark {
    Done,
    Active,
    Failed,
    Pending,
}

struct Line {
    step: Step,
    took: Option<Duration>,
    note: String,
}

/// A worktree this window asked pocketd to make, from Send until its agent starts.
pub(crate) struct Create {
    pub(crate) request: String,
    /// Where the worktree goes, until pocketd says where it went.
    pub(crate) path: String,
    spec: Value,
    lines: Vec<Line>,
    at: usize,
    started: Instant,
    step_started: Instant,
    ended: Option<Instant>,
    /// The agent pocketd started, once the create is done.
    agent: Option<String>,
    pub(crate) failed: Option<(String, String)>,
    /// The worktree's terminal is on screen instead.
    pub(crate) output: bool,
}

impl Create {
    pub(crate) fn new(request: String, path: String, spec: Value, now: Instant) -> Self {
        let new = &spec["checkout"]["new"];
        let steps = if new.is_object() {
            let off = |k: &str| new[k].as_bool() == Some(false);
            Step::ALL.into_iter().filter(|s| !(*s == Step::Copy && off("copy") || *s == Step::Setup && off("setup"))).collect()
        } else {
            vec![Step::Prepare, Step::Agent]
        };
        let lines = steps.into_iter().map(|step| Line { step, took: None, note: String::new() }).collect();
        Self { request, path, spec, lines, at: 0, started: now, step_started: now, ended: None, agent: None, failed: None, output: false }
    }

    pub(crate) fn project(&self) -> &str {
        self.spec["project"].as_str().unwrap_or_default()
    }

    pub(crate) fn name(&self) -> String {
        basename(&self.path)
    }

    fn worktree(&self) -> git::Worktree {
        git::Worktree { path: self.path.clone(), branch: self.name(), main: false, made: true, created: None }
    }

    /// The spec's `checkout.new`: what the sheet asked for.
    pub(crate) fn asked(&self) -> &Value {
        &self.spec["checkout"]["new"]
    }

    pub(crate) fn base(&self) -> &str {
        self.spec["checkout"]["new"]["base"].as_str().unwrap_or_default()
    }

    /// Whether the session it starts is a chat, as `Agents::launch` decided.
    pub(crate) fn chat(&self) -> bool {
        self.spec["chat"] == true
    }

    pub(crate) fn prompt(&self) -> &str {
        self.spec["prompt"].as_str().unwrap_or_default()
    }

    /// pocketd sends each step it runs as it starts, so the ones before `step` it didn't send were skipped.
    pub(crate) fn reach(&mut self, step: &str, note: &str, now: Instant) {
        let Some(step) = Step::ALL.into_iter().find(|s| s.wire() == step) else { return };
        let mut i = match self.lines.iter().position(|l| l.step == step) {
            Some(i) => i,
            None => {
                let i = self.lines.iter().position(|l| l.step > step).unwrap_or(self.lines.len());
                self.lines.insert(i, Line { step, took: None, note: String::new() });
                i
            }
        };
        if i > self.at {
            self.lines[self.at].took = Some(now - self.step_started);
            self.lines.drain(self.at + 1..i);
            (self.at, self.step_started) = (self.at + 1, now);
            i = self.at;
        }
        if !note.is_empty() {
            self.lines[i].note = note.to_string();
        }
    }

    /// The steps pocketd never reached were skipped.
    pub(crate) fn finish(&mut self, agent: String, now: Instant) {
        self.lines.truncate(self.at + 1);
        if let Some(l) = self.lines.get_mut(self.at) {
            l.took = Some(now - self.step_started);
        }
        (self.at, self.ended, self.agent) = (self.lines.len(), Some(now), Some(agent));
    }

    /// How far the page has gone, once a finished create holds a beat and leaves.
    fn leaving(&self, now: Instant, reduce_motion: bool) -> Option<f32> {
        let since = now - self.ended.filter(|_| self.agent.is_some())?;
        let t = since.saturating_sub(HOLD).as_secs_f32() / LEAVE.as_secs_f32();
        Some(if reduce_motion && since >= HOLD { 1. } else { t.min(1.) })
    }

    pub(crate) fn fail(&mut self, message: String, detail: String, now: Instant) {
        (self.failed, self.ended) = (Some((message, detail)), Some(now));
    }

    #[cfg(test)]
    pub(crate) fn steps(&self) -> impl Iterator<Item = (Step, Mark, Option<Duration>, &str)> {
        use std::cmp::Ordering;
        self.lines.iter().enumerate().map(|(i, l)| {
            let mark = match i.cmp(&self.at) {
                Ordering::Less => Mark::Done,
                Ordering::Equal if self.failed.is_some() => Mark::Failed,
                Ordering::Equal => Mark::Active,
                Ordering::Greater => Mark::Pending,
            };
            (l.step, mark, l.took, l.note.as_str())
        })
    }

    /// The step on screen, and the one it took over from with when, for the flip between them.
    fn status(&self) -> (&'static str, Option<(&'static str, Instant)>) {
        match self.lines.get(self.at) {
            Some(l) => (l.step.label(), self.at.checked_sub(1).map(|i| (self.lines[i].step.label(), self.step_started))),
            None => (READY, self.lines.last().map(|l| (l.step.label(), self.ended.unwrap_or(self.step_started)))),
        }
    }

    /// The latest note pocketd left on a step reached so far.
    fn note(&self) -> Option<&str> {
        self.lines.iter().take(self.at + 1).rev().map(|l| l.note.as_str()).find(|n| !n.is_empty())
    }

    pub(crate) fn elapsed(&self, now: Instant) -> Duration {
        self.ended.unwrap_or(now) - self.started
    }

    /// Whether git has made the worktree.
    pub(crate) fn made(&self) -> bool {
        self.lines.iter().position(|l| l.step == Step::Worktree).is_none_or(|w| self.at > w)
    }

    /// The spec a retry sends: once the worktree exists, asking for it again would fail as taken.
    pub(crate) fn again(&self) -> Value {
        let mut spec = self.spec.clone();
        if self.made() {
            spec["checkout"] = json!({"worktree": self.path});
        }
        spec
    }
}

pub(crate) fn clock(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

const READY: &str = "Session ready";

const RISE: Duration = Duration::from_millis(240);
/// A finished create's page stays this long, so its last check reads, before it leaves.
const HOLD: Duration = Duration::from_millis(260);
const LEAVE: Duration = Duration::from_millis(150);
/// How long a finished create waits for pocketd to list its agent before its page goes anyway.
const UNLISTED: Duration = Duration::from_secs(2);
/// A handed-off prompt shows as sending this long; by then the transcript holds it.
const FRESH: Duration = Duration::from_secs(10);

/// When a part starts to rise, in ms, and from how far below.
pub(crate) type Part = (f32, f32);
pub(crate) const BAR: Part = (0., 4.);
pub(crate) const BUBBLE: Part = (40., 10.);
pub(crate) const DOCK: Part = (60., 14.);
pub(crate) const THINKING: Part = (140., 8.);
const TITLE: Part = (0., 8.);
const BRANCH: Part = (40., 8.);
const STATUS: Part = (80., 8.);
/// How long a new step's label takes to rise in, and the old one to leave, and how far each moves.
const FLIP_IN: Duration = Duration::from_millis(250);
const FLIP_OUT: Duration = Duration::from_millis(200);
const FLIP_BY: f32 = 10.;
/// Reduced motion cross-fades the labels instead.
const FADE: Duration = Duration::from_millis(150);
const ZOE: ui::Look = ui::Look { acc: ui::Acc::None, body: ui::Body::Mint };
const ZOE_SIZE: f32 = 106.;

/// A part's opacity and how far it still sits below its place.
#[derive(Debug, PartialEq)]
pub(crate) struct Rise {
    opacity: f32,
    offset: f32,
}

impl Rise {
    pub(crate) fn on(&self, el: Div) -> Div {
        el.relative().top(px(self.offset)).opacity(self.opacity)
    }
}

/// `part` `since` its page opened, while it still moves; reduced motion fades it in, all at once.
pub(crate) fn rise(since: Duration, (delay, by): Part, reduce_motion: bool) -> Option<Rise> {
    let ms = since.as_secs_f32() * 1000.;
    if reduce_motion {
        return (ms < 150.).then(|| Rise { opacity: ms / 150., offset: 0. });
    }
    let t = ((ms - delay) / RISE.as_secs_f32() / 1000.).clamp(0., 1.);
    let t = (ms < delay + RISE.as_secs_f32() * 1000.).then(|| ease_out_quint()(t))?;
    Some(Rise { opacity: t, offset: by * (1. - t) })
}

/// The new label rising in and the old one leaving, `since` the step changed, while either still moves.
fn flip(since: Duration, reduce_motion: bool) -> Option<(Rise, Rise)> {
    let (secs, of) = (since.as_secs_f32(), |d: Duration| d.as_secs_f32());
    if reduce_motion {
        let t = (secs / of(FADE)).min(1.);
        return (since < FADE).then_some((Rise { opacity: t, offset: 0. }, Rise { opacity: 1. - t, offset: 0. }));
    }
    let ease = ui::ease::cubic_bezier(0.23, 1., 0.32, 1.);
    let (rise, leave) = (ease((secs / of(FLIP_IN)).min(1.)), ease((secs / of(FLIP_OUT)).min(1.)));
    (since < FLIP_IN).then_some((Rise { opacity: rise, offset: FLIP_BY * (1. - rise) }, Rise { opacity: 1. - leave, offset: -FLIP_BY * leave }))
}

/// A sky's cells across and down, each cell's side in device pixels, and whether it's day.
type SkyKey = (usize, usize, usize, bool);

/// The sky for a card `size` points at `scale`: a cell per about two points, a whole number of device pixels so it stays crisp,
/// and enough of them to cover the card at a fractional scale too.
fn sky_key(size: Size<Pixels>, scale: f32, day: bool) -> SkyKey {
    let cell = (2. * scale).round().max(1.);
    let cells = |side: Pixels| (f32::from(side) * scale / cell).ceil().max(0.) as usize;
    (cells(size.width), cells(size.height), cell as usize, day)
}

const DOCK_IN: Duration = Duration::from_millis(340);

/// A new pane's opacity `since` it appeared, while it still fades in; the design's scale from .97 is left out, as resizing the pane would reflow it each frame.
/// Reduced motion shows it at once.
pub(crate) fn dock_in(since: Duration, reduce_motion: bool) -> Option<f32> {
    (!reduce_motion && since < DOCK_IN).then(|| ui::ease::cubic_bezier(0.23, 1., 0.32, 1.)(since.as_secs_f32() / DOCK_IN.as_secs_f32()))
}

/// A prompt sent with a new session, as its chat opens.
struct Arrival {
    at: Instant,
    prompt: String,
}

pub(crate) enum CreatesEvent {
    Retry(String),
    Edit(String),
    Dismiss(String),
}

#[derive(Default)]
pub(crate) struct Creates {
    pub(crate) list: Vec<Create>,
    shown: Option<String>,
    has_terminal: bool,
    /// A timer redraws the clock while a running create is on screen.
    ticking: bool,
    /// The chats finished creates handed off to, by agent.
    arrivals: HashMap<String, Arrival>,
    /// Prompts of sessions started in place, which have no create page, by request until pocketd makes their terminal.
    asked: HashMap<String, String>,
    /// Those prompts once pocketd made their terminal, by terminal: the agent is listed before it has the prompt.
    opening: HashMap<String, Arrival>,
    /// The sky behind the page, and the one being drawn.
    sky: Option<(SkyKey, Arc<RenderImage>)>,
    drawing: Option<SkyKey>,
}

impl EventEmitter<CreatesEvent> for Creates {}

impl Creates {
    pub(crate) fn get(&mut self, request: &str) -> Option<&mut Create> {
        self.list.iter_mut().find(|c| c.request == request)
    }

    pub(crate) fn show(&mut self, request: String, has_terminal: bool) {
        (self.shown, self.has_terminal) = (Some(request), has_terminal);
    }

    pub(crate) fn remove(&mut self, request: &str) -> Option<Create> {
        let i = self.list.iter().position(|c| c.request == request)?;
        Some(self.list.remove(i))
    }

    /// The create whose progress shows for worktree `tree`.
    pub(crate) fn shown(&self, tree: &str) -> Option<&Create> {
        self.list.iter().find(|c| c.path == tree && !c.output)
    }

    pub(crate) fn show_progress(&mut self, tree: &str) {
        for c in self.list.iter_mut().filter(|c| c.path == tree) {
            c.output = false;
        }
    }

    /// pocketd made this window's create in `cwd`; returns where the create expected it. `cwd` joins its project's
    /// `worktrees` now: the create's terminal arrives before git lists it, and would be taken for a project of its own.
    pub(crate) fn started(&mut self, request: &str, cwd: String, worktrees: &mut HashMap<String, Vec<git::Worktree>>) -> Option<String> {
        let c = self.get(request)?;
        let expected = std::mem::replace(&mut c.path, cwd);
        let listed = worktrees.entry(c.project().to_string()).or_default();
        if !listed.iter().any(|w| w.path == c.path) {
            listed.push(c.worktree());
        }
        Some(expected)
    }

    /// `listed`, then the worktrees of `project` being made that git doesn't list yet.
    pub(crate) fn trees(&self, project: &str, listed: &[git::Worktree]) -> Vec<git::Worktree> {
        let making = self.list.iter().filter(|c| c.project() == project && !listed.iter().any(|w| w.path == c.path));
        listed.iter().cloned().chain(making.map(Create::worktree)).collect()
    }

    /// `setups`, plus each running create keyed by its request.
    pub(crate) fn setups(&self, setups: &HashMap<String, String>) -> HashMap<String, String> {
        let running = self.list.iter().filter(|c| c.failed.is_none()).map(|c| (c.request.clone(), c.path.clone()));
        setups.clone().into_iter().chain(running).collect()
    }

    /// Hands each finished create to its chat once its page has left and pocketd lists its agent; says whether any went.
    fn hand_off(&mut self, listed: impl Fn(&str) -> bool, now: Instant) -> bool {
        let done = |c: &Create| {
            let since = c.ended.map_or(Duration::ZERO, |e| now - e);
            c.agent.as_deref().is_some_and(|a| since >= HOLD + LEAVE && (listed(a) || since > UNLISTED))
        };
        let (done, going): (Vec<_>, Vec<_>) = std::mem::take(&mut self.list).into_iter().partition(done);
        self.list = going;
        self.arrivals.retain(|_, a| now - a.at < FRESH);
        for c in &done {
            self.arrivals.insert(c.agent.clone().unwrap_or_default(), Arrival { at: now, prompt: c.prompt().to_string() });
        }
        !done.is_empty()
    }

    /// A session started in place sent `prompt`; its chat shows it on its way from when pocketd makes its terminal.
    pub(crate) fn sent_in_place(&mut self, request: String, prompt: &str) {
        if !prompt.is_empty() {
            self.asked.insert(request, prompt.to_string());
        }
    }

    pub(crate) fn made_terminal(&mut self, request: &str, terminal: String, now: Instant) {
        self.opening.retain(|_, a| now - a.at < FRESH);
        if let Some(prompt) = self.asked.remove(request) {
            self.opening.insert(terminal, Arrival { at: now, prompt });
        }
    }

    pub(crate) fn failed_in_place(&mut self, request: &str) {
        self.asked.remove(request);
    }

    /// The prompt to show on its way when `agent`'s chat in `terminal` first opens; not once the transcript should hold it, or it would never settle.
    pub(crate) fn unsent(&self, agent: &str, terminal: &str, now: Instant) -> Option<&str> {
        let a = self.arrivals.get(agent).or_else(|| self.opening.get(terminal))?;
        (!a.prompt.is_empty() && now - a.at < FRESH).then_some(a.prompt.as_str())
    }

    /// How far `part` of `agent`'s chat has risen, while it still moves.
    pub(crate) fn arriving(&self, agent: &str, part: Part, now: Instant, reduce_motion: bool) -> Option<Rise> {
        rise(now - self.arrivals.get(agent)?.at, part, reduce_motion)
    }

    /// How far the pane of `agent`'s new chat has come in, while it still moves.
    pub(crate) fn docking(&self, agent: &str, now: Instant, reduce_motion: bool) -> Option<f32> {
        dock_in(now - self.arrivals.get(agent)?.at, reduce_motion)
    }

    pub(crate) fn failed(&self, tree: &str) -> bool {
        self.list.iter().any(|c| c.path == tree && c.failed.is_some())
    }

    /// Draws the sky for `key` off the UI thread unless it's drawn or on its way; swaps it in when done.
    fn draw_sky(&mut self, key: SkyKey, window: &mut Window, cx: &mut Context<Self>) {
        if key.0 == 0 || key.1 == 0 || self.sky.as_ref().is_some_and(|(k, _)| *k == key) || self.drawing.is_some() {
            return;
        }
        self.drawing = Some(key);
        cx.spawn_in(window, async move |this, cx| {
            let (cols, rows, cell, day) = key;
            let image = cx.background_spawn(async move { Arc::new(RenderImage::new(vec![image::Frame::new(sky::image(cols, rows, cell, day))])) }).await;
            this.update_in(cx, |this, window, cx| {
                this.drawing = None;
                let old = if this.list.is_empty() { Some(image) } else { this.sky.replace((key, image)).map(|(_, old)| old) };
                if let Some(old) = old {
                    window.drop_image(old).ok();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Frees the sky once no create is left to show it.
    fn forget_sky(&mut self, cx: &mut App) {
        if let Some((_, sky)) = self.sky.take_if(|_| self.list.is_empty()) {
            cx.drop_image(sky, None);
        }
    }

    /// Forgets a create; its worktree stays `selected` only if git made it.
    pub(crate) fn drop(&mut self, request: &str, selected: &mut Option<String>) -> Option<Create> {
        let c = self.remove(request)?;
        if !c.made() && selected.as_ref() == Some(&c.path) {
            *selected = None;
        }
        Some(c)
    }
}

impl Render for Creates {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(c) = self.shown.as_deref().and_then(|r| self.list.iter().find(|c| c.request == r)) else { return div() };
        let now = Instant::now();
        let reduce = cx.reduce_motion();
        let mut moving = false;
        let mut rising = |el: Div, part: Part| match rise(now - c.started, part, reduce) {
            Some(r) => {
                moving = true;
                r.on(el)
            }
            None => el,
        };
        let zoe = match c.failed {
            Some(_) => ui::mascot(ZOE, ZOE_SIZE, ui::Mood::Oops).into_any_element(),
            None => ui::mascot::watching("create-zoe", ZOE, ZOE_SIZE, reduce).into_any_element(),
        };
        // The design's 128px box leaves room under Zoe that the tight crop drops.
        let zoe = rising(div().mb(px(27.)).child(zoe), TITLE);
        let title = div().text_size(px(24.)).font_weight(FontWeight(550.)).line_height(px(30.)).text_color(TEXT).child(
            match (&c.failed, c.made(), c.agent.is_some()) {
                (None, _, false) => "Creating worktree",
                (None, _, true) => "Worktree ready",
                (Some(_), false, _) => "Couldn't create worktree",
                (Some(_), true, _) => "Couldn't start the session",
            },
        );
        let branch = div()
            .mt(px(10.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .font_family(MONO)
            .text_size(px(12.))
            .line_height(px(18.))
            .text_color(TEXT_3)
            .when(!c.base().is_empty(), |d| d.child(c.base().to_string()).child(icon("arrow-right", 13., TEXT_3)))
            .child(div().text_color(TEXT_BODY).child(c.name()));
        let (title, branch) = (rising(title, TITLE), rising(branch, BRANCH));
        let (label, was) = c.status();
        let (shown, leaving) = match was.and_then(|(was, at)| Some((was, flip(now - at, reduce)?))) {
            Some((was, (rise, leave))) => {
                (rise.on(div().child(label)), Some(div().absolute().right_0().top(px(2. + leave.offset)).opacity(leave.opacity).child(was)))
            }
            None => (div().child(label), None),
        };
        let flipping = leaving.is_some();
        let tone = match (&c.failed, c.agent.is_some()) {
            (Some(_), _) => FAILED_TEXT,
            (None, true) => SUCCESS_TEXT,
            (None, false) => TEXT_2,
        };
        let label = div().relative().h(px(24.)).flex().items_center().whitespace_nowrap().line_height(px(20.)).child(shown).children(leaving);
        let r = c.request.clone();
        let step = div()
            .id("create-status")
            .h(px(30.))
            .px(px(5.))
            .mx(px(-5.))
            .flex()
            .items_center()
            .rounded(px(7.))
            .text_size(px(13.))
            .font_weight(FontWeight(450.))
            .text_color(tone)
            .child(label)
            .when(self.has_terminal, |d| {
                let r = r.clone();
                d.cursor_pointer().hover(|s| s.bg(FILL_1).text_color(TEXT)).tooltip(|window, cx| Tooltip::new("View output").build(window, cx)).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(c) = this.get(&r) {
                            c.output = true;
                        }
                        cx.notify();
                    }),
                )
            });
        let status = div()
            .mt(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(step)
            .child(div().font_family(MONO).text_size(px(12.)).text_color(TEXT_3).child(clock(c.elapsed(now))));
        let status = rising(status, STATUS);
        moving |= flipping;
        let note = c.note().map(|n| div().mt(px(4.)).text_size(px(12.)).text_color(TEXT_3).child(n.to_string()));
        let error = c.failed.clone().map(|(message, detail)| {
            div()
                .mt(px(16.))
                .w_full()
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(FAILED_BG)
                .text_left()
                .text_size(px(13.))
                .text_color(FAILED_TEXT)
                .child(message)
                .when(!detail.is_empty(), |d| d.child(div().font_family(MONO).text_size(px(12.)).text_color(TEXT_2).child(detail)))
        });
        let actions = c.failed.is_some().then(|| {
            let (retry, edit, dismiss, output) = (r.clone(), r.clone(), r.clone(), r.clone());
            div()
                .mt(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .when(self.has_terminal, |d| {
                    d.child(ui::link("create-output", "View output").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(c) = this.get(&output) {
                            c.output = true;
                        }
                        cx.notify();
                    })))
                })
                .child(
                    ui::button("create-dismiss", ui::Variant::Ghost, None, "Dismiss")
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(CreatesEvent::Dismiss(dismiss.clone())))),
                )
                .when(!c.made(), |d| {
                    d.child(
                        ui::button("create-edit", ui::Variant::Secondary, None, "Edit")
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(CreatesEvent::Edit(edit.clone())))),
                    )
                })
                .child(
                    ui::button("create-retry", ui::Variant::Primary, None, "Try again")
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(CreatesEvent::Retry(retry.clone())))),
                )
        });
        let gone = c.leaving(now, reduce).map(|t| ease_out_quint()(t));
        if moving || gone.is_some_and(|t| t < 1.) {
            window.request_animation_frame();
        }
        let page = div()
            .w(px(376.))
            .max_w_full()
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .child(zoe)
            .child(title)
            .child(branch)
            .child(status)
            .children(note)
            .children(error)
            .children(actions);
        let page = match gone {
            Some(t) => Rise { opacity: 1. - t, offset: -6. * t }.on(page),
            None => page,
        };
        let this = cx.entity().downgrade();
        let painted = self.sky.clone();
        let sky = canvas(
            move |bounds, window, cx| {
                let key = sky_key(bounds.size, window.scale_factor(), !is_dark());
                this.update(cx, |c, cx| c.draw_sky(key, window, cx)).ok();
            },
            move |bounds, _, window, _| {
                let Some(((cols, rows, cell, _), image)) = painted else { return };
                let scale = window.scale_factor();
                let drawn = size(px((cols * cell) as f32 / scale), px((rows * cell) as f32 / scale));
                window.paint_image(bounds, Bounds::new(bounds.origin, drawn), Corners::all(px(CARD_RADIUS - 1.)), image, 0, false).ok();
            },
        )
        .absolute()
        .inset_0();
        div().relative().size_full().flex().flex_col().items_center().justify_center().px(px(16.)).child(sky).child(page)
    }
}

/// `el`, rising into `agent`'s chat just opened from its create.
pub(crate) fn arriving(creates: &Entity<Creates>, agent: &str, part: Part, el: Div, window: &mut Window, cx: &App) -> Div {
    match creates.read(cx).arriving(agent, part, Instant::now(), cx.reduce_motion()) {
        Some(r) => {
            window.request_animation_frame();
            r.on(el)
        }
        None => el,
    }
}

impl Desktop {
    /// The create on screen, unless its worktree's terminal is.
    pub(crate) fn shown_create<'a>(&self, cx: &'a App) -> Option<&'a Create> {
        if self.terminals.read(cx).link.is_down() || self.screen != Screen::Sessions {
            return None;
        }
        self.creates.read(cx).shown(&self.place(cx)?)
    }

    /// Hands finished creates to their chats; says whether any went.
    pub(crate) fn hand_off_creates(&mut self, cx: &mut Context<Self>) -> bool {
        let agents = &self.agents;
        self.creates.update(cx, |c, cx| {
            let handed = c.hand_off(|a| agents.get(a).is_some(), Instant::now());
            c.forget_sky(cx);
            handed
        })
    }

    fn tick_create(&mut self, cx: &mut Context<Self>) {
        if self.creates.read(cx).ticking || !self.shown_create(cx).is_some_and(|c| c.failed.is_none()) {
            return;
        }
        self.creates.update(cx, |c, _| c.ticking = true);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let going = this.update(cx, |d, cx| {
                    let handed = d.hand_off_creates(cx);
                    let ticking = d.shown_create(cx).is_some_and(|c| c.failed.is_none());
                    d.creates.update(cx, |c, _| c.ticking = ticking);
                    if ticking || handed {
                        cx.notify();
                    }
                    ticking
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn on_creates_event(&mut self, _: &Entity<Creates>, ev: &CreatesEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            CreatesEvent::Retry(request) => self.retry_create(request, cx),
            CreatesEvent::Edit(request) => self.edit_create(request, window, cx),
            CreatesEvent::Dismiss(request) => {
                self.creates.update(cx, |c, cx| {
                    c.drop(request, &mut self.worktree);
                    c.forget_sky(cx);
                });
                cx.notify();
            }
        }
    }

    fn retry_create(&mut self, request: &str, cx: &mut Context<Self>) {
        let Some(spec) = self.creates.read(cx).list.iter().find(|c| c.request == request).map(|c| c.again()) else { return };
        if let Some(sent) = self.send_create(spec.clone(), cx) {
            self.creates.update(cx, |cs, _| {
                if let Some(c) = cs.get(request) {
                    *c = Create::new(sent, c.path.clone(), spec, Instant::now());
                }
            });
        }
        cx.notify();
    }

    fn edit_create(&mut self, request: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self.creates.update(cx, |cs, cx| {
            let c = cs.drop(request, &mut self.worktree);
            cs.forget_sky(cx);
            c
        }) {
            self.reopen_new_worktree(&c, window, cx);
        }
    }

    pub(crate) fn creating_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if self.hand_off_creates(cx) {
            window.request_animation_frame();
        }
        self.tick_create(cx);
        let Some(c) = self.shown_create(cx) else { return div() };
        let (request, tree) = (c.request.clone(), c.path.clone());
        let has_terminal = self.workspaces.read(cx).get(&tree).is_some_and(|w| w.tree.panes().iter().any(|p| !p.tabs.is_empty()));
        self.creates.update(cx, |c, _| c.show(request, has_terminal));
        // No bar at the window's corner holds the caption buttons, so the strip does, as on the Bots page.
        crate::desktop::caption::set_strip(crate::desktop::caption::HAS_CAPTION);
        let (pad, toggle) = self.bar_start(12., cx);
        let bar = crate::desktop::chrome::drag_area(ui::page_bar()).absolute().top_0().left_0().right_0().pl(px(pad)).children(toggle);
        crate::panels::shell(None, [self.creates.clone().into_any_element(), bar.into_any_element()], [])
    }
}

#[cfg(test)]
mod tests {
    use super::{BUBBLE, Create, Creates, Mark, Rise, Step, clock, dock_in, flip, rise, sky_key};
    use serde_json::json;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    fn spec(copy: bool, setup: bool) -> serde_json::Value {
        json!({"project": "/p", "checkout": {"new": {"name": "fix", "base": "main", "copy": copy, "setup": setup}}, "provider": "claude", "access": "ask", "prompt": "Fix CI"})
    }

    fn create(copy: bool, setup: bool) -> (Create, Instant) {
        let t0 = Instant::now();
        (Create::new("r1".into(), "/w/fix".into(), spec(copy, setup), t0), t0)
    }

    fn marks(c: &Create) -> Vec<(Step, Mark)> {
        c.steps().map(|(s, m, _, _)| (s, m)).collect()
    }

    #[test]
    fn a_new_worktree_lists_only_the_steps_it_asked_for() {
        let steps = |c: Create| c.steps().map(|(s, ..)| s).collect::<Vec<_>>();
        assert_eq!(steps(create(false, true).0), [Step::Prepare, Step::Verify, Step::Fetch, Step::Worktree, Step::Setup, Step::Agent]);
        let existing = json!({"project": "/p", "checkout": {"worktree": "/w/fix"}, "provider": "claude", "access": "ask"});
        assert_eq!(steps(Create::new("r1".into(), "/w/fix".into(), existing, Instant::now())), [Step::Prepare, Step::Agent]);
    }

    #[test]
    fn reaching_a_step_finishes_the_ones_before_it_and_times_them() {
        let (mut c, t0) = create(true, true);
        c.reach("prepare", "", t0);
        c.reach("verify", "", t0 + Duration::from_millis(200));
        c.reach("fetch", "", t0 + Duration::from_millis(500));
        let took: Vec<_> = c.steps().take(3).map(|(_, m, t, _)| (m, t)).collect();
        assert_eq!(took, [(Mark::Done, Some(Duration::from_millis(200))), (Mark::Done, Some(Duration::from_millis(300))), (Mark::Active, None)]);
        assert_eq!(marks(&c)[3], (Step::Worktree, Mark::Pending));
    }

    #[test]
    fn a_note_lands_on_its_step_even_once_past_it() {
        let (mut c, t0) = create(false, false);
        c.reach("verify", "", t0);
        c.reach("fetch", "", t0);
        c.reach("worktree", "", t0);
        c.reach("fetch", "Couldn't fetch, using local main", t0);
        let notes: Vec<_> = c.steps().map(|(s, _, _, n)| (s, n.to_string())).filter(|(_, n)| !n.is_empty()).collect();
        assert_eq!(notes, [(Step::Fetch, "Couldn't fetch, using local main".to_string())]);
        assert_eq!(marks(&c)[3], (Step::Worktree, Mark::Active));
    }

    #[test]
    fn a_step_pocketd_skips_drops_off_the_list_and_one_it_adds_joins_it() {
        let (mut c, t0) = create(false, true);
        c.reach("worktree", "", t0);
        c.reach("agent", "", t0);
        assert!(!marks(&c).iter().any(|(s, _)| *s == Step::Setup));
        let (mut c, t0) = create(false, false);
        for step in ["verify", "fetch", "worktree", "setup"] {
            c.reach(step, "", t0);
        }
        assert_eq!(marks(&c)[4..], [(Step::Setup, Mark::Active), (Step::Agent, Mark::Pending)]);
        c.reach("bogus", "", t0);
        assert_eq!(marks(&c).len(), 6);
    }

    #[test]
    fn a_failure_marks_its_step_and_stops_the_clock() {
        let (mut c, t0) = create(false, true);
        c.reach("setup", "", t0 + Duration::from_secs(2));
        c.fail("Setup exited 1".into(), "npm ERR!".into(), t0 + Duration::from_secs(65));
        assert_eq!(marks(&c).last(), Some(&(Step::Agent, Mark::Pending)));
        assert!(marks(&c).contains(&(Step::Setup, Mark::Failed)));
        assert_eq!(clock(c.elapsed(t0 + Duration::from_secs(300))), "1:05");
    }

    #[test]
    fn a_retry_makes_the_worktree_again_only_if_git_never_made_it() {
        let (mut c, t0) = create(true, true);
        c.reach("worktree", "", t0);
        assert!(!c.made());
        assert_eq!(c.again(), spec(true, true));
        c.reach("setup", "", t0);
        let again = c.again();
        assert!(c.made());
        assert_eq!((&again["checkout"], &again["prompt"]), (&json!({"worktree": "/w/fix"}), &json!("Fix CI")));
    }

    #[test]
    fn a_worktree_being_made_joins_its_project_until_git_lists_it() {
        let mut creates = Creates::default();
        creates.list.push(create(false, false).0);
        let main = git::Worktree { path: "/p".into(), branch: "main".into(), main: true, made: false, created: None };
        let paths = |t: Vec<git::Worktree>| t.into_iter().map(|w| (w.path, w.main)).collect::<Vec<_>>();
        assert_eq!(paths(creates.trees("/p", std::slice::from_ref(&main))), [("/p".to_string(), true), ("/w/fix".to_string(), false)]);
        assert_eq!(paths(creates.trees("/q", &[])), []);
        assert_eq!(creates.started("r1", "/private/w/fix".into(), &mut HashMap::new()), Some("/w/fix".to_string()));
        let listed = [main, git::Worktree { path: "/private/w/fix".into(), branch: "fix".into(), main: false, made: false, created: None }];
        assert_eq!(creates.trees("/p", &listed).len(), 2);
    }

    #[test]
    fn a_started_create_lists_its_worktree_in_its_project_once() {
        let mut creates = Creates::default();
        creates.list.push(create(false, false).0);
        let main = git::Worktree { path: "/p".into(), branch: "main".into(), main: true, made: false, created: None };
        let mut worktrees = HashMap::from([("/p".to_string(), vec![main])]);
        creates.started("r1", "/private/w/fix".into(), &mut worktrees);
        creates.started("r1", "/private/w/fix".into(), &mut worktrees);
        let paths: Vec<_> = worktrees["/p"].iter().map(|w| (w.path.as_str(), w.branch.as_str(), w.main)).collect();
        assert_eq!(paths, [("/p", "main", true), ("/private/w/fix", "fix", false)]);
    }

    #[test]
    fn a_running_create_sets_up_its_worktree_and_a_failed_one_is_marked_failed() {
        let mut creates = Creates::default();
        creates.list.push(create(false, false).0);
        let setups: HashMap<String, String> = [("t1".to_string(), "/w/other".to_string())].into();
        assert_eq!(creates.setups(&setups).len(), 2);
        assert!(!creates.failed("/w/fix"));
        creates.get("r1").unwrap().fail("No".into(), String::new(), Instant::now());
        assert_eq!(creates.setups(&setups), setups);
        assert!(creates.failed("/w/fix"));
    }

    #[test]
    fn viewing_the_output_hides_the_progress_until_its_row_is_picked() {
        let mut creates = Creates::default();
        creates.list.push(create(false, false).0);
        creates.get("r1").unwrap().output = true;
        assert!(creates.shown("/w/fix").is_none());
        creates.show_progress("/w/fix");
        assert!(creates.shown("/w/fix").is_some());
    }

    #[test]
    fn dropping_a_create_deselects_its_worktree_only_if_git_never_made_it() {
        let mut creates = Creates::default();
        let mut selected = Some("/w/fix".to_string());
        creates.list.push(create(false, false).0);
        creates.drop("r1", &mut selected);
        assert_eq!(selected, None);
        let (mut made, t0) = create(false, false);
        for step in ["prepare", "verify", "fetch", "worktree", "agent"] {
            made.reach(step, "", t0);
        }
        creates.list.push(made);
        selected = Some("/w/fix".to_string());
        creates.drop("r1", &mut selected);
        assert_eq!(selected.as_deref(), Some("/w/fix"));
        assert!(creates.list.is_empty());
    }

    #[test]
    fn finishing_marks_every_step_done_and_stops_the_clock() {
        let (mut c, t0) = create(false, false);
        c.reach("verify", "", t0 + Duration::from_secs(1));
        c.finish("a1".into(), t0 + Duration::from_secs(3));
        assert!(marks(&c).iter().all(|(_, m)| *m == Mark::Done));
        assert_eq!(c.elapsed(t0 + Duration::from_secs(9)), Duration::from_secs(3));
    }

    #[test]
    fn a_finished_page_holds_a_beat_then_leaves() {
        let (mut c, t0) = create(false, false);
        assert_eq!(c.leaving(t0, false), None);
        c.finish("a1".into(), t0);
        let at = |ms| c.leaving(t0 + Duration::from_millis(ms), false);
        assert_eq!((at(200), at(335), at(500)), (Some(0.), Some(0.5), Some(1.)));
        assert_eq!(c.leaving(t0 + Duration::from_millis(260), true), Some(1.));
    }

    #[test]
    fn a_finished_create_hands_off_once_its_page_left_and_its_agent_is_listed_or_pocketd_is_slow_to_list_it() {
        let (mut c, t0) = create(false, false);
        c.finish("a1".into(), t0);
        let mut creates = Creates { list: vec![c], ..Default::default() };
        assert!(!creates.hand_off(|_| true, t0 + Duration::from_millis(300)));
        assert!(!creates.hand_off(|_| false, t0 + Duration::from_secs(1)));
        assert!(creates.hand_off(|a| a == "a1", t0 + Duration::from_secs(1)));
        assert!(creates.list.is_empty() && creates.unsent("a1", "t1", t0 + Duration::from_secs(1)) == Some("Fix CI"));

        let (mut c, t0) = create(false, false);
        c.finish("a2".into(), t0);
        creates.list.push(c);
        assert!(creates.hand_off(|_| false, t0 + Duration::from_secs(3)));
    }

    #[test]
    fn a_create_still_going_never_hands_off() {
        let (c, t0) = create(false, false);
        let mut creates = Creates { list: vec![c], ..Default::default() };
        assert!(!creates.hand_off(|_| true, t0 + Duration::from_secs(60)));
        assert_eq!(creates.list.len(), 1);
    }

    #[test]
    fn a_handed_off_prompt_shows_as_sending_only_while_fresh() {
        let (mut c, t0) = create(false, false);
        c.finish("a1".into(), t0);
        let mut creates = Creates { list: vec![c], ..Default::default() };
        creates.hand_off(|_| true, t0 + Duration::from_secs(1));
        assert_eq!(creates.unsent("a1", "t1", t0 + Duration::from_secs(2)), Some("Fix CI"));
        assert_eq!(creates.unsent("a1", "t1", t0 + Duration::from_secs(30)), None);
        assert_eq!(creates.unsent("other", "t1", t0), None);
    }

    #[test]
    fn a_prompt_sent_in_place_shows_as_sending_from_when_its_terminal_is_made() {
        let (mut creates, t0) = (Creates::default(), Instant::now());
        creates.sent_in_place("r1".into(), "Fix CI");
        assert_eq!(creates.unsent("a1", "t1", t0), None);
        creates.made_terminal("r1", "t1".into(), t0);
        assert_eq!(creates.unsent("a1", "t1", t0 + Duration::from_secs(2)), Some("Fix CI"));
        assert_eq!(creates.unsent("a1", "t1", t0 + Duration::from_secs(30)), None);
        assert_eq!(creates.unsent("a1", "t2", t0), None);
    }

    #[test]
    fn a_session_that_failed_to_start_in_place_forgets_its_prompt() {
        let (mut creates, t0) = (Creates::default(), Instant::now());
        creates.sent_in_place("r1".into(), "Fix CI");
        creates.failed_in_place("r1");
        creates.made_terminal("r1", "t1".into(), t0);
        assert_eq!(creates.unsent("a1", "t1", t0), None);
    }

    #[test]
    fn the_page_shows_the_live_step_and_the_one_it_took_over_from() {
        let (mut c, t0) = create(false, false);
        assert_eq!(c.status(), ("Preparing", None));
        let t1 = t0 + Duration::from_secs(1);
        c.reach("fetch", "", t1);
        assert_eq!(c.status(), ("Fetching latest changes", Some(("Preparing", t1))));
        let t2 = t0 + Duration::from_secs(3);
        c.finish("a1".into(), t2);
        assert_eq!(c.status(), ("Session ready", Some(("Fetching latest changes", t2))));
    }

    #[test]
    fn a_note_stays_on_screen_past_its_step_until_a_newer_one() {
        let (mut c, t0) = create(false, false);
        assert_eq!(c.note(), None);
        c.reach("fetch", "Couldn't fetch, using local main", t0);
        c.reach("worktree", "", t0);
        assert_eq!(c.note(), Some("Couldn't fetch, using local main"));
        c.reach("worktree", "Reusing branch fix", t0);
        assert_eq!(c.note(), Some("Reusing branch fix"));
    }

    #[test]
    fn the_sky_covers_its_card_in_whole_device_pixels_at_any_scale() {
        for scale in [1., 1.1, 1.5, 2., 2.25] {
            let (cols, rows, cell, _) = sky_key(gpui_kit::size(gpui_kit::px(600.), gpui_kit::px(481.)), scale, true);
            assert!((cols * cell) as f32 >= 600. * scale && (rows * cell) as f32 >= 481. * scale, "{scale}");
        }
        assert_eq!(sky_key(gpui_kit::size(gpui_kit::px(600.), gpui_kit::px(480.)), 2., false), (300, 240, 4, false));
    }

    #[test]
    fn a_new_step_rises_in_as_the_last_one_leaves_upward() {
        let at = |ms, reduce| flip(Duration::from_millis(ms), reduce);
        assert_eq!(at(0, false), Some((Rise { opacity: 0., offset: 10. }, Rise { opacity: 1., offset: 0. })));
        assert!(at(200, false).is_some_and(|(rise, leave)| rise.opacity > 0.9 && leave == Rise { opacity: 0., offset: -10. }));
        assert_eq!(at(250, false), None);
        assert_eq!(at(75, true), Some((Rise { opacity: 0.5, offset: 0. }, Rise { opacity: 0.5, offset: 0. })));
        assert_eq!(at(150, true), None);
    }

    #[test]
    fn a_part_waits_its_turn_then_rises_into_place() {
        let at = |ms| rise(Duration::from_millis(ms), BUBBLE, false);
        assert_eq!(at(20), Some(Rise { opacity: 0., offset: 10. }));
        assert!(at(160).is_some_and(|r| r.opacity > 0.5 && r.offset < 5.));
        assert_eq!(at(280), None);
    }

    #[test]
    fn reduced_motion_fades_every_part_in_at_once() {
        assert_eq!(rise(Duration::from_millis(75), BUBBLE, true), Some(Rise { opacity: 0.5, offset: 0. }));
        assert_eq!(rise(Duration::from_millis(150), BUBBLE, true), None);
    }

    #[test]
    fn a_new_pane_fades_in_over_a_third_of_a_second_unless_motion_is_reduced() {
        let at = |ms: u64, reduce: bool| dock_in(Duration::from_millis(ms), reduce);
        assert_eq!(at(0, false), Some(0.));
        assert!(at(170, false).is_some_and(|o| o > 0.5 && o < 1.));
        assert_eq!([at(340, false), at(0, true)], [None, None]);
    }
}
