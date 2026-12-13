//! The machines the sidebar lists together: which ones it shows, and how each looks.

use crate::actions::FilterMachine;
use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use crate::modals::new_session::machine::Machine;
use crate::spaces::{Reach, Space, arranged, order};
use crate::util::LOCAL_ICON;
use gpui_kit::*;
use std::collections::HashMap;
use theme::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum MachineFilter {
    #[default]
    All,
    Only(Space),
}

impl MachineFilter {
    /// The filter `saved` names: none for all machines, "" for This Mac, else a host's id.
    pub(crate) fn saved(saved: Option<&str>) -> Self {
        match saved {
            None => Self::All,
            Some("") => Self::Only(Space::Local),
            Some(id) => Self::Only(Space::Host(id.to_string())),
        }
    }

    pub(crate) fn to_saved(&self) -> Option<String> {
        match self {
            Self::All => None,
            Self::Only(space) => Some(space.host().unwrap_or_default().to_string()),
        }
    }

    pub(crate) fn admits(&self, machine: &Space) -> bool {
        match self {
            Self::All => true,
            Self::Only(only) => only == machine,
        }
    }

    pub(crate) fn admits_key(&self, key: &str) -> bool {
        self.admits(&crate::spaces::space_of(key))
    }

    /// Itself while its machine is still listed, else all machines. A host's list arrives after launch, so this is read each time and the saved choice kept until its host is really gone.
    pub(crate) fn resolve(&self, machines: &[Space]) -> Self {
        match self {
            Self::Only(space) if !machines.contains(space) => Self::All,
            other => other.clone(),
        }
    }

    /// What ⌃⌘`n` picks from `machines`: 0 is all of them, 1 the first.
    pub(crate) fn nth(machines: &[Space], n: usize) -> Option<Self> {
        match n {
            0 => Some(Self::All),
            n => machines.get(n - 1).cloned().map(Self::Only),
        }
    }
}

pub(crate) const HOST_ICONS: [&str; 8] = ["server", "cloud", "globe", "terminal", "code", "bot", "bolt", "star"];

pub(crate) fn colour(space: &Space, saved: &HashMap<String, u32>, position: usize) -> Option<u32> {
    let id = space.host()?;
    Some(saved.get(id).copied().unwrap_or(ACCENT_SWATCHES[position.saturating_sub(1) % ACCENT_SWATCHES.len()]))
}

pub(crate) fn glyph(space: &Space, saved: &HashMap<String, String>, boat: bool) -> &'static str {
    let Some(id) = space.host() else { return LOCAL_ICON };
    let fallback = if boat { "boat" } else { HOST_ICONS[0] };
    saved.get(id).and_then(|s| HOST_ICONS.into_iter().find(|i| i == s)).unwrap_or(fallback)
}

pub(crate) fn tile(glyph: &str, tint: Option<u32>, size: f32) -> Div {
    let tile = div().size(px(size)).flex().flex_none().items_center().justify_center().rounded(px(size * 0.28));
    match tint {
        Some(c) => tile.bg(rgb(c)).child(icon(glyph, size * 0.6, WHITE)),
        None => tile.bg(FILL_4).child(icon(glyph, size * 0.6, TEXT_2)),
    }
}

#[derive(Default)]
pub(crate) struct Machines {
    saved: MachineFilter,
    shown: MachineFilter,
}

impl Machines {
    pub(crate) fn new(saved: Option<&str>) -> Self {
        let saved = MachineFilter::saved(saved);
        Self { shown: saved.clone(), saved }
    }

    pub(crate) fn shown(&self) -> &MachineFilter {
        &self.shown
    }
}

impl Desktop {
    pub(crate) fn machine_order(&self) -> Vec<Space> {
        let cloud = self.fleet.cloud.plan.rows();
        let ids = self
            .fleet
            .hosts
            .list
            .iter()
            .map(|h| h.id.as_str())
            .chain(cloud.iter().filter(|r| r.via == agents::direct::Via::Direct).map(|r| r.machine.host_id.as_str()));
        order(arranged(ids, &self.store.host_order))
    }

    /// Applies the saved filter to the machines listed now; called each frame, as a host's list arrives after launch.
    pub(crate) fn sync_machines(&mut self) {
        self.aside.machines.shown = self.aside.machines.saved.resolve(&self.machine_order());
    }

    pub(crate) fn refresh_merges(&mut self, cx: &mut Context<Self>) {
        if self.aside.merges.refresh(&mut self.store) {
            self.save_soon(cx);
        }
    }

