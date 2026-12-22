use super::boat::machine_line;
use super::catalog::Setting;
use super::fields::{filter_field, filter_matches};
use super::host::service_line;
use super::machines::{self, Glyph, Item, Line, Who, block, chip, glyph, grid_row, link_glyph, more, on_your_network, panel, small};
use super::projects::FILTER_ABOVE;
use super::side::HostRow;
use super::{HostsAct, Settings, SettingsEvent, row};
use crate::desktop::chrome::Confirm;
use crate::fleet::needs_update;
use crate::handoff::THIS_MAC;
use crate::spaces::Space;
use crate::util::LOCAL_ICON;
use agents::direct::Via;
use agents::hosts::{Failure, Link};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use hosts::checklist::{Checklist, Outcome};
use hosts::{Host, failure_message};
use i18n::{t, tf};
use theme::*;

pub(super) const ROWS: &[Setting] = &[
    Setting::custom("hosts", "Machines", "Machines", |d, _, cx| d.machines_table(cx)),
    Setting::custom("add-host", "Machines", "Add a machine", |d, s, cx| d.add_host_row(s, cx)).hint("Add a machine you reach over SSH"),
    Setting::custom("boat", "Machines", "Boat cloud machines", |d, s, cx| d.boat_row(s, cx))
        .hint("Agents run on a cloud machine that sleeps when idle. You pay Boat directly."),
];

/// What a host's row can do, most relevant first: the first is the row's button, all of them are in its menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum HostAction {
    Update,
    Open,
    UsePassword,
    Install,
    Reconnect,
}

impl HostAction {
    fn label(self) -> &'static str {
        match self {
            Self::Update => "Update\u{2026}",
            Self::Open => "Open",
            Self::UsePassword => "Use password",
            Self::Install => "Install",
            Self::Reconnect => "Reconnect",
        }
    }
}

/// What decides a host's actions.
pub(crate) struct Facts<'a> {
    pub link: Option<&'a Link>,
    /// An install or update's steps are showing.
    pub installing: bool,
    pub needs_update: bool,
    /// The password form is open for this host.
    pub typing_password: bool,
    pub signing_in: bool,
}

/// The actions a host offers now, most relevant first; Remove is always in the menu and isn't listed.
pub(crate) fn actions(f: &Facts) -> Vec<HostAction> {
    let not_running = matches!(f.link, Some(Link::Retrying(Failure::NotRunning) | Link::Failed(Failure::NotRunning)));
    // A reconnect while a password sign-in runs would spend sshd's penalty budget twice.
    let reconnect = f.link.is_some_and(|l| !matches!(l, Link::Connecting)) && !f.signing_in;
    [
        (f.needs_update && !f.installing, HostAction::Update),
        (matches!(f.link, Some(Link::Online { .. })), HostAction::Open),
        (f.link == Some(&Link::Failed(Failure::Auth)) && !f.typing_password, HostAction::UsePassword),
        (not_running && !f.installing, HostAction::Install),
        (reconnect, HostAction::Reconnect),
    ]
    .into_iter()
    .filter_map(|(on, a)| on.then_some(a))
    .collect()
}

/// The host an action is for.
#[derive(Clone)]
pub(super) struct Target {
    id: String,
    name: String,
    windows: bool,
}

/// What a host's row says while an older pocketd, which doesn't link hosts, runs here.
const UPDATE_SERVICE: &str = "Update Zoes\u{2019}s background service to manage machines";

/// What a host's row says about its link.
fn link_line(link: Option<&Link>, name: &str) -> String {
    match link {
        None => t("Not connected").into(),
        Some(Link::Connecting) => t("Connecting\u{2026}").into(),
        Some(Link::Asleep) => t("Asleep \u{b7} wakes when you open it").into(),
        Some(Link::Waking) => t("Waking\u{2026}").into(),
        // What the machine is and how long it's been up come from its readings.
        Some(Link::Online { .. }) => t("Connected").into(),
        // Its message already says it tries again.
        Some(Link::Retrying(Failure::Throttled)) => failure_message(Failure::Throttled, name),
        Some(Link::Retrying(f)) => tf("{} Trying again\u{2026}", &[&failure_message(*f, name)]),
        Some(Link::Failed(f)) => failure_message(*f, name),
        Some(Link::Unknown) => t("Status unknown").into(),
    }
}

