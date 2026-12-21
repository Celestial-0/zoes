pub(crate) mod aside;
pub(crate) mod column;
pub(crate) mod drawer;
mod filter;
pub(crate) mod fold;
pub(crate) mod header;
pub(crate) mod host;
pub(crate) mod machine_menu;
pub(crate) mod merged;
pub(crate) mod open;
pub(crate) mod rail;
pub(crate) mod rename;
mod reorder;
pub(crate) mod row_menu;
mod scratch;
pub(crate) mod sections;
pub(crate) mod sessions;
mod tree_card;

use crate::desktop::Desktop;
use crate::desktop::chrome::{Column, HAS_LIGHTS, HEADER, Layout, RAIL, RowMenu, Screen, id, lights_drawn_in_lead, state};
use crate::desktop::project::Placement;
use crate::git_ui::pull_requests;
use crate::glide::Glide;
use crate::inbox::Inbox;
use crate::modals::host_finder::Opener;
use crate::region;
use crate::renames::{self, Renames, Slot};
use crate::sidebar::fold::{Closing, Fold};
use crate::sidebar::header::{HeaderEvent, ProjectsHeader};
use crate::sidebar::machine_menu::MachineMenu;
use crate::sidebar::rail::Rail;
use crate::sidebar::rename::Rename;
use crate::sidebar::reorder::Reorder;
use crate::sidebar::sections::{Kind, Organize, TreeRow};
use crate::sidebar::sessions::SessionList;
use crate::sidebar::tree_card::Hover;
use crate::spaces::Space;
use crate::status::{self, Card};
use crate::util::{ago_long, basename, now_ms};
use agents::Agents;
use agents::hosts::Link;
use aside::{AsideFrame, Body, CardFrame, MachineMark, RowMark, SidebarEvent, Tools, TreeFrame};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use store::sections::Sort;
use theme::*;

/// Whether `cards` hold a Bot's session, which marks its checkout's row with the bot icon.
fn holds_bot(cards: &[Card]) -> bool {
    cards.iter().any(|c| !c.bot.is_empty())
}

pub(crate) struct State {
    pub machines: crate::machines::Machines,
    pub merges: merged::Merges,
    pub flashed: open::Flash,
}

impl State {
    pub fn new(store: &store::Store) -> Self {
        Self { machines: crate::machines::Machines::new(store.sidebar.machine.as_deref()), merges: merged::Merges::default(), flashed: open::Flash::default() }
    }
}

fn rolled_state(cards: &[Card]) -> Option<ui::State> {
    rolled(cards).map(|(s, _)| s)
}

/// `cards`' most urgent state and how many of them are in it.
fn rolled(cards: &[Card]) -> Option<(ui::State, usize)> {
    status::leading(cards.iter().map(|c| c.status)).map(|(s, n)| (state(s, 0, 0), n))
}

/// The cards in `tree`: those opened in it as a Local, else those whose folder it holds, as `tree_of` places folders.
pub(crate) fn in_tree(cards: Vec<Card>, tree: Option<&str>, tree_of: impl Fn(&str) -> Option<String>) -> Vec<Card> {
    cards.into_iter().filter(|c| if c.local.is_empty() { tree_of(&c.cwd).as_deref() == tree } else { Some(c.local.as_str()) == tree }).collect()
}

/// The row a folder in `tree` sits under: `tree` while the project's pocketd lists it (`listed`, `None` until it has),
/// else the project's `main` one, as a folder in a worktree the project doesn't list belongs to its main one.
pub(crate) fn row_of(tree: Option<String>, listed: Option<&[agents::worktrees::Tree]>, main: impl FnOnce() -> Option<String>) -> Option<String> {
    match (&tree, listed) {
        (Some(t), Some(rows)) if !rows.iter().any(|r| &r.path == t) => main(),
        _ => tree,
    }
}

/// Seconds the page takes to slide off the sidebar or back over it: slower than the app's usual spring, as it moves
/// the whole page.
const LEAD_RESPONSE: f32 = 0.38;

/// How far out the lead column rests in `layout`.
fn lead_stop(layout: Layout) -> f32 {
    match layout {
        Layout::Focus => 0.,
        Layout::Sidebars => 1.,
    }
}

/// How wide the lead column is `at` a point between shut and out, `full` wide when out.
fn lead_width(at: f32, full: f32) -> f32 {
    full * at.clamp(0., 1.)
}

