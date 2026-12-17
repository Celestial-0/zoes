//! A permission the bot or one of its workers asks for: the exact command, then Allow, Always for the bot, and Deny.
//! Once answered, the card keeps the command and says what was chosen.

use super::cards::{actions, shell, small};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::Decision;
use agents::bots::BotInfo;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::{MONO, icon};
use ui::Variant;

/// The allow variant pocketd offers on a bot's ask that saves the command to the bot's settings.
const BOT_ALWAYS: &str = "bot-always";

/// What an answered ask says: "once", "always", "denied", or "gone" for one nobody answered in time; an answer not
/// recorded yet reads plainly as answered.
pub(crate) fn chose(answer: &str, bot: &str) -> String {
    match answer {
        "once" => "Allowed once".into(),
        "always" => format!("Always allowed for {bot}"),
        "denied" => "Denied".into(),
        "gone" => "Not answered in time".into(),
        _ => "Answered".into(),
    }
}

fn command(text: &str) -> Div {
    div()
        .w_full()
        .p(px(12.))
        .rounded(px(10.))
        .bg(WINDOW_SOLID)
        .font_family(MONO)
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(TEXT)
        .child(text.to_string())
}

impl Desktop {
    /// The command and its buttons while the ask is open; Always shows only where pocketd offers it, which it doesn't
    /// for a bot on a linked host or a command no rule can name.
    pub(crate) fn bot_ask_body(&mut self, bot: &BotInfo, key: &str, request: &str, cmd: &str, cx: &mut Context<Self>) -> Div {
        let Some(pending) = self.agents.pending.iter().find(|p| p.request_id == request) else { return self.bot_receipt(key, &bot.name, cmd, "gone", cx) };
        let always = pending.options.iter().find(|o| o.id == BOT_ALWAYS).map(|o| o.label.clone());
        if self.bot_screens.chat.answered.contains(request) {
            return self.bot_receipt(key, &bot.name, cmd, "", cx);
        }
        let answer = |decision: Option<Decision>| {
            let request = request.to_string();
            cx.listener(move |this: &mut Desktop, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let Some(p) = this.agents.pending.iter().find(|p| p.request_id == request) else { return };
                if (decision.is_none() && !p.options.iter().any(|o| o.id == BOT_ALWAYS)) || !this.bot_screens.chat.answered.insert(request.clone()) {
                    return;
                }
                match decision {
                    Some(d) => this.outbox.resolve(&request, d),
                    None => this.outbox.allow_with(&request, BOT_ALWAYS),
                }
                cx.notify();
            })
        };
        let choice = |id, variant, label: &str| small(id, variant, None, label.to_owned()).h(px(32.)).px(px(14.)).rounded(px(10.));
        let allow = choice(format!("{key}-allow"), Variant::Primary, "Allow").on_click(answer(Some(Decision::Allow)));
        let saved = always.map(|label| choice(format!("{key}-always"), Variant::Secondary, &label).on_click(answer(None)));
        let deny = choice(format!("{key}-deny"), Variant::Ghost, "Deny").on_click(answer(Some(Decision::Deny)));
        div().flex().flex_col().gap(px(12.)).child(command(cmd)).child(actions().child(allow).children(saved).child(deny))
    }

    /// The bot's own ask in its chat: open while pocketd still waits on it, else what was chosen.
    #[expect(clippy::too_many_arguments, reason = "an ask's fields, each drawn once")]
    pub(super) fn bot_ask(&mut self, bot: &BotInfo, id: &str, request: &str, cmd: &str, answer: &str, of: Option<(u32, u32)>, cx: &mut Context<Self>) -> Div {
        let open = answer.is_empty() && self.agents.pending.iter().any(|p| p.request_id == request);
        if !open {
            return self.bot_receipt(id, &bot.name, cmd, if answer.is_empty() { "gone" } else { answer }, cx);
        }
        let count = of.map(|(n, total)| {
            div().h(px(18.)).px(px(7.)).flex().items_center().rounded(px(9.)).bg(FILL_3).text_size(px(11.)).text_color(TEXT_2).child(format!("{n} of {total}"))
        });
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .text_color(TEXT_2)
            .child(super::pixels::PixelMark::Green.render(SharedString::from(format!("ask-grid-{id}")), true, cx))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(bot.name.clone()))
            .child("wants to run")
            .children(count);
        shell().bg(SURFACE_SOLID).child(head).child(self.bot_ask_body(bot, id, request, cmd, cx))
    }

    pub(crate) fn bot_receipt(&self, id: &str, name: &str, cmd: &str, answer: &str, cx: &mut Context<Self>) -> Div {
        let open = self.bot_screens.chat.open.contains(id);
        let key = id.to_owned();
        let (glyph, tint) = match answer {
            "once" | "always" => ("check", SUCCESS_TEXT),
            "denied" => ("x", FAILED_TEXT),
            _ => ("clock", TEXT_2),
        };
        let row = div()
            .id(SharedString::from(format!("receipt-{id}")))
            .h(px(44.))
            .px(px(14.))
            .rounded(px(11.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_1))
            .child(super::pixels::PixelMark::Green.render("answered-grid", false, cx))
            .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.5)).text_color(TEXT_BODY).child(cmd.to_owned()))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tint)
                    .child(icon(glyph, 14., tint))
                    .child(chose(answer, name)),
            )
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 13., TEXT_3))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let expanded = &mut this.bot_screens.chat.open;
                if !expanded.remove(&key) {
                    expanded.insert(key.clone());
                }
                cx.notify();
            }));
        div().w_full().border_1().border_color(SEPARATOR).rounded(px(12.)).bg(CARD).child(row).when(open, |d| {
            d.child(
                div()
                    .px(px(10.))
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(div().px(px(4.)).text_size(px(12.)).text_color(TEXT_2).child(name.to_owned()))
                    .child(command(cmd)),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::chose;

    #[test]
    fn an_answered_ask_says_what_was_chosen() {
        let said: Vec<String> = ["once", "always", "denied", "gone", ""].iter().map(|a| chose(a, "Scout")).collect();
        assert_eq!(said, ["Allowed once", "Always allowed for Scout", "Denied", "Not answered in time", "Answered"]);
    }
}