/// What the install's panel is headed: for a finished install, that the host is ready.
pub(super) fn checklist_title(list: &Checklist, name: &str) -> String {
    match (&list.outcome, list.update) {
        (None, false) => t("Installing pocketd").into(),
        (None, true) => t("Updating pocketd").into(),
        (Some(Outcome::Failed(_)), false) => t("Couldn\u{2019}t install pocketd").into(),
        (Some(Outcome::Failed(_)), true) => t("Couldn\u{2019}t update pocketd").into(),
        (Some(_), false) => tf("{} is ready.", &[name]),
        (Some(_), true) => t("pocketd is updated").into(),
    }
}

/// A host row's second line: where it goes, unless the `shown` name says so, and how its link is doing.
fn host_line(host: &Host, shown: &str, link: Option<&Link>) -> String {
    let address = host.address();
    if address == shown { link_line(link, &host.name) } else { format!("{address} \u{b7} {}", link_line(link, &host.name)) }
}

pub(crate) fn link_color(link: Option<&Link>) -> Token {
    match link {
        Some(Link::Online { .. }) => SUCCESS,
        Some(Link::Failed(_)) => FAILED,
        Some(Link::Connecting | Link::Waking | Link::Retrying(_)) => WAITING_DOT,
        Some(Link::Asleep | Link::Unknown) | None => TEXT_4,
    }
}

/// The glyph a machine's row leads with: a monitor for Windows, a mini for a Mac, a laptop for a laptop's space, else
/// a server.
pub(super) fn kind_icon(space_glyph: &str, windows: bool, os: Option<&str>) -> &'static str {
    match () {
        _ if windows || os == Some("windows") => "machine-monitor",
        _ if os == Some("darwin") => "machine-mini",
        _ if space_glyph == LOCAL_ICON => "machine-laptop",
        _ => "machine-server",
    }
}

/// One row of the list past This Mac: the row, what opens under it, and whether that's a form on the row's own ground.
pub(super) type Other = (Stateful<Div>, Vec<AnyElement>, bool);

