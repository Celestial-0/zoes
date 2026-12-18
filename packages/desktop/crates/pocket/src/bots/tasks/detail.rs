//! One task beside the list: who works on it and where, its status, and its Overview, Activity and Comments, with
//! the comment composer under every tab.

use super::list::{centred_note, symbol};
use super::logic::{self, Section};
use crate::bot_chat::pixels::worker_mark;
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::Permission;
use agents::bots::BotInfo;
use agents::bots::tasks::TaskGroup;
use agents::delegations::Delegation;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use theme::icon;
use ui::Variant;

/// The open request the task waits on: its worker's permission, its question, or the owner's Start. A parent shared
/// by several workers never picks the request alone.
pub(super) fn task_request<'a>(d: &Delegation, pending: &'a [Permission], answered: &HashSet<String>) -> Option<&'a Permission> {
    if d.phase().settled() {
        return None;
    }
    let open = |p: &&Permission| !answered.contains(&p.request_id);
    let started = |p: &Permission| p.detail.input.get("taskId").and_then(|v| v.as_str()).map(|t| t == d.task_id);
    let permission = || pending.iter().filter(open).find(|p| crate::bot_chat::threads::worker_permission(d, p));
    let start = || (d.status == "queued").then(|| pending.iter().filter(open).find(|p| p.agent_id == d.parent_id && started(p) == Some(true))).flatten();
    let question = || {
        (!d.question.is_empty() && !d.child_id.is_empty())
            .then(|| pending.iter().filter(open).find(|p| p.agent_id == d.child_id && p.tool_name == "AskUserQuestion" && started(p).is_none()))
            .flatten()
    };
    permission().or_else(start).or_else(question)
}

/// The detail's heading over a request: what it asks, and the line under it.
pub(super) fn request_heading(p: &Permission, bot: &str) -> (String, String) {
    let first = p.questions().into_iter().next();
    if p.detail.input.get("taskId").is_some() {
        ("Start this worker?".into(), first.and_then(|q| q.options.into_iter().next()).map(|o| o.description).unwrap_or_default())
    } else if let Some(q) = first {
        (q.question, String::new())
    } else {
        (format!("{bot} wants to run a command"), String::new())
    }
}

pub(super) fn paragraph(text: impl Into<SharedString>) -> Div {
    div().max_w(px(640.)).text_size(px(14.)).line_height(px(21.)).text_color(TEXT_BODY).child(text.into())
}

