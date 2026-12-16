use super::logic::CONTENT_WIDTH;
use super::pixels::worker_mark;
use crate::bots::colors::*;
use crate::bots::panel::logic::age;
use crate::desktop::Desktop;
use agents::bots::{BotInfo, thread};
use agents::delegations::{Delegation, Phase};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use theme::{Token, icon};

mod activity;
mod inbox;

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) enum View {
    #[default]
    Home,
    Inbox,
    Activity,
    Thread {
        task: String,
        beside: bool,
    },
}

#[derive(Default)]
pub(crate) struct Threads {
    pub(crate) view: View,
    pub(crate) menu: bool,
    folded: bool,
    cursor: usize,
    search: String,
    typed: Option<std::time::Instant>,
    scroll: ScrollHandle,
    filter: Option<Status>,
    read: HashSet<String>,
    assignee: Option<String>,
    choosing: bool,
    drafts: HashMap<String, (Entity<TextareaState>, Subscription)>,
    step: usize,
    fraction: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
enum Status {
    Needs,
    Running,
    Unread,
    Waiting,
    Read,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Needs => "Needs you",
            Self::Running => "Working",
            Self::Unread => "New",
            Self::Waiting => "Queued",
            Self::Read => "Read",
        }
    }

    fn color(self) -> Token {
        match self {
            Self::Needs => WAITING_TEXT,
            Self::Running => WORKING,
            Self::Unread => MENTION,
            Self::Waiting => TEXT_2,
            Self::Read => SUCCESS_TEXT,
        }
    }
}

impl Threads {
    fn status(&self, d: &Delegation) -> Status {
        match d.phase() {
            Phase::Asking => Status::Needs,
            Phase::Starting if d.status == "queued" => Status::Waiting,
            Phase::Starting | Phase::Working => Status::Running,
            _ if self.read.contains(&d.task_id) => Status::Read,
            _ => Status::Unread,
        }
    }

    pub(crate) fn reset(&mut self) {
        self.view = View::Home;
        self.choosing = false;
        self.assignee = None;
        self.menu = false;
    }
}

fn action(id: impl Into<ElementId>, glyph: &'static str, label: &str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(32.))
        .px(px(8.))
        .rounded(px(9.))
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .text_size(px(13.))
        .text_color(TEXT_BODY)
        .hover(|s| s.bg(FILL_2))
        .child(icon(glyph, 15., TEXT_2))
        .when(!label.is_empty(), |s| s.child(label.to_owned()))
}

impl Desktop {
    pub(crate) fn thread_list(&self, bot: &BotInfo) -> &[Delegation] {
        self.live_chat(bot).map_or(&[], |id| self.agents.delegations.of(&id))
    }

    pub(crate) fn selected_thread(&self) -> Option<&Delegation> {
        let View::Thread { task, .. } = &self.bot_screens.threads.view else { return None };
        self.thread_list(&self.shown_bot()?).iter().find(|d| &d.task_id == task)
    }

    pub(crate) fn show_threads(&mut self, view: View, cx: &mut Context<Self>) {
        self.bot_screens.threads.menu = false;
        self.bot_screens.threads.choosing = false;
        if view == View::Inbox {
            let homes: Vec<_> = self.agents.bots.bots.iter().filter_map(|b| self.live_chat(b)).collect();
            self.delegated_ask(homes);
        }
        if view == View::Activity {
            self.bot_screens.threads.step = self.shown_bot().and_then(|b| self.thread_list(&b).iter().position(|d| d.phase() == Phase::Working)).unwrap_or(0);
        }
        self.bot_screens.threads.view = view;
        if let Some(d) = self.selected_thread() {
            let (task, child, done) = (d.task_id.clone(), d.child_id.clone(), d.phase().settled());
            if done {
                self.bot_screens.threads.read.insert(task);
            }
            if !child.is_empty() && self.agents.holds_queue(&child) && self.agents.queues.ask(&child) {
                self.outbox.queue_list(&child);
            }
        }
        cx.notify();
    }

