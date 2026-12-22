//! Settings › Machines: the bar's count, and the table that `ssh_hosts` and `cloud_machines` fill with this Mac and
//! the machines it reaches, each on its own network or over SSH.

pub(crate) mod dialog;
mod onboard;
mod sheet;

pub(crate) use sheet::SHEET_DROP;

use super::{Settings, SettingsEvent, dropdown};
use agents::hosts::Link;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use hosts::stats::Level;
use i18n::{t, tf};
use theme::*;

/// The table's columns past the machine's own: CPU, Memory, Access, and its ⋯.
const CPU_W: f32 = 112.;
const MEMORY_W: f32 = 144.;
const ACCESS_W: f32 = 208.;
const ACTIONS_W: f32 = 32.;
const GAP: f32 = 16.;
/// The panel's corner, which its last row's fill follows.
pub(super) const PANEL_RADIUS: f32 = 16.;

/// How a row's status line starts: the shape says the state, the colour repeats it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Glyph {
    Done,
    /// Spins while it lasts.
    Working,
    Needs,
    Failed,
    /// A Boat machine asleep.
    Idle,
}

/// A host's link as its row's glyph: a failure that tries again needs a look, one that stopped has failed.
pub(super) fn link_glyph(link: Option<&Link>) -> Glyph {
    match link {
        Some(Link::Online { .. }) => Glyph::Done,
        Some(Link::Connecting | Link::Waking) => Glyph::Working,
        Some(Link::Asleep) => Glyph::Idle,
        Some(Link::Failed(_)) => Glyph::Failed,
        Some(Link::Retrying(_) | Link::Unknown) | None => Glyph::Needs,
    }
}

/// How many machines are ready, still connecting, or can't connect, for the bar's line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Counts {
    pub ready: usize,
    pub connecting: usize,
    pub failed: usize,
    pub asleep: usize,
}

impl Counts {
    /// Counts an SSH host by its link; one never linked is neither.
    pub fn host(&mut self, link: Option<&Link>) {
        match link {
            Some(Link::Online { .. }) => self.ready += 1,
            Some(Link::Connecting | Link::Waking | Link::Retrying(_)) => self.connecting += 1,
            Some(Link::Asleep) => self.asleep += 1,
            Some(Link::Failed(_)) => self.failed += 1,
            Some(Link::Unknown) | None => {}
        }
    }

    /// Counts an account machine by this Mac's link to it; one not dialled yet is neither.
    pub fn machine(&mut self, reach: Option<&agents::direct::Reach>) {
        use agents::direct::Reach;
        match reach {
            Some(Reach::Connected { .. }) => self.ready += 1,
            Some(Reach::Connecting) => self.connecting += 1,
            Some(Reach::Unreachable(_)) => self.failed += 1,
            None => {}
        }
    }

    /// "4 ready · 1 connecting · 1 asleep · 1 can't connect", leaving out what's none.
    pub fn line(self) -> String {
        let mut line = tf("{} ready", &[&self.ready.to_string()]);
        if self.connecting > 0 {
            line += &tf(" \u{b7} {} connecting", &[&self.connecting.to_string()]);
        }
        if self.asleep > 0 {
            line += &tf(" \u{b7} {} asleep", &[&self.asleep.to_string()]);
        }
        if self.failed > 0 {
            line += &tf(" \u{b7} {} can\u{2019}t connect", &[&self.failed.to_string()]);
        }
        line
    }
}

/// A meter's bar, as wide as `pct` but never so thin it vanishes.
pub(super) fn bar_fraction(pct: f32) -> f32 {
    pct.clamp(2., 100.) / 100.
}

fn level_text(level: Level, normal: Token) -> Token {
    match level {
        Level::Normal => normal,
        Level::Busy => WAITING_TEXT,
        Level::Critical => FAILED_TEXT,
    }
}

