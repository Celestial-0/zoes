use super::proof::{problem_line, proof_status};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::git_ui::diff;
use crate::syntax::Spans;
use agents::bots::{BotInfo, ProofFile};
use git::{Kind, Line};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::icon;
use ui::Variant;

struct File {
    info: ProofFile,
    lines: Vec<Line>,
    colors: Vec<Spans>,
    paired: Vec<(Option<usize>, Option<usize>)>,
    folded: bool,
    incomplete: bool,
}

impl File {
    fn parse(info: ProofFile) -> Self {
        let lines = git::parse(&info.patch);
        let incomplete =
            lines.iter().filter(|l| l.kind == Kind::Add).count() != info.additions || lines.iter().filter(|l| l.kind == Kind::Del).count() != info.deletions;
        let paired = git::split(&lines);
        // Patches have gaps. Parse only the lines supplied, without allocating up to a remote line number.
        let mut local = lines.clone();
        let (mut old, mut new) = (String::new(), String::new());
        for (i, l) in local.iter_mut().enumerate() {
            if l.old.is_some() {
                l.old = Some(i + 1);
                old.push_str(&l.text)
            }
            if l.new.is_some() {
                l.new = Some(i + 1);
                new.push_str(&l.text)
            }
            old.push('\n');
            new.push('\n');
        }
        let (before, after) = diff::syntax(&info.filename, &old, &new);
        let colors = diff::highlights(&local, &before, &after);
        Self { info, lines, colors, paired, folded: false, incomplete }
    }
}

#[derive(Clone, Copy)]
enum Row {
    Header,
    Line(usize),
    Missing,
}

pub(crate) struct Review {
    task: String,
    pub(crate) from_thread: bool,
    files: Vec<File>,
    rows: Vec<(usize, Row)>,
    split: bool,
    list: ListState,
    loaded: bool,
}

impl Review {
    fn layout(&mut self) {
        self.rows.clear();
        for (i, f) in self.files.iter().enumerate() {
            self.rows.push((i, Row::Header));
            if f.folded {
                continue;
            }
            let count = if self.split { f.paired.len() } else { f.lines.len() };
            self.rows.extend((0..count).map(|n| (i, Row::Line(n))));
            if f.incomplete || count == 0 {
                self.rows.push((i, Row::Missing))
            }
        }
        self.list.reset(self.rows.len());
    }
}

fn stats(a: usize, d: usize) -> Div {
    div()
        .flex()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(div().text_color(SUCCESS_TEXT).child(format!("+{a}")))
        .child(div().text_color(FAILED_TEXT).child(format!("−{d}")))
}

fn tool(id: &'static str, label: &'static str) -> Stateful<Div> {
    ui::button(id, Variant::Ghost, None, label).rounded_full().h(px(30.)).px(px(10.)).text_size(px(13.))
}

impl Desktop {
    pub(super) fn open_review(&mut self, task: &str, from_thread: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        self.bot_screens.threads.review = Some(Review {
            task: task.into(),
            from_thread,
            files: vec![],
            rows: vec![],
            split: false,
            list: ListState::new(0, ListAlignment::Top, px(450.)),
            loaded: false,
        });
        self.bot_proof_ask(&bot.id, task);
        window.focus(&self.root, cx);
        cx.notify();
    }

