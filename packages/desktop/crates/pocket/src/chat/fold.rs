use super::shimmer::live_shimmer;
use super::tool_row::{self, Arg};
use super::working::format_elapsed;
use chat::Block;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::{Duration, Instant};
use theme::*;

const ARRIVE: Duration = Duration::from_millis(250);
const LEAVE: Duration = Duration::from_millis(200);
const FLIP_TRAVEL: f32 = 8.;

/// What a live fold says the agent is doing.
#[derive(Debug, PartialEq)]
pub(crate) enum Live {
    Stopping,
    Thinking,
    /// `background`: sub-agents and commands still running after the turn that began them ended.
    Working {
        secs: i64,
        background: usize,
    },
    Approval,
    Answer,
}

/// The agent as the fold names it: "Claude", "Codex".
pub(crate) fn who(provider: &str) -> &'static str {
    brand(provider).map_or("Agent", |b| b.short)
}

/// What the agent waits on, or who works and for how long, "Opus 5.5 · 7s · in the background"; the agent's name
/// stands in for an unknown model.
pub(crate) fn live_label(who: &str, model: &str, live: &Live) -> String {
    match live {
        Live::Stopping => "Stopping…".into(),
        Live::Thinking => "Thinking…".into(),
        Live::Approval => "Needs your approval".into(),
        Live::Answer => "Needs your answer".into(),
        Live::Working { secs, background } => {
            let name = if model.is_empty() { who } else { model };
            let rest = match background {
                0 => String::new(),
                1 => " · in the background".into(),
                n => format!(" · {n} in the background"),
            };
            format!("{name} · {}{rest}", format_elapsed(*secs))
        }
    }
}

/// What the agent is doing now: its newest step, as "Run the Go tests", "Edit fold.rs" or "Thinking".
pub(crate) fn task<'a>(blocks: impl DoubleEndedIterator<Item = &'a Block>) -> Option<String> {
    blocks.rev().filter(|b| chat::is_work(b)).find_map(|b| match b {
        Block::Thinking(_) => Some("Thinking".to_string()),
        Block::Tool(c) => {
            let (verb, arg) = tool_row::line(c);
            let arg = match arg {
                Arg::File(path) => path.rsplit('/').next().unwrap_or(&path).to_string(),
                Arg::Text(s) | Arg::Raw(s) => s,
            };
            Some(match (verb, arg.is_empty()) {
                ("", _) => arg,
                (verb, true) => verb.to_string(),
                (verb, false) => format!("{verb} {arg}"),
            })
        }
        _ => None,
    })
}

/// The task the working line shows, and the one it flips out of, since when.
#[derive(Default)]
pub(crate) struct Flip {
    now: Option<String>,
    was: Option<(String, Instant)>,
}

impl Flip {
    /// A new task flips the old one out; the first just shows.
    pub(crate) fn set(&mut self, task: Option<String>, at: Instant) {
        if task != self.now {
            self.was = self.now.take().map(|was| (was, at));
            self.now = task;
        }
    }

    fn leaving(&self, now: Instant) -> Option<&str> {
        self.was.as_ref().filter(|(_, at)| now.duration_since(*at) < ARRIVE).map(|(was, _)| was.as_str())
    }
}

/// "Claude worked for 1m 4s".
pub(crate) fn settled_label(who: &str, ms: u64) -> String {
    format!("{who} worked for {}", format_elapsed((ms / 1000) as i64))
}

fn glyph(provider: &str) -> AnyElement {
    provider_icon(provider, 14., provider_color(provider))
}

fn line() -> Div {
    div().py(px(4.)).flex().items_center().gap(px(7.)).text_size(px(14.)).line_height(px(20.))
}

fn slot(child: impl IntoElement) -> Div {
    div().size(px(16.)).flex_none().flex().items_center().justify_center().child(child)
}

fn spinner(id: &str, reduce_motion: bool) -> AnyElement {
    if reduce_motion { gradient_still(11.).into_any_element() } else { gradient_spinner(SharedString::from(format!("fold-spin-{id}")), 11.).into_any_element() }
}

/// The line heading a live reply: the working glyph and what the agent's doing, light sweeping across it; both hold still with motion reduced.
pub(super) fn live(id: &str, label: String, reduce_motion: bool) -> Div {
    line().child(slot(spinner(id, reduce_motion))).child(div().min_w_0().flex_1().child(live_shimmer(
        SharedString::from(format!("fold-{id}")),
        label,
        reduce_motion,
    )))
}

fn flip(id: &str, task: &Flip, reduce_motion: bool) -> Div {
    let label = |text: &str| div().whitespace_nowrap().truncate().child(text.to_string());
    let now = task.now.as_deref().unwrap_or_default();
    let leaving = task.leaving(Instant::now()).filter(|_| !reduce_motion);
    let Some(was) = leaving else { return div().min_w_0().child(label(now)) };
    let ease = |d: Duration| Animation::new(d).with_easing(ease_out_quint());
    // Pinned to the new label's width, so a longer old one runs under the chevron no further than it.
    let out = div().absolute().top_0().left_0().right_0().child(label(was)).with_animation(
        SharedString::from(format!("task-out-{id}-{was}")),
        ease(LEAVE),
        |d, t| d.top(px(-FLIP_TRAVEL * t)).opacity(1. - t),
    );
    let arrive = label(now)
        .relative()
        .with_animation(SharedString::from(format!("task-in-{id}-{now}")), ease(ARRIVE), |d, t| d.top(px(FLIP_TRAVEL * (1. - t))).opacity(t));
    div().relative().min_w_0().child(out).child(arrive)
}

