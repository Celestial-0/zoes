use crate::tree::{Edge, PaneId, Target};
use crate::{Tab, Workspace};
use serde::{Deserialize, Serialize};

/// What the + menu lists under Panels, in the order of their ⌥⌘1 to ⌥⌘8 keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Panel {
    Sessions,
    Files,
    Changes,
    PullRequest,
    Browser,
    Terminal,
    Simulator,
    /// A new chat beside the one on screen.
    Sidechat,
}

impl Panel {
    pub const ALL: [Panel; 8] =
        [Panel::Sessions, Panel::Files, Panel::Changes, Panel::PullRequest, Panel::Browser, Panel::Terminal, Panel::Simulator, Panel::Sidechat];

    /// The digit of the panel's ⌥⌘ key.
    pub fn key(self) -> u8 {
        Self::ALL.iter().position(|p| *p == self).expect("every panel is in ALL") as u8 + 1
    }

    pub fn from_key(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n).checked_sub(1)?).copied()
    }

    /// Whether the panel is a tab of its own (one per workspace), unlike a browser or a terminal, which are as many tabs as are opened, and the Simulator, a page in a browser tab.
    pub fn is_tab(self) -> bool {
        !matches!(self, Panel::Browser | Panel::Terminal | Panel::Simulator | Panel::Sidechat)
    }
}

/// What a ⌥⌘ key did to its panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pressed {
    /// The panel was the shown tab of the focused pane, so it closed.
    Closed,
    /// The panel's tab is at this pane and index, shown and focused.
    Shown(PaneId, usize),
}

impl Workspace {
    /// Where `panel`'s tab is in the shown top tab.
    pub fn panel_tab(&self, panel: Panel) -> Option<(PaneId, usize)> {
        self.tree.find(|t| *t == Tab::Panel(panel))
    }

    /// Shows `panel`, which has one tab per top tab. A tab already open is shown where it is, or moves to the end of `to` when that names another pane; otherwise it opens at the end of `to`, else of the focused pane.
    pub fn open_panel(&mut self, panel: Panel, to: Option<PaneId>) -> (PaneId, usize) {
        let to = to.filter(|p| self.tree.pane(*p).is_some());
        let tab = Tab::Panel(panel);
        match (self.panel_tab(panel), to) {
            (Some((from, i)), Some(pane)) if from != pane => {
                let index = self.tree.pane(pane).map_or(0, |p| p.tabs.len());
                self.tree.move_tab(from, i, Target::Into { pane, index });
                (pane, self.tree.pane(pane).map_or(0, |p| p.active))
            }
            (Some((pane, i)), _) => {
                self.tree.select(pane, i);
                (pane, i)
            }
            (None, to) => {
                let pane = to.unwrap_or(self.tree.focused);
                let i = self.tree.push(pane, tab).expect("the pane is in the tree");
                self.tree.select(pane, i);
                (pane, i)
            }
        }
    }

    /// Whether `panel` is the tab its pane shows.
    pub fn panel_shown(&self, panel: Panel) -> bool {
        self.panel_tab(panel).is_some_and(|(pane, i)| self.tree.pane(pane).is_some_and(|p| p.active == i))
    }

    /// Brings `panel` into view for something that asks for it: an open tab is shown where it is; a closed one opens in a new pane right of the focused one when `room` allows, else in the focused pane.
    pub fn reveal_panel(&mut self, panel: Panel, room: bool) -> (PaneId, usize) {
        if self.panel_tab(panel).is_some() || !room {
            return self.open_panel(panel, None);
        }
        let pane = self.tree.split(self.tree.focused, Edge::Right, Tab::Panel(panel)).expect("the focused pane is in the tree");
        (pane, 0)
    }

    /// Closes `panel`'s tab; true if it was open.
    pub fn close_panel(&mut self, panel: Panel) -> bool {
        let Some((pane, i)) = self.panel_tab(panel) else { return false };
        self.close(pane, i).is_some()
    }

    /// A ⌥⌘ key: closes the panel when it is the shown tab of the focused pane, else shows it, opening it in the focused pane if it was closed.
    pub fn press_panel(&mut self, panel: Panel) -> Pressed {
        let focused = self.tree.focused;
        let here = self.panel_tab(panel).filter(|(pane, i)| *pane == focused && self.tree.pane(focused).is_some_and(|p| p.active == *i));
        if here.is_some() {
            self.close_panel(panel);
            return Pressed::Closed;
        }
        let (pane, i) = self.open_panel(panel, self.panel_tab(panel).is_none().then_some(focused));
        Pressed::Shown(pane, i)
    }

