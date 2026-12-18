//! The worker timeline, scoped to one task in the current bot's home chat.

use super::logic::{Note, can_bring, given_notes};
use crate::bot_chat::pixels::{PixelMark, worker_mark};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use agents::bots::BotInfo;
use agents::delegations::Delegation;
use gpui_kit::*;
use theme::MONO;
use ui::Variant;

/// What the worker's preamble quoted from the bot's memory: each note with where it came from and where it applies.
fn notes_list(notes: &[Note]) -> Div {
    let list = div().flex().flex_col().gap(px(6.)).children(notes.iter().map(|n| {
        div()
            .flex()
            .flex_col()
            .child(div().text_color(TEXT_2).child(n.text.clone()))
            .child(div().text_size(px(12.)).text_color(TEXT_3).child(format!("{} · {}", n.source, n.scope)))
    }));
    let heading = div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3).child("Notes it was given");
    div().flex().flex_col().gap(px(6.)).child(heading).child(if notes.is_empty() { div().text_color(TEXT_3).child("None") } else { list })
}

impl Desktop {
    fn worker_pr_tree(&self, worker: &Delegation) -> Option<&str> {
        let child = self.agents.get(worker.pr_child()?)?;
        let tree = if child.tree.is_empty() { &self.worktree_of(&child.cwd)?.path } else { &child.tree };
        self.prs.get(tree).is_none().then_some(tree)
    }

