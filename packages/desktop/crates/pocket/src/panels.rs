mod divider;
mod drop;
mod drop_marks;
mod expand;
mod frame;
mod head;
mod layouts;
mod mirror_tab;
mod panel_tabs;
mod shortcuts;
mod strip;
mod tab_actions;
pub(crate) mod tab_face;
mod tab_menu;
pub(crate) mod tools;

use crate::creating::{self, Creates};
use crate::desktop::caption::{self, card_top, strip_shown};
use crate::desktop::chrome::{drag_area, id, move_area};
use crate::glide::Glide;
use crate::modals::more::MoreMenu;
use crate::slide::Slide;
use drop::Aim;
use frame::{BarFrame, Drawing, Frame};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use theme::*;
use workspace::tree::{Axis, Divider, MIN_W, Node, Pane, PaneId, Rect};
use workspace::{Doc, Place, Tab, Workspaces};

#[derive(Default)]
pub(crate) struct Strip {
    scroll: ScrollHandle,
    /// The worktree and tab last scrolled into view, so a tab is revealed once when it becomes active rather than every frame.
    revealed: Option<(String, usize)>,
    /// The tab under the pointer and its width before its close showed.
    hover: Option<(usize, f32)>,
    /// How many tabs it drew last, so a close or a new tab drops a hover kept by index.
    tabs: usize,
}

pub(crate) enum PanelsEvent {
    Select {
        pane: PaneId,
        tab: usize,
        pin: Option<Doc>,
    },
    Close(PaneId, usize),
    CloseOthers(PaneId, usize),
    Grab(PaneId, usize),
    Freeze,
    TabMenu(PaneId, Tab, Point<Pixels>),
    NewTabMenu,
    Panel(workspace::Panel, Place),
    /// A Tools menu tile, opened from the corner pane.
    Tool(workspace::Panel, PaneId),
    /// A + menu row dropped on a strip or a pane's edge.
    Place(workspace::Panel, workspace::tree::Target),
    Ask(String),
    Shown,
    Changed,
    /// The panes were laid out at another width than this one.
    Resized(f32),
}

impl EventEmitter<PanelsEvent> for Panels {}

/// The main area's panes: their strips, menus and the tab held on one.
pub(crate) struct Panels {
    workspaces: Entity<Workspaces>,
    creates: Entity<Creates>,
    strips: HashMap<PaneId, Strip>,
    /// Where the open + menu's new tabs go: its pane, or a new top tab.
    menu: Option<Place>,
    /// Whether the open + menu hangs leftward from its trigger.
    menu_right: bool,
    /// The corner pane whose Tools menu is open.
    tools: Option<PaneId>,
    fade: tab_menu::Fade<tab_menu::Look>,
    /// The tab whose right-click menu is open, its pane, and where the click was.
    actions: Option<(PaneId, Tab, Point<Pixels>)>,
    /// The tab held on a strip, and the strip's pane.
    drag: Option<(PaneId, Slide)>,
    pub(crate) more: Entity<MoreMenu>,
    /// The + menu's search box, made the first time a menu opens.
    search: Option<Entity<gpui_kit::component::input::InputState>>,
    /// The main area as last drawn, in window pixels; which panes have room to split depends on it.
    pub(crate) bounds: Rect,
    /// Where the held tab would drop, once it has left its strip.
    aim: Option<Aim>,
    /// The pointer while a tab is held, in the window.
    at: Option<(f32, f32)>,
    /// Each strip's tabs on screen while a tab is held.
    slots: drop::Slots,
    /// The worktree and top tab whose panes were last synced; pane ids differ between them, so a held tab can't outlive a switch.
    tree: Option<(String, usize)>,
    /// The panes last synced, to tell when a split makes one.
    panes: Vec<PaneId>,
    /// The pane a split just made, and how far it has grown to its share.
    born: Option<(PaneId, Glide)>,
    /// The panes last drawn without a strip, which a held tab can't join by their top.
    bare: HashSet<PaneId>,
    /// The panes last drawn holding a chat.
    chats: HashSet<PaneId>,
    /// The zoomed pane last synced, to tell when it changes.
    zoom_seen: Option<PaneId>,
    /// The pane flying into the card or out of it.
    flip: Option<expand::Flip>,
    /// The pane a split just made, while it fades in.
    entered: Option<(PaneId, Instant)>,
    /// The + menu row held, once it has left the menu.
    row: Option<workspace::Panel>,
    /// Whether motion is off this frame: reduced, or a capture catching each step settled.
    still: bool,
    _subs: Vec<Subscription>,
}

