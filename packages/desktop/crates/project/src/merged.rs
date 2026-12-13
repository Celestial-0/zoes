//! The sidebar's projects: each machine's checkouts of one repository shown as one.

use crate::origin::same_origin;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct Checkout {
    /// The project's key: `//host/path` on a host, a path on this Mac.
    pub key: String,
    pub origin: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Overrides {
    /// `(key, joins)`: `key` is the same project as `joins`.
    pub same: Vec<(String, String)>,
    /// Keys that stay a project of their own, whatever they match.
    pub separate: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Merged {
    /// The key of the first checkout.
    pub id: String,
    pub checkouts: Vec<String>,
}

struct Group {
    members: Vec<usize>,
    alone: bool,
}

/// `checkouts` in the user's order as the projects the sidebar lists, in the order of each one's first checkout.
///
/// Checkouts on different machines with the same origin merge; the first group with room for the machine takes it, so
/// two clones on one machine stay two projects and a second machine's clones pair up with them in order. A checkout
/// with no origin merges only by hand. `separate` wins over `same`: a key in it is neither joined nor joins.
pub fn merge(checkouts: &[Checkout], overrides: &Overrides) -> Vec<Merged> {
    let separate: HashSet<&str> = overrides.separate.iter().map(String::as_str).collect();
    let at = |key: &str| checkouts.iter().position(|c| c.key == key && !separate.contains(key));

    let mut owner: Vec<usize> = (0..checkouts.len()).collect();
    for (key, joins) in &overrides.same {
        if let (Some(a), Some(b)) = (at(key), at(joins)) {
            let (from, to) = (find(&owner, a), find(&owner, b));
            owner[from.max(to)] = from.min(to);
        }
    }

    let mut groups: Vec<Group> = Vec::new();
    for (i, c) in checkouts.iter().enumerate() {
        let root = find(&owner, i);
        if root == i {
            groups.push(Group { members: vec![i], alone: separate.contains(c.key.as_str()) });
        } else if let Some(g) = groups.iter_mut().find(|g| g.members[0] == root) {
            g.members.push(i);
        }
    }

    let mut merged: Vec<Group> = Vec::new();
    for group in groups {
        let home = (!group.alone).then(|| merged.iter().position(|m| !m.alone && matches(checkouts, m, &group))).flatten();
        match home {
            Some(m) => merged[m].members.extend(group.members),
            None => merged.push(group),
        }
    }

    merged
        .into_iter()
        .map(|mut g| {
            g.members.sort_unstable();
            let keys: Vec<String> = g.members.iter().map(|&i| checkouts[i].key.clone()).collect();
            Merged { id: keys[0].clone(), checkouts: keys }
        })
        .collect()
}

fn find(owner: &[usize], mut i: usize) -> usize {
    while owner[i] != i {
        i = owner[i];
    }
    i
}

fn machine(key: &str) -> Option<&str> {
    hosts::split(key).0
}

fn matches(checkouts: &[Checkout], home: &Group, group: &Group) -> bool {
    let key = |&i: &usize| checkouts[i].key.as_str();
    let origins = |g: &Group| g.members.iter().filter_map(|&i| checkouts[i].origin.as_deref()).collect::<Vec<_>>();
    let (theirs, ours) = (origins(group), origins(home));
    let shares_origin = theirs.iter().any(|a| ours.iter().any(|b| same_origin(a, b)));
    shares_origin && !group.members.iter().any(|m| home.members.iter().any(|h| machine(key(m)) == machine(key(h))))
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "git@github.com:me/app.git";

    fn at(key: &str, origin: &str) -> Checkout {
        Checkout { key: key.into(), origin: (!origin.is_empty()).then(|| origin.into()) }
    }

    fn shape(m: &[Merged]) -> Vec<Vec<&str>> {
        m.iter().map(|m| m.checkouts.iter().map(String::as_str).collect()).collect()
    }

    fn same(pairs: &[(&str, &str)]) -> Overrides {
        Overrides { same: pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), ..Default::default() }
    }

    fn separate(keys: &[&str]) -> Overrides {
        Overrides { separate: keys.iter().map(|k| k.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn one_repository_on_two_machines_is_one_project() {
        let m = merge(&[at("/me/app", APP), at("//vps/home/me/app", APP)], &Overrides::default());
        assert_eq!(shape(&m), [["/me/app", "//vps/home/me/app"]]);
        assert_eq!(m[0].id, "/me/app");
    }

    #[test]
    fn ssh_and_https_urls_of_one_repository_are_one_project() {
        let m = merge(&[at("/me/app", "git@github.com:me/app.git"), at("//vps/app", "https://github.com/me/app")], &Overrides::default());
        assert_eq!(shape(&m), [["/me/app", "//vps/app"]]);
    }

    #[test]
    fn different_repositories_stay_apart() {
        let m = merge(&[at("/me/app", APP), at("//vps/api", "git@github.com:me/api.git")], &Overrides::default());
        assert_eq!(shape(&m), [["/me/app"], ["//vps/api"]]);
    }

    #[test]
    fn two_clones_on_one_machine_stay_two_projects() {
        let m = merge(&[at("/me/app", APP), at("/me/app-2", APP)], &Overrides::default());
        assert_eq!(shape(&m), [["/me/app"], ["/me/app-2"]]);
    }

    #[test]
    fn another_machines_checkout_joins_the_first_clone_in_the_users_order() {
        let m = merge(&[at("/me/app-2", APP), at("/me/app", APP), at("//vps/app", APP)], &Overrides::default());
        assert_eq!(shape(&m), [vec!["/me/app-2", "//vps/app"], vec!["/me/app"]]);
    }

    #[test]
    fn a_project_comes_where_its_first_checkout_is_even_when_a_host_is_first() {
        let m = merge(&[at("//vps/app", APP), at("/me/other", "x"), at("/me/app", APP)], &Overrides::default());
        assert_eq!(shape(&m), [vec!["//vps/app", "/me/app"], vec!["/me/other"]]);
        assert_eq!(m[0].id, "//vps/app");
    }

    #[test]
    fn a_machine_with_two_clones_pairs_them_with_the_other_machines_in_order() {
        let m = merge(&[at("/me/a", APP), at("/me/b", APP), at("//vps/a", APP), at("//vps/b", APP)], &Overrides::default());
        assert_eq!(shape(&m), [["/me/a", "//vps/a"], ["/me/b", "//vps/b"]]);
    }

    #[test]
    fn a_checkout_with_no_origin_is_never_merged_by_itself() {
        let m = merge(&[at("/me/notes", ""), at("//vps/notes", ""), at("//gpu/app", APP)], &Overrides::default());
        assert_eq!(shape(&m), [["/me/notes"], ["//vps/notes"], ["//gpu/app"]]);
    }

    #[test]
    fn same_merges_checkouts_by_hand() {
        let m = merge(&[at("/me/notes", ""), at("//vps/work", ""), at("//gpu/notes", "")], &same(&[("//vps/work", "/me/notes")]));
        assert_eq!(shape(&m), [vec!["/me/notes", "//vps/work"], vec!["//gpu/notes"]]);
    }

    #[test]
    fn same_works_whichever_checkout_comes_first() {
        let m = merge(&[at("//vps/work", ""), at("/me/other", ""), at("/me/notes", "")], &same(&[("/me/notes", "//vps/work")]));
        assert_eq!(shape(&m), [vec!["//vps/work", "/me/notes"], vec!["/me/other"]]);
    }

    #[test]
    fn same_may_put_two_checkouts_of_one_machine_together() {
        let m = merge(&[at("/me/a", ""), at("/me/b", "")], &same(&[("/me/b", "/me/a")]));
        assert_eq!(shape(&m), [["/me/a", "/me/b"]]);
    }

    #[test]
    fn a_hand_merged_project_matches_by_the_origin_of_any_of_its_checkouts() {
        let m = merge(&[at("/me/notes", ""), at("//vps/work", APP), at("//gpu/app", APP)], &same(&[("/me/notes", "//vps/work")]));
        assert_eq!(shape(&m), [["/me/notes", "//vps/work", "//gpu/app"]]);
    }

    #[test]
    fn same_chains_end_in_one_project() {
        let m = merge(&[at("/a", ""), at("//v/b", ""), at("//g/c", "")], &same(&[("//v/b", "/a"), ("//g/c", "//v/b")]));
        assert_eq!(shape(&m), [["/a", "//v/b", "//g/c"]]);
    }

    #[test]
    fn same_naming_a_checkout_that_is_gone_changes_nothing() {
        let m = merge(&[at("/me/notes", "")], &same(&[("/me/notes", "//vps/gone"), ("//vps/gone", "/me/notes")]));
        assert_eq!(shape(&m), [["/me/notes"]]);
    }

    #[test]
    fn separate_undoes_an_automatic_merge() {
        let m = merge(&[at("/me/app", APP), at("//vps/app", APP), at("//gpu/app", APP)], &separate(&["//vps/app"]));
        assert_eq!(shape(&m), [vec!["/me/app", "//gpu/app"], vec!["//vps/app"]]);
    }

    #[test]
    fn separate_undoes_a_hand_merge() {
        let m = merge(
            &[at("/me/notes", ""), at("//vps/work", "")],
            &Overrides { same: vec![("//vps/work".into(), "/me/notes".into())], separate: vec!["//vps/work".into()] },
        );
        assert_eq!(shape(&m), [["/me/notes"], ["//vps/work"]]);
    }

    #[test]
    fn a_separate_checkout_is_not_joined_by_others() {
        let m = merge(&[at("/me/app", APP), at("//vps/app", APP)], &separate(&["/me/app"]));
        assert_eq!(shape(&m), [["/me/app"], ["//vps/app"]]);
    }

    #[test]
    fn overrides_read_from_json_with_either_part_missing() {
        let o: Overrides = serde_json::from_str(r#"{"same":[["//vps/a","/me/a"]]}"#).unwrap();
        assert_eq!(o, same(&[("//vps/a", "/me/a")]));
        assert_eq!(serde_json::from_str::<Overrides>("{}").unwrap(), Overrides::default());
    }
}