    pub(crate) fn machine_filter(&self) -> MachineFilter {
        self.aside.machines.shown.clone()
    }

    pub(crate) fn filtered_machine(&self) -> Space {
        match self.machine_filter() {
            MachineFilter::Only(space) => space,
            MachineFilter::All => Space::Local,
        }
    }

    pub(crate) fn set_machine_filter(&mut self, filter: MachineFilter, cx: &mut Context<Self>) {
        if self.aside.machines.saved == filter {
            return;
        }
        self.store.sidebar.machine = filter.to_saved();
        self.aside.machines.shown = filter.clone();
        self.aside.machines.saved = filter;
        self.save_soon(cx);
        cx.notify();
    }

    pub(crate) fn follow_filter(&mut self, project: &str, cx: &mut Context<Self>) {
        if !self.machine_filter().admits_key(project) {
            self.set_machine_filter(MachineFilter::All, cx);
        }
    }

    pub(crate) fn show_machine(&mut self, space: Space, cx: &mut Context<Self>) {
        self.set_machine_filter(MachineFilter::Only(space), cx);
        if self.screen == Screen::Settings {
            self.screen = Screen::Sessions;
        }
        cx.notify();
    }

    pub(crate) fn filter_machine_nth(&mut self, a: &FilterMachine, _: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.is_some() {
            return;
        }
        if let Some(filter) = MachineFilter::nth(&self.machine_order(), a.0) {
            self.set_machine_filter(filter, cx);
        }
    }

    pub(crate) fn space_colour(&self, space: &Space) -> Option<u32> {
        colour(space, &self.store.sidebar.space_colours, space.host().and_then(|id| self.fleet.hosts.list.iter().position(|h| h.id == id)).map_or(0, |i| i + 1))
    }

    pub(crate) fn space_glyph(&self, space: &Space) -> &'static str {
        if space.host().is_some_and(|id| self.fleet.cloud.plan.direct(id).is_some()) {
            return "cloud";
        }
        glyph(space, &self.store.sidebar.space_icons, space.host().is_some_and(|h| self.is_boat(h)))
    }

    pub(crate) fn add_host_from_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.show_hosts(window, cx);
        self.open_add_host(None, window, cx);
    }

    pub(crate) fn space_offline(&self, space: &Space) -> bool {
        self.space_reach(space) != Reach::Online
    }
}

impl Desktop {
    pub(crate) fn starts_as_chat(&self, project: &str, provider: &str) -> bool {
        session_chat(self.store.agents.starts_as_chat(provider), hosts::split(project).0.is_some_and(|id| self.fleet.cloud.plan.direct(id).is_some()))
    }

    pub(crate) fn attachment_error(&self, host: &str) -> String {
        attachment_error(&self.host_name(host), self.fleet.cloud.plan.direct(host).is_some())
    }

    pub(crate) fn composer_machines(&self, repo: Option<&str>) -> Vec<Machine> {
        self.machine_order().iter().map(|s| self.composer_machine(s.host(), repo)).collect()
    }

    pub(crate) fn machine_reach(&self, host: Option<&str>) -> Reach {
        self.space_reach(&Space::on(host))
    }

    pub(crate) fn composer_machine(&self, host: Option<&str>, repo: Option<&str>) -> Machine {
        let space = Space::on(host);
        let has = repo.is_none_or(|p| hosts::split(p).0 == host || project::start::checkout(self.aside.merges.checkouts(p), host).is_some());
        let remote =
            repo.is_none_or(|p| self.store.origins.contains_key(p) || self.aside.merges.checkouts(p).iter().any(|c| self.store.origins.contains_key(c)));
        let name = repo.map(|p| self.repo_name(self.aside.merges.id_of(p))).unwrap_or_else(|| "Scratch".into());
        let reach = self.space_reach(&space);
        Machine {
            id: host.unwrap_or_default().into(),
            glyph: self.space_glyph(&space),
            tint: self.space_colour(&space),
            name: self.space_name(&space),
            reach,
            detail: if reach != Reach::Online {
                "offline".into()
            } else if !has && !remote {
                "No git remote; can't clone on this machine".into()
            } else if has {
                format!("Has {name}")
            } else {
                format!("No {name} yet")
            },
            enabled: reach == Reach::Online && (has || remote),
            direct: host.is_some_and(|id| self.fleet.cloud.plan.direct(id).is_some()),
        }
    }
}

fn session_chat(preferred: bool, direct: bool) -> bool {
    preferred || direct
}

fn attachment_error(name: &str, direct: bool) -> String {
    if direct { "Attachments can't be sent to Zoes Cloud machines yet".into() } else { format!("{name} isn't connected") }
}

