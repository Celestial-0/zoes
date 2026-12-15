//! A permission the bot or one of its workers asks for: the exact command, then Allow, Always for the bot, and Deny.
//! Once answered, the card keeps the command and says what was chosen.

use super::cards::{actions, shell, small};
use crate::desktop::Desktop;
use agents::Decision;
use agents::bots::BotInfo;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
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
        .px(px(10.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(FILL_2)
        .font_family(MONO)
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(TEXT)
        .child(text.to_string())
}

impl Desktop {
    /// The command and its buttons while the ask is open; Always shows only where pocketd offers it, which it doesn't
    /// for a bot on a linked host or a command no rule can name.
    pub(crate) fn bot_ask_body(&mut self, bot: &BotInfo, key: &str, request: &str, cmd: &str, cx: &mut Context<Self>) -> Div {
        let always = self.agents.pending.iter().find(|p| p.request_id == request).is_some_and(|p| p.options.iter().any(|o| o.id == BOT_ALWAYS));
        let answer = |decision: Option<Decision>| {
            let request = request.to_string();
            cx.listener(move |this: &mut Desktop, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                match decision {
                    Some(d) => this.outbox.resolve(&request, d),
                    None => this.outbox.allow_with(&request, BOT_ALWAYS),
                }
                cx.notify();
            })
        };
        let allow = small(format!("{key}-allow"), Variant::Primary, None, "Allow").on_click(answer(Some(Decision::Allow)));
        let saved = always.then(|| small(format!("{key}-always"), Variant::Secondary, None, format!("Always for {}", bot.name)).on_click(answer(None)));
        let deny = small(format!("{key}-deny"), Variant::Ghost, None, "Deny").on_click(answer(Some(Decision::Deny)));
        div().flex().flex_col().gap(px(9.)).child(command(cmd)).child(actions().child(allow).children(saved).child(deny))
    }

    /// The bot's own ask in its chat: open while pocketd still waits on it, else what was chosen.
    #[expect(clippy::too_many_arguments, reason = "an ask's fields, each drawn once")]
    pub(super) fn bot_ask(&mut self, bot: &BotInfo, id: &str, request: &str, cmd: &str, answer: &str, of: Option<(u32, u32)>, cx: &mut Context<Self>) -> Div {
        let open = answer.is_empty() && self.agents.pending.iter().any(|p| p.request_id == request);
        let count = of.filter(|_| open).map(|(n, total)| {
            div().h(px(18.)).px(px(7.)).flex().items_center().rounded(px(9.)).bg(FILL_3).text_size(px(11.)).text_color(TEXT_2).child(format!("{n} of {total}"))
        });
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .text_color(TEXT_2)
            .child(icon("terminal", 14., if open { WAITING_TEXT } else { TEXT_3 }))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(bot.name.clone()))
            .child("wants to run")
            .children(count);
        if open {
            return shell().child(head).child(self.bot_ask_body(bot, id, request, cmd, cx));
        }
        let said = chose(answer, &bot.name);
        let denied = answer != "once" && answer != "always";
        shell().child(head).child(command(cmd)).child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(TEXT_2)
                .child(icon(if denied { "x" } else { "check" }, 14., if denied { TEXT_3 } else { SUCCESS_TEXT }))
                .child(div().font_weight(FontWeight::MEDIUM).when(!denied, |d| d.text_color(TEXT)).child(said)),
        )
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
