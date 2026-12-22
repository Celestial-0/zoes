use crate::accounts::Key;
use crate::actions::{ResetZoom, ToggleFocus, ToggleSidebar, ZoomIn, ZoomOut};
use crate::desktop::Desktop;
use crate::desktop::caption::{self, HAS_CAPTION, card_top, strip_shown};
use crate::removal::{Inspection, Removal};
use crate::settings::Section;
use crate::sidebar::column::{changes_dot, has_changes};
use crate::status::Status;
use crate::terminals::close::Busy;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{self, State, icon_button_sized};
use workspace::tree::Axis;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Sessions,
    Activity,
    Automations,
    Board,
    Bots,
    Design,
    Settings,
}

pub use store::Layout;

pub(crate) const SEAM: f32 = 20.;

pub(crate) const INSET: f32 = 8.;
pub(crate) const CARD_RADIUS: f32 = 12.;

/// The page's own colour: dark pages are glass, so the solid window colour stands in.
pub(crate) fn card_fill() -> Hsla {
    if is_dark() { WINDOW_SOLID.into() } else { PAGE.into() }
}

pub(crate) fn framed() -> bool {
    theme::see_through() || HAS_CAPTION
}

/// A screen's page, inset and outlined as the panes' card is while the window shows through, where the page's fill alone draws no
/// edge, and on Windows, whose caption buttons sit in the card's corner as they do on the panes'.
pub(crate) fn page_frame(page: Div) -> AnyElement {
    if framed() {
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .p(px(INSET))
            .pt(px(card_top(strip_shown(), INSET)))
            .child(page.border_1().border_color(SEPARATOR).rounded(px(CARD_RADIUS)))
            .into_any_element()
    } else {
        page.into_any_element()
    }
}

/// Where content starts to clear the window's traffic lights, at 100%.
pub(crate) const LIGHTS: f32 = 91.;

/// The traffic lights' offset from the window's corner, at 100%.
pub(crate) const LIGHTS_AT: f32 = 14.;

/// Whether the window has traffic lights: AppKit draws them on macOS, and no other OS has them to hide or stand in for.
pub(crate) const HAS_LIGHTS: bool = cfg!(target_os = "macos");

pub(crate) const RAIL: f32 = 48.;

/// A sidebar column's title bar.
pub(crate) const HEADER: f32 = 42.;

/// A sidebar column whose right edge the user drags.
#[derive(Clone, Copy, PartialEq)]
pub enum Column {
    Projects,
}

#[derive(Clone, PartialEq)]
pub enum Overlay {
    Palette,
    AddRepo,
    Clone,
    More,
    Confirm,
    PairPhone,
    Handoff,
    NewBot,
    /// The settings sheet of a bot, by id.
    BotSettings(String),
    /// By bot id.
    DeleteBot(String),
    /// The merge of a bot worker's PR, by task id, asked once more.
    MergeBotPr(String),
    BotFeedback,
    BotActivity,
    BotNotes,
    BotSchedules,
    BotWelcome,
    BotSearch,
    AllThreads,
    NewThread,
    WorkerLog(String),
    WakeEditor,
    Boat,
    AddTo,
    /// The preview of an HTML page the agent left.
    Preview,
}

