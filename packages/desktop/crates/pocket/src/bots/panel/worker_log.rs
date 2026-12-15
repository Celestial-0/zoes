//! A worker's log in the panel, in place of its home: Back, the worker's title, its status tag, when it started and its
//! PR, its steps, the command it asks to run, and Stop worker while it runs.

use super::logic::{View, can_bring};
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::delegations::Delegation;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{Look, Mood, Variant};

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
                if d.bot_screens.panel == Some(false)
                    || !matches!(&d.bot_screens.pane.view, View::Worker(id) if id == &task)
                    || d.shown_bot().and_then(|b| d.live_chat(&b)).as_ref() != Some(&home)
                {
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
    pub(super) fn bot_worker_log(&mut self, bot: &BotInfo, task: &str, mood: Mood, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.live_chat(bot)?;
        let d = self.agents.delegations.of(&home).iter().find(|d| d.task_id == task)?.clone();
        let now = crate::util::now_ms();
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
        let top = crate::desktop::chrome::drag_area(div()).h(px(56.)).flex().items_center().justify_between().child(back).child(close);
        let child = d.child_id.clone();
        let head = div()
            .id("bot-log-title")
            .flex()
            .items_center()
            .gap(px(8.))
            .when(!child.is_empty(), |h| {
                h.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child, window, cx)))
            })
            .child(ui::mascot(Look::decode(&bot.avatar), 22., mood))
            .child(div().min_w_0().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(d.title.clone()));
        let (label, fg, bg) = crate::bot_chat::worker_tag(&d);
        let tag = div()
            .h(px(20.))
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(10.))
            .bg(bg)
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(fg)
            .child(label);
        let pr = d.pr.clone().map(|p| {
            let url = format!("https://github.com/{}/pull/{}", p.repo, p.number);
            div().id("bot-log-pr").cursor_pointer().text_color(MENTION).child(format!("#{}", p.number)).on_click(move |_, _, cx| cx.open_url(&url))
        });
        let started = (d.created_at > 0).then(|| format!("started {}", crate::util::ago_long(d.created_at, now)));
        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .child(tag)
            .children(started)
            .children(pr.map(|p| div().flex().gap(px(6.)).child("\u{b7}").child(p)));
        let steps = (!d.steps.is_empty() || d.earlier > 0)
            .then(|| div().p(px(12.)).rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(HAIRLINE, 0.5)]).child(crate::bot_chat::worker_steps(&d)));
        let ask = d.ask.clone().filter(|_| d.phase() == agents::delegations::Phase::Asking).map(|a| {
            let body = self.bot_ask_body(bot, &format!("log-{}", d.task_id), &a.request_id, &a.command, cx);
            div().p(px(12.)).rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(HAIRLINE, 0.5)]).child(body)
        });
        let question = (d.ask.is_none() && d.phase() == agents::delegations::Phase::Asking && !d.question.is_empty())
            .then(|| div().text_size(px(13.)).line_height(px(19.)).text_color(TEXT_BODY).child(d.question.clone()));
        let summary = (d.phase().settled() && !d.summary.trim().is_empty())
            .then(|| div().text_size(px(13.)).line_height(px(19.)).text_color(TEXT_BODY).child(d.summary.trim().to_string()));
        let stop = (!d.phase().settled()).then(|| {
            let (bot_id, task) = (bot.id.clone(), d.task_id.clone());
            ui::button("bot-log-stop", Variant::Secondary, None, "Stop worker").h(px(28.)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.outbox.local.bot_worker_stop(&bot_id, &task);
                cx.notify();
            }))
        });
        let bring = self.worker_pr_tree(&d).map(|tree| {
            let tree = tree.to_owned();
            ui::button("bot-log-bring", Variant::Ghost, None, "Bring into the project").h(px(28.)).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    this.bring_worker(home.clone(), d.task_id.clone(), tree.clone(), window, cx);
                },
            ))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(head)
            .child(meta)
            .children(steps)
            .children(ask)
            .children(question)
            .children(summary)
            .when(stop.is_some() || bring.is_some(), |b| b.child(div().flex().flex_wrap().gap(px(8.)).children(stop).children(bring)));
        Some(div().id("bot-panel-log").size_full().overflow_y_scroll().px(px(14.)).pb(px(28.)).child(top).child(body).into_any_element())
    }
}
