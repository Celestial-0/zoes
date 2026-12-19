use super::send_button::stop_square;
use super::{ChatBoxEvent, ComposerState};
use crate::desktop::Desktop;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use serde_json::json;
use std::ops::Range;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use theme::*;

/// So coming back to the window doesn't start a check each time.
const RECHECK: Duration = Duration::from_secs(60);
const CHECK_WITHIN: Duration = Duration::from_secs(15);
const START_WITHIN: Duration = Duration::from_secs(30);
const END_WITHIN: Duration = Duration::from_secs(30);
const HEAR_EVERY: Duration = Duration::from_millis(200);

#[derive(Clone, PartialEq)]
pub(crate) enum Target {
    /// A chat's input, by agent.
    Chat(String),
    Prompt(Entity<TextareaState>),
}

enum Phase<T> {
    Unavailable,
    Idle,
    Starting { target: T, cancelled: bool },
    Listening { target: T, since: Instant },
    Finishing { target: T, elapsed: Duration, insert: bool },
}

/// Dictation on this machine, which pocketd lets one chat use at a time.
pub(crate) struct Voice<T> {
    phase: Phase<T>,
    checked: Option<Instant>,
    /// The words heard so far, put in the input of the dictation that listens.
    shown: Option<(T, Shown)>,
}

impl<T> Default for Voice<T> {
    fn default() -> Self {
        Self { phase: Phase::Unavailable, checked: None, shown: None }
    }
}

/// Words a dictation put in its input before it ended, and where, so newer words replace them.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    at: usize,
    text: String,
    /// What the words were written over, which a dictation that ends without any puts back.
    under: String,
}

impl Shown {
    /// Where the words are in `value`: where they were put, else their last place once an edit before them moved them.
    fn find(&self, value: &str) -> Option<Range<usize>> {
        let at = self.at..self.at + self.text.len();
        if value.get(at.clone()) == Some(self.text.as_str()) {
            return Some(at);
        }
        value.rfind(&self.text).map(|i| i..i + self.text.len())
    }
}

/// The edit that writes `said` into `value` over the words `shown` before, or at `selection` when there are none, and
/// what it then shows. An empty `said` puts back what they were written over. None when `value` already shows it, or
/// there is nothing to take out.
fn written(value: &str, selection: Range<usize>, shown: Option<&Shown>, said: &str) -> Option<(Range<usize>, Shown)> {
    let found = shown.and_then(|s| s.find(value));
    if found.is_none() && said.trim().is_empty() {
        return None;
    }
    let range = found.clone().unwrap_or(selection);
    let under = match (shown, &found) {
        (Some(s), Some(_)) => s.under.clone(),
        _ => value[range.clone()].to_string(),
    };
    let text = if said.trim().is_empty() { under.clone() } else { spaced(&value[..range.start], &value[range.end..], said) };
    let now = Shown { at: range.start, text, under };
    (shown != Some(&now) || found.is_none()).then_some((range, now))
}

#[derive(Debug, PartialEq)]
pub(super) enum Order {
    Nothing,
    Stop,
    Cancel,
}

#[derive(Debug, PartialEq)]
pub(super) enum Started {
    Listening,
    Failed(String),
    /// The press that cancelled came before pocketd began recording, so it is told to stop.
    Cancel,
    Nothing,
}

