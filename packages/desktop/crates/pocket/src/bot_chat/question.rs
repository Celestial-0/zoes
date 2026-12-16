//! The bot's questions in its chat. Options get number chips and keys 1–9 once the card has focus; two plain options
//! are just two buttons; a pick-several question has checkboxes and Done; several questions page with Back and Next.
//! ✕ skips it, and once answered the card shows each pick.

use super::cards::{actions, shell, small};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use crate::inbox::question::Wizard;
use agents::Question;
use agents::bots::BotInfo;
use agents::bots::thread::Kind;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use theme::icon;
use ui::Variant;

/// A single question with two options and nothing more to say about them reads as two buttons.
pub(crate) fn two_buttons(questions: &[Question]) -> bool {
    matches!(questions, [q] if !q.multi_select && q.options.len() == 2 && q.options.iter().all(|o| o.description.trim().is_empty()))
}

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

impl Desktop {
    fn bot_wizard(&mut self, request: &str, questions: usize) -> &mut Wizard {
        self.bot_screens.chat.wizards.entry(request.to_string()).or_insert_with(|| Wizard::new(questions))
    }

    /// Picks `option` on the open page, and sends the answers once the last page is picked or done.
    fn bot_pick(&mut self, request: &str, questions: &[Question], option: usize, cx: &mut Context<Self>) {
        if self.bot_wizard(request, questions.len()).pick(questions, option) {
            self.bot_next_page(request, questions, cx);
        }
        cx.notify();
    }

    fn bot_next_page(&mut self, request: &str, questions: &[Question], cx: &mut Context<Self>) {
        if let Some((answers, _)) = self.bot_wizard(request, questions.len()).next(questions) {
            self.bot_answer(request, &answers, cx);
        }
        cx.notify();
    }

    fn bot_answer(&mut self, request: &str, answers: &HashMap<String, String>, cx: &mut Context<Self>) {
        if self.bot_screens.chat.answered.insert(request.to_string()) {
            self.outbox.answer(request, answers);
        }
        cx.notify();
    }

    /// Takes words typed into the composer as the answer to the open page of the bot's pending question; true when
    /// there was one to answer.
    pub(super) fn bot_type_answer(&mut self, agent: &str, text: &str, cx: &mut Context<Self>) -> bool {
        let answered = &self.bot_screens.chat.answered;
        let Some(request) = self
            .agents
            .pending
            .iter()
            .find(|p| p.agent_id == agent && p.tool_name == "AskUserQuestion" && !answered.contains(&p.request_id))
            .map(|p| p.request_id.clone())
        else {
            return false;
        };
        let Some(questions) = self.bot_screens.chat.entries.iter().rev().find_map(|e| match &e.kind {
            Kind::Question { questions, open: true, .. } => Some(questions.clone()),
            _ => None,
        }) else {
            return false;
        };
        let wizard = self.bot_wizard(&request, questions.len());
        wizard.type_answer(text.to_string());
        if let Some((answers, _)) = wizard.next(&questions) {
            self.bot_answer(&request, &answers, cx);
        }
        true
    }

    fn bot_skip(&mut self, request: &str, cx: &mut Context<Self>) {
        if self.bot_screens.chat.answered.insert(request.to_string()) {
            self.outbox.resolve(request, agents::Decision::Deny);
        }
        cx.notify();
    }

