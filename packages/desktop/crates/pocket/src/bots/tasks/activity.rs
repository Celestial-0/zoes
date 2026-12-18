use super::{
    detail::show_older,
    list::{centred_note, symbol},
    logic::{self, Section},
};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::{
    Permission,
    bots::tasks::{TaskEvent, TaskGroup},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::{MONO, icon};

/// The glyph an Activity event is drawn with.
fn event_icon(kind: &str) -> &'static str {
    match kind {
        "created" => "bot",
        "queued" => "clock",
        "started" => "branch",
        "tool" => "tool",
        "question" => "status-asked",
        "permission" => "shield",
        "answer" => "check",
        "comment" => "comment",
        "done" => "task-done",
        "failed" => "status-needs",
        "stopped" => "task-stopped",
        _ => "agent-done",
    }
}

impl Desktop {
    pub(super) fn task_activity(&mut self, bot: &BotInfo, task: &str, count: usize, more: bool, request: Option<Permission>, cx: &mut Context<Self>) -> Div {
        if count == 0 {
            return centred_note("No activity yet");
        }
        let history = self.bot_screens.tasks.history(&bot.id, task, Section::Activity, count + usize::from(more));
        let bot = bot.clone();
        let task = task.to_owned();
        let now = crate::util::now_ms();
        let rows = list(
            history,
            cx.processor(move |this: &mut Desktop, i: usize, _, cx| {
                if more && i == count {
                    let task = task.clone();
                    let id = bot.id.clone();
                    return show_older("task-older-activity")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.agents.tasks.older_activity(&this.outbox.local, &id, &task);
                            cx.notify()
                        }))
                        .into_any_element();
                }
                let Some(state) = this.agents.tasks.bots.get(&bot.id).and_then(|b| b.tasks.get(&task)) else { return div().into_any_element() };
                let Some(e) = state.events.get(i).cloned() else { return div().into_any_element() };
                let pending = if e.kind == "queued" {
                    request.as_ref().filter(|p| p.detail.input.get("taskId").and_then(|id| id.as_str()) == Some(task.as_str())).cloned()
                } else {
                    this.agents
                        .pending
                        .iter()
                        .find(|p| !e.request_id.is_empty() && p.request_id == e.request_id && !this.bot_screens.chat.answered.contains(&p.request_id))
                        .cloned()
                };
                let latest_work = i == 1
                    && !e.file.is_empty()
                    && state.events[0].kind == "question"
                    && this.agents.pending.iter().any(|p| p.request_id == state.events[0].request_id);
                let open =
                    logic::event_open(this.bot_screens.tasks.opened.get(&(task.to_string(), e.id.clone())).copied(), i, pending.is_some() || latest_work);
                let controls = pending.map(|p| this.task_decision(&bot, &p, &format!("task-event-{}", e.id), cx));

                this.task_event(&task, &e, open, i + 1 == count, controls, now, cx).into_any_element()
            }),
        )
        .flex_1()
        .min_h_0();
        div().flex().flex_col().flex_1().min_h_0().mt(px(-10.)).child(rows)
    }

    #[expect(clippy::too_many_arguments, reason = "an event and how it is drawn")]
    fn task_event(&self, task: &str, e: &TaskEvent, open: bool, last: bool, controls: Option<AnyElement>, now: i64, cx: &mut Context<Self>) -> Div {
        let key = (task.to_string(), e.id.clone());
        let expandable = controls.is_some() || !e.file.is_empty() || !e.text.is_empty() || !e.result.is_empty();
        let glyph = if controls.is_some() { symbol(TaskGroup::Needs, 15.) } else { icon(event_icon(&e.kind), 15., TEXT_2) };
        let summary = div()
            .id(SharedString::from(format!("task-event-{}", e.id)))
            .py(px(9.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(5.))
            .when(expandable, |d| d.cursor_pointer().hover(|s| s.bg(FILL_1)))
            .text_size(px(14.))
            .text_color(if open { TEXT } else { TEXT_BODY })
            .when(open, |s| s.font_weight(FontWeight::MEDIUM))
            .child(div().size(px(25.)).flex_none().flex().items_center().justify_center().child(glyph))
            .child(div().flex_1().min_w_0().when(!open && expandable, |d| d.truncate()).child(e.title.clone()))
            .child(div().flex_none().text_size(px(12.)).font_weight(FontWeight::NORMAL).text_color(TEXT_2).child(crate::bots::panel::logic::age(e.time, now)))
            .when(expandable, |d| {
                d.child(icon(if open { "chevron-down" } else { "chevron-right" }, 13., TEXT_2)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.bot_screens.tasks.opened.insert(key.clone(), !open);
                    this.bot_screens.tasks.history.remeasure();
                    cx.notify()
                }))
            });
        let evidence = (!e.file.is_empty() || !e.result.is_empty()).then(|| {
            div()
                .mt(px(7.))
                .flex()
                .flex_wrap()
                .gap_x(px(16.))
                .gap_y(px(5.))
                .text_size(px(12.))
                .text_color(TEXT_BODY)
                .when(!e.file.is_empty(), |v| {
                    v.child(
                        div()
                            .min_w_0()
                            .px(px(5.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(FILL_2)
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .font_family(MONO)
                            .text_color(TEXT_2)
                            .child(icon("file", 14., TEXT_2))
                            .child(div().min_w_0().truncate().child(e.file.clone())),
                    )
                })
                .when(!e.result.is_empty(), |v| {
                    let result = div().flex().items_center().gap(px(5.));
                    let (symbol, label) = match e.result.as_str() {
                        "error" | "failed" => (icon("status-needs", 14., FAILED_TEXT), "Failed"),
                        "deny" | "denied" => (icon("status-needs", 14., FAILED_TEXT), "Denied"),
                        "gone" | "closed" => (icon("clock", 14., TEXT_2), "Closed"),
                        "answered" => (icon("check", 14., SUCCESS), "Answered"),
                        "once" => (icon("check", 14., SUCCESS), "Allowed once"),
                        "always" => (icon("check", 14., SUCCESS), "Always allowed"),
                        "open" => (icon("clock", 14., TEXT_2), "Needs you"),
                        _ if e.in_progress() => (icon("clock", 14., TEXT_2), "In progress"),
                        "ok" => (icon("check", 14., SUCCESS), "Done"),
                        other => (icon("check", 14., SUCCESS), other),
                    };
                    v.child(result.child(symbol).child(label.to_owned()))
                })
        });
        let detail = (expandable && open).then(|| {
            div()
                .pl(px(35.))
                .pr(px(4.))
                .pb(px(12.))
                .when(!e.text.is_empty(), |d| {
                    if e.kind == "done" {
                        d.child(self.bot_card_text(&format!("activity-{}", e.id), &e.text, cx))
                    } else {
                        d.child(div().text_size(px(13.)).line_height(px(20.)).text_color(TEXT_2).child(e.text.clone()))
                    }
                })
                .children(evidence)
                .children(controls)
        });
        div()
            .relative()
            .when(!last, |d| d.child(div().absolute().left(px(12.)).top(px(36.)).bottom(px(-7.)).w(px(1.)).bg(SEPARATOR_STRONG)))
            .child(summary)
            .children(detail)
    }
}