impl Panels {
    pub(crate) fn new(workspaces: Entity<Workspaces>, creates: Entity<Creates>, cx: &mut Context<Self>) -> Self {
        let more = cx.new(|_| MoreMenu::default());
        // Timed from the shut, not its next draw: a menu shut as its strip leaves the screen must not fade once it returns.
        let shut = cx.observe_self(|this: &mut Self, _| {
            if this.menu.is_none() {
                this.fade.shut(Instant::now());
            }
        });
        let _subs = vec![shut];
        Self {
            workspaces,
            creates,
            strips: HashMap::new(),
            menu: None,
            menu_right: false,
            tools: None,
            fade: Default::default(),
            actions: None,
            drag: None,
            more,
            search: None,
            bounds: Rect::default(),
            aim: None,
            at: None,
            slots: Default::default(),
            tree: None,
            panes: Vec::new(),
            born: None,
            bare: HashSet::new(),
            chats: HashSet::new(),
            zoom_seen: None,
            flip: None,
            entered: None,
            row: None,
            still: false,
            _subs,
        }
    }

    /// Whether a held tab may drop over a page, whose native view would hide the marks.
    pub(crate) fn parks_pages(&self) -> bool {
        self.drag.as_ref().is_some_and(|(_, d)| d.away) || self.row.is_some() || self.flip.is_some()
    }

    /// Whether a pane flies into the card or out of it, so every pane is drawn under it.
    pub(crate) fn flipping(&self) -> bool {
        self.flip.is_some()
    }

    /// Steps the pane a split just made toward its share; true while it still grows.
    pub(crate) fn tick(&mut self, now: Instant, reduce_motion: bool) -> bool {
        self.still = reduce_motion;
        let growing = self.born.as_mut().is_some_and(|(_, glide)| glide.tick(1., now, reduce_motion));
        if !growing {
            self.born = None;
        }
        let flying = self.flip.as_ref().is_some_and(|f| !f.done(now) && !reduce_motion);
        if !flying {
            self.flip = None;
        }
        growing | flying
    }

    /// Whether a tab is held, so the pictures of pages taken for it are still wanted.
    pub(crate) fn holding(&self) -> bool {
        self.drag.is_some() || self.row.is_some()
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some() || self.tools.is_some() || self.actions.is_some()
    }

    /// Esc: gives an expanded pane back; true if one was.
    pub(crate) fn unzoom(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.edit(cx, |w| w.tree.zoomed.take().is_some()).unwrap_or(false);
        if was {
            cx.emit(PanelsEvent::Changed);
        }
        was
    }

    pub(crate) fn close_menus(&mut self, cx: &mut Context<Self>) {
        if self.menu_open() {
            (self.menu, self.tools, self.actions) = (None, None, None);
            cx.notify();
        }
    }

    pub(crate) fn close_tab_menus(&mut self, cx: &mut Context<Self>) {
        if self.menu.is_some() || self.actions.is_some() {
            (self.menu, self.actions) = (None, None);
            cx.notify();
        }
    }

    pub(crate) fn set_menu(&mut self, menu: Option<Place>, cx: &mut Context<Self>) {
        if self.menu != menu {
            self.menu = menu;
            cx.notify();
        }
    }

