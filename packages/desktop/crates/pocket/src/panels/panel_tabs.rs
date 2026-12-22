use super::min_w;
use super::tools::{ToolTarget, corner, tool_target};
use crate::actions::TogglePanel;
use crate::desktop::Desktop;
use gpui_kit::*;
use workspace::tree::{Edge, PaneId, Rect, Target};
use workspace::{Panel, Place, Pressed, Tab};

impl Desktop {
    /// Brings `panel` into view for something that asks for it: shown where it is, else opened beside the focused pane.
    pub(crate) fn show_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else { return };
        let (bounds, chats) = self.panels.read(cx).room();
        self.workspace(&tree, cx, |w| {
            let room = w.tree.can_split(w.tree.focused, Edge::Right, bounds, |p| min_w(&chats, p.id, panel == Panel::Sidechat));
            w.reveal_panel(panel, room);
        });
        self.panel_opened(panel, cx);
        self.save_soon(cx);
        cx.notify();
    }

    /// Whether `panel` is the tab its pane shows, in the worktree on screen.
    pub(crate) fn panel_shown(&self, panel: Panel, cx: &App) -> bool {
        self.place(cx).and_then(|t| self.workspaces.read(cx).get(&t)).is_some_and(|w| w.panel_shown(panel))
    }

    fn panel_opened(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if panel == Panel::Changes {
            self.refresh_graph(cx);
            self.load_compare(cx);
        }
    }

    /// A ⌥⌘ key. Sessions, Files, Changes and the pull request toggle their tab; a browser or a terminal is focused where it is, else opened in the focused pane, never closed, since a terminal may hold a running program.
    pub(crate) fn toggle_panel(&mut self, a: &TogglePanel, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(panel), Some(tree)) = (Panel::from_key(a.0), self.panel_tree(cx)) else { return };
        if panel.is_tab() {
            let pressed = self.workspace(&tree, cx, |w| w.press_panel(panel));
            match pressed {
                Pressed::Shown(pane, i) => {
                    self.select_tab(pane, i, window, cx);
                    self.panel_opened(panel, cx);
                }
                Pressed::Closed => self.load_active(cx),
            }
            self.save_soon(cx);
            cx.notify();
            return;
        }
        if panel == Panel::Sidechat {
            return self.new_sidechat(cx);
        }
        let here = self.focused_pane(cx);
        self.focus_or_open(panel, Place::Pane(Some(here)), window, cx);
    }

    /// A browser, a terminal or the Simulator: focused where one is, else opened at `place`.
    fn focus_or_open(&mut self, panel: Panel, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else { return };
        let tabs = self.workspace(&tree, cx, |w| {
            w.tree.panes().into_iter().flat_map(|p| p.tabs.iter().cloned().enumerate().map(|(i, t)| (p.id, i, t))).collect::<Vec<_>>()
        });
        let existing = tabs.into_iter().find_map(|(pane, i, t)| {
            let shell = match &t {
                Tab::Web(id) => panel == if self.browsers.tabs.get(id).is_some_and(|b| b.sim) { Panel::Simulator } else { Panel::Browser },
                Tab::Term(id) => panel == Panel::Terminal && self.summary(id).is_none(),
                _ => false,
            };
            shell.then_some((pane, i))
        });
        match (existing, panel) {
            (_, Panel::Simulator) => self.open_simulator(place, window, cx),
            (Some((pane, i)), _) => self.select_tab(pane, i, window, cx),
            (None, Panel::Browser) => self.open_browser_at(place, None, window, cx),
            (None, _) => self.new_shell(place, cx),
        }
    }

    /// A row of a pane's + menu: a single panel open anywhere is shown where it is, else opens at `place`; a browser or a terminal always opens a new one there.
    pub(crate) fn pick_panel(&mut self, panel: Panel, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.update(cx, |p, cx| p.close_menus(cx));
        let Some(tree) = self.place(cx) else { return };
        let to = match place {
            Place::Pane(pane) => pane,
            _ => None,
        };
        let open = self.workspace(&tree, cx, |w| w.panel_tab(panel).is_some());
        let (pane, i) = match (pick(panel, open), place) {
            (Pick::NewInstance, _) if panel == Panel::Simulator => return self.focus_or_open(panel, place, window, cx),
            (Pick::NewInstance, _) if panel == Panel::Browser => return self.open_browser_at(place, None, window, cx),
            (Pick::NewInstance, _) if panel == Panel::Sidechat => return self.open_sidechat(place, None, cx),
            (Pick::NewInstance, _) => return self.new_shell(place, cx),
            (Pick::Show, _) => self.workspace(&tree, cx, |w| w.open_panel(panel, None)),
            (Pick::Open, Place::Split(pane, edge)) => {
                self.drop_panel(panel, Target::Split { pane, edge }, window, cx);
                return self.show_placed(window, cx);
            }
            (Pick::Open, _) => self.workspace(&tree, cx, |w| w.open_panel(panel, to)),
        };
        self.select_tab(pane, i, window, cx);
        self.panel_opened(panel, cx);
        self.save_soon(cx);
        cx.notify();
    }

    /// A + menu on a chat's pane opens what it picks in the pane beside the chat.
    pub(crate) fn beside_chat(&self, place: Place, cx: &App) -> Place {
        let Place::Pane(Some(here)) = place else { return place };
        let Some(w) = self.place(cx).and_then(|tree| self.workspaces.read(cx).get(&tree)) else { return place };
        let chat = w.tree.pane(here).is_some_and(|p| p.tabs.iter().any(|t| matches!(t, Tab::Term(id) if self.summary(id).is_some())));
        let (bounds, chats) = self.panels.read(cx).room();
        beside(here, chat, &w.tree.drawn_layout(bounds), bounds, w.tree.can_split(here, Edge::Right, bounds, |p| min_w(&chats, p.id, false)))
    }

    /// A Tools menu tile: a single panel already open is shown where it is, else the tool opens beside a lone pane that has room, else in the corner pane.
    pub(crate) fn pick_tool(&mut self, panel: Panel, corner: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.update(cx, |p, cx| p.close_menus(cx));
        let Some(tree) = self.place(cx) else { return };
        let (bounds, chats) = self.panels.read(cx).room();
        let (open, drawn, room) = self.workspace(&tree, cx, |w| {
            (w.panel_tab(panel).is_some(), w.tree.drawn().len(), w.tree.can_split(corner, Edge::Right, bounds, |p| min_w(&chats, p.id, false)))
        });
        match tool_target(drawn, corner, room) {
            _ if panel.is_tab() && open => self.pick_panel(panel, Place::Pane(None), window, cx),
            ToolTarget::Split(pane) => {
                self.drop_panel(panel, Target::Split { pane, edge: Edge::Right }, window, cx);
                self.show_placed(window, cx);
            }
            ToolTarget::Into(pane) => self.pick_panel(panel, Place::Pane(Some(pane)), window, cx),
        }
    }

    /// A + menu row dropped at `to`: a single panel moves or opens there, a browser or a terminal opens anew.
    pub(crate) fn drop_panel(&mut self, panel: Panel, to: Target, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else { return };
        if panel.is_tab() {
            self.workspace(&tree, cx, |w| w.place_panel(panel, to));
            self.panel_opened(panel, cx);
            self.save_soon(cx);
            return cx.notify();
        }
        let place = match to {
            Target::Into { pane, .. } => Place::Pane(Some(pane)),
            Target::Split { pane, edge } => Place::Split(pane, edge),
        };
        match panel {
            Panel::Browser => self.open_browser_at(place, None, window, cx),
            Panel::Simulator => self.focus_or_open(panel, place, window, cx),
            Panel::Sidechat => self.open_sidechat(place, None, cx),
            _ => self.new_shell(place, cx),
        }
    }
}

