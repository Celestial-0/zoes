//! The Tasks page: every task a bot delegated, by group, beside one task's Overview, Activity and Comments. pocketd
//! groups and counts them; `agents.tasks` holds what it sent, and this keeps only what the owner is doing here.

mod activity;
mod comments;
mod composer;
mod detail;
mod list;
pub(crate) mod logic;
mod overview;

use super::tab::Tab;
use crate::desktop::Desktop;
use agents::bots::tasks::{BotTasks, TaskGroup};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use logic::{Line, Section};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A comment being written, kept per bot and task.
struct Draft {
    input: Entity<TextareaState>,
    _changes: Subscription,
}

pub(crate) struct Tasks {
    /// The detail's tab, by bot.
    sections: HashMap<String, Section>,
    /// Bots whose detail takes the place of the list while the page is narrow.
    reading: HashSet<String>,
    drafts: HashMap<(String, String), Draft>,
    /// Activity events the owner opened or folded, by task and event id.
    opened: HashMap<(String, String), bool>,
    /// Tasks whose Progress checklist is folded.
    folded: HashSet<String>,
    pub(crate) menu: bool,
    /// What pocketd was last asked to send: whose tasks, and whether the whole list or only its counts.
    watched: Option<(String, bool)>,
    list: ListState,
    lines: Vec<Line>,
    /// The tasks the list showed last, to tell a task that left it from one opened from elsewhere.
    shown: Vec<String>,
    content: ScrollHandle,
    history: ListState,
    history_key: Option<(String, String, Section)>,
    scroll_to_comment: bool,
    /// The page's width as last laid out.
    width: Rc<Cell<f32>>,
}

impl Default for Tasks {
    fn default() -> Self {
        Self {
            sections: HashMap::new(),
            reading: HashSet::new(),
            drafts: HashMap::new(),
            opened: HashMap::new(),
            folded: HashSet::new(),
            menu: false,
            watched: None,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            lines: Vec::new(),
            shown: Vec::new(),
            content: ScrollHandle::new(),
            history: ListState::new(0, ListAlignment::Top, px(300.)),
            history_key: None,
            scroll_to_comment: false,
            width: Rc::new(Cell::new(1200.)),
        }
    }
}

impl Tasks {
    fn reselect(&mut self, b: &BotTasks, pending: &[agents::Permission], answered: &HashSet<String>) -> Option<String> {
        let now: Vec<&str> = b.rows.iter().map(|r| r.task_id.as_str()).collect();
        let before: Vec<&str> = self.shown.iter().map(String::as_str).collect();
        let state = b.selected.as_ref().and_then(|s| b.tasks.get(s));
        let group = state.and_then(|t| t.detail.as_ref()).map(|t| {
            let asking = detail::task_request(&t.delegation, pending, answered).is_some();
            logic::group_of(&t.delegation, asking)
        });
        let left = state.is_some_and(|t| t.gone) || b.filter.is_some_and(|f| group.is_some_and(|g| g != f));
        let next = logic::reselect(&before, &now, b.selected.as_deref(), left);
        self.shown = now.iter().map(|t| t.to_string()).collect();
        next
    }

    fn neighbours(&self, b: &BotTasks, task: &str) -> (Option<String>, Option<String>) {
        let order: Vec<&str> = self.lines.iter().filter_map(|l| if let Line::Row(i) = l { b.rows.get(*i) } else { None }).map(|r| r.task_id.as_str()).collect();
        let (back, next) = logic::neighbours(&order, task);
        (back.map(str::to_owned), next.map(str::to_owned))
    }

    fn history(&mut self, bot: &str, task: &str, section: Section, count: usize) -> ListState {
        let key = (bot.to_owned(), task.to_owned(), section);
        if self.history_key.as_ref() != Some(&key) {
            self.history.reset(count);
            self.history_key = Some(key);
        } else if self.history.item_count() != count {
            let top = self.history.logical_scroll_top();
            self.history.reset(count);
            self.history.scroll_to(top);
        }
        if section == Section::Comments && std::mem::take(&mut self.scroll_to_comment) {
            self.history.scroll_to_end();
        }
        self.history.clone()
    }

    fn section(&self, bot: &str) -> Section {
        self.sections.get(bot).copied().unwrap_or_default()
    }

    /// Lays the list out again when its lines changed, keeping where it was scrolled.
    fn relist(&mut self, lines: Vec<Line>) {
        if lines != self.lines {
            let top = self.list.logical_scroll_top();
            self.list.reset(lines.len());
            self.list.scroll_to(top);
            self.lines = lines;
        }
    }
}

impl Desktop {
    /// The Needs you count the Tasks button shows: from pocketd's counts, never the rows loaded.
    pub(crate) fn tasks_needing(&self, bot: &str) -> u32 {
        self.agents.tasks.needs(bot).unwrap_or(0)
    }