#[derive(Clone)]
pub enum Confirm {
    RemoveProject(String),
    /// `takes` is what its pocketd says goes with it, the worktrees its sessions' subagents worked in too.
    DeleteWorktree {
        removal: Removal,
        takes: Inspection,
    },
    DeleteLocal(String),
    DeleteScratch {
        path: String,
        dirty: usize,
        lost: usize,
    },
    /// A thread or worktree on a machine that can't be reached: it leaves this app, its folder stays there.
    Forget {
        project: String,
        key: String,
    },
    /// `failed`'s teardown failed, so nothing went; deleting anyway deletes `removal` again without teardowns.
    TeardownFailed {
        removal: Removal,
        failed: String,
        tail: String,
    },
    Discard(Vec<String>),
    CloseSession(String),
    CloseTerminals {
        ids: Vec<String>,
        busy: Busy,
        worktree: String,
    },
    Paste {
        pane: String,
        text: String,
    },
    CloseFile(String),
    Quit(usize),
    Relaunch(usize),
    #[cfg(not(target_os = "macos"))]
    RestartToUpdate(usize),
    OpenExternal(String),
    DeleteAutomation(String),
    DeleteTicket(String),
    ResetSection(Section),
    RevokeDevice {
        id: String,
        name: String,
    },
    /// Deletes the Zoes Cloud account signed in as this login.
    DeleteCloudAccount(String),
    /// Another device, `by`, signed this Mac, `device`, out of Zoes Cloud at `at` (Unix ms); OK closes it, the other
    /// button signs in again.
    CloudSignedOut {
        by: String,
        device: String,
        at: i64,
    },
    /// `uninstall` also stops pocketd on it, as its box is ticked.
    RemoveHost {
        id: String,
        name: String,
        uninstall: bool,
    },
    /// Removing a Boat machine deletes its sandbox and what's on it.
    DeleteBoatHost {
        id: String,
        name: String,
    },
    /// Windows' pocketd restarts to update, closing its terminals.
    UpdateHost {
        id: String,
        name: String,
        windows: bool,
    },
    RemoveAccount {
        key: Key,
        name: String,
    },
    SignOutAccount {
        key: Key,
        name: String,
    },
    /// A model from another provider, picked in the chat `agent`.
    SwitchAgent {
        agent: String,
        provider: String,
        model: String,
    },
    /// Takes the chat `agent` back to before its prompt `seq`: OK with its files, the other button the chat alone.
    /// `preview` is what going back with files does, until pocketd has answered none. With `resend`, an edit of the
    /// prompt is sent once it has.
    Rewind {
        agent: String,
        seq: i64,
        preview: Option<agents::checkpoints::Preview>,
        resend: bool,
    },
}

/// The sidebar row whose `⋯` menu is open.
#[derive(Clone, PartialEq)]
pub enum RowMenu {
    Project(String),
    ProjectMerge(String),
    Tree {
        project: String,
        tree: String,
    },
    /// The project's own Local, by its main worktree's path, or one the user added, by its id.
    Local {
        project: String,
        local: String,
    },
    Scratch(String),
    Session(String),
    Group(u32),
}

pub fn id(s: String) -> ElementId {
    ElementId::Name(s.into())
}

/// Armed by a press on a drag area. The window moves on the first mouse move, not the press, as a move takes the mouse up and the click with it.
struct WindowMove(bool);

impl Global for WindowMove {}

#[derive(Debug, PartialEq)]
enum BarPress {
    Arm,
    Zoom,
}

/// What a press on a drag area does; one on a control in it is the control's, so a quick second click doesn't zoom the window.
fn bar_press(click_count: usize, on_control: bool) -> Option<BarPress> {
    match click_count {
        _ if on_control => None,
        1 => Some(BarPress::Arm),
        2 => Some(BarPress::Zoom),
        _ => None,
    }
}

/// `bar` with the caption buttons at its far end, up to the page's edge, where the window has them; the room before them moves
/// the window, as the rest of a bar full of controls can't.
pub(crate) fn with_caption(bar: Div) -> Div {
    match caption::in_bar() {
        Some(buttons) => bar.pr_0().child(caption::drag_space(div().w(px(GRIP)).flex_none().self_stretch())).child(buttons.self_stretch()),
        None => bar,
    }
}

const GRIP: f32 = 40.;

pub fn drag_area(d: Div) -> Div {
    window_drag(d, true)
}

/// A `drag_area` whose double-click is left to the element, as a strip's empty space expands its pane.
pub fn move_area(d: Div) -> Div {
    window_drag(d, false)
}

fn window_drag(d: Div, zoom: bool) -> Div {
    let disarm = |_: &MouseUpEvent, _: &mut Window, cx: &mut App| cx.set_global(WindowMove(false));
    // Cleared on the way down, so only a control under this press, whose handler runs before ours on the way up, sets it.
    d.capture_any_mouse_down(|_, _, cx| cx.set_global(ui::ControlPress(false)))
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| match bar_press(ev.click_count, cx.global::<ui::ControlPress>().0) {
            Some(BarPress::Arm) => cx.set_global(WindowMove(true)),
            Some(BarPress::Zoom) if zoom => window.titlebar_double_click(),
            Some(BarPress::Zoom) | None => {}
        })
        .on_mouse_up(MouseButton::Left, disarm)
        .on_mouse_up_out(MouseButton::Left, disarm)
        .on_mouse_move(|_, window, cx| {
            if cx.try_global::<WindowMove>().is_some_and(|m| m.0) {
                cx.set_global(WindowMove(false));
                window.start_window_move();
            }
        })
}

