use super::catalog::{Look, Setting};
use super::fields::filter_matches;
use super::side::Machine;
use super::{HostsAct, Settings, SettingsEvent, dropdown, focus_ring};
use crate::machines::tile;
use crate::modals::form::{home, shared};
use crate::settings::toasts::Toast;
use crate::util::tilde;
use agents::hosts::Link;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use i18n::{t, tf};
use std::collections::HashSet;
use theme::*;
use ui::{StatusMark, Variant, status_pill};

/// The menu that asks which machine a new project goes on.
pub(super) const ADD_MENU: &str = "add-project";
/// The menu that picks which machine's projects the list shows.
pub(super) const SCOPE_MENU: &str = "projects-scope";

/// A list longer than this gets a filter field.
pub(super) const FILTER_ABOVE: usize = 6;

/// The columns of a project row, in px, as the design's grid has them.
const NAME_W: f32 = 168.;
const NAME_W_WITH_MACHINE: f32 = 150.;
const MACHINE_W: f32 = 96.;
const PICKS_W: f32 = 132.;
const PICKS_W_WITH_MACHINE: f32 = 120.;
const WORKTREES_W: f32 = 84.;
const PATH_MIN_W: f32 = 72.;

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", t(if n == 1 { one } else { many }))
}

pub(super) const ROWS: &[Setting] = &[
    Setting::custom("projects", "Projects", "Projects", |d, s, cx| d.project_list(s, cx))
        .hint("Open a project to edit its icon, accounts, agents and setup script, or remove it.")
        .headed(),
    Setting::path("worktree-folder", "Locations", "Worktree folder", |s| s.worktree_root(&shared()), |s, p| s.worktree.root = p)
        .hint("New worktrees go in <folder>/<project>/<name>"),
    Setting::path("clone-folder", "Locations", "Clone folder", |s| s.clone_root(&home()), |s, p| s.worktree.clone_root = p)
        .hint(concat!("Where Clone\u{2026} puts new repositories on ", channel::this_machine!())),
    Setting::switch("delete-branch", "Deleting a worktree", "Also delete its branch", |s| s.worktree.delete_branch, |s, on| s.worktree.delete_branch = on)
        .hint("Local branch only. Remote branches are never deleted"),
    Setting::choice(
        "worktree-files",
        "Deleting a worktree",
        "Worktree files",
        &["Move to Trash", "Delete permanently"],
        Look::Segmented,
        |s| usize::from(!s.worktree.trash),
        |s, i| s.worktree.trash = i == 0,
    )
    .note(|s| Some(files_hint(s.worktree.trash).to_string())),
    Setting::stepper(
        "teardown-timeout",
        "Deleting a worktree",
        "Teardown script timeout",
        (10, 600, 10),
        " s",
        |s| s.worktree.teardown_secs as i32,
        |s, n| s.worktree.teardown_secs = n as u32,
    )
    .hint("Stops the project's teardown script if it runs longer")
    .advanced(),
];

fn files_hint(trash: bool) -> &'static str {
    if trash {
        t("A deleted worktree\u{2019}s folder goes to the Trash, so its files can be restored")
    } else {
        t("A deleted worktree\u{2019}s folder is erased right away. Its files can\u{2019}t be restored")
    }
}

/// How reachable a machine is, as its pill says it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MachineState {
    Local,
    Connected,
    Connecting,
    Offline,
}

impl MachineState {
    pub(super) fn pill(self) -> Div {
        let (label, mark) = match self {
            Self::Local => ("Local", StatusMark::None),
            Self::Connected => ("Connected", StatusMark::Dot(SUCCESS)),
            Self::Connecting => ("Connecting\u{2026}", StatusMark::Ring(WAITING_DOT)),
            Self::Offline => ("Offline", StatusMark::Dot(FAILED)),
        };
        status_pill(t(label), mark)
    }

    /// Whether a project there can be opened and added to.
    pub(super) fn reachable(self) -> bool {
        matches!(self, Self::Local | Self::Connected)
    }
}

/// A host's state from its link; no link at all is offline.
pub(crate) fn machine_state(link: Option<&Link>) -> MachineState {
    match link {
        Some(Link::Online { .. }) => MachineState::Connected,
        Some(Link::Connecting | Link::Waking) => MachineState::Connecting,
        // pocketd keeps trying, but until a try lands nothing there answers.
        Some(Link::Retrying(_) | Link::Failed(_) | Link::Asleep | Link::Unknown) | None => MachineState::Offline,
    }
}

/// Which machine's projects the list shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Scope {
    All,
    /// One machine, by host id; none is this Mac.
    On(Option<String>),
}

impl Default for Scope {
    fn default() -> Self {
        Self::On(None)
    }
}

impl Scope {
    /// This scope, or this Mac once the machine it names is gone.
    fn settled(&self, machines: &[Machine]) -> Self {
        match self {
            Self::On(host) if !machines.iter().any(|m| m.host == *host) => Self::default(),
            s => s.clone(),
        }
    }

    fn holds(&self, host: Option<&str>) -> bool {
        match self {
            Self::All => true,
            Self::On(h) => h.as_deref() == host,
        }
    }