    pub(crate) fn tasks_available(&self) -> bool {
        self.shown_bot().is_some_and(|bot| self.agents.bot_tasks_offered(&bot.host))
    }

    /// Opens the shown bot's Tasks, on `task` when one is given; a filter it may not match goes back to All tasks.
    pub(crate) fn open_tasks(&mut self, task: Option<String>, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot().map(|b| b.id) else { return };
        if !self.tasks_available() {
            return;
        }
        if task.is_some() && self.agents.tasks.bots.get(&bot).is_some_and(|b| b.filter.is_some()) {
            self.agents.tasks.open(&self.outbox.local, &bot, None);
            self.bot_screens.tasks.watched = Some((bot.clone(), true));
            self.bot_screens.tasks.shown.clear();
        }
        self.change_tab(Tab::Tasks, cx);
        if task.is_some() {
            let t = &mut self.bot_screens.tasks;
            t.reading.insert(bot.clone());
            t.sections.insert(bot.clone(), Section::Overview);
            t.content.set_offset(point(px(0.), px(0.)));
        }
        // Chat watches counts only, so the selected task may have changed while away.
        if let Some(task) = task.or_else(|| self.agents.tasks.bots.get(&bot)?.selected.clone()) {
            self.agents.tasks.select(&self.outbox.local, &bot, &task);
        }
        cx.notify();
    }

    /// Opens task `task` of bot `bot` from its Chat, wherever the Bots page is.
    pub(crate) fn open_task_of(&mut self, bot: &str, task: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        if self.shown_bot().is_none_or(|b| b.id != bot) {
            self.open_bot(bot, window, cx);
        }
        self.open_tasks(Some(task.to_string()), cx);
    }

    /// Keeps pocketd sending the shown bot's tasks: its list on the Tasks page, only its counts elsewhere for the badge.
    /// Asks only when that changes; pocketd's pushes and `refresh` keep each up to date.
    pub(crate) fn watch_tasks(&mut self) {
        if !self.tasks_available() {
            self.leave_tasks();
            return;
        }
        let Some(bot) = self.shown_bot().map(|b| b.id) else { return };
        let full = self.bot_screens.tab == Tab::Tasks;
        let want = Some((bot.clone(), full));
        if self.bot_screens.tasks.watched == want && self.agents.tasks.watching.as_deref() == Some(bot.as_str()) {
            return;
        }
        self.bot_screens.tasks.watched = want;
        let tasks = &mut self.agents.tasks;
        if full {
            let filter = tasks.bots.get(&bot).and_then(|b| b.filter);
            tasks.open(&self.outbox.local, &bot, filter);
        } else {
            tasks.watch(&self.outbox.local, &bot);
        }
    }

    /// Stops pocketd sending tasks once the Bots page is gone.
    pub(crate) fn leave_tasks(&mut self) {
        self.bot_screens.tasks.watched = None;
        self.agents.tasks.leave(&self.outbox.local);
    }

    /// After pocketd sent tasks or the link came back: asks for what changed, and keeps a task selected as the list
    /// moves under it.
    pub(crate) fn tasks_changed(&mut self, cx: &mut Context<Self>) {
        if !self.tasks_available() {
            return;
        }
        if self.screen != crate::desktop::chrome::Screen::Bots {
            return self.leave_tasks();
        }
        self.agents.tasks.refresh(&self.outbox.local);
        if self.bot_screens.tab == Tab::Tasks
            && let Some(bot) = self.shown_bot().map(|b| b.id)
            && let Some(b) = self.agents.tasks.bots.get(&bot).filter(|b| b.listed)
        {
            let next = self.bot_screens.tasks.reselect(b, &self.agents.pending, &self.bot_screens.chat.answered);
            if next != b.selected {
                match &next {
                    Some(task) => self.agents.tasks.select(&self.outbox.local, &bot, task),
                    None => self.agents.tasks.clear_selection(&bot),
                }
            }
        }
        cx.notify();
    }

    fn filter_tasks(&mut self, filter: Option<TaskGroup>, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot().map(|b| b.id) else { return };
        self.bot_screens.tasks.menu = false;
        self.bot_screens.tasks.shown.clear();
        self.agents.tasks.open(&self.outbox.local, &bot, filter);
        self.bot_screens.tasks.watched = Some((bot, true));
        cx.notify();
    }

    fn select_task(&mut self, task: &str, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot().map(|b| b.id) else { return };
        let t = &mut self.bot_screens.tasks;
        t.reading.insert(bot.clone());
        if self.agents.tasks.bots.get(&bot).and_then(|b| b.selected.as_deref()) != Some(task) {
            t.sections.insert(bot.clone(), Section::Overview);
            t.content.set_offset(point(px(0.), px(0.)));
        }
        self.agents.tasks.select(&self.outbox.local, &bot, task);
        cx.notify();
    }

