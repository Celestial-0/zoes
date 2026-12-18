use super::detail::paragraph;
use super::{detail::request_heading, list::symbol, logic};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::{Permission, bots::tasks::TaskGroup};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::icon;
use ui::{Look, Mood, Variant};

impl Desktop {
    #[expect(clippy::too_many_arguments, reason = "a task's parts, each drawn once")]
    pub(super) fn task_overview(
        &mut self,
        bot: &BotInfo,
        detail: &agents::bots::tasks::TaskDetail,
        event_context: Option<String>,
        group: TaskGroup,
        request: Option<&Permission>,
        preview: Option<String>,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let d = &detail.delegation;
        let brief = detail.brief.trim();
        let mut body = div().flex().flex_col().when(!brief.is_empty(), |b| b.child(paragraph(brief.to_owned())));
        if let Some(p) = request {
            let (question, mut context) = request_heading(p, &bot.name);
            if context.is_empty()
                && let Some(event) = event_context
            {
                context = event;
            }
            let controls = self.task_decision(bot, p, &format!("task-ask-{}", d.task_id), cx);
            let width = self.bot_screens.tasks.width.get();
            body = body.child(
                div()
                    .mt(px(16.))
                    .p(px(14.))
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .rounded(px(7.))
                    .bg(FILL_1)
                    .border_1()
                    .border_color(SEPARATOR)
                    .when(width > 880. && !narrow, |c| c.child(ui::mascot(Look::decode(&bot.avatar), 44., Mood::Idle)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(question))
                            .when(!context.is_empty(), |c| c.child(paragraph(context)))
                            .child(controls),
                    ),
            );
        } else if group == TaskGroup::Todo && preview.as_deref() != Some(brief) {
            body = body.child(note("clock", TEXT_2, preview.clone().unwrap_or_else(|| "Starts when a worker is free".into())));
        }
        match group {
            TaskGroup::Done if !d.summary.trim().is_empty() && d.summary.trim() != brief => {
                body = body.child(note("check", SUCCESS_TEXT, self.bot_card_text(&format!("overview-{}", d.task_id), &d.summary, cx)))
            }
            TaskGroup::Failed => {
                let reason = if d.summary.trim().is_empty() { preview.unwrap_or_default() } else { d.summary.clone() };
                if !reason.trim().is_empty() && reason.trim() != brief {
                    body = body.child(note("status-needs", FAILED_TEXT, reason));
                }
            }
            _ => {}
        }
        if let Some(progress) = logic::progress(&detail.steps) {
            let folded = self.bot_screens.tasks.folded.contains(&d.task_id);
            let task = d.task_id.clone();
            let head = div()
                .id("task-progress")
                .pt(px(2.))
                .pb(px(4.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(TEXT)
                .child("Progress")
                .child(div().text_size(px(12.)).font_weight(FontWeight::NORMAL).text_color(TEXT_2).child(progress))
                .child(icon(if folded { "chevron-right" } else { "chevron-down" }, 13., TEXT_3))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let folded = &mut this.bot_screens.tasks.folded;
                    if !folded.remove(&task) {
                        folded.insert(task.clone());
                    }
                    cx.notify()
                }));
            let steps = detail.steps.iter().map(|s| {
                let (mark, live) = match s.state.as_str() {
                    "done" => (symbol(TaskGroup::Done, 15.), false),
                    "cur" => (symbol(if group == TaskGroup::Needs { TaskGroup::Needs } else { TaskGroup::Working }, 15.), true),
                    "fail" => (symbol(TaskGroup::Failed, 15.), false),
                    _ => (symbol(TaskGroup::Todo, 15.), false),
                };
                div()
                    .min_h(px(30.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .text_size(px(14.))
                    .text_color(if live { TEXT } else { TEXT_2 })
                    .when(live, |r| r.font_weight(FontWeight::MEDIUM))
                    .child(mark)
                    .child(div().min_w_0().child(s.text.clone()))
            });
            body = body.child(div().mt(px(16.)).flex().flex_col().child(head).when(!folded, |c| c.children(steps.collect::<Vec<_>>())));
        } else if let Some(activity) = self.agents.get(&d.child_id).map(|a| a.activity.clone()).filter(|a| !a.is_empty() && group == TaskGroup::Working) {
            body = body.child(note("tool", TEXT_2, activity));
        }
        let mut actions = div().mt(px(16.)).flex().flex_wrap().items_center().gap(px(8.));
        if let Some(pr) = &d.pr {
            let url = format!("https://github.com/{}/pull/{}", pr.repo, pr.number);
            actions = actions.child(
                ui::button("task-pr", Variant::Secondary, Some("pull-request"), format!("{} #{}", pr.repo, pr.number))
                    .h(px(28.))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        if self.thread_list(bot).iter().any(|t| t.task_id == d.task_id) {
            actions = actions.child(
                ui::button("task-thread", Variant::Secondary, Some("split-right"), "Open thread").h(px(28.)).on_click(self.open_thread_action(bot, d, cx)),
            );
        }
        self.worker_review(body.child(actions), bot, d, cx)
    }
}
fn note(glyph: &str, tint: theme::Token, text: impl IntoElement) -> Div {
    div()
        .mt(px(16.))
        .flex()
        .items_start()
        .gap(px(8.))
        .text_size(px(14.))
        .line_height(px(21.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(TEXT_BODY)
        .child(div().pt(px(3.)).child(icon(glyph, 15., tint)))
        .child(div().flex_1().min_w_0().child(text))
}