/// How a project's row folds its checkout and worktrees.
struct ProjectRow {
    git: bool,
    open: bool,
    setting_up: bool,
}

impl ProjectRow {
    fn new(worktrees: Option<&[git::Worktree]>, collapsed: bool, setups: &HashMap<String, String>) -> Self {
        let git = worktrees.is_some_and(|w| !w.is_empty());
        let open = git && !collapsed;
        let setting_up = !open && worktrees.into_iter().flatten().any(|w| setting_up(setups, &w.path));
        Self { git, open, setting_up }
    }

    /// Folded, the row stands for all its trees; open, their rows do.
    fn selected(&self, current: Option<&str>) -> bool {
        current.is_some() && !self.open
    }
}

/// Whether a terminal is setting up `tree`; `setups` maps terminals to the worktree they set up.
fn setting_up(setups: &HashMap<String, String>, tree: &str) -> bool {
    setups.values().any(|t| t == tree)
}

/// A tree's branch; a detached one names its folder.
pub(crate) fn tree_place(w: &git::Worktree) -> String {
    if w.branch.is_empty() || w.branch == "detached" { basename(&w.path) } else { w.branch.clone() }
}

/// A worktree row's label and hover tip: its given name over its `tree_place`.
fn tree_label(w: &git::Worktree, agents: &Agents) -> (String, String) {
    let place = tree_place(w);
    match agents.given_name(&w.path) {
        Some(title) => (title.to_string(), place),
        None => (place.clone(), place),
    }
}

/// The colour a working tree's label sweeps from; `None` while it isn't working, or motion is reduced.
fn sweep_base(state: Option<ui::State>, selected: bool, reduce_motion: bool) -> Option<Token> {
    (state == Some(ui::State::Working) && !reduce_motion).then_some(label_color(selected))
}

fn label_color(selected: bool) -> Token {
    if selected { TEXT } else { TEXT_BODY }
}

/// A tree row's label, sweeping from `sweeps` while its tree works.
fn tree_name(tree: &str, label: String, sweeps: Option<Token>) -> AnyElement {
    match sweeps {
        Some(base) => ui::sweep(id(format!("aside-sweep:{tree}")), label.into(), base).into_any_element(),
        None => label.into_any_element(),
    }
}

fn row_was(renames: &Renames, tree: &str, label: &str) -> Option<(String, Instant)> {
    let now = Instant::now();
    // An unnamed tree shows its branch, so a branch rename renames it too.
    [Slot::Name, Slot::Branch].into_iter().find_map(|slot| renames.was(tree, slot, label, now)).map(|(from, at)| (from.to_string(), at))
}

/// A tree row's label: decoding out of the one it replaced while a rename is fresh, else as `tree_name` draws it.
fn row_name(was: Option<&(String, Instant)>, tree: &str, label: String, state: Option<ui::State>, selected: bool, reduce_motion: bool) -> AnyElement {
    let was = was.map(|(from, at)| (from.as_str(), *at));
    renames::decoding(format!("aside-rename:{tree}:{label}"), was, &label, label_color(selected), reduce_motion)
        .unwrap_or_else(|| tree_name(tree, label, sweep_base(state, selected, reduce_motion)))
}

/// `label` bright and semibold while its tree is done, which lasts until it is viewed.
/// Styled outside the marquee, which measures the label in the style it inherits.
fn done_name(label: AnyElement, state: Option<ui::State>) -> AnyElement {
    match state {
        Some(ui::State::Done(..)) => div().text_color(TEXT).font_weight(FontWeight::SEMIBOLD).child(label).into_any_element(),
        _ => label,
    }
}

pub struct Sidebar {
    pub(crate) search: Entity<InputState>,
    pub(crate) sessions: Entity<SessionList>,
    pub(crate) machine_menu: Entity<MachineMenu>,
    /// Where a right-click opened the row menu; `None` drops it under its `···` button.
    pub(crate) menu_at: Option<Point<Pixels>>,
    /// The sidebar's right edge at its last paint: its column clips what's drawn past it, menus included.
    pub(crate) edge: std::rc::Rc<std::cell::Cell<Option<Pixels>>>,
    pub(crate) inbox: Entity<Inbox>,
    pub(crate) rail: Entity<Rail>,
    pub(crate) agent_cli: Entity<crate::agent_cli::AgentCli>,
    /// The worktree row being renamed.
    pub(crate) rename: Option<Rename>,
    /// Which row's hover card shows.
    pub(crate) hover: Hover,
    pub(crate) header: Entity<ProjectsHeader>,
    pub(crate) organize: Organize,
    pub(crate) closing: Closing,
    /// Set only while the sidebar draws; see `Desktop::placed`.
    pub(crate) placement: RefCell<Option<Placement>>,
    frame: Option<AsideFrame>,
    /// The lead column, between its `lead_stop`s.
    pub(crate) lead: Glide,
    reorder: Reorder,
    pub(crate) drawer: drawer::Drawer,
}