    pub(crate) fn menus_open(&self) -> [bool; 2] {
        [self.menu.is_some(), self.actions.is_some()]
    }

    /// Lets go of a held tab without moving it; true if one was held.
    pub(crate) fn cancel_drag(&mut self) -> bool {
        let tab = self.drag.take_if(|(_, d)| !d.released).is_some();
        self.row.take().is_some() | tab
    }

    fn tree(&self) -> Option<&str> {
        self.tree.as_ref().map(|(tree, _)| tree.as_str())
    }

    fn edit<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut workspace::Workspace) -> R) -> Option<R> {
        let tree = self.tree()?;
        self.workspaces.update(cx, |all, _| all.get_mut(tree).map(f))
    }

    pub(crate) fn sync(&mut self, tree: String, at: usize, live: Vec<PaneId>, drawn: &[PaneId], zoomed: Option<PaneId>, creating: bool) {
        let now = Instant::now();
        if self.tree.as_ref() != Some(&(tree.clone(), at)) {
            self.drag = None;
            self.fade = Default::default();
            self.tools = None;
            self.tree = Some((tree, at));
            // Pane ids repeat between trees, so one new here was not born of a split, and a zoom differing from the last tree's was not toggled.
            (self.panes, self.born, self.entered, self.flip, self.zoom_seen) = (Vec::new(), None, None, None, zoomed);
        }
        if let Some(pane) = born(&self.panes, &live) {
            self.born = Some((pane, Glide::from(0.)));
            self.entered = Some((pane, now));
        }
        if zoomed != self.zoom_seen {
            // A lone pane already fills the card, so there is nothing to grow into.
            self.flip = expand::Flip::of(self.zoom_seen, zoomed, now).filter(|_| !self.still && live.len() > 1);
            self.zoom_seen = zoomed;
        }
        if self.flip.as_ref().is_some_and(|f| !live.contains(&f.pane)) {
            self.flip = None;
        }
        self.strips.retain(|p, _| live.contains(p));
        self.tools = self.tools.filter(|p| live.contains(p));
        if matches!(self.menu, Some(Place::Pane(Some(p))) if !live.contains(&p)) {
            self.menu = None;
        }
        self.panes = live;
        // Only the held tab's strip ends a hold, so one whose strip isn't drawn would never end.
        if creating || self.drag.as_ref().is_some_and(|(p, _)| !drawn.contains(p)) {
            self.drag = None;
        }
        if self.drag.is_none() && self.row.is_none() {
            (self.aim, self.at) = (None, None);
            self.slots.clear();
        }
    }

    /// The main area as last drawn and the panes in it holding a chat, which decide where a pane has room to split.
    pub(crate) fn room(&self) -> (Rect, HashSet<PaneId>) {
        (self.bounds, self.chats.clone())
    }

    pub(crate) fn hide(&mut self) {
        self.drag = None;
    }

    pub(crate) fn ghost_tab(&self, cx: &App) -> Option<Tab> {
        if let Some(panel) = self.row {
            return self.at.map(|_| Tab::Panel(panel));
        }
        let ((from, d), _) = (self.drag.as_ref()?, self.at?);
        if !d.away {
            return None;
        }
        self.workspaces.read(cx).get(self.tree()?)?.tree.pane(*from)?.tabs.get(d.from).cloned()
    }

    /// Worktree `tree`'s panes: all of them, or only the zoomed one.
    pub(crate) fn view(&mut self, frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Frame { side, tree, bar, fill, banner, ghost, mut draw } = frame;
        // gpui ends a drag on any mouse up, and one outside the panels never reaches the drop.
        if !cx.has_active_drag() {
            self.row = None;
        }
        self.bare = draw.panes.iter().filter(|(_, d)| d.bare).map(|(p, _)| *p).collect();
        self.chats = draw.panes.iter().filter(|(_, d)| d.chat).map(|(p, _)| *p).collect();
        let (root, zoomed) = {
            let t = &self.workspaces.read(cx)[tree.as_str()].tree;
            (t.root.clone(), t.zoomed.and_then(|z| t.pane(z)).cloned())
        };
        let card = fill.unwrap_or_else(pane_fill);
        draw.seams &= zoomed.is_none() && self.flip.is_none();
        let head = self.head(bar);
        let layout = self.workspaces.read(cx)[tree.as_str()].tree.drawn_layout(self.bounds);
        let ends = head::ends(&layout, self.bounds);
        (draw.lead, draw.trail) = (ends.map(|(first, _)| (first, head.lead)), ends.map(|(_, last)| (last, head.trail)));
        let body = match (self.flip_view(&mut draw, &tree, card, window, cx), zoomed) {
            (Some(flying), _) => flying,
            (None, Some(p)) => self.pane_view(&mut draw, &tree, &p, window, cx).into_any_element(),
            (None, None) => self.node_view(&mut draw, &tree, &root, Vec::new(), window, cx),
        };
        let this = cx.weak_entity();
        let measure = canvas(
            move |b, _, cx| {
                this.update(cx, |this, cx| {
                    let was = std::mem::replace(&mut this.bounds, rect(b)).w;
                    if was != this.bounds.w {
                        cx.emit(PanelsEvent::Resized(was));
                    }
                })
                .ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let marks = self.drop_marks(&tree, ghost, cx);
        // The measure goes in the card, so the panes' bounds leave out the side panel beside it.
        shell(fill, [measure.into_any_element(), body], side.into_iter().chain(marks.map(IntoElement::into_any_element)))
            .when_some(banner, |d, banner| d.child(banner))
            .on_drag_move(
                cx.listener(|this, e: &DragMoveEvent<strip::DragTab>, _, cx| this.aim_tab((e.event.position.x.into(), e.event.position.y.into()), cx)),
            )
            .on_drag_move(
                cx.listener(|this, e: &DragMoveEvent<tab_menu::DragRow>, _, cx| this.aim_row((e.event.position.x.into(), e.event.position.y.into()), cx)),
            )
            .on_drop(cx.listener(|this, _: &tab_menu::DragRow, _, cx| this.drop_row(cx)))
    }

    /// The New session form, framed as the panes are, its head floating over it without the side panel's toggle.
    pub(crate) fn page(&mut self, mut bar: BarFrame, fill: Option<Hsla>, side: Option<AnyElement>, body: AnyElement) -> Div {
        let caption = bar.caption.take().map(|c| strip_end(c).into_any_element());
        let head::Head { lead, .. } = self.head(bar);
        let top = head_row(Some(lead), caption).absolute().top_0().left_0().right_0();
        let card = div().relative().size_full().flex().child(body).child(top);
        shell(fill, [card.into_any_element()], side)
    }

    fn node_view(&mut self, draw: &mut Drawing, tree: &str, node: &Node<Tab>, path: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (axis, sizes, children) = match node {
            Node::Pane(p) => return self.pane_view(draw, tree, p, window, cx).into_any_element(),
            Node::Split { axis, sizes, children } => (*axis, sizes, children),
        };
        let born = self.born.as_ref().and_then(|(pane, glide)| {
            let j = children.iter().position(|c| matches!(c, Node::Pane(p) if p.id == *pane))?;
            let (_, at) = self.workspaces.read(cx).get(tree)?.tree.layout(self.bounds).into_iter().find(|(p, _)| p == pane)?;
            Some((j, glide.at(), at))
        });
        let sizes = born.map_or_else(|| sizes.clone(), |(j, t, _)| growing(sizes, j, t));
        let mut cells = Vec::new();
        for (j, (child, size)) in children.iter().zip(sizes).enumerate() {
            let inner = self.node_view(draw, tree, child, [path.as_slice(), &[j]].concat(), window, cx);
            let cell = div().relative().flex().flex_none().flex_basis(relative(size)).min_w_0().min_h_0();
            let cell = match born.filter(|(b, ..)| *b == j) {
                // At the size it grows to, so it slides in whole and a terminal in it starts at the right width.
                Some((_, _, at)) => {
                    let whole = match axis {
                        Axis::Row => div().flex_none().h_full().w(px(at.w)),
                        Axis::Column => div().flex_none().w_full().h(px(at.h)),
                    };
                    cell.overflow_hidden().when(axis == Axis::Column, |d| d.flex_col()).when(j == 0, |d| d.justify_end()).child(whole.child(inner))
                }
                None => cell.child(inner),
            };
            cells.push(match (j, axis) {
                (0, _) => cell,
                (_, Axis::Row) => cell.border_l(px(1.)).border_color(SEPARATOR).children(self.divider(&path, j, axis, draw.seams, cx)),
                (_, Axis::Column) => cell.border_t(px(1.)).border_color(SEPARATOR).children(self.divider(&path, j, axis, draw.seams, cx)),
            });
        }
        div()
            .size_full()
            .flex()
            .when(axis == Axis::Column, |d| d.flex_col())
            .children(cells)
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<Divider>, _, cx| {
                let d = e.drag(cx).clone();
                if d.path != path {
                    return;
                }
                let (at, len) = match axis {
                    Axis::Row => (e.event.position.x - e.bounds.left(), e.bounds.size.width),
                    Axis::Column => (e.event.position.y - e.bounds.top(), e.bounds.size.height),
                };
                this.resize_split(&d, at.into(), len.into(), cx);
            }))
            .into_any_element()
    }

    fn pane_view(&mut self, draw: &mut Drawing, tree: &str, pane: &Pane<Tab>, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = pane.id;
        let Some(dress) = draw.panes.remove(&p) else { return div().id(id(format!("pane:{p}"))) };
        let focused = self.workspaces.read(cx)[tree].tree.focused == p;
        let arriving = dress.arriving.clone();
        let lead = draw.lead.take_if(|(q, _)| *q == p).map(|(_, l)| l);
        let trail = draw.trail.take_if(|(q, _)| *q == p).map(|(_, t)| t);
        let bar = if dress.bare {
            (lead.is_some() || trail.is_some()).then(|| head_row(lead, trail))
        } else {
            let session = dress.session.map(|s| div().mr(px(4.)).child(s));
            let bar = self
                .tabs_head(draw, tree, pane, dress.tabs, lead, window, cx)
                .children(session)
                .children(self.expand_button(p, cx))
                .children(self.tools_button(p, cx))
                .children(trail);
            Some(match dress.arriving {
                Some(agent) => creating::arriving(&self.creates, &agent, creating::BAR, bar, window, cx),
                None => bar,
            })
        };
        let body = match dress.body {
            frame::Body::Page(body) => body,
            frame::Body::Empty => empty_pane().into_any_element(),
        };
        let entered = self.entered.filter(|(q, _)| *q == p).and_then(|(_, at)| creating::dock_in(Instant::now() - at, self.still));
        let docking = entered.or_else(|| arriving.and_then(|a| self.creates.read(cx).docking(&a, Instant::now(), self.still)));
        if docking.is_some() {
            window.request_animation_frame();
        }
        div()
            .id(id(format!("pane:{p}")))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .capture_any_mouse_down(dress.press)
            // An unfocused pane tracks no focus, so the press would bubble to the root, whose `track_focus` retakes focus from `focus_panel`.
            .when(!focused, |d| d.on_any_mouse_down(|_, window, _| window.prevent_default()))
            .when_some(docking, |d, o| d.opacity(o))
            .children(bar)
            .child(body)
    }

    /// A pane's tabs and its + menu, after `lead`, which the session strip and the expand button follow; a double-click on the strip's empty space
    /// expands it too, and along the card's top edge a press there moves the window.
    #[expect(clippy::too_many_arguments, reason = "a pane's strip, each from the frame")]
    fn tabs_head(
        &mut self,
        draw: &Drawing,
        tree: &str,
        pane: &Pane<Tab>,
        faces: frame::Faces,
        lead: Option<Div>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = pane.id;
        let at = self.workspaces.read(cx)[tree].tree.drawn_layout(self.bounds).into_iter().find(|(q, _)| *q == p).map(|(_, r)| r);
        let width = at.map_or(f32::MAX, |r| r.w);
        let top = at.is_some_and(|r| (r.y - self.bounds.y).abs() <= 1.);
        let filler = div().flex_1().min_w(px(16.)).self_stretch();
        let filler =
            if top { caption::drag_space(move_area(filler)) } else { filler }.id("pane-filler").on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    this.toggle_zoom(p, cx);
                }
            }));
        div()
            .h(px(drop::STRIP_H))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(STRIP_PAD))
            .border_b(px(1.))
            .border_color(SEPARATOR)
            .children(lead)
            .child(self.strip_tabs(draw, tree, pane, faces.tabs, compact(width), window, cx))
            .children(faces.mirror.map(|m| self.mirror_tab(p, m, draw.menus.actions.as_ref(), cx)))
            .child(self.new_tab_controls(Place::Pane(Some(p)), draw, cx).ml(px(2.)))
            .child(filler)
    }

    fn toggle_zoom(&mut self, p: PaneId, cx: &mut Context<Self>) {
        self.edit(cx, |w| {
            w.tree.focus(p);
            w.tree.toggle_zoom();
        });
        cx.emit(PanelsEvent::Changed);
    }

    /// Fills the pane card with the pane, or gives it back; none for a lone pane, which fills it already.
    fn expand_button(&self, p: PaneId, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let tree = &self.workspaces.read(cx).get(self.tree()?)?.tree;
        let zoomed = tree.zoomed == Some(p);
        if !zoomed && tree.panes().len() < 2 {
            return None;
        }
        // gpui keeps a tooltip as built while its element lives, so each state is its own element.
        let button = ui::control(div().id((if zoomed { "restore-pane" } else { "expand-pane" }, p)))
            .size(px(24.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .active(|s| s.bg(FILL_3))
            .group("pane-expand")
            .child(icon(if zoomed { "shrink" } else { "expand" }, 13., TEXT_2).group_hover("pane-expand", |s| s.text_color(TEXT)))
            .tooltip(move |window, cx| {
                Tooltip::new(format!(
                    "{}{}",
                    i18n::t(if zoomed { "Restore" } else { "Expand" }),
                    crate::settings::hint(&crate::actions::ZoomPane, cx).map(|k| format!(" ({k})")).unwrap_or_default()
                ))
                .build(window, cx)
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_zoom(p, cx);
            }));
        Some(button)
    }

    /// Follows a held tab over the panes; off its own strip, its siblings slide home and the drop lights up.
    fn aim_tab(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let Some(tree) = self.tree().map(str::to_string) else { return };
        if self.at == Some(at) {
            return;
        }
        let Some((from, d)) = self.drag.as_mut() else { return };
        let Some(w) = self.workspaces.read(cx).get(&tree) else { return };
        let t = &w.tree;
        let layout = t.drawn_layout(self.bounds);
        let tabs = t.pane(*from).map_or(0, |p| p.tabs.len());
        // `mid` reads the pointer, so it must be this move's.
        d.pointer = at.0;
        // Before its strip is laid out the tab has no middle; aiming then would read as away and park every page for a frame.
        let Some(mid) = d.mid() else { return };
        let chat_in = self.chats.contains(from) && matches!(t.pane(*from).and_then(|p| p.tabs.get(d.from)), Some(Tab::Term(_)));
        let aim = drop::aim(&layout, at, Some((*from, tabs)), mid, &self.slots, &self.bare, |p| min_w(&self.chats, p, chat_in));
        d.away = aim != Some(Aim::Home);
        (self.aim, self.at) = (aim, Some(at));
        cx.notify();
    }

    /// Follows a + menu row held over the panes, lighting where it would drop.
    fn aim_row(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let Some(tree) = self.tree() else { return };
        if self.at == Some(at) {
            return;
        }
        let (Some(w), Some(panel)) = (self.workspaces.read(cx).get(tree), self.row) else { return };
        // An open panel moves like its tab, so it can't split off the pane it alone fills.
        let from = w.panel_tab(panel).and_then(|(p, _)| Some((p, w.tree.pane(p)?.tabs.len())));
        let chat_in = panel == workspace::Panel::Sidechat;
        let aim = drop::aim(&w.tree.drawn_layout(self.bounds), at, from, at.0, &self.slots, &self.bare, |p| min_w(&self.chats, p, chat_in));
        (self.aim, self.at) = (aim, Some(at));
        cx.notify();
    }

    /// Drops the held + menu row where it was aimed.
    fn drop_row(&mut self, cx: &mut Context<Self>) {
        let (Some(panel), aim) = (self.row.take(), self.aim.take()) else { return };
        self.at = None;
        if let Some(Aim::To(to)) = aim {
            cx.emit(PanelsEvent::Place(panel, to));
        }
        cx.notify();
    }

    fn move_tab_to(&mut self, pane: PaneId, i: usize, to: workspace::tree::Target, cx: &mut Context<Self>) {
        self.edit(cx, |w| w.tree.move_tab(pane, i, to));
        cx.emit(PanelsEvent::Shown);
    }
}