    pub(super) fn bot_question(&mut self, bot: &BotInfo, id: &str, questions: &[Question], output: &str, open: bool, cx: &mut Context<Self>) -> AnyElement {
        let home = self.live_chat(bot);
        // pocketd's pending ask doesn't name its timeline item, so only the newest open question binds to it.
        let open = open && self.bot_screens.chat.entries.iter().rev().find(|e| matches!(e.kind, Kind::Question { open: true, .. })).is_some_and(|e| e.id == id);
        let request = self
            .agents
            .pending
            .iter()
            .find(|p| Some(&p.agent_id) == home.as_ref() && p.tool_name == "AskUserQuestion")
            .map(|p| p.request_id.clone())
            .filter(|r| open && !self.bot_screens.chat.answered.contains(r));
        let Some(request) = request else { return self.bot_question_answered(id, questions, output, cx).into_any_element() };
        let page = self.bot_wizard(&request, questions.len()).page();
        let Some(q) = questions.get(page).cloned() else { return div().into_any_element() };
        let all: std::rc::Rc<[Question]> = questions.into();
        let skip = {
            let request = request.clone();
            ui::icon_button_sized(SharedString::from(format!("{id}-skip")), "x", 13., TEXT_3)
                .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new("Skip").build(w, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_skip(&request, cx)))
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(super::pixels::PixelMark::Cyan.render(SharedString::from(format!("question-grid-{id}")), true, cx))
            .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(TEXT_2).child(format!("{} asks", bot.name)))
            .child(skip);
        let text = self.bot_card_text(&format!("{id}-q{page}"), &q.question, cx);
        let card = shell().bg(SURFACE_SOLID).child(head).child(text);
        let card = if two_buttons(&all) {
            let buttons = q.options.iter().enumerate().map(|(i, o)| {
                let (request, all) = (request.clone(), all.clone());
                small(format!("{id}-opt-{i}"), if i == 0 { Variant::Primary } else { Variant::Secondary }, None, o.label.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_pick(&request, &all, i, cx)))
            });
            card.child(actions().children(buttons.collect::<Vec<_>>()))
        } else {
            let w = self.bot_wizard(&request, all.len());
            let picked: Vec<bool> = (0..q.options.len()).map(|i| w.is_picked(i)).collect();
            let has_pick = w.has_answer();
            let rows = q.options.iter().enumerate().map(|(i, o)| {
                let (request, all) = (request.clone(), all.clone());
                let lead = if q.multi_select { check(picked[i]) } else { ui::kbd(&(i + 1).to_string()) };
                div()
                    .id(SharedString::from(format!("{id}-opt-{page}-{i}")))
                    .px(px(10.))
                    .min_h(px(40.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(picked[i], |r| r.bg(SELECTION))
                    .hover(|s| s.bg(FILL_2))
                    .child(lead)
                    .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(o.label.clone()))
                    .when(!o.description.trim().is_empty(), |r| {
                        r.child(div().min_w_0().truncate().text_size(px(12.5)).text_color(TEXT_3).child(o.description.clone()))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_pick(&request, &all, i, cx)))
            });
            let n = all.len();
            let paged = n > 1;
            let foot = (paged || q.multi_select).then(|| {
                let last = page + 1 >= n;
                let back = paged.then(|| {
                    let request = request.clone();
                    small(format!("{id}-back"), Variant::Ghost, None, "Back").when(page == 0, |b| b.opacity(0.4)).when(page > 0, |b| {
                        b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(w) = this.bot_screens.chat.wizards.get_mut(&request) {
                                w.back();
                            }
                            cx.notify();
                        }))
                    })
                });
                let (request, all) = (request.clone(), all.clone());
                let next = small(format!("{id}-next"), Variant::Primary, None, if last { "Done" } else { "Next" })
                    .when(!has_pick, |b| b.opacity(0.4))
                    .when(has_pick, |b| b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_next_page(&request, &all, cx))));
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(paged, |f| f.child(div().text_size(px(12.)).text_color(TEXT_3).child(format!("Question {} of {}", page + 1, n))))
                    .child(div().flex_1())
                    .children(back)
                    .child(next)
            });
            card.child(div().flex().flex_col().gap(px(2.)).children(rows)).children(foot)
        };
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

    fn bot_question_answered(&mut self, id: &str, questions: &[Question], output: &str, cx: &mut Context<Self>) -> Div {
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
    use super::{key_option, picks, two_buttons};
    use crate::inbox::question::Wizard;
    use agents::Choice;
    use agents::Question;

    fn q(text: &str, options: &[(&str, &str)], multi_select: bool) -> Question {
        let options = options.iter().map(|(l, d)| Choice { label: l.to_string(), description: d.to_string() }).collect();
        Question { question: text.into(), header: String::new(), options, multi_select }
    }

    #[test]
    fn only_one_plain_question_with_two_options_reads_as_two_buttons() {
        assert!(two_buttons(&[q("Merge now?", &[("Merge", ""), ("Not yet", "")], false)]));
        assert!(!two_buttons(&[q("Where?", &[("main", "next release"), ("release", "")], false)]));
        assert!(!two_buttons(&[q("Which?", &[("a", ""), ("b", "")], true)]));
        assert!(!two_buttons(&[q("A?", &[("a", ""), ("b", "")], false), q("B?", &[("x", "")], false)]));
        assert!(!two_buttons(&[q("Where?", &[("a", ""), ("b", ""), ("c", "")], false)]));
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
