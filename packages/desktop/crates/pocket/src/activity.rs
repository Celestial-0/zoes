mod filter_bar;
mod head;
mod logic;
mod motion;
mod page;
mod panel;
mod row;
mod side;

use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use crate::git_ui::pull_requests::glyph as pr_glyph;
use crate::handoff::THIS_MAC;
use crate::status::{self, Status};
use crate::util::drawn_cards;
use agents::Decision;
use git::github::PrState;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
pub(crate) use logic::Menu;
use logic::{
    Anchor, Col, Entry, Escape, Filters, Grouped, Item, RowFit, anchor, entries, escape, find, marks_seen, note, opens_preview, rest_note, retry_prompt, values,
};
use motion::Motion;
use side::{Drawer, Extra, PrTag, Side};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Instant;

const OVERDRAW: f32 = 400.;
const HEAD_HEIGHT: f32 = 36.;

#[derive(Clone)]
pub(crate) enum ActivityEvent {
    Changed,
    /// A row was drawn before `Desktop` gathered its extras.
    WantsExtras,
    OpenMenu(Menu),
    CloseMenus,
    Preview(String),
    Open(String),
    Reply {
        id: String,
        text: String,
    },
    Answer {
        request: String,
        decision: Decision,
    },
    AnswerQuestion {
        request: String,
        question: String,
        label: String,
    },
    Retry(String),
    Seen(String),
    SeenAll(Vec<String>),
    CreatePr(String),
    OpenPr {
        id: String,
        url: String,
    },
}