#[derive(Debug, PartialEq)]
pub(super) enum Done<T> {
    Insert { target: T, text: String },
    Failed(String),
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Clock {
    Running(Instant),
    Stopped(Duration),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pill {
    clock: Clock,
    lively: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Show {
    Hidden,
    Mic,
    Pill(Pill),
}

impl<T: Clone + PartialEq> Voice<T> {
    pub(super) fn due_check(&mut self, now: Instant) -> bool {
        let due = matches!(self.phase, Phase::Unavailable | Phase::Idle) && self.checked.is_none_or(|at| now.duration_since(at) >= RECHECK);
        if due {
            self.checked = Some(now);
        }
        due
    }

    pub(super) fn checked(&mut self, usable: bool) {
        match self.phase {
            Phase::Unavailable if usable => self.phase = Phase::Idle,
            Phase::Idle if !usable => self.phase = Phase::Unavailable,
            _ => {}
        }
    }

    pub(crate) fn owns(&self, target: &T) -> bool {
        match &self.phase {
            Phase::Starting { target: of, .. } | Phase::Listening { target: of, .. } | Phase::Finishing { target: of, .. } => of == target,
            Phase::Unavailable | Phase::Idle => false,
        }
    }

    pub(super) fn show(&self, target: &T) -> Show {
        match &self.phase {
            Phase::Unavailable => Show::Hidden,
            Phase::Idle => Show::Mic,
            _ if !self.owns(target) => Show::Hidden,
            Phase::Starting { .. } => Show::Pill(Pill { clock: Clock::Stopped(Duration::ZERO), lively: false }),
            Phase::Listening { since, .. } => Show::Pill(Pill { clock: Clock::Running(*since), lively: true }),
            Phase::Finishing { elapsed, .. } => Show::Pill(Pill { clock: Clock::Stopped(*elapsed), lively: false }),
        }
    }

    pub(super) fn begin(&mut self, target: T) -> bool {
        if !matches!(self.phase, Phase::Idle) {
            return false;
        }
        self.phase = Phase::Starting { target, cancelled: false };
        self.shown = None;
        true
    }

    pub(super) fn started(&mut self, reply: Result<(), String>, now: Instant) -> Started {
        let Phase::Starting { target, cancelled } = &self.phase else { return Started::Nothing };
        let (target, cancelled) = (target.clone(), *cancelled);
        match (reply, cancelled) {
            (Ok(()), false) => {
                self.phase = Phase::Listening { target, since: now };
                Started::Listening
            }
            (Ok(()), true) => {
                self.phase = Phase::Finishing { target, elapsed: Duration::ZERO, insert: false };
                Started::Cancel
            }
            (Err(error), false) => {
                self.phase = Phase::Idle;
                Started::Failed(error)
            }
            (Err(_), true) => {
                self.phase = Phase::Idle;
                Started::Nothing
            }
        }
    }

    fn listening(&self) -> Option<(&T, Instant)> {
        match &self.phase {
            Phase::Listening { target, since } => Some((target, *since)),
            _ => None,
        }
    }

    pub(super) fn stop(&mut self, now: Instant) -> Order {
        self.leave(now, true)
    }

    pub(super) fn cancel(&mut self, now: Instant) -> Order {
        self.leave(now, false)
    }

    fn leave(&mut self, now: Instant, insert: bool) -> Order {
        match &mut self.phase {
            // Nothing records yet; the start's reply finds the press and ends the recording that began.
            Phase::Starting { cancelled, .. } => {
                *cancelled = true;
                Order::Nothing
            }
            Phase::Listening { target, since } => {
                self.phase = Phase::Finishing { target: target.clone(), elapsed: now.duration_since(*since), insert };
                if insert { Order::Stop } else { Order::Cancel }
            }
            Phase::Finishing { insert: kept, .. } => {
                *kept &= insert;
                Order::Nothing
            }
            Phase::Unavailable | Phase::Idle => Order::Nothing,
        }
    }

    pub(super) fn finished(&mut self, reply: Result<String, String>) -> Done<T> {
        let Phase::Finishing { target, insert, .. } = &self.phase else { return Done::Nothing };
        let (target, insert) = (target.clone(), *insert);
        self.phase = Phase::Idle;
        match reply {
            Err(error) => Done::Failed(error),
            Ok(text) if insert && !text.trim().is_empty() => Done::Insert { target, text },
            Ok(_) => Done::Nothing,
        }
    }
}

impl Pill {
    /// Names the view that draws it, which keeps the first content it was given.
    fn key(self, still: bool) -> usize {
        let clock = match self.clock {
            Clock::Running(_) => 0,
            Clock::Stopped(at) => 1 + at.as_millis() as usize,
        };
        clock * 2 + usize::from(still)
    }
}

/// `text` as typed between `before` and `after`, spaced from the words beside it.
pub(super) fn spaced(before: &str, after: &str, text: &str) -> String {
    let text = text.trim();
    let lead = if before.ends_with(|c: char| !c.is_whitespace()) { " " } else { "" };
    let trail = if after.starts_with(char::is_alphanumeric) { " " } else { "" };
    format!("{lead}{text}{trail}")
}

fn clock_label(at: Duration) -> String {
    let s = at.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// Each bar's period and how far into it the bar starts, in seconds.
const BARS: [(f32, f32); 5] = [(0.74, 0.), (0.58, 0.17), (0.87, 0.32), (0.68, 0.46), (0.74, 0.61)];
const LIVELY: [(f32, f32); 5] = [(0., 1.), (0.32, 3.8), (0.68, 1.6), (0.82, 2.3), (1., 1.)];
const QUIET: [(f32, f32); 3] = [(0., 1.), (0.5, 1.32), (1., 1.)];
const BAR_REST: f32 = 3.;

/// How many times its resting height bar `bar` stands `secs` into the dance.
fn bar_scale(bar: usize, secs: f32, lively: bool) -> f32 {
    let (period, lead) = BARS[bar];
    let at = ((secs + lead) / period).fract();
    let keys: &[(f32, f32)] = if lively { &LIVELY } else { &QUIET };
    let i = keys.windows(2).position(|w| at <= w[1].0).unwrap_or(0);
    let ((from_at, from), (to_at, to)) = (keys[i], keys[i + 1]);
    let k = (at - from_at) / (to_at - from_at);
    from + (to - from) * k * k * (3. - 2. * k)
}

static DANCE_BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);

fn ink() -> Hsla {
    rgb(if is_dark() { 0xf4f4f4 } else { 0x222222 }).into()
}

fn meter(lively: bool, still: bool) -> Div {
    let secs = DANCE_BEGAN.elapsed().as_secs_f32();
    div().h(px(16.)).flex().items_center().gap(px(2.)).opacity(0.68).children((0..BARS.len()).map(|bar| {
        let scale = if still { 1. } else { bar_scale(bar, secs, lively) };
        div().w(px(2.)).h(px(BAR_REST * scale)).rounded(px(2.)).bg(ink())
    }))
}

fn timer(clock: Clock) -> Div {
    let at = match clock {
        Clock::Running(since) => since.elapsed(),
        Clock::Stopped(at) => at,
    };
    let digits = FontFeatures::new([(FontFeatureTag::expect_valid(*b"tnum"), 1)]);
    div().text_size(px(15.)).line_height(relative(1.)).font_features(digits).child(clock_label(at))
}

fn content(pill: Pill, still: bool) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(ink())
        .child(stop_square(ink()))
        .child(div().flex().items_center().gap(px(6.)).with_animation(
            "voice-pill",
            Animation::new(Duration::from_secs(1)).repeat_synced().with_max_fps(30.),
            move |d, _| d.child(timer(pill.clock)).child(meter(pill.lively, still)),
        ))
        .into_any_element()
}

fn mic(id: ElementId, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(FILL_2)
        .cursor_pointer()
        .hover(|s| s.bg(SEPARATOR_STRONG))
        .active(|s| s.bg(FILL_4))
        .child(icon("mic", 18., TEXT))
        .tooltip(|window, cx| Tooltip::new("Dictate").build(window, cx))
        .on_click(press)
}

fn pill(id: ElementId, pill: Pill, still: bool, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let (rest, hover) = if is_dark() { (0x303030, 0x383838) } else { (0xebebeb, 0xdedede) };
    div()
        .id(id)
        .h(px(28.))
        .px(px(10.))
        .flex_none()
        .flex()
        .items_center()
        .rounded(px(14.))
        .bg(rgb(rest))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover)))
        .tooltip(|window, cx| Tooltip::new("Stop and edit · ⏎").build(window, cx))
        .on_click(press)
        .child(ui::own_view(("voice-pill", pill.key(still)), move || content(pill, still)))
}