impl Sidebar {
    pub fn new(agent_skips: std::collections::BTreeSet<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions…"));
        let sessions = cx.new(|_| SessionList::new(search.clone()));
        let inbox = cx.new(|cx| Inbox::new(window, cx));
        let rail = cx.new(|_| Rail::default());
        let header = cx.new(|cx| ProjectsHeader::new(window, cx));
        let machine_menu = cx.new(|_| MachineMenu::new());
        Self {
            search,
            sessions,
            machine_menu,
            menu_at: None,
            edge: Default::default(),
            inbox,
            rail,
            agent_cli: cx.new(|_| crate::agent_cli::AgentCli::new(agent_skips)),
            rename: None,
            hover: Hover::default(),
            header,
            organize: Organize::default(),
            closing: Closing::default(),
            placement: RefCell::default(),
            frame: None,
            lead: Glide::default().response(LEAD_RESPONSE),
            reorder: Reorder::default(),
            drawer: Default::default(),
        }
    }

    /// Steps the lead column toward `layout`; true while it still moves.
    pub(crate) fn tick(&mut self, layout: Layout, now: Instant, reduce_motion: bool) -> bool {
        self.lead.tick(lead_stop(layout), now, reduce_motion)
    }

    pub(crate) fn query(&self, cx: &App) -> String {
        self.header.read(cx).filter.query(cx)
    }

    pub(crate) fn lit(&self, cx: &App, project: &str, tree: Option<&str>) -> bool {
        self.header.read(cx).filter.lit(project, tree)
    }

    /// Shuts the drawer; one still out stays where it is as the sidebar, rather than the page sliding off it again.
    pub(crate) fn pin_drawer(&mut self) {
        if self.drawer.open {
            self.lead = Glide::from(1.).response(LEAD_RESPONSE);
        }
        self.drawer.shut();
    }

    pub(crate) fn menu_open(&self, cx: &App) -> bool {
        self.rail.read(cx).update_open || self.inbox.read(cx).open || self.header.read(cx).menu_open() || self.machine_menu.read(cx).is_open()
    }

    pub(crate) fn close(&mut self, fold: Fold, cx: &mut Context<Self>) {
        self.closing.start(fold);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(fold::SHUTTING + Duration::from_millis(50)).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn shut_menus(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.menu_at = None;
        self.rail.update(cx, |r, cx| r.shut(cx));
        self.inbox.update(cx, |i, cx| i.shut(cx));
        self.header.update(cx, |h, cx| h.shut(cx));
        self.machine_menu.update(cx, |m, cx| m.shut(cx));
    }
}

impl Desktop {
    pub(crate) fn sidebar_subs(sidebar: &Entity<Sidebar>, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let (search, sessions, machine_menu, inbox, rail, header) = {
            let s = sidebar.read(cx);
            (s.search.clone(), s.sessions.clone(), s.machine_menu.clone(), s.inbox.clone(), s.rail.clone(), s.header.clone())
        };
        vec![
            cx.observe(sidebar, |_, _, cx| cx.notify()),
            cx.subscribe_in(sidebar, window, Self::on_sidebar_event),
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&sessions, window, Self::on_sessions_event),
            cx.subscribe_in(&header, window, Self::on_header_event),
            cx.observe(&header, |_, _, cx| cx.notify()),
            cx.subscribe_in(&inbox, window, Self::on_inbox_event),
            cx.observe(&inbox, |_, _, cx| cx.notify()),
            cx.subscribe_in(&machine_menu, window, Self::on_machine_menu_event),
            cx.observe(&machine_menu, |_, _, cx| cx.notify()),
            cx.subscribe_in(&rail, window, Self::on_rail_event),
            cx.observe(&rail, |_, _, cx| cx.notify()),
        ]
    }