pub fn state(status: Status, added: usize, removed: usize) -> State {
    match status {
        Status::NeedsYou => State::NeedsYou,
        Status::Failed => State::Failed,
        Status::Done => State::Done(added, removed),
        Status::Working => State::Working,
        Status::Idle => State::Idle(added, removed),
    }
}

/// A doc tab's bar over its content: breadcrumb and meta on the left, `right` on the far side.
pub fn doc_bar(crumbs: Vec<String>, meta: Vec<AnyElement>, right: impl IntoElement) -> Div {
    ui::page_bar()
        .border_t(px(0.5))
        .border_color(SEPARATOR)
        .bg(PAGE)
        .child(ui::breadcrumb(crumbs))
        .child(ui::meta_row(meta))
        .child(div().ml_auto().flex().flex_none().items_center().gap(px(8.)).child(right))
}

pub fn observe_banner() -> Div {
    div()
        .h(px(28.))
        .px(px(24.))
        .flex()
        .flex_none()
        .items_center()
        .text_size(px(12.5))
        .text_color(WAITING_TEXT)
        .bg(WAITING_BG)
        .child("Observe only — pocketd is managed elsewhere")
}

pub fn empty(text: impl Into<SharedString>) -> Div {
    div().p(px(16.)).text_size(px(13.5)).text_color(TEXT_2).child(text.into())
}

/// Where content starts to clear the traffic lights at `zoom`: their offset zooms, but AppKit keeps the buttons their own size.
/// A window without lights (`has_lights` false) has nothing to clear.
pub(crate) fn lights(has_lights: bool, zoom: f32) -> f32 {
    if has_lights { LIGHTS_AT + (LIGHTS - LIGHTS_AT) / zoom } else { 0. }
}

/// The left padding of a bar beside a lead column `lead` wide: `pad`, or past the traffic lights where they overhang it.
pub(crate) fn past_lights(has_lights: bool, zoom: f32, lead: f32, pad: f32) -> f32 {
    (lights(has_lights, zoom) - lead).max(pad)
}

/// The side of the sidebar toggle, in the sidebar's title bar, the rail's and the page bar's.
pub(crate) const TOGGLE: f32 = 28.;

/// Where the sidebar toggle sits in from the window's left edge when no traffic lights hold the corner: centred over the
/// rail, so the rail's toggle and the collapsed page's stay in one place.
pub(crate) const TOGGLE_AT: f32 = (RAIL - TOGGLE) / 2.;

/// The sidebar toggle the rail holds at its top where no traffic lights hold the corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum RailToggle {
    Hide,
    Show,
}

impl RailToggle {
    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Hide => "sidebar-collapse",
            Self::Show => "sidebar-expand",
        }
    }
}

/// The rail's sidebar toggle: none where the traffic lights hold the corner and the sidebar's own title bar has it;
/// elsewhere Hide in Sidebars, and Show in the drawer that Focus brings out.
pub(crate) fn rail_toggle(has_lights: bool, layout: Layout) -> Option<RailToggle> {
    (!has_lights).then_some(if layout == Layout::Sidebars { RailToggle::Hide } else { RailToggle::Show })
}

/// The sidebar's stretch of the title bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AsideTitle {
    /// It holds the sidebar toggle.
    pub(crate) toggle: bool,
    /// It draws the title bar's rule.
    pub(crate) rule: bool,
}

/// The sidebar's stretch of the title bar, with the lead column `lead` of the way out or the sidebar in the `drawer`.
/// Where the sidebar sits in the window (`Sidebars`, or the lead column sliding), the rule meets the rail's and the page's
/// in one line across the window. In the drawer it runs across the drawer with the rail's (`rail_rule`), but beside
/// traffic lights, whose top strip stays unruled. The toggle shows only where traffic lights hold the corner, since
/// elsewhere the rail holds it (`rail_toggle`).
pub(crate) fn aside_title(has_lights: bool, layout: Layout, lead: f32, drawer: bool) -> AsideTitle {
    let in_window = layout == Layout::Sidebars || lead > 0.;
    AsideTitle { toggle: has_lights && in_window, rule: in_window || (drawer && !has_lights) }
}

