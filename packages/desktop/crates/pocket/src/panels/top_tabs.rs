use super::frame::BarFrame;
use super::top_bar::Face;
use crate::desktop::Desktop;
use crate::desktop::chrome::state;
use crate::status::Status;
use agents::Summary;
use gpui_kit::*;
use std::time::Instant;
use theme::*;
use workspace::tree::Tree;
use workspace::{Doc, Tab, Workspace};

/// What a top tab says: the tab it is named after, and the tab its second line names. A workspace holding a terminal is named after the focused one, else its first, even behind another tab, and an agent's goes before a plain shell; without one, a focused doc leads in a split and the first other tab shown follows.
pub(crate) fn copy(t: &Tree<Tab>, is_agent: impl Fn(&str) -> bool) -> (Option<&Tab>, Option<&Tab>) {
    let focused = t.focused().active();
    let term = |tab: &&Tab| matches!(tab, Tab::Term(_));
    let agent = |tab: &&Tab| matches!(tab, Tab::Term(id) if is_agent(id));
    let all = || t.panes().into_iter().flat_map(|p| p.tabs.iter());
    if let Some(tab) = focused.filter(agent).or_else(|| all().find(agent)).or_else(|| focused.filter(term)).or_else(|| all().find(term)) {
        return (Some(tab), None);
    }
    let shown: Vec<&Tab> = t.panes().into_iter().filter_map(|p| p.active()).collect();
    if shown.len() < 2 {
        return (focused, None);
    }
    let first = |doc: bool| shown.iter().copied().find(|tab| matches!(tab, Tab::Doc(_)) == doc);
    match focused {
        Some(tab @ Tab::Doc(_)) => (Some(tab), first(false)),
        Some(tab @ Tab::Term(_)) => (Some(tab), first(true)),
        _ => (first(false).or(focused), first(true)),
    }
}

impl Desktop {
    pub(super) fn bar_frame(&self, tree: &str, pad: f32, toggle: Option<Stateful<Div>>, cx: &mut Context<Self>) -> BarFrame {
        let w = &self.workspaces.read(cx)[tree];
        let (at, closable) = (w.at, !w.others.is_empty());
        let tabs = w.tops().into_iter().map(|t| self.top_face(w, t, cx)).collect();
        BarFrame { at, closable, tabs, pad, toggle, side_toggle: self.side_toggle(cx), fixed: false }
    }

    /// The worktree on screen whose top tabs the New session page keeps before its own.
    pub(super) fn behind_new_session(&self, cx: &App) -> Option<String> {
        let tree = self.place(cx)?;
        let w = self.workspaces.read(cx).get(&tree)?;
        w.tops().iter().any(|t| t.panes().iter().any(|p| !p.tabs.is_empty())).then_some(tree)
    }

    /// How many top tabs stand before the New session page's.
    pub(super) fn tops_behind_new_session(&self, cx: &App) -> usize {
        self.behind_new_session(cx).map_or(0, |t| self.workspaces.read(cx)[&t].tops().len())
    }

    /// The New session page's bar: the worktree's top tabs, then one for the session it starts.
    pub(super) fn new_session_bar(&self, cx: &mut Context<Self>) -> BarFrame {
        let provider = self.new_form_pick(cx).provider;
        let face = Face {
            lead: Some(provider_icon(&provider, 14., TEXT_2).into_any_element()),
            mark: None,
            title: new_session_title(0),
            italic: false,
            menu: None,
            provisional: false,
            was: None,
        };
        let mut tabs: Vec<Face> = match self.behind_new_session(cx) {
            Some(tree) => {
                let w = &self.workspaces.read(cx)[&tree];
                w.tops().into_iter().map(|t| self.top_face(w, t, cx)).collect()
            }
            None => Vec::new(),
        };
        let at = tabs.len();
        tabs.push(face);
        let (pad, toggle) = self.bar_start(6., cx);
        BarFrame { at, closable: true, tabs, pad, toggle, side_toggle: self.side_toggle(cx), fixed: true }
    }

    fn top_face(&self, w: &Workspace, t: &Tree<Tab>, cx: &App) -> Face {
        let (head, meta) = copy(t, |id| self.summary(id).is_some());
        let agent = [head, meta].into_iter().flatten().find_map(|tab| match tab {
            Tab::Term(id) => self.summary(id),
            _ => None,
        });
        let menu = agent.filter(|a| (self.chat_shown(&a.terminal_id) && self.can_fork(a)) || self.can_hand_off()).map(|a| a.id.clone());
        let mark =
            agent.and_then(|a| ui::status_mark(SharedString::from(format!("top-mark-{}", a.id)), Status::of(a).map(|s| state(s, 0, 0)), cx.reduce_motion()));
        let italic = matches!(head, Some(Tab::Doc(d)) if w.preview.as_ref() == Some(d));
        let lead = match agent {
            Some(a) => Some(provider_icon(&a.provider, 14., TEXT_2).into_any_element()),
            None => head.map(kind_icon),
        };
        let named = agent.filter(|a| head == Some(&Tab::Term(a.terminal_id.clone())));
        let title = match named {
            Some(a) if self.unnamed_chat(a, cx) => {
                let earlier =
                    w.tops().into_iter().filter_map(|t| self.top_agent(t)).filter(|o| self.unnamed_chat(o, cx) && o.created_at < a.created_at).count();
                new_session_title(earlier)
            }
            _ => head.map(|h| self.tab_text(h, cx)).unwrap_or_default(),
        };
        let provisional = named.is_some_and(|a| a.provisional);
        let was = named.and_then(|a| self.renames.title_was(&a.id, &title, Instant::now())).map(|(from, at)| (from.to_string(), at));
        Face { lead, mark, title, italic, menu, provisional, was }
    }

