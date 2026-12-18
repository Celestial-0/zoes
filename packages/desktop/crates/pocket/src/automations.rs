mod card;
mod detail;
mod editor;
mod form;
mod gallery;
pub(crate) mod glyph;
pub(crate) mod logic;
pub(crate) mod overview;
mod page;
pub(crate) mod parts;
mod side;
mod starters;
mod trigger;

use crate::composer::{Chips, ComposerEvent};
use crate::desktop::chrome::{Confirm, Screen, popup_closing};
use crate::desktop::pages;
use crate::desktop::{Desktop, caption};
use crate::modals::new_session::default_first;
use agents::automations::{Automations as Snapshot, Run};
use agents::{Decision, Permission};
use gpui_kit::*;
use logic::{after_escape, keep_open, reachable, without_wakes};
pub(crate) use side::{Project, Side};
use std::sync::Arc;

/// The popups the Automations screen opens, one at a time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Menu {
    Add,
    Project,
    Checkout,
    Branch,
    /// The ⋯ menu of the card for automation `n` in the snapshot.
    More(usize),
}

pub(crate) enum AutomationsEvent {
    CloseMenus,
    ToggleMenu(Menu),
    LoadBranches(String),
    Save,
    Toggle { id: String, enabled: bool },
    Run(String),
    AskDelete(String),
    TurnIntoBot(String),
    OpenSession(String),
    Resolve { request: String, decision: Decision },
}

pub struct Automations {
    /// The automation whose own page shows in place of the overview.
    pub(crate) open: Option<String>,
    /// The Gallery's tab; none is All.
    category: Option<starters::Category>,
    pub(crate) form: editor::Form,
    menu: Option<Menu>,
    data: Arc<Snapshot>,
    side: Side,
    chips: Option<Chips>,
    /// pocketd keeps bots, so an automation can be turned into one.
    bots: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<AutomationsEvent> for Automations {}

impl Automations {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (form, _subs) = editor::Form::new(window, cx);
        Self { open: None, category: None, form, menu: None, data: Arc::default(), side: Side::default(), chips: None, bots: false, _subs }
    }

    pub(crate) fn reset(&mut self) {
        (self.open, self.category, self.menu) = (None, None, None);
        self.form.open = false;
    }

    pub(crate) fn set(&mut self, side: Side) {
        self.side = side;
    }

    pub(crate) fn set_chips(&mut self, chips: Option<Chips>) {
        self.chips = chips;
    }

    /// Keeps the open page true to the latest snapshot.
    pub(crate) fn changed(&mut self, data: Arc<Snapshot>, bots: bool) {
        self.bots = bots;
        let data = without_wakes(data);
        self.open = keep_open(self.open.take(), &data.items);
        // A card's ⋯ menu is held by its place in the list, so it shuts once another automation takes that place.
        if let Some(Menu::More(i)) = self.menu
            && self.data.items.get(i).map(|a| &a.id) != data.items.get(i).map(|a| &a.id)
        {
            self.menu = None;
        }
        self.data = data;
    }

    pub(crate) fn set_editing(&mut self, editing: bool, cx: &mut Context<Self>) {
        if self.form.open != editing {
            self.form.open = editing;
            cx.notify();
        }
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub(crate) fn shut_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn shut(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.emit(AutomationsEvent::CloseMenus);
    }

    pub(super) fn popup(&self, id: &'static str, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        popup_closing(id, width, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(AutomationsEvent::CloseMenus)))
    }

    pub(super) fn agent_name(&self, provider: &str) -> String {
        self.side.labels.get(provider).cloned().unwrap_or_else(|| theme::provider_name(provider).into())
    }

    pub(super) fn repo_name(&self, folder: &str) -> String {
        self.side.projects.get(folder).map(|p| p.name.clone()).unwrap_or_default()
    }

    pub(super) fn repo_mark(&self, folder: &str) -> ui::Mark {
        self.side.projects.get(folder).map_or_else(|| ui::Mark::Letters(String::new()), |p| p.mark.clone())
    }

    pub(super) fn repo_tile_for(&self, folder: &str, size: f32) -> Div {
        ui::repo_tile(&self.repo_mark(folder), size, false)
    }

    pub(super) fn show(&mut self, open: Option<String>, cx: &mut Context<Self>) {
        (self.open, self.menu) = (open, None);
        cx.notify();
    }

    pub(super) fn open_index(&self) -> Option<usize> {
        self.open.as_ref().and_then(|id| self.data.items.iter().position(|a| &a.id == id))
    }

    pub(super) fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        cx.emit(AutomationsEvent::ToggleMenu(menu));
    }