fn opener(
    id: &str,
    head: impl IntoElement,
    meta: Option<String>,
    open: bool,
    reduce_motion: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    line().child(
        div()
            .id(SharedString::from(format!("live-{id}")))
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_color(TEXT_3)
            .cursor_pointer()
            .hover(|s| s.text_color(TEXT_2))
            .on_click(on_toggle)
            .child(slot(spinner(id, reduce_motion)))
            .child(head)
            .child(icon(if open { "chevron-down" } else { "chevron-right" }, 13., TEXT_5))
            .children(meta.filter(|_| open).map(|m| div().flex_none().ml(px(4.)).text_size(px(12.)).text_color(TEXT_4).child(m))),
    )
}

/// The live line while the agent works: "Working", then its newest step, which flips as it changes. Open, it says
/// `meta`, who works and for how long.
pub(super) fn working(
    id: &str,
    task: &Flip,
    meta: String,
    open: bool,
    reduce_motion: bool,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let divider = div().flex_none().mx(px(3.)).w(px(1.)).h(px(12.)).bg(SEPARATOR);
    let head = div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(7.))
        .child(div().flex_none().text_color(TEXT).child("Working"))
        .when(task.now.is_some(), |d| d.child(divider).child(flip(id, task, reduce_motion)));
    opener(id, head, Some(meta), open, reduce_motion, on_toggle)
}

/// The live line while the agent waits, thinks or stops, which opens the work behind it as the working line does.
pub(super) fn live_fold(id: &str, label: String, open: bool, reduce_motion: bool, on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    let head = div().min_w_0().child(live_shimmer(SharedString::from(format!("fold-{id}")), label, reduce_motion));
    opener(id, head, None, open, reduce_motion, on_toggle)
}

/// The line heading a settled reply; it opens the work behind the answer.
pub(super) fn settled(id: &str, provider: &str, label: String, open: bool, on_toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    let mark = if open { icon("chevron-down", 14., TEXT_4).into_any_element() } else { glyph(provider) };
    line().child(
        div()
            .id(SharedString::from(format!("fold-{id}")))
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_color(TEXT_3)
            .cursor_pointer()
            .hover(|s| s.text_color(TEXT_2))
            .on_click(on_toggle)
            .child(slot(mark))
            .child(div().min_w_0().truncate().child(label))
            .when(!open, |d| d.child(icon("chevron-right", 13., TEXT_5))),
    )
}

#[cfg(test)]
mod tests {
    use super::{Flip, Live, live_label, settled_label, task, who};
    use chat::{Block, Message, ToolCall, ToolKind, ToolStatus};
    use std::time::{Duration, Instant};

    fn tool(kind: ToolKind) -> Block {
        Block::Tool(ToolCall { id: "t".into(), name: "Bash".into(), kind, status: ToolStatus::Running, output: None, duration_ms: None, at: 0 })
    }

    #[test]
    fn a_live_fold_says_who_works_and_for_how_long() {
        assert_eq!(live_label(who("claude"), "Opus 5.5", &Live::Working { secs: 7, background: 0 }), "Opus 5.5 · 7s");
        assert_eq!(live_label(who("codex"), "", &Live::Working { secs: 64, background: 0 }), "Codex · 1m 4s");
        assert_eq!(live_label("Claude", "Opus 5.5", &Live::Working { secs: 3, background: 1 }), "Opus 5.5 · 3s · in the background");
        assert_eq!(live_label("Claude", "Opus 5.5", &Live::Working { secs: 3, background: 2 }), "Opus 5.5 · 3s · 2 in the background");
        assert_eq!(live_label("Claude", "Opus 5.5", &Live::Thinking), "Thinking…");
        assert_eq!(live_label("Claude", "Opus 5.5", &Live::Stopping), "Stopping…");
        assert_eq!(live_label("Claude", "Opus 5.5", &Live::Approval), "Needs your approval");
        assert_eq!(live_label("Claude", "Opus 5.5", &Live::Answer), "Needs your answer");
    }

    #[test]
    fn the_working_line_names_the_newest_step() {
        let shell = |description: &str| tool(ToolKind::Shell { command: "git status".into(), description: description.into() });
        let blocks = [shell("Check the worktree"), Block::Text(Message::default()), shell("Verify both match")];
        assert_eq!(task(blocks.iter()).as_deref(), Some("Verify both match"));
        assert_eq!(task([shell("")].iter()).as_deref(), Some("git status"));
        assert_eq!(task([tool(ToolKind::Edit { path: "src/chat/fold.rs".into(), diff: None })].iter()).as_deref(), Some("Edit fold.rs"));
        assert_eq!(task([Block::Thinking(Message::default())].iter()).as_deref(), Some("Thinking"));
        assert_eq!(task([Block::Text(Message::default())].iter()), None);
    }

    #[test]
    fn a_new_task_flips_the_old_one_out_and_the_same_one_holds() {
        let at = Instant::now();
        let mut flip = Flip::default();
        flip.set(Some("Check".into()), at);
        assert_eq!(flip.leaving(at), None, "the first task just shows");
        flip.set(Some("Copy".into()), at);
        assert_eq!(flip.leaving(at), Some("Check"));
        flip.set(Some("Copy".into()), at + Duration::from_millis(100));
        assert_eq!(flip.leaving(at + Duration::from_millis(100)), Some("Check"), "an unchanged task doesn't restart the flip");
        assert_eq!(flip.leaving(at + Duration::from_secs(1)), None);
    }

    #[test]
    fn a_settled_fold_says_how_long_the_agent_worked() {
        assert_eq!(settled_label("Claude", 64_900), "Claude worked for 1m 4s");
    }
}