    fn on_header_event(&mut self, header: &Entity<ProjectsHeader>, ev: &HeaderEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            HeaderEvent::Menu(menu) => {
                self.close_menus(cx);
                header.update(cx, |h, cx| h.show(*menu, cx));
            }
            HeaderEvent::OpenFilter => self.open_filter(window, cx),
            HeaderEvent::FilterKey(key) => self.filter_key(key, window, cx),
            HeaderEvent::Filtered => self.filtered(cx),
            HeaderEvent::FilterClosed => self.shut_filtered_folds(cx),
            HeaderEvent::NewGroup => self.new_group(None, window, cx),
            HeaderEvent::Sort(sort) => {
                self.store.sections.sort = *sort;
                self.store.save();
            }
            HeaderEvent::GroupBy(group_by) => {
                self.store.sections.group_by = *group_by;
                self.store.save();
            }
            HeaderEvent::FoldAll(fold) => {
                let ids: Vec<String> = self.aside.merges.projects().iter().map(|m| m.id.clone()).collect();
                let folds: Vec<Fold> =
                    if *fold { ids.iter().filter(|p| !self.store.collapsed.contains(*p)).cloned().map(Fold::Project).collect() } else { vec![] };
                self.sidebar.update(cx, |s, cx| folds.into_iter().for_each(|f| s.close(f, cx)));
                self.store.collapsed = if *fold { ids.into_iter().collect() } else { Default::default() };
                self.store.save();
            }
            HeaderEvent::OpenFolder => self.open_folder(Opener::Sidebar, window, cx),
            HeaderEvent::CloneProject => self.clone_project(window, cx),
        }
        cx.notify();
    }

    fn on_sidebar_event(&mut self, _: &Entity<Sidebar>, ev: &SidebarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            SidebarEvent::SelectTree { project, tree, progress } => {
                if let Some(tree) = tree.as_ref().filter(|_| *progress) {
                    self.creates.update(cx, |c, _| c.show_progress(tree));
                }
                self.select_tree(project.clone(), tree.clone(), cx);
            }
            SidebarEvent::NewPlace(project) => self.new_place(project.clone(), window, cx),
            SidebarEvent::Bell => self.toggle_inbox(cx),
            SidebarEvent::Collapse => self.toggle_sidebar(&crate::actions::ToggleSidebar, window, cx),
            SidebarEvent::ToggleProject(p) => {
                self.store.toggle(p);
                if self.store.collapsed.contains(p) {
                    self.sidebar.update(cx, |s, cx| s.close(Fold::Project(p.clone()), cx));
                }
                self.store.save();
                cx.notify();
            }
            SidebarEvent::OpenChanges => self.show_panel(workspace::Panel::Changes, cx),
            SidebarEvent::Rename(tree) => self.start_rename(tree.clone(), window, cx),
            SidebarEvent::Renamed { tree, title } => self.save_rename(tree, title, cx),
            SidebarEvent::GroupRenamed { group, name } => {
                self.store.sections.rename_group(*group, name);
                self.store.save();
                cx.notify();
            }
            SidebarEvent::DropTree { project, from, to } => {
                let keys = self.row_keys(project, cx);
                self.store.sections.move_tree(project, keys, from, to);
                self.store.save();
                cx.notify();
            }
            SidebarEvent::DropProject { path, onto, section } => {
                if self.store.sections.sort == Sort::Manual {
                    self.store.move_project(path, onto);
                }
                self.drop_into(path, *section);
                cx.notify();
            }
            SidebarEvent::DropInto { path, section } => {
                self.drop_into(path, *section);
                cx.notify();
            }
            SidebarEvent::TogglePins => {
                self.store.sections.pins_folded = !self.store.sections.pins_folded;
                if self.store.sections.pins_folded {
                    self.sidebar.update(cx, |s, cx| s.close(Fold::Pinned, cx));
                }
                self.store.save();
                cx.notify();
            }
            SidebarEvent::ToggleGroup { id, clicks } => {
                // A double-click's second click undoes the fold its first made.
                self.store.sections.toggle_group(*id);
                if self.store.sections.group(*id).is_some_and(|g| g.folded) {
                    self.sidebar.update(cx, |s, cx| s.close(Fold::Group(*id), cx));
                }
                self.store.save();
                if *clicks > 1 {
                    return self.start_group_rename(*id, window, cx);
                }
                cx.notify();
            }
            SidebarEvent::NewSession => self.start_session_action(window, cx),
            SidebarEvent::ToggleLane(lane) => {
                self.store.sections.toggle_lane(*lane);
                if self.store.sections.lane_folded(*lane) {
                    self.sidebar.update(cx, |s, cx| s.close(Fold::Lane(*lane), cx));
                }
                self.store.save();
                cx.notify();
            }
            SidebarEvent::ToggleOther => {
                self.store.sections.other_folded = !self.store.sections.other_folded;
                if self.store.sections.other_folded {
                    self.sidebar.update(cx, |s, cx| s.close(Fold::Other, cx));
                }
                self.store.save();
                cx.notify();
            }
            SidebarEvent::ToggleScratch => {
                self.store.scratch_folded = !self.store.scratch_folded;
                if self.store.scratch_folded {
                    self.sidebar.update(cx, |s, cx| s.close(Fold::Scratch, cx));
                }
                self.store.save();
                cx.notify();
            }
            SidebarEvent::NewScratch => self.new_session_without_project(window, cx),
            SidebarEvent::DropScratch { from, to } => {
                self.store.move_project(from, to);
                self.store.save();
                cx.notify();
            }
            SidebarEvent::Menu(ev) => self.on_menu_event(ev.clone(), window, cx),
            SidebarEvent::DismissWhatsNew => self.dismiss_whats_new(cx),
            SidebarEvent::OpenFolder => self.open_folder(Opener::Sidebar, window, cx),
            SidebarEvent::CloneProject => self.clone_project(window, cx),
            SidebarEvent::Drag(col, width) => self.drag_edge(*col, *width, cx),
            SidebarEvent::ResetWidth(col) => self.reset_width(*col, cx),
        }
    }

    pub(crate) fn open_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.sidebar.read(cx).header.clone().update(cx, |h, cx| h.open_filter(window, cx));
        cx.notify();
    }

    /// How wide the expanded sidebar is.
    pub(crate) fn aside_width(&self) -> f32 {
        self.width(Column::Projects, 272.)
    }

    /// How wide the lead column is now, as it moves between layouts; Settings, a page of its own, has none.
    pub(crate) fn lead_width(&self, cx: &App) -> f32 {
        if self.screen == Screen::Settings {
            return 0.;
        }
        lead_width(self.sidebar.read(cx).lead.at(), RAIL + self.aside_width())
    }

    /// The lead column: the rail and the sidebar beside it, and nothing in Focus. They keep their width as it narrows,
    /// so the page slides over them.
    pub(crate) fn lead(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let (at, wide) = (self.sidebar.read(cx).lead.at(), self.aside_width());
        let out = at > 0.;
        // Bots on a bots.v2 pocketd swaps the Projects sidebar for the bot list; the rail and the sidebar's stretch of the
        // title bar stay.
        let listed = self.bots_listed();
        if out {
            self.sync_rail(cx);
            if listed {
                self.sync_aside_head(cx);
                self.sync_bot_list(cx);
            } else {
                self.sync_aside(cx);
            }
        }
        let rail = div().flex_none().h_full().child(region::cached(&self.sidebar.read(cx).rail, region::column(RAIL)));
        let column = if listed {
            let head = region::cached(&self.sidebar, StyleRefinement::default().w(px(wide)).flex_none().h(px(HEADER)));
            let list = region::cached(&self.bot_screens.list, StyleRefinement::default().w(px(wide)).flex_1().min_h_0());
            div().w(px(wide)).h_full().flex().flex_col().child(head).child(list).into_any_element()
        } else {
            region::cached(&self.sidebar, region::column(wide))
        };
        let side = div().flex_none().h_full().child(column);
        div()
            .relative()
            .flex()
            .flex_none()
            .h_full()
            .w(px(lead_width(at, RAIL + wide)))
            .overflow_hidden()
            .when(out, |d| d.child(rail).child(side))
            .when(lights_drawn_in_lead(HAS_LIGHTS, at), |d| d.child(drawer::drawn_lights(self.store.appearance.zoom_factor(), window)))
    }

    /// `state` of a tree in `p`, as a row shows it: a host that can't be reached has nothing working, so its spinners stop.
    pub(super) fn calm(&self, p: &str, state: Option<ui::State>) -> Option<ui::State> {
        let unreachable = hosts::split(p).0.is_some_and(|h| !self.fleet.hosts.links.online(h));
        state.filter(|s| !(unreachable && *s == ui::State::Working))
    }

    pub(super) fn tree_cards(&self, project: &str, tree: &str, cx: &App) -> Vec<Card> {
        let listed = self.agents.projects.get(project).map(Vec::as_slice);
        in_tree(self.cards(project, cx), Some(tree), |cwd| row_of(self.tree_of(cwd, cx), listed, || self.tree_of(project, cx)))
    }

    pub(crate) fn sync_aside(&self, cx: &mut Context<Self>) {
        self.machine_menu_set(cx);
        self.projects_header(cx);
        let frame = self.placed(cx, |cx| self.aside_frame(false, cx));
        self.sidebar.update(cx, |s, cx| s.set_frame(frame, cx));
    }

    /// Hands the sidebar only what its stretch of the title bar shows, drawn over the bot list.
    fn sync_aside_head(&self, cx: &mut Context<Self>) {
        self.machine_menu_set(cx);
        let frame = self.placed(cx, |cx| self.aside_frame(true, cx));
        self.sidebar.update(cx, |s, cx| s.set_frame(frame, cx));
    }

    /// `head_only` leaves out the lists, which the title bar's stretch doesn't show.
    fn aside_frame(&self, head_only: bool, cx: &mut Context<Self>) -> AsideFrame {
        let reduce_motion = cx.reduce_motion();
        let query = self.sidebar.read(cx).query(cx);
        let sidebar = self.sidebar.read(cx);
        let title = crate::desktop::chrome::aside_title(HAS_LIGHTS, self.layout, sidebar.lead.at(), sidebar.drawer.open);
        AsideFrame {
            width: self.aside_width(),
            seam: self.overlay.is_none(),
            reduce_motion,
            scratch: if head_only { None } else { self.scratch_frame(&query, cx) },
            body: if head_only { Body::Empty(String::new()) } else { self.body_frame(&query, cx) },
            collapse: title.toggle,
            rule: title.rule,
            head_pad: crate::desktop::chrome::aside_head_pad(HAS_LIGHTS, self.store.appearance.zoom_factor()),
            tools: self
                .tools_in_aside(cx)
                .then(|| Tools { unseen: crate::inbox::count(&self.agents), inbox: Inbox::hung_from(&self.sidebar.read(cx).inbox, cx) }),
            new_keys: crate::settings::hint(&crate::actions::StartSession, cx),
            update: self.updates.update.clone(),
            star: self.star.read(cx).visible().then(|| self.star.clone()),
            menu: self.row_menu.as_ref().filter(|m| !matches!(m, RowMenu::Session(_))).and(self.menu_frame(cx)),
            head_only,
        }
    }

    fn row_machine(&self, project: &str) -> Option<MachineMark> {
        let host = hosts::split(project).0?;
        let space = Space::Host(host.to_string());
        let asleep = self.is_boat(host) && self.fleet.hosts.links.get(host) == Some(&Link::Asleep);
        Some(MachineMark {
            glyph: if asleep { "moon" } else { self.space_glyph(&space) },
            tint: self.space_colour(&space),
            name: self.host_name(host),
            offline: self.space_offline(&space),
        })
    }

    /// A tree's pull request icon, if it has one.
    fn pr_mark(&self, tree: &str) -> Option<(&'static str, Token)> {
        self.prs.get(tree).map(pull_requests::glyph)
    }

    pub(super) fn tree_frame(
        &self,
        p: &str,
        row: &TreeRow,
        current: Option<&str>,
        setups: &HashMap<String, String>,
        sub: Option<String>,
        cx: &App,
    ) -> TreeFrame {
        let key = row.key.as_str();
        let selected = current == Some(key);
        let hovered = self.sidebar.read(cx).hover.shows(key).is_some();
        let when = || self.tree_cards(p, key, cx).iter().map(|c| c.at).max().map(|at| ago_long(at, now_ms())).filter(|w| !w.is_empty());
        let lit = self.sidebar.read(cx).lit(cx, self.aside.merges.id_of(p), Some(key));
        let base = |label: String, state, mark, pr, renames, menus, shows_pr: bool| TreeFrame {
            project: p.to_string(),
            key: key.to_string(),
            was: row_was(&self.renames, key, &label),
            card: hovered.then(|| CardFrame {
                pr: self.prs.get(key).filter(|_| shows_pr).cloned(),
                when: when(),
                ticket: crate::bots::origin::tree_ticket_line(&self.agents, key),
            }),
            label,
            tip: row.tip.clone(),
            kind: row.kind,
            ix: row.ix,
            sub: None,
            machine: self.row_machine(p),
            selected,
            state,
            mark,
            pr,
            diff: None,
            bot: false,
            lit,
            renames,
            menus,
        };
        match row.kind {
            Kind::Worktree => {
                let (failed, setting) = (self.creates.read(cx).failed(key), setting_up(setups, key));
                let cards = self.tree_cards(p, key, cx);
                let state = self.calm(p, rolled_state(&cards).filter(|_| !failed && !setting));
                let mark = if failed {
                    RowMark::Failed
                } else if setting {
                    RowMark::Setting
                } else {
                    RowMark::Status
                };
                let diff = self.repos.get(key).filter(|r| !r.files.is_empty()).map(|r| r.totals);
                let bot = holds_bot(&cards);
                TreeFrame { diff, sub, bot, ..base(row.label.clone(), state, mark, self.pr_mark(key), self.agents.names_offered(), true, true) }
            }
            Kind::Own | Kind::Local => {
                let own = row.kind == Kind::Own;
                let renames = self.agents.renames_offered(key);
                let pins = self.store.projects.iter().any(|k| k == p);
                let cards = self.tree_cards(p, key, cx);
                let state = self.calm(p, rolled_state(&cards));
                let (label, sub) = match sub {
                    Some(project) if own => (project, Some(self.local_name(key))),
                    sub => (self.local_name(key), sub),
                };
                let bot = holds_bot(&cards);
                TreeFrame { sub, bot, ..base(label, state, RowMark::Status, self.pr_mark(key).filter(|_| own), renames, pins || renames, own) }
            }
        }
    }
}

