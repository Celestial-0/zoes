//! A group of threads started together. Each row opens the conversation that owns its controls.

use super::pixels::worker_mark;
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::delegations::{Delegation, Phase};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::{Token, icon};
use ui::StepMark;

/// What opens under a worker's row.
#[derive(Debug, PartialEq)]
pub(crate) enum Under {
    /// The command it wants to run, with Allow, Always and Deny.
    Ask,
    /// What it asks, answered in its own chat.
    Question,
    /// Its last steps and what it found.
    Steps,
}

/// The row's tag: its label and colours.
pub(crate) fn tag(d: &Delegation) -> (&'static str, Token, Token) {
    match d.phase() {
        Phase::Starting if d.status == "queued" => ("Queued", TEXT_2, FILL_3),
        Phase::Starting => ("Starting", TEXT_2, FILL_3),
        Phase::Working => ("Working", WORKING, WORKING_BG),
        Phase::Asking => ("Needs you", WAITING_TEXT, WAITING_BG),
        Phase::Done => ("Done", SUCCESS_TEXT, SUCCESS_BG),
        Phase::Failed => ("Failed", FAILED_TEXT, FAILED_BG),
        Phase::Stopped => ("Stopped", TEXT_2, FILL_3),
    }
}

/// The row's second line after its PR and branch: why it waits, its live step, what it wants, or when it ended.
pub(crate) fn line(d: &Delegation, activity: &str, now: i64) -> String {
    let live = || d.steps.iter().rev().find(|s| s.state == "cur").map(|s| s.text.clone()).filter(|t| !t.is_empty());
    match d.phase() {
        Phase::Starting if d.status == "queued" && d.queued_for == "start" => "waits for you to start it".into(),
        Phase::Starting if d.status == "queued" => "waits for a free slot".into(),
        Phase::Starting => "Starting".into(),
        Phase::Working => live().or_else(|| (!activity.is_empty()).then(|| activity.to_string())).unwrap_or_else(|| "Working".into()),
        Phase::Asking if d.ask.is_some() => "wants to run a command".into(),
        Phase::Asking => "asks a question".into(),
        Phase::Done | Phase::Failed | Phase::Stopped => crate::util::ago_long(d.settled_at, now),
    }
}

/// What opens under the row, if anything.
pub(crate) fn under(d: &Delegation) -> Option<Under> {
    match d.phase() {
        Phase::Asking if d.ask.is_some() => Some(Under::Ask),
        Phase::Asking => Some(Under::Question),
        p if p.settled() && (!d.steps.is_empty() || !d.summary.trim().is_empty()) => Some(Under::Steps),
        _ => None,
    }
}

/// "2 earlier steps".
pub(crate) fn earlier(n: u32) -> Option<String> {
    (n > 0).then(|| crate::util::plural(n as usize, "earlier step", "earlier steps"))
}

/// The workers that wait on the owner, as the tray over the composer lists them; one alone needs no tray.
pub(crate) fn waiting(list: &[Delegation]) -> Vec<&Delegation> {
    let w: Vec<&Delegation> = list.iter().filter(|d| d.phase() == Phase::Asking).collect();
    if w.len() < 2 { Vec::new() } else { w }
}

pub(crate) fn tag_pill(d: &Delegation) -> Div {
    pill(tag(d))
}