/// A pane with no tabs.
fn empty_pane() -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .p(px(24.))
        .text_size(px(13.))
        .text_color(TEXT_3)
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(i18n::t("Nothing open")))
        .child(i18n::t("Press + to open a panel here."))
}

/// A strip's inset from each side of its pane.
const STRIP_PAD: f32 = 6.;

/// Whether the strip of a pane `width` px wide shows only its active tab's label, the rest as icons.
fn compact(width: f32) -> bool {
    width - 2. * STRIP_PAD <= 380.
}

/// Whether a pane holding `tabs` shows no strip: its only tab is a chat with nothing sent yet, by `fresh`, so it has nothing to switch between.
pub(super) fn bare(tabs: &[Tab], fresh: impl Fn(&str) -> bool) -> bool {
    matches!(tabs, [Tab::Term(t)] if fresh(t))
}

/// The pane a split just made: the one `now` has that `was` lacked, the rest unchanged.
fn born(was: &[PaneId], now: &[PaneId]) -> Option<PaneId> {
    let mut new = now.iter().filter(|p| !was.contains(p));
    let pane = new.next().copied().filter(|_| !was.is_empty() && now.len() == was.len() + 1);
    pane.filter(|_| new.next().is_none())
}

/// `sizes` with the cell at `born` grown `t` of the way from nothing, the rest sharing what it has yet to take.
fn growing(sizes: &[f32], born: usize, t: f32) -> Vec<f32> {
    let spare = sizes[born] * (1. - t);
    let rest = sizes.iter().sum::<f32>() - sizes[born];
    sizes.iter().enumerate().map(|(j, &s)| if j == born { s - spare } else { s + spare * s / rest }).collect()
}