/// `voice` is `host`'s own, passed in because the chat box draws this while `host` is being updated.
pub(crate) fn control(host: &Entity<ComposerState>, voice: &Voice<Target>, target: Target, id: ElementId, still: bool) -> Option<AnyElement> {
    let (begin, end, of) = (host.clone(), host.clone(), target.clone());
    match voice.show(&target) {
        Show::Hidden => None,
        Show::Mic => Some(mic(id, move |_, window, cx| begin.update(cx, |this, cx| this.dictate(target.clone(), window, cx))).into_any_element()),
        Show::Pill(shown) => {
            Some(pill(id, shown, still, move |_, window, cx| _ = end.update(cx, |this, cx| this.stop_dictation(&of, window, cx))).into_any_element())
        }
    }
}

impl Desktop {
    /// Ends the dictation into the New session prompt, keeping its words or not; returns whether there was one, so the key is taken.
    pub(crate) fn leave_prompt_dictation(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let target = Target::Prompt(self.new_form.read(cx).prompt.clone());
        self.chats.composer.update(cx, |c, cx| c.leave_dictation(&target, keep, window, cx))
    }
}

impl ComposerState {
    pub(crate) fn check_voice(&mut self, cx: &mut Context<Self>) {
        if !self.voice.due_check(Instant::now()) {
            return;
        }
        let reply = ask("voice.check", CHECK_WITHIN, cx);
        cx.spawn(async move |this, cx| {
            let usable = reply.await.is_ok();
            _ = this.update(cx, |this, cx| {
                this.voice.checked(usable);
                cx.notify();
            });
        })
        .detach();
    }

