//! A worker's log in the panel, in place of its home: Back, the worker's title, its status tag, when it started and its
//! PR, its steps, the command it asks to run, and Stop worker while it runs.

use super::logic::{View, can_bring};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::delegations::Delegation;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::{MONO, icon};
use ui::Variant;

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
                let in_panel = d.bot_screens.panel != Some(false) && matches!(&d.bot_screens.pane.view, View::Worker(id) if id == &task);
                let inline = d.bot_screens.chat.open.contains(&format!("worker-{task}"));
                if !(inline || in_panel) || d.shown_bot().and_then(|b| d.live_chat(&b)).as_ref() != Some(&home) {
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
                d.repos.insert(tree.clone(), repo.into());
                d.show_tree(&tree, cx);
                d.open_pr_composer(window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The log of the bot's worker `task`; none once the worker is gone from its chat, so the panel shows its home.
    pub(super) fn bot_worker_log(&mut self, bot: &BotInfo, task: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.live_chat(bot)?;
        let d = self.agents.delegations.of(&home).iter().find(|d| d.task_id == task)?.clone();
        let round = |id: &'static str, glyph: &str| {
            div().id(id).size(px(32.)).rounded_full().flex().items_center().justify_center().bg(FILL_2).hover(|s| s.bg(FILL_4)).child(icon(glyph, 16., TEXT_2))
        };
        let back = round("bot-log-back", "arrow-left").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.bot_screens.pane.view = View::Home;
            cx.notify();
        }));
        let close = round("bot-log-close", "x").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.bot_screens.pane.view = View::Home;
            this.bot_screens.panel = Some(false);
            cx.notify();
        }));
        let chat = round("bot-log-chat", "split-right").on_click(self.open_thread_action(bot, &d, cx));
        let top =
            crate::desktop::chrome::drag_area(div()).h(px(56.)).flex().items_center().gap(px(8.)).child(back).child(div().flex_1()).child(chat).child(close);
        let body = self.worker_detail(bot, &d, true, cx);
        Some(div().id("bot-panel-log").size_full().overflow_y_scroll().px(px(14.)).pb(px(28.)).child(top).child(body).into_any_element())
    }

    pub(crate) fn worker_detail(&mut self, bot: &BotInfo, d: &Delegation, panel: bool, cx: &mut Context<Self>) -> Div {
        let now = crate::util::now_ms();
        let scope = if panel { "panel" } else { "inline" };
        let key = |part: &str| SharedString::from(format!("bot-log-{scope}-{}-{part}", d.task_id));
        let child = d.child_id.clone();
        let head = div()
            .id(key("title"))
            .flex()
            .items_center()
            .gap(px(8.))
            .when(!child.is_empty(), |h| {
                h.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child, window, cx)))
            })
            .child(crate::bot_chat::pixels::worker_mark(d, scope, cx))
            .child(div().min_w_0().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(d.title.clone()));
        let tag = crate::bot_chat::worker_tag_pill(d);
        let pr = d.pr.clone().map(|p| {
            let url = format!("https://github.com/{}/pull/{}", p.repo, p.number);
            div().id(key("pr")).cursor_pointer().text_color(MENTION).child(format!("#{}", p.number)).on_click(move |_, _, cx| cx.open_url(&url))
        });
        let started = (d.created_at > 0).then(|| format!("{} · {}", bot.name, crate::bot_chat::worker_elapsed(d.elapsed_ms(now))));
        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .children(started)
            .child(tag)
            .children(pr.map(|p| div().flex().gap(px(6.)).child("\u{b7}").child(p)));
        let steps = (!d.steps.is_empty() || d.earlier > 0).then(|| {
            let fold = format!("log-{}", d.task_id);
            let expanded = !self.bot_screens.chat.open.contains(&fold);
            let toggle = div()
                .id(key("fold"))
                .flex()
                .items_center()
                .gap(px(10.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(TEXT_BODY)
                .child(icon("terminal", 15., TEXT_2))
                .child("Worker log")
                .child(div().flex_1())
                .child(icon(if expanded { "chevron-up" } else { "chevron-down" }, 14., TEXT_3))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let open = &mut this.bot_screens.chat.open;
                    if !open.remove(&fold) {
                        open.insert(fold.clone());
                    }
                    cx.notify();
                }));
            div()
                .py(px(12.))
                .border_y(px(1.))
                .border_color(SEPARATOR)
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(toggle)
                .when(expanded, |v| v.child(crate::bot_chat::worker_steps(d)))
        });
        let ask = d.ask.as_ref().filter(|_| d.phase() == agents::delegations::Phase::Asking).map(|a| {
            let body = self.bot_ask_body(bot, &format!("{scope}-{}", d.task_id), &a.request_id, &a.command, cx);
            let source = if d.branch.is_empty() { bot.name.clone() } else { d.branch.clone() };
            let header = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(TEXT_2)
                .child(crate::bot_chat::pixels::worker_mark(d, &format!("{scope}-request"), cx))
                .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_color(TEXT).child(source));
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(div().text_size(px(14.)).line_height(px(21.)).text_color(TEXT).child(format!("{} needs permission to run this command.", bot.name)))
                .child(div().p(px(12.)).rounded(px(12.)).bg(FILL_1).flex().flex_col().gap(px(12.)).child(header).child(body))
        });
        let receipt = if ask.is_none() {
            self.agents
                .timelines
                .get(&d.child_id)
                .and_then(|items| items.iter().rev().find(|it| it.kind == "ask" && !it.answer.is_empty()))
                .map(|it| self.bot_receipt(&format!("{scope}-{}", it.request_id), &bot.name, &agents::bots::thread::asked(it), &it.answer, cx))
        } else {
            None
        };
        let question = (d.ask.is_none() && d.phase() == agents::delegations::Phase::Asking && !d.question.is_empty())
            .then(|| div().text_size(px(13.)).line_height(px(19.)).text_color(TEXT_BODY).child(d.question.clone()));
        let summary = (d.phase().settled() && !d.summary.trim().is_empty())
            .then(|| div().text_size(px(13.)).line_height(px(19.)).text_color(TEXT_BODY).child(d.summary.trim().to_string()));
        let stop = (!d.phase().settled()).then(|| {
            let (bot_id, task) = (bot.id.clone(), d.task_id.clone());
            ui::button(key("stop"), Variant::Ghost, None, "Stop worker").h(px(28.)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.outbox.local.bot_worker_stop(&bot_id, &task);
                cx.notify();
            }))
        });
        let bring = self.worker_pr_tree(d).map(|tree| {
            let home = d.parent_id.clone();
            let task = d.task_id.clone();
            let tree = tree.to_owned();
            ui::button(key("bring"), Variant::Ghost, None, "Bring into the project").h(px(28.)).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    this.bring_worker(home.clone(), task.clone(), tree.clone(), window, cx);
                },
            ))
        });
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(16.))
            .rounded(px(16.))
            .bg(SURFACE_SOLID)
            .shadow(vec![ui::ring(SEPARATOR, 1.)])
            .child(div().flex().flex_col().gap(px(4.)).child(head).child(meta))
            .children(steps)
            .children(ask)
            .children(receipt)
            .children(question)
            .children(summary)
            .when(stop.is_some() || bring.is_some(), |b| b.child(div().flex().flex_wrap().justify_between().gap(px(4.)).children(bring).children(stop)))
    }
}