    /// Where a new project on `host` shows: All stays All, a machine's list moves to `host`'s.
    fn after_add(&self, host: Option<String>) -> Self {
        match self {
            Self::All => Self::All,
            Self::On(_) => Self::On(host),
        }
    }
}

/// What the list needs of a project to scope and match it.
pub(super) struct Entry<'a> {
    pub name: &'a str,
    pub path: &'a str,
    pub host: Option<&'a str>,
}

/// A line over the list about a machine that can't be reached; `retry_label` names its Reconnect button.
#[derive(Debug, PartialEq)]
pub(super) struct Note {
    pub host: Option<String>,
    pub text: String,
    pub retry_label: Option<String>,
}

/// What the list says when it shows no project.
#[derive(Debug, PartialEq)]
pub(super) enum Empty {
    /// The filter matched nothing; it may offer to search every machine.
    NoMatch { text: String, offer_all_machines: bool },
    /// The scope holds no project; it may offer to add one there.
    NoProjects { text: String, offer_add: bool },
}

/// What the Projects list shows: projects by index in the entries, notes, the count of matches, or why it's empty.
#[derive(Debug, PartialEq)]
pub(super) struct Listing {
    pub rows: Vec<usize>,
    pub notes: Vec<Note>,
    pub count: Option<String>,
    pub empty: Option<Empty>,
}

fn machine_name(machines: &[Machine], host: Option<&str>) -> String {
    machines.iter().find(|m| m.host.as_deref() == host).map_or_else(|| host.unwrap_or_default().to_string(), |m| m.name.clone())
}

fn machine_order(machines: &[Machine], host: Option<&str>) -> usize {
    machines.iter().position(|m| m.host.as_deref() == host).unwrap_or(machines.len())
}

/// The projects in `scope` that match `query`, in machine order. Across all machines a machine's name matches too.
pub(super) fn listing(entries: &[Entry], machines: &[Machine], scope: &Scope, query: &str) -> Listing {
    let all = *scope == Scope::All;
    let mut rows: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| scope.holds(e.host))
        .filter(|(_, e)| {
            let name = machine_name(machines, e.host);
            let fields: &[&str] = if all { &[e.name, e.path, &name] } else { &[e.name, e.path] };
            filter_matches(query, fields)
        })
        .map(|(i, _)| i)
        .collect();
    rows.sort_by_key(|&i| machine_order(machines, entries[i].host));
    let searching = !query.trim().is_empty();
    let held = |host: &Option<String>| entries.iter().any(|e| e.host == host.as_deref());
    let notes = machines
        .iter()
        .filter(|m| !m.state.reachable())
        .filter(|m| match scope {
            Scope::All => rows.iter().any(|&i| entries[i].host == m.host.as_deref()),
            Scope::On(host) => *host == m.host && held(&m.host),
        })
        .map(|m| note(m, all))
        .collect();
    let scope_name = match scope {
        Scope::All => None,
        Scope::On(host) => Some(machine_name(machines, host.as_deref())),
    };
    let count = (searching && !rows.is_empty()).then(|| {
        let on = match &scope_name {
            None => {
                let hosts: HashSet<_> = rows.iter().map(|&i| entries[i].host).collect();
                plural(hosts.len(), "machine", "machines")
            }
            Some(name) => name.clone(),
        };
        tf("{} on {}", &[&plural(rows.len(), "match", "matches"), &on])
    });
    let empty = rows.is_empty().then(|| {
        if searching {
            let within = scope_name.as_ref().map_or_else(|| t("on any machine").to_string(), |n| tf("on {}", &[n]));
            Empty::NoMatch { text: tf("No project matches \u{201c}{}\u{201d} {}.", &[query.trim(), &within]), offer_all_machines: !all }
        } else {
            let offer_add = match scope {
                Scope::All => true,
                Scope::On(host) => machines.iter().any(|m| m.host == *host && m.state.reachable()),
            };
            let text = scope_name.map_or_else(|| t("No projects yet.").to_string(), |n| tf("No projects on {} yet.", &[&n]));
            Empty::NoProjects { text, offer_add }
        }
    });
    Listing { rows, notes, count, empty }
}

fn note(m: &Machine, all: bool) -> Note {
    let connecting = m.state == MachineState::Connecting;
    let text = if connecting {
        tf("Connecting to {}\u{2026} Its projects open once it connects.", &[&m.name])
    } else {
        tf("Can\u{2019}t reach {}. Its projects open once it reconnects.", &[&m.name])
    };
    let retry_label = (!connecting && m.host.is_some()).then(|| if all { tf("Reconnect {}", &[&m.name]) } else { t("Reconnect").to_string() });
    Note { host: m.host.clone(), text, retry_label }
}

/// One line of a list grouped by machine: a machine's header, or a project under it (by its index in the cards).
#[derive(Debug, PartialEq)]
pub(super) enum Line {
    Header { host: Option<String>, total: usize },
    Project { card: usize },
}

