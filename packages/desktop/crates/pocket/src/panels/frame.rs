use super::tab_face::Lead;
use super::top_bar::Face;
use super::{Panels, PanelsEvent};
use crate::desktop::Desktop;
use crate::desktop::chrome::{Overlay, observe_banner};
use crate::explorer::preview::relative;
use gpui_kit::*;
use std::collections::HashMap;
use std::rc::Rc;
use workspace::tree::{Pane, PaneId};
use workspace::{Doc, Panel, Place, Tab};

pub(crate) struct Frame {
    /// The side panel beside the framed panes, pushing them aside.
    pub(super) side: Option<AnyElement>,
    pub(super) tree: String,
    pub(super) bar: BarFrame,
    /// What a washed space fills the framed pane area with.
    pub(super) fill: Option<Hsla>,
    pub(super) banner: Option<Div>,
    pub(super) ghost: Option<Lead>,
    pub(super) draw: Drawing,
}

pub(crate) struct Drawing {
    pub(super) panes: HashMap<PaneId, Dress>,
    /// Whether the seams between panes may be dragged: not under an overlay, which they would steal clicks from.
    pub(super) seams: bool,
    pub(super) menus: Menus,
}

pub(crate) struct BarFrame {
    pub(super) at: usize,
    pub(super) closable: bool,
    pub(super) tabs: Vec<Face>,
    pub(super) pad: f32,
    pub(super) toggle: Option<Stateful<Div>>,
    /// The side panel's toggle, at the bar's right end.
    pub(super) side_toggle: AnyElement,
    /// The tabs can be neither switched nor dragged: the New session page's lone tab stands for no workspace.
    pub(super) fixed: bool,
}

pub(crate) type Press = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
pub(crate) type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The file a panel previews beside its list, shown as a tab after the panel's own.
pub(crate) struct Mirror {
    pub(super) doc: Doc,
    pub(super) lead: Lead,
    /// Closes the preview.
    pub(super) close: Click,
    /// Opens the file in a tab of its own.
    pub(super) keep: Click,
}

/// What a pane's strip shows: its tabs, then the file its panel previews.
pub(crate) struct Faces {
    pub(super) tabs: Vec<TabFace>,
    pub(super) mirror: Option<Mirror>,
}

pub(crate) struct Dress {
    pub(super) body: Body,
    pub(super) tabs: Faces,
    pub(super) arriving: Option<String>,
    /// Holds only a chat with nothing sent yet, so it shows no strip.
    pub(super) bare: bool,
    /// The shown session's strip, at the tab bar's right end.
    pub(super) session: Option<AnyElement>,
    /// Focuses the pane before the press reaches what is under it.
    pub(super) press: Press,
}

pub(crate) enum Body {
    Page(AnyElement),
    Empty,
}

pub(crate) struct TabFace {
    pub(super) lead: Lead,
    pub(super) closable: bool,
}

#[derive(Default)]
pub(crate) struct Menus {
    pub(super) new_tab: Option<NewTab>,
    pub(super) actions: Option<TabFile>,
    pub(super) top: Option<TopActions>,
}

pub(crate) struct NewTab {
    pub(super) panels: Vec<PanelRow>,
}

#[derive(Clone)]
pub(crate) struct PanelRow {
    pub(super) panel: Panel,
    /// A single panel already open in the workspace, which the row shows rather than opens.
    pub(super) open: bool,
    pub(super) count: usize,
    /// The lines added and removed across the changed files, on the Changes row.
    pub(super) diff: Option<(usize, usize)>,
    /// The shortcut that toggles it, as the keymap holds it now.
    pub(super) key: Option<String>,
}

#[derive(Default)]
pub(crate) struct TabFile(pub(super) Option<(String, String)>);

pub(crate) struct TopActions {
    pub(super) agent: String,
    pub(super) fork: bool,
}