    pub(crate) fn set_menu(&mut self, menu: Option<Menu>, window: &mut Window, cx: &mut Context<Self>) {
        self.form.composer.update(cx, |c, cx| c.shut_menu(cx));
        self.menu = menu;
        if menu == Some(Menu::Branch) {
            self.form.branch_search.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    pub(super) fn toggle_automation(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        cx.emit(AutomationsEvent::Toggle { id: id.to_string(), enabled });
        cx.notify();
    }

    pub(super) fn run_automation(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.emit(AutomationsEvent::Run(id.to_string()));
        cx.notify();
    }

    pub(super) fn open_run_session(&mut self, agent: &str, cx: &mut Context<Self>) {
        if !agent.is_empty() {
            cx.emit(AutomationsEvent::OpenSession(agent.to_string()));
        }
    }

    /// What a waiting run asks: the agent's pending request, else the run's own note, else `fallback`.
    pub(super) fn run_ask(&self, run: &Run, fallback: String) -> String {
        let pending = self.pending_of(run);
        pending.map(|p| p.ask()).or_else(|| Some(run.why.clone()).filter(|w| !w.is_empty())).unwrap_or(fallback)
    }

    pub(super) fn pending_of(&self, run: &Run) -> Option<&Permission> {
        self.side.asks.get(&run.agent_id).filter(|_| !run.agent_id.is_empty())
    }

    pub(crate) fn forget(&mut self, id: &str) {
        if self.open.as_deref() == Some(id) {
            self.open = None;
        }
    }
}

impl Desktop {
    pub(crate) fn open_automations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.automations_offered() {
            return;
        }
        self.close_menus(cx);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        self.screen = Screen::Automations;
        let (data, bots) = (Arc::clone(&self.agents.automations), self.bots_page_offered());
        self.automations.update(cx, |a, _| {
            a.open = None;
            a.changed(data, bots);
        });
        window.focus(&self.root, cx);
        cx.notify();
    }

    /// An automation turns into a bot only where the Bots page is on offer.
    fn bots_page_offered(&self) -> bool {
        pages::offered(&self.agents).any(|p| p.screen == Screen::Bots)
    }

    pub(crate) fn automations_changed(&mut self, cx: &mut App) {
        let (data, bots) = (Arc::clone(&self.agents.automations), self.bots_page_offered());
        self.automations.update(cx, |a, _| a.changed(data, bots));
    }

    pub(crate) fn automations_side(&self, cx: &App) -> Side {
        let a = self.automations.read(cx);
        let data = &self.agents.automations;
        let current = a.form.values(cx).folder;
        let folders = self.store.without_scratch(self.projects(cx));
        let wanted = data.items.iter().map(|x| x.folder.as_str()).chain(folders.iter().map(String::as_str)).chain(std::iter::once(current.as_str()));
        let projects = wanted
            .filter(|f| !f.is_empty())
            .map(|f| {
                let name = self.repo_name(f);
                (f.to_string(), Project { mark: self.project_mark(f, crate::util::initials(&name)), name })
            })
            .collect();
        let labels = agents::providers::IDS.into_iter().filter_map(|p| self.store.agents.label(p).map(|l| (p.to_string(), l))).collect();
        let titles = data.items.iter().filter_map(|x| self.agents.get(&x.bound).map(|s| (x.bound.clone(), s.title.clone()))).collect();
        let asks = data
            .waiting()
            .filter_map(|r| self.agents.pending.iter().find(|p| !r.agent_id.is_empty() && p.agent_id == r.agent_id))
            .map(|p| (p.agent_id.clone(), p.clone()))
            .collect();
        let folder = self.project.clone().filter(|p| !self.store.is_scratch(p)).or_else(|| folders.first().cloned()).unwrap_or_default();
        Side { labels, projects, folders, titles, asks, defaults: self.store.automations.clone(), folder, beside: self.lead_width(cx) }
    }

    fn automations_chips(&self, cx: &App) -> Option<Chips> {
        let (c, pick, project) = self.automations.read(cx).chip_inputs(cx)?;
        Some(self.composer_chips(&c, &pick, project, cx))
    }

    /// The Automations screen.
    pub(crate) fn automations_page(&mut self, cx: &mut Context<Self>) -> Div {
        let side = self.automations_side(cx);
        let chips = self.automations_chips(cx);
        let bar = self.automations.update(cx, |a, cx| {
            a.set(side);
            a.set_chips(chips);
            a.bar(cx)
        });
        let bar = bar.map(|(crumb, right)| self.detail_bar(crumb, right, cx));
        div().relative().flex_1().min_w_0().min_h_0().flex().flex_col().children(bar).child(self.automations.clone()).children(caption::corner())
    }

    pub(crate) fn on_automations_event(&mut self, _: &Entity<Automations>, ev: &AutomationsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            AutomationsEvent::CloseMenus => _ = self.close_menus(cx),
            AutomationsEvent::ToggleMenu(menu) => {
                let was = self.automations.read(cx).menu;
                self.close_menus(cx);
                self.automations.update(cx, |a, cx| a.set_menu((was != Some(*menu)).then_some(*menu), window, cx));
            }
            AutomationsEvent::LoadBranches(folder) => self.load_branches(folder.clone(), cx),
            AutomationsEvent::Save => self.save_automation(cx),
            AutomationsEvent::Toggle { id, enabled } => self.outbox.local.automation_enable(id, *enabled),
            AutomationsEvent::Run(id) => self.outbox.local.automation_run(id),
            AutomationsEvent::AskDelete(id) => self.ask_delete_automation(id.clone(), cx),
            AutomationsEvent::TurnIntoBot(id) => self.open_turn_into_bot(id, window, cx),
            AutomationsEvent::OpenSession(agent) => self.focus_agent(agent, window, cx),
            AutomationsEvent::Resolve { request, decision } => self.outbox.resolve(request, *decision),
        }
        cx.notify();
    }

