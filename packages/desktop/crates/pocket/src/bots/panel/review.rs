//! A settled worker's session review in its log: opened on demand, computed once from the log the desktop holds.

use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::bots::review::{Finding, Kind, Review, review};
use agents::delegations::Delegation;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use theme::{MONO, Token};
use ui::Variant;

/// The reviews the owner opened, by task, the findings whose log lines they show (task, finding index), and the
/// lessons already suggested from them.
#[derive(Default)]
pub(crate) struct Reviews {
    open: HashMap<String, Review>,
    shown: HashSet<(String, usize)>,
    suggested: HashSet<String>,
}

impl Reviews {
    /// Opens the review of `task`, read by `read`, or closes it when open.
    pub(crate) fn toggle(&mut self, task: &str, read: impl FnOnce() -> Review) {
        if self.open.remove(task).is_none() {
            self.open.insert(task.to_string(), read());
        } else {
            self.shown.retain(|(t, _)| t != task);
        }
    }

    /// Shows the log lines of `task`'s finding `i`, or hides them when shown.
    pub(crate) fn toggle_evidence(&mut self, task: &str, i: usize) {
        let key = (task.to_string(), i);
        if !self.shown.remove(&key) {
            self.shown.insert(key);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.open.clear();
        self.shown.clear();
        self.suggested.clear();
    }
}

fn tone(kind: Kind) -> Token {
    match kind {
        Kind::Failed | Kind::Repeated | Kind::Denied => FAILED_TEXT,
        Kind::Succeeded => SUCCESS_TEXT,
        Kind::Correction => WAITING_TEXT,
        Kind::Approval | Kind::NoLog => TEXT_2,
    }
}

impl Desktop {
    /// Review session / Hide review, for a settled worker.
    pub(crate) fn review_button(&self, d: &Delegation, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.bot_screens.pane.reviews.open.contains_key(&d.task_id);
        let d = d.clone();
        ui::button("log-review", Variant::Ghost, None, if open { "Hide review" } else { "Review session" }).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                let items = this.agents.timelines.get(&d.child_id).map_or(&[][..], Vec::as_slice);
                this.bot_screens.pane.reviews.toggle(&d.task_id, || review(&d, items));
                cx.notify();
            },
        ))
    }

    pub(crate) fn review_section(&self, bot: &BotInfo, d: &Delegation, cx: &mut Context<Self>) -> Option<Div> {
        let r = self.bot_screens.pane.reviews.open.get(&d.task_id)?;
        let line = |label: &'static str, text: String| {
            div().flex().gap(px(10.)).child(div().w(px(56.)).flex_none().text_color(TEXT_3).child(label)).child(div().flex_1().min_w_0().child(text))
        };
        let result = format!("{}{}", crate::bot_chat::worker_tag(d).0, if r.summary.is_empty() { String::new() } else { format!(": {}", r.summary) });
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(FILL_1)
            .text_size(px(13.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Session review"))
            .child(line("Goal", r.goal.clone()))
            .child(line("Result", result));
        for (i, f) in r.findings.iter().enumerate() {
            body = body.child(self.finding_row(bot, d, f, i, cx));
        }
        if r.recommendations.is_empty() {
            body = body.child(div().text_color(TEXT_3).child("No recommendation: nothing in the log backs one."));
        }
        for (i, rec) in r.recommendations.iter().enumerate() {
            let mut row = div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(rec.text.clone()));
            if let Some(lesson) = &rec.lesson {
                if self.bot_screens.pane.reviews.suggested.contains(&lesson.from) {
                    row = row.child(div().flex_none().text_size(px(12.)).text_color(TEXT_3).child("Suggested: see Memory"));
                } else {
                    let (bot, lesson) = (bot.id.clone(), lesson.clone());
                    row = row.child(ui::button(("log-lesson", i), Variant::Secondary, None, "Suggest as lesson").on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            _ = this.outbox.local.bot_memory_suggest(&bot, &lesson.text, &lesson.quote, "");
                            this.bot_screens.pane.reviews.suggested.insert(lesson.from.clone());
                            cx.notify();
                        },
                    )));
                }
            }
            body = body.child(row);
        }
        Some(body)
    }

    fn finding_row(&self, bot: &BotInfo, d: &Delegation, f: &Finding, i: usize, cx: &mut Context<Self>) -> Div {
        let mut head = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(tone(f.kind)).child(f.kind.label()));
        if f.observed {
            head = head.child(div().text_color(TEXT_4).child("Observed"));
        }
        let shown = self.bot_screens.pane.reviews.shown.contains(&(d.task_id.clone(), i));
        if !f.evidence.is_empty() {
            let task = d.task_id.clone();
            head = head.child(div().flex_1()).child(ui::link(("log-evidence", i), if shown { "Hide log" } else { "Show log" }).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.bot_screens.pane.reviews.toggle_evidence(&task, i);
                    cx.notify();
                },
            )));
        }
        if !f.item_ids.is_empty() {
            head = head.child(ui::link(("log-finding", i), "Open thread").on_click(self.open_thread_action(bot, d, cx)));
        }
        let row = div().flex().flex_col().gap(px(2.)).child(head).child(div().text_color(TEXT_2).child(f.text.clone()));
        if !shown {
            return row;
        }
        row.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(8.))
                .rounded(px(8.))
                .bg(FILL_2)
                .font_family(MONO)
                .text_size(px(12.))
                .text_color(TEXT_2)
                .children(f.evidence.iter().map(|line| div().child(line.clone()))),
        )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: with it, `#[test]` here hit the recursion limit.
    use super::Reviews;
    use agents::bots::review::Review;

    fn read(goal: &str) -> Review {
        Review { goal: goal.into(), status: "completed".into(), summary: String::new(), findings: vec![], recommendations: vec![] }
    }

    #[test]
    fn a_review_is_read_when_opened_and_dropped_when_closed() {
        let mut reviews = Reviews::default();
        let mut reads = 0;
        reviews.toggle("t1", || {
            reads += 1;
            read("first")
        });
        assert_eq!(reviews.open["t1"].goal, "first");
        reviews.toggle("t1", || unreachable!("closing reads nothing"));
        assert!(reviews.open.is_empty());
        reviews.toggle("t1", || {
            reads += 1;
            read("second")
        });
        assert_eq!((reads, reviews.open["t1"].goal.as_str()), (2, "second"));
    }

    #[test]
    fn clearing_forgets_every_review_and_suggestion() {
        let mut reviews = Reviews::default();
        reviews.toggle("t1", || read("a"));
        reviews.toggle_evidence("t1", 0);
        reviews.suggested.insert("u1".into());
        reviews.clear();
        assert!(reviews.open.is_empty() && reviews.shown.is_empty() && reviews.suggested.is_empty());
    }

    #[test]
    fn a_findings_log_lines_show_until_toggled_again_or_its_review_closes() {
        let mut reviews = Reviews::default();
        reviews.toggle("t1", || read("a"));
        reviews.toggle_evidence("t1", 1);
        reviews.toggle_evidence("t2", 0);
        assert!(reviews.shown.contains(&("t1".into(), 1)));
        reviews.toggle_evidence("t1", 1);
        assert!(!reviews.shown.contains(&("t1".into(), 1)));
        reviews.toggle_evidence("t1", 1);
        reviews.toggle("t1", || unreachable!());
        assert_eq!(reviews.shown.len(), 1, "closing t1's review hides only its lines");
    }
}