/// The status line's glyph, 12px, spinning while it works.
pub(super) fn glyph(id: impl Into<ElementId>, g: Glyph, size: f32) -> AnyElement {
    let (name, color) = match g {
        Glyph::Done => ("state-done", SUCCESS),
        Glyph::Working => ("state-working", WORKING),
        Glyph::Needs => ("state-needs", WAITING),
        Glyph::Failed => ("state-failed", FAILED),
        Glyph::Idle => ("state-idle", TEXT_3),
    };
    let glyph = icon(name, size, color);
    if g != Glyph::Working {
        return glyph.into_any_element();
    }
    glyph
        .with_animation(id, Animation::new(std::time::Duration::from_millis(1600)).repeat(), |s, t| {
            s.with_transformation(Transformation::rotate(percentage(t)))
        })
        .into_any_element()
}

/// What a row shows in its Machine column.
pub(super) struct Who {
    pub id: SharedString,
    pub icon: &'static str,
    pub name: String,
    pub glyph: Glyph,
    pub line: String,
}

/// The Machine column: the kind's glyph, then the name over its status line.
fn who(w: Who) -> Div {
    let status = div()
        .id(SharedString::from(format!("{}-status", w.id)))
        .h(px(16.))
        .flex_none()
        .flex()
        .items_start()
        .gap(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(TEXT_2)
        .child(div().flex_none().mt(px(2.)).child(glyph(SharedString::from(format!("{}-glyph", w.id)), w.glyph, 12.)))
        .child(div().flex_1().min_w_0().truncate().child(w.line.clone()))
        .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(w.line.clone()).build(window, cx));
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.))
        .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(w.name))
        .child(status);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(div().w(px(16.)).flex_none().flex().justify_center().child(icon(w.icon, 16., TEXT_2)))
        .child(text)
}

/// A row's CPU and Memory: the figure over a thin bar, coloured once it's busy.
pub(super) fn meters(cpu: f32, mem_used: String, mem_total: String, mem_pct: f32) -> [Div; 2] {
    let meter = |w: f32, value: Div, pct: f32, level: Level| {
        let fill = div().h_full().w(relative(bar_fraction(pct))).bg(level_text(level, TEXT_3));
        div()
            .w(px(w))
            .flex_none()
            .flex()
            .flex_col()
            .child(div().mb(px(4.)).text_size(px(12.)).text_color(TEXT_BODY).whitespace_nowrap().child(value))
            .child(div().h(px(3.)).w_full().rounded(px(2.)).bg(FILL_3).overflow_hidden().child(fill))
    };
    let (cpu_level, mem_level) = (Level::of(cpu), Level::of(mem_pct));
    let cpu_value = div().text_color(level_text(cpu_level, TEXT_BODY)).child(format!("{cpu:.0}%"));
    let mem_value = div()
        .flex()
        .child(div().text_color(level_text(mem_level, TEXT_BODY)).child(mem_used))
        .child(div().text_color(TEXT_3).child(format!(" / {mem_total} GB")));
    [meter(CPU_W, cpu_value, cpu, cpu_level), meter(MEMORY_W, mem_value, mem_pct, mem_level)]
}

/// The CPU and Memory columns left empty, for a machine with no readings.
fn no_meters() -> Div {
    div().w(px(CPU_W + GAP + MEMORY_W)).flex_none()
}

/// "Here": the chip This Mac's Access column leads with.
pub(super) fn chip(label: &'static str) -> AnyElement {
    ui::tag(t(label)).into_any_element()
}

/// "On your network", for a machine reached directly.
pub(super) fn on_your_network() -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .whitespace_nowrap()
        .text_size(px(13.))
        .text_color(TEXT_2)
        .child(icon("machine-wifi", 14., TEXT_2))
        .child(t("On your network"))
        .into_any_element()
}

/// One machine's row in the table's grid, with `under` below it: its password form or install panel.
pub(super) struct Line {
    pub who: Who,
    pub meters: Option<[Div; 2]>,
    pub access: Vec<AnyElement>,
    pub actions: Option<Div>,
}

