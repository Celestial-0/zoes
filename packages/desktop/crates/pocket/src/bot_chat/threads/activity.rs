use super::{Desktop, View, action, worker_mark};
use crate::bots::colors::*;
use agents::bots::BotInfo;
use gpui_kit::*;
use theme::icon;

impl Desktop {
    pub(crate) fn thread_activity(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let tasks = self.thread_list(bot);
        let selected = self.bot_screens.threads.step.min(tasks.len().saturating_sub(1));
        let done = tasks.iter().filter(|d| d.phase().settled()).count();
        let title = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .pb(px(14.))
            .child(div().flex_1().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(format!("{} · Agent activity", bot.name)))
            .child(div().text_size(px(13.)).text_color(TEXT_2).child(format!("{done} of {} done", tasks.len())))
            .child(action("activity-back", "x", "").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_threads(View::Home, cx))));
        let mut flow = div().p(px(20.)).rounded(px(18.)).bg(SURFACE_SOLID).shadow(vec![ui::ring(SEPARATOR_STRONG, 1.)]).child(title).child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .h(px(58.))
                .border_t_1()
                .border_color(SEPARATOR)
                .child(ui::mascot(ui::Look::decode(&bot.avatar), 20., ui::Mood::Idle))
                .child(div().text_size(px(14.)).text_color(TEXT).child(bot.name.clone()))
                .child(div().text_size(px(13.)).text_color(TEXT_2).child("Main chat"))
                .child(div().flex_1())
                .child(div().w(relative(0.35)).text_size(px(12.)).text_color(TEXT_3).child("Worker progress")),
        );
        for (i, d) in tasks.iter().enumerate() {
            let on = selected == i;
            let (label, fg, _) = crate::bot_chat::worker_tag(d);
            let last = i + 1 == tasks.len();
            let branch = div()
                .relative()
                .w(px(24.))
                .h(px(64.))
                .flex_none()
                .child(div().absolute().top_0().h(relative(if last { 0.5 } else { 1. })).w(px(1.)).bg(TEXT_4))
                .child(div().absolute().top(px(32.)).w_full().h(px(1.)).bg(TEXT_4));
            let line = div()
                .id(("activity-step", i))
                .px(px(10.))
                .h(px(64.))
                .flex()
                .items_center()
                .cursor_pointer()
                .border_t_1()
                .border_color(SEPARATOR)
                .hover(|v| v.bg(FILL_1))
                .child(div().px(px(10.)).child(worker_mark(d, "activity", cx)))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().text_size(px(14.)).text_color(TEXT).font_weight(FontWeight::MEDIUM).truncate().child(d.title.clone()))
                        .child(div().text_size(px(13.)).text_color(TEXT_2).truncate().child(if d.branch.is_empty() {
                            d.agent.clone()
                        } else {
                            d.branch.clone()
                        })),
                )
                .child(branch)
                .child(
                    div()
                        .w(relative(0.35))
                        .flex()
                        .items_center()
                        .child(div().h(px(1.)).bg(TEXT_4).w(relative(match d.phase() {
                            agents::delegations::Phase::Starting => 0.,
                            agents::delegations::Phase::Working => 0.24,
                            agents::delegations::Phase::Asking => 0.4,
                            _ => 0.55,
                        })))
                        .child(icon("chevron-right", 12., TEXT_3))
                        .child(
                            div()
                                .ml(px(3.))
                                .flex_none()
                                .px(px(10.))
                                .py(px(7.))
                                .rounded(px(9.))
                                .text_size(px(12.))
                                .text_color(fg)
                                .bg(if on { FILL_2 } else { FILL_1 })
                                .border_1()
                                .border_color(if on { fg } else { SEPARATOR_STRONG })
                                .child(label),
                        ),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.bot_screens.threads.step = i;
                    cx.notify()
                }));
            flow = flow.child(line);
        }
        if let Some(d) = tasks.get(selected).cloned() {
            let open = action("flow-open", "split-right", "Open beside chat").on_click(self.open_thread_action(bot, &d, cx));
            flow = flow
                .child(div().pt(px(16.)).border_t_1().border_color(SEPARATOR).child(self.worker_detail(bot, &d, false, cx)))
                .child(div().pt(px(8.)).flex().justify_end().child(open));
        }
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .justify_center()
            .child(div().id("flow-scroll").w_full().max_w(px(960.)).overflow_y_scroll().p(px(24.)).child(flow))
    }
}