    pub(crate) fn thread_toggle(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Stateful<Div> {
        let count = self.thread_list(bot).len();
        let button = action("thread-toggle", "list-tree", &count.to_string()).bg(FILL_2).rounded_full();
        ui::popover_trigger(
            button,
            self.bot_screens.threads.menu,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let t = &mut this.bot_screens.threads;
                t.menu = true;
                t.cursor = 0;
                t.search.clear();
                t.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }),
        )
    }

    pub(crate) fn open_thread_action(&self, bot: &BotInfo, d: &Delegation, cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let (owner, task) = (bot.id.clone(), d.task_id.clone());
        cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            if this.overlay == Some(crate::desktop::chrome::Overlay::BotSearch) {
                this.close_overlay(window, cx);
            }
            if this.shown_bot().is_none_or(|b| b.id != owner) {
                this.open_bot(&owner, window, cx);
            }
            if this.bot_screens.tab != crate::bots::tab::Tab::Chat {
                this.change_tab(crate::bots::tab::Tab::Chat, cx);
            }
            this.show_threads(View::Thread { task: task.clone(), beside: true }, cx);
        })
    }

    pub(crate) fn thread_key(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        if !self.bot_screens.threads.menu || key.modifiers.modified() {
            return false;
        }
        let Some(bot) = self.shown_bot() else { return false };
        let list = self.live_chat(&bot).map_or(&[][..], |id| self.agents.delegations.of(&id));
        let state = &mut self.bot_screens.threads;
        let end = if state.folded { 0 } else { list.len() };
        state.cursor = state.cursor.min(end);
        match key.key.as_str() {
            "up" => state.cursor = state.cursor.saturating_sub(1),
            "down" => state.cursor = (state.cursor + 1).min(end),
            "home" => state.cursor = 0,
            "end" => state.cursor = end,
            "left" => {
                state.folded = state.cursor == 0;
                state.cursor = 0
            }
            "right" => {
                state.folded = false;
                state.cursor = 1.min(list.len())
            }
            "enter" => {
                let next = if state.cursor == 0 { View::Home } else { View::Thread { task: list[list.len() - state.cursor].task_id.clone(), beside: true } };
                self.show_threads(next, cx);
                return true;
            }
            ch if ch.chars().count() == 1 => {
                let now = std::time::Instant::now();
                if state.typed.replace(now).is_none_or(|t| now.duration_since(t).as_millis() > 600) {
                    state.search.clear()
                }
                state.search.push_str(ch);
                if let Some(i) = list.iter().rev().position(|d| d.title.to_lowercase().starts_with(&state.search)) {
                    state.cursor = i + 1;
                    state.folded = false;
                }
            }
            _ => return false,
        }
        if state.cursor > 0 {
            state.scroll.scroll_to_item(state.cursor - 1)
        }
        cx.notify();
        true
    }

    pub(crate) fn thread_menu(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let folded = self.bot_screens.threads.folded;
        let home = action("threads-home", "conversation", &format!("{} · Main chat", bot.name))
            .flex_1()
            .when(self.bot_screens.threads.cursor == 0, |b| b.bg(FILL_2))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_threads(View::Home, cx)));
        let head = div()
            .flex()
            .items_center()
            .child(action("threads-fold", if folded { "chevron-right" } else { "chevron-down" }, "").on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.bot_screens.threads.folded = !folded;
                    cx.notify();
                },
            )))
            .child(home);
        let branches = self
            .thread_list(bot)
            .iter()
            .rev()
            .enumerate()
            .map(|(i, d)| {
                let status = self.bot_screens.threads.status(d);
                let row = div()
                    .id(("thread-link", i))
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(38.))
                    .items_center()
                    .px(px(10.))
                    .gap(px(9.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_2))
                    .when(self.bot_screens.threads.cursor == i + 1, |v| v.bg(FILL_2))
                    .child(worker_mark(d, "tree", cx))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(TEXT).child(d.title.clone()))
                    .child(div().text_size(px(12.)).text_color(TEXT_2).child(status.label()))
                    .on_click(self.open_thread_action(bot, d, cx));
                div().flex().items_center().child(row).child(action(("thread-split", i), "split-right", "").on_click(self.open_thread_action(bot, d, cx)))
            })
            .collect::<Vec<_>>();
        let foot = div()
            .flex()
            .items_center()
            .justify_between()
            .pt(px(6.))
            .border_t_1()
            .border_color(SEPARATOR)
            .child(action("threads-new", "plus", "New thread").on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.show_threads(View::Inbox, cx);
                this.focus_thread_input("new", window, cx);
            })))
            .child(action("threads-all", "inbox", "All threads").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_threads(View::Inbox, cx))));
        let pop = ui::pop(div().id("thread-popover").occlude().w(px(354.)).max_w_full().p(px(8.)).flex().flex_col().gap(px(6.)).rounded(px(14.)))
            .child(head)
            .when(!folded, |p| {
                p.child(
                    div()
                        .id("thread-branches")
                        .track_scroll(&self.bot_screens.threads.scroll)
                        .max_h(px(320.))
                        .overflow_y_scroll()
                        .ml(px(16.))
                        .pl(px(10.))
                        .border_l_1()
                        .border_color(SEPARATOR_STRONG)
                        .children(branches),
                )
            })
            .child(foot)
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.bot_screens.threads.menu = false;
                cx.notify()
            }));
        div().absolute().top(px(52.)).right(px(12.)).left(px(12.)).flex().justify_end().child(pop)
    }

    fn thread_input(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        let drafts = &mut self.bot_screens.threads.drafts;
        drafts
            .entry(key.into())
            .or_insert_with(|| {
                let placeholder = if key == "new" { "What needs doing?" } else { "Reply in thread" };
                let input = cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder).auto_grow(1, 6).submit_on_enter(true));
                let id = key.to_string();
                let sub = cx.subscribe_in(&input, window, move |this: &mut Desktop, _, ev: &InputEvent, window, cx| {
                    if matches!(ev, InputEvent::PressEnter { secondary: false, .. }) {
                        this.send_thread(&id, window, cx)
                    } else if matches!(ev, InputEvent::Change) {
                        cx.notify()
                    }
                });
                (input, sub)
            })
            .0
            .clone()
    }

    fn focus_thread_input(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.thread_input(key, window, cx).update(cx, |s, cx| s.focus(window, cx));
    }

    fn thread_target(&self, task: &str) -> Option<String> {
        let child = reply_target(self.selected_thread()?, task)?;
        self.agents.get(child).map(|_| child.to_owned())
    }

    fn send_thread(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.thread_input(key, window, cx);
        let text = input.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if key == "new" && self.bot_screens.threads.view == View::Inbox {
            let Some(bot) = self.thread_assignee() else { return };
            let Some(home) = self.live_chat(&bot) else { return self.tell("Open this bot’s chat before starting a thread", cx) };
            self.open_bot(&bot.id, window, cx);
            let prompt = format!("Start a separate worker with delegate_task for this request and report back here:\n{text}");
            self.outbox.prompt_bot(&home, &prompt, self.agents.holds_queue(&home), None, &[]);
        } else {
            let Some(child) = self.thread_target(key) else { return };
            self.chat_command(&child, chat::Command::Send(text), cx);
        }
        input.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    fn thread_composer(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let input = self.thread_input(key, window, cx);
        let disabled = input.read(cx).value().trim().is_empty() || (key != "new" && self.thread_target(key).is_none());
        let id = key.to_owned();
        let send = div()
            .id("thread-send")
            .h(px(32.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .when(key == "new", |b| b.text_size(px(13.)).child("Start thread"))
            .child(icon("arrow-up", 16., if disabled { TEXT_3 } else { ON_PRIMARY }))
            .rounded_full()
            .bg(if disabled { FILL_3 } else { PRIMARY })
            .text_color(if disabled { TEXT_3 } else { ON_PRIMARY })
            .when(!disabled, |b| b.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.send_thread(&id, window, cx))));
        let select = (key == "new").then(|| self.thread_select(cx));
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(16.))
            .pr(px(6.))
            .py(px(6.))
            .rounded(px(24.))
            .bg(COMPOSER_SURFACE)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(SHADOW, 4., 24.)])
            .child(div().flex_1().min_w_0().child(Textarea::new(&input).appearance(false).text_color(TEXT).xsmall().text_size(px(15.)).line_height(px(22.))))
            .children(select)
            .child(send)
    }
}