/// The lines to draw. With projects on one machine there are no headers; with several, each machine that holds a match gets
/// one, with all its projects counted, and a machine with none that can take one gets an empty group to add it from.
pub(super) fn lines(entries: &[Entry], machines: &[Machine], query: &str) -> Vec<Line> {
    let name_of =
        |host: Option<&str>| machines.iter().find(|m| m.host.as_deref() == host).map_or_else(|| host.unwrap_or_default().to_string(), |m| m.name.clone());
    let matches = |e: &Entry| filter_matches(query, &[e.name, e.path, name_of(e.host).as_str()]);
    let mut hosts: Vec<Option<&str>> = machines.iter().map(|m| m.host.as_deref()).collect();
    for e in entries {
        if !hosts.contains(&e.host) {
            hosts.push(e.host);
        }
    }
    if hosts.iter().filter(|h| entries.iter().any(|e| e.host == **h)).count() < 2 {
        return entries.iter().enumerate().filter(|(_, e)| matches(e)).map(|(card, _)| Line::Project { card }).collect();
    }
    let searching = !query.trim().is_empty();
    let addable = |host: Option<&str>| machines.iter().any(|m| m.host.as_deref() == host && m.state.reachable());
    let mut lines = Vec::new();
    for host in hosts {
        let held: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| e.host == host).map(|(i, _)| i).collect();
        let shown: Vec<usize> = held.iter().copied().filter(|&i| matches(&entries[i])).collect();
        if shown.is_empty() && (searching || !held.is_empty() || !addable(host)) {
            continue;
        }
        lines.push(Line::Header { host: host.map(str::to_string), total: held.len() });
        lines.extend(shown.into_iter().map(|card| Line::Project { card }));
    }
    lines
}

/// The filter field's hint: how many projects in scope, and where.
pub(super) fn placeholder(entries: &[Entry], machines: &[Machine], scope: &Scope) -> String {
    match scope {
        Scope::All => {
            let hosts: HashSet<_> = entries.iter().map(|e| e.host).collect();
            tf("Filter {} on {}", &[&plural(entries.len(), "project", "projects"), &plural(hosts.len(), "machine", "machines")])
        }
        Scope::On(host) => {
            let n = entries.iter().filter(|e| e.host == host.as_deref()).count();
            tf("Filter {} on {}", &[&plural(n, "project", "projects"), &machine_name(machines, host.as_deref())])
        }
    }
}

pub(super) fn scope_count(entries: &[Entry], scope: &Scope) -> usize {
    entries.iter().filter(|e| scope.holds(e.host)).count()
}

/// The worktree count a row shows: none for a folder that isn't a repository, or while its machine can't be reached.
fn worktrees_shown(worktrees: Option<usize>, reachable: bool) -> Option<String> {
    worktrees.filter(|_| reachable).map(|n| plural(n, "worktree", "worktrees"))
}

/// The machines a new project can go on, as indices into `machines`: the ones that answer.
pub(super) fn add_targets(machines: &[Machine]) -> Vec<usize> {
    machines.iter().enumerate().filter(|(_, m)| m.state.reachable()).map(|(i, _)| i).collect()
}

/// The filter, the scope and the open menu of the Projects page.
pub(crate) struct View {
    pub filter: Entity<InputState>,
    pub hosts_filter: Entity<InputState>,
    pub scope: Scope,
    /// The host whose actions menu is open, while `Settings::menu` is `ssh_hosts::HOST_MENU`.
    pub host_menu: Option<String>,
    hint: String,
    hosts_hint: String,
}