fn tag(g: TaskGroup) -> Div {
    let tint = logic::color(g);
    div()
        .h(px(21.))
        .px(px(7.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .rounded(px(5.))
        .bg(Hsla::from(tint).opacity(0.11))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tint)
        .child(symbol(g, 13.))
        .child(g.label())
}

pub(super) fn show_older(id: &'static str) -> Stateful<Div> {
    ui::button(id, Variant::Ghost, None, "Show older").h(px(28.)).text_size(px(12.5))
}

impl Desktop {
    pub(super) fn task_detail(&mut self, bot: &BotInfo, task: &str, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let width = self.bot_screens.tasks.width.get();
        let (pad_x, pad_y) = logic::detail_padding(width);
        let paper = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .px(px(pad_x))
            .py(px(pad_y))
            .rounded(px(8.))
            .bg(theme::Token::new(0xffffffff, 0x1e1e20ff))
            .shadow(vec![ui::ring(HAIRLINE, 1.)]);
        let b = self.agents.tasks.bots.get(&bot.id);
        let row = b.and_then(|b| b.rows.iter().find(|r| r.task_id == task)).cloned();
        let empty = agents::bots::tasks::TaskState::default();
        let state = b.and_then(|b| b.tasks.get(task)).unwrap_or(&empty);
        if state.gone {
            return paper.when(narrow, |v| v.child(self.task_back(cx))).child(centred_note("This task was removed."));
        }
        let Some(detail) = state.detail.as_ref() else {
            return paper.when(narrow, |v| v.child(self.task_back(cx))).child(if state.stale() {
                self.stale_note(Some(task), cx)
            } else {
                centred_note("Loading…")
            });
        };
        let d = &detail.delegation;
        let request = task_request(d, &self.agents.pending, &self.bot_screens.chat.answered).cloned();
        let group = row.as_ref().map_or_else(|| logic::group_of(d, request.is_some()), |r| r.group);
        let title = if d.title.is_empty() { row.as_ref().map(|r| r.title.clone()).unwrap_or_default() } else { d.title.clone() };
        let section = self.bot_screens.tasks.section(&bot.id);
        let (back, next) = b.map(|b| self.bot_screens.tasks.neighbours(b, task)).unwrap_or_default();
        let paging = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.task_step_button("task-previous", "chevron-up", back, cx))
            .child(self.task_step_button("task-next", "chevron-down", next, cx));
        let agent = if d.agent.is_empty() { row.as_ref().map(|r| r.agent.clone()).unwrap_or_default() } else { d.agent.clone() };
        let branch = if d.branch.is_empty() { row.as_ref().map(|r| r.branch.clone()).unwrap_or_default() } else { d.branch.clone() };
        let byline = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(13.))
            .text_color(TEXT_2)
            .child(worker_mark(d, "task-detail", cx))
            .child(div().flex_none().child(if agent.is_empty() { "Worker".to_string() } else { theme::provider_name(&agent).to_string() }))
            .when(!branch.is_empty(), |r| r.child("·").child(icon("branch", 14., TEXT_2)).child(div().min_w_0().truncate().child(branch)));
        let top = div().flex().items_center().justify_between().gap(px(8.));
        let top = if narrow {
            let back = self.task_back(cx);
            top.flex_wrap().child(back).child(paging).child(div().w_full().child(byline))
        } else {
            top.child(byline).child(paging)
        };
        let title_size = (width * 0.02).clamp(22., 26.);
        let heading = div()
            .mt(px(if narrow { 10. } else { 8. }))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(div().min_w_0().text_size(px(title_size)).line_height(px(title_size * 1.2)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title))
            .child(tag(group));
        let comments = detail.comment_count.max(state.comments.len() as u32);
        let tabs = div()
            .mt(px(10.))
            .h(px(38.))
            .flex()
            .items_end()
            .gap(px(if width < 365. {
                8.
            } else if narrow {
                16.
            } else {
                22.
            }))
            .border_b_1()
            .border_color(SEPARATOR)
            .children(Section::ALL.map(|s| {
                let on = s == section;
                div()
                    .id(SharedString::from(format!("task-tab-{}", s.name())))
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if on { Hsla::from(TEXT) } else { transparent_black() })
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if on { TEXT } else { TEXT_2 })
                    .hover(|h| h.text_color(TEXT))
                    .child(s.name())
                    .when(s == Section::Comments, |t| {
                        t.child(div().px(px(5.)).rounded(px(4.)).bg(FILL_3).text_size(px(11.5)).text_color(TEXT_2).child(comments.to_string()))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show_task_section(s, cx)))
            }));
        let stale = state.stale();
        let mut content = div().flex_1().min_h_0().flex().flex_col().py(px(16.));
        if stale {
            content = content.child(self.stale_note(Some(task), cx));
        }
        let content = match section {
            Section::Overview => {
                let context =
                    request.as_ref().and_then(|p| state.events.iter().find(|e| e.request_id == p.request_id && e.kind == "question")).map(|e| e.text.clone());
                let detail = detail.clone();
                let body = self.task_overview(bot, &detail, context, group, request.as_ref(), row.map(|r| r.preview), narrow, cx);
                content.id("task-content").track_scroll(&self.bot_screens.tasks.content).overflow_y_scroll().child(body).into_any_element()
            }
            Section::Activity => {
                content.child(self.task_activity(bot, task, state.events.len(), state.events_cursor.is_some(), request, cx)).into_any_element()
            }
            Section::Comments => content
                .child(self.task_comments(bot, task, state.comments.len() + state.outgoing.len(), state.comments_cursor.is_some(), cx))
                .into_any_element(),
        };
        let composer = self.task_composer(&bot.id, task, window, cx);
        paper.child(top).child(heading).child(tabs).child(content).child(composer)
    }

    fn task_back(&self, cx: &mut Context<Self>) -> impl IntoElement {
        ui::button("task-back", Variant::Ghost, Some("arrow-left"), "Tasks").px_0().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            if let Some(bot) = this.shown_bot() {
                this.bot_screens.tasks.reading.remove(&bot.id);
            }
            cx.notify()
        }))
    }

    fn task_step_button(&self, id: &'static str, glyph: &str, to: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        let button = ui::icon_button_sized(id, glyph, 28., TEXT_2);
        match to {
            Some(task) => button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select_task(&task, cx))),
            None => button.opacity(0.32),
        }
    }

    pub(super) fn stale_note(&self, task: Option<&str>, cx: &mut Context<Self>) -> Div {
        let message = if task.is_some() { "Couldn’t refresh this task." } else { "Couldn’t refresh tasks." };
        let task = task.map(str::to_owned);
        let retry = ui::button(if task.is_some() { "task-retry" } else { "tasks-retry" }, Variant::Secondary, None, "Retry").h(px(26.)).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                if let Some(bot) = this.shown_bot() {
                    if let Some(task) = &task {
                        this.agents.tasks.select(&this.outbox.local, &bot.id, task);
                    } else {
                        let filter = this.agents.tasks.bots[&bot.id].filter;
                        this.agents.tasks.open(&this.outbox.local, &bot.id, filter);
                    }
                }
                cx.notify()
            },
        ));
        div()
            .mb(px(12.))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(7.))
            .bg(FILL_1)
            .border_1()
            .border_color(SEPARATOR)
            .text_size(px(13.))
            .text_color(TEXT_2)
            .child(icon("warning", 14., TEXT_2))
            .child(div().flex_1().child(message))
            .child(retry)
    }

    /// The controls of an open request: its choices, the question's pages, or the command with Allow and Deny.
    pub(super) fn task_decision(&mut self, bot: &BotInfo, p: &Permission, key: &str, cx: &mut Context<Self>) -> AnyElement {
        if p.tool_name != "AskUserQuestion" {
            let cmd = if p.detail.command.is_empty() { p.parts().1 } else { p.detail.command.clone() };
            return self.bot_ask_body(bot, key, &p.request_id, &cmd, cx).into_any_element();
        }
        let questions = p.questions();
        let [q] = questions.as_slice() else { return self.question_options(div(), p.request_id.clone(), &questions, cx) };
        if q.multi_select || q.options.is_empty() {
            return self.question_options(div(), p.request_id.clone(), &questions, cx);
        }
        let choices = q.options.iter().enumerate().map(|(i, o)| {
            let (request, answer) = (p.request_id.clone(), HashMap::from([(q.question.clone(), o.label.clone())]));
            ui::button(SharedString::from(format!("{key}-choice-{i}")), if i == 0 { Variant::Primary } else { Variant::Secondary }, None, o.label.clone())
                .h(px(30.))
                .px(px(11.))
                .rounded(px(6.))
                .text_size(px(13.))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_answer(&request, &answer, cx)))
        });
        div().mt(px(10.)).flex().flex_wrap().gap(px(8.)).children(choices.collect::<Vec<_>>()).into_any_element()
    }
}

