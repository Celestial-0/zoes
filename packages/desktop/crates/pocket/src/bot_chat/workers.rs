//! The workers a bot started, a row each through its whole life: queued, working on its live step, waiting on the
//! owner with its ask inside, then settled with its last steps, what it found and its change size. Two or more waiting
//! gather in the tray over the composer.

use super::cards::{actions, code_chip, elapsed, small};
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::delegations::{Delegation, Phase};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{StepMark, Variant};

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
        Phase::Working => ("Working", WORKING, ACCENT_BG),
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

pub(super) fn agent_dot(agent: &str) -> Div {
    div().size(px(8.)).flex_none().rounded_full().bg(provider_color(agent))
}

fn tag_pill(d: &Delegation) -> Div {
    let (label, fg, bg) = tag(d);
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
            .child(div().min_w_0().truncate().child(text))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .children(earlier(d.earlier).map(|t| row(StepMark::Done, t, false)))
        .children(d.steps.iter().map(|s| row(StepMark::of(&s.state), s.text.clone(), s.state == "cur")))
}

impl Desktop {
    pub(super) fn bot_workers(&mut self, bot: &BotInfo, tasks: &[String], cx: &mut Context<Self>) -> Div {
        let Some(home) = self.live_chat(bot) else { return div() };
        let now = crate::util::now_ms();
        let list: Vec<Delegation> = self.agents.delegations.of(&home).iter().filter(|d| tasks.contains(&d.task_id)).cloned().collect();
        let rows: Vec<_> = list.iter().enumerate().map(|(i, d)| self.bot_worker_row(bot, d, i, now, cx)).collect();
        let running: Vec<&Delegation> = list.iter().filter(|d| matches!(d.phase(), Phase::Starting | Phase::Working | Phase::Asking)).collect();
        let note = running.first().map(|first| {
            let (bid, tasks) = (bot.id.clone(), running.iter().map(|d| d.task_id.clone()).collect::<Vec<_>>());
            let label = if running.len() == 1 { format!("Stop {}'s worker", bot.name) } else { format!("Stop {}'s workers", bot.name) };
            let stop =
                small(format!("workers-{}-stop", first.task_id), Variant::Ghost, None, label).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    for t in &tasks {
                        this.outbox.local.bot_worker_stop(&bid, t);
                    }
                    cx.notify();
                }));
            let log = (!first.child_id.is_empty()).then(|| {
                let child = first.child_id.clone();
                small(format!("workers-{}-log", first.task_id), Variant::Ghost, None, "Open log")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child, window, cx)))
            });
            actions().child(stop).children(log)
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().w_full().flex().flex_col().rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)]).overflow_hidden().children(rows))
            .children(note)
    }

    fn bot_worker_row(&mut self, bot: &BotInfo, d: &Delegation, i: usize, now: i64, cx: &mut Context<Self>) -> Stateful<Div> {
        let child = self.agents.get(&d.child_id);
        let branch = Some(d.branch.clone())
            .filter(|b| !b.is_empty())
            .or_else(|| child.and_then(|c| std::path::Path::new(&c.tree).file_name().map(|n| n.to_string_lossy().to_string())))
            .filter(|b| !b.is_empty());
        let activity = child.map(|c| c.activity.clone()).unwrap_or_default();
        let queued = d.status == "queued";
        let time = if queued { "\u{2014}".to_string() } else { elapsed(d.elapsed_ms(now)) };
        let child_id = d.child_id.clone();
        let under = match under(d) {
            Some(Under::Ask) => d.ask.as_ref().map(|a| {
                let body = self.bot_ask_body(bot, &format!("worker-{}", d.task_id), &a.request_id, &a.command, cx);
                div().pt(px(8.)).child(body).into_any_element()
            }),
            Some(Under::Question) => (!d.question.is_empty())
                .then(|| div().pt(px(6.)).text_size(px(13.)).line_height(px(19.)).text_color(TEXT_BODY).child(d.question.clone()).into_any_element()),
            Some(Under::Steps) => Some(
                div()
                    .pt(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(step_list(d))
                    .when(!d.summary.trim().is_empty(), |c| {
                        c.child(div().text_size(px(13.)).line_height(px(19.)).text_color(TEXT_BODY).child(d.summary.trim().to_string()))
                    })
                    .into_any_element(),
            ),
            None => None,
        };
        let foot = (d.phase().settled() && !d.child_id.is_empty()).then(|| {
            let open = child_id.clone();
            let log =
                small(format!("worker-{}-log", d.task_id), Variant::Ghost, None, "Open log").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.delegated_open(&open, window, cx);
                }));
            div()
                .pt(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(TEXT_3)
                .children(d.step_of().map(|(n, of)| div().child(format!("Step {n} of {of}"))))
                .children(d.diff.map(|df| ui::change_size(df.additions, df.deletions, df.files, 12.)))
                .child(div().flex_1())
                .child(log)
        });
        div()
            .id(SharedString::from(format!("worker-{}", d.task_id)))
            .px(px(12.))
            .py(px(10.))
            .flex()
            .items_start()
            .gap(px(10.))
            .when(i > 0, |r| r.border_t(px(0.5)).border_color(HAIRLINE))
            .when(!d.child_id.is_empty(), |r| {
                r.cursor_pointer()
                    .hover(|s| s.bg(FILL_1))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child_id, window, cx)))
            })
            .child(agent_dot(&d.agent).mt(px(5.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(d.title.clone()))
                            .child(tag_pill(d)),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .text_size(px(12.))
                            .text_color(TEXT_3)
                            .children(d.pr.as_ref().map(|p| code_chip(format!("#{}", p.number))))
                            .children(branch.map(code_chip))
                            .child(div().min_w_0().truncate().child(line(d, &activity, now))),
                    )
                    .children(under)
                    .children(foot),
            )
            .child(div().mt(px(2.)).flex_none().font_family(MONO).text_size(px(11.5)).text_color(TEXT_3).child(time))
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