/// The narrowest a chat's pane may get: below it the composer's controls overlap and its text wraps a few words a line.
const CHAT_MIN_W: f32 = 400.;

/// The narrowest pane `p` may get: wider when it is in `chats` or a chat comes into it.
pub(crate) fn min_w(chats: &HashSet<PaneId>, p: PaneId, chat_in: bool) -> f32 {
    if chat_in || chats.contains(&p) { CHAT_MIN_W } else { MIN_W }
}

pub(crate) fn rect(b: Bounds<Pixels>) -> Rect {
    Rect { x: b.origin.x.into(), y: b.origin.y.into(), w: b.size.width.into(), h: b.size.height.into() }
}

/// A pane card's colour with no wash: none where the window's glass shows through; in dark, the window's own colour, as a wash gives it.
pub(crate) fn bare_card() -> Option<Hsla> {
    (!see_through()).then(|| if is_dark() { WINDOW_SOLID.into() } else { SURFACE_SUNKEN.into() })
}

/// What fills a pane edge to edge: the bare card's colour, or a sunken tint over glass.
pub(crate) fn pane_fill() -> Hsla {
    bare_card().unwrap_or_else(|| SURFACE_SUNKEN.into())
}

/// A strip with no tabs, over a pane that shows none or the New session form: `lead` and `trail` at its ends, the space between a title bar.
fn head_row(lead: Option<Div>, trail: Option<AnyElement>) -> Div {
    div()
        .h(px(drop::STRIP_H))
        .flex_none()
        .flex()
        .items_center()
        .px(px(STRIP_PAD))
        .children(lead)
        .child(caption::drag_space(drag_area(div().flex_1().self_stretch())))
        .children(trail)
}