#[cfg(test)]
mod task_inbox {
    use super::{request_heading, task_request};
    use agents::Permission;
    use agents::delegations::{Delegation, WorkerAsk};
    use std::collections::HashSet;

    fn ask(request: &str, agent: &str, tool: &str, task: Option<&str>) -> Permission {
        let mut p = Permission { request_id: request.into(), agent_id: agent.into(), tool_name: tool.into(), ..Default::default() };
        if let Some(t) = task {
            p.detail.input = serde_json::json!({ "taskId": t });
        }
        p
    }

    fn worker(task: &str, child: &str) -> Delegation {
        Delegation { task_id: task.into(), parent_id: "home".into(), child_id: child.into(), status: "working".into(), ..Default::default() }
    }

    #[test]
    fn two_waiting_workers_each_find_their_own_request() {
        let pending = [ask("q1", "w1", "AskUserQuestion", None), ask("p2", "home", "Bash", None)];
        let first = Delegation { question: "Which base?".into(), ..worker("t1", "w1") };
        let second = Delegation { ask: Some(WorkerAsk { request_id: "p2".into(), agent_id: "w2".into(), command: "git push".into() }), ..worker("t2", "w2") };
        let none = HashSet::new();
        assert_eq!(task_request(&first, &pending, &none).map(|p| p.request_id.as_str()), Some("q1"));
        assert_eq!(task_request(&second, &pending, &none).map(|p| p.request_id.as_str()), Some("p2"));
        let answered = HashSet::from(["q1".to_string()]);
        assert!(task_request(&first, &pending, &answered).is_none(), "an answer sent leaves the other open");
        assert_eq!(task_request(&second, &pending, &answered).map(|p| p.request_id.as_str()), Some("p2"));
    }

    #[test]
    fn a_completed_task_never_borrows_its_follow_ups_question() {
        let old = Delegation { status: "completed".into(), question: "Old?".into(), ..worker("t1", "w") };
        assert!(task_request(&old, &[ask("q", "w", "AskUserQuestion", None)], &HashSet::new()).is_none());
    }

    #[test]
    fn a_manual_start_belongs_to_its_task_not_every_task_of_the_parent() {
        let pending = [ask("s1", "home", "AskUserQuestion", Some("t1")), ask("s2", "home", "AskUserQuestion", Some("t2"))];
        let queued = |task: &str| Delegation {
            task_id: task.into(),
            parent_id: "home".into(),
            status: "queued".into(),
            queued_for: "start".into(),
            ..Default::default()
        };
        assert_eq!(task_request(&queued("t2"), &pending, &HashSet::new()).map(|p| p.request_id.as_str()), Some("s2"));
        assert!(task_request(&queued("t3"), &pending, &HashSet::new()).is_none());
    }

    #[test]
    fn a_start_reads_as_a_start_and_a_command_names_the_bot() {
        let (start, _) = request_heading(&ask("s", "home", "AskUserQuestion", Some("t")), "Zoe");
        assert_eq!(start, "Start this worker?");
        assert_eq!(request_heading(&ask("p", "w", "Bash", None), "Zoe").0, "Zoe wants to run a command");
    }
}
