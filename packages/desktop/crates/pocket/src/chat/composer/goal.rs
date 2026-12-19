use super::{ChatBoxEvent, ComposerState, hang};
use crate::chat::shimmer::shimmer;
use crate::composer::{self, Menu};
use crate::terminal_view::context::thousands;
use agents::{Goal, GoalStatus, Summary};
use gpui_kit::*;
use theme::*;

/// The tokens the goal used, against its budget when it has one.
fn spent(goal: &Goal) -> Option<String> {
    match (goal.tokens_used, goal.token_budget) {
        (0, 0) => None,
        (used, 0) => Some(format!("{} tokens", thousands(used))),
        (used, budget) => Some(format!("{} of {}", thousands(used), thousands(budget))),
    }
}

/// The pill's words for a goal in `status`; none once it's met, stuck or otherwise over.
fn pill_label(status: GoalStatus) -> Option<&'static str> {
    match status {
        GoalStatus::Active => Some("Goal active"),
        GoalStatus::Paused => Some("Goal paused"),
        _ => None,
    }
}

impl ComposerState {
    /// The agent's goal as a pill that opens it; none once `pill_label` has no words for it.
    pub(super) fn goal_pill(&self, agent: &Summary, view_only: bool, cx: &mut Context<Self>) -> Option<Div> {
        let open = self.menu_open(&agent.id, Menu::Goal);
        let shown = agent.goal.as_ref().filter(|_| !view_only).and_then(|g| Some((g, pill_label(g.status)?)));
        let Some((goal, label)) = shown else {
            // Left open as the goal ends, the menu would pop up by itself over the next goal.
            if open {
                let this = cx.entity();
                cx.defer(move |cx| this.update(cx, |c, cx| c.close_menu(cx)));
            }
            return None;
        };
        let active = goal.status == GoalStatus::Active;
        let (fill, hover, mark, text) = if active { (GOAL_BG, GOAL_BG_STRONG, GOAL_TEXT, GOAL_TEXT) } else { (FILL_2, FILL_3, TEXT_3, TEXT_2) };
        let words = div().whitespace_nowrap().font_weight(FontWeight::MEDIUM).text_color(text);
        // At work for as long as it's active, like the agent's other live labels.
        let words = if active && !cx.reduce_motion() {
            words.child(shimmer(SharedString::from(format!("chat-goal-shimmer:{}", agent.id)), label, text))
        } else {
            words.child(label)
        };
        let id = agent.id.clone();
        let chip = ui::popover_trigger(
            composer::pill()
                .id("chat-goal")
                .cursor_pointer()
                .bg(if open { hover } else { fill })
                .hover(move |s| s.bg(hover))
                .child(icon("sparkle", 13., mark))
                .child(words),
            open,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                this.take_input(&id, window, cx);
                this.draft.toggle(Menu::Goal);
                cx.notify();
            }),
        );
        let menu = open.then(|| self.chat_goal_menu(agent, goal, cx));
        Some(div().relative().flex_none().child(chip).children(menu))
    }

    fn chat_goal_menu(&self, agent: &Summary, goal: &Goal, cx: &mut Context<Self>) -> Div {
        // Sent at once rather than queued behind the turn, which a goal can keep going for long.
        let send = |text: &'static str| {
            let agent = agent.id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.emit(ChatBoxEvent::Prompt { agent: agent.clone(), text });
                this.close_menu(cx);
            })
        };
        let active = goal.status == GoalStatus::Active;
        let head = div()
            .px(px(16.))
            .py(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(SEPARATOR)
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(icon("sparkle", 14., if active { GOAL_TEXT } else { TEXT_3 }))
            .child(pill_label(goal.status).unwrap_or("Goal"));
        let objective = div()
            .id("chat-goal-objective")
            .max_h(px(200.))
            .overflow_y_scroll()
            .px(px(16.))
            .pt(px(12.))
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(TEXT)
            .child(goal.objective.clone());
        let budget = spent(goal).map(|spent| {
            let label = div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child(if goal.token_budget > 0 { "Token budget" } else { "Tokens used" })
                .child(spent);
            let meter = (goal.token_budget > 0).then(|| {
                let used = (goal.tokens_used as f32 / goal.token_budget as f32).min(1.);
                div().mt(px(7.)).h(px(5.)).rounded(px(3.)).bg(FILL_3).child(div().h_full().w(relative(used)).rounded(px(3.)).bg(GOAL_TEXT))
            });
            div().px(px(16.)).pt(px(14.)).child(label).children(meter)
        });
        let pause_or_resume = chat::for_provider(&agent.provider).pauses_goal().then_some(goal.status).and_then(|status| match status {
            GoalStatus::Active => Some(ui::button("chat-goal-pause", ui::Variant::Primary, Some("stop"), "Pause").h(px(28.)).on_click(send("/goal pause"))),
            GoalStatus::Paused => Some(ui::button("chat-goal-resume", ui::Variant::Primary, Some("play"), "Resume").h(px(28.)).on_click(send("/goal resume"))),
            _ => None,
        });
        let clear = ui::button("chat-goal-clear", ui::Variant::Ghost, None, "Clear goal").h(px(28.)).text_color(TEXT_2).on_click(send("/goal clear"));
        let foot = div()
            .mt(px(16.))
            .pl(px(4.))
            .pr(px(12.))
            .py(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(SEPARATOR)
            .child(clear)
            .children(pause_or_resume);
        let pop = ui::pop(div().id("chat-goal-menu")).w(px(340.)).flex().flex_col().text_color(TEXT).child(head).child(objective).children(budget).child(foot);
        hang("chat-goal-menu", pop, Self::close_menu, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::{Goal, GoalStatus, pill_label, spent};

    #[test]
    fn a_goal_keeps_its_pill_only_while_active_or_paused() {
        assert_eq!(pill_label(GoalStatus::Active), Some("Goal active"));
        assert_eq!(pill_label(GoalStatus::Paused), Some("Goal paused"));
        assert_eq!(pill_label(GoalStatus::Complete), None);
        assert_eq!(pill_label(GoalStatus::Blocked), None);
    }

    #[test]
    fn a_goal_shows_its_tokens_against_a_budget_only_when_it_has_one() {
        let goal = |used, budget| Goal { tokens_used: used, token_budget: budget, ..Default::default() };
        assert_eq!(spent(&goal(16510, 50000)).as_deref(), Some("16,510 of 50,000"));
        assert_eq!(spent(&goal(16510, 0)).as_deref(), Some("16,510 tokens"));
        assert_eq!(spent(&goal(0, 0)), None);
    }
}
