//! A goal in Activity: the owner's request with its criteria, who answers for it, what it waits on, and every task
//! of it, with Close while it is open.

use super::Desktop;
use crate::bots::colors::*;
use agents::bots::BotInfo;
use agents::delegations::Delegation;
use agents::goals::{Goal, Standing};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use ui::{StepMark, step_mark};

fn mark(s: Standing) -> StepMark {
    match s {
        Standing::Met => StepMark::Done,
        Standing::Failed => StepMark::Failed,
        Standing::Unverified | Standing::Claimed | Standing::Stale => StepMark::Look,
        Standing::Unchecked => StepMark::Next,
    }
}

fn state_line(goal: &Goal) -> String {
    let state = match goal.state.as_str() {
        "done" => "Done",
        "closed" => "Closed",
        _ => "Open",
    };
    let mut parts = vec![state.to_owned()];
    parts.extend(goal.progress());
    if goal.retries > 0 {
        parts.push(format!("{} of {} retries", goal.attempts, goal.retries));
    }
    parts.join(" · ")
}

fn labelled(label: &'static str, text: &str, ink: theme::Token) -> Option<Div> {
    (!text.is_empty()).then(|| {
        div()
            .text_size(px(12.))
            .child(div().text_color(ink).font_weight(FontWeight::SEMIBOLD).child(label))
            .child(div().text_color(TEXT_2).child(text.to_owned()))
    })
}

/// The bot a goal was handed to, by name, when another bot than the one shown answers for it.
fn handed_to(goal: &Goal, shown: &str, name_of: impl Fn(&str) -> Option<String>) -> Option<String> {
    (!goal.owner.is_empty() && goal.owner != shown).then(|| name_of(&goal.owner).unwrap_or_else(|| goal.owner.clone()))
}

impl Desktop {
    pub(super) fn activity_goal(&self, bot: &BotInfo, goal: &Goal, tasks: &[&Delegation], i: &mut usize, cx: &mut Context<Self>) -> Div {
        let owner = handed_to(goal, &bot.id, |id| self.agents.bots.bot(id).map(|b| b.name.clone()));
        let head = div()
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(goal.text.clone()))
            .child(div().text_size(px(12.)).text_color(TEXT_2).child(state_line(goal)))
            .children(owner.map(|name| div().text_size(px(12.)).text_color(TEXT_2).child(format!("Handed to {name}"))))
            .children(labelled("Needs you", &goal.needs_you, WAITING_TEXT))
            .children(labelled("Held up by", &goal.blocker, TEXT_2))
            .children(labelled("Next", &goal.next, TEXT_2));
        let criteria = div().px(px(12.)).pb(px(12.)).flex().flex_col().gap(px(8.)).children(goal.criteria.iter().map(|c| {
            let detail = c.detail();
            div().flex().gap(px(8.)).child(div().pt(px(2.)).child(step_mark(mark(c.standing()), 14.))).child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(div().text_size(px(13.)).child(c.text.clone()))
                    .when(!detail.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(TEXT_2).child(detail))),
            )
        }));
        let mut card = div().child(head).child(criteria);
        for d in tasks.iter().rev() {
            card = card.child(self.activity_task(bot, d, *i, cx).border_t_1().border_color(SEPARATOR)).child(self.activity_foot(bot, d, *i, cx));
            *i += 1;
        }
        if goal.open() {
            // After a hand-off another bot answers for the goal, and pocketd closes it under that bot.
            let bot_id = if goal.owner.is_empty() { bot.id.clone() } else { goal.owner.clone() };
            let goal_id = goal.id.clone();
            card = card.child(div().flex().justify_end().border_t_1().border_color(SEPARATOR).p(px(10.)).child(
                ui::button(SharedString::from(format!("goal-close-{}", goal.id)), ui::Variant::Secondary, None, "Close goal").rounded_full().on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.outbox.local.bot_goal_close(&bot_id, &goal_id);
                        cx.notify();
                    }),
                ),
            ));
        }
        card
    }
}

#[cfg(test)]
mod tests {
    use super::{handed_to, state_line};
    use agents::goals::{Criterion, Goal};

    #[test]
    fn a_goals_line_says_its_state_what_holds_and_the_retries_used() {
        let met = Criterion { status: "passed".into(), ..Default::default() };
        let g = Goal { state: "open".into(), retries: 1, attempts: 1, criteria: vec![met, Criterion::default()], ..Default::default() };
        assert_eq!(state_line(&g), "Open · 1 of 2 met · 1 of 1 retries");
        assert_eq!(state_line(&Goal { state: "closed".into(), ..Default::default() }), "Closed");
    }

    #[test]
    fn a_goal_handed_to_another_bot_names_it_and_one_of_the_shown_bot_names_nobody() {
        let goal = Goal { owner: "bot_qa".into(), ..Default::default() };
        let name = |id: &str| (id == "bot_qa").then(|| "QA".to_owned());
        assert_eq!(handed_to(&goal, "bot_pm", name).as_deref(), Some("QA"));
        assert_eq!(handed_to(&goal, "bot_qa", name), None);
        assert_eq!(handed_to(&Goal { owner: "bot_gone".into(), ..Default::default() }, "bot_pm", name).as_deref(), Some("bot_gone"));
    }
}