impl View {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Settings>) -> (Self, Vec<Subscription>) {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t("Filter projects")));
        let hosts_filter = cx.new(|cx| InputState::new(window, cx).placeholder(t("Filter hosts")));
        let subs = [&filter, &hosts_filter]
            .map(|input| {
                cx.subscribe_in(input, window, |_, _, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .into();
        (Self { filter, hosts_filter, scope: Scope::default(), host_menu: None, hint: String::new(), hosts_hint: String::new() }, subs)
    }

    /// Words the filters' hints once the counts change; an input only takes a new one with a window.
    fn sync_hints(&mut self, hint: String, hosts_hint: String, window: &mut Window, cx: &mut Context<Settings>) {
        if self.hint != hint {
            self.filter.update(cx, |f, cx| f.set_placeholder(hint.clone(), window, cx));
            self.hint = hint;
        }
        if self.hosts_hint != hosts_hint {
            self.hosts_filter.update(cx, |f, cx| f.set_placeholder(hosts_hint.clone(), window, cx));
            self.hosts_hint = hosts_hint;
        }
    }
}

/// A pill-shaped control on the toolbar, as tall as a button.
fn field_shell() -> Div {
    // A ring shadow would show through the translucent fill and darken it.
    div().h(px(32.)).flex().items_center().rounded(px(16.)).bg(FILL_1).border(px(1.)).border_color(HAIRLINE)
}

fn menu_label(text: &'static str) -> Div {
    div().px(px(8.)).pt(px(6.)).pb(px(4.)).text_size(px(11.5)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3).child(t(text))
}

/// A small button inside the list, for Reconnect, Clear filter and the like.
fn small(button: Stateful<Div>) -> Stateful<Div> {
    focus_ring(button.h(px(26.)).px(px(10.)).rounded(px(13.)).text_size(px(12.5)).tab_index(0))
}

impl Settings {
    /// Words the filter fields' hints for the projects, machines and hosts there are now.
    pub(super) fn sync_filter_hints(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.project_entries();
        let scope = self.projects.scope.settled(&self.side.machines);
        let (projects, hosts) = (placeholder(&entries, &self.side.machines, &scope), tf("Filter {} hosts", &[&(self.side.hosts.rows.len() + 1).to_string()]));
        self.projects.sync_hints(projects, hosts, window, cx);
    }

    fn project_entries(&self) -> Vec<Entry<'_>> {
        self.side.projects.iter().map(|c| Entry { name: &c.name, path: &c.path, host: c.host.as_deref() }).collect()
    }

    /// Moves the list to the machine a project was just added on, so it shows.
    pub(crate) fn follow_added(&mut self, host: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.scope = self.projects.scope.after_add(host);
        self.clear_project_filter(window, cx);
    }

    pub(super) fn machine(&self, host: &Option<String>) -> Option<&Machine> {
        self.side.machines.iter().find(|m| m.host == *host)
    }

    /// The heading with Add and Clone, the filter and machine picker, then the projects in scope.
    pub(super) fn project_list(&mut self, setting: &Setting, cx: &mut Context<Self>) -> Div {
        let scope = self.projects.scope.settled(&self.side.machines);
        let query = self.projects.filter.read(cx).value().to_string();
        let listing = listing(&self.project_entries(), &self.side.machines, &scope, &query);
        let all = scope == Scope::All;
        let mut rows: Vec<Div> = listing.notes.iter().map(|n| self.note_row(n, cx)).collect();
        rows.extend(listing.rows.iter().map(|&i| div().child(self.project_row(i, all, cx))));
        rows.extend(listing.empty.as_ref().map(|e| self.empty_row(e, &scope, cx)));
        let count = listing.count.map(|c| div().mt(px(8.)).mx(px(2.)).text_size(px(12.)).text_color(TEXT_3).child(c));
        div()
            .flex()
            .flex_col()
            .child(self.projects_head(setting.hint.unwrap_or_default(), cx))
            .child(self.projects_toolbar(&scope, !query.is_empty(), cx))
            .children(count)
            .child(super::card(rows).mt(px(6.)))
    }

    fn projects_head(&mut self, hint: &'static str, cx: &mut Context<Self>) -> Div {
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(t("Projects")))
            .child(div().text_size(px(12.5)).text_color(TEXT_2).child(hint));
        let clone = focus_ring(ui::button("settings-clone-project", Variant::Ghost, None, t("Clone\u{2026}")).tab_index(0))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::CloneProject)));
        div().flex().items_start().gap(px(16.)).child(text).child(div().flex().flex_none().items_center().gap(px(8.)).child(self.add_button(cx)).child(clone))
    }

    fn add_button(&mut self, cx: &mut Context<Self>) -> Div {
        let targets = add_targets(&self.side.machines);
        let asks = targets.len() > 1;
        let open = asks && self.menu == Some(ADD_MENU);
        let button = focus_ring(ui::button("settings-add-project", Variant::Secondary, Some("plus"), t("Add project\u{2026}")).tab_index(0))
            .when(asks, |b| b.child(icon("chevron-down", 12., TEXT_2)));
        let button = if asks {
            dropdown::trigger(button, ADD_MENU, open, cx)
        } else {
            let host = targets.first().and_then(|&i| self.side.machines[i].host.clone());
            button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.add_on(host.clone(), cx)))
        };
        let menu = open.then(|| {
            let options: Vec<_> = targets
                .iter()
                .map(|&n| {
                    let m = &self.side.machines[n];
                    let host = m.host.clone();
                    let how = if host.is_none() { tf("Folder on {}", &[t(channel::this_machine!(lower))]) } else { t("Browse its folders").to_string() };
                    dropdown::pick_row(("add-project-on", n), false)
                        .gap(px(8.))
                        .child(tile(m.glyph, m.colour, 18.))
                        .child(div().child(m.name.clone()))
                        .child(div().ml_auto().pl(px(14.)).text_size(px(12.)).text_color(TEXT_3).child(how))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.menu = None;
                            this.add_on(host.clone(), cx);
                        }))
                })
                .collect();
            let pop = dropdown::shuts(ui::pop(div()).occlude(), ADD_MENU, cx)
                .min_w(px(240.))
                .p(px(4.))
                .flex()
                .flex_col()
                .child(menu_label("Add project on"))
                .children(options);
            ui::dropdown_right(36., ui::menu_in("add-project-menu-in", pop))
        });
        div().relative().child(button).children(menu)
    }

    fn add_on(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        cx.emit(add_event(host));
        cx.notify();
    }

    fn projects_toolbar(&mut self, scope: &Scope, has_query: bool, cx: &mut Context<Self>) -> Div {
        let clear = has_query.then(|| {
            div()
                .id("projects-filter-clear")
                .size(px(22.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(11.))
                .cursor_pointer()
                .hover(|d| d.bg(FILL_3))
                .child(icon("x", 12., TEXT_3))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_project_filter(window, cx)))
        });
        let filter = field_shell()
            .flex_1()
            .min_w_0()
            .pl(px(12.))
            .pr(px(6.))
            .gap(px(8.))
            .child(icon("search", 13., TEXT_3))
            .child(div().flex_1().min_w_0().child(Input::new(&self.projects.filter).appearance(false).p_0().text_size(px(13.))))
            .children(clear);
        let picker = (self.side.machines.len() > 1).then(|| self.scope_picker(scope, cx));
        div().mt(px(20.)).flex().items_center().gap(px(8.)).child(filter).children(picker)
    }

    pub(crate) fn clear_project_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.filter.update(cx, |f, cx| f.set_value("", window, cx));
        cx.notify();
    }

    fn scope_picker(&mut self, scope: &Scope, cx: &mut Context<Self>) -> Div {
        let entries = self.project_entries();
        let open = self.menu == Some(SCOPE_MENU);
        let (glyph, colour, name) = match scope {
            Scope::All => ("layers", None, t("All machines").to_string()),
            Scope::On(host) => self.machine(host).map_or(("server", None, String::new()), |m| (m.glyph, m.colour, m.name.clone())),
        };
        let count = scope_count(&entries, scope);
        let count_text = |n: usize| div().min_w(px(14.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3).child(n.to_string());
        let button = field_shell()
            .id("projects-scope")
            .pl(px(8.))
            .pr(px(10.))
            .gap(px(8.))
            .flex_none()
            .whitespace_nowrap()
            .hover(|d| d.bg(FILL_3))
            .when(open, |d| d.bg(FILL_3))
            .child(tile(glyph, colour, 18.))
            .max_w(px(240.))
            .child(div().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(name))
            .child(count_text(count))
            .child(icon("chevron-down", 11., TEXT_3));
        let button = dropdown::trigger(focus_ring(button.tab_index(0)), SCOPE_MENU, open, cx);
        let menu = open.then(|| {
            let all = dropdown::pick_row("projects-scope-all", *scope == Scope::All)
                .gap(px(8.))
                .child(tile("layers", None, 18.))
                .child(div().child(t("All machines")))
                .child(div().ml_auto().pl(px(16.)).child(count_text(entries.len())))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_scope(Scope::All, cx)));
            let machines: Vec<_> = self
                .side
                .machines
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let on = Scope::On(m.host.clone());
                    let n = scope_count(&entries, &on);
                    dropdown::pick_row(("projects-scope-on", i), *scope == on)
                        .gap(px(8.))
                        .child(tile(m.glyph, m.colour, 18.))
                        .child(div().whitespace_nowrap().child(m.name.clone()))
                        .child(div().ml_auto().pl(px(16.)).flex().items_center().gap(px(8.)).child(m.state.pill()).child(count_text(n)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_scope(on.clone(), cx)))
                })
                .collect();
            let sep = div().my(px(4.)).mx(px(8.)).h(px(0.5)).bg(SEPARATOR);
            let pop = dropdown::shuts(ui::pop(div()).occlude(), SCOPE_MENU, cx)
                .min_w(px(290.))
                .p(px(4.))
                .flex()
                .flex_col()
                .child(menu_label("Show projects on"))
                .child(all)
                .child(sep)
                .children(machines);
            ui::dropdown_right(36., ui::menu_in("projects-scope-menu-in", pop))
        });
        div().relative().flex_none().child(button).children(menu)
    }

    pub(crate) fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.menu = None;
        self.projects.scope = scope;
        cx.notify();
    }

    fn note_row(&self, note: &Note, cx: &mut Context<Self>) -> Div {
        let retry = note.retry_label.as_ref().zip(note.host.clone()).map(|(label, id)| {
            small(ui::button(SharedString::from(format!("projects-reconnect-{id}")), Variant::Secondary, None, label.clone()))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::Retry(id.clone())))))
        });
        div()
            .min_h(px(40.))
            .py(px(8.))
            .pr(px(8.))
            .pl(px(14.))
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(FILL_1)
            .text_size(px(12.5))
            .text_color(TEXT_2)
            .child(div().flex_1().min_w_0().child(note.text.clone()))
            .children(retry)
    }

    fn empty_row(&self, empty: &Empty, scope: &Scope, cx: &mut Context<Self>) -> Div {
        let row = div().min_h(px(44.)).py(px(8.)).pr(px(8.)).pl(px(14.)).flex().items_center().gap(px(12.)).text_size(px(12.5)).text_color(TEXT_2);
        match empty {
            Empty::NoMatch { text, offer_all_machines } => {
                let widen = offer_all_machines.then(|| {
                    small(ui::button("projects-search-all", Variant::Ghost, None, t("Search all machines")))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_scope(Scope::All, cx)))
                });
                let clear = small(ui::button("projects-clear-filter", Variant::Ghost, None, t("Clear filter")))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_project_filter(window, cx)));
                row.child(div().flex_1().child(text.clone())).children(widen).child(clear)
            }
            Empty::NoProjects { text, offer_add } => {
                let host = match scope {
                    Scope::All => None,
                    Scope::On(host) => host.clone(),
                };
                let add = offer_add.then(|| {
                    small(ui::button("projects-empty-add", Variant::Secondary, Some("plus"), t("Add project\u{2026}")))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.add_on(host.clone(), cx)))
                });
                row.child(div().flex_1().child(text.clone())).children(add)
            }
        }
    }

    fn project_row(&self, i: usize, with_machine: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let card = &self.side.projects[i];
        let p = card.path.clone();
        let machine = self.machine(&card.host);
        let reachable = machine.is_some_and(|m| m.state.reachable());
        let host_name = machine.map_or_else(|| card.host.clone().unwrap_or_default(), |m| m.name.clone());
        let picks = card.picks.iter().map(|(provider, name)| {
            div().min_w_0().flex().items_center().gap(px(5.)).child(provider_icon(provider, 12., TEXT_3)).child(div().truncate().child(name.clone()))
        });
        let path = match hosts::split(&card.path) {
            (None, path) => tilde(path),
            (Some(_), path) => path.to_string(),
        };
        // Name, machine and picks give up width before the path does, so a row fits the narrowest window.
        let column = |w: f32| div().w(px(w)).min_w_0();
        let machine_col = with_machine.then(|| {
            let (glyph, colour) = machine.map_or(("server", None), |m| (m.glyph, m.colour));
            column(MACHINE_W)
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(if reachable { TEXT_2 } else { TEXT_3 })
                .child(tile(glyph, colour, 16.))
                .child(div().min_w_0().truncate().child(host_name.clone()))
        });
        let (name_w, picks_w) = if with_machine { (NAME_W_WITH_MACHINE, PICKS_W_WITH_MACHINE) } else { (NAME_W, PICKS_W) };
        div()
            .id(("settings-project", i))
            .h(px(40.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(12.))
            .when(reachable, |d| d.cursor_pointer().hover(|d| d.bg(FILL_1)))
            .child(card.tile(18.).when(!reachable, |d| d.opacity(0.6)))
            .child(
                column(name_w)
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if reachable { TEXT } else { TEXT_2 })
                    .child(card.name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(PATH_MIN_W))
                    .truncate()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .text_color(if reachable { TEXT_3 } else { TEXT_4 })
                    .child(path),
            )
            .children(machine_col)
            .child(column(picks_w).flex().gap(px(10.)).overflow_hidden().text_size(px(12.)).text_color(TEXT_2).children(picks))
            .child(
                column(WORKTREES_W)
                    .flex_none()
                    .flex()
                    .justify_end()
                    .whitespace_nowrap()
                    .text_size(px(12.))
                    .text_color(TEXT_3)
                    .children(worktrees_shown(card.worktrees, reachable)),
            )
            .child(icon("chevron-right", 13., TEXT_4))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if reachable {
                    cx.emit(SettingsEvent::EditProject(p.clone()));
                } else {
                    this.toast(Toast::tell(offline_note(&host_name)), cx);
                }
            }))
    }
}