pub struct Activity {
    pub(crate) previewed: Option<String>,
    filters: Filters,
    pub(crate) menu: Option<Menu>,
    grouped: Grouped,
    /// The groups folded by a click on their head.
    folded: HashSet<Col>,
    entries: Vec<Entry>,
    list: ListState,
    /// Read from the list's width before it draws: its rows can't, while it lays them out.
    fit: RowFit,
    /// The preview sat beside the list last frame, rather than over it.
    docked: bool,
    /// Shared with the rows' prepaint, which says where each was drawn.
    motion: Rc<RefCell<Motion>>,
    search: Entity<InputState>,
    reply: Entity<InputState>,
    side: Side,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ActivityEvent> for Activity {}

impl Activity {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions"));
        let reply = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe(&search, |this, s, _: &InputEvent, cx| {
                this.filters.query = s.read(cx).value().to_string();
                cx.emit(ActivityEvent::Changed);
                cx.notify();
            }),
            cx.subscribe_in(&reply, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.send_reply(window, cx);
                }
            }),
        ];
        Self {
            previewed: None,
            filters: Filters::default(),
            menu: None,
            grouped: Grouped::default(),
            folded: HashSet::new(),
            entries: entries(&Default::default(), &HashSet::new()),
            list: ListState::new(logic::COLS.len(), ListAlignment::Top, px(OVERDRAW)),
            fit: logic::row_fit(0.),
            docked: false,
            motion: Rc::default(),
            search,
            reply,
            side: Side::default(),
            _subs: subs,
        }
    }

    pub(crate) fn item(&self, id: &str) -> Option<&Item> {
        self.grouped.item(id)
    }

    pub(crate) fn summary(&self) -> String {
        self.grouped.summary.clone()
    }

    pub(crate) fn values(&self, menu: Menu) -> Vec<(String, usize)> {
        values(&self.grouped.items, menu)
    }

    pub(crate) fn wanted(&self) -> Vec<&Item> {
        let list = &self.list;
        let range = drawn_cards(list.logical_scroll_top().item_ix, f32::from(list.viewport_bounds().size.height), OVERDRAW, HEAD_HEIGHT, self.entries.len());
        let drawn = self.entries[range].iter().filter_map(|e| match e {
            Entry::Row(i) => self.grouped.items.get(*i),
            Entry::Head(_) => None,
        });
        drawn.chain(self.previewed.as_deref().and_then(|id| self.grouped.item(id))).collect()
    }

    fn fold(&mut self, col: Col, cx: &mut Context<Self>) {
        logic::fold(&mut self.folded, col, self.grouped.columns[col as usize].len());
        self.relist(self.top());
        cx.emit(ActivityEvent::Changed);
        cx.notify();
    }

    /// The line at the top of the list.
    fn top(&self) -> Option<Anchor> {
        anchor(&self.entries, &self.grouped.items, self.list.logical_scroll_top().item_ix)
    }

    /// Lays the list out again with `top` still at its top, or where it was scrolled to once `top` is gone.
    fn relist(&mut self, top: Option<Anchor>) {
        let offset = self.list.logical_scroll_top();
        self.entries = entries(&self.grouped.columns, &self.folded);
        let item_ix = top.and_then(|a| find(&self.entries, &self.grouped.items, &a)).unwrap_or(offset.item_ix);
        self.list.reset(self.entries.len());
        self.list.scroll_to(ListOffset { item_ix, ..offset });
    }

    pub(crate) fn set(&mut self, side: Side) {
        self.side = side;
    }

    pub(crate) fn open(&mut self) {
        self.previewed = None;
        self.motion.borrow_mut().clear();
    }

    pub(crate) fn leave(&mut self) {
        self.previewed = None;
    }

    /// Picks `value` in `menu`, or lets go of it when it was picked.
    pub(crate) fn pick(&mut self, menu: Menu, value: &str) {
        self.filters.toggle(menu, value);
    }

    pub(crate) fn show(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = Some(menu);
        cx.notify();
    }

    pub(crate) fn escape(&mut self, window: &Window, cx: &App) -> Escape {
        let typing = self.search.focus_handle(cx).is_focused(window) || self.reply.focus_handle(cx).is_focused(window);
        let esc = escape(typing, self.previewed.is_some());
        if esc == Escape::ClosePreview {
            self.previewed = None;
        }
        esc
    }

    pub(crate) fn preview(&mut self, id: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.reply.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.set_placeholder(format!("Reply to {to}…"), window, cx);
        });
        self.previewed = Some(id.to_string());
        cx.notify();
    }

    /// Sends what the drawer's reply field holds to the previewed session.
    fn send_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).value().trim().to_string();
        let Some(id) = self.previewed.clone().filter(|_| !text.is_empty()) else { return };
        cx.emit(ActivityEvent::Reply { id, text });
        self.reply.update(cx, |s, cx| s.set_value("", window, cx));
    }

    pub(crate) fn gather(&mut self, items: Vec<Item>) -> Option<String> {
        self.regroup(items);
        self.grouped.ended_in_view(self.previewed.as_deref())
    }

    fn regroup(&mut self, items: Vec<Item>) {
        let before = self.grouped.places();
        let top = self.top();
        if !self.grouped.take(items, &self.filters) {
            return;
        }
        self.motion.borrow_mut().shift(&before, &self.grouped.places(), Instant::now());
        self.relist(top);
        self.previewed = self.grouped.keep(self.previewed.take());
    }
}

