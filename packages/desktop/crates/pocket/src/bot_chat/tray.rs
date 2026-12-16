//! The workers waiting on the owner, gathered over the composer when two or more do so none gets lost up the chat.

use super::cards::{code_chip, small};
use super::workers::{line, waiting};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::bots::thread::Kind;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use ui::Variant;

impl Desktop {
    /// The workers waiting on the owner, over the composer when two or more do; Show scrolls to each one's row.
    pub(super) fn bot_waiting_tray(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Option<Div> {
        let home = self.live_chat(bot)?;
        let list = self.agents.delegations.of(&home);
        let waiting = waiting(list);
        if waiting.is_empty() {
            return None;
        }
        let entries = self.bot_screens.chat.entries.clone();
        let rows = waiting.into_iter().enumerate().map(|(i, d)| {
            let at = entries.iter().find(|e| matches!(&e.kind, Kind::Workers { tasks } if tasks.contains(&d.task_id))).map(|e| e.id.clone());
            let what = line(d, "", 0);
            let show = small(format!("tray-{}", d.task_id), if i == 0 { Variant::Primary } else { Variant::Secondary }, None, "Show")
                .when_some(at, |b, at| b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_jump(&at, cx))));
            div()
                .px(px(16.))
                .py(px(14.))
                .flex()
                .items_center()
                .gap(px(12.))
                .when(i > 0, |r| r.border_t(px(0.5)).border_color(HAIRLINE))
                .child(super::pixels::worker_mark(d, "tray", cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(d.title.clone()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.))
                                .text_size(px(12.))
                                .text_color(TEXT_3)
                                .when(!d.branch.is_empty(), |r| r.child(code_chip(d.branch.clone())))
                                .child(div().min_w_0().truncate().child(what)),
                        ),
                )
                .child(show)
        });
        Some(
            div()
                .mb(px(8.))
                .w_full()
                .flex()
                .flex_col()
                .rounded(px(14.))
                .bg(CARD)
                .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)])
                .overflow_hidden()
                .children(rows),
        )
    }
}
