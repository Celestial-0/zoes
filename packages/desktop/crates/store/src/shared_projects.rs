use crate::{ProjectIcon, RepoConfig, Store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Shared {
    name: String,
    color: u32,
    icon: Option<ProjectIcon>,
    setup: String,
    teardown: String,
    dev_url: String,
    provider: String,
    model: String,
    effort: String,
}

impl From<&RepoConfig> for Shared {
    fn from(repo: &RepoConfig) -> Self {
        Self {
            name: repo.name.clone(),
            color: repo.color,
            icon: repo.icon.clone(),
            setup: repo.setup.clone(),
            teardown: repo.teardown.clone(),
            dev_url: repo.dev_url.clone(),
            provider: repo.launch.provider.clone(),
            model: repo.launch.model.clone(),
            effort: repo.launch.effort.clone(),
        }
    }
}

impl Shared {
    fn apply(&self, repo: &mut RepoConfig) {
        repo.name.clone_from(&self.name);
        repo.color = self.color;
        repo.icon.clone_from(&self.icon);
        repo.setup.clone_from(&self.setup);
        repo.teardown.clone_from(&self.teardown);
        repo.dev_url.clone_from(&self.dev_url);
        repo.launch.provider.clone_from(&self.provider);
        repo.launch.model.clone_from(&self.model);
        repo.launch.effort.clone_from(&self.effort);
    }
}

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct SharedProjects {
    values: BTreeMap<String, Shared>,
    groups: BTreeMap<String, Vec<String>>,
    pending: BTreeMap<String, Shared>,
    pub scripts: BTreeMap<String, (String, String)>,
}

impl SharedProjects {
    fn snapshot(&self, key: &str, repo: &RepoConfig) -> Shared {
        let mut shared = Shared::from(repo);
        if self.scripts.contains_key(key)
            && let Some(base) = self.values.get(key)
        {
            shared.setup.clone_from(&base.setup);
            shared.teardown.clone_from(&base.teardown);
        }
        shared
    }
}

impl Store {
    pub fn override_scripts(&mut self, path: &str, scripts: Option<(String, String)>) {
        match scripts {
            Some(scripts) => {
                self.shared_projects.scripts.insert(path.into(), scripts);
            }
            None => {
                self.shared_projects.scripts.remove(path);
            }
        }
        if let Some(shared) = self.shared_projects.values.get(path)
            && let Some(repo) = self.repos.get_mut(path)
        {
            shared.apply(repo);
            if let Some((setup, teardown)) = self.shared_projects.scripts.get(path) {
                repo.setup.clone_from(setup);
                repo.teardown.clone_from(teardown);
            }
            self.shared_projects.pending.insert(path.into(), Shared::from(&*repo));
        }
    }

    pub fn shared_scripts(&self, path: &str) -> Option<(String, String)> {
        self.shared_projects.values.get(path).map(|s| (s.setup.clone(), s.teardown.clone()))
    }

    pub fn share_projects(&mut self) -> bool {
        let groups = project::merged::merge(&self.checkouts(), &self.project_merges);
        let mut changed = false;
        let mut memberships = BTreeMap::new();
        let default_repo = RepoConfig::default();
        for group in groups.iter().filter(|g| g.checkouts.len() > 1) {
            let initial = self.shared_projects.groups.get(&group.id) != Some(&group.checkouts);
            memberships.insert(group.id.clone(), group.checkouts.clone());
            let source = if initial {
                group.checkouts.iter().min_by_key(|c| match hosts::split(c).0 {
                    None => 0,
                    Some(host) => 1 + self.host_order.iter().position(|h| h == host).unwrap_or(self.host_order.len()),
                })
            } else {
                group
                    .checkouts
                    .iter()
                    .find(|c| self.shared_projects.values.get(*c) != Some(&self.shared_projects.snapshot(c, self.repos.get(*c).unwrap_or(&default_repo))))
                    .or(group.checkouts.first())
            };
            let Some(source) = source else { continue };
            let shared = self.shared_projects.snapshot(source, self.repos.get(source).unwrap_or(&default_repo));
            for key in &group.checkouts {
                let before = self.shared_projects.values.get(key);
                let repo = self.repos.entry(key.clone()).or_default();
                let mut desired = repo.clone();
                shared.apply(&mut desired);
                if let Some((setup, teardown)) = self.shared_projects.scripts.get(key) {
                    desired.setup.clone_from(setup);
                    desired.teardown.clone_from(teardown);
                }
                if before != Some(&shared) || *repo != desired {
                    self.shared_projects.pending.insert(key.clone(), Shared::from(&desired));
                    changed = true;
                }
                *repo = desired;
                self.shared_projects.values.insert(key.clone(), shared.clone());
            }
        }
        self.shared_projects.groups = memberships;
        self.shared_projects.values.retain(|p, _| self.shared_projects.groups.values().any(|checkouts| checkouts.contains(p)));
        self.shared_projects.pending.retain(|p, _| self.shared_projects.values.contains_key(p));
        changed
    }

    pub fn restore_shared(&mut self, host: Option<&str>) {
        let keys: Vec<String> = self.shared_projects.pending.keys().filter(|p| hosts::split(p).0 == host).cloned().collect();
        for key in keys {
            let Some(repo) = self.repos.get_mut(&key) else { continue };
            let desired = &self.shared_projects.pending[&key];
            if Shared::from(&*repo) == *desired {
                self.shared_projects.pending.remove(&key);
            } else {
                desired.apply(repo);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchPick;
    use agents::registry::{List, Project};
    use serde_json::json;

    fn store() -> Store {
        let mut s = Store { projects: ["//vps/app", "/me/app", "//gpu/app"].map(String::from).into(), ..Store::default() };
        for p in &s.projects {
            s.origins.insert(p.clone(), "git@github.com:me/app.git".into());
            s.repos.insert(
                p.clone(),
                RepoConfig {
                    name: p.clone(),
                    setup: format!("setup {p}"),
                    launch: LaunchPick { provider: "claude".into(), model: p.clone(), account: p.clone(), ..Default::default() },
                    gh_account: p.clone(),
                    ..Default::default()
                },
            );
        }
        s
    }

    #[test]
    fn separating_an_offline_checkout_keeps_its_independent_edits_on_reconnect() {
        let mut s = store();
        s.share_projects();
        s.repos.get_mut("/me/app").unwrap().name = "Queued shared name".into();
        s.share_projects();
        s.project_merges.separate.push("//vps/app".into());
        s.share_projects();
        s.repos.get_mut("//vps/app").unwrap().name = "Independent name".into();
        s.share_projects();
        s.restore_shared(Some("vps"));
        assert_eq!(s.repos["//vps/app"].name, "Independent name");
        s.repos.get_mut("//gpu/app").unwrap().name = "Stale name".into();
        s.restore_shared(Some("gpu"));
        assert_eq!(s.repos["//gpu/app"].name, "Queued shared name");
    }

    #[test]
    fn the_first_merge_uses_this_macs_settings_and_leaves_machine_accounts_alone() {
        let mut s = store();
        assert!(s.share_projects());
        assert_eq!(s.repos["//vps/app"].name, "/me/app");
        assert_eq!(s.repos["//gpu/app"].launch.model, "/me/app");
        assert_eq!(s.repos["//vps/app"].gh_account, "//vps/app");
        assert_eq!(s.repos["//gpu/app"].launch.account, "//gpu/app");
        assert!(!s.share_projects(), "nothing changed a second time");
    }

    #[test]
    fn without_this_mac_the_first_machine_in_the_users_order_wins() {
        let mut s = store();
        s.projects.retain(|p| p.starts_with("//"));
        s.host_order = vec!["gpu".into(), "vps".into()];
        s.share_projects();
        assert_eq!(s.repos["//vps/app"].name, "//gpu/app");
    }

    #[test]
    fn editing_any_checkout_fans_out_only_the_shared_fields() {
        let mut s = store();
        s.share_projects();
        let r = s.repos.get_mut("//gpu/app").unwrap();
        r.name = "Edited on gpu".into();
        r.color = 0x123456;
        r.icon = Some(ProjectIcon::Emoji("🐱".into()));
        r.setup = "make setup".into();
        r.teardown = "make teardown".into();
        r.dev_url = "http://localhost:3000".into();
        r.launch.provider = "codex".into();
        r.launch.model = "gpt".into();
        r.launch.effort = "high".into();
        r.hidden.insert("claude".into());
        r.accounts.insert("codex".into(), "work".into());
        assert!(s.share_projects());
        assert_eq!(Shared::from(&s.repos["/me/app"]), Shared::from(&s.repos["//gpu/app"]));
        assert!(s.repos["/me/app"].hidden.is_empty());
        assert!(s.repos["/me/app"].accounts.is_empty());
    }

    #[test]
    fn a_queued_edit_survives_a_restart_and_a_stale_reconnect_until_the_host_echoes_it() {
        let mut s = store();
        s.share_projects();
        s.repos.get_mut("/me/app").unwrap().name = "Newest".into();
        s.share_projects();
        let raw = serde_json::to_vec(&s).unwrap();
        let mut s: Store = serde_json::from_slice(&raw).unwrap();
        let list = |repo| List {
            projects: vec![Project { path: "//vps/app".into(), origin: Some("git@github.com:me/app.git".into()), repo, ..Default::default() }],
            ..Default::default()
        };
        s.apply_registry(Some("vps"), &list(json!({"name": "Stale", "gh_account": "remote-work"})));
        s.restore_shared(Some("vps"));
        assert_eq!(s.repos["//vps/app"].name, "Newest");
        assert_eq!(s.repos["//vps/app"].gh_account, "remote-work");
        let echoed = serde_json::to_value(&s.repos["//vps/app"]).unwrap();
        s.apply_registry(Some("vps"), &list(echoed));
        s.restore_shared(Some("vps"));
        assert!(!s.shared_projects.pending.contains_key("//vps/app"));
    }

    #[test]
    fn two_clones_on_one_machine_keep_separate_settings() {
        let mut s = store();
        s.projects.push("/me/second".into());
        s.origins.insert("/me/second".into(), "git@github.com:me/app.git".into());
        s.repos.insert("/me/second".into(), RepoConfig { name: "Second clone".into(), ..Default::default() });
        s.share_projects();
        s.repos.get_mut("/me/app").unwrap().name = "First clone".into();
        s.share_projects();
        assert_eq!(s.repos["//vps/app"].name, "First clone");
        assert_eq!(s.repos["/me/second"].name, "Second clone");
    }
    #[test]
    fn a_machines_scripts_can_override_the_shared_ones_and_return_to_them() {
        let mut s = store();
        s.share_projects();
        s.override_scripts("//vps/app", Some(("linux setup".into(), "linux teardown".into())));
        s.repos.get_mut("/me/app").unwrap().setup = "new shared setup".into();
        s.share_projects();
        assert_eq!(s.repos["//vps/app"].setup, "linux setup");
        assert_eq!(s.repos["//gpu/app"].setup, "new shared setup");
        s.override_scripts("//vps/app", None);
        assert_eq!(s.repos["//vps/app"].setup, "new shared setup");
        assert_eq!(s.repos["//vps/app"].teardown, s.repos["/me/app"].teardown);
    }
    #[test]
    fn a_folder_merged_by_hand_shares_settings_and_separating_it_stops_the_writes() {
        let mut s = store();
        s.origins.remove("//vps/app");
        s.project_merges.same.push(("//vps/app".into(), "/me/app".into()));
        s.share_projects();
        assert_eq!(s.repos["//vps/app"].name, "/me/app");
        s.project_merges.separate.push("//vps/app".into());
        s.repos.get_mut("/me/app").unwrap().name = "Changed".into();
        s.share_projects();
        assert_eq!(s.repos["//vps/app"].name, "/me/app");
    }
    #[test]
    fn joining_two_existing_groups_chooses_this_mac_again() {
        let mut s = store();
        s.projects.push("//other/app".into());
        s.origins.insert("//other/app".into(), "git@github.com:me/other.git".into());
        s.origins.insert("/me/app".into(), "git@github.com:me/other.git".into());
        s.repos.insert("//other/app".into(), RepoConfig::default());
        s.share_projects();
        s.origins.insert("//other/app".into(), "git@github.com:me/app.git".into());
        s.origins.insert("/me/app".into(), "git@github.com:me/app.git".into());
        s.share_projects();
        assert_eq!(s.repos["//vps/app"].name, "/me/app");
    }
    #[test]
    fn the_last_machine_and_copy_choice_follow_a_project_whose_leading_checkout_changes() {
        let mut s = store();
        s.project_machines.insert("//gpu/app".into(), "vps".into());
        s.project_copies.insert("//gpu/app".into(), ["vps".into()].into());
        let merged = project::merged::merge(&s.checkouts(), &s.project_merges);
        s.settle_merged(&merged);
        assert_eq!(s.project_machines["//vps/app"], "vps");
        assert!(s.project_copies["//vps/app"].contains("vps"));
    }
}
