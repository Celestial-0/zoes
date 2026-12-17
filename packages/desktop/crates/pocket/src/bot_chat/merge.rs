use super::proof::{Merge, merge_label, warnings};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use gpui_kit::*;
use ui::Variant;

impl Desktop {
    pub(crate) fn merge_bot_pr_view(&mut self, task: &str, cx: &mut Context<Self>) -> Div {
        let cancel = ui::button("bot-merge-cancel", Variant::Secondary, None, "Cancel")
            .rounded_full()
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx)));
        let Some(p) = self.proof_for(task).filter(|p| p.gate == "ready" && self.bot_screens.chat.proofs.confirm.as_ref() == Some(&p.revision)) else {
            return ui::dialog(
                "Review the latest changes",
                [div().child("The PR or its checks changed. Refresh before merging.").into_any_element()],
                [cancel],
            );
        };
        let Some(pr) = &p.pr else { return div() };
        let number = pr.number;
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(TEXT_2)
            .child(div().text_color(TEXT).font_weight(FontWeight::SEMIBOLD).child(pr.title.clone()))
            .child(format!(
                "Squash {}#{} at {} into {}. This can’t be undone from Zoes.",
                pr.repo,
                number,
                p.commit.chars().take(10).collect::<String>(),
                pr.base
            ));
        let bot = self.shown_bot().map_or_else(|| "the bot".into(), |b| b.name);
        for (_, text) in warnings(&p, &bot) {
            body = body.child(div().text_color(WAITING_TEXT).child(text))
        }
        let label = if p.flags.is_empty() { "Merge pull request" } else { merge_label(&p) };
        let merge = ui::button("bot-merge-go", Variant::Primary, None, label).rounded_full().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if this.bot_screens.chat.proofs.confirm.take().as_ref() != Some(&p.revision) {
                return;
            }
            let request = this.outbox.local.merge_review(&p, number);
            this.bot_screens.chat.proofs.merging(request, Merge { bot: p.bot_id.clone(), task: p.task_id.clone(), number });
            this.close_overlay(window, cx);
        }));
        self.review_sheet(format!("Merge PR #{number}?"), body, merge, cx)
    }
}