pub(super) fn grid_row(line: Line) -> Div {
    let meters = match line.meters {
        Some(m) => div().flex().flex_none().gap(px(GAP)).children(m),
        None => no_meters(),
    };
    div()
        .min_h(px(52.))
        .px(px(12.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(GAP))
        .child(who(line.who))
        .child(meters)
        .child(div().w(px(ACCESS_W)).flex_none().flex().items_center().gap(px(6.)).children(line.access))
        .child(div().w(px(ACTIONS_W)).flex_none().flex().justify_end().items_center().children(line.actions))
}

/// A row and what opens under it, as one block of the list: `last` follows the panel's corners.
pub(super) fn block(row: Stateful<Div>, under: Vec<AnyElement>, form: bool, last: bool) -> Div {
    let row = row.when(last && under.is_empty(), |r| r.rounded_b(px(PANEL_RADIUS)));
    div()
        .flex()
        .flex_col()
        .when(form, |d| d.bg(FILL_1))
        .when(!last, |d| d.border_b_1().border_color(SEPARATOR))
        .when(last, |d| d.rounded_b(px(PANEL_RADIUS)))
        .child(row)
        .children(under)
}

/// The column names over the rows.
fn columns() -> Div {
    let head = |label: &'static str, w: Option<f32>| match w {
        Some(w) => div().w(px(w)).flex_none().child(t(label)),
        None => div().flex_1().min_w_0().child(t(label)),
    };
    div()
        .px(px(12.))
        .pb(px(6.))
        .flex()
        .gap(px(GAP))
        .text_size(px(12.))
        .line_height(relative(1.45))
        .text_color(TEXT_2)
        .border_b_1()
        .border_color(SEPARATOR)
        .child(head("Machine", None))
        .child(head("CPU", Some(CPU_W)))
        .child(head("Memory", Some(MEMORY_W)))
        .child(head("Access", Some(ACCESS_W)))
        .child(div().w(px(ACTIONS_W)).flex_none())
}

/// "Other machines", heading the rows past This Mac.
fn group_head(label: &'static str) -> Div {
    div()
        .h(px(40.))
        .px(px(12.))
        .pt(px(16.))
        .flex()
        .items_center()
        .border_b_1()
        .border_color(SEPARATOR)
        .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT_2).child(t(label)))
}

/// The rounded panel a table sits on, its columns named on top.
fn surface() -> Div {
    div().pt(px(8.)).flex().flex_col().rounded(px(PANEL_RADIUS)).bg(SURFACE).shadow(vec![ui::ring(HAIRLINE, 1.).inset()]).child(columns())
}

/// A table's line when it has no rows.
pub(super) fn empty_note(text: &'static str) -> Div {
    div().px(px(12.)).py(px(32.)).flex().justify_center().text_size(px(13.)).text_color(TEXT_2).child(t(text))
}

/// The machines table: This Mac, then Other machines.
pub(super) fn panel(here: Vec<Div>, others: Vec<Div>) -> Div {
    let empty = others.is_empty().then(|| empty_note("No other machines yet."));
    surface().children(here).child(group_head("Other machines")).children(empty).children(others)
}

/// A table of its own under the machines table, for one provider's machines.
pub(super) fn provider_panel(rows: Vec<Div>, empty: &'static str) -> Div {
    let empty = rows.is_empty().then(|| empty_note(empty));
    surface().children(empty).children(rows)
}

type Pick = Box<dyn Fn(&mut Settings, &mut Context<Settings>)>;

/// One of a ⋯ menu's rows.
pub(super) struct Item {
    pub label: String,
    pub enabled: bool,
    /// Red, under a rule: Remove.
    pub danger: bool,
    pub on: Pick,
}

