//! A machine, this Mac or an SSH host: which one a project key lives on, and whether it can be reached.

use crate::desktop::Desktop;
use agents::hosts::Link;

/// A machine: this Mac, or an SSH host named by its id.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum Space {
    #[default]
    Local,
    Host(String),
}

impl Space {
    /// The space of the machine `hosts::split` names: a host's id, or none for this Mac.
    pub(crate) fn on(machine: Option<&str>) -> Self {
        machine.map_or(Space::Local, |id| Space::Host(id.to_string()))
    }

    pub(crate) fn host(&self) -> Option<&str> {
        match self {
            Space::Local => None,
            Space::Host(id) => Some(id),
        }
    }
}

/// The space a project key lives in. A folder on two machines is two keys, so two projects.
pub(crate) fn space_of(project: &str) -> Space {
    Space::on(hosts::split(project).0)
}

/// This Mac, then the hosts in the order Settings lists them.
pub(crate) fn order<'a>(hosts: impl IntoIterator<Item = &'a str>) -> Vec<Space> {
    std::iter::once(Space::Local).chain(hosts.into_iter().map(|id| Space::Host(id.to_string()))).collect()
}

/// The ids in `listed` in the order `saved` puts them; ones it doesn't name follow, as listed.
pub(crate) fn arranged<'a>(listed: impl IntoIterator<Item = &'a str>, saved: &[String]) -> Vec<&'a str> {
    let mut ids: Vec<&str> = listed.into_iter().collect();
    ids.sort_by_key(|id| saved.iter().position(|s| s == id).unwrap_or(usize::MAX));
    ids
}

/// A project's name with the machine it is on, as the palette lists it.
pub(crate) fn labelled(name: &str, machine: Option<&str>) -> String {
    machine.map_or_else(|| name.to_string(), |m| format!("{name} on {m}"))
}

/// `label` ending in an ellipsis, naming the host when the action is on one.
pub(crate) fn on_host(label: &str, host: Option<&str>) -> String {
    host.map_or_else(|| format!("{label}\u{2026}"), |h| format!("{label} on {h}\u{2026}"))
}

/// A page's crumbs, led by the machine's name unless it is This Mac.
pub(crate) fn crumbs(machine: Option<String>, rest: impl IntoIterator<Item = String>) -> Vec<String> {
    machine.into_iter().chain(rest).collect()
}

pub(crate) use project::start::Reach;

pub(crate) fn reach(space: &Space, link: Option<&Link>) -> Reach {
    if *space == Space::Local {
        return Reach::Online;
    }
    match link {
        Some(Link::Online { .. }) => Reach::Online,
        Some(Link::Connecting | Link::Waking) => Reach::Connecting,
        _ => Reach::Offline,
    }
}

impl Desktop {
    pub(crate) fn space_order(&self) -> Vec<Space> {
        order(arranged(self.fleet.hosts.list.iter().filter(|h| h.boat.is_none()).map(|h| h.id.as_str()), &self.store.host_order))
    }

    /// `space`'s name: This Mac, or the host's.
    pub(crate) fn space_name(&self, space: &Space) -> String {
        self.space_host_name(space).unwrap_or_else(|| channel::this_machine!().to_string())
    }

    /// `space`'s host's name; none for This Mac.
    pub(crate) fn space_host_name(&self, space: &Space) -> Option<String> {
        space.host().map(|id| self.host_name(id))
    }

    /// The name of the host a project is on; none for one on this Mac.
    pub(crate) fn project_host_name(&self, project: &str) -> Option<String> {
        hosts::split(project).0.map(|id| self.host_name(id))
    }

    pub(crate) fn space_reach(&self, space: &Space) -> Reach {
        if let Some((_, direct)) = space.host().and_then(|id| self.fleet.cloud.plan.direct(id)) {
            return match direct {
                Some(agents::direct::Reach::Connected { .. }) => Reach::Online,
                Some(agents::direct::Reach::Connecting) => Reach::Connecting,
                _ => Reach::Offline,
            };
        }
        reach(space, space.host().and_then(|id| self.fleet.hosts.links.get(id)))
    }

    /// A project's name, with its host's when it is on one.
    pub(crate) fn labelled_project(&self, project: &str) -> String {
        labelled(&self.repo_name(project), self.project_host_name(project).as_deref())
    }
}

/// The folders in `projects` the user never added: those only a terminal brought.
pub(crate) fn unadded(projects: Vec<String>, added: &[String]) -> Vec<String> {
    projects.into_iter().filter(|p| !added.contains(p)).collect()
}

#[cfg(test)]
mod tests {
    use super::{Reach, Space, arranged, crumbs, labelled, on_host, order, reach, space_of, unadded};
    use agents::hosts::{Failure, Link};

    fn host(id: &str) -> Space {
        Space::Host(id.into())
    }

    #[test]
    fn a_project_is_in_the_space_of_its_machine() {
        assert_eq!([space_of("/Users/me/code/api"), space_of("//devbox/home/dev/code/api")], [Space::Local, host("devbox")]);
    }

    #[test]
    fn this_mac_comes_first_then_the_hosts_in_settings_order() {
        assert_eq!(order(["devbox", "build"]), [Space::Local, host("devbox"), host("build")]);
        assert_eq!(order([]), [Space::Local]);
    }

    #[test]
    fn a_project_on_a_host_is_named_with_it() {
        assert_eq!([labelled("api", Some("devbox")), labelled("api", None)], ["api on devbox", "api"]);
    }

    #[test]
    fn an_action_on_a_host_names_it_and_one_on_this_mac_does_not() {
        assert_eq!([on_host("Open folder", Some("devbox")), on_host("Open folder", None)], ["Open folder on devbox\u{2026}", "Open folder\u{2026}"]);
    }

    #[test]
    fn a_page_on_a_host_names_it_first_and_one_on_this_mac_does_not() {
        let page = || ["api".to_string(), "New session".to_string()];
        assert_eq!(crumbs(Some("devbox".into()), page()), ["devbox", "api", "New session"]);
        assert_eq!(crumbs(None, page()), ["api", "New session"]);
    }

    #[test]
    fn a_host_is_unreachable_until_its_link_is_online_and_this_mac_never_is() {
        let online = Link::Online { version: "1".into(), uptime: 0 };
        let got = [
            reach(&host("a"), Some(&online)),
            reach(&host("a"), Some(&Link::Connecting)),
            reach(&host("a"), Some(&Link::Asleep)),
            reach(&host("a"), Some(&Link::Waking)),
            reach(&host("a"), Some(&Link::Retrying(Failure::Dropped))),
            reach(&host("a"), None),
            reach(&Space::Local, None),
        ];
        assert_eq!(got, [Reach::Online, Reach::Connecting, Reach::Offline, Reach::Connecting, Reach::Offline, Reach::Offline, Reach::Online]);
    }

    #[test]
    fn hosts_follow_the_saved_order_and_unsaved_ones_come_last_as_listed() {
        let saved = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(arranged(["a", "b", "c"], &saved(&["c", "a"])), ["c", "a", "b"]);
        assert_eq!(arranged(["a", "b"], &saved(&["gone", "b"])), ["b", "a"]);
        assert_eq!(arranged(["a", "b"], &[]), ["a", "b"]);
    }

    #[test]
    fn only_a_folder_never_added_is_a_thread_of_its_own() {
        let projects = ["/w/app", "/Users/me/Downloads"].map(String::from).to_vec();
        assert_eq!(unadded(projects, &["/w/app".to_string()]), ["/Users/me/Downloads"]);
    }
}