fn pill((label, fg, bg): (&'static str, Token, Token)) -> Div {
    div()
        .h(px(20.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(10.))
        .bg(bg)
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(label)
}

/// A step list: "N earlier steps", then each with its mark; the one under way reads in full colour.
pub(crate) fn step_list(d: &Delegation) -> Div {
    let row = |mark: StepMark, text: String, now: bool| {
        div()
            .flex()
            .items_center()
            .gap(px(9.))
            .text_size(px(13.))
            .text_color(if now { TEXT } else { TEXT_2 })
            .when(now, |r| r.font_weight(FontWeight::MEDIUM))
            .child(ui::step_mark(mark, 15.))
            .child(div().min_w_0().line_height(px(20.)).child(text))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .children(earlier(d.earlier).map(|t| row(StepMark::Done, t, false)))
        .children(d.steps.iter().map(|s| row(StepMark::of(&s.state), s.text.clone(), s.state == "cur")))
}

impl Desktop {
    pub(crate) fn thread_badge(&self, d: &Delegation) -> Div {
        if d.phase() == Phase::Done && d.pr.is_some() && !self.proof_for(&d.task_id).is_some_and(|p| p.merged) {
            pill(("Review", WORKING, WORKING_BG))
        } else {
            tag_pill(d)
        }
    }

    pub(super) fn bot_workers(&self, bot: &BotInfo, tasks: &[String], cx: &mut Context<Self>) -> Div {
        let Some(home) = self.live_chat(bot) else { return div() };
        let list = self.agents.bot_delegations(&bot.id, &home);
        let rows = list.into_iter().flatten().filter(|d| tasks.contains(&d.task_id)).enumerate().map(|(i, d)| {
            let activity = self.agents.get(&d.child_id).map_or("", |a| &a.activity);
            let detail = match under(d) {
                Some(Under::Ask) => "Permission requested".into(),
                Some(Under::Question) => d.question.clone(),
                Some(Under::Steps) if !d.summary.trim().is_empty() => d.summary.replace("**", "").replace('`', ""),
                _ if d.queued_for == "start" => "Starts when you press Start".into(),
                _ => line(d, activity, crate::util::now_ms()),
            };
            div()
                .id(SharedString::from(format!("worker-{}", d.task_id)))
                .flex()
                .items_center()
                .px(px(14.))
                .py(px(13.))
                .gap(px(10.))
                .when(i > 0, |v| v.border_t_1().border_color(HAIRLINE))
                .cursor_pointer()
                .hover(|s| s.bg(FILL_1))
                .child(worker_mark(d, "group", cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().truncate().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(d.title.clone()))
                        .child(div().truncate().text_size(px(12.)).line_height(px(17.)).text_color(TEXT_2).child(detail)),
                )
                .child(self.thread_badge(d))
                .child(icon("chevron-right", 14., TEXT_2))
                .on_click(self.open_thread_action(bot, d, cx))
        });
        div().w_full().rounded(px(14.)).bg(CARD).shadow(vec![ui::ring(SEPARATOR, 1.)]).overflow_hidden().children(rows)
    }

    pub(super) fn task_card(&self, d: &Delegation, cx: &mut Context<Self>) -> Div {
        let task = d.task_id.clone();
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(TEXT)
            .child(worker_mark(d, "task", cx))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(d.title.clone()))
            .child(
                div()
                    .id(SharedString::from(format!("task-log-{task}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(TEXT_2)
                    .hover(|s| s.text_color(TEXT))
                    .child(icon("activity", 14., TEXT_2))
                    .child("Log")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_worker_log(&task, window, cx))),
            )
            .children(self.tasks_available().then(|| {
                let task = d.task_id.clone();
                div()
                    .id(SharedString::from(format!("task-open-{task}")))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_color(TEXT_2)
                    .hover(|s| s.text_color(TEXT))
                    .child(icon("task-all", 14., TEXT_2))
                    .child("Task")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if let Some(bot) = this.shown_bot() {
                            this.open_task_of(&bot.id, &task, window, cx);
                        }
                    }))
            }));
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(15.))
            .rounded(px(16.))
            .bg(CARD)
            .border_1()
            .border_color(HAIRLINE)
            .text_size(px(14.))
            .text_color(TEXT)
            .child(head)
    }

    pub(crate) fn stop_worker_button(&self, bot: &BotInfo, d: &Delegation, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, task) = (bot.id.clone(), d.task_id.clone());
        ui::button("thread-stop", ui::Variant::Secondary, None, "Stop worker")
            .h(px(28.))
            .px(px(12.))
            .rounded_full()
            .text_size(px(13.))
            .text_color(FAILED_TEXT)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if this.shown_bot().is_some_and(|b| b.id == id && this.thread_list(&b).iter().any(|t| t.task_id == task && !t.phase().settled())) {
                    this.outbox.local.bot_worker_stop(&id, &task);
                    cx.notify();
                }
            }))
    }
}
#[cfg(test)]
mod tests {
    use super::{Under, earlier, line, tag, under, waiting};
    use agents::delegations::Delegation;
    use agents::delegations::{WorkStep, WorkerAsk};

    fn task(status: &str) -> Delegation {
        Delegation { task_id: "t".into(), status: status.into(), created_at: 1, ..Default::default() }
    }

    #[test]
    fn a_queued_worker_says_what_it_waits_for() {
        let slot = Delegation { queued_for: "slot".into(), ..task("queued") };
        let start = Delegation { queued_for: "start".into(), ..task("queued") };
        assert_eq!((line(&slot, "", 0), tag(&slot).0), ("waits for a free slot".to_string(), "Queued"));
        assert_eq!(line(&start, "", 0), "waits for you to start it");
        assert_eq!((line(&task("starting"), "", 0), tag(&task("starting")).0), ("Starting".to_string(), "Starting"));
    }

    #[test]
    fn a_working_worker_shows_its_step_under_way_else_its_activity() {
        let step = |text: &str, state: &str| WorkStep { text: text.into(), state: state.into() };
        let w = Delegation { steps: vec![step("Read", "done"), step("Running vitest", "cur")], ..task("working") };
        assert_eq!(line(&w, "Bash", 0), "Running vitest");
        assert_eq!(line(&task("working"), "Bash", 0), "Bash");
        assert_eq!(line(&task("working"), "", 0), "Working");
        assert_eq!(under(&w), None);
    }

    #[test]
    fn a_waiting_worker_opens_on_its_ask_or_its_question() {
        let ask = Delegation { ask: Some(WorkerAsk { request_id: "r".into(), agent_id: "a".into(), command: "git push".into() }), ..task("working") };
        let question = Delegation { question: "Which base?".into(), ..task("working") };
        assert_eq!((line(&ask, "", 0), under(&ask)), ("wants to run a command".to_string(), Some(Under::Ask)));
        assert_eq!((line(&question, "", 0), under(&question)), ("asks a question".to_string(), Some(Under::Question)));
    }

    #[test]
    fn a_settled_worker_opens_on_its_steps_only_when_it_has_some_or_a_summary() {
        let done = Delegation { steps: vec![WorkStep { text: "Opened #809".into(), state: "done".into() }], ..task("completed") };
        let found = Delegation { summary: "The test waited on the network.".into(), ..task("failed") };
        assert_eq!((under(&done), under(&found), under(&task("cancelled"))), (Some(Under::Steps), Some(Under::Steps), None));
        assert_eq!((earlier(0), earlier(1), earlier(2)), (None, Some("1 earlier step".into()), Some("2 earlier steps".into())));
    }

    #[test]
    fn the_tray_lists_waiting_workers_only_when_two_or_more_wait() {
        let asks = Delegation { question: "?".into(), ..task("working") };
        assert!(waiting(&[asks.clone(), task("working")]).is_empty());
        assert_eq!(waiting(&[asks.clone(), task("working"), asks]).len(), 2);
    }
}