/// Whether the rail draws the title bar's rule: everywhere but the drawer's top strip beside traffic lights, which holds
/// only them.
pub(crate) fn rail_rule(has_lights: bool, drawer: bool) -> bool {
    !(has_lights && drawer)
}

/// The left padding of the sidebar's title bar, which overhangs the rail by `RAIL` less the 15pt it is drawn out: past the
/// traffic lights and the toggle that follows them, or the sidebar's own 8pt inset where the window has no lights and the
/// rail holds the toggle, matching the 8pt on its right.
pub(crate) fn aside_head_pad(has_lights: bool, zoom: f32) -> f32 {
    if has_lights { lights(true, zoom) - RAIL - 15. } else { 8. }
}

/// Whether the page bar's sidebar toggle shows in Focus, with the lead column `lead` wide. Beside traffic lights, always.
/// Without them, only once the lead column has gone: until then the rail's toggle, which the bar's replaces at
/// `TOGGLE_AT`, still holds the corner, and the bar's sliding in with the page would make two. The bar keeps its room
/// meanwhile, so the breadcrumb doesn't shift when it shows.
pub(crate) fn bar_toggle_shown(has_lights: bool, lead: f32) -> bool {
    has_lights || lead <= 0.
}

/// Whether stand-ins for the traffic lights show over the lead column `at` of the way out: only while it slides, when
/// the window's own lights hide, and only where the window has lights.
pub(crate) fn lights_drawn_in_lead(has_lights: bool, at: f32) -> bool {
    has_lights && at > 0. && at < 1.
}

/// Whether the traffic lights are put away with the collapsed sidebar: Settings keeps them, having no drawer to bring them back.
pub(crate) fn lights_hidden(layout: Layout, screen: Screen) -> bool {
    layout == Layout::Focus && screen != Screen::Settings
}

/// A top bar's left padding: past the traffic lights where they overhang the lead column, `lead` wide. Without lights,
/// `pad`, but in Focus the sidebar toggle the bar starts with sits at `TOGGLE_AT`, where the rail's was.
fn bar_pad(has_lights: bool, layout: Layout, screen: Screen, lead: f32, pad: f32, zoom: f32) -> f32 {
    if !has_lights {
        return if layout == Layout::Focus { TOGGLE_AT } else { pad };
    }
    // Only the lead column is left of the Sessions page; outside Focus, other screens put a column between.
    let overhung = layout == Layout::Focus || screen == Screen::Sessions;
    if overhung && !lights_hidden(layout, screen) { past_lights(true, zoom, lead, pad) } else { pad }
}

/// Zooms the window, moving the traffic lights so they stay in the zoomed title bar.
pub(crate) fn apply_zoom(zoom: f32, window: &mut Window) {
    window.set_zoom(zoom);
    #[cfg(target_os = "macos")]
    window.set_traffic_light_position(point(px(LIGHTS_AT * zoom), px(LIGHTS_AT * zoom)));
}

fn bounds(col: Column) -> (f32, f32) {
    match col {
        Column::Projects => (240., 420.),
    }
}

#[derive(Debug, PartialEq)]
enum Edge {
    Width(f32),
    Collapse,
    /// The sidebar is already collapsing, though its edge still hears the drag while it glides away.
    Ignore,
}

/// What dragging `col`'s edge to `width` in `layout` does.
fn dragged(col: Column, layout: Layout, width: f32) -> Edge {
    let (min, max) = bounds(col);
    match col {
        Column::Projects if layout != Layout::Sidebars => Edge::Ignore,
        Column::Projects if width < min => Edge::Collapse,
        _ => Edge::Width(width.clamp(min, max)),
    }
}

pub fn sidebar_toggled(layout: Layout) -> Layout {
    match layout {
        Layout::Sidebars => Layout::Focus,
        Layout::Focus => Layout::Sidebars,
    }
}

/// Pill buttons of the detail bars: `Primary` is the inverse one.
pub fn pill(id: impl Into<ElementId>, v: ui::Variant, icon_name: Option<&str>, label: &str) -> Stateful<Div> {
    ui::button(id, v, icon_name, label.to_string()).h(px(28.)).px(px(12.)).rounded(px(14.)).font_weight(FontWeight::MEDIUM)
}

pub(crate) fn popup_closing(id: &'static str, width: f32, on_out: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    ui::pop(div().id(id)).w(px(width)).p(px(5.)).flex().flex_col().occlude().on_mouse_down_out(on_out)
}