impl Settings {
    /// A row whose click shows its machine's readings under the table.
    fn pickable(&self, id: &str, row: Div, form: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let picked = !self.side.hosts.read_only && self.monitor.watch.selected == id;
        let host = id.to_string();
        row.id(SharedString::from(format!("host-row-{id}")))
            .cursor_pointer()
            .when(picked, |d| d.bg(FILL_2))
            .when(!picked && !form, |d| d.hover(|d| d.bg(FILL_1)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.monitor.watch.select(&host);
                cx.notify();
            }))
    }

    /// This Mac, then the machines it reaches over SSH or on the network.
    pub(super) fn machines_table(&mut self, cx: &mut Context<Self>) -> Div {
        let connected = !self.side.link_down;
        let here_line = self.reading_line(THIS_MAC, connected).filter(|_| connected);
        let here = Line {
            who: Who {
                id: "machine-here".into(),
                icon: "machine-laptop",
                name: t(channel::this_machine!()).into(),
                glyph: if connected { Glyph::Done } else { Glyph::Needs },
                line: here_line.unwrap_or_else(|| service_line(connected, self.host.status.as_ref())),
            },
            meters: self.row_meters(THIS_MAC, connected),
            access: vec![chip("Here"), on_your_network()],
            actions: None,
        };
        let here = self.pickable(THIS_MAC, grid_row(here), false, cx);
        if self.side.hosts.read_only {
            // The hosts the desktop linked itself before pocketd did, named as it saved them.
            let saved: Vec<Other> = self
                .side
                .hosts
                .saved
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let who = Who {
                        id: SharedString::from(format!("machine-saved-{i}")),
                        icon: "machine-server",
                        name: name.clone(),
                        glyph: Glyph::Needs,
                        line: t(UPDATE_SERVICE).into(),
                    };
                    (grid_row(Line { who, meters: None, access: vec![chip("SSH")], actions: None }).id(("machine-saved", i)), Vec::new(), false)
                })
                .collect();
            return panel(vec![block(here, Vec::new(), false, false)], blocks(saved, true));
        }
        let query = self.projects.hosts_filter.read(cx).value().to_string();
        let filtering = self.side.hosts.rows.len() + 1 > FILTER_ABOVE;
        let query = if filtering { query } else { String::new() };
        let show_here = filter_matches(&query, &[channel::this_machine!()]);
        let (mut others, mut boats): (Vec<Other>, Vec<Other>) = (Vec::new(), Vec::new());
        for i in 0..self.side.hosts.rows.len() {
            let r = &self.side.hosts.rows[i];
            if filter_matches(&query, &[r.shown.as_str(), r.host.address().as_str()]) {
                let boat = r.host.boat.is_some() && self.side.boat.is_some();
                let row = self.host_line_row(i, cx);
                if boat { boats.push(row) } else { others.push(row) }
            }
        }
        let cloud: Vec<usize> = (0..self.side.cloud_hosts.len())
            .filter(|&n| {
                let r = &self.side.cloud_hosts[n];
                r.via == Via::Direct && filter_matches(&query, &[r.machine.name.as_str()])
            })
            .collect();
        others.extend(cloud.into_iter().map(|n| self.cloud_row(n, cx)));
        let error = self.cloud.machines_error().map(|e| div().px(px(12.)).py(px(8.)).text_size(px(12.)).text_color(FAILED_TEXT).child(e.to_string()));
        let filter = filtering.then(|| div().mb(px(12.)).child(filter_field(&self.projects.hosts_filter)));
        let here = show_here.then(|| block(here, Vec::new(), false, false));
        let boat = self.boat_section(blocks(boats, true), cx).map(|b| b.mt(px(24.)));
        div().flex().flex_col().children(filter).child(panel(here.into_iter().collect(), blocks(others, true))).children(error).children(boat)
    }

    /// An SSH host's row and what opens under it: its password form, or its install's progress.
    fn host_line_row(&mut self, i: usize, cx: &mut Context<Self>) -> Other {
        let HostRow { host: h, link, shown, glyph: space_glyph, install, notice, stuck, sessions, working } = &self.side.hosts.rows[i];
        let (h, link, shown, install, notice) = (h.clone(), link.clone(), shown.clone(), install.clone(), notice.clone());
        let (space_glyph, stuck, sessions, working) = (*space_glyph, *stuck, *sessions, *working);
        let link = link.as_ref();
        let password_form = self.side.hosts.password.as_ref();
        let typing = password_form.is_some_and(|p| p.host.as_ref() == Some(&h.id));
        let facts = Facts {
            link,
            installing: install.as_ref().is_some_and(|l| l.outcome.is_none()),
            needs_update: needs_update(link, channel::version()) && !stuck,
            typing_password: typing,
            signing_in: typing && password_form.is_some_and(|p| p.signing_in),
        };
        let target = Target { id: h.id.clone(), name: shown.clone(), windows: h.windows };
        let boat = h.boat.is_some();
        let items = if boat {
            boat_fixes(&facts).into_iter().map(|a| self.action_item(a, &target)).chain(boat_items(&target, link)).collect()
        } else {
            self.host_items(&h, &target, &facts)
        };
        let online = matches!(link, Some(Link::Online { .. }));
        // Connecting and retrying say what happens next, which beats when it was last seen.
        let trying = matches!(link, Some(Link::Connecting | Link::Waking | Link::Retrying(_)));
        let reading = (!trying).then(|| self.reading_line(&h.id, online)).flatten();
        let os = self.monitor.watch.reach.get(&h.id).map(|r| r.os.as_str());
        let boat_line = boat.then(|| machine_line(link, sessions, working)).flatten();
        let who = Who {
            id: SharedString::from(format!("machine-{}", h.id)),
            icon: if boat { "boat" } else { kind_icon(space_glyph, h.windows, os) },
            name: shown.clone(),
            glyph: if notice.is_some() { Glyph::Working } else { link_glyph(link) },
            line: notice.clone().or(boat_line).or(reading).unwrap_or_else(|| host_line(&h, &shown, link)),
        };
        let line = Line {
            who,
            meters: self.row_meters(&h.id, online),
            access: vec![chip(if boat { "Boat" } else { "SSH" })],
            actions: Some(more(i + 1, h.id.clone(), &shown, items, self, cx)),
        };
        let flash = self.side.hosts.flash.as_ref() == Some(&h.id);
        let row = self.pickable(&h.id, grid_row(line), typing, cx).when(flash, |d| d.bg(SELECTION));
        let mut under = Vec::new();
        if typing {
            under.push(self.password_form(&h.name, cx).into_any_element());
        }
        if let Some(list) = install {
            under.push(self.install_panel(i, &h.id, &shown, &list, cx).into_any_element());
        }
        (row, under, typing)
    }

    /// An SSH host's ⋯: its actions, Edit, Copy address and Remove.
    fn host_items(&self, h: &Host, target: &Target, facts: &Facts) -> Vec<Item> {
        let available = actions(facts);
        let primary = available.iter().copied().find(|a| *a != HostAction::Reconnect).unwrap_or(HostAction::Install);
        let mut items: Vec<Item> = [primary, HostAction::Reconnect].into_iter().map(|a| self.action_item(a, target).enabled(available.contains(&a))).collect();
        // A change reconnects the host, which would cut an install under way.
        let id = h.id.clone();
        items.push(Item::new("Edit", move |_, cx| cx.emit(SettingsEvent::Hosts(HostsAct::OpenEdit(id.clone())))).enabled(!facts.installing));
        let address = h.address();
        items.push(Item::new("Copy address", move |this, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
            this.toast(super::toasts::Toast::tell(tf("Copied {}", &[&address])), cx);
        }));
        let (id, name) = (target.id.clone(), target.name.clone());
        items.push(
            Item::new("Remove\u{2026}", move |_, cx| cx.emit(SettingsEvent::Ask(Confirm::RemoveHost { id: id.clone(), name: name.clone(), uninstall: false })))
                .danger(),
        );
        items
    }

    fn action_item(&self, a: HostAction, target: &Target) -> Item {
        let t = target.clone();
        Item::new(a.label(), move |this, cx| this.run_host_action(a, &t, cx))
    }

    fn run_host_action(&mut self, action: HostAction, t: &Target, cx: &mut Context<Self>) {
        self.menu = None;
        let id = t.id.clone();
        cx.emit(match action {
            HostAction::Update => SettingsEvent::Ask(Confirm::UpdateHost { id, name: t.name.clone(), windows: t.windows }),
            HostAction::Open => SettingsEvent::Hosts(HostsAct::Open(Space::Host(id))),
            HostAction::UsePassword => SettingsEvent::Hosts(HostsAct::OpenPassword(id)),
            HostAction::Install => SettingsEvent::Hosts(HostsAct::Install { id, update: false }),
            HostAction::Reconnect => SettingsEvent::Hosts(HostsAct::Retry(id)),
        });
        cx.notify();
    }

    /// The install or update under the host's row: how it went, and Dismiss and Retry once it failed, or Open and Done
    /// once pocketd runs.
    fn install_panel(&self, i: usize, id: &str, name: &str, list: &Checklist, cx: &mut Context<Self>) -> Div {
        let title = checklist_title(list, name);
        let lead = match &list.outcome {
            None => Glyph::Working,
            Some(Outcome::Failed(_)) => Glyph::Failed,
            Some(_) => Glyph::Done,
        };
        let (id, update, name) = (id.to_string(), list.update, name.to_string());
        let dismiss = |label: &'static str, v| {
            let id = id.clone();
            small(SharedString::from(format!("host-install-{}-{i}", label.to_lowercase())), v, t(label))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::DismissInstall(id.clone())))))
        };
        let buttons: Vec<Stateful<Div>> = match &list.outcome {
            None => Vec::new(),
            Some(Outcome::Failed(_)) => {
                let retry = (!list.stuck).then(|| {
                    let id = id.clone();
                    small(("host-install-retry", i), ui::Variant::Secondary, t("Retry"))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::Install { id: id.clone(), update }))))
                });
                std::iter::once(dismiss("Dismiss", ui::Variant::Ghost)).chain(retry).collect()
            }
            Some(_) => {
                let open = (!update).then(|| {
                    let (space, id) = (Space::Host(id.clone()), id.clone());
                    small(("host-install-open", i), ui::Variant::Primary, tf("Open {}", &[&name])).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(SettingsEvent::Hosts(HostsAct::DismissInstall(id.clone())));
                        cx.emit(SettingsEvent::Hosts(HostsAct::Open(space.clone())));
                    }))
                });
                open.into_iter().chain([dismiss("Done", ui::Variant::Secondary)]).collect()
            }
        };
        let head = div()
            .min_w_0()
            .min_h(px(24.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(glyph(("host-install-glyph", i), lead, 14.))
            .child(div().flex_1().min_w_0().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(title))
            .child(div().flex().flex_none().items_center().gap(px(8.)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).children(buttons));
        let failure = match &list.outcome {
            Some(Outcome::Failed(e)) => Some(div().min_w_0().pl(px(22.)).text_size(px(12.)).line_height(relative(1.45)).text_color(TEXT_2).child(e.clone())),
            _ => None,
        };
        let warnings = list.warnings.iter().map(|w| div().text_size(px(12.)).text_color(TEXT_3).child(w.clone()));
        div()
            .ml(px(40.))
            .mr(px(12.))
            .mb(px(12.))
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .border_t(px(0.5))
            .border_color(SEPARATOR)
            .pt(px(10.))
            .cursor_default()
            .child(head)
            .children(failure)
            .children(warnings)
    }

    /// Signs in once with a password to put the app's own key on a host that refused the user's keys.
    fn password_form(&self, name: &str, cx: &mut Context<Self>) -> Div {
        let Some(form) = &self.side.hosts.password else { return div() };
        let cancel = ui::button("host-password-cancel", ui::Variant::Secondary, None, t("Cancel"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::ClosePassword))));
        let sign_in = match form.signing_in {
            true => ui::button("host-sign-in", ui::Variant::Primary, None, t("Signing in\u{2026}")).text_color(TEXT_4).cursor_default(),
            false => ui::button("host-sign-in", ui::Variant::Primary, None, t("Sign in"))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::SignInWithPassword)))),
        };
        let note = tf("Used once to add a key for this app to {}\u{2019}s ~/.ssh/authorized_keys. The password isn\u{2019}t saved.", &[name]);
        let error = form.error.clone().map(|e| machines::form_error("host-password-error", e).max_w(px(640.)));
        div()
            .pl(px(40.))
            .pr(px(12.))
            .pb(px(14.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(tf("Password for {}", &[name])))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(280.)).child(machines::input(&form.input, false, self.has_focus(&form.input, cx))))
                    .child(cancel)
                    .child(sign_in),
            )
            .children(error)
            .child(div().max_w(px(640.)).text_size(px(12.)).text_color(TEXT_2).child(note))
    }

    /// The row search finds for adding a machine; on the page, the bar's button does it.
    fn add_host_row(&mut self, setting: &'static Setting, cx: &mut Context<Self>) -> Div {
        if self.side.hosts.read_only {
            return row(t(setting.label), Some(UPDATE_SERVICE), div());
        }
        row(t(setting.label), setting.hint, self.add_machine_button(cx))
    }
}