pub(super) fn machine_heading(host: &Option<String>, machine: Option<&Machine>, total: usize) -> Div {
    let (name, glyph, colour, state) = match machine {
        Some(m) => (m.name.clone(), m.glyph, m.colour, m.state),
        None => (host.clone().unwrap_or_default(), "server", None, MachineState::Offline),
    };
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(tile(glyph, colour, 18.))
        .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT_2).child(name))
        .child(state.pill())
        .child(div().text_size(px(12.)).text_color(TEXT_3).child(total.to_string()))
}

/// Adding on this Mac is the Finder's folder picker; on a host it's that host's folders.
fn add_event(host: Option<String>) -> SettingsEvent {
    match host {
        None => SettingsEvent::AddProject,
        Some(id) => SettingsEvent::AddProjectOn(id),
    }
}

/// What a click on an offline host's project says.
fn offline_note(host: &str) -> String {
    tf("{} is offline. Its project settings open once it reconnects", &[host])
}

#[cfg(test)]
mod tests {
    use super::{
        Empty, Entry, Line, MachineState, Note, Scope, add_targets, files_hint, lines, listing, machine_state, placeholder, scope_count, worktrees_shown,
    };
    use crate::settings::side::Machine;
    use agents::hosts::{Failure, Link};

    fn machine(host: Option<&str>, name: &str, state: MachineState) -> Machine {
        Machine { host: host.map(str::to_string), name: name.into(), glyph: "server", colour: None, state }
    }