    fn show_task_section(&mut self, section: Section, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot().map(|b| b.id) else { return };
        let t = &mut self.bot_screens.tasks;
        if t.sections.insert(bot, section) != Some(section) {
            t.content.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// The task before or after the selected one in the list as it shows them.
    fn step_task(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(bot) = self.shown_bot().map(|b| b.id) else { return false };
        let Some(b) = self.agents.tasks.bots.get(&bot) else { return false };
        let Some(selected) = b.selected.as_deref() else { return false };
        let (back, next) = self.bot_screens.tasks.neighbours(b, selected);
        let Some(to) = (if forward { next } else { back }) else { return false };
        if let Some(i) = self.bot_screens.tasks.lines.iter().position(|l| matches!(l, Line::Row(i) if b.rows.get(*i).is_some_and(|r| r.task_id == to))) {
            self.bot_screens.tasks.list.scroll_to_reveal_item(i);
        }
        let reading = self.bot_screens.tasks.reading.contains(&bot);
        self.select_task(&to, cx);
        if !reading {
            self.bot_screens.tasks.reading.remove(&bot);
        }
        true
    }

    /// Up and Down walk the list while no field has the keys.
    pub(crate) fn tasks_key(&mut self, key: &Keystroke, window: &Window, cx: &mut Context<Self>) -> bool {
        if self.screen != crate::desktop::chrome::Screen::Bots || self.bot_screens.tab != Tab::Tasks || self.overlay.is_some() || key.modifiers.modified() {
            return false;
        }
        if self.bot_screens.tasks.drafts.values().any(|d| d.input.focus_handle(cx).is_focused(window)) {
            return false;
        }
        match key.key.as_str() {
            "up" => self.step_task(false, cx),
            "down" => self.step_task(true, cx),
            _ => false,
        }
    }

    /// Esc on a narrow Tasks page goes from the detail back to the list.
    pub(crate) fn escape_tasks(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(bot) = self.shown_bot().map(|b| b.id) else { return false };
        let narrow = self.bot_screens.tasks.width.get() < logic::NARROW;
        let back = self.bot_screens.tab == Tab::Tasks && narrow && self.bot_screens.tasks.reading.remove(&bot);
        if back {
            cx.notify();
        }
        back
    }

    fn task_draft(&mut self, bot: &str, task: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        let key = (bot.to_string(), task.to_string());
        let draft = self.bot_screens.tasks.drafts.entry(key.clone()).or_insert_with(|| {
            let input = cx.new(|cx| TextareaState::new(window, cx).placeholder("Add a comment…").auto_grow(1, 4).submit_on_enter(true));
            let changes = cx.subscribe_in(&input, window, move |this: &mut Desktop, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { secondary: false, .. } => this.send_task_comment(&key.0, &key.1, window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            });
            Draft { input, _changes: changes }
        });
        draft.input.clone()
    }

    /// Posts the draft as a comment: it never answers a question or starts a turn.
    fn send_task_comment(&mut self, bot: &str, task: &str, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.task_draft(bot, task, window, cx);
        let text = input.read(cx).value().to_string();
        if self.agents.tasks.post(&self.outbox.local, bot, task, &text).is_some() {
            input.update(cx, |s, cx| s.set_value("", window, cx));
            self.bot_screens.tasks.sections.insert(bot.to_string(), Section::Comments);
            self.bot_screens.tasks.scroll_to_comment = true;
        }
        cx.notify();
    }

    /// Shows `section` of `task` on `bot`'s Tasks page as capture seeded it, asking pocketd for nothing.
    pub(crate) fn capture_tasks(&mut self, bot: &str, task: &str, section: Section, cx: &mut Context<Self>) {
        self.agents.caps.push("bot.tasks.v1".into());
        self.agents.tasks.watching = Some(bot.to_string());
        self.agents.tasks.bots.entry(bot.to_string()).or_default().selected = Some(task.to_string());
        let t = &mut self.bot_screens.tasks;
        t.watched = Some((bot.to_string(), true));
        t.shown = self.agents.tasks.bots[bot].rows.iter().map(|r| r.task_id.clone()).collect();
        t.sections.insert(bot.to_string(), section);
        self.change_tab(Tab::Tasks, cx);
    }

    /// Takes a comment that failed to send back into the composer.
    fn edit_failed_comment(&mut self, bot: &str, task: &str, comment: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.agents.tasks.discard(bot, task, comment) else { return };
        let input = self.task_draft(bot, task, window, cx);
        input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx)
        });
        cx.notify();
    }
}
