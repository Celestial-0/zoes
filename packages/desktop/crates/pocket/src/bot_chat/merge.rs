//! "Merge #809 into main?": the confirm a merge check's Merge opens before it merges on GitHub.

use super::proof::{Merge, Proofing};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use gpui_kit::*;
use ui::Variant;

impl Desktop {
    /// "Merge #809 into main?", over the window.
    pub(crate) fn merge_bot_pr_view(&mut self, task: &str, cx: &mut Context<Self>) -> Div {
        let Some(Proofing::Came(p)) = self.bot_screens.chat.proofs.get(task) else { return div() };
        let Some(pr) = p.pr.clone() else { return div() };
        let (bot, tree, task) = (p.bot_id.clone(), p.tree.clone(), task.to_string());
        let body = div().text_size(px(13.)).line_height(px(19.)).text_color(TEXT_2).child("This merges on GitHub and can\u{2019}t be undone from Zoes.");
        let cancel = ui::button("bot-merge-cancel", Variant::Secondary, None, "Cancel")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx)));
        let number = pr.number;
        let merge = ui::button("bot-merge-go", Variant::Primary, None, "Merge").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            let request = this.outbox.local.bot_merge(&tree, number);
            this.bot_screens.chat.proofs.merging(request, Merge { bot: bot.clone(), task: task.clone(), number });
            this.close_overlay(window, cx);
        }));
        ui::dialog(&format!("Merge #{} into {}?", pr.number, pr.base), [body.into_any_element()], [cancel, merge])
    }
}