    fn machines() -> Vec<Machine> {
        vec![
            machine(None, "This Mac", MachineState::Local),
            machine(Some("build"), "build-box", MachineState::Connected),
            machine(Some("mini"), "mac-mini", MachineState::Offline),
            machine(Some("pc"), "PC", MachineState::Connecting),
        ]
    }

    fn entry<'a>(name: &'a str, path: &'a str, host: Option<&'a str>) -> Entry<'a> {
        Entry { name, path, host }
    }

    fn fleet() -> Vec<Entry<'static>> {
        vec![
            entry("zoes", "/Users/me/code/zoes", None),
            entry("api", "/srv/api", Some("build")),
            entry("web", "/Users/mini/web", Some("mini")),
            entry("docs", "/Users/me/code/docs", None),
            entry("api", "/srv/api", Some("pc")),
            entry("zoes", "/srv/zoes", Some("build")),
        ]
    }

    fn on(host: Option<&str>) -> Scope {
        Scope::On(host.map(str::to_string))
    }

    fn rows(scope: &Scope, query: &str) -> Vec<usize> {
        listing(&fleet(), &machines(), scope, query).rows
    }

    #[test]
    fn the_list_starts_on_this_mac_and_shows_only_its_projects() {
        assert_eq!(rows(&Scope::default(), ""), [0, 3]);
        assert_eq!(rows(&on(Some("build")), ""), [1, 5]);
    }

    #[test]
    fn all_machines_lists_every_project_in_machine_order() {
        assert_eq!(rows(&Scope::All, ""), [0, 3, 1, 5, 2, 4]);
    }

    #[test]
    fn a_filter_matches_name_and_path_and_the_machine_name_only_across_all_machines() {
        assert_eq!(rows(&Scope::default(), "docs"), [3]);
        assert_eq!(rows(&on(Some("build")), "/srv"), [1, 5]);
        assert_eq!(rows(&Scope::All, "mac-mini"), [2]);
        assert!(rows(&on(Some("mini")), "mac-mini").is_empty(), "within one machine its name says nothing");
        assert_eq!(rows(&Scope::All, "zoes build"), [5]);
    }

    #[test]
    fn a_search_counts_its_matches_and_the_machines_they_are_on() {
        let count = |scope: &Scope, q: &str| listing(&fleet(), &machines(), scope, q).count;
        assert_eq!(count(&Scope::All, "api").as_deref(), Some("2 matches on 2 machines"));
        assert_eq!(count(&Scope::All, "docs").as_deref(), Some("1 match on 1 machine"));
        assert_eq!(count(&on(Some("build")), "api").as_deref(), Some("1 match on build-box"));
        assert_eq!(count(&Scope::All, ""), None, "no count without a search");
        assert_eq!(count(&Scope::All, "nothing"), None);
    }

    #[test]
    fn an_unreachable_machine_gets_a_note_offering_reconnect_unless_it_is_connecting() {
        let notes = |scope: &Scope, q: &str| listing(&fleet(), &machines(), scope, q).notes;
        assert_eq!(
            notes(&on(Some("mini")), ""),
            [Note {
                host: Some("mini".into()),
                text: "Can\u{2019}t reach mac-mini. Its projects open once it reconnects.".into(),
                retry_label: Some("Reconnect".into())
            }]
        );
        assert_eq!(notes(&on(Some("pc")), "")[0].retry_label, None);
        assert_eq!(notes(&on(Some("pc")), "")[0].text, "Connecting to PC\u{2026} Its projects open once it connects.");
        let across = notes(&Scope::All, "");
        assert_eq!(across.iter().map(|n| n.retry_label.clone()).collect::<Vec<_>>(), [Some("Reconnect mac-mini".into()), None]);
        assert!(notes(&Scope::All, "docs").is_empty(), "only machines with a shown project get one");
        assert!(notes(&Scope::default(), "").is_empty());
    }

    #[test]
    fn an_empty_machine_offers_add_only_while_it_answers() {
        let few = [entry("api", "/srv/api", Some("build"))];
        let empty = |scope: &Scope| listing(&few, &machines(), scope, "").empty;
        assert_eq!(empty(&Scope::default()), Some(Empty::NoProjects { text: "No projects on This Mac yet.".into(), offer_add: true }));
        assert_eq!(empty(&on(Some("mini"))), Some(Empty::NoProjects { text: "No projects on mac-mini yet.".into(), offer_add: false }));
        assert_eq!(empty(&on(Some("build"))), None);
        assert!(listing(&few, &machines(), &on(Some("mini")), "").notes.is_empty(), "no note for a machine with nothing on it");
    }

    #[test]
    fn a_filter_with_no_match_offers_to_search_every_machine_and_to_clear() {
        let none = |scope: &Scope| listing(&fleet(), &machines(), scope, " zzz ").empty;
        assert_eq!(
            none(&Scope::default()),
            Some(Empty::NoMatch { text: "No project matches \u{201c}zzz\u{201d} on This Mac.".into(), offer_all_machines: true })
        );
        assert_eq!(
            none(&Scope::All),
            Some(Empty::NoMatch { text: "No project matches \u{201c}zzz\u{201d} on any machine.".into(), offer_all_machines: false })
        );
    }

    #[test]
    fn the_filter_hint_counts_the_projects_in_scope_and_names_where() {
        let hint = |scope: &Scope| placeholder(&fleet(), &machines(), scope);
        assert_eq!(hint(&Scope::default()), "Filter 2 projects on This Mac");
        assert_eq!(hint(&on(Some("mini"))), "Filter 1 project on mac-mini");
        assert_eq!(hint(&Scope::All), "Filter 6 projects on 4 machines");
    }

    #[test]
    fn the_picker_counts_each_machine_and_all_of_them() {
        assert_eq!([scope_count(&fleet(), &Scope::All), scope_count(&fleet(), &Scope::default()), scope_count(&fleet(), &on(Some("pc")))], [6, 2, 1]);
    }

    #[test]
    fn a_scope_on_a_machine_that_is_gone_falls_back_to_this_mac() {
        assert_eq!(on(Some("gone")).settled(&machines()), Scope::default());
        assert_eq!(on(Some("build")).settled(&machines()), on(Some("build")));
        assert_eq!(Scope::All.settled(&machines()), Scope::All);
    }

    #[test]
    fn adding_a_project_moves_a_machine_s_list_to_where_it_goes_but_all_stays_all() {
        assert_eq!(Scope::default().after_add(Some("build".into())), on(Some("build")));
        assert_eq!(Scope::All.after_add(Some("build".into())), Scope::All);
    }

    #[test]
    fn a_row_hides_its_worktree_count_while_its_machine_cannot_be_reached() {
        assert_eq!([worktrees_shown(Some(1), true), worktrees_shown(Some(3), true)], [Some("1 worktree".into()), Some("3 worktrees".into())]);
        assert_eq!([worktrees_shown(Some(3), false), worktrees_shown(None, true)], [None, None]);
    }

    #[test]
    fn the_worktree_files_hint_says_whether_files_can_come_back() {
        assert!(files_hint(true).contains("Trash") && files_hint(false).contains("can\u{2019}t be restored"));
    }

    fn grouped() -> Vec<Machine> {
        vec![
            machine(None, "This Mac", MachineState::Local),
            machine(Some("build"), "build-box", MachineState::Connected),
            machine(Some("mini"), "mac-mini", MachineState::Offline),
        ]
    }

    fn grouped_fleet() -> Vec<Entry<'static>> {
        vec![
            entry("zoes", "/Users/me/code/zoes", None),
            entry("api", "/srv/api", Some("build")),
            entry("web", "/Users/mini/web", Some("mini")),
            entry("docs", "/Users/me/code/docs", None),
            entry("zoes", "/srv/zoes", Some("build")),
        ]
    }

    fn header(host: Option<&str>, total: usize) -> Line {
        Line::Header { host: host.map(str::to_string), total }
    }

    #[test]
    fn projects_on_one_machine_stay_a_flat_list() {
        let flat = [entry("a", "/a", None), entry("b", "/b", None)];
        assert_eq!(lines(&flat, &grouped(), ""), [Line::Project { card: 0 }, Line::Project { card: 1 }]);
    }

    #[test]
    fn projects_on_several_machines_group_under_a_header_each_in_machine_order() {
        assert_eq!(
            lines(&grouped_fleet(), &grouped(), ""),
            [
                header(None, 2),
                Line::Project { card: 0 },
                Line::Project { card: 3 },
                header(Some("build"), 2),
                Line::Project { card: 1 },
                Line::Project { card: 4 },
                header(Some("mini"), 1),
                Line::Project { card: 2 },
            ]
        );
    }

    #[test]
    fn a_filter_matches_a_projects_name_path_and_host_name() {
        let only = |query| {
            lines(&grouped_fleet(), &grouped(), query)
                .into_iter()
                .filter_map(|l| if let Line::Project { card } = l { Some(card) } else { None })
                .collect::<Vec<_>>()
        };
        assert_eq!(only("docs"), [3]);
        assert_eq!(only("/srv"), [1, 4]);
        assert_eq!(only("mac-mini"), [2]);
        assert_eq!(only("zoes build"), [4]);
        assert!(only("nothing").is_empty());
    }

    #[test]
    fn a_filter_that_leaves_one_machine_still_has_its_header_while_others_hold_projects() {
        assert_eq!(lines(&grouped_fleet(), &grouped(), "web"), [header(Some("mini"), 1), Line::Project { card: 2 }]);
    }

    #[test]
    fn a_project_on_a_host_pocketd_no_longer_lists_still_gets_a_group() {
        let gone = [entry("a", "/a", None), entry("b", "/b", Some("old"))];
        assert_eq!(
            lines(&gone, &grouped(), ""),
            [header(None, 1), Line::Project { card: 0 }, header(Some("build"), 0), header(Some("old"), 1), Line::Project { card: 1 }]
        );
    }

    #[test]
    fn a_reachable_machine_with_no_projects_gets_an_empty_group_to_add_one_from_unless_filtering() {
        let remote = [entry("api", "/srv/api", Some("build")), entry("web", "/Users/mini/web", Some("mini"))];
        let shown = lines(&remote, &grouped(), "");
        assert_eq!(shown[0], header(None, 0), "This Mac still offers Add and Clone");
        assert!(!lines(&remote, &grouped(), "api").contains(&header(None, 0)));
    }

    #[test]
    fn a_link_is_connected_connecting_or_offline() {
        let online = Link::Online { version: "1.4.2".into(), uptime: 5 };
        assert_eq!(
            [
                machine_state(Some(&online)),
                machine_state(Some(&Link::Connecting)),
                machine_state(Some(&Link::Retrying(Failure::Dropped))),
                machine_state(Some(&Link::Failed(Failure::Auth))),
                machine_state(None)
            ],
            [MachineState::Connected, MachineState::Connecting, MachineState::Offline, MachineState::Offline, MachineState::Offline]
        );
    }

    #[test]
    fn only_this_mac_and_connected_hosts_take_a_new_project() {
        assert_eq!(add_targets(&machines()), [0, 1]);
    }
}
