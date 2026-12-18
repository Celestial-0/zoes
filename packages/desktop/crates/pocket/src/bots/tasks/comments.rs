use super::detail::paragraph;
use super::{composer::owner_mark, detail::show_older, list::centred_note, logic::Section};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::bots::tasks::TaskComment;
use gpui_kit::*;
use ui::{Look, Mood};

impl Desktop {
    pub(super) fn task_comments(&mut self, bot: &BotInfo, task: &str, count: usize, more: bool, cx: &mut Context<Self>) -> Div {
        if count == 0 {
            return centred_note("No comments yet");
        }
        let history = self.bot_screens.tasks.history(&bot.id, task, Section::Comments, count + usize::from(more));
        let task = task.to_owned();
        let bot = bot.clone();
        let now = crate::util::now_ms();
        let rows = list(
            history,
            cx.processor(move |this: &mut Desktop, i: usize, _, cx| {
                if more && i == 0 {
                    let task = task.clone();
                    let id = bot.id.clone();
                    return show_older("task-older-comments")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.agents.tasks.older_comments(&this.outbox.local, &id, &task);
                            cx.notify()
                        }))
                        .into_any_element();
                }
                let Some(state) = this.agents.tasks.bots.get(&bot.id).and_then(|b| b.tasks.get(&task)) else { return div().into_any_element() };
                let i = i - usize::from(more);
                if i < state.comments.len() {
                    return this.task_remark(&bot, &state.comments[state.comments.len() - 1 - i], now).into_any_element();
                }
                let Some(o) = state.outgoing.get(i - state.comments.len()) else { return div().into_any_element() };
                let mark =
                    |id: String, label: &'static str| div().id(SharedString::from(id)).cursor_pointer().text_color(TEXT).hover(|s| s.underline()).child(label);
                let state_line = match &o.failed {
                    None => div().text_color(TEXT_3).child("Sending…"),
                    Some(why) => {
                        let (bot_id, t, id) = (bot.id.clone(), task.to_string(), o.id.clone());
                        let retry = mark(format!("task-retry-{}", o.id), "Retry").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.agents.tasks.retry(&this.outbox.local, &bot_id, &t, &id);
                            cx.notify()
                        }));
                        let (bot_id, t, id) = (bot.id.clone(), task.to_string(), o.id.clone());
                        let edit = mark(format!("task-edit-{}", o.id), "Edit")
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.edit_failed_comment(&bot_id, &t, &id, window, cx)));
                        div().flex().flex_wrap().gap(px(8.)).text_color(FAILED_TEXT).child(format!("Couldn’t send. {why}")).child(retry).child(edit)
                    }
                };
                remark(owner_mark(28.), "You".into(), String::new(), o.text.clone())
                    .child(div().pl(px(38.)).text_size(px(12.)).child(state_line))
                    .into_any_element()
            }),
        )
        .flex_1()
        .min_h_0();
        div().flex_1().min_h_0().flex().flex_col().child(rows)
    }

    fn task_remark(&self, bot: &BotInfo, c: &TaskComment, now: i64) -> Div {
        let owner = c.author_kind == "owner";
        let (mark, name) = if owner {
            (owner_mark(28.), "You".to_string())
        } else {
            let name = self.agents.bots.bot(&c.author_id).map_or_else(|| bot.name.clone(), |b| b.name.clone());
            let look = self.agents.bots.bot(&c.author_id).map_or(&bot.avatar, |b| &b.avatar);
            (ui::mascot(Look::decode(look), 28., Mood::Idle), name)
        };
        remark(mark, name, crate::bots::panel::logic::age(c.created_at, now), c.text.clone())
    }
}
fn remark(mark: Div, name: String, age: String, text: String) -> Div {
    div().flex().flex_col().child(
        div().py(px(10.)).flex().items_start().gap(px(10.)).child(mark).child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(name))
                        .child(div().text_size(px(12.)).text_color(TEXT_2).child(age)),
                )
                .child(paragraph(text)),
        ),
    )
}
