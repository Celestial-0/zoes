use crate::desktop::Desktop;
use agents::Outbox;
use agents::cloud::{Account, Machine, Stage};
use agents::direct::{Reach, Via};
use futures::StreamExt;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct Plan {
    this_mac: Option<String>,
    ssh: Vec<(String, String)>,
    machines: Vec<Machine>,
    signed_in_as: Option<(String, String)>,
    reach: HashMap<String, Reach>,
    /// The sessions each linked machine reports, by id.
    sessions: HashMap<String, HashSet<String>>,
    linked: HashMap<String, Machine>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CloudRow {
    pub machine: Machine,
    pub via: Via,
    pub reach: Option<Reach>,
    pub sessions: Option<usize>,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Relink {
    pub drop: Vec<String>,
    pub link: Vec<Machine>,
}

impl Plan {
    fn event(&mut self, host: &str, mut ev: agents::Event) -> Option<agents::Event> {
        match &ev {
            agents::Event::Reach(reach) => self.reach(host, reach.clone()),
            agents::Event::Agents(list) => {
                self.sessions(host, list.iter().map(|a| a.id.clone()));
            }
            agents::Event::Agent(a) => {
                self.session(host, a.id.clone(), a.status == "closed");
            }
            _ => {}
        }
        hosts::session::tag_event(host, &mut ev).then_some(ev)
    }

    pub(crate) fn direct(&self, host_id: &str) -> Option<(&Machine, Option<&Reach>)> {
        self.linked.get(host_id).map(|machine| (machine, self.reach.get(host_id)))
    }

    pub(crate) fn connected(&self, host_id: &str) -> bool {
        matches!(self.direct(host_id), Some((_, Some(Reach::Connected { .. }))))
    }

    pub(crate) fn close_target<'a>(&self, id: &'a str) -> Option<(&'a str, &'a str)> {
        let (host, terminal) = hosts::session::untag(id);
        let host = host.filter(|host| self.linked.contains_key(*host))?;
        Some((host, terminal))
    }

    pub(crate) fn this_mac(&mut self, host_id: String) {
        if !host_id.is_empty() {
            self.this_mac = Some(host_id);
        }
    }

    pub(crate) fn ssh_host(&mut self, ssh_id: &str, host_id: String) {
        self.forget_ssh(ssh_id);
        if !host_id.is_empty() {
            self.ssh.push((ssh_id.into(), host_id));
        }
    }

    pub(crate) fn forget_ssh(&mut self, ssh_id: &str) {
        self.ssh.retain(|(id, _)| id != ssh_id);
    }

    pub(crate) fn account(&mut self, account: &Account) -> bool {
        let (api, device) = match account.stage() {
            Stage::Unknown => return false,
            Stage::SignedOut | Stage::Pending(_) => {
                self.signed_in_as = None;
                self.machines.clear();
                return true;
            }
            Stage::SignedIn { api, device } => (api.to_string(), device.to_string()),
        };
        let switched = self.signed_in_as.as_ref() != Some(&(api.clone(), device.clone()));
        if switched {
            self.signed_in_as = Some((api, device));
            self.machines.clear();
        }
        match account.fleet() {
            Some(Ok(fleet)) => self.machines = fleet.machines.clone(),
            _ => return switched,
        }
        true
    }

    /// A link that couldn't reach its machine tries again, and stays unreachable until it connects, so the row's
    /// advice doesn't blink with each try.
    pub(crate) fn reach(&mut self, host_id: &str, reach: Reach) {
        if reach == Reach::Connecting && matches!(self.reach.get(host_id), Some(Reach::Unreachable(_))) {
            return;
        }
        self.reach.insert(host_id.into(), reach);
    }

    /// The machine's sessions, as its link listed them; returns whether the count changed.
    pub(crate) fn sessions(&mut self, host_id: &str, ids: impl IntoIterator<Item = String>) -> bool {
        let ids: HashSet<String> = ids.into_iter().collect();
        let before = self.sessions.get(host_id).map(HashSet::len);
        let after = ids.len();
        self.sessions.insert(host_id.into(), ids);
        before != Some(after)
    }

    /// A session the machine started, changed or closed; returns whether the count changed.
    pub(crate) fn session(&mut self, host_id: &str, id: String, closed: bool) -> bool {
        self.sessions.get_mut(host_id).is_some_and(|s| if closed { s.remove(&id) } else { s.insert(id) })
    }

    pub(crate) fn rows(&self) -> Vec<CloudRow> {
        let Some(this_mac) = &self.this_mac else { return Vec::new() };
        self.machines
            .iter()
            .map(|m| {
                let via = agents::direct::via(m, this_mac, &self.ssh);
                let reach = (via == Via::Direct).then(|| self.reach.get(&m.host_id).cloned()).flatten();
                let sessions = (via == Via::Direct).then(|| self.sessions.get(&m.host_id).map(HashSet::len)).flatten();
                CloudRow { machine: m.clone(), via, reach, sessions }
            })
            .collect()
    }

    /// Forgets the link to `host_id`, so the next relink dials it afresh.
    pub(crate) fn unlink(&mut self, host_id: &str) {
        self.linked.remove(host_id);
        self.reach.remove(host_id);
    }

    pub(crate) fn relink(&mut self) -> Relink {
        // Every machine is reached on the network, whatever route an older app picked for it.
        let direct: Vec<String> = self.rows().into_iter().filter(|r| r.via == Via::Direct).map(|r| r.machine.host_id).collect();
        let wanted: Vec<&Machine> = self.machines.iter().filter(|m| direct.contains(&m.host_id)).collect();
        let same = |a: &Machine, b: &Machine| a.public_key == b.public_key && a.addresses == b.addresses;
        let drop: Vec<String> =
            self.linked.iter().filter(|(id, m)| !wanted.iter().any(|w| &w.host_id == *id && same(w, m))).map(|(id, _)| id.clone()).collect();
        let link: Vec<Machine> = wanted.into_iter().filter(|w| !self.linked.get(&w.host_id).is_some_and(|m| same(w, m))).cloned().collect();
        for id in &drop {
            self.linked.remove(id);
            self.reach.remove(id);
            self.sessions.remove(id);
        }
        self.linked.extend(link.iter().map(|m| (m.host_id.clone(), m.clone())));
        Relink { drop, link }
    }
}

pub(crate) struct CloudHosts {
    pub plan: Plan,
    links: HashMap<String, (Outbox, Task<()>)>,
    pub reads: HashMap<String, agents::workspace::Direct>,
    asked_this_mac: bool,
    window: AnyWindowHandle,
}

impl CloudHosts {
    pub(crate) fn new(window: AnyWindowHandle) -> Self {
        Self { plan: Plan::default(), links: HashMap::new(), reads: HashMap::new(), asked_this_mac: false, window }
    }
}

impl Desktop {
    pub(crate) fn cloud_machines_changed(&mut self, cx: &mut Context<Self>) {
        if self.fleet.cloud.plan.account(&self.settings.read(cx).cloud) {
            self.learn_this_mac(cx);
            self.relink_cloud(cx);
        }
    }

    fn learn_this_mac(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.fleet.cloud.asked_this_mac, true) {
            return;
        }
        cx.spawn(async |this, cx| {
            let info = cx.background_executor().spawn(async { hosts::remote::Client::to("", daemon::Endpoint::own()).status() }).await;
            this.update(cx, |d, cx| match info {
                Ok(info) => {
                    d.fleet.cloud.plan.this_mac(info.host_id);
                    d.relink_cloud(cx);
                }
                Err(_) => d.fleet.cloud.asked_this_mac = false,
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn reconnect_cloud(&mut self, host_id: &str, cx: &mut Context<Self>) {
        self.fleet.cloud.links.remove(host_id);
        if let Some(reads) = self.fleet.cloud.reads.remove(host_id) {
            reads.disconnected();
        }
        self.fleet.cloud.plan.unlink(host_id);
        self.relink_cloud(cx);
    }

    pub(crate) fn relink_cloud(&mut self, cx: &mut Context<Self>) {
        let Relink { drop, link } = self.fleet.cloud.plan.relink();
        for id in drop {
            self.fleet.cloud.links.remove(&id);
            if let Some(reads) = self.fleet.cloud.reads.remove(&id) {
                reads.disconnected();
            }
            self.accounts.lists.remove(&Some(id.clone()));
            self.outbox.remove(&id);
            self.agents.forget(&id);
            self.registry.forget(&id);
        }
        for machine in link {
            // Captures may dial only loopback fixture machines.
            if self.capturing && !machine.addresses.iter().all(|a| a.starts_with("127.0.0.1:")) {
                continue;
            }
            let own = daemon::Endpoint::own();
            let pocketd = agents::direct::LocalPocketd { sock: own.path, owner_token: own.token };
            let host = machine.host_id.clone();
            let (outbox, mut rx) = agents::direct::connect(machine, pocketd, self.host_agents.links());
            self.outbox.add(&host, outbox.clone());
            self.fleet.cloud.reads.insert(host.clone(), agents::workspace::Direct::new(outbox.clone()));
            let window = self.fleet.cloud.window;
            let task = cx.spawn({
                let host = host.clone();
                async move |this, cx| {
                    while let Some(ev) = rx.next().await {
                        let shown = window.update(cx, |_, window, cx| {
                            this.update(cx, |d, cx| {
                                match &ev {
                                    agents::Event::Connected { caps, scopes, .. } => {
                                        if let Some(reads) = d.fleet.cloud.reads.get(&host) {
                                            reads.connected(caps, scopes);
                                            reads.terminals();
                                        }
                                        d.check_accounts(Some(host.clone()), false, cx);
                                    }
                                    agents::Event::Reach(Reach::Connecting | Reach::Unreachable(_)) => {
                                        if let Some(reads) = d.fleet.cloud.reads.get(&host) {
                                            reads.disconnected();
                                        }
                                        d.accounts.lists.remove(&Some(host.clone()));
                                    }
                                    _ => {}
                                }
                                let ev = match ev {
                                    agents::Event::Workspace(agents::workspace::Reply::Terminals { terminals, .. }) => {
                                        let mut message = hosts::start::terminal_list(terminals, &d.agents.list, &host);
                                        hosts::session::tag_msg(&host, &mut message);
                                        d.on_msg_from(Some(&host), message, window, cx);
                                        return;
                                    }
                                    agents::Event::Workspace(reply) => {
                                        if let Some(reads) = d.fleet.cloud.reads.get(&host) {
                                            reads.answer(reply);
                                        }
                                        return;
                                    }
                                    ev => ev,
                                };
                                if let Some(ev) = d.fleet.cloud.plan.event(&host, ev) {
                                    d.on_agents_from(Some(&host), ev, window, cx);
                                }
                                cx.notify();
                            })
                        });
                        if !matches!(shown, Ok(Ok(()))) {
                            break;
                        }
                    }
                }
            });
            self.fleet.cloud.links.insert(host, (outbox, task));
        }
        cx.notify();
    }
}

impl Desktop {
    pub(crate) fn start_client(&self, machine: Option<&str>) -> Result<hosts::start::Client, String> {
        let direct = machine.and_then(|id| self.fleet.cloud.reads.get(id)).cloned();
        hosts::start::Client::for_machine(machine, direct, &self.fleet.hosts.list)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Hosts, retarget};
    use super::{Plan, Relink};
    use agents::cloud::{Account, Fleet, Machine, Reply, Route, Status};
    use agents::direct::{Reach, Via};
    use agents::hosts::{Entry, Link, Target};

    fn machine(id: &str, key: &str) -> Machine {
        Machine {
            host_id: id.into(),
            name: id.to_uppercase(),
            public_key: key.into(),
            addresses: vec!["10.0.0.1:4518".into()],
            updated_at: 0,
            os: None,
            last_seen_at: None,
            route: Some(Route::Network),
        }
    }

    fn plan(machines: &[Machine]) -> Plan {
        Plan { machines: machines.to_vec(), ..Plan::default() }
    }

    fn link(machines: &[Machine]) -> Relink {
        Relink { drop: vec![], link: machines.to_vec() }
    }

    fn drop(ids: &[&str]) -> Relink {
        Relink { drop: ids.iter().map(|i| i.to_string()).collect(), link: vec![] }
    }

    #[test]
    fn closing_a_direct_terminal_uses_its_link_while_local_and_ssh_closes_keep_their_daemons() {
        let mut p = plan(&[machine("cloud", "key"), machine("ssh", "other"), machine("mac", "own")]);
        p.this_mac("mac".into());
        p.ssh_host("ssh-id", "ssh".into());
        p.relink();
        assert_eq!(p.close_target("cloud/terminal"), Some(("cloud", "terminal")));
        assert_eq!(p.close_target("terminal"), None);
        assert_eq!(p.close_target("ssh-id/terminal"), None);
        assert_eq!(p.close_target("ssh/terminal"), None);
        assert_eq!(p.close_target("mac/terminal"), None);
        p.reach("cloud", Reach::Unreachable("offline".into()));
        assert_eq!(p.close_target("cloud/terminal"), Some(("cloud", "terminal")));
    }

    #[test]
    fn a_direct_machine_keeps_its_name_and_connection_state_outside_the_ssh_hosts() {
        let mut p = plan(&[machine("cloud", "key"), machine("ssh", "other")]);
        p.this_mac("mac".into());
        p.ssh_host("ssh-id", "ssh".into());
        p.relink();
        assert_eq!(p.direct("cloud").map(|(m, reach)| (m.name.as_str(), reach)), Some(("CLOUD", None)));
        assert!(p.direct("ssh").is_none());
        p.reach("cloud", Reach::Connected { address: "10.0.0.1:4518".into() });
        assert!(p.connected("cloud"));
        p.reach("cloud", Reach::Unreachable("offline".into()));
        assert!(!p.connected("cloud"));
        p.unlink("cloud");
        assert!(p.direct("cloud").is_none());
    }

    #[test]
    fn direct_registry_and_chat_events_reach_the_desktop_with_their_machine_keys() {
        let mut p = plan(&[machine("cloud", "key")]);
        p.this_mac("mac".into());
        p.relink();
        let registry = agents::Event::Registry(agents::registry::List {
            projects: vec![agents::registry::Project { path: "/home/me/app".into(), origin: Some("git@github.com:me/app.git".into()), ..Default::default() }],
            ..Default::default()
        });
        let Some(agents::Event::Registry(registry)) = p.event("cloud", registry) else { panic!("registry event dropped") };
        assert_eq!(registry.projects[0].path, "//cloud/home/me/app");
        let agents = agents::Event::Agents(vec![agents::Summary { id: "chat".into(), cwd: "/home/me/app".into(), ..Default::default() }]);
        let Some(agents::Event::Agents(agents)) = p.event("cloud", agents) else { panic!("agent list dropped") };
        assert_eq!((&*agents[0].id, &*agents[0].cwd), ("cloud/chat", "//cloud/home/me/app"));
        assert_eq!(p.rows()[0].sessions, Some(1));
        assert!(
            p.event("cloud", agents::Event::Items("chat".into(), Vec::new())).is_some_and(|ev| matches!(ev, agents::Event::Items(id, _) if id == "cloud/chat"))
        );
        assert!(p.event("cloud", agents::Event::Reach(Reach::Connecting)).is_none());
        assert_eq!(p.direct("cloud").unwrap().1, Some(&Reach::Connecting));
    }

    fn signed_in(listed: &[Machine]) -> Account {
        let mut a = Account::default();
        let status = Status { signed_in: true, api_url: "https://api.zoes.app".into(), device_id: "d".into(), ..Status::default() };
        a.apply(Reply::Status { status, answers: None });
        a.listing("l1".into());
        a.apply(Reply::Machines { id: "l1".into(), list: Ok(Fleet { machines: listed.to_vec(), ..Fleet::default() }) });
        a
    }

    #[test]
    fn nothing_is_dialed_until_this_macs_own_host_id_is_known() {
        let mut p = plan(&[machine("a", "k"), machine("b", "k")]);
        assert_eq!(p.relink(), Relink::default());
        p.this_mac(String::new());
        assert!(p.rows().is_empty(), "an empty hostId says nothing");
        p.this_mac("a".into());
        assert_eq!(p.relink(), link(&[machine("b", "k")]), "this Mac is never dialed");
        assert_eq!(p.relink(), Relink::default(), "a machine linked stays linked");
    }

    #[test]
    fn a_machine_an_ssh_host_turns_out_to_be_drops_its_direct_link_and_shows_once() {
        let mut p = plan(&[machine("a", "k"), machine("b", "k")]);
        p.this_mac("a".into());
        p.relink();
        p.ssh_host("devbox", "b".into());
        assert_eq!(p.relink(), drop(&["b"]));
        assert_eq!(p.rows()[1].via, Via::Ssh("devbox".into()));
        p.ssh_host("devbox", "c".into());
        assert_eq!(p.rows()[1].via, Via::Direct, "an SSH host edited to point at another machine no longer stands for this one");
        p.ssh_host("devbox", "b".into());
        p.forget_ssh("devbox");
        assert_eq!(p.relink(), link(&[machine("b", "k")]), "a removed SSH host leaves the machine to dial");
    }

    #[test]
    fn an_ssh_host_pointed_at_another_machine_stops_standing_for_the_old_one_before_the_new_one_answers() {
        let mut p = plan(&[machine("a", "k"), machine("b", "k")]);
        p.this_mac("a".into());
        p.ssh_host("devbox", "b".into());
        p.relink();
        let devbox = |target: &str| Entry {
            id: "devbox".into(),
            name: "devbox".into(),
            target: Target::alias(target),
            windows: false,
            boat: None,
            socket: String::new(),
            link: Link::Connecting,
            preview: None,
            preview_key: None,
        };
        let mut hosts = Hosts::default();
        hosts.replace(vec![devbox("b.local")]);
        assert!(retarget(&hosts, &mut p, &[devbox("b.local")]).is_empty());
        assert_eq!(p.rows()[1].via, Via::Ssh("devbox".into()), "the same target still stands for it");
        assert_eq!(retarget(&hosts, &mut p, &[devbox("c.local")]), ["devbox"]);
        assert_eq!(p.rows()[1].via, Via::Direct);
        assert_eq!(p.relink(), link(&[machine("b", "k")]));
    }

    #[test]
    fn a_new_key_or_address_links_again_and_a_machine_gone_from_the_list_is_dropped() {
        let mut p = plan(&[machine("a", "k"), machine("b", "k")]);
        p.this_mac("a".into());
        p.relink();
        p.reach("b", Reach::Connecting);
        p.machines = vec![machine("a", "k"), machine("b", "k2")];
        assert_eq!(p.relink(), Relink { drop: vec!["b".into()], link: vec![machine("b", "k2")] });
        assert!(p.reach.is_empty(), "a dropped link's state goes with it");
        let mut moved = machine("b", "k2");
        moved.addresses = vec!["10.0.0.9:4518".into()];
        p.machines = vec![moved.clone()];
        assert_eq!(p.relink().link, vec![moved.clone()]);
        moved.updated_at = 9;
        p.machines = vec![moved];
        assert_eq!(p.relink(), Relink::default(), "a fresh report alone keeps the link");
        p.machines.clear();
        assert_eq!(p.relink(), drop(&["b"]));
    }

    #[test]
    fn signing_out_drops_the_machines_and_a_list_fetched_again_or_failing_keeps_them() {
        let mut p = Plan::default();
        let mut a = signed_in(&[machine("b", "k")]);
        assert!(p.account(&a));
        assert_eq!(p.machines.len(), 1);
        a.listing("l2".into());
        a.apply(Reply::Machines { id: "l2".into(), list: Err("api said 503".into()) });
        assert!(!p.account(&a));
        a.reset();
        assert!(!p.account(&a), "this Mac's pocketd came back and hasn't said yet");
        assert_eq!(p.machines.len(), 1);
        a.apply(Reply::Status { status: Status::default(), answers: None });
        assert!(p.account(&a));
        assert!(p.machines.is_empty());
    }

    #[test]
    fn signing_in_as_another_device_or_api_drops_the_old_accounts_machines_even_before_a_new_list() {
        let mut p = Plan::default();
        let mut a = signed_in(&[machine("b", "k")]);
        p.account(&a);
        a.reset();
        a.apply(Reply::Status {
            status: Status { signed_in: true, api_url: "https://api.zoes.app".into(), device_id: "d".into(), ..Status::default() },
            answers: None,
        });
        assert!(!p.account(&a));
        assert_eq!(p.machines.len(), 1, "a reconnect to the same account keeps them");
        a.apply(Reply::Status {
            status: Status { signed_in: true, api_url: "https://api.zoes.app".into(), device_id: "d2".into(), ..Status::default() },
            answers: None,
        });
        assert!(p.account(&a));
        assert!(p.machines.is_empty(), "`pocketd login --force` signed in as another device");
    }

    #[test]
    fn every_machine_is_dialed_on_the_network_whatever_its_route() {
        for route in [None, Some(Route::Network), Some(Route::Relay)] {
            let mut p = plan(&[machine("a", "k"), machine("b", "k")]);
            p.this_mac("a".into());
            p.machines[1].route = route;
            assert_eq!(p.relink(), link(&[Machine { route, ..machine("b", "k") }]), "{route:?}");
        }
    }

    #[test]
    fn an_unreachable_machine_stays_so_through_its_retries_until_it_connects() {
        let mut p = plan(&[machine("a", "k"), machine("b", "k")]);
        p.this_mac("a".into());
        let down = Reach::Unreachable("Can't reach 10.0.0.1:4518".into());
        p.reach("b", down.clone());
        p.reach("b", Reach::Connecting);
        assert_eq!(p.rows()[1].reach, Some(down));
        let up = Reach::Connected { address: "10.0.0.1:4518".into() };
        p.reach("b", up.clone());
        p.reach("b", Reach::Connecting);
        assert_eq!(p.rows()[1].reach, Some(Reach::Connecting), "a drop after connecting shows it reconnecting");
    }

    #[test]
    fn a_machine_counts_the_sessions_its_link_lists() {
        let mut p = plan(&[machine("a", "k"), machine("b", "k")]);
        p.this_mac("a".into());
        p.relink();
        assert_eq!(p.rows()[1].sessions, None, "none until its link lists them");
        assert!(p.sessions("b", ["s1".to_string(), "s2".to_string()]));
        assert!(!p.sessions("b", ["s2".to_string(), "s1".to_string()]), "the same count redraws nothing");
        assert!(p.session("b", "s3".into(), false));
        assert!(!p.session("b", "s3".into(), false));
        assert_eq!(p.rows()[1].sessions, Some(3));
        assert!(p.session("b", "s1".into(), true), "a closed session leaves the count");
        assert_eq!(p.rows()[1].sessions, Some(2));
        p.machines[1].public_key = "k2".into();
        p.relink();
        assert_eq!(p.rows()[1].sessions, None, "a dropped link's count goes with it");
    }
}