    pub(super) fn load_review(&mut self, task: &str, cx: &mut Context<Self>) {
        let Some(p) = self.proof_for(task) else { return };
        let Some(review) = self.bot_screens.threads.review.as_mut().filter(|r| r.task == task) else { return };
        review.loaded = false;
        let files = p.patches.clone();
        let job = cx.background_spawn(async move { files.into_iter().map(File::parse).collect() });
        cx.spawn(async move |this, cx| {
            let files = job.await;
            this.update(cx, |this, cx| {
                if this.proof_for(&p.task_id).is_some_and(|now| now.id == p.id)
                    && let Some(r) = &mut this.bot_screens.threads.review
                    && r.task == p.task_id
                {
                    r.files = files;
                    r.loaded = true;
                    r.layout();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn change_review(&mut self, update: impl FnOnce(&mut Review), cx: &mut Context<Self>) {
        if let Some(r) = &mut self.bot_screens.threads.review {
            update(r);
            r.layout();
            cx.notify()
        }
    }

    fn review_row(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let Some(r) = &self.bot_screens.threads.review else { return div() };
        let Some(&(index, row)) = r.rows.get(i) else { return div() };
        let f = &r.files[index];
        let file = &f.info;
        let last = r.rows.get(i + 1).is_none_or(|(next, _)| *next != index);
        let mut base = div().bg(CARD).overflow_hidden().when(last, |v| v.rounded_b(px(14.)).pb(px(5.)));
        match row {
            Row::Header => {
                let label = if file.previous_filename.is_empty() { file.filename.clone() } else { format!("{} → {}", file.previous_filename, file.filename) };
                base = base.rounded_t(px(14.)).child(
                    div()
                        .id(("review-file", index))
                        .flex()
                        .h(px(44.))
                        .px(px(14.))
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .cursor_pointer()
                        .hover(|s| s.bg(FILL_1))
                        .child(icon(if f.folded { "chevron-right" } else { "chevron-down" }, 14., TEXT_2))
                        .child(icon("file", 15., TEXT_2))
                        .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(label))
                        .child(stats(file.additions, file.deletions))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.change_review(
                                |r| {
                                    let f = &mut r.files[index];
                                    f.folded = !f.folded
                                },
                                cx,
                            )
                        })),
                );
            }
            Row::Line(n) => {
                let (left, right) = if r.split { f.paired[n] } else { (Some(n), None) };
                let Some(line) = left.or(right) else { return div() };
                let cell = |i: Option<usize>, right: bool| {
                    let cell = div().flex_1().min_w_0().overflow_hidden();
                    let Some(i) = i else { return cell };
                    let l = &f.lines[i];
                    let nums = if r.split { vec![if right { l.new } else { l.old }] } else { vec![l.old, l.new] };
                    cell.child(diff::code(l, f.colors.get(i), nums, false))
                };
                base = base.font_family(theme::code_font()).text_size(px(12.5)).line_height(px(20.)).child(if f.lines[line].kind == Kind::Hunk {
                    diff::hunk(&f.lines, line)
                } else {
                    div().flex().child(cell(left, false)).when(r.split, |v| v.child(cell(right, true)))
                });
            }
            Row::Missing => {
                let text = if f.incomplete {
                    "Patch incomplete · Open PR to see the full file"
                } else if file.status == "renamed" {
                    "Renamed without text changes"
                } else {
                    "Binary file or no text patch"
                };
                base = base.child(div().px(px(16.)).pb(px(10.)).text_size(px(13.)).text_color(TEXT_2).child(text));
            }
        }
        div().pb(px(if last { 14. } else { 0. })).child(base)
    }

    pub(crate) fn review_panel(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let Some(r) = &self.bot_screens.threads.review else { return div() };
        let task = &r.task;
        let close = ui::icon_button_sized("review-close", "x", 32., TEXT_2).rounded_full().bg(FILL_2).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.bot_screens.threads.review = None;
            cx.notify()
        }));
        let mut panel = div().flex_1().min_w_0().min_h_0().flex().flex_col().text_color(TEXT).text_size(px(13.));
        let proof = self.proof_for(task);
        let pr = proof.as_ref().and_then(|p| p.pr.as_ref());
        let mut head = div().flex().items_center().gap(px(8.)).text_color(TEXT_2).child(icon("pull-request", 15., TEXT_2)).child("Review changes");
        if let (Some(pr), Some(snapshot)) = (pr, &proof) {
            let url = pr.url.clone();
            head = head
                .child(format!("· #{} · {}", pr.number, snapshot.commit.chars().take(8).collect::<String>()))
                .child(ui::icon_button_sized("review-external", "external", 24., TEXT_2).on_click(move |_, _, cx| cx.open_url(&url)));
        }
        let title = pr.map(|v| v.title.clone()).unwrap_or_default();
        panel = panel.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .px(px(20.))
                .pt(px(18.))
                .pb(px(14.))
                .child(
                    div().flex_1().min_w_0().child(head).child(div().mt(px(4.)).truncate().font_weight(FontWeight::SEMIBOLD).text_size(px(20.)).child(title)),
                )
                .children(proof.as_ref().map(|_| self.refresh_proof(bot, task, "review", cx)))
                .child(close),
        );
        let notice = |text: &str| div().p(px(20.)).text_color(TEXT_2).child(text.to_string());
        let Some(p) = proof else { return panel.child(notice("Checking pull request…")) };
        if p.merged {
            return panel.child(notice("Merged · Saved in Library"));
        }
        if !p.problem.is_empty() {
            return panel.child(notice(problem_line(&p.problem)));
        }
        if !r.loaded {
            return panel.child(notice("Loading changes…"));
        }
        if r.files.is_empty() {
            return panel.child(notice("No patch available. Open the pull request on GitHub."));
        }
        let all = r.files.iter().all(|f| f.folded);
        let fold = ui::icon_button_sized("review-fold", if all { "chevron-right" } else { "chevron-down" }, 28., TEXT_2).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                this.change_review(
                    |r| {
                        for f in &mut r.files {
                            f.folded = !all
                        }
                    },
                    cx,
                )
            },
        ));
        let segment = |split| {
            tool(if split { "review-split" } else { "review-unified" }, if split { "Split" } else { "Unified" })
                .h(px(26.))
                .rounded(px(7.))
                .when(split == r.split, |v| v.bg(FILL_3))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change_review(|r| r.split = split, cx)))
        };
        let total = stats(r.files.iter().map(|f| f.info.additions).sum(), r.files.iter().map(|f| f.info.deletions).sum());
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(7.))
            .px(px(16.))
            .pb(px(11.))
            .child(fold)
            .child(crate::util::plural(r.files.len(), "file", "files"))
            .child(total)
            .child(div().flex_1())
            .child(div().flex().p(px(3.)).rounded(px(9.)).bg(FILL_1).child(segment(false)).child(segment(true)));
        let rows = list(r.list.clone(), cx.processor(|this: &mut Desktop, i, _, cx| this.review_row(i, cx).into_any_element())).flex_1().min_h_0();
        let mut footer = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(8.))
            .items_center()
            .px(px(20.))
            .py(px(14.))
            .border_t_1()
            .border_color(SEPARATOR)
            .child(proof_status(&p))
            .child(div().flex_1());
        if bot.host.is_empty() {
            let task = task.clone();
            footer = footer
                .child(
                    tool("request-changes", "Request changes")
                        .bg(FILL_2)
                        .h(px(32.))
                        .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.start_feedback(&task, w, cx))),
                )
                .child(self.merge_button(&p, "review", cx))
        }
        panel.child(bar).child(div().px(px(20.)).flex_1().min_h_0().flex().flex_col().child(rows)).child(footer)
    }
}