/// A `SEAM`-thick handle for the caller to place across an edge between cells laid out along `axis`, its line lit on
/// hover; double-clicking it calls `reset`.
pub(crate) fn seam_handle<T: 'static>(
    id: impl Into<ElementId>,
    axis: Axis,
    reset: impl Fn(&mut T, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Stateful<Div> {
    seam_handle_in(id, axis, move |this, _, cx| reset(this, cx), cx)
}

pub(crate) fn seam_handle_in<T: 'static>(
    id: impl Into<ElementId>,
    axis: Axis,
    reset: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Stateful<Div> {
    let line = div().absolute().group_hover("seam", |s| s.bg(SEPARATOR_STRONG));
    let line = match axis {
        Axis::Row => line.top_0().bottom_0().left(px(SEAM / 2.)).w(px(1.)),
        Axis::Column => line.left_0().right_0().top(px(SEAM / 2.)).h(px(1.)),
    };
    grip(id, axis, reset, cx).child(line)
}

/// A seam handle that shows no line on hover, for an edge the panes either side already draw.
pub(crate) fn seam_grip<T: 'static>(
    id: impl Into<ElementId>,
    axis: Axis,
    reset: impl Fn(&mut T, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Stateful<Div> {
    grip(id, axis, move |this, _, cx| reset(this, cx), cx)
}

fn grip<T: 'static>(
    id: impl Into<ElementId>,
    axis: Axis,
    reset: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    cx: &mut Context<T>,
) -> Stateful<Div> {
    // Occludes so the press starts a resize, not the drag area's window move.
    let handle = div().id(id).group("seam").absolute().occlude();
    let handle = match axis {
        Axis::Row => handle.top_0().bottom_0().w(px(SEAM)).cursor_col_resize(),
        Axis::Column => handle.left_0().right_0().h(px(SEAM)).cursor_row_resize(),
    };
    handle.on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            if e.click_count == 2 {
                reset(this, window, cx);
            }
        }),
    )
}

impl Desktop {
    pub(crate) fn detail_bar(&self, crumb: Div, right: impl IntoElement, cx: &mut Context<Self>) -> Div {
        let (pad, toggle) = self.bar_start(14., cx);
        drag_area(div())
            .h(px(42.))
            .flex_none()
            .pl(px(pad))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b(px(0.5))
            .border_color(SEPARATOR)
            .text_size(px(13.))
            .children(toggle)
            .child(crumb)
            .child(div().flex().flex_none().items_center().gap(px(8.)).child(right))
            .map(with_caption)
    }