/// `caption` at a strip's far end, up to the card's edge and down to the strip's rule.
fn strip_end(caption: Div) -> Div {
    caption.self_stretch().mr(px(-STRIP_PAD))
}

/// The main area's frame: a bordered card holding `card`, with `beside` to its right. A wash fills the card; else the window's background shows round it.
pub(crate) fn shell(fill: Option<Hsla>, card: impl IntoIterator<Item = AnyElement>, beside: impl IntoIterator<Item = AnyElement>) -> Div {
    div().relative().flex_1().min_h_0().flex().flex_col().when(fill.is_none(), |d| d.bg(nav_fill())).child(
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .m(px(8.))
            .mt(px(card_top(strip_shown(), 8.)))
            .flex()
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .overflow_hidden()
                    .when_some(fill.or_else(bare_card), |d, fill| d.bg(fill))
                    .border_1()
                    .border_color(SEPARATOR)
                    .rounded(px(crate::desktop::chrome::CARD_RADIUS))
                    .children(card),
            )
            .children(beside),
    )
}

#[cfg(test)]
mod tests {
    use super::{bare, born, compact, growing};
    use workspace::{Panel, Tab};

    #[test]
    fn a_strip_with_at_most_380_inside_its_inset_collapses_its_inactive_tabs() {
        assert!(compact(392.) && compact(200.));
        assert!(!compact(393.));
    }