    fn dictate(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if !self.voice.begin(target) {
            return;
        }
        cx.notify();
        let reply = ask("voice.start", START_WITHIN, cx);
        cx.spawn_in(window, async move |this, cx| {
            let reply = reply.await.map(|_| ());
            _ = this.update_in(cx, |this, window, cx| {
                match this.voice.started(reply, Instant::now()) {
                    Started::Listening => this.hear(window, cx),
                    Started::Nothing => {}
                    Started::Failed(error) => cx.emit(ChatBoxEvent::Failed(error)),
                    Started::Cancel => this.end("voice.cancel", window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, since)) = self.voice.listening() else { return };
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(HEAR_EVERY).await;
                let Ok(reply) = this.update(cx, |_, cx| ask("voice.heard", HEAR_EVERY * 5, cx)) else { return };
                let heard = reply.await;
                let on = this.update_in(cx, |this, window, cx| {
                    let Some(target) = this.voice.listening().filter(|(_, at)| *at == since).map(|(t, _)| t.clone()) else { return false };
                    // An older pocketd has no voice.heard; its words come only when the dictation ends.
                    let Ok(m) = heard else { return false };
                    this.write_dictated(&target, &m.text, window, cx);
                    true
                });
                if !matches!(on, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Stops `target`'s dictation and keeps its words; returns whether there was one, so its Enter is taken.
    pub(crate) fn stop_dictation(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.leave_dictation(target, true, window, cx)
    }

    /// Cancels `target`'s dictation; returns whether there was one, so its Esc is taken.
    pub(super) fn cancel_dictation(&mut self, target: &Target, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.leave_dictation(target, false, window, cx)
    }

    fn leave_dictation(&mut self, target: &Target, keep: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.voice.owns(target) {
            return false;
        }
        let now = Instant::now();
        match if keep { self.voice.stop(now) } else { self.voice.cancel(now) } {
            Order::Nothing => {}
            Order::Stop => self.end("voice.stop", window, cx),
            Order::Cancel => self.end("voice.cancel", window, cx),
        }
        cx.notify();
        true
    }

    fn end(&mut self, op: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let reply = ask(op, END_WITHIN, cx);
        cx.spawn_in(window, async move |this, cx| {
            let reply = reply.await.map(|m| m.text);
            _ = this.update_in(cx, |this, window, cx| {
                let erase = this.voice.shown.as_ref().map(|(target, _)| target.clone());
                match this.voice.finished(reply) {
                    Done::Insert { target, text } => this.write_dictated(&target, &text, window, cx),
                    done => {
                        if let Some(target) = erase {
                            this.write_dictated(&target, "", window, cx);
                        }
                        if let Done::Failed(error) = done {
                            cx.emit(ChatBoxEvent::Failed(error));
                        }
                    }
                }
                this.voice.shown = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts `text` in the input it was said for, over the words heard before it or at the cursor, or at the end of its
    /// chat's draft when another chat holds the input. An empty `text` takes the heard words out.
    fn write_dictated(&mut self, target: &Target, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.voice.shown.take().filter(|(of, _)| of == target).map(|(_, s)| s);
        let input = match target {
            Target::Prompt(prompt) => prompt.clone(),
            Target::Chat(agent) if self.holds(agent) => self.input.clone(),
            Target::Chat(agent) => {
                let (draft, _) = self.drafts.parked_mut(agent);
                let end = draft.len()..draft.len();
                let edit = written(draft, end, shown.as_ref(), text);
                self.voice.shown = keep(
                    target,
                    shown,
                    edit.map(|(range, now)| {
                        draft.replace_range(range, &now.text);
                        now
                    }),
                );
                return;
            }
        };
        let (value, selection) = (input.read(cx).value(), input.read(cx).selected_range());
        let edit = written(&value, selection, shown.as_ref(), text);
        self.voice.shown = keep(
            target,
            shown,
            edit.map(|(range, now)| {
                input.update(cx, |s, cx| {
                    let (kept, reversed) = (outside(s.selected_range(), &range, now.text.len()), s.is_selection_reversed());
                    s.set_selected_range(range, cx);
                    s.replace_text_in_range(None, &now.text, window, cx);
                    if let Some(selection) = kept {
                        s.set_selected_range_with_direction(selection, reversed, cx);
                    }
                });
                now
            }),
        );
    }
}

/// The user's selection once `range` is rewritten `len` bytes long, when it lies apart from `range`; None when it
/// touches it, where the cursor follows the words.
fn outside(selection: Range<usize>, range: &Range<usize>, len: usize) -> Option<Range<usize>> {
    if selection.end < range.start {
        return Some(selection);
    }
    let moved = |i: usize| i - range.len() + len;
    (selection.start > range.end).then(|| moved(selection.start)..moved(selection.end))
}

/// What a dictation shows after a write: the words just written, else what it showed before.
fn keep(target: &Target, before: Option<Shown>, written: Option<Shown>) -> Option<(Target, Shown)> {
    written.or(before).map(|s| (target.clone(), s))
}

/// An op of this machine's pocketd, answered off the UI thread: voice is always local, wherever the chat's project is.
fn ask(op: &'static str, within: Duration, cx: &mut Context<ComposerState>) -> Task<Result<daemon::Msg, String>> {
    cx.background_executor().spawn(async move { daemon::request_to(&daemon::Endpoint::own(), &json!({ "op": op }), within) })
}

/// Checks for voice at launch and again when the window is used, which is when Claude Code may have been installed or signed in.
pub(super) fn watch(window: &mut Window, cx: &mut Context<Desktop>) -> Subscription {
    let check = |d: &mut Desktop, cx: &mut App| d.chats.composer.update(cx, |c, cx| c.check_voice(cx));
    cx.spawn(async move |this, cx| _ = this.update(cx, |d, cx| check(d, cx))).detach();
    cx.observe_window_activation(window, move |d, window, cx| {
        if window.is_window_active() {
            check(d, cx);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{BARS, Clock, Done, Order, Pill, Show, Shown, Started, Voice, bar_scale, clock_label, outside, spaced, written};
    use std::time::{Duration, Instant};

    fn ready() -> Voice<&'static str> {
        let mut voice = Voice::default();
        voice.checked(true);
        voice
    }

    fn listening(now: Instant) -> Voice<&'static str> {
        let mut voice = ready();
        assert!(voice.begin("a"));
        assert_eq!(voice.started(Ok(()), now), Started::Listening);
        voice
    }

    #[test]
    fn the_mic_stays_hidden_until_a_check_finds_voice_usable() {
        let mut voice = Voice::<&str>::default();
        assert_eq!(voice.show(&"a"), Show::Hidden);
        voice.checked(false);
        assert_eq!(voice.show(&"a"), Show::Hidden);
        voice.checked(true);
        assert_eq!(voice.show(&"a"), Show::Mic);
    }

    #[test]
    fn checks_wait_a_minute_between_them() {
        let (mut voice, t0) = (Voice::<&str>::default(), Instant::now());
        assert!(voice.due_check(t0));
        assert!(!voice.due_check(t0 + Duration::from_secs(59)));
        assert!(voice.due_check(t0 + Duration::from_secs(60)));
        voice.checked(true);
        assert!(!voice.due_check(t0 + Duration::from_secs(119)));
        assert!(voice.due_check(t0 + Duration::from_secs(120)));
    }

    #[test]
    fn the_mic_hides_again_when_a_later_check_finds_voice_unusable() {
        let mut voice = ready();
        voice.checked(false);
        assert_eq!(voice.show(&"a"), Show::Hidden);
    }

    #[test]
    fn a_check_never_moves_a_dictation_on_its_way() {
        let t0 = Instant::now();
        let mut voice = listening(t0);
        voice.checked(true);
        assert_eq!(voice.show(&"a"), Show::Pill(Pill { clock: Clock::Running(t0), lively: true }));
    }

    #[test]
    fn pressing_the_mic_shows_a_quiet_pill_at_zero() {
        let mut voice = ready();
        assert!(voice.begin("a"));
        assert_eq!(voice.show(&"a"), Show::Pill(Pill { clock: Clock::Stopped(Duration::ZERO), lively: false }));
    }

    #[test]
    fn the_clock_runs_from_the_moment_pocketd_starts_listening() {
        let t0 = Instant::now();
        let voice = listening(t0);
        assert_eq!(voice.show(&"a"), Show::Pill(Pill { clock: Clock::Running(t0), lively: true }));
    }

    #[test]
    fn a_second_dictation_cannot_begin_while_one_is_on() {
        let mut voice = listening(Instant::now());
        assert!(!voice.begin("b"));
        assert!(voice.owns(&"a"));
    }

    #[test]
    fn another_chat_shows_neither_mic_nor_pill_while_one_dictates() {
        let voice = listening(Instant::now());
        assert_eq!(voice.show(&"b"), Show::Hidden);
        assert!(!voice.owns(&"b"));
    }

    #[test]
    fn stopping_waits_for_the_transcript_then_inserts_it_for_the_chat_it_began_in() {
        let t0 = Instant::now();
        let mut voice = listening(t0);
        assert_eq!(voice.stop(t0 + Duration::from_secs(7)), Order::Stop);
        assert_eq!(voice.show(&"a"), Show::Pill(Pill { clock: Clock::Stopped(Duration::from_secs(7)), lively: false }));
        assert_eq!(voice.finished(Ok("fix the bug".into())), Done::Insert { target: "a", text: "fix the bug".into() });
        assert_eq!(voice.show(&"a"), Show::Mic);
    }

    #[test]
    fn escape_while_listening_cancels_and_inserts_nothing() {
        let t0 = Instant::now();
        let mut voice = listening(t0);
        assert_eq!(voice.cancel(t0 + Duration::from_secs(2)), Order::Cancel);
        assert_eq!(voice.finished(Ok("said before escape".into())), Done::Nothing);
        assert_eq!(voice.show(&"a"), Show::Mic);
    }

    #[test]
    fn escape_while_transcribing_drops_the_transcript() {
        let t0 = Instant::now();
        let mut voice = listening(t0);
        assert_eq!(voice.stop(t0 + Duration::from_secs(2)), Order::Stop);
        assert_eq!(voice.cancel(t0 + Duration::from_secs(3)), Order::Nothing);
        assert_eq!(voice.finished(Ok("said before escape".into())), Done::Nothing);
    }

    #[test]
    fn escape_before_pocketd_listens_ends_the_recording_it_then_begins() {
        let mut voice = ready();
        voice.begin("a");
        assert_eq!(voice.cancel(Instant::now()), Order::Nothing);
        assert_eq!(voice.started(Ok(()), Instant::now()), Started::Cancel);
        assert_eq!(voice.finished(Ok(String::new())), Done::Nothing);
        assert_eq!(voice.show(&"a"), Show::Mic);
    }

    #[test]
    fn a_start_that_failed_after_escape_says_nothing() {
        let mut voice = ready();
        voice.begin("a");
        voice.cancel(Instant::now());
        assert_eq!(voice.started(Err("No audio detected".into()), Instant::now()), Started::Nothing);
        assert_eq!(voice.show(&"a"), Show::Mic);
    }

    #[test]
    fn a_failed_start_returns_to_idle_with_pocketds_words() {
        let mut voice = ready();
        voice.begin("a");
        assert_eq!(voice.started(Err("Voice mode needs SoX".into()), Instant::now()), Started::Failed("Voice mode needs SoX".into()));
        assert_eq!(voice.show(&"a"), Show::Mic);
    }

    #[test]
    fn a_failed_stop_returns_to_idle_with_pocketds_words() {
        let t0 = Instant::now();
        let mut voice = listening(t0);
        voice.stop(t0);
        assert_eq!(voice.finished(Err("No speech detected".into())), Done::Failed("No speech detected".into()));
        assert_eq!(voice.show(&"a"), Show::Mic);
    }

    #[test]
    fn an_empty_transcript_inserts_nothing() {
        let t0 = Instant::now();
        let mut voice = listening(t0);
        voice.stop(t0);
        assert_eq!(voice.finished(Ok("  ".into())), Done::Nothing);
    }

    #[test]
    fn replies_that_match_no_phase_are_ignored() {
        let t0 = Instant::now();
        let mut voice = ready();
        assert_eq!(voice.started(Ok(()), t0), Started::Nothing);
        assert_eq!(voice.finished(Ok("late".into())), Done::Nothing);
        let mut voice = listening(t0);
        assert_eq!(voice.started(Ok(()), t0 + Duration::from_secs(5)), Started::Nothing);
        assert_eq!(voice.finished(Ok("late".into())), Done::Nothing);
        assert_eq!(voice.show(&"a"), Show::Pill(Pill { clock: Clock::Running(t0), lively: true }));
    }

    #[test]
    fn a_second_press_while_finishing_changes_nothing() {
        let t0 = Instant::now();
        let mut voice = listening(t0);
        voice.stop(t0);
        assert_eq!(voice.stop(t0), Order::Nothing);
        assert_eq!(voice.cancel(t0), Order::Nothing);
        assert!(voice.owns(&"a"));
    }

    #[test]
    fn the_timer_reads_minutes_and_two_digit_seconds() {
        assert_eq!(clock_label(Duration::ZERO), "0:00");
        assert_eq!(clock_label(Duration::from_millis(7900)), "0:07");
        assert_eq!(clock_label(Duration::from_secs(65)), "1:05");
        assert_eq!(clock_label(Duration::from_secs(600)), "10:00");
    }

    #[test]
    fn lively_bars_reach_far_above_rest_and_quiet_ones_barely_move() {
        let scales = |lively| (0..BARS.len()).flat_map(move |bar| (0..400).map(move |i| bar_scale(bar, i as f32 * 0.01, lively))).collect::<Vec<_>>();
        let (lively, quiet) = (scales(true), scales(false));
        assert!(lively.iter().all(|s| (0.9999..=3.8001).contains(s)));
        assert!(lively.iter().any(|s| *s > 3.5));
        assert!(quiet.iter().all(|s| (0.9999..=1.3201).contains(s)));
        assert!(quiet.iter().any(|s| *s > 1.3));
    }

    #[test]
    fn bars_do_not_move_in_step() {
        let heights: Vec<f32> = (0..BARS.len()).map(|bar| bar_scale(bar, 0.3, true)).collect();
        assert!(heights.windows(2).any(|w| (w[0] - w[1]).abs() > 0.1));
    }

    #[test]
    fn dictated_words_are_spaced_from_the_words_beside_them() {
        assert_eq!(spaced("", "", " fix it "), "fix it");
        assert_eq!(spaced("please", "", "fix it"), " fix it");
        assert_eq!(spaced("please ", "", "fix it"), "fix it");
        assert_eq!(spaced("please\n", "", "fix it"), "fix it");
        assert_eq!(spaced("", "now", "fix it"), "fix it ");
        assert_eq!(spaced("a", ". Thanks", "b"), " b");
    }

    #[test]
    fn a_dictation_for_the_prompt_leaves_the_chats_boxes_alone() {
        #[derive(Clone, Debug, PartialEq)]
        enum Place {
            Chat(&'static str),
            Prompt,
        }
        let t0 = Instant::now();
        let mut voice = Voice::default();
        voice.checked(true);
        assert!(voice.begin(Place::Prompt));
        assert_eq!(voice.started(Ok(()), t0), Started::Listening);
        assert!(voice.owns(&Place::Prompt));
        assert!(!voice.owns(&Place::Chat("a")));
        assert_eq!(voice.show(&Place::Chat("a")), Show::Hidden);
        assert!(!voice.begin(Place::Chat("a")));
        voice.stop(t0);
        assert_eq!(voice.finished(Ok("hello".into())), Done::Insert { target: Place::Prompt, text: "hello".into() });
        assert_eq!(voice.show(&Place::Chat("a")), Show::Mic);
    }

    fn write(value: &str, cursor: usize, shown: Option<&Shown>, said: &str) -> (String, Shown) {
        let (range, now) = written(value, cursor..cursor, shown, said).expect("an edit");
        let mut out = value.to_string();
        out.replace_range(range, &now.text);
        (out, now)
    }

    #[test]
    fn words_said_over_a_selection_give_it_back_when_nothing_is_kept() {
        let (range, shown) = written("keep this", 5..9, None, "that").expect("an edit");
        let mut value = "keep this".to_string();
        value.replace_range(range, &shown.text);
        assert_eq!(value, "keep that");
        let (value, shown) = write(&value, 0, Some(&shown), "that one");
        assert_eq!(value, "keep that one");
        let (value, _) = write(&value, 0, Some(&shown), "");
        assert_eq!(value, "keep this");
    }

    #[test]
    fn a_selection_apart_from_the_heard_words_stays_put() {
        assert_eq!(outside(0..4, &(6..9), 12), Some(0..4), "before the words");
        assert_eq!(outside(12..14, &(6..9), 5), Some(14..16), "after them, moved by how much they grew");
        assert_eq!(outside(9..9, &(6..9), 12), None, "a cursor at their end follows them");
        assert_eq!(outside(6..9, &(6..9), 12), None, "the words themselves");
    }

    #[test]
    fn a_hearing_that_changes_nothing_leaves_the_input_alone() {
        let (value, shown) = write("please", 6, None, "fix");
        assert_eq!(written(&value, 0..0, Some(&shown), "fix"), None);
        assert_eq!(written("please", 6..6, None, ""), None, "nothing shown, nothing said");
        assert!(written("please", 6..6, Some(&shown), "fix").is_some(), "words gone from the input are written again");
    }

    #[test]
    fn words_heard_go_in_at_the_cursor_and_each_newer_hearing_replaces_them() {
        let (value, shown) = write("please", 6, None, "fix");
        assert_eq!(value, "please fix");
        let (value, shown) = write(&value, 0, Some(&shown), "fix the build");
        assert_eq!(value, "please fix the build", "the cursor moved, the words stayed where they began");
        let (value, _) = write(&value, 0, Some(&shown), "Fix the build.");
        assert_eq!(value, "please Fix the build.");
    }

    #[test]
    fn heard_words_are_found_again_after_typing_before_them() {
        let (value, shown) = write("a b", 1, None, "said");
        assert_eq!(value, "a said b");
        let typed = format!("xx {value}");
        let (value, _) = write(&typed, 0, Some(&shown), "said more");
        assert_eq!(value, "xx a said more b");
    }

    #[test]
    fn nothing_said_takes_the_heard_words_out() {
        let (value, shown) = write("please", 6, None, "fix it");
        let (value, now) = write(&value, 6, Some(&shown), "");
        assert_eq!(value, "please");
        assert_eq!(now, Shown { at: 6, text: String::new(), under: String::new() });
    }

    #[test]
    fn hearings_into_a_parked_draft_leave_the_final_words_once() {
        let (mut draft, mut shown) = ("note".to_string(), None);
        for said in ["fix", "fix the", "fix the build", "Fix the build."] {
            let end = draft.len();
            let now;
            (draft, now) = write(&draft, end, shown.as_ref(), said);
            shown = Some(now);
        }
        assert_eq!(draft, "note Fix the build.");
    }

    #[test]
    fn heard_words_deleted_from_the_input_come_back_at_the_cursor() {
        let (_, shown) = write("note", 4, None, "one");
        let (value, _) = write("note", 4, Some(&shown), "one two");
        assert_eq!(value, "note one two");
    }
}
