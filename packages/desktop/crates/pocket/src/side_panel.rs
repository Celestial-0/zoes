pub(crate) mod groups;
mod header;
pub(crate) mod ports;
mod sessions;

use crate::actions::ToggleSidePanel;
use crate::desktop::Desktop;
use crate::glide::Glide;
use crate::open_in::OpenIn;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use groups::{Entry, Group};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use store::{SideTab, Store};
use theme::*;

/// The card's own width; the dock around it adds the gap before it.
const CARD_W: f32 = 340.;
const GAP: f32 = 8.;
const RESPONSE: f32 = 0.42;

/// The panel beside the panes, Sessions and Ports, which pushes them aside as it opens; and the Open in menu, which hangs
/// from its toggle.
pub(crate) struct SidePanel {
    shown: store::SidePanel,
    /// How open it is, 0 to 1.
    glide: Glide,
    folded: HashSet<Group>,
    /// The group last folded or unfolded, whose chevron turns; the others' are drawn where they rest.
    turned: Option<Group>,
    search: Entity<InputState>,
    list: ListState,
    /// The lines the list draws from.
    entries: Vec<Entry>,
    ports: ScrollHandle,
    /// Each port row's actions, by the row's key.
    actions: HashMap<u64, ports::Actions>,
    /// What each `port.stop` in flight says once it lands, by its request id.
    stopping: HashMap<String, String>,
    pub(crate) open_in: Entity<OpenIn>,
}

impl SidePanel {
    pub(crate) fn new(store: &Store, window: &mut Window, cx: &mut Context<Desktop>) -> (Self, Vec<Subscription>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions"));
        let home = store.home().to_path_buf();
        let open_in = cx.new(|cx| OpenIn::new(&home, cx));
        let subs = vec![cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()), cx.subscribe_in(&open_in, window, Desktop::on_open_in_event)];
        let shown = store.side_panel;
        let panel = Self {
            shown,
            glide: Glide::from(if shown.open { 1. } else { 0. }).response(RESPONSE),
            folded: HashSet::new(),
            turned: None,
            search,
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            entries: Vec::new(),
            ports: ScrollHandle::new(),
            actions: HashMap::new(),
            stopping: HashMap::new(),
            open_in,
        };
        (panel, subs)
    }

    /// Opens it on `tab`, at rest when `still`, as a capture draws one frame.
    pub(crate) fn show(&mut self, tab: SideTab, still: bool) {
        self.shown = store::SidePanel { open: true, tab };
        if still {
            self.glide = Glide::from(1.).response(RESPONSE);
        }
    }

    /// Whether it holds the caption buttons, at the window's top-right: only once it is all the way open, as till then its right end is cut off.
    pub(crate) fn holds_caption(&self) -> bool {
        self.shown.open && self.glide.at() >= 1.
    }

    /// Types `query` into the search field.
    pub(crate) fn seek(&self, query: &str, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |s, cx| s.set_value(query, window, cx));
    }

    fn fold(&mut self, group: Group) {
        self.turned = Some(group);
        if !self.folded.remove(&group) {
            self.folded.insert(group);
        }
    }

    /// Takes `entries`, laying the list out again only when its lines changed, so it keeps its scroll otherwise.
    fn relist(&mut self, entries: Vec<Entry>) {
        if !self.entries.iter().map(Entry::key).eq(entries.iter().map(Entry::key)) {
            let top = self.list.logical_scroll_top();
            self.list.reset(entries.len());
            self.list.scroll_to(ListOffset { item_ix: top.item_ix.min(entries.len().saturating_sub(1)), ..top });
        }
        self.entries = entries;
    }
}

/// The dock's width while it is `t` open.
fn width(t: f32) -> f32 {
    t.max(0.) * (CARD_W + GAP)
}

/// The worktree among `trees` (path, branch) that holds `cwd`, by the longest path that contains it, and its branch.
pub(crate) fn branch_of<'a>(cwd: &str, trees: &'a [(String, String)]) -> Option<&'a str> {
    let inside = |root: &str| cwd == root || cwd.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'));
    trees.iter().filter(|(path, _)| inside(path)).max_by_key(|(path, _)| path.len()).map(|(_, branch)| branch.as_str())
}

/// `shown` after a toggle; `None` away from the panes and the New session page, where the dock isn't drawn.
fn toggled(shown: store::SidePanel, panes: bool) -> Option<store::SidePanel> {
    panes.then_some(store::SidePanel { open: !shown.open, ..shown })
}

