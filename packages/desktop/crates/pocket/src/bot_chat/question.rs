//! Questions keep the last selection on each page until the owner confirms.

use super::cards::{shell, small};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use crate::inbox::question::Wizard;
use agents::Question;
use agents::bots::BotInfo;
use agents::bots::thread::Kind;
use agents::delegations::Delegation;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use theme::icon;
use ui::Variant;

/// The option key `key` picks on a page of `options`: "1"–"9" the first nine.
pub(crate) fn key_option(key: &str, options: usize) -> Option<usize> {
    key.parse::<usize>().ok().filter(|n| (1..=9).contains(n)).map(|n| n - 1).filter(|&ix| ix < options)
}

/// Each question and what was answered, from the call's result.
pub(crate) fn picks(questions: &[Question], output: &str) -> Vec<(String, String)> {
    let asked: Vec<chat::Question> = questions
        .iter()
        .map(|q| chat::Question {
            header: q.header.clone(),
            question: q.question.clone(),
            options: q.options.iter().map(|o| chat::Choice { label: o.label.clone(), description: o.description.clone() }).collect(),
            multi: q.multi_select,
        })
        .collect();
    chat::answers(&asked, output).into_iter().map(|(q, a)| (q.question.clone(), a)).collect()
}

fn check(on: bool) -> Div {
    let b = div().size(px(15.)).flex_none().flex().items_center().justify_center().rounded(px(4.));
    if on { b.bg(TEXT).child(icon("check", 11., ON_TEXT)) } else { b.border(px(1.5)).border_color(TEXT_3) }
}

pub(super) const ROLE_ID: &str = "new-bot-role";
const ROLE_QUESTION: &str = "Bạn muốn mình phụ việc gì chính?";

fn roles(bot: &BotInfo, pending: bool) -> [String; 5] {
    let project = crate::modals::bot_fields::project_name(&bot.project);
    let review = if project.is_empty() { "Review code".into() } else { format!("Review code cho {project}") };
    let mut choices = [review, "Sắp xếp việc hằng ngày".into(), "Theo dõi việc cần duyệt".into(), super::logic::TRY.into(), "Việc khác…".into()];
    let name = bot.name.to_lowercase();
    let hints: &[&[&str]] = &[&["code", "review", "dev", "qa", "test"], &["daily", "personal", "trợ lý", "lịch"], &["status", "digest", "report", "tiến độ"]];
    let first = hints.iter().position(|words| words.iter().any(|w| name.contains(w))).unwrap_or(if pending {
        2
    } else if project.is_empty() {
        1
    } else {
        0
    });
    choices[..=first].rotate_right(1);
    choices
}

impl Desktop {
    pub(super) fn choose_role(&mut self, bot: &BotInfo, role: &str, cx: &mut Context<Self>) {
        if self.live_chat(bot).is_none()
            || self.bot_screens.chat.saving_roles.values().any(|(id, _)| id == &bot.id)
            || !self.bot_screens.chat.rows.contains(&super::logic::Row::Role)
        {
            return;
        }
        if role == super::logic::TRY {
            self.bot_resend(role, None, vec![], cx);
            return;
        }
        let request = self.outbox.local.bot_update(&bot.id, &agents::bots::BotPatch { job: Some(role.into()), ..Default::default() });
        self.bot_screens.chat.saving_roles.insert(request, (bot.id.clone(), role.into()));
        cx.notify();
    }