    #[test]
    fn only_a_pane_whose_one_tab_is_a_fresh_chat_goes_bare() {
        let fresh = |t: &str| t == "new";
        assert!(bare(&[Tab::Term("new".into())], fresh));
        assert!(!bare(&[Tab::Term("old".into())], fresh));
        assert!(!bare(&[Tab::Term("new".into()), Tab::Panel(Panel::Files)], fresh));
        assert!(!bare(&[], fresh));
    }

    #[test]
    fn a_split_bears_the_one_pane_it_adds_and_nothing_else_does() {
        assert_eq!(born(&[0, 1], &[0, 2, 1]), Some(2));
        assert_eq!([born(&[], &[0]), born(&[0, 1], &[0, 1]), born(&[0, 1], &[0]), born(&[0, 1], &[0, 2]), born(&[0], &[0, 1, 2])], [None; 5]);
    }

    #[test]
    fn a_born_cell_grows_from_nothing_while_the_rest_give_way_in_proportion() {
        assert_eq!(growing(&[0.25, 0.25, 0.5], 2, 0.), [0.5, 0.5, 0.]);
        assert_eq!(growing(&[0.25, 0.25, 0.5], 2, 0.5), [0.375, 0.375, 0.25]);
        assert_eq!(growing(&[0.25, 0.25, 0.5], 2, 1.), [0.25, 0.25, 0.5]);
    }
}
