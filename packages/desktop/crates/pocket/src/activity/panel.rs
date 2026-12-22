use super::logic::{Col, Item, PREVIEW_WIDTH, Quick, quick};
use super::row::{agent_short, badge, item_glyph, sm_button};
use super::side::{Drawer, Extra, FILES_SHOWN};
use super::{Activity, ActivityEvent};
use crate::git_ui::pull_request::glyph_slot;
use crate::git_ui::pull_requests::{detail, glyph as pr_glyph, tone};
use crate::util::{ago, first_line, now_ms};
use agents::Recap;
use git::github::{Check, Outcome, Pr};
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use theme::*;

fn tool_line(name: &str, verb: &'static str, what: String) -> Div {
    div().flex().items_center().gap(px(8.)).text_color(TEXT_2).child(icon(name, 14., TEXT_2)).child(verb).child(div().text_color(TEXT_BODY).child(what))
}

fn files(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

/// Failed checks first, then running, passed and skipped, as GitHub orders them.
fn by_urgency(runs: &[Check]) -> Vec<&Check> {
    let mut sorted: Vec<&Check> = runs.iter().collect();
    sorted.sort_by_key(|c| match c.outcome {
        Outcome::Failed => 0,
        Outcome::Pending => 1,
        Outcome::Passed => 2,
        Outcome::Skipped => 3,
    });
    sorted
}

/// A box with a heading over its rows.
fn titled_box(head: Div) -> Div {
    div().rounded(px(12.)).border_1().border_color(SEPARATOR).overflow_hidden().flex().flex_col().child(
        head.h(px(36.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_2)
            .border_b_1()
            .border_color(SEPARATOR),
    )
}

/// The outlined box a call to act sits in.
fn act_box() -> Div {
    div().p(px(12.)).rounded(px(12.)).border_1().border_color(SEPARATOR_STRONG).flex().gap(px(8.))
}

/// A 32px button, as the preview's calls to act use.
fn button(b: Stateful<Div>) -> Stateful<Div> {
    b.h(px(32.)).px(px(12.)).rounded(px(16.)).text_size(px(13.))
}

impl Activity {
    /// The preview's head: status, title, where it runs, and the way into it.
    fn activity_panel_head(&self, item: &Item, extra: &Extra, cx: &mut Context<Self>) -> Div {
        let chip = div()
            .h(px(20.))
            .pl(px(6.))
            .pr(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded(px(10.))
            .bg(FILL_2)
            .text_size(px(11.5))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_BODY)
            .child(item_glyph(item, 12.))
            .child(item.label());
        let go = item.id.clone();
        let open = ui::button("activity-open-session", ui::Variant::Secondary, None, "Open session")
            .child(ui::kbd("↵"))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ActivityEvent::Open(go.clone()))));
        let close =
            ui::glyph_frame("activity-panel-close", 32., 32., 16.).child(icon("x", 14., TEXT_2)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.previewed = None;
                cx.notify();
            }));
        let top = div().flex().items_center().gap(px(8.)).child(chip).child(div().flex_1()).child(open).child(close);
        let title = div().mt(px(4.)).text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(item.title.clone());
        let branch = (!item.branch.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(icon("branch", 12., TEXT_2))
                .child(div().font_family(MONO).text_size(px(11.5)).child(item.branch.clone()))
        });
        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(12.))
            .gap_y(px(4.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(TEXT_2)
            .child(div().flex().items_center().gap(px(6.)).child(badge(&extra.mark)).child(item.project_name.clone()))
            .child(ui::agent_label(&item.provider, agent_short(&item.provider)))
            .child(ago(item.at, now_ms()))
            .children(branch);
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(12.))
            .pr(px(12.))
            .pb(px(14.))
            .pl(px(20.))
            .border_b_1()
            .border_color(HAIRLINE)
            .child(top)
            .child(title)
            .child(meta)
    }

    /// What the preview asks of you: the permission, the question, the failed turn, or a PR for its changes.
    fn activity_call(&self, item: &Item, extra: &Extra, cx: &mut Context<Self>) -> Option<Div> {
        let id = item.id.clone();
        if item.failed() {
            let dismiss = {
                let id = id.clone();
                button(sm_button("activity-panel-dismiss".into(), None, "Dismiss", false))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ActivityEvent::Seen(id.clone()))))
            };
            let retry = extra.retry.then(|| {
                button(sm_button("activity-panel-retry".into(), None, "Retry", true))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ActivityEvent::Retry(id.clone()))))
            });
            return Some(
                act_box()
                    .items_center()
                    .child(item_glyph(item, 14.))
                    .child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(FAILED_TEXT).child("Turn failed"))
                    .child(div().min_w_0().truncate().font_family(MONO).text_size(px(11.5)).text_color(TEXT_2).child(item.note.clone()))
                    .child(div().flex_1())
                    .child(dismiss)
                    .children(retry),
            );
        }
        if item.col() == Col::NeedsYou {
            let p = extra.ask.as_ref()?;
            let questions = p.questions();
            let line = |lead: Div| div().flex().items_center().gap(px(8.)).text_color(TEXT).child(item_glyph(item, 14.)).child(lead);
            let row = || div().flex().flex_wrap().justify_end().gap(px(6.));
            let (ask, answers) = match questions.as_slice() {
                [] => {
                    let (verb, what) = p.parts();
                    let lead = div()
                        .flex()
                        .gap(px(4.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(p.tool_name.clone()))
                        .child(div().text_color(TEXT_BODY).child(i18n::t(&verb.replacen("Wants", "wants", 1)).to_string()));
                    let code = div()
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(MD_CODE_BG)
                        .border_1()
                        .border_color(MD_CODE_BORDER)
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .line_height(px(16.))
                        .text_color(TEXT)
                        .child(what);
                    let answers = (!self.side.observe_only).then(|| row().children(self.activity_answers(&id, &p.request_id, cx).into_iter().map(button)));
                    (div().flex().flex_col().gap(px(10.)).child(line(lead)).child(code), answers)
                }
                [q] if !q.multi_select && !q.options.is_empty() && !self.side.observe_only => {
                    let options = q.options.iter().enumerate().map(|(i, o)| {
                        let (request, question, label) = (p.request_id.clone(), q.question.clone(), o.label.clone());
                        button(sm_button(format!("activity-option-{id}-{i}").into(), None, o.label.clone(), i == 0)).on_click(cx.listener(
                            move |_, _: &ClickEvent, _, cx| {
                                cx.emit(ActivityEvent::AnswerQuestion { request: request.clone(), question: question.clone(), label: label.clone() });
                            },
                        ))
                    });
                    (line(div().child(q.question.clone())), Some(row().children(options)))
                }
                [q, ..] => (line(div().child(q.question.clone())), None),
            };
            let answers = answers.unwrap_or_else(|| div().text_size(px(12.)).text_color(TEXT_2).child("Answer it in the session."));
            return Some(act_box().flex_col().gap(px(10.)).child(ask).child(answers));
        }
        (quick(item.col(), &item.branch, extra.diff.is_some(), extra.pr.is_some()) == Some(Quick::CreatePr)).then(|| {
            let create = button(sm_button("activity-panel-pr".into(), Some("pull-request"), "Create PR", false))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ActivityEvent::CreatePr(id.clone()))));
            act_box().items_center().child(div().text_color(TEXT_BODY).child("Changes aren’t in a PR yet.")).child(div().flex_1()).child(create)
        })
    }

    /// The last turn: the prompt, what it read and edited, and the last thing it said.
    fn activity_log(&self, item: &Item, r: &Recap, diff: Option<(usize, usize)>) -> Vec<Div> {
        let asked = (!r.asked.is_empty()).then(|| {
            div()
                .flex()
                .justify_end()
                .child(div().max_w(relative(0.8)).px(px(12.)).py(px(8.)).rounded(px(16.)).bg(BUBBLE).text_color(TEXT).child(first_line(&r.asked)))
        });
        let read = (r.read > 0).then(|| tool_line("file", "Read", files(r.read)));
        let diff = diff.filter(|&(a, d)| a + d > 0);
        let edited = (r.edited > 0).then(|| tool_line("pencil", "Edited", files(r.edited)).children(diff.map(|(a, d)| ui::meta_diff(a, d, 11.5))));
        let steps = (read.is_some() || edited.is_some())
            .then(|| div().flex().flex_col().gap(px(8.)).pl(px(12.)).border_l_2().border_color(RAIL).children(read).children(edited));
        let last = if item.col() == Col::Working && !item.note.is_empty() {
            Some(div().flex().items_center().gap(px(8.)).text_color(WORKING).child(item_glyph(item, 14.)).child(item.note.clone()))
        } else {
            (!r.said.is_empty()).then(|| div().text_color(TEXT_BODY).child(first_line(&r.said)))
        };
        [asked, steps, last].into_iter().flatten().collect()
    }

    /// The worktree's uncommitted files, a few of them.
    fn activity_files(&self, files: Option<&Vec<(String, usize, usize)>>, diff: Option<(usize, usize)>) -> Option<Div> {
        let files = files?;
        let (added, removed) = diff?;
        let rows = files.iter().take(FILES_SHOWN).map(|(path, added, removed)| {
            div()
                .h(px(32.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .border_b_1()
                .border_color(HAIRLINE)
                .font_family(MONO)
                .text_size(px(11.5))
                .line_height(px(16.))
                .text_color(TEXT_BODY)
                .child(div().flex_1().min_w_0().truncate().child(path.clone()))
                .child(ui::meta_diff(*added, *removed, 11.5))
        });
        Some(titled_box(div().child("Changes").child(div().flex_1()).child(ui::meta_diff(added, removed, 11.5))).children(rows))
    }

    /// The PR with each of its checks, as GitHub lists them; a check opens its log.
    fn activity_pr(&self, item: &Item, pr: Option<&Pr>, cx: &mut Context<Self>) -> Option<Div> {
        let pr = pr?;
        let (name, color) = pr_glyph(pr);
        let (id, url) = (item.id.clone(), pr.url.clone());
        let open = ui::icon_button_sized("activity-pr-open", "external", 22., TEXT_3)
            .tooltip(|window, cx| Tooltip::new("Open on GitHub").build(window, cx))
            .my(px(-4.))
            .mr(px(-6.))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ActivityEvent::OpenPr { id: id.clone(), url: url.clone() })));
        let summary = div().ml_auto().flex_none().font_weight(FontWeight::NORMAL).text_color(tone(pr)).child(detail(pr));
        let head =
            div().child(icon(name, 13., color)).child(div().min_w_0().truncate().child(format!("Pull request #{}", pr.number))).child(summary).child(open);
        let rows = by_urgency(&pr.runs).into_iter().enumerate().map(|(i, check)| {
            let glyph = match check.outcome {
                Outcome::Passed => ui::seal(14.).into_any_element(),
                Outcome::Failed => icon("x", 13., FAILED).into_any_element(),
                Outcome::Pending => spinner(("activity-check", i), 12., WAITING).into_any_element(),
                Outcome::Skipped => icon("run-skipped", 13., TEXT_4).into_any_element(),
            };
            let row = div()
                .id(("activity-check", i))
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(TEXT_2)
                .border_t(px(0.5))
                .border_color(SEPARATOR)
                .child(glyph_slot(glyph))
                .child(div().flex_1().min_w_0().truncate().child(check.name.clone()));
            if check.url.is_empty() {
                return row;
            }
            let (id, log) = (item.id.clone(), check.url.clone());
            row.cursor_pointer()
                .hover(|s| s.bg(FILL_2))
                .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_4).child("Details"))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ActivityEvent::OpenPr { id: id.clone(), url: log.clone() })))
        });
        Some(titled_box(head).children(rows))
    }

    pub(super) fn activity_panel(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let id = self.previewed.clone()?;
        let item = self.grouped.item(&id)?;
        let extra = self.side.extras.get(&id)?;
        let Drawer { recap, files, pr } = self.side.drawer.as_ref()?;
        let body = div()
            .id("activity-panel-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(px(16.))
            .pr(px(16.))
            .pb(px(8.))
            .pl(px(20.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .text_size(px(13.))
            .line_height(px(19.))
            .children(self.activity_call(item, extra, cx))
            .children(self.activity_log(item, recap, extra.diff))
            .children(self.activity_files(files.as_ref(), extra.diff))
            .children(self.activity_pr(item, pr.as_ref(), cx));
        let send = ui::button("activity-reply-send", ui::Variant::Ghost, Some("arrow-up"), div())
            .w(px(32.))
            .px_0()
            .justify_center()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.send_reply(window, cx)));
        let reply = div()
            .flex_none()
            .mt(px(8.))
            .mx(px(16.))
            .mb(px(16.))
            .h(px(44.))
            .pl(px(16.))
            .pr(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(22.))
            .bg(POPOVER)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(SHADOW, 4., 12.)])
            .child(div().flex_1().min_w_0().text_size(px(13.)).child(Input::new(&self.reply).appearance(false).p_0()))
            .child(send);
        Some(
            div()
                .id("activity-panel")
                .w(px(PREVIEW_WIDTH))
                .flex_none()
                .h_full()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(SEPARATOR)
                .bg(SURFACE_SUNKEN)
                .occlude()
                .child(self.activity_panel_head(item, extra, cx))
                .child(body)
                .child(reply),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::by_urgency;
    use git::github::{Check, Outcome};

    #[test]
    fn failed_checks_come_first_then_running_passed_and_skipped() {
        let check = |name: &str, outcome| Check { name: name.into(), outcome, url: String::new() };
        let runs = [
            check("lint", Outcome::Passed),
            check("docs", Outcome::Skipped),
            check("test", Outcome::Failed),
            check("build", Outcome::Pending),
            check("go", Outcome::Passed),
        ];
        let names: Vec<&str> = by_urgency(&runs).iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["test", "build", "lint", "go", "docs"]);
    }
}