    fn bring_worker(&mut self, home: String, task: String, tree: String, window: &mut Window, cx: &mut Context<Self>) {
        let untracked = self.store.git.untracked;
        let read = cx.background_executor().spawn(async move {
            let repo = git::read(&hosts::runner_for(&tree), &tree, untracked);
            (tree, repo)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (tree, repo) = read.await;
            this.update_in(cx, |d, window, cx| {
                let log = matches!(&d.overlay,Some(Overlay::WorkerLog(id)) if id==&task);
                if !log || d.shown_bot().and_then(|b| d.live_chat(&b)).as_ref() != Some(&home) {
                    return;
                }
                let Some(worker) = d.agents.delegations.of(&home).iter().find(|w| w.task_id == task) else { return };
                if d.worker_pr_tree(worker) != Some(tree.as_str()) {
                    return;
                }
                let Some(repo) = repo.filter(|r| can_bring(&worker.branch, r)) else {
                    d.fail(format!("Can't open a pull request from {}", worker.branch), cx);
                    return;
                };
                d.close_overlay(window, cx);
                d.repos.insert(tree.clone(), repo.into());
                d.show_tree(&tree, cx);
                d.open_pr_composer(window, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn worker_log_sheet(&mut self, task: &str, cx: &mut Context<Self>) -> Div {
        let close = ui::icon_button_sized("log-close", "x", 32., TEXT_2)
            .rounded_full()
            .bg(FILL_2)
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.close_overlay(w, cx)));
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT)
            .child("Worker log")
            .child(close);
        let sheet = ui::sheet(
            div().occlude().w(px(456.)).max_w(relative(0.92)).max_h(relative(0.86)).flex().flex_col().gap(px(16.)).px(px(24.)).pt(px(22.)).pb(px(20.)),
        )
        .rounded(px(theme::R_DIALOG))
        .bg(SEARCH_SURFACE)
        .child(header);
        let mut root = div().absolute().inset_0().flex().items_center().justify_center();
        let data = self
            .shown_bot()
            .and_then(|b| self.live_chat(&b).and_then(|home| self.agents.delegations.of(&home).iter().find(|d| d.task_id == task).cloned()).map(|d| (b, d)));
        let Some((bot, d)) = data else { return root.child(sheet.child("Worker unavailable")) };
        let open = ui::button("log-open", Variant::Primary, Some("split-right"), "Open thread")
            .h(px(36.))
            .rounded_full()
            .on_click(self.open_thread_action(&bot, &d, cx));
        let mut footer = div().flex().flex_wrap().gap(px(8.)).justify_end();
        if self.agents.bot_tasks_offered(&bot.host) {
            let (owner, task) = (bot.id.clone(), d.task_id.clone());
            footer = footer.child(
                ui::button("log-task", Variant::Secondary, Some("task-all"), "View task")
                    .h(px(36.))
                    .rounded_full()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_task_of(&owner, &task, window, cx))),
            );
        }
        if !d.phase().settled() {
            footer = footer.child(self.stop_worker_button(&bot, &d, cx).h(px(36.)))
        }
        root = root.child(sheet.child(div().id("log-body").min_h_0().overflow_y_scroll().child(self.worker_detail(&bot, &d, cx))).child(footer.child(open)));
        root
    }

    pub(crate) fn worker_detail(&self, bot: &BotInfo, d: &Delegation, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap(px(12.)).text_size(px(14.)).text_color(TEXT).child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(worker_mark(d, "log", cx))
                .child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(d.title.clone()))
                .child(self.thread_badge(d)),
        );
        let items = self.agents.timelines.get(&d.child_id).map_or(&[][..], Vec::as_slice);
        let brief = items
            .iter()
            .find(|it| it.kind == "user" && it.ts >= d.created_at)
            .map(|it| it.text.clone())
            .or_else(|| self.start_request(d).map(|(_, brief)| brief));
        if let Some(text) = brief {
            body = body.child(div().text_color(TEXT_2).child(text));
        }
        let mut lines = vec![("Thread created".to_string(), false)];
        if let Some(text) = crate::bot_chat::worker_earlier(d.earlier) {
            lines.push((text, false));
        }
        let mut command = None;
        for item in items.iter().filter(|it| it.ts >= d.created_at && (d.settled_at == 0 || it.ts <= d.settled_at)) {
            if item.kind == "ask" {
                command = Some(agents::bots::thread::asked(item));
                lines.push((
                    match item.answer.as_str() {
                        "once" => "Allowed once",
                        "always" => "Always allowed",
                        "denied" => "Denied",
                        "gone" => "Expired",
                        _ => "Permission requested",
                    }
                    .to_string(),
                    false,
                ));
            }
        }
        lines.extend(d.steps.iter().map(|s| (s.text.clone(), s.state == "cur" && !d.phase().settled())));
        if let Some(a) = &d.ask {
            command = Some(a.command.clone());
        }
        if !d.question.is_empty() {
            lines.push((d.question.clone(), true));
        }
        if d.phase().settled() {
            lines.push((crate::bot_chat::worker_tag(d).0.to_owned(), false));
        }
        let timeline = div().relative().py(px(6.)).child(div().absolute().left(px(7.)).top(px(6.)).bottom(px(6.)).w(px(1.)).bg(SEPARATOR_STRONG)).children(
            lines.into_iter().enumerate().map(|(i, (text, active))| {
                let mark = [PixelMark::Violet, PixelMark::Blue, PixelMark::Green, PixelMark::Cyan, PixelMark::Pink][i % 5];
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .min_h(px(40.))
                    .gap(px(16.))
                    .child(mark.render(("log-step", i), active, cx))
                    .child(div().flex_1().min_w_0().child(text))
            }),
        );
        body = body.child(timeline);
        if let Some(cmd) = command {
            body = body.child(div().p(px(12.)).rounded(px(10.)).font_family(MONO).text_size(px(13.)).bg(FILL_1).child(cmd));
        }
        let scopes = super::super::memory::logic::scopes(&bot.projects, &self.store.ids);
        if let Some(notes) = self.agents.bots.activity.get(&bot.id).and_then(|e| given_notes(e, &d.task_id, &d.child_id, &scopes)) {
            body = body.child(notes_list(&notes));
        }
        if !d.summary.trim().is_empty() {
            body = body.child(div().p(px(12.)).rounded(px(10.)).font_family(MONO).text_size(px(13.)).bg(FILL_1).child(d.summary.clone()));
        }
        if let Some(pr) = &d.pr {
            let url = format!("https://github.com/{}/pull/{}", pr.repo, pr.number);
            body = body.child(
                div()
                    .id("worker-pr")
                    .cursor_pointer()
                    .text_color(MENTION)
                    .child(format!("{} #{}", pr.repo, pr.number))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        self.worker_review(body, bot, d, cx)
    }

    pub(crate) fn worker_review(&self, mut body: Div, bot: &BotInfo, d: &Delegation, cx: &mut Context<Self>) -> Div {
        if d.phase().settled() {
            body = body.child(self.review_button(d, cx)).children(self.review_section(bot, d, cx));
        }
        if d.phase() == agents::delegations::Phase::Done
            && let Some(tree) = self.worker_pr_tree(d).map(str::to_owned)
        {
            let (home, task) = (d.parent_id.clone(), d.task_id.clone());
            body = body.child(
                ui::button("log-bring", Variant::Ghost, None, "Bring into the project")
                    .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.bring_worker(home.clone(), task.clone(), tree.clone(), w, cx))),
            );
        }
        body
    }
}