impl Desktop {
    pub(crate) fn panels_view(&mut self, tree: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let shown: Vec<Pane<Tab>> = {
            let t = &self.workspaces.read(cx)[tree].tree;
            match t.zoomed.and_then(|z| t.pane(z)).filter(|_| !self.panels.read(cx).flipping()) {
                Some(p) => vec![p.clone()],
                None => t.panes().into_iter().cloned().collect(),
            }
        };
        let panes = shown.iter().map(|pane| (pane.id, self.dress(tree, pane, window, cx))).collect();
        let (pad, toggle) = self.bar_start(6., cx);
        let bar = self.bar_frame(tree, pad, toggle, cx);
        let ghost = self.panels.read(cx).ghost_tab(cx).map(|tab| self.tab_lead(&tab, false, true, cx));
        let frame = Frame {
            side: self.side_panel_view(None, window, cx),
            tree: tree.to_string(),
            bar,
            fill: None,
            banner: self.agents.observe_only().then(observe_banner),
            ghost,
            draw: Drawing { panes, seams: self.overlay.is_none(), menus: self.panel_menus(cx) },
        };
        self.panels.update(cx, |p, cx| p.view(frame, window, cx))
    }

    /// The New session form, framed as a session's panes are, under a tab for the session it starts.
    pub(crate) fn new_session_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let bar = self.new_session_bar(cx);
        let side = self.side_panel_view(None, window, cx);
        let form = self.new_form.clone().into_any_element();
        self.panels.update(cx, |p, cx| p.page(bar, None, side, form, window, cx))
    }

    fn dress(&mut self, tree: &str, pane: &Pane<Tab>, window: &mut Window, cx: &mut Context<Self>) -> Dress {
        let p = pane.id;
        let focused = self.workspaces.read(cx)[tree].tree.focused == p;
        let tabs = self.tab_faces(tree, pane, cx);
        let arriving = match pane.active() {
            Some(Tab::Term(t)) => self.summary(t).map(|a| a.id.clone()),
            _ => None,
        };
        let body = self.pane_body(p, focused, pane.active().cloned(), window, cx);
        // After the body, which makes a new chat's view, so a fresh chat is bare from its first frame.
        let bare = super::bare(&pane.tabs, |t| self.fresh_chat(t, cx));
        let session = match pane.active() {
            Some(Tab::Term(t)) => {
                self.summary(t).map(|a| a.id.clone()).and_then(|a| self.delegated_panel(&a, window, cx)).map(|v| v.update(cx, |v, cx| v.trigger(cx)))
            }
            _ => None,
        };
        let tabs = Faces { tabs, mirror: self.mirror(pane, cx) };
        Dress { body, tabs, arriving, bare, session, press: Box::new(cx.listener(move |this, _: &MouseDownEvent, window, cx| this.focus_panel(p, window, cx))) }
    }

    /// The file the panel `active` previews beside its list, if it shows one.
    fn mirror(&self, pane: &Pane<Tab>, cx: &mut Context<Self>) -> Option<Mirror> {
        let (doc, close): (Doc, Click) = match pane.active()? {
            Tab::Panel(Panel::Changes) => {
                let changes = self.changes.read(cx);
                let (path, at) = changes.preview.as_ref().filter(|_| changes.mode != crate::git_ui::diff::detail::Mode::Narrow)?;
                let doc = crate::git_ui::changes::detail::doc(path, at)?;
                (doc, Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.changes.update(cx, |c, cx| c.close_preview(cx)))))
            }
            Tab::Panel(Panel::Files) => {
                let path = self.explorer.read(cx).preview.path.clone()?;
                (Doc::File(path), Rc::new(cx.listener(|this, _: &ClickEvent, _, cx| this.explorer.update(cx, |e, cx| e.close_preview(cx)))))
            }
            _ => return None,
        };
        let tab = Tab::Doc(doc.clone());
        if pane.tabs.contains(&tab) {
            return None;
        }
        let lead = self.tab_lead(&tab, true, true, cx);
        let kept = doc.clone();
        let keep = Rc::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_doc(kept.clone(), true, cx)));
        Some(Mirror { doc, lead, close, keep })
    }

    fn tab_faces(&self, tree: &str, pane: &Pane<Tab>, cx: &App) -> Vec<TabFace> {
        let preview = self.workspaces.read(cx)[tree].preview.clone();
        let observe = self.agents.observe_only();
        pane.tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| {
                let doc = match tab {
                    Tab::Doc(d) => Some(d),
                    Tab::Term(_) | Tab::Web(_) | Tab::Panel(_) => None,
                };
                let closable = match tab {
                    Tab::Term(id) => self.terminals.read(cx).may_close(id, observe),
                    Tab::Doc(_) | Tab::Web(_) | Tab::Panel(_) => true,
                };
                TabFace { lead: self.tab_lead(tab, doc.is_some() && doc == preview.as_ref(), i == pane.active, cx), closable }
            })
            .collect()
    }

    fn pane_body(&mut self, p: PaneId, focused: bool, tab: Option<Tab>, window: &mut Window, cx: &mut Context<Self>) -> Body {
        Body::Page(match tab {
            Some(Tab::Term(id)) => {
                let id = self.delegated_term(&id);
                if self.chat_shown(&id) { self.chat_view(&id, window, cx) } else { self.term_body(&id, focused, window, cx) }.into_any_element()
            }
            Some(Tab::Doc(doc @ Doc::File(_))) if self.loaded(p, &doc, cx) => self.file_view(p, cx).into_any_element(),
            Some(Tab::Doc(doc @ (Doc::Diff(_) | Doc::CommitFile { .. } | Doc::PrFile { .. } | Doc::CompareFile { .. }))) if self.loaded(p, &doc, cx) => {
                self.diff_view(p, cx)
            }
            Some(Tab::Doc(doc @ Doc::Commit(_))) if self.loaded(p, &doc, cx) => self.commit_view(p, cx).into_any_element(),
            Some(Tab::Web(id)) => self.browser_view(p, id, window, cx).into_any_element(),
            Some(Tab::Panel(panel)) => self.panel_body(panel, cx),
            Some(Tab::Doc(_)) => div().flex_1().into_any_element(),
            None => return Body::Empty,
        })
    }

    /// What a panel's tab shows.
    fn panel_body(&mut self, panel: Panel, cx: &mut Context<Self>) -> AnyElement {
        let body = match panel {
            Panel::Sessions => self.sessions_view(cx).into_any_element(),
            Panel::Files => self.explorer_view(cx).into_any_element(),
            Panel::Changes => self.changes_list(cx).into_any_element(),
            Panel::PullRequest => self.pr.clone().into_any_element(),
            Panel::Browser | Panel::Terminal | Panel::Simulator => div().into_any_element(),
        };
        div().w_full().flex_1().min_h_0().flex().flex_col().child(body).into_any_element()
    }

    /// Whether terminal `t` shows a chat with nothing sent yet.
    fn fresh_chat(&self, t: &str, cx: &App) -> bool {
        let t = self.delegated_term(t);
        let Some(a) = self.summary(&t).filter(|_| self.chat_shown(&t)) else { return false };
        self.chats.views.get(&a.id).is_some_and(|v| v.read(cx).session().transcript.turns.is_empty())
            && self.creates.read(cx).unsent(&a.id, &t, std::time::Instant::now()).is_none()
    }

    fn panel_menus(&self, cx: &App) -> Menus {
        let (menu, actions, top) = {
            let p = self.panels.read(cx);
            (p.menu, p.actions.clone(), p.top_actions.clone())
        };
        Menus {
            new_tab: menu.map(|_| self.new_tab_rows(cx)),
            actions: actions.map(|(_, tab, _)| self.tab_file(&tab, cx)),
            top: top.and_then(|(agent, _)| self.top_actions_rows(agent)),
        }
    }

    fn new_tab_rows(&self, cx: &App) -> NewTab {
        let tree = self.place(cx).and_then(|t| self.workspaces.read(cx).get(&t));
        let held = |panel: Panel| tree.is_some_and(|w| w.panel_tab(panel).is_some());
        NewTab {
            panels: super::tab_menu::menu_panels("")
                .into_iter()
                .map(|panel| PanelRow {
                    panel,
                    open: panel.is_tab() && held(panel),
                    count: self.panel_count(panel, cx),
                    diff: self.repo(cx).filter(|r| panel == Panel::Changes && !r.files.is_empty()).map(|r| r.totals),
                    key: crate::settings::hint(&crate::actions::TogglePanel(panel.key()), cx),
                })
                .collect(),
        }
    }

    fn tab_file(&self, tab: &Tab, cx: &App) -> TabFile {
        let path = match tab {
            Tab::Doc(Doc::File(p)) => Some(p.clone()),
            Tab::Doc(Doc::Diff(p) | Doc::CommitFile { path: p, .. } | Doc::PrFile { path: p, .. } | Doc::CompareFile { path: p, .. }) => {
                self.cwd(cx).map(|cwd| format!("{cwd}/{p}"))
            }
            _ => None,
        };
        TabFile(path.map(|path| {
            let rel = relative(&path, &self.explore_root(cx).unwrap_or_default());
            (path, rel)
        }))
    }

    fn top_actions_rows(&self, agent: String) -> Option<TopActions> {
        let s = self.agents.get(&agent)?;
        let fork = self.chat_shown(&s.terminal_id) && self.can_fork(s);
        Some(TopActions { agent, fork })
    }

    /// Closes every tab of `pane` but tab `keep`, highest index first so the rest keep theirs, stopping at the first that asks to be confirmed.
    fn close_others(&mut self, pane: PaneId, keep: usize, cx: &mut Context<Self>) {
        let count =
            |this: &Self, cx: &App| this.place(cx).and_then(|t| this.workspaces.read(cx).get(&t)?.tree.pane(pane).map(|p| p.tabs.len())).unwrap_or_default();
        for i in (0..count(self, cx)).rev().filter(|i| *i != keep) {
            let before = count(self, cx);
            self.close_tab(pane, i, cx);
            if count(self, cx) == before {
                return;
            }
        }
    }

    pub(crate) fn on_panels_event(&mut self, _: &Entity<Panels>, ev: &PanelsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            PanelsEvent::Select { pane, tab, pin } => {
                self.select_tab(*pane, *tab, window, cx);
                if let Some(doc) = pin {
                    self.pin_doc(doc, cx);
                }
            }
            PanelsEvent::Close(pane, i) => self.close_tab(*pane, *i, cx),
            PanelsEvent::CloseOthers(pane, i) => {
                self.close_others(*pane, *i, cx);
                cx.notify();
            }
            PanelsEvent::Grab(pane, i) => {
                self.select_tab(*pane, *i, window, cx);
                self.freeze_pages(window, cx);
            }
            PanelsEvent::Freeze => self.freeze_pages(window, cx),
            PanelsEvent::TabMenu(pane, tab, at) => {
                self.close_menus(cx);
                self.panels.update(cx, |p, _| p.actions = Some((*pane, tab.clone(), *at)));
                cx.notify();
            }
            PanelsEvent::TopMenu(agent, at) => {
                self.close_menus(cx);
                self.panels.update(cx, |p, _| p.top_actions = Some((agent.clone(), *at)));
                cx.notify();
            }
            PanelsEvent::NewTabMenu => self.row_menu = None,
            PanelsEvent::Panel(panel, place) => self.pick_panel(*panel, self.beside_chat(*place, cx), window, cx),
            PanelsEvent::Tool(panel, pane) => self.pick_tool(*panel, *pane, window, cx),
            PanelsEvent::Place(panel, to) => {
                self.drop_panel(*panel, *to, window, cx);
                self.show_placed(window, cx);
            }
            PanelsEvent::NewSession => {
                let on_tree = self.screen == crate::desktop::chrome::Screen::Sessions && !self.new_form.read(cx).shown();
                match self.place(cx).filter(|_| on_tree) {
                    Some(tree) => self.start_here_action(tree, window, cx),
                    None => self.start_session_action(window, cx),
                }
            }
            PanelsEvent::Ask(prompt) => self.new_session(Some(prompt.clone()), false, window, cx),
            PanelsEvent::Fork(agent) => {
                self.fork_session(agent, Some(Place::Top), cx);
                cx.notify();
            }
            PanelsEvent::TopSwitch(i) if self.new_form.read(cx).shown() => {
                self.leave_new_session(window, cx);
                self.switch_top(*i, window, cx);
            }
            PanelsEvent::TopSwitch(i) => self.switch_top(*i, window, cx),
            // With the form up, the last top tab is the New session page's.
            PanelsEvent::TopClose(i) if self.new_form.read(cx).shown() && *i < self.tops_behind_new_session(cx) => self.close_top(*i, cx),
            PanelsEvent::TopClose(_) if self.new_form.read(cx).shown() => self.leave_new_session(window, cx),
            PanelsEvent::TopClose(i) => self.close_top(*i, cx),
            PanelsEvent::Moved => {
                self.show_placed(window, cx);
                self.save_soon(cx);
                cx.notify();
            }
            PanelsEvent::Shown => self.show_placed(window, cx),
            PanelsEvent::Changed => {
                self.save_soon(cx);
                cx.notify();
            }
        }
    }

    /// Points keys at the focused pane's terminal, and forgets what closed panes held.
    pub(crate) fn sync_panels(&mut self, cx: &mut App) {
        self.terminal.forget_panes(|id| self.terminals.read(cx).sessions.get(id).is_some());
        let Some(tree) = self.session_tree(cx) else {
            self.panels.update(cx, |p, _| p.hide());
            return;
        };
        let (at, focused, live, drawn, zoomed) = self.workspace(&tree, cx, |w| {
            let focused = match w.tree.focused().active() {
                Some(Tab::Term(id)) => Some(id.clone()),
                _ => None,
            };
            let live: Vec<PaneId> = w.tree.panes().iter().map(|p| p.id).collect();
            let drawn: Vec<PaneId> = w.tree.drawn().iter().map(|p| p.id).collect();
            (w.at, focused, live, drawn, w.tree.zoomed)
        });
        self.terminal.focused = focused.map(|id| self.delegated_term(&id));
        let creating = self.shown_create(cx).is_some();
        self.panels.update(cx, |p, _| p.sync(tree, at, live, &drawn, zoomed, creating));
    }

    /// Moves the focus to pane `p`, and the keys with it.
    pub(super) fn focus_panel(&mut self, p: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else { return };
        if self.workspace(&tree, cx, |w| w.tree.focused == p) {
            return;
        }
        self.release_page(cx);
        let active = self.workspace(&tree, cx, |w| {
            w.tree.focus(p);
            w.tree.focused().active().cloned()
        });
        match active {
            Some(Tab::Term(id)) => self.focus_chat_or_terminal(id, window, cx),
            Some(Tab::Web(_)) => window.focus(&self.browsers.focus, cx),
            Some(Tab::Doc(_) | Tab::Panel(_)) | None => window.focus(&self.root, cx),
        }
        self.save_soon(cx);
        cx.notify();
    }

    pub(crate) fn open_more(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.panels.read(cx).more.clone().update(cx, |m, cx| m.open_at(at, cx));
        self.close_menus(cx);
        self.overlay = Some(Overlay::More);
        cx.notify();
    }

    /// Shows what worktree `tree`'s focused pane shows, once its panes have moved.
    fn show_focused(&mut self, tree: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (focused, active) = self.workspace(tree, cx, |w| (w.tree.focused, w.tree.focused().active));
        self.select_tab(focused, active, window, cx);
        self.load_active(cx);
    }

    pub(super) fn show_placed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tree) = self.place(cx) {
            self.show_focused(&tree, window, cx);
        }
    }
}
