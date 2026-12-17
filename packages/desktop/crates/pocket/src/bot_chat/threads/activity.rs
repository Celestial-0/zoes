use super::{Desktop, Overlay, worker_mark};
use crate::bots::colors::*;
use agents::bots::BotInfo;
use agents::delegations::Delegation;
use agents::goals::{Entry, by_goal};
use gpui_kit::*;
use theme::icon;

impl Desktop {
    pub(crate) fn thread_activity(&self, cx: &mut Context<Self>) -> Div {
        let Some(bot) = self.shown_bot() else { return div() };
        let tasks = self.thread_list(&bot);
        let (status, ink) = self.panel_status(&bot);
        let mut body = div().flex().flex_col().gap(px(12.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ui::mascot(ui::Look::decode(&bot.avatar), 40., if bot.paused { ui::Mood::Asleep } else { ui::Mood::Idle }))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(bot.name.clone()))
                .child(div().text_color(ink).child(format!("· {status}"))),
        );
        if tasks.is_empty() {
            body = body.child(div().p(px(24.)).text_center().text_color(TEXT_2).child("No work yet"))
        }
        let mut i = 0;
        for entry in by_goal(&tasks).into_iter().rev() {
            let card = match entry {
                Entry::Task(d) => {
                    i += 1;
                    self.activity_task(&bot, d, i - 1, cx).child(self.activity_foot(&bot, d, i - 1, cx))
                }
                Entry::Goal { goal, tasks } => self.activity_goal(&bot, goal, &tasks, &mut i, cx),
            };
            body = body.child(card.rounded(px(14.)).bg(CARD).shadow(vec![ui::ring(SEPARATOR, 1.)]));
        }
        let new = ui::button("activity-new", ui::Variant::Primary, None, "New thread")
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open(Overlay::NewThread, w, cx)));
        self.panel_sheet("Agent activity", body, new, cx)
    }

    /// A task's row: its mark, title and latest word, opening its thread.
    pub(super) fn activity_task(&self, bot: &BotInfo, d: &Delegation, i: usize, cx: &mut Context<Self>) -> Div {
        let latest = [
            d.question.as_str(),
            d.summary.as_str(),
            d.steps.last().map_or("", |s| s.text.as_str()),
            self.agents.get(&d.child_id).map_or("", |a| a.activity.as_str()),
        ]
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .unwrap_or("Thread created");
        div().child(
            div()
                .id(("activity-open", i))
                .flex()
                .items_center()
                .gap(px(10.))
                .p(px(12.))
                .cursor_pointer()
                .child(worker_mark(d, "activity", cx))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(div().truncate().child(d.title.clone()))
                        .child(div().text_size(px(12.)).text_color(TEXT_2).truncate().child(latest.to_owned())),
                )
                .child(self.thread_badge(d))
                .on_click(self.open_thread_action(bot, d, cx)),
        )
    }

    pub(super) fn activity_foot(&self, bot: &BotInfo, d: &Delegation, i: usize, cx: &mut Context<Self>) -> Div {
        let task = d.task_id.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(SEPARATOR)
            .p(px(10.))
            .child(
                ui::button(("activity-log", i), ui::Variant::Secondary, Some("activity"), "View log")
                    .rounded_full()
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.open_worker_log(&task, w, cx))),
            )
            .child(
                div()
                    .id(("activity-side", i))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(TEXT_2)
                    .child("Open beside chat")
                    .child(icon("split-right", 14., TEXT_2))
                    .on_click(self.open_thread_action(bot, d, cx)),
            )
    }
}