impl Item {
    pub fn new(label: impl Into<String>, on: impl Fn(&mut Settings, &mut Context<Settings>) + 'static) -> Self {
        Self { label: label.into(), enabled: true, danger: false, on: Box::new(on) }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }

    pub fn danger(self) -> Self {
        Self { danger: true, ..self }
    }
}

/// The menu that a row's ⋯ opens.
pub(super) const MORE_MENU: &str = "host-actions";

/// A row's ⋯ and, while `owner`'s is open, its menu hung from the button's right edge.
pub(super) fn more(i: usize, owner: String, name: &str, items: Vec<Item>, s: &Settings, cx: &mut Context<Settings>) -> Div {
    let open = s.menu == Some(MORE_MENU) && s.projects.host_menu.as_deref() == Some(owner.as_str());
    let button = div()
        .id(("machine-more", i))
        .size(px(24.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .tab_index(0)
        .when(open, |d| d.bg(FILL_3))
        .hover(|d| d.bg(FILL_3))
        .child(icon("machine-more", 12., if open { TEXT } else { TEXT_2 }))
        .tooltip({
            let label = tf("Actions for {}", &[name]);
            move |window, cx| gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        });
    let button = super::focus_ring(button);
    let button = dropdown::trigger_with(button, open, move |this| (this.menu, this.projects.host_menu) = (Some(MORE_MENU), Some(owner.clone())), cx);
    let menu = open.then(|| {
        let rows: Vec<AnyElement> = items
            .into_iter()
            .enumerate()
            .flat_map(|(n, item)| {
                let rule = item.danger.then(|| div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(SEPARATOR).into_any_element());
                let on = item.on;
                let row = div()
                    .id(("machine-menu-row", i * 16 + n))
                    .px(px(8.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .line_height(relative(1.45))
                    .text_color(if !item.enabled {
                        TEXT_4
                    } else if item.danger {
                        FAILED_TEXT
                    } else {
                        TEXT
                    })
                    .child(t(&item.label).to_string())
                    .when(item.enabled, |d| {
                        d.cursor_pointer().hover(|d| d.bg(FILL_3)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.menu = None;
                            on(this, cx);
                            cx.notify();
                        }))
                    });
                rule.into_iter().chain([row.into_any_element()])
            })
            .collect();
        ui::menu_in(
            SharedString::from(format!("machine-menu-in-{i}")),
            dropdown::shuts(popover(), MORE_MENU, cx).min_w(px(200.)).p(px(4.)).flex().flex_col().children(rows),
        )
    });
    div().relative().flex_none().child(button).children(menu.map(|m| ui::dropdown_right(30., m)))
}

/// A floating surface as the design system draws one: the popover fill, its ring and a soft shadow.
pub(super) fn popover() -> Div {
    div().bg(POPOVER).rounded(px(R_POPOVER)).occlude().shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(SHADOW, 4., 12.)])
}

/// A text field: a pill on the card fill with a hairline ring, its text in mono when `mono`; while it has the keyboard,
/// a firmer edge and the accent ring 2px outside it.
pub(super) fn input(state: &Entity<InputState>, mono: bool, focused: bool) -> Div {
    let field = Input::new(state).appearance(false).p_0().text_size(px(13.));
    let pill = div()
        .h(px(32.))
        .w_full()
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(16.))
        .bg(SURFACE)
        // A border, not the design's box-shadow ring: GPUI paints a shadow under the translucent fill too.
        .border(px(if focused { 1. } else { 0.5 }))
        .border_color(if focused { TEXT_3 } else { SEPARATOR_STRONG })
        .hover(|d| d.bg(FILL_1))
        .when(mono, |d| d.font_family(MONO))
        .child(div().flex_1().min_w_0().child(field));
    // The 4px the ring and its gap take come out of the margin, so nothing moves.
    div().w_full().p(px(4.)).m(px(-4.)).rounded(px(20.)).when(focused, |d| d.shadow(vec![ui::ring(ACCENT_RING, 2.).inset()])).child(pill)
}