    pub(crate) fn watch_automations(automations: &Entity<Automations>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let composer = automations.read(cx).form.composer.clone();
        vec![
            cx.subscribe_in(automations, window, Self::on_automations_event),
            cx.observe(automations, |_, _, cx| cx.notify()),
            cx.subscribe_in(&composer, window, |this, c, ev: &ComposerEvent, window, cx| this.composer_event(c, ev, window, cx)),
            cx.observe(&composer, |_, _, cx| cx.notify()),
        ]
    }

    pub(crate) fn ask_delete_automation(&mut self, id: String, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.ask(Confirm::DeleteAutomation(id), cx);
        cx.notify();
    }

    fn load_branches(&mut self, folder: String, cx: &mut Context<Self>) {
        if folder.is_empty() {
            return;
        }
        let (runner, dir) = (hosts::runner_for(&folder), folder.clone());
        let task = cx.background_executor().spawn(async move {
            let current = git::read(&runner, &dir, false).map(|r| r.branch).unwrap_or_default();
            let mut branches = git::dated_branches(&runner, &dir);
            default_first(&mut branches, "", &current);
            branches
        });
        cx.spawn(async move |this, cx| {
            let branches = task.await;
            this.update(cx, |d, cx| d.automations.update(cx, |a, cx| a.set_branches(folder, branches, cx))).ok();
        })
        .detach();
    }

    fn save_automation(&mut self, cx: &mut Context<Self>) {
        let v = self.automations.read(cx).form.values(cx);
        let (own, efforts) = (self.store.agents.provider(v.provider), self.launch_efforts(v.provider, &v.model));
        let v = v.settled(self.store.agents.access(), &own.model, &own.effort, &efforts);
        let Ok(draft) = v.draft() else { return };
        self.outbox.local.automation_save(draft);
        self.automations.update(cx, |a, cx| a.set_editing(false, cx));
        cx.notify();
    }

    pub(crate) fn edit_automation(&mut self, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.screen = Screen::Automations;
        let side = self.automations_side(cx);
        self.automations.update(cx, |a, cx| {
            a.set(side);
            a.edit(id, window, cx);
        });
        cx.notify();
    }

    /// Called when pocketd's caps change: an older one can't fill the screen.
    pub(crate) fn leave_unoffered_automations(&mut self) {
        self.screen = reachable(self.screen, self.agents.automations_offered());
    }

    pub(crate) fn escape_automations(&mut self, cx: &mut Context<Self>) {
        let a = self.automations.read(cx);
        let (screen, editing, open) = after_escape(self.screen, a.form.open, a.open.is_some());
        self.screen = screen;
        self.automations.update(cx, |a, cx| {
            a.set_editing(editing, cx);
            if !open {
                a.show(None, cx);
            }
        });
        cx.notify();
    }

    pub(crate) fn delete_automation(&mut self, id: &str, cx: &mut Context<Self>) {
        self.outbox.local.automation_delete(id);
        self.automations.update(cx, |a, _| a.forget(id));
    }
}