/// What a Boat machine whose pocketd won't come up offers before its own items, so a stuck one isn't left running.
fn boat_fixes(f: &Facts) -> Vec<HostAction> {
    let failing = matches!(f.link, Some(Link::Retrying(_) | Link::Failed(_)));
    actions(f).into_iter().filter(|a| matches!(a, HostAction::Install | HostAction::Update) || (*a == HostAction::Reconnect && failing)).collect()
}

/// A Boat machine's ⋯: Wake while asleep, Sleep now unless asleep or waking, and Delete.
fn boat_items(target: &Target, link: Option<&Link>) -> Vec<Item> {
    let id = target.id.clone();
    let wake = {
        let id = id.clone();
        Item::new("Wake", move |_, cx| cx.emit(SettingsEvent::Hosts(HostsAct::Wake(id.clone())))).enabled(link == Some(&Link::Asleep))
    };
    let sleep = {
        let id = id.clone();
        Item::new("Sleep now", move |_, cx| cx.emit(SettingsEvent::Hosts(HostsAct::Sleep(id.clone()))))
            .enabled(!matches!(link, None | Some(Link::Asleep | Link::Waking)))
    };
    let name = target.name.clone();
    let delete = Item::new("Delete\u{2026}", move |_, cx| cx.emit(SettingsEvent::Ask(Confirm::DeleteBoatHost { id: id.clone(), name: name.clone() }))).danger();
    vec![wake, sleep, delete]
}