/// `label`, then `sub` dimmed after it. An `editing` field has no width of its own, so it takes the room `sub` leaves.
fn with_sub(label: AnyElement, sub: Option<String>, editing: bool) -> AnyElement {
    match sub {
        Some(sub) => div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(div().min_w_0().truncate().when(editing, |d| d.flex_1()).child(label))
            .child(div().flex_none().text_size(px(12.)).text_color(TEXT_4).child(sub))
            .into_any_element(),
        None => label,
    }
}

#[cfg(test)]
mod tests {
    use super::{ProjectRow, in_tree, lead_stop, lead_width, row_of, setting_up, sweep_base, tree_label};
    use crate::desktop::chrome::Layout;
    use crate::status::{self, Card};
    use agents::{Agents, Summary};
    use std::collections::HashMap;

    fn card(id: &str, cwd: &str) -> Card {
        status::card(&Summary { id: id.into(), status: "idle".into(), attached: true, ..Default::default() }, cwd)
    }

    fn ids(cards: Vec<Card>) -> Vec<String> {
        cards.into_iter().map(|c| c.id).collect()
    }

    fn tree_of(cwd: &str) -> Option<String> {
        match cwd {
            "/p" | "/p/src" => Some("/p".into()),
            "/wt" => Some("/wt".into()),
            _ => None,
        }
    }