    /// The agent a top tab is named after.
    fn top_agent(&self, t: &Tree<Tab>) -> Option<&Summary> {
        match copy(t, |id| self.summary(id).is_some()).0 {
            Some(Tab::Term(id)) => self.summary(id),
            _ => None,
        }
    }

    /// A chat with no title that has had no turn yet, which its top tab calls a New session.
    fn unnamed_chat(&self, a: &Summary, cx: &App) -> bool {
        a.title.is_empty() && self.chat_fresh(&a.id, &a.terminal_id, cx)
    }

    /// Shows top tab `i`, and what its focused pane shows.
    pub(super) fn switch_top(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else { return };
        let (p, a) = self.workspace(&tree, cx, |w| {
            w.switch(i);
            (w.tree.focused, w.tree.focused().active)
        });
        self.select_tab(p, a, window, cx);
        self.load_active(cx);
    }
}

/// What a top tab without an agent leads with: the kind of tab it is named after.
fn kind_icon(tab: &Tab) -> AnyElement {
    match tab {
        Tab::Term(_) => icon("terminal", 14., TEXT_2).into_any_element(),
        Tab::Doc(Doc::File(p)) => file_icon(p, false, false, 14.).into_any_element(),
        Tab::Doc(_) => icon("diff-multiple", 14., TEXT_2).into_any_element(),
        Tab::Web(_) => icon("globe", 14., TEXT_2).into_any_element(),
        Tab::Panel(panel) => icon(super::tab_face::panel_icon(*panel), 14., TEXT_2).into_any_element(),
    }
}

/// What a top tab calls a fresh chat, numbered after the `earlier` ones still fresh.
fn new_session_title(earlier: usize) -> String {
    match earlier {
        0 => "New session".to_string(),
        n => format!("New session {}", n + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::{copy, new_session_title};
    use workspace::tree::{Edge, Tree};
    use workspace::{Doc, Tab};

    fn term(id: &str) -> Tab {
        Tab::Term(id.into())
    }

    fn file(p: &str) -> Tab {
        Tab::Doc(Doc::File(p.into()))
    }

    #[test]
    fn fresh_chats_after_the_first_are_numbered_from_two() {
        assert_eq!(new_session_title(0), "New session");
        assert_eq!(new_session_title(1), "New session 2");
        assert_eq!(new_session_title(2), "New session 3");
    }

    #[test]
    fn a_lone_pane_is_named_after_what_it_shows() {
        let t = Tree::lone(0, term("a"));
        assert_eq!(copy(&t, |_| false), (Some(&term("a")), None));
    }

    #[test]
    fn a_workspace_is_named_after_its_terminal_even_when_a_file_is_focused() {
        let mut t = Tree::lone(0, term("a"));
        t.split(0, Edge::Right, file("/x.md"));
        assert_eq!(copy(&t, |_| false), (Some(&term("a")), None));
    }

    #[test]
    fn a_terminal_behind_another_tab_still_names_the_workspace() {
        let mut t = Tree::lone(0, term("a"));
        t.push(0, file("/x.md"));
        assert_eq!(copy(&t, |_| false), (Some(&term("a")), None));
    }

    #[test]
    fn of_several_terminals_the_focused_one_names_the_workspace() {
        let mut t = Tree::lone(0, term("a"));
        t.split(0, Edge::Right, term("b"));
        assert_eq!(copy(&t, |_| false), (Some(&term("b")), None));
    }

    #[test]
    fn without_a_terminal_a_focused_file_leads_and_the_other_tab_follows() {
        let mut t = Tree::lone(0, Tab::Web(1));
        t.split(0, Edge::Right, file("/x.md"));
        assert_eq!(copy(&t, |_| false), (Some(&file("/x.md")), Some(&Tab::Web(1))));
    }

    #[test]
    fn a_shell_never_names_a_workspace_that_holds_a_chat() {
        let is_agent = |id: &str| id == "chat";
        let mut t = Tree::lone(0, term("chat"));
        t.push(0, term("zsh"));
        assert_eq!(copy(&t, is_agent), (Some(&term("chat")), None));
        let mut t = Tree::lone(0, term("zsh"));
        t.split(0, Edge::Right, term("chat"));
        t.focus(0);
        assert_eq!(copy(&t, is_agent), (Some(&term("chat")), None));
    }
}