/// A form's error line, after the failed glyph.
pub(super) fn form_error(id: impl Into<ElementId>, text: String) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(FAILED_TEXT)
        .child(div().flex_none().mt(px(2.)).child(glyph(id, Glyph::Failed, 12.)))
        .child(div().min_w_0().child(text))
}

/// The 24px button a row's panel uses.
pub(super) fn small(id: impl Into<ElementId>, v: ui::Variant, label: impl IntoElement) -> Stateful<Div> {
    let b = ui::button(id, v, None, label).h(px(24.)).px(px(10.)).rounded(px(12.)).text_size(px(12.)).gap(px(5.));
    match v {
        // Small buttons drop the primary's drop shadow, which would bleed into the row.
        ui::Variant::Primary => b.font_weight(FontWeight::MEDIUM).shadow(vec![BoxShadow { inset: true, ..ui::shadow(rgba(0xffffff2e), 1., 0.) }]),
        _ => b.font_weight(FontWeight::MEDIUM),
    }
}

impl Settings {
    /// Whether `state`'s field has the keyboard.
    pub(super) fn has_focus(&self, state: &Entity<InputState>, cx: &App) -> bool {
        self.focused.as_ref() == Some(&state.read(cx).focus_handle(cx))
    }

    /// What the bar says under "Machines": how many are ready, connecting, or can't connect.
    pub(super) fn machines_summary(&self) -> String {
        let mut counts = Counts { ready: usize::from(!self.side.link_down), ..Counts::default() };
        for row in &self.side.hosts.rows {
            counts.host(row.link.as_ref());
        }
        for row in self.side.cloud_hosts.iter().filter(|r| r.via == agents::direct::Via::Direct) {
            counts.machine(row.reach.as_ref());
        }
        counts.line()
    }