    #[test]
    fn the_lead_column_widens_evenly_from_nothing_to_the_rail_and_sidebar() {
        assert_eq!([Layout::Focus, Layout::Sidebars].map(|l| lead_width(lead_stop(l), 320.)), [0., 320.]);
        assert_eq!([lead_width(0.25, 320.), lead_width(0.5, 320.), lead_width(1.2, 320.)], [80., 160., 320.]);
    }

    #[test]
    fn a_trees_cards_are_those_whose_folder_it_holds() {
        let cards = vec![card("a", "/p"), card("b", "/wt"), card("c", "/p/src"), card("d", "/lost")];
        assert_eq!(ids(in_tree(cards, Some("/p"), tree_of)), vec!["a", "c"]);
    }

    #[test]
    fn a_locals_cards_are_those_opened_in_it_whatever_their_folder() {
        let local = |id: &str, local: &str| Card { local: local.into(), ..card(id, "/p") };
        let cards = vec![card("a", "/p"), local("b", "l1"), local("c", "l2")];
        assert_eq!(ids(in_tree(cards.clone(), Some("l1"), tree_of)), vec!["b"]);
        assert_eq!(ids(in_tree(cards, Some("/p"), tree_of)), vec!["a"]);
    }

    #[test]
    fn a_session_in_a_worktree_pocketd_leaves_off_the_sidebar_sits_under_the_main_row() {
        let listed = [agents::worktrees::Tree { path: "/p".into(), is_main: true, ..Default::default() }];
        let tree_of = |cwd: &str| if cwd.starts_with("/agents/fork") { Some("/agents/fork".to_string()) } else { tree_of(cwd) };
        let row = |cwd: &str| row_of(tree_of(cwd), Some(&listed), || Some("/p".into()));
        let cards = vec![card("a", "/p"), card("fork", "/agents/fork/src")];
        assert_eq!(ids(in_tree(cards, Some("/p"), row)), vec!["a", "fork"]);
        assert_eq!(row_of(Some("/wt".into()), None, || Some("/p".into())), Some("/wt".into()), "kept until pocketd lists the project");
    }