    pub(super) fn role_card(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let pending = self.thread_list(bot).iter().any(|d| matches!(d.phase(), agents::delegations::Phase::Asking));
        let busy = self.bot_screens.chat.saving_roles.values().any(|(id, _)| id == &bot.id);
        let choices = roles(bot, pending).into_iter().enumerate().map(|(i, text)| {
            let key = div()
                .size(px(24.))
                .flex_none()
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .bg(FILL_1)
                .border_1()
                .border_color(HAIRLINE)
                .text_size(px(12.))
                .text_color(TEXT_2)
                .child(((b'A' + i as u8) as char).to_string());
            div()
                .id(("role", i))
                .flex()
                .items_center()
                .min_h(px(40.))
                .gap(px(10.))
                .p(px(8.))
                .rounded(px(10.))
                .text_size(px(14.))
                .font_weight(FontWeight::NORMAL)
                .text_color(if i == 4 { TEXT_2 } else { TEXT })
                .child(key)
                .child(div().flex_1().min_w_0().child(text.clone()))
                .when(!busy, |d| {
                    d.cursor_pointer().hover(|s| s.bg(FILL_2)).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let Some(bot) = this.shown_bot() else { return };
                        if i == 4 {
                            this.bot_set_reply(super::Reply { id: ROLE_ID.into(), who: bot.name, text: ROLE_QUESTION.into() }, window, cx);
                        } else {
                            this.choose_role(&bot, &text, cx);
                        }
                    }))
                })
        });
        let width = if self.bot_screens.chat.pane.get() <= 600. { 1. } else { 0.65 };
        super::message::column(
            div().px(px(16.)).py(px(6.)).child(
                div()
                    .w(relative(width))
                    .bg(COMPOSER_SURFACE)
                    .rounded(px(22.))
                    .shadow(vec![ui::ring(HAIRLINE, 1.)])
                    .p(px(8.))
                    .pt(px(16.))
                    .child(div().mx(px(8.)).mb(px(10.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(ROLE_QUESTION))
                    .children(choices),
            ),
        )
    }

    fn bot_wizard(&mut self, request: &str, questions: usize) -> &mut Wizard {
        self.bot_screens.chat.wizards.entry(request.to_string()).or_insert_with(|| Wizard::new(questions))
    }

    fn bot_pick(&mut self, request: &str, questions: &[Question], option: usize, cx: &mut Context<Self>) {
        self.bot_wizard(request, questions.len()).pick(questions, option);
        cx.notify();
    }

    fn bot_next_page(&mut self, request: &str, questions: &[Question], cx: &mut Context<Self>) {
        if let Some((answers, _)) = self.bot_wizard(request, questions.len()).next(questions) {
            self.bot_answer(request, &answers, cx);
        }
        cx.notify();
    }

    pub(super) fn bot_answer(&mut self, request: &str, answers: &HashMap<String, String>, cx: &mut Context<Self>) {
        if self.agents.pending.iter().any(|p| p.request_id == request) && self.bot_screens.chat.answered.insert(request.to_string()) {
            self.outbox.answer(request, answers);
        }
        cx.notify();
    }

    /// Takes words typed into the composer as the answer to the open page of the bot's pending question; true when
    /// there was one to answer.
    pub(super) fn bot_type_answer(&mut self, agent: &str, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(ask) = self.pending_question(agent) else { return false };
        let (request, questions) = (ask.request_id.clone(), ask.questions());
        if questions.is_empty() || text.trim().is_empty() {
            return false;
        }
        let wizard = self.bot_wizard(&request, questions.len());
        wizard.type_answer(text.to_string());
        if let Some((answers, _)) = wizard.next(&questions) {
            self.bot_answer(&request, &answers, cx);
        }
        true
    }

    fn bot_skip(&mut self, request: &str, cx: &mut Context<Self>) {
        if self.agents.pending.iter().any(|p| p.request_id == request) && self.bot_screens.chat.answered.insert(request.to_string()) {
            self.outbox.resolve(request, agents::Decision::Deny);
        }
        cx.notify();
    }

    pub(super) fn pending_question(&self, agent: &str) -> Option<&agents::Permission> {
        self.agents.pending.iter().find(|p| {
            p.agent_id == agent
                && p.tool_name == "AskUserQuestion"
                && p.detail.input.get("taskId").is_none()
                && !self.bot_screens.chat.answered.contains(&p.request_id)
        })
    }

    pub(super) fn bot_question(&mut self, bot: &BotInfo, id: &str, questions: &[Question], output: &str, open: bool, cx: &mut Context<Self>) -> AnyElement {
        let request = self.live_chat(bot).and_then(|a| self.pending_question(&a)).filter(|p| open && p.questions() == questions).map(|p| p.request_id.clone());
        let latest = self.bot_screens.chat.entries.iter().rev().find(|e| matches!(e.kind, Kind::Question { open: true, .. })).is_some_and(|e| e.id == id);
        if let Some(request) = request.filter(|_| latest) {
            let card = shell().child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(TEXT_2)
                    .child(super::pixels::PixelMark::Cyan.render(SharedString::from(format!("question-grid-{id}")), true, cx))
                    .child(format!("{} asks", bot.name)),
            );
            self.question_options(card, request, questions, cx)
        } else {
            self.bot_question_answered(id, questions, output, cx).into_any_element()
        }
    }

    pub(super) fn worker_question(&mut self, d: &Delegation, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.pending_question(&d.child_id)?;
        let (request, questions) = (ask.request_id.clone(), ask.questions());
        let card = self.task_card(d, cx);
        Some(self.question_options(card, request, &questions, cx))
    }

    fn question_options(&mut self, card: Div, request: String, questions: &[Question], cx: &mut Context<Self>) -> AnyElement {
        let id = request.clone();
        let w = self.bot_wizard(&request, questions.len());
        let page = w.page();
        let Some(q) = questions.get(page) else { return div().into_any_element() };
        let all: std::rc::Rc<[Question]> = questions.into();
        let has_pick = w.has_answer();
        let picked: Vec<_> = (0..q.options.len()).map(|i| w.is_picked(i)).collect();
        let rows = q
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let (request, all) = (request.clone(), all.clone());
                let lead = if q.multi_select {
                    check(picked[i])
                } else {
                    div()
                        .size(px(16.))
                        .flex_none()
                        .rounded_full()
                        .border_1()
                        .border_color(SEPARATOR_STRONG)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(picked[i], |v| v.bg(TEXT).child(div().size(px(6.)).rounded_full().bg(ON_TEXT)))
                };
                div()
                    .id(SharedString::from(format!("{id}-opt-{page}-{i}")))
                    .px(px(10.))
                    .min_h(px(40.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .when(picked[i], |r| r.bg(FILL_2))
                    .hover(|s| s.bg(FILL_2))
                    .child(lead)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .text_color(TEXT)
                            .child(o.label.clone())
                            .when(!o.description.trim().is_empty(), |r| r.child(div().text_size(px(12.)).text_color(TEXT_2).child(o.description.clone()))),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_pick(&request, &all, i, cx)))
            })
            .collect::<Vec<_>>();
        let last = page + 1 == all.len();
        let (req, qs) = (request.clone(), all.clone());
        let next = small(format!("{id}-next"), Variant::Primary, None, if last { "Continue" } else { "Next" })
            .h(px(28.))
            .px(px(12.))
            .rounded_full()
            .when(!has_pick, |v| v.opacity(0.4))
            .when(has_pick, |v| v.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_next_page(&req, &qs, cx))));
        let req = request.clone();
        let cancel =
            small(format!("{id}-skip"), Variant::Ghost, None, "Cancel").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_skip(&req, cx)));
        let back = (page > 0).then(|| {
            let req = request.clone();
            small(format!("{id}-back"), Variant::Secondary, None, "Back").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(w) = this.bot_screens.chat.wizards.get_mut(&req) {
                    w.back();
                }
                cx.notify()
            }))
        });
        let foot = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .children(back)
            .child(next)
            .child(cancel)
            .when(all.len() > 1, |r| r.child(div().text_size(px(12.)).text_color(TEXT_3).child(format!("{} of {}", page + 1, all.len()))));
        let card = card
            .child(div().text_size(px(16.)).line_height(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(q.question.clone()))
            .child(div().flex().flex_col().children(rows))
            .child(foot);
        let focus = self.bot_screens.chat.question_focus.clone();
        let keys = {
            let (request, all, options) = (request.clone(), all.clone(), q.options.len());
            cx.listener(move |this: &mut Desktop, e: &KeyDownEvent, _, cx| {
                if e.keystroke.modifiers.modified() {
                    return;
                }
                if let Some(i) = key_option(&e.keystroke.key, options) {
                    this.bot_pick(&request, &all, i, cx);
                    cx.stop_propagation();
                }
            })
        };
        div()
            .id(SharedString::from(format!("{id}-ask")))
            .track_focus(&focus)
            .on_key_down(keys)
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(card)
            .child(div().pl(px(4.)).text_size(px(12.)).text_color(TEXT_3).child("Or just type your answer."))
            .into_any_element()
    }

    pub(super) fn bot_question_answered(&mut self, id: &str, questions: &[Question], output: &str, cx: &mut Context<Self>) -> Div {
        let picks = picks(questions, output);
        let skipped = picks.is_empty();
        let first = questions.first().map(|q| q.question.clone()).unwrap_or_default();
        let open = self.bot_screens.chat.open.contains(id);
        let key = id.to_string();
        let summary = if picks.len() == 1 {
            picks[0].1.clone()
        } else if skipped {
            "Skipped".to_string()
        } else {
            format!("{} answers", picks.len())
        };
        let lines = picks.into_iter().map(|(q, a)| {
            div().flex().flex_col().gap(px(2.)).when(questions.len() > 1, |d| d.child(div().text_size(px(12.)).text_color(TEXT_3).child(q))).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT)
                    .child(icon("check", 13., SUCCESS_TEXT))
                    .child(a),
            )
        });
        let head = div()
            .id(SharedString::from(format!("answer-{id}")))
            .h(px(42.))
            .px(px(14.))
            .rounded(px(11.))
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_1))
            .child(super::pixels::PixelMark::Cyan.render("answered-grid", false, cx))
            .child(div().min_w_0().flex_1().truncate().text_size(px(13.)).text_color(TEXT_BODY).child(first.clone()))
            .child(div().max_w(relative(0.45)).truncate().text_size(px(12.5)).text_color(if skipped { TEXT_2 } else { SUCCESS_TEXT }).child(summary))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 13., TEXT_3))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let expanded = &mut this.bot_screens.chat.open;
                if !expanded.remove(&key) {
                    expanded.insert(key.clone());
                }
                cx.notify();
            }));
        div().w_full().rounded(px(12.)).bg(FILL_1).border_1().border_color(SEPARATOR).child(head).when(open, |d| {
            d.child(
                div()
                    .px(px(14.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .when(questions.len() == 1 || skipped, |c| c.child(self.bot_card_text(&format!("{id}-q"), &first, cx)))
                    .children(lines.collect::<Vec<_>>()),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{key_option, picks};
    use crate::inbox::question::Wizard;
    use agents::Choice;
    use agents::Question;

    fn q(text: &str, options: &[(&str, &str)], multi_select: bool) -> Question {
        let options = options.iter().map(|(l, d)| Choice { label: l.to_string(), description: d.to_string() }).collect();
        Question { question: text.into(), header: String::new(), options, multi_select }
    }

    #[test]
    fn single_choice_is_replaceable_until_continue() {
        let questions = [q("Which?", &[("One", ""), ("Two", "")], false)];
        let mut w = Wizard::new(1);
        assert!(!w.has_answer());
        w.pick(&questions, 0);
        w.pick(&questions, 1);
        assert!(!w.is_picked(0) && w.is_picked(1));
        assert_eq!(w.next(&questions).unwrap().0["Which?"], "Two");
    }

    #[test]
    fn keys_one_to_nine_pick_the_options_the_page_has() {
        assert_eq!((key_option("1", 3), key_option("3", 3), key_option("4", 3)), (Some(0), Some(2), None));
        assert_eq!((key_option("0", 9), key_option("9", 9), key_option("a", 9)), (None, Some(8), None));
    }

    #[test]
    fn paging_answers_each_question_and_the_answered_card_reads_the_picks_back() {
        let qs = [q("Which suites?", &[("Web", ""), ("iOS", ""), ("Go", "")], true), q("Where?", &[("main", ""), ("release", "")], false)];
        let mut w = Wizard::new(2);
        assert!(!w.pick(&qs, 0));
        assert!(!w.pick(&qs, 2));
        assert_eq!(w.next(&qs), None);
        assert_eq!(w.page(), 1);
        assert!(w.pick(&qs, 1), "a single pick moves on");
        let (answers, _) = w.next(&qs).unwrap();
        assert_eq!((answers["Which suites?"].as_str(), answers["Where?"].as_str()), ("Web, Go", "release"));
        let out = r#"User has answered your questions: "Which suites?"="Web, Go", "Where?"="release". You can now continue."#;
        assert_eq!(picks(&qs, out), [("Which suites?".to_string(), "Web, Go".to_string()), ("Where?".to_string(), "release".to_string())]);
    }
}

#[cfg(test)]
mod role_tests {
    use super::{BotInfo, roles};
    #[test]
    fn roles_only_use_the_bots_own_project_and_respect_its_name() {
        let mut bot = BotInfo::default();
        assert_eq!(roles(&bot, false)[0], "Sắp xếp việc hằng ngày");
        bot.project = "/repo/Zoes".into();
        assert_eq!(roles(&bot, false)[0], "Review code cho Zoes");
        assert_eq!(roles(&bot, true)[0], "Theo dõi việc cần duyệt");
        bot.name = "QA".into();
        assert_eq!(roles(&bot, true)[0], "Review code cho Zoes");
    }
}