    /// The bar's Add machine, which opens the SSH sheet.
    pub(super) fn add_machine_button(&self, cx: &mut Context<Self>) -> AnyElement {
        ui::button("machines-add", ui::Variant::Primary, Some("machine-plus"), t("Add machine"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(super::HostsAct::OpenAdd))))
            .into_any_element()
    }

    /// The Machines page: the table, Boat's group in it while pocketd makes Boat machines, then the picked machine's
    /// readings.
    pub(super) fn machines_page(&mut self, cx: &mut Context<Self>) -> Div {
        let table = self.machines_table(cx).mt(px(16.));
        div()
            .flex()
            .flex_col()
            .line_height(relative(1.45))
            .child(table)
            .children(self.machine_policy_card(cx))
            .children(self.monitor_view(cx).map(|m| m.mt(px(24.))))
    }

    fn machine_policy_card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let selected = &self.monitor.watch.selected;
        let machine = if selected == crate::handoff::THIS_MAC { "" } else { selected.as_str() };
        let policy = self.side.machine_policies.get(machine)?;
        let name = if machine.is_empty() { t("This Mac") } else { self.side.hosts.rows.iter().find(|h| h.host.id == machine).map(|h| h.host.name.as_str())? };
        let values = ["ask", "run", "nothing"];
        let choice = values.iter().position(|v| *v == policy.agents_from_others).unwrap_or(0);
        let hint = match policy.agents_from_others.as_str() {
            "run" => t("Agents start tasks here without asking."),
            "nothing" => t("Agents don't see this machine. You can still use it yourself."),
            _ => t("A card asks you each time, unless you said \"Always\" for that project."),
        };
        let current = policy.clone();
        let agents = super::segmented_control(
            "machine-policy-agents",
            ["Ask me first", "Run tasks", "Nothing"].into_iter().map(|l| SharedString::from(t(l))).collect(),
            choice,
            move |_, i, cx| {
                let mut policy = current.clone();
                policy.agents_from_others = values[i].into();
                cx.emit(SettingsEvent::Hosts(super::HostsAct::Policy(policy)));
            },
            cx,
        );
        let values = ["ask", "edits", "auto", "full"];
        let choice = values.iter().position(|v| *v == policy.highest_access).unwrap_or(0);
        let current = policy.clone();
        let disabled = policy.agents_from_others == "nothing";
        let access = super::segmented_control(
            "machine-policy-access",
            ["Ask", "Edits", "Auto", "Full"].into_iter().map(|l| SharedString::from(t(l))).collect(),
            choice,
            move |_, i, cx| {
                if disabled {
                    return;
                }
                let mut policy = current.clone();
                policy.highest_access = values[i].into();
                cx.emit(SettingsEvent::Hosts(super::HostsAct::Policy(policy)));
            },
            cx,
        );
        let tasks = self.side.machine_tasks.get(machine).cloned();
        let limit = tasks.clone().map(|settings| {
            let mut stepper = div().flex().items_center().gap(px(12.));
            for (label, delta) in [("−", -1_i16), ("+", 1)] {
                if delta == 1 {
                    stepper = stepper.child(div().min_w(px(20.)).text_center().font_family(code_font()).child(settings.limit.to_string()));
                }
                let current = settings.clone();
                let next = i16::from(settings.limit) + delta;
                let enabled = (1..=32).contains(&next);
                stepper = stepper.child(
                    ui::button(if delta < 0 { "machine-tasks-less" } else { "machine-tasks-more" }, ui::Variant::Ghost, None, label)
                        .aria_label(t(if delta < 0 { "Fewer agents at once" } else { "More agents at once" }))
                        .when(!enabled, |d| d.opacity(0.42))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if enabled {
                                let mut settings = current.clone();
                                settings.limit = next as u8;
                                cx.emit(SettingsEvent::Hosts(super::HostsAct::Tasks(settings)));
                            }
                        })),
                );
            }
            super::row(t("Agents at once"), Some("More than this wait in a queue."), stepper)
        });
        let bridge = tasks.filter(|_| !machine.is_empty()).map(|settings| {
            let on = settings.through_mac;
            let control = div()
                .id("machine-tasks-through-mac")
                .role(Role::Switch)
                .aria_label(tf("Agents on {} can use other machines", &[name]))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .cursor_pointer()
                .child(ui::toggle("machine-tasks-through-mac-toggle", on))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let mut settings = settings.clone();
                    settings.through_mac = !on;
                    cx.emit(SettingsEvent::Hosts(super::HostsAct::Tasks(settings)));
                }));
            let mut card = div().rounded(px(PANEL_RADIUS)).bg(SURFACE).px(px(16.)).child(super::row(
                tf("Agents on {} can use other machines", &[name]),
                Some(&tf("Through this Mac, while it's awake. {} gets no key to it.", &[name])),
                control,
            ));
            if let Some(links) = &self.side.host_links {
                for host in self.side.hosts.rows.iter().filter(|h| h.host.id != machine) {
                    let source = machine.to_string();
                    let target = host.host.id.clone();
                    let on = links.iter().any(|link| link.source_id == source && link.target_id == target && link.enabled);
                    let label = tf("{} can run tasks on {}", &[name, &host.host.name]);
                    let control = div()
                        .id(SharedString::from(format!("machine-link-{target}")))
                        .role(Role::Switch)
                        .aria_label(label.clone())
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .cursor_pointer()
                        .child(ui::toggle(SharedString::from(format!("machine-link-toggle-{target}")), on))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(SettingsEvent::Hosts(super::HostsAct::Link { source: source.clone(), target: target.clone(), enabled: !on }));
                        }));
                    card = card.child(super::row(label, Some("A direct link. Works while this Mac sleeps. Ends after 30 days unused."), control));
                }
            }
            card
        });
        Some(
            div()
                .mt(px(24.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(TEXT)
                        .child(icon(if machine.is_empty() { "laptop" } else { "server" }, 16., TEXT_2))
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .rounded(px(PANEL_RADIUS))
                        .bg(SURFACE)
                        .px(px(16.))
                        .child(super::row(t("Agents on other machines can"), Some(hint), agents))
                        .child(div().when(disabled, |d| d.opacity(0.42)).child(super::row(
                            t("Highest access for their tasks"),
                            Some("A task never gets more than this, or more than the agent that sent it."),
                            access,
                        )))
                        .children(limit),
                )
                .children(bridge),
        )
    }

    /// The sheet open over the page, `at` (top, left) in the window: adding a machine or changing how one is reached.
    pub(super) fn machine_sheet(&self, at: (f32, f32), cx: &mut Context<Self>) -> Option<Div> {
        let hosts = &self.side.hosts;
        if let Some(edit) = hosts.edit.as_ref().filter(|e| e.host.is_some()) {
            return self.edit_sheet(edit, at, cx);
        }
        let form = hosts.form.as_ref().filter(|f| f.open)?;
        hosts.onboard.as_ref().and_then(|o| self.onboard_sheet(o, at, cx)).or_else(|| Some(self.add_sheet(form, at, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, Glyph, bar_fraction, link_glyph};
    use agents::hosts::{Failure, Link};

    #[test]
    fn the_count_names_what_is_ready_and_leaves_out_what_is_none() {
        assert_eq!(Counts { ready: 4, connecting: 1, ..Counts::default() }.line(), "4 ready \u{b7} 1 connecting");
        assert_eq!(Counts { ready: 1, failed: 2, ..Counts::default() }.line(), "1 ready \u{b7} 2 can\u{2019}t connect");
        assert_eq!(Counts { ready: 1, asleep: 1, failed: 1, ..Counts::default() }.line(), "1 ready \u{b7} 1 asleep \u{b7} 1 can\u{2019}t connect");
        assert_eq!(Counts::default().line(), "0 ready");
    }

    #[test]
    fn a_host_counts_as_ready_connecting_or_failed_by_its_link() {
        let mut c = Counts::default();
        for link in [
            Some(Link::Online { version: "1".into(), uptime: 1 }),
            Some(Link::Connecting),
            Some(Link::Retrying(Failure::TimedOut)),
            Some(Link::Failed(Failure::Auth)),
            Some(Link::Waking),
            Some(Link::Asleep),
            None,
        ] {
            c.host(link.as_ref());
        }
        assert_eq!(c, Counts { ready: 1, connecting: 3, failed: 1, asleep: 1 });
    }

    #[test]
    fn an_account_machine_counts_as_ready_connecting_or_failed_by_its_reach() {
        use agents::direct::Reach;
        let mut c = Counts::default();
        for reach in [Some(Reach::Connected { address: "10.0.0.1:4518".into() }), Some(Reach::Connecting), Some(Reach::Unreachable("x".into())), None] {
            c.machine(reach.as_ref());
        }
        assert_eq!(c, Counts { ready: 1, connecting: 1, failed: 1, asleep: 0 });
    }

    #[test]
    fn a_link_shows_done_working_needs_or_failed() {
        assert_eq!(link_glyph(Some(&Link::Online { version: String::new(), uptime: 0 })), Glyph::Done);
        assert_eq!(link_glyph(Some(&Link::Connecting)), Glyph::Working);
        assert_eq!(link_glyph(Some(&Link::Retrying(Failure::TimedOut))), Glyph::Needs);
        assert_eq!(link_glyph(Some(&Link::Failed(Failure::Auth))), Glyph::Failed);
        assert_eq!(link_glyph(Some(&Link::Waking)), Glyph::Working);
        assert_eq!(link_glyph(Some(&Link::Asleep)), Glyph::Idle);
    }

    #[test]
    fn a_meter_never_thins_past_two_percent_or_overflows() {
        assert_eq!([bar_fraction(0.), bar_fraction(33.), bar_fraction(140.)], [0.02, 0.33, 1.]);
    }
}