#[cfg(test)]
mod tests {
    use super::{HOST_ICONS, MachineFilter, attachment_error, colour, glyph, session_chat};
    use crate::spaces::{Space, order};
    use std::collections::HashMap;
    use theme::*;

    fn host(id: &str) -> Space {
        Space::Host(id.into())
    }

    #[test]
    fn a_direct_machine_always_starts_as_chat_and_other_machines_keep_the_preference() {
        assert!(!session_chat(false, false));
        assert!(session_chat(true, false));
        assert!(session_chat(true, true));
        assert!(session_chat(false, true));
    }

    #[test]
    fn a_direct_machine_names_the_attachment_limit_instead_of_a_connection_failure() {
        assert_eq!(attachment_error("Devbox", false), "Devbox isn't connected");
        assert_eq!(attachment_error("Cloudbox", true), "Attachments can't be sent to Zoes Cloud machines yet");
    }

    #[test]
    fn a_saved_filter_names_all_machines_this_mac_or_a_host() {
        let saved = [None, Some(""), Some("devbox")].map(MachineFilter::saved);
        assert_eq!(saved, [MachineFilter::All, MachineFilter::Only(Space::Local), MachineFilter::Only(host("devbox"))]);
        assert_eq!(saved.map(|f| f.to_saved()), [None, Some(String::new()), Some("devbox".to_string())]);
    }

    #[test]
    fn a_filter_admits_what_is_on_its_machine_and_all_admits_everything() {
        let (mac, devbox) = (MachineFilter::Only(Space::Local), MachineFilter::Only(host("devbox")));
        assert_eq!([mac.admits_key("/me/app"), mac.admits_key("//devbox/app")], [true, false]);
        assert_eq!([devbox.admits_key("/me/app"), devbox.admits_key("//devbox/app")], [false, true]);
        assert!(MachineFilter::All.admits_key("//anywhere/app"));
    }

    #[test]
    fn a_filter_on_a_host_no_longer_listed_falls_back_to_all_and_one_not_yet_listed_comes_back() {
        let listed = order(["devbox"]);
        assert_eq!(MachineFilter::Only(host("gone")).resolve(&listed), MachineFilter::All);
        assert_eq!(MachineFilter::Only(host("devbox")).resolve(&listed), MachineFilter::Only(host("devbox")));
        assert_eq!(MachineFilter::Only(host("devbox")).resolve(&order([])), MachineFilter::All);
        assert_eq!(MachineFilter::Only(host("devbox")).resolve(&listed), MachineFilter::Only(host("devbox")));
    }

    #[test]
    fn ctrl_cmd_0_picks_all_machines_1_this_mac_and_a_number_past_the_last_nothing() {
        let machines = order(["devbox", "build"]);
        assert_eq!(MachineFilter::nth(&machines, 0), Some(MachineFilter::All));
        assert_eq!(MachineFilter::nth(&machines, 1), Some(MachineFilter::Only(Space::Local)));
        assert_eq!(MachineFilter::nth(&machines, 3), Some(MachineFilter::Only(host("build"))));
        assert_eq!(MachineFilter::nth(&machines, 4), None);
    }

    #[test]
    fn a_host_takes_its_saved_colour_else_the_palettes_by_position_and_this_mac_has_none() {
        let saved: HashMap<String, u32> = [("build".to_string(), 0x123456)].into();
        assert_eq!(colour(&host("build"), &saved, 2), Some(0x123456));
        assert_eq!(colour(&host("devbox"), &saved, 1), Some(ACCENT_SWATCHES[0]));
        assert_eq!(colour(&host("tenth"), &saved, ACCENT_SWATCHES.len() + 1), Some(ACCENT_SWATCHES[0]));
        assert_eq!(colour(&Space::Local, &saved, 0), None);
    }

    #[test]
    fn a_host_takes_its_saved_icon_else_the_server_or_a_boat_and_this_mac_keeps_its_own() {
        let saved: HashMap<String, String> = [("build".to_string(), "cloud".to_string()), ("old".to_string(), "rocket".to_string())].into();
        assert_eq!(glyph(&host("build"), &saved, false), "cloud");
        assert_eq!(glyph(&host("devbox"), &saved, false), HOST_ICONS[0]);
        assert_eq!(glyph(&host("old"), &saved, false), HOST_ICONS[0]);
        assert_eq!(glyph(&host("boat"), &saved, true), "boat");
        assert_eq!(glyph(&Space::Local, &saved, false), crate::util::LOCAL_ICON);
    }
}