/// The list's rows as blocks; the last one follows the panel's corners when `ends` the panel.
fn blocks(others: Vec<Other>, ends: bool) -> Vec<Div> {
    let last = others.len().saturating_sub(1);
    others.into_iter().enumerate().map(|(n, (row, under, form))| block(row, under, form, ends && n == last)).collect()
}

#[cfg(test)]
mod tests {
    use super::{Facts, Failure, Host, HostAction, Link, actions, boat_fixes, checklist_title, failure_message, host_line, link_line};
    use agents::hosts::Progress;
    use hosts::Target;
    use hosts::checklist::Checklist;

    #[test]
    fn a_finished_install_says_the_host_is_ready_and_an_update_does_not() {
        let done = |update| {
            let mut list = Checklist::new(update);
            list.apply(Progress::Done);
            list
        };
        assert_eq!(checklist_title(&done(false), "devbox"), "devbox is ready.");
        assert_eq!(checklist_title(&done(true), "devbox"), "pocketd is updated");
        assert_eq!(checklist_title(&Checklist::new(false), "devbox"), "Installing pocketd");
        let mut failed = Checklist::new(false);
        failed.apply(Progress::Error("no sshd".into()));
        assert_eq!(checklist_title(&failed, "devbox"), "Couldn\u{2019}t install pocketd");
    }