    #[test]
    fn no_tree_holds_the_cards_outside_every_tree() {
        let cards = vec![card("a", "/p"), card("d", "/lost")];
        assert_eq!(ids(in_tree(cards, None, tree_of)), vec!["d"]);
    }

    fn tree(path: &str, main: bool) -> git::Worktree {
        git::Worktree { path: path.into(), branch: String::new(), main, made: false, created: None }
    }

    #[test]
    fn a_git_project_folds_even_with_only_its_checkout() {
        let none = HashMap::new();
        let fold = |trees: &[git::Worktree], collapsed| {
            let r = ProjectRow::new(Some(trees), collapsed, &none);
            (r.git, r.open)
        };
        let got = [fold(&[], false), fold(&[tree("/p", true)], false), fold(&[tree("/p", true), tree("/wt", false)], true)];
        assert_eq!(got, [(false, false), (true, true), (true, false)]);
    }

    #[test]
    fn a_folded_project_shows_its_worktrees_setting_up_and_an_open_one_leaves_it_to_their_rows() {
        let setups: HashMap<String, String> = [("term".to_string(), "/wt".to_string())].into();
        let trees = [tree("/p", true), tree("/wt", false)];
        let folded = ProjectRow::new(Some(&trees), true, &setups).setting_up;
        let open = ProjectRow::new(Some(&trees), false, &setups).setting_up;
        assert_eq!((folded, open, setting_up(&setups, "/wt"), setting_up(&setups, "/p")), (true, false, true, false));
    }