fn reply_target<'a>(d: &'a Delegation, task: &str) -> Option<&'a str> {
    (d.task_id == task && !d.child_id.is_empty() && d.status != "queued").then_some(&d.child_id)
}

#[derive(Clone)]
struct ResizeThread;

impl Desktop {
    pub(crate) fn thread_split(&self, main: Div, side: Div, cx: &mut Context<Self>) -> Div {
        let fraction = self.bot_screens.threads.fraction.unwrap_or(0.40);
        let handle = crate::desktop::chrome::seam_grip(
            "thread-size",
            workspace::tree::Axis::Row,
            |this: &mut Self, cx| {
                this.bot_screens.threads.fraction = None;
                cx.notify()
            },
            cx,
        )
        .left(px(-crate::desktop::chrome::SEAM / 2.))
        .on_drag(ResizeThread, |_, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| EmptyView)
        });
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(main)
            .child(div().relative().w(relative(fraction)).h_full().flex_none().flex().border_l_1().border_color(SEPARATOR).child(side).child(deferred(handle)))
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<ResizeThread>, _, cx| {
                let fraction = f32::from(e.bounds.right() - e.event.position.x) / f32::from(e.bounds.size.width).max(1.);
                this.bot_screens.threads.fraction = Some(fraction.clamp(0.34, 0.66));
                cx.notify();
            }))
    }

    pub(crate) fn worker_thread(&mut self, bot: &BotInfo, d: &Delegation, beside: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let key = &d.child_id;
        let task = d.task_id.clone();
        let toggle = action("thread-place", if beside { "sidebar-collapse" } else { "split-right" }, "")
            .bg(FILL_2)
            .rounded_full()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show_threads(View::Thread { task: task.clone(), beside: !beside }, cx)));
        let task = d.task_id.clone();
        let log = action("thread-log", "activity", "Log").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_worker_log(&task, cx)));
        let close =
            action("thread-close", "x", "").bg(FILL_2).rounded_full().on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_threads(View::Home, cx)));
        let title = crate::desktop::chrome::drag_area(div())
            .h(px(60.))
            .px(px(14.))
            .flex()
            .flex_none()
            .gap(px(6.))
            .items_center()
            .child(worker_mark(d, "thread", cx))
            .child(div().min_w_0().flex_1().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).truncate().child(d.title.clone()))
            .when(!beside, |h| h.child(self.thread_toggle(bot, cx)))
            .child(log)
            .child(toggle)
            .child(close);
        if d.phase().settled() {
            self.bot_screens.threads.read.insert(d.task_id.clone());
        }
        let context = self.bot_text_ctx(bot, cx);
        let child = (!key.is_empty()).then_some(key);
        let entries = thread::fold(child.and_then(|id| self.agents.timelines.get(id)).map_or(&[], Vec::as_slice), &[]);
        let busy = child.and_then(|id| self.agents.get(id)).is_some_and(|a| a.status == "working");
        let mut messages = Vec::new();
        for e in entries {
            let (mine, text) = match e.kind {
                thread::Kind::Owner { text, .. } => (true, text),
                thread::Kind::Bot { text, live, .. } if !live || !busy => (false, text),
                _ => continue,
            };
            let bubble = div().max_w(relative(if mine { 0.78 } else { 0.65 })).rounded(px(16.)).px(px(13.)).py(px(10.)).text_size(px(15.)).line_height(px(22.));
            let bubble = if mine {
                bubble.bg(OWNER_FILL).text_color(owner_ink()).child(text)
            } else {
                bubble.bg(BOT_BUBBLE).shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)]).child(self.bot_text(&format!("worker-{key}-{}", e.id), &text, &context, cx))
            };
            messages.push(div().flex().w_full().when(mine, |d| d.justify_end()).child(bubble));
        }
        let waiting = match (d.status.as_str(), d.queued_for.as_str()) {
            ("queued", "start") => Some("Choose Start in the main chat to begin this thread."),
            ("queued", "slot") => Some("Work starts when a worker is free."),
            ("queued" | "starting", _) => Some("The worker hasn't started yet."),
            _ => None,
        };
        let body = div().id(SharedString::from(format!("thread-body-{}", d.task_id))).flex_1().min_h_0().overflow_y_scroll().flex().flex_col_reverse().child(
            div()
                .w_full()
                .max_w(px(CONTENT_WIDTH + 32.))
                .mx_auto()
                .flex_none()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .map(|v| {
                    if let Some(hint) = waiting {
                        v.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(8.))
                                .pb(px(8.))
                                .child(super::worker_tag_pill(d))
                                .child(div().text_center().text_size(px(13.)).text_color(TEXT_2).child(hint)),
                        )
                    } else {
                        v.child(div().text_center().text_size(px(12.)).text_color(TEXT_3).child(format!("{} started this thread", bot.name)))
                            .when(messages.is_empty() || d.phase() == Phase::Asking, |v| v.child(self.worker_detail(bot, d, false, cx)))
                    }
                })
                .children(messages)
                .when(busy, |v| v.child(super::message::typing())),
        );
        let mut pane = div().relative().flex_1().min_w_0().min_h_0().flex().flex_col().when(beside, |p| p.bg(SIDE));
        if !beside && self.bot_screens.threads.menu {
            pane = pane.child(deferred(self.thread_menu(bot, cx)));
        }
        pane = pane.child(title).child(body);
        if waiting.is_some() || child.is_some_and(|id| self.agents.get(id).is_some()) {
            let mut foot = div().flex_none().w_full().max_w(px(CONTENT_WIDTH + 32.)).mx_auto().px(px(16.)).pb(px(18.));
            if child.is_some()
                && let Some(q) = self.agents.queues.of(key).iter().rev().find(|e| e.origin == "user")
            {
                let (agent, id) = (key.clone(), q.id.clone());
                foot = foot.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_color(TEXT_2)
                        .text_size(px(12.))
                        .child(div().flex_1().min_w_0().truncate().child(format!("Queued · {}", q.text)))
                        .child(action("undo-thread", "x", "Undo").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.outbox.queue_cancel(&agent, &id);
                            cx.notify()
                        }))),
                );
            }
            pane = pane.child(foot.child(self.thread_composer(&d.task_id, window, cx)));
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::{Delegation, Status, Threads};
    #[test]
    fn queued_draft_can_only_reach_its_own_worker_after_start() {
        let mut d = Delegation { task_id: "t".into(), status: "queued".into(), ..Default::default() };
        assert_eq!(super::reply_target(&d, "t"), None);
        d.status = "starting".into();
        assert_eq!(super::reply_target(&d, "t"), None);
        d.child_id = "worker".into();
        d.status = "working".into();
        assert_eq!(super::reply_target(&d, "t"), Some("worker"));
        assert_eq!(super::reply_target(&d, "other"), None);
    }

    #[test]
    fn only_settled_threads_become_unread() {
        let mut t = Threads::default();
        let mut d = Delegation { task_id: "t".into(), status: "queued".into(), ..Default::default() };
        assert_eq!(t.status(&d), Status::Waiting);
        d.status = "working".into();
        assert_eq!(t.status(&d), Status::Running);
        d.question = "Proceed?".into();
        assert_eq!(t.status(&d), Status::Needs);
        d.status = "completed".into();
        assert_eq!(t.status(&d), Status::Unread);
        t.read.insert(d.task_id.clone());
        assert_eq!(t.status(&d), Status::Read);
    }
}