impl Desktop {
    pub(crate) fn toggle_side_panel(&mut self, _: &ToggleSidePanel, _: &mut Window, cx: &mut Context<Self>) {
        let page = self.screen == crate::desktop::chrome::Screen::Sessions && self.new_form.read(cx).shown();
        let panes = page || self.session_tree(cx).is_some() && self.shown_create(cx).is_none() && !self.idle_page(cx);
        let Some(shown) = toggled(self.side_panel.shown, panes) else { return };
        self.side_panel.shown = shown;
        self.remember_side_panel(cx);
    }

    fn pick_side_tab(&mut self, tab: SideTab, cx: &mut Context<Self>) {
        self.side_panel.shown.tab = tab;
        self.remember_side_panel(cx);
    }

    fn remember_side_panel(&mut self, cx: &mut Context<Self>) {
        self.store.side_panel = self.side_panel.shown;
        // A row that goes off screen under the pointer never hears it leave.
        self.side_panel.actions.clear();
        self.save_soon(cx);
        cx.notify();
    }

    /// The top strips' right end: the toggle, and the Open in menu hung from it.
    pub(crate) fn side_toggle(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.side_panel.shown.open;
        let tip = if open { "Hide side panel" } else { "Show side panel" };
        let button = ui::control(div().id("side-panel-toggle"))
            .group("side-panel-toggle")
            .size(px(24.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .when(open, |d| d.bg(FILL_2))
            .hover(|s| s.bg(FILL_2))
            .active(|s| s.bg(FILL_3))
            .child(icon("sidebar-right", 14., if open { TEXT } else { TEXT_2 }).group_hover("side-panel-toggle", |s| s.text_color(TEXT)))
            .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            // Else the bar's drag_area takes the press and moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_side_panel(&ToggleSidePanel, window, cx)));
        div().relative().flex().flex_none().child(button).child(self.side_panel.open_in.clone()).into_any_element()
    }

    /// The dock beside the panes, springing open and shut; nothing once it is shut.
    pub(crate) fn side_panel_view(&mut self, fill: Option<Hsla>, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.side_panel.shown.open;
        if self.side_panel.glide.tick(if open { 1. } else { 0. }, Instant::now(), cx.reduce_motion()) {
            window.request_animation_frame();
        }
        let w = width(self.side_panel.glide.at());
        if w < 0.5 && !open {
            return None;
        }
        let body = match self.side_panel.shown.tab {
            SideTab::Sessions => self.side_sessions(cx),
            SideTab::Ports => self.side_ports(window, cx),
        };
        let card = div()
            .w(px(CARD_W))
            .h_full()
            .flex_none()
            .ml(px(GAP))
            .flex()
            .flex_col()
            .overflow_hidden()
            .when_some(fill.or_else(crate::panels::bare_card), |d, fill| d.bg(fill))
            .border_1()
            .border_color(SEPARATOR)
            .rounded(px(crate::desktop::chrome::CARD_RADIUS))
            .child(self.side_header(cx))
            .child(body);
        Some(div().id("side-panel").w(px(w)).h_full().flex_none().flex().overflow_hidden().child(card).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::{CARD_W, GAP, branch_of, toggled, width};
    use store::{SidePanel, SideTab};

    #[test]
    fn a_toggle_flips_the_dock_over_the_panes_and_leaves_it_alone_elsewhere() {
        let shut = SidePanel { open: false, tab: SideTab::Ports };
        assert_eq!(toggled(shut, true).map(|s| (s.open, s.tab == SideTab::Ports)), Some((true, true)));
        assert!(toggled(shut, false).is_none());
    }

    fn trees() -> Vec<(String, String)> {
        vec![("/r/app".into(), "main".into()), ("/r/app/.wt/fix".into(), "fix/login".into()), ("/r/app-2".into(), "other".into())]
    }

    #[test]
    fn a_folder_takes_the_branch_of_the_deepest_worktree_holding_it() {
        let trees = trees();
        assert_eq!(branch_of("/r/app/src", &trees), Some("main"));
        assert_eq!(branch_of("/r/app/.wt/fix/web", &trees), Some("fix/login"));
        assert_eq!(branch_of("/r/app-2", &trees), Some("other"));
        assert_eq!(branch_of("/r/apps", &trees), None);
    }

    #[test]
    fn the_dock_is_as_wide_as_its_card_and_gap_when_open_and_nothing_when_shut() {
        assert_eq!((width(0.), width(1.)), (0., CARD_W + GAP));
        assert_eq!(width(-0.01), 0.);
    }
}