impl Desktop {
    pub(crate) fn open_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        self.activity.update(cx, |a, _| a.open());
        self.screen = Screen::Activity;
        self.activity_changed(cx);
        window.focus(&self.root, cx);
        cx.notify();
    }

    pub(crate) fn leave_activity(&mut self, cx: &mut Context<Self>) {
        self.activity.update(cx, |a, _| a.leave());
        self.screen = Screen::Sessions;
        cx.notify();
    }

    pub(crate) fn escape_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.activity.update(cx, |a, cx| a.escape(window, cx)) {
            Escape::LeaveSearch => window.focus(&self.root, cx),
            Escape::ClosePreview => {}
            Escape::LeavePage => self.leave_activity(cx),
        }
        cx.notify();
    }

    pub(crate) fn on_activity_event(&mut self, _: &Entity<Activity>, ev: &ActivityEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            ActivityEvent::Changed => {
                self.activity_changed(cx);
                cx.notify();
            }
            ActivityEvent::OpenMenu(menu) => {
                self.close_menus(cx);
                self.activity.update(cx, |a, cx| a.show(*menu, cx));
            }
            ActivityEvent::WantsExtras => cx.notify(),
            ActivityEvent::CloseMenus => {
                self.close_menus(cx);
                cx.notify();
            }
            ActivityEvent::Preview(id) => self.preview_session(id, window, cx),
            ActivityEvent::Open(id) => self.open_previewed(id, window, cx),
            ActivityEvent::Reply { id, text } => {
                self.outbox.prompt(id, text);
                cx.notify();
            }
            ActivityEvent::Answer { request, decision } => self.answer_pending(request, *decision, cx),
            ActivityEvent::AnswerQuestion { request, question, label } => self.answer_question(request, question, label, cx),
            ActivityEvent::Retry(id) => self.retry_turn(id, cx),
            ActivityEvent::Seen(id) => self.mark_seen(id, cx),
            ActivityEvent::SeenAll(ids) => {
                self.outbox.seen(ids);
                cx.notify();
            }
            ActivityEvent::CreatePr(id) => self.create_pr_for(id, window, cx),
            ActivityEvent::OpenPr { id, url } => self.open_pr_link(id, url.clone(), window, cx),
        }
    }

    /// Previews the session, or closes the preview when it is the one shown.
    pub(crate) fn preview_session(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.activity.read(cx).previewed.as_deref() == Some(id) {
            self.activity.update(cx, |a, _| a.leave());
            cx.notify();
            return;
        }
        if marks_seen(self.agents.get(id).and_then(Status::of)) {
            self.outbox.seen(&[id.to_string()]);
        }
        let to = self.agents.get(id).map(|a| row::agent_short(&a.provider)).unwrap_or_default();
        self.activity.update(cx, |a, cx| a.preview(id, &to, window, cx));
        cx.notify();
    }

    fn mark_seen(&mut self, id: &str, cx: &mut Context<Self>) {
        self.outbox.seen(&[id.to_string()]);
        cx.notify();
    }

    /// The prompt that started the session's last turn, when it can be sent again.
    pub(crate) fn activity_last_prompt(&self, id: &str) -> Option<String> {
        retry_prompt(&self.agents.get(id)?.recap).map(String::from)
    }

    /// Sends the failed turn's prompt again.
    pub(crate) fn retry_turn(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(prompt) = self.activity_last_prompt(id) {
            self.outbox.prompt(id, &prompt);
        }
        cx.notify();
    }

    pub(crate) fn answer_question(&mut self, request: &str, question: &str, label: &str, cx: &mut Context<Self>) {
        if self.agents.pending.iter().any(|p| p.request_id == request) {
            self.outbox.answer(request, &[(question.to_string(), label.to_string())].into());
        }
        cx.notify();
    }

    /// Opens the session with the PR composer up, as the Board's Create PR does.
    fn create_pr_for(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_agent(id, window, cx);
        self.open_pr_composer(window, cx);
    }

    /// Opens the session's PR, or a check's log, where Settings say; an in-app tab opens in the session, so it goes there first.
    fn open_pr_link(&mut self, id: &str, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.git.in_app {
            self.open_previewed(id, window, cx);
        }
        self.open_pr(url, window, cx);
    }

    /// Keeps the preview when the session has no place to open in.
    fn open_previewed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_agent(id, window, cx);
        if self.screen != Screen::Activity {
            self.activity.update(cx, |a, _| a.leave());
        }
    }

    /// ↵ or ⌘↵ opens the previewed session, unless a field has the keyboard.
    pub(crate) fn activity_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let opens = opens_preview(&key.key, !key.modifiers.modified(), key.modifiers == Modifiers::command());
        if self.screen != Screen::Activity || self.overlay.is_some() || self.activity.read(cx).menu.is_some() || !self.root.is_focused(window) || !opens {
            return false;
        }
        let Some(id) = self.activity.read(cx).previewed.clone() else { return false };
        self.open_previewed(&id, window, cx);
        true
    }

    /// Off the screen nothing reads the columns; opening it regroups.
    pub(crate) fn activity_changed(&mut self, cx: &mut Context<Self>) {
        if self.screen == Screen::Activity {
            let items = self.activity_items(cx);
            if let Some(id) = self.activity.update(cx, |a, _| a.gather(items)) {
                self.outbox.seen(&[id]);
            }
        }
    }

    pub(crate) fn activity_side(&self, cx: &App) -> Side {
        let a = self.activity.read(cx);
        let extras = a
            .wanted()
            .into_iter()
            .map(|item| {
                let tree = self.prs.get(&item.tree);
                let repo = self.repos.get(&item.tree).filter(|r| !r.files.is_empty());
                let ask = (item.col() == logic::Col::NeedsYou && !item.failed()).then(|| self.agents.pending.iter().find(|p| p.agent_id == item.id).cloned());
                let extra = Extra {
                    mark: self.project_mark(&item.project, ui::mark_letter(&item.project_name)),
                    pr: tree.map(|pr| PrTag { glyph: pr_glyph(pr), word: pr_word(pr), number: pr.number }),
                    diff: repo.map(|r| r.totals),
                    ask: ask.flatten(),
                    retry: item.failed() && self.activity_last_prompt(&item.id).is_some(),
                };
                (item.id.clone(), extra)
            })
            .collect();
        let names = a
            .menu
            .into_iter()
            .flat_map(|menu| a.values(menu).into_iter().map(move |(value, _)| (menu, value)))
            .map(|(menu, value)| {
                let name = match menu {
                    Menu::Project => self.repo_name(&value),
                    Menu::Agent => self.agent_name(&value),
                    Menu::Host if value == THIS_MAC => channel::this_machine!().to_string(),
                    Menu::Host => self.host_name(&value),
                };
                (value, name)
            })
            .collect();
        let drawer = a.previewed.as_deref().and_then(|id| a.item(id)).map(|item| Drawer {
            recap: self.agents.get(&item.id).map(|a| a.recap.clone()).unwrap_or_default(),
            files: self
                .repos
                .get(&item.tree)
                .filter(|r| !r.files.is_empty())
                .map(|r| r.files.iter().take(side::FILES_SHOWN).map(|f| (f.path.clone(), f.added, f.removed)).collect()),
            pr: self.prs.get(&item.tree).cloned(),
        });
        Side { extras, observe_only: self.agents.observe_only(), names, drawer }
    }

    /// Every session with a terminal, as the page shows it.
    fn activity_items(&self, cx: &App) -> Vec<Item> {
        let projects = self.projects(cx);
        crate::status::listed(&self.agents.list)
            .into_iter()
            .filter_map(|a| {
                let cwd = &self.terminals.read(cx).sessions.get(&a.terminal_id)?.info.cwd;
                let project = self.agent_project(a, cwd, &projects).cloned().unwrap_or_else(|| cwd.clone());
                let tree = self.worktree_of(cwd);
                let status = Status::of(a);
                let pr = tree.and_then(|w| self.prs.get(&w.path)).filter(|pr| pr.state == PrState::Open);
                let changed = tree.and_then(|w| self.repos.get(&w.path)).is_some_and(|r| !r.files.is_empty());
                let pending = self.agents.pending.iter().find(|p| p.agent_id == a.id).map(|p| p.ask());
                let note = match status {
                    Some(Status::Idle) | None => rest_note(status, pr.map(|pr| pr.draft), changed).to_string(),
                    _ => note(a, status, pending),
                };
                Some(Item {
                    id: a.id.clone(),
                    status,
                    pr_open: pr.is_some(),
                    at: a.updated_at,
                    title: status::title(a),
                    project_name: self.repo_name(&project),
                    project,
                    branch: tree.map(|w| w.branch.clone()).unwrap_or_default(),
                    host: hosts::host_of(cwd).unwrap_or(THIS_MAC).to_string(),
                    tree: tree.map(|w| w.path.clone()).unwrap_or_default(),
                    provider: a.provider.clone(),
                    note,
                })
            })
            .collect()
    }
}

/// The word a row's PR pill reads.
fn pr_word(pr: &git::github::Pr) -> &'static str {
    match pr.state {
        PrState::Merged => "Merged",
        PrState::Closed => "Closed",
        PrState::Open if pr.draft => "Draft",
        PrState::Open => "Open",
    }
}