/// Where a + menu on pane `here` opens: there, unless it holds a `chat`; then in the top-right pane, else another drawn one, else a new pane right of it when there is `room`.
fn beside(here: PaneId, chat: bool, layout: &[(PaneId, Rect)], bounds: Rect, room: bool) -> Place {
    if !chat {
        return Place::Pane(Some(here));
    }
    let other = corner(layout, bounds).filter(|p| *p != here).or_else(|| layout.iter().map(|(p, _)| *p).find(|p| *p != here));
    match other {
        Some(pane) => Place::Pane(Some(pane)),
        None if room => Place::Split(here, Edge::Right),
        None => Place::Pane(Some(here)),
    }
}

/// What picking a panel from a + menu does.
#[derive(Debug, PartialEq)]
enum Pick {
    /// Shows the panel's one tab where it already is.
    Show,
    /// Opens the panel's one tab in the menu's pane.
    Open,
    /// Opens another browser or terminal in the menu's pane.
    NewInstance,
}

fn pick(panel: Panel, open: bool) -> Pick {
    match (panel.is_tab(), open) {
        (false, _) => Pick::NewInstance,
        (true, true) => Pick::Show,
        (true, false) => Pick::Open,
    }
}

#[cfg(test)]
mod tests {
    use super::{Pick, beside, pick};
    use workspace::tree::{Edge, Rect};
    use workspace::{Panel, Place};

    const AREA: Rect = Rect { x: 0., y: 0., w: 1000., h: 600. };

    #[test]
    fn a_chat_pane_opens_its_pick_in_the_pane_beside() {
        let layout = [(1, Rect { w: 500., ..AREA }), (2, Rect { x: 500., w: 500., ..AREA })];
        assert_eq!(beside(1, true, &layout, AREA, true), Place::Pane(Some(2)));
    }

    #[test]
    fn a_lone_chat_pane_splits_one_off_when_there_is_room() {
        let layout = [(1, AREA)];
        assert_eq!(beside(1, true, &layout, AREA, true), Place::Split(1, Edge::Right));
        assert_eq!(beside(1, true, &layout, AREA, false), Place::Pane(Some(1)));
    }

    #[test]
    fn a_pane_without_a_chat_opens_its_pick_there() {
        let layout = [(1, Rect { w: 500., ..AREA }), (2, Rect { x: 500., w: 500., ..AREA })];
        assert_eq!(beside(2, false, &layout, AREA, true), Place::Pane(Some(2)));
    }

    #[test]
    fn an_open_single_panel_is_shown_where_it_is_and_a_closed_one_opens_here() {
        assert_eq!(pick(Panel::Changes, true), Pick::Show);
        assert_eq!(pick(Panel::Files, false), Pick::Open);
    }

    #[test]
    fn a_browser_or_terminal_always_opens_another() {
        assert_eq!([pick(Panel::Browser, true), pick(Panel::Terminal, false)], [Pick::NewInstance, Pick::NewInstance]);
    }
}