    /// Drops `panel`, from a tab or from the + menu, at `to`: an open tab moves there, a closed one opens there.
    pub fn place_panel(&mut self, panel: Panel, to: Target) {
        match (self.panel_tab(panel), to) {
            (Some((from, i)), to) => self.tree.move_tab(from, i, to),
            (None, Target::Into { pane, index }) => {
                let Some(p) = self.tree.pane_mut(pane) else { return };
                let index = index.min(p.tabs.len());
                p.tabs.insert(index, Tab::Panel(panel));
                self.tree.select(pane, index);
            }
            (None, Target::Split { pane, edge }) => _ = self.tree.split(pane, edge, Tab::Panel(panel)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Place;
    use crate::tree::Edge;

    fn term(id: &str) -> Tab {
        Tab::Term(id.into())
    }

    fn tabs(w: &Workspace) -> Vec<Vec<Tab>> {
        w.tree.panes().iter().map(|p| p.tabs.clone()).collect()
    }

    fn chat_and_changes() -> Workspace {
        let mut w = Workspace::default();
        w.open_term("chat".into(), Place::Pane(None));
        w.place_panel(Panel::Changes, Target::Split { pane: 0, edge: Edge::Right });
        w
    }

    #[test]
    fn the_panels_are_numbered_by_their_keys() {
        assert_eq!(Panel::ALL.map(Panel::key), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(
            (Panel::from_key(0), Panel::from_key(4), Panel::from_key(8), Panel::from_key(9)),
            (None, Some(Panel::PullRequest), Some(Panel::Sidechat), None)
        );
    }

    #[test]
    fn only_sessions_files_changes_and_the_pull_request_are_tabs_of_their_own() {
        assert_eq!(Panel::ALL.map(Panel::is_tab), [true, true, true, true, false, false, false, false]);
    }

    #[test]
    fn a_closed_panel_opens_in_the_focused_pane_and_is_shown() {
        let mut w = Workspace::default();
        w.open_term("chat".into(), Place::Pane(None));
        assert_eq!(w.open_panel(Panel::Files, None), (0, 1));
        assert_eq!(tabs(&w), vec![vec![term("chat"), Tab::Panel(Panel::Files)]]);
        assert_eq!(w.tree.focused().active(), Some(&Tab::Panel(Panel::Files)));
    }

    #[test]
    fn a_panel_opens_in_the_pane_asked() {
        let mut w = chat_and_changes();
        assert_eq!(w.open_panel(Panel::Files, Some(0)), (0, 1));
        assert_eq!(tabs(&w)[0], vec![term("chat"), Tab::Panel(Panel::Files)]);
    }

    #[test]
    fn an_open_panel_is_shown_where_it_is_when_no_pane_is_named() {
        let mut w = chat_and_changes();
        w.open_panel(Panel::Files, None);
        w.tree.select(1, 0);
        assert_eq!(w.open_panel(Panel::Files, None), (1, 1));
        assert_eq!(tabs(&w).concat().iter().filter(|t| **t == Tab::Panel(Panel::Files)).count(), 1);
    }

    #[test]
    fn an_open_panel_moves_when_another_pane_is_named_and_an_emptied_pane_closes() {
        let mut w = chat_and_changes();
        assert_eq!(w.open_panel(Panel::Changes, Some(0)), (0, 1));
        assert_eq!(tabs(&w), vec![vec![term("chat"), Tab::Panel(Panel::Changes)]]);
    }

    #[test]
    fn a_key_opens_a_closed_panel_in_the_focused_pane() {
        let mut w = chat_and_changes();
        w.tree.focus(0);
        assert_eq!(w.press_panel(Panel::Files), Pressed::Shown(0, 1));
    }

    #[test]
    fn a_key_focuses_a_panel_open_in_another_pane_without_moving_it() {
        let mut w = chat_and_changes();
        w.tree.focus(0);
        let at = w.panel_tab(Panel::Changes);
        assert_eq!(w.press_panel(Panel::Changes), Pressed::Shown(at.unwrap().0, 0));
        assert_eq!(w.tree.focused, at.unwrap().0);
    }

    #[test]
    fn a_key_closes_a_panel_that_is_shown_in_the_focused_pane() {
        let mut w = chat_and_changes();
        assert_eq!(w.press_panel(Panel::Changes), Pressed::Closed);
        assert_eq!(tabs(&w), vec![vec![term("chat")]]);
    }

    #[test]
    fn a_key_shows_a_panel_that_is_a_background_tab_of_the_focused_pane_rather_than_closing_it() {
        let mut w = chat_and_changes();
        w.open_panel(Panel::Files, None);
        assert_eq!(w.press_panel(Panel::Changes), Pressed::Shown(1, 0));
        assert!(w.panel_tab(Panel::Changes).is_some());
    }

    #[test]
    fn closing_the_last_tab_of_a_pane_gives_its_width_to_the_neighbour() {
        let mut w = chat_and_changes();
        assert!(w.close_panel(Panel::Changes));
        assert_eq!(w.tree.panes().len(), 1);
        assert!(!w.close_panel(Panel::Changes));
    }

    #[test]
    fn the_last_pane_stays_when_its_last_tab_closes() {
        let mut w = Workspace::default();
        w.open_panel(Panel::Sessions, None);
        w.close_panel(Panel::Sessions);
        assert_eq!(tabs(&w), vec![Vec::<Tab>::new()]);
    }

    #[test]
    fn a_menu_row_dropped_on_a_strip_opens_the_panel_at_that_index() {
        let mut w = Workspace::default();
        w.open_term("a".into(), Place::Pane(None));
        w.open_term("b".into(), Place::Pane(None));
        w.place_panel(Panel::Files, Target::Into { pane: 0, index: 1 });
        assert_eq!(tabs(&w), vec![vec![term("a"), Tab::Panel(Panel::Files), term("b")]]);
        assert_eq!(w.tree.focused().active(), Some(&Tab::Panel(Panel::Files)));
    }

    #[test]
    fn a_menu_row_dropped_on_a_pane_edge_opens_the_panel_in_a_new_pane() {
        let mut w = Workspace::default();
        w.open_term("a".into(), Place::Pane(None));
        w.place_panel(Panel::Files, Target::Split { pane: 0, edge: Edge::Left });
        assert_eq!(tabs(&w), vec![vec![Tab::Panel(Panel::Files)], vec![term("a")]]);
    }

    #[test]
    fn an_open_panel_dropped_elsewhere_moves_instead_of_opening_twice() {
        let mut w = chat_and_changes();
        w.place_panel(Panel::Changes, Target::Into { pane: 0, index: 0 });
        assert_eq!(tabs(&w), vec![vec![Tab::Panel(Panel::Changes), term("chat")]]);
    }

    #[test]
    fn a_panel_is_shown_only_while_its_tab_is_the_shown_one_of_its_pane() {
        let mut w = chat_and_changes();
        assert!(w.panel_shown(Panel::Changes));
        w.open_panel(Panel::Files, Some(1));
        w.tree.select(1, 0);
        assert_eq!((w.panel_shown(Panel::Changes), w.panel_shown(Panel::Files), w.panel_shown(Panel::Sessions)), (true, false, false));
    }

    #[test]
    fn revealing_a_closed_panel_splits_right_of_the_focused_pane_when_there_is_room() {
        let mut w = Workspace::default();
        w.open_term("chat".into(), Place::Pane(None));
        let (pane, i) = w.reveal_panel(Panel::Changes, true);
        assert_eq!((tabs(&w), i, w.tree.focused), (vec![vec![term("chat")], vec![Tab::Panel(Panel::Changes)]], 0, pane));
    }

    #[test]
    fn revealing_a_closed_panel_opens_it_in_the_focused_pane_when_there_is_no_room() {
        let mut w = Workspace::default();
        w.open_term("chat".into(), Place::Pane(None));
        w.reveal_panel(Panel::Changes, false);
        assert_eq!(tabs(&w), vec![vec![term("chat"), Tab::Panel(Panel::Changes)]]);
    }

    #[test]
    fn revealing_an_open_panel_shows_it_where_it_is() {
        let mut w = chat_and_changes();
        w.tree.focus(0);
        let (pane, _) = w.reveal_panel(Panel::Changes, true);
        assert_eq!((w.tree.panes().len(), w.tree.focused), (2, pane));
    }

    #[test]
    fn a_panel_tab_survives_a_save() {
        let w = chat_and_changes();
        assert_eq!(tabs(&w.saved()), tabs(&w));
        let json = serde_json::to_string(&w.saved()).unwrap();
        let back: Workspace = serde_json::from_str(&json).unwrap();
        assert_eq!(tabs(&back), tabs(&w));
    }
}