pub(super) struct Feedback {
    task: String,
    input: Entity<TextareaState>,
    _changes: Subscription,
    pub(super) sending: Option<String>,
}

impl Desktop {
    fn start_feedback(&mut self, task: &str, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.bot_screens.chat.proofs.feedback;
        if state.as_ref().is_some_and(|f| f.sending.is_some()) {
            return;
        }
        if state.as_ref().is_none_or(|f| f.task != task) {
            let input = cx.new(|cx| TextareaState::new(window, cx).placeholder("Add a regression test for two separate carts.").auto_grow(4, 6));
            let changes = cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify());
            *state = Some(Feedback { task: task.into(), input, _changes: changes, sending: None });
        }
        let Some(f) = state else { return };
        let input = f.input.clone();
        self.open(Overlay::BotFeedback, window, cx);
        input.update(cx, |s, cx| s.focus(window, cx));
    }

    fn send_feedback(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.bot_screens.chat.proofs.feedback else { return };
        let text = f.input.read(cx).value();
        if f.sending.is_some() || text.trim().is_empty() {
            return;
        }
        let Some(p) = self.proof_for(&f.task) else { return };
        let Some(pr) = &p.pr else { return };
        let Some(bot) = self.shown_bot().filter(|b| b.id == p.bot_id) else { return };
        let Some(d) = self
            .thread_list(&bot)
            .into_iter()
            .find(|d| d.task_id == p.task_id && d.phase().settled() && d.pr.as_ref().is_some_and(|r| r.repo == pr.repo && r.number == pr.number))
        else {
            return self.fail("Reopen the latest worker thread to request changes", cx);
        };
        if self.agents.get(&d.child_id).is_none() {
            return self.fail("This worker is unavailable. Reopen the thread to continue.", cx);
        }
        let prompt = format!(
            "Please update the existing PR {}#{} on branch {} (reviewed commit {}). Do not create another PR or merge. Rerun the relevant checks.\n\n{}",
            pr.repo,
            pr.number,
            pr.head,
            p.commit,
            text.trim()
        );
        let request = self.outbox.local.prompt(&d.child_id, &prompt);
        if let Some(f) = &mut self.bot_screens.chat.proofs.feedback {
            f.sending = Some(request);
        }
        cx.notify();
    }

    pub(crate) fn feedback_reply(&mut self, id: &str, error: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.bot_screens.chat.proofs.feedback;
        let Some(f) = state.as_mut().filter(|f| f.sending.as_deref() == Some(id)) else { return };
        f.sending = None;
        if let Some(reason) = error {
            return self.fail(reason.to_owned(), cx);
        }
        let task = f.task.clone();
        *state = None;
        self.bot_screens.chat.proofs.invalidate_pr(&task);
        if matches!(self.overlay, Some(Overlay::BotFeedback)) {
            self.close_overlay(window, cx);
            self.show_threads(super::threads::View::Thread { task, beside: true }, cx);
        }
    }

    pub(crate) fn feedback_view(&self, cx: &mut Context<Self>) -> Div {
        let Some(f) = &self.bot_screens.chat.proofs.feedback else { return div() };
        let p = self.proof_for(&f.task);
        let pr = p.as_ref().and_then(|p| p.pr.as_ref());
        let ready = f.sending.is_none() && pr.is_some() && !f.input.read(cx).value().trim().is_empty();
        let send = ui::button("feedback-send", Variant::Primary, None, if f.sending.is_some() { "Sending…" } else { "Send to worker" })
            .h(px(36.))
            .rounded_full()
            .when(!ready, |v| v.opacity(0.45))
            .when(ready, |v| v.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_feedback(cx))));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(13.))
            .line_height(px(17.))
            .children(pr.map(|pr| div().text_color(TEXT_2).child(format!("{} · #{}", pr.title, pr.number))))
            .child(format!("Feedback for {}", self.shown_bot().map_or_else(|| "worker".into(), |b| b.name)))
            .child(
                div()
                    .p(px(2.))
                    .rounded(px(11.))
                    .bg(SEARCH_FIELD)
                    .shadow(vec![ui::ring(ACCENT_RING, 2.)])
                    .child(Textarea::new(&f.input).appearance(false).text_size(px(14.)).line_height(px(21.))),
            )
            .child(div().text_color(TEXT_2).child("This resumes the original worker in its thread and asks it to update the same pull request."));
        self.review_sheet("Request changes".into(), body, send, cx)
    }

    pub(super) fn review_sheet(&self, title: String, body: Div, submit: Stateful<Div>, cx: &mut Context<Self>) -> Div {
        let close = cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx));
        let sheet = ui::sheet(div().occlude().w(px(456.)).max_w(relative(0.92)).p(px(24.)).flex().flex_col().gap(px(16.)).text_size(px(14.)).text_color(TEXT))
            .rounded(px(18.))
            .bg(SEARCH_SURFACE)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title)
                    .child(ui::icon_button_sized("review-sheet-close", "x", 32., TEXT_2).bg(FILL_2).rounded_full().on_click(close)),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        tool("review-cancel", "Cancel")
                            .h(px(36.))
                            .px(px(18.))
                            .bg(FILL_2)
                            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx))),
                    )
                    .child(submit.h(px(36.)).px(px(18.))),
            );
        div().absolute().inset_0().flex().items_center().justify_center().child(sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::{File, ProofFile};
    #[test]
    fn review_keeps_the_pr_line_numbers_and_detects_missing_patch_data() {
        let file = File::parse(ProofFile {
            filename: "src/value.ts".into(),
            additions: 2,
            deletions: 1,
            patch: "@@ -55 +55,2 @@\n-old\n+first\n+second".into(),
            ..Default::default()
        });
        assert!(!file.incomplete);
        assert_eq!(file.lines[1].old, Some(55));
        assert_eq!(file.lines[3].new, Some(56));
        assert_eq!(file.paired, vec![(Some(0), Some(0)), (Some(1), Some(2)), (None, Some(3))]);
        assert!(File::parse(ProofFile { additions: 1, ..Default::default() }).incomplete);
    }
}