    #[test]
    fn a_folded_row_is_selected_on_any_of_its_trees_and_an_open_one_leaves_it_to_their_rows() {
        let trees = [tree("/p", true), tree("/wt", false)];
        let selected = |collapsed, current| ProjectRow::new(Some(&trees), collapsed, &HashMap::new()).selected(current);
        let got = [selected(true, Some("/wt")), selected(false, Some("/wt")), selected(false, Some("/p")), selected(true, None)];
        assert_eq!(got, [true, false, false, false]);
    }

    #[test]
    fn a_worktree_shows_its_name_over_its_branch_and_a_detached_one_its_folder() {
        let named = git::Worktree { path: "/wt/calm-otter".into(), branch: "fix-login".into(), main: false, made: false, created: None };
        let (mut name, none) = (Agents::default(), Agents::default());
        name.set_name("/wt/calm-otter", "Fix the login form");
        assert_eq!(tree_label(&named, &name), ("Fix the login form".into(), "fix-login".into()));
        assert_eq!(tree_label(&named, &none), ("fix-login".into(), "fix-login".into()));
        let detached = git::Worktree { branch: "detached".into(), ..named };
        assert_eq!(tree_label(&detached, &none), ("calm-otter".into(), "calm-otter".into()));
        assert_eq!(tree_label(&detached, &name), ("Fix the login form".into(), "calm-otter".into()));
    }

    #[test]
    fn only_a_working_trees_label_sweeps_and_never_with_motion_reduced() {
        let got = [
            sweep_base(Some(ui::State::Working), false, false),
            sweep_base(Some(ui::State::Working), true, false),
            sweep_base(Some(ui::State::NeedsYou), false, false),
            sweep_base(None, false, false),
            sweep_base(Some(ui::State::Working), false, true),
        ];
        assert_eq!(got, [Some(theme::TEXT_BODY), Some(theme::TEXT), None, None, None]);
    }

    #[test]
    fn a_checkout_is_marked_when_a_bot_session_runs_in_it() {
        let card = |bot: serde_json::Value| {
            let s: agents::Summary = serde_json::from_value(serde_json::json!({"id": "a1", "bot": bot})).unwrap();
            crate::status::card(&s, "/repo")
        };
        assert!(super::holds_bot(&[card(serde_json::json!({"role": "dev", "name": "Dev"}))]));
        assert!(!super::holds_bot(&[card(serde_json::Value::Null)]));
        assert!(!super::holds_bot(&[]));
    }
}