    pub(crate) fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.sidebar.update(cx, |s, _| s.pin_drawer());
        self.layout = sidebar_toggled(self.layout);
        self.save_soon(cx);
        cx.notify();
    }

    pub(crate) fn zoom_in(&mut self, _: &ZoomIn, window: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(self.store.appearance.zoomed_in(), window, cx);
    }

    pub(crate) fn zoom_out(&mut self, _: &ZoomOut, window: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(self.store.appearance.zoomed_out(), window, cx);
    }

    pub(crate) fn reset_zoom(&mut self, _: &ResetZoom, window: &mut Window, cx: &mut Context<Self>) {
        self.set_zoom(100, window, cx);
    }

    fn set_zoom(&mut self, percent: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.store.appearance.zoom = Some(percent);
        apply_zoom(self.store.appearance.zoom_factor(), window);
        self.save_soon(cx);
        cx.notify();
    }

    pub(crate) fn toggle_focus(&mut self, _: &ToggleFocus, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_sidebar(&ToggleSidebar, window, cx);
    }

    /// The user's width for `col`, the design's `fallback` until they drag its edge.
    pub fn width(&self, col: Column, fallback: f32) -> f32 {
        let (min, max) = bounds(col);
        self.widths[col as usize].map_or(fallback, |w| w.clamp(min, max))
    }

    pub(crate) fn drag_edge(&mut self, col: Column, width: f32, cx: &mut Context<Self>) {
        match dragged(col, self.layout, width) {
            Edge::Width(width) => self.widths[col as usize] = Some(width),
            Edge::Collapse => self.layout = Layout::Focus,
            Edge::Ignore => return,
        }
        self.save_soon(cx);
        cx.notify();
    }

    pub(crate) fn reset_width(&mut self, col: Column, cx: &mut Context<Self>) {
        self.widths[col as usize] = None;
        self.save_soon(cx);
        cx.notify();
    }

    /// A top bar's left padding, `pad` unless the traffic lights overhang it, and the sidebar toggle it starts with.
    pub(crate) fn bar_start(&self, pad: f32, cx: &mut Context<Self>) -> (f32, Option<Stateful<Div>>) {
        let toggle = |name: &str, cx: &mut Context<Self>| {
            icon_button_sized("focus-toggle", name, TOGGLE, TEXT_2)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_focus(&crate::actions::ToggleFocus, window, cx)))
        };
        let lead = self.lead_width(cx);
        let pad = bar_pad(HAS_LIGHTS, self.layout, self.screen, lead, pad, self.store.appearance.zoom_factor());
        let toggle = (self.layout == Layout::Focus).then(|| {
            toggle("sidebar-expand", cx)
                .relative()
                .when(has_changes(self.repo(cx)), |d| d.child(changes_dot()))
                .when(!bar_toggle_shown(HAS_LIGHTS, lead), |d| d.invisible())
        });
        (pad, toggle)
    }

    /// The page's top bar: sidebar toggle, breadcrumb and meta on the left, `right` on the far side.
    pub fn page_bar(&self, crumbs: Vec<String>, meta: Vec<AnyElement>, right: impl IntoElement, cx: &mut Context<Self>) -> Div {
        let (pad, toggle) = self.bar_start(12., cx);
        drag_area(ui::page_bar())
            .pl(px(pad))
            .children(toggle)
            .child(ui::breadcrumb(crumbs))
            .child(ui::meta_row(meta))
            .child(div().ml_auto().flex().flex_none().items_center().gap(px(8.)).child(right))
            .map(with_caption)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AsideTitle, BarPress, Column, Edge, Layout, RAIL, RailToggle, Screen, TOGGLE_AT, aside_head_pad, aside_title, bar_pad, bar_press, bar_toggle_shown,
        dragged, lights, lights_drawn_in_lead, past_lights, rail_rule, rail_toggle, sidebar_toggled,
    };

    #[test]
    fn a_double_click_on_a_bar_zooms_the_window_but_not_on_a_control_in_it() {
        assert_eq!([bar_press(1, false), bar_press(2, false), bar_press(3, false)], [Some(BarPress::Arm), Some(BarPress::Zoom), None]);
        assert_eq!([bar_press(1, true), bar_press(2, true)], [None, None]);
    }

    #[test]
    fn the_projects_sidebar_collapses_once_dragged_under_its_narrowest() {
        let projects = [100., 239., 240., 300., 900.].map(|w| dragged(Column::Projects, Layout::Sidebars, w));
        assert_eq!(projects, [Edge::Collapse, Edge::Collapse, Edge::Width(240.), Edge::Width(300.), Edge::Width(420.)]);
    }

    #[test]
    fn a_collapsing_sidebar_ignores_the_rest_of_the_drag() {
        assert_eq!([100., 300.].map(|w| dragged(Column::Projects, Layout::Focus, w)), [Edge::Ignore, Edge::Ignore]);
    }

    #[test]
    fn cmd_b_swaps_the_projects_sidebar_for_the_rail_and_brings_it_back() {
        assert_eq!([Layout::Sidebars, Layout::Focus].map(sidebar_toggled), [Layout::Focus, Layout::Sidebars]);
    }

    #[test]
    fn bars_clear_the_traffic_lights_only_where_they_show_over_the_bar() {
        let got = [(Layout::Focus, Screen::Sessions, 0.), (Layout::Focus, Screen::Settings, 0.), (Layout::Sidebars, Screen::Sessions, 272.)]
            .map(|(l, s, lead)| bar_pad(true, l, s, lead, 10., 1.));
        assert_eq!(got, [10., 91., 10.]);
    }

    #[test]
    fn a_bar_keeps_clear_of_the_traffic_lights_as_the_lead_column_moves_under_them() {
        let got = [(Layout::Focus, 0.), (Layout::Focus, 28.), (Layout::Sidebars, 28.), (Layout::Sidebars, 164.)]
            .map(|(l, lead)| bar_pad(true, l, Screen::Sessions, lead, 10., 1.));
        assert_eq!(got, [10., 10., 63., 10.]);
    }

    #[test]
    fn the_traffic_lights_take_less_of_a_zoomed_in_window_and_more_of_a_zoomed_out_one() {
        assert_eq!([lights(true, 1.), lights(true, 2.), lights(true, 0.5)], [91., 52.5, 168.]);
        assert_eq!([past_lights(true, 1., RAIL, 10.), past_lights(true, 2., RAIL, 10.), past_lights(true, 0.5, RAIL, 10.)], [43., 10., 120.]);
    }

    #[test]
    fn without_traffic_lights_bars_keep_their_own_padding_and_the_collapsed_toggle_sits_over_the_rail() {
        assert_eq!([lights(false, 1.), past_lights(false, 1., 0., 10.)], [0., 10.]);
        let got = [
            (Layout::Sidebars, Screen::Sessions, 28.),
            (Layout::Sidebars, Screen::Board, 0.),
            (Layout::Focus, Screen::Sessions, 0.),
            (Layout::Focus, Screen::Settings, 0.),
        ]
        .map(|(l, s, lead)| bar_pad(false, l, s, lead, 14., 1.));
        assert_eq!(got, [14., 14., TOGGLE_AT, TOGGLE_AT]);
    }

    #[test]
    fn without_traffic_lights_the_page_bar_shows_its_sidebar_toggle_only_once_the_rail_and_its_toggle_have_slid_away() {
        let collapsing = [RAIL + 272., 120., 30., 0.].map(|lead| bar_toggle_shown(false, lead));
        assert_eq!(collapsing, [false, false, false, true]);
        assert_eq!([RAIL + 272., 0.].map(|lead| bar_toggle_shown(true, lead)), [true, true]);
        let pads = [RAIL + 272., 120., 0.].map(|lead| bar_pad(false, Layout::Focus, Screen::Sessions, lead, 12., 1.));
        assert_eq!(pads, [TOGGLE_AT; 3], "the bar keeps the toggle's room as it slides, so nothing shifts when it shows");
    }

    #[test]
    fn the_rail_holds_the_sidebar_toggle_only_where_no_traffic_lights_hold_the_corner() {
        assert_eq!([Layout::Sidebars, Layout::Focus].map(|l| rail_toggle(true, l)), [None, None]);
        assert_eq!([Layout::Sidebars, Layout::Focus].map(|l| rail_toggle(false, l)), [Some(RailToggle::Hide), Some(RailToggle::Show)]);
    }

    #[test]
    fn the_sidebar_title_bar_draws_its_rule_wherever_the_sidebar_sits_in_the_window_and_its_toggle_only_beside_traffic_lights() {
        let title = |toggle, rule| AsideTitle { toggle, rule };
        let mac = [(Layout::Sidebars, 0., false), (Layout::Focus, 0.5, false), (Layout::Focus, 0., false), (Layout::Focus, 0., true)]
            .map(|(l, lead, drawer)| aside_title(true, l, lead, drawer));
        assert_eq!(mac, [title(true, true), title(true, true), title(false, false), title(false, false)]);
        let other = [(Layout::Sidebars, 0., false), (Layout::Focus, 0.5, false), (Layout::Focus, 0., false), (Layout::Focus, 0., true)]
            .map(|(l, lead, drawer)| aside_title(false, l, lead, drawer));
        assert_eq!(other, [title(false, true), title(false, true), title(false, false), title(false, true)]);
    }

    #[test]
    fn the_drawer_leaves_out_the_title_bar_rule_only_beside_traffic_lights() {
        assert_eq!([(true, false), (true, true), (false, false), (false, true)].map(|(l, d)| rail_rule(l, d)), [true, false, true, true]);
    }

    #[test]
    fn the_sidebar_title_starts_past_the_lights_and_their_toggle_or_close_to_the_edge_without_them() {
        assert_eq!([aside_head_pad(true, 1.), aside_head_pad(false, 1.), aside_head_pad(false, 2.)], [28., 8., 8.]);
    }

    #[test]
    fn stand_in_lights_cover_the_lead_column_only_while_it_slides_and_only_where_the_window_has_lights() {
        assert_eq!([0., 0.5, 1.].map(|at| lights_drawn_in_lead(true, at)), [false, true, false]);
        assert_eq!([0., 0.5, 1.].map(|at| lights_drawn_in_lead(false, at)), [false; 3], "Linux and Windows have none to cover");
    }
}
