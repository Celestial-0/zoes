//! A new bot's first screen while its kickoff runs: its mascot and name, the harness it runs on, and the steps of its
//! start, with Try again when one failed.

use crate::desktop::Desktop;
use agents::bots::{BotInfo, Kickoff};
use gpui_kit::*;
use theme::*;
use ui::{Look, Mood, Variant};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Done,
    Running,
    Waiting,
    Failed(String),
}

/// Create bot, Start <harness>, First message: where each stands while the bot's kickoff isn't answered. None once
/// it is, past its first run, and for a bot with no kickoff.
pub(crate) fn steps(bot: &BotInfo) -> Option<[Step; 3]> {
    if !bot.first_run {
        return None;
    }
    let failed = || Step::Failed(bot.kickoff_error.clone());
    Some(match bot.kickoff() {
        Kickoff::Starting => [Step::Done, Step::Running, Step::Waiting],
        Kickoff::Running => [Step::Done, Step::Done, Step::Running],
        Kickoff::StartFailed => [Step::Done, failed(), Step::Waiting],
        Kickoff::NoReply => [Step::Done, Step::Done, failed()],
        Kickoff::None | Kickoff::Replied => return None,
    })
}

pub(super) fn failed(steps: &[Step; 3]) -> bool {
    steps.iter().any(|s| matches!(s, Step::Failed(_)))
}

fn row(i: usize, label: String, step: &Step) -> Div {
    let mark: AnyElement = match step {
        Step::Done => icon("check", 14., SUCCESS_TEXT).into_any_element(),
        Step::Running => spinner(("bot-setup-spin", i), 14., TEXT_2).into_any_element(),
        Step::Waiting => div().size(px(14.)).into_any_element(),
        Step::Failed(_) => icon("circle-x", 14., FAILED_TEXT).into_any_element(),
    };
    let text = if matches!(step, Step::Waiting) { TEXT_3 } else { TEXT };
    let why = match step {
        Step::Failed(why) if !why.is_empty() => Some(div().text_size(px(12.)).text_color(FAILED_TEXT).child(why.clone())),
        _ => None,
    };
    div()
        .flex()
        .gap(px(10.))
        .child(div().pt(px(2.)).child(mark))
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.)).text_color(text).child(label)).children(why))
}

impl Desktop {
    pub(super) fn bot_setup(&self, bot: &BotInfo, steps: &[Step; 3], cx: &mut Context<Self>) -> Div {
        let harness = provider_name(bot.harness());
        let labels = ["Create bot".to_string(), format!("Start {harness}"), "First message".to_string()];
        let card = div()
            .w(px(360.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .rounded(px(14.))
            .bg(SURFACE)
            .shadow(vec![ui::ring(HAIRLINE, 1.)])
            .children(labels.into_iter().zip(steps).enumerate().map(|(i, (label, step))| row(i, label, step)));
        let id = bot.id.clone();
        let retry = failed(steps).then(|| {
            ui::button("bot-setup-retry", Variant::Primary, Some("redo"), "Try again")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, _| _ = this.outbox.local.bot_kickoff_retry(&id)))
        });
        let mood = if failed(steps) { Mood::Oops } else { Mood::Thinking };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .p(px(24.))
            .child(ui::mascot::preview(SharedString::from(format!("setup-preview-{}", bot.id)), Look::decode(&bot.avatar), 64., mood, cx.reduce_motion()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(TEXT).child(bot.name.clone()))
                    .child(div().text_size(px(13.)).text_color(TEXT_2).child(format!("Your new bot · runs your {harness}"))),
            )
            .child(card)
            .children(retry)
    }
}

#[cfg(test)]
mod tests {
    use super::{Step, failed, steps};
    use agents::bots::BotInfo;

    fn bot(kickoff: &str, why: &str) -> BotInfo {
        BotInfo { first_run: true, kickoff: kickoff.into(), kickoff_error: why.into(), ..Default::default() }
    }

    #[test]
    fn the_steps_follow_the_kickoff_until_it_is_answered() {
        assert_eq!(steps(&bot("starting", "")), Some([Step::Done, Step::Running, Step::Waiting]));
        assert_eq!(steps(&bot("running", "")), Some([Step::Done, Step::Done, Step::Running]));
        assert_eq!(steps(&bot("replied", "")), None);
        assert_eq!(steps(&bot("", "")), None, "a bot made before kickoffs opens on its chat");
        assert_eq!(steps(&BotInfo { first_run: false, ..bot("running", "") }), None);
    }

    #[test]
    fn a_failed_step_says_why_and_offers_try_again() {
        let start = steps(&bot("start_failed", "Claude Code didn't start: not logged in")).unwrap();
        assert_eq!(start[1], Step::Failed("Claude Code didn't start: not logged in".into()));
        assert_eq!(start[2], Step::Waiting);
        let reply = steps(&bot("no_reply", "Invalid API key")).unwrap();
        assert_eq!(reply, [Step::Done, Step::Done, Step::Failed("Invalid API key".into())]);
        assert!(failed(&start) && failed(&reply) && !failed(&steps(&bot("running", "")).unwrap()));
    }
}