    #[test]
    fn a_host_row_says_how_its_link_is_doing() {
        assert_eq!(link_line(Some(&Link::Online { version: "1.4.2".into(), uptime: 3 * 86_400 }), "devbox"), "Connected");
        assert_eq!(link_line(Some(&Link::Retrying(Failure::Dropped)), "devbox"), "Lost the connection to devbox. Trying again\u{2026}");
        assert_eq!(link_line(Some(&Link::Failed(Failure::Auth)), "devbox"), failure_message(Failure::Auth, "devbox"));
        assert_eq!(link_line(None, "devbox"), "Not connected");
        assert_eq!(link_line(Some(&Link::Unknown), "devbox"), "Status unknown");
    }

    #[test]
    fn a_host_row_names_the_address_only_when_its_name_doesnt() {
        let host = |name: &str, target| Host { id: "h".into(), name: name.into(), target, windows: false, boat: None, socket: Default::default() };
        let alias = host("devbox", Target::alias("devbox"));
        assert_eq!(host_line(&alias, "devbox", None), "Not connected");
        assert_eq!(host_line(&alias, "GPU box", None), "devbox \u{b7} Not connected");
        let ip = host("10.0.4.12", Target::Address { addr: "10.0.4.12".into(), port: 2222, user: "dev".into(), key_file: None });
        assert_eq!(host_line(&ip, "10.0.4.12", None), "dev@10.0.4.12:2222 \u{b7} Not connected");
    }

    fn online() -> Link {
        Link::Online { version: "1.4.2".into(), uptime: 5 }
    }

    fn facts(link: Option<&Link>) -> Facts<'_> {
        Facts { link, installing: false, needs_update: false, typing_password: false, signing_in: false }
    }

    #[test]
    fn a_connected_host_opens_first_and_can_reconnect() {
        assert_eq!(actions(&facts(Some(&online()))), [HostAction::Open, HostAction::Reconnect]);
    }

    #[test]
    fn an_outdated_host_offers_the_update_before_open() {
        assert_eq!(actions(&Facts { needs_update: true, ..facts(Some(&online())) }), [HostAction::Update, HostAction::Open, HostAction::Reconnect]);
    }

    #[test]
    fn a_host_that_refused_the_keys_offers_the_password_first() {
        let failed = Link::Failed(Failure::Auth);
        assert_eq!(actions(&facts(Some(&failed))), [HostAction::UsePassword, HostAction::Reconnect]);
        assert_eq!(actions(&Facts { typing_password: true, ..facts(Some(&failed)) }), [HostAction::Reconnect]);
        assert_eq!(actions(&Facts { typing_password: true, signing_in: true, ..facts(Some(&failed)) }), []);
    }

    #[test]
    fn a_host_without_pocketd_offers_the_install_first_until_its_steps_show() {
        let stopped = Link::Retrying(Failure::NotRunning);
        assert_eq!(actions(&facts(Some(&stopped))), [HostAction::Install, HostAction::Reconnect]);
        assert_eq!(actions(&Facts { installing: true, ..facts(Some(&stopped)) }), [HostAction::Reconnect]);
    }

    #[test]
    fn a_host_still_connecting_or_never_linked_offers_nothing_but_remove() {
        assert_eq!(actions(&facts(Some(&Link::Connecting))), []);
        assert_eq!(actions(&facts(None)), []);
    }

    #[test]
    fn an_update_in_progress_hides_the_update() {
        assert_eq!(actions(&Facts { needs_update: true, installing: true, ..facts(Some(&online())) }), [HostAction::Open, HostAction::Reconnect]);
    }

    #[test]
    fn a_boat_machine_without_pocketd_offers_an_install_and_a_retry_but_one_asleep_offers_neither() {
        let stopped = Link::Retrying(Failure::NotRunning);
        assert_eq!(boat_fixes(&facts(Some(&stopped))), [HostAction::Install, HostAction::Reconnect]);
        assert_eq!(boat_fixes(&facts(Some(&Link::Asleep))), []);
        assert_eq!(boat_fixes(&facts(Some(&online()))), []);
    }
}
