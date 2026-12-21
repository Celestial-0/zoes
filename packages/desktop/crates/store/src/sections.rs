use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A named box of projects on the sidebar.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Group {
    pub id: u32,
    pub name: String,
    /// An emoji.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub folded: bool,
}

/// A row pinned above the groups.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Pin {
    Project(String),
    /// `tree` is a worktree's path, a Local's id, or the project's main worktree for its own Local.
    Tree {
        project: String,
        tree: String,
    },
}

impl Pin {
    pub fn project(&self) -> &str {
        match self {
            Pin::Project(p) | Pin::Tree { project: p, .. } => p,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Manual,
    Name,
    Recent,
}

/// What the sidebar lists its sessions under.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    #[default]
    Project,
    Status,
    None,
}

/// A status the sidebar lists sessions under when it groups by status, in the order it lists them.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Working,
    NeedsYou,
    Failed,
    Idle,
}

/// How the sidebar sorts its projects out: pinned rows on top, then groups, then the rest.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Sections {
    pub groups: Vec<Group>,
    /// Each grouped project's group, by project path.
    pub members: BTreeMap<String, u32>,
    /// In the order they were pinned.
    pub pinned: Vec<Pin>,
    pub pins_folded: bool,
    pub sort: Sort,
    pub group_by: GroupBy,
    pub lanes_folded: Vec<Lane>,
    /// The projects in no group, under their "Other" head.
    pub other_folded: bool,
    /// Tree row keys in dragged order, by project path.
    pub trees: BTreeMap<String, Vec<String>>,
    /// The trees a session moved to or from a Boat machine went to, by key, at the row of their project they took.
    pub moved: BTreeMap<String, usize>,
}

impl Sections {
    /// Adds a group named `name` and returns its id.
    pub fn add_group(&mut self, name: &str) -> u32 {
        let id = self.groups.iter().map(|g| g.id + 1).max().unwrap_or(1);
        self.groups.push(Group { id, name: name.to_string(), icon: None, folded: false });
        id
    }

    pub fn group(&self, id: u32) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    fn group_mut(&mut self, id: u32) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// A blank name keeps the old one.
    pub fn rename_group(&mut self, id: u32, name: &str) {
        let name = name.trim();
        if let Some(g) = self.group_mut(id).filter(|_| !name.is_empty()) {
            g.name = name.to_string();
        }
    }

    /// Picking the group's icon again takes it off.
    pub fn pick_group_icon(&mut self, id: u32, icon: &str) {
        if let Some(g) = self.group_mut(id) {
            g.icon = (g.icon.as_deref() != Some(icon)).then(|| icon.to_string());
        }
    }

    pub fn toggle_lane(&mut self, lane: Lane) {
        match self.lanes_folded.iter().position(|l| *l == lane) {
            Some(at) => _ = self.lanes_folded.remove(at),
            None => self.lanes_folded.push(lane),
        }
    }

    pub fn unfold_lane(&mut self, lane: Lane) {
        self.lanes_folded.retain(|l| *l != lane);
    }

    pub fn lane_folded(&self, lane: Lane) -> bool {
        self.lanes_folded.contains(&lane)
    }

    pub fn toggle_group(&mut self, id: u32) {
        if let Some(g) = self.group_mut(id) {
            g.folded = !g.folded;
        }
    }

    /// Unfolds the section holding `project`'s row, or its `tree`'s.
    pub fn reveal(&mut self, project: &str, tree: Option<&str>) {
        let tree_pinned = tree.is_some_and(|t| self.is_pinned(&Pin::Tree { project: project.into(), tree: t.into() }));
        if tree_pinned || self.is_pinned(&Pin::Project(project.into())) {
            self.pins_folded = false;
        } else if let Some(id) = self.group_of(project) {
            if let Some(g) = self.group_mut(id) {
                g.folded = false;
            }
        } else {
            self.other_folded = false;
        }
    }

    /// Its projects stay, ungrouped.
    pub fn delete_group(&mut self, id: u32) {
        self.groups.retain(|g| g.id != id);
        self.members.retain(|_, g| *g != id);
    }

    /// `project`'s group, if it still exists.
    pub fn group_of(&self, project: &str) -> Option<u32> {
        self.members.get(project).copied().filter(|&id| self.group(id).is_some())
    }

    /// `None`, or a group that doesn't exist, ungroups it. Either way it leaves Pinned, which would hide it from its group.
    pub fn set_group(&mut self, project: &str, group: Option<u32>) {
        match group.filter(|&id| self.group(id).is_some()) {
            Some(id) => self.members.insert(project.to_string(), id),
            None => self.members.remove(project),
        };
        self.pinned.retain(|p| *p != Pin::Project(project.to_string()));
    }

    pub fn is_pinned(&self, pin: &Pin) -> bool {
        self.pinned.contains(pin)
    }

    pub fn pin(&mut self, pin: Pin) {
        if !self.is_pinned(&pin) {
            self.pinned.push(pin);
        }
    }

    pub fn toggle_pin(&mut self, pin: Pin) {
        match self.pinned.iter().position(|p| *p == pin) {
            Some(i) => _ = self.pinned.remove(i),
            None => self.pinned.push(pin),
        }
    }

    /// As when the worktree or Local `tree` is deleted.
    pub fn unpin_tree(&mut self, tree: &str) {
        self.pinned.retain(|p| !matches!(p, Pin::Tree { tree: t, .. } if t == tree));
    }

    /**
     * Moves what is keyed by a project onto the project `id_of` says it now belongs to: its group, its Pinned row and
     * its tree order, as when checkouts of one repository on other machines merge into the first's. What the project
     * `id_of` returns already had wins; a key it leaves alone stays. Applying it twice changes nothing more.
     */
    pub fn rekey(&mut self, id_of: impl Fn(&str) -> String) {
        let (own, moved): (Vec<_>, Vec<_>) = std::mem::take(&mut self.members).into_iter().partition(|(k, _)| id_of(k) == *k);
        self.members = own.into_iter().collect();
        for (key, group) in moved {
            self.members.entry(id_of(&key)).or_insert(group);
        }
        let mut pinned: Vec<Pin> = Vec::new();
        for pin in std::mem::take(&mut self.pinned) {
            let pin = match pin {
                Pin::Project(p) => Pin::Project(id_of(&p)),
                tree => tree,
            };
            if !pinned.contains(&pin) {
                pinned.push(pin);
            }
        }
        self.pinned = pinned;
        let trees = std::mem::take(&mut self.trees);
        let (own, moved): (Vec<_>, Vec<_>) = trees.into_iter().partition(|(k, _)| id_of(k) == *k);
        self.trees = own.into_iter().collect();
        for (key, rows) in moved {
            let order = self.trees.entry(id_of(&key)).or_default();
            let new: Vec<String> = rows.into_iter().filter(|r| !order.contains(r)).collect();
            order.extend(new);
        }
    }

    /// Drops `project`'s group, pins and tree order, as when it leaves the sidebar.
    pub fn forget(&mut self, project: &str) {
        self.members.remove(project);
        self.pinned.retain(|p| p.project() != project);
        self.trees.remove(project);
    }

    /// `project`'s `rows` in the order they were dragged to: those it names trade the places they hold, the rest keep theirs.
    pub fn order_trees<T>(&self, project: &str, rows: Vec<T>, key: impl Fn(&T) -> &str) -> Vec<T> {
        let Some(order) = self.trees.get(project) else { return rows };
        let mut named = Vec::new();
        let slots: Vec<Option<T>> = rows
            .into_iter()
            .map(|row| match order.iter().position(|k| k == key(&row)) {
                Some(rank) => {
                    named.push((rank, row));
                    None
                }
                None => Some(row),
            })
            .collect();
        named.sort_by_key(|(rank, _)| *rank);
        let mut named = named.into_iter().map(|(_, row)| row);
        slots.into_iter().filter_map(|slot| slot.or_else(|| named.next())).collect()
    }

    /// Notes the session in tree `from` moved to tree `to`, which takes row `at` of its project, `from`'s place.
    pub fn move_session(&mut self, from: &str, to: &str, at: usize) {
        self.moved.remove(from);
        if at == usize::MAX {
            self.moved.entry(to.to_string()).or_insert(at);
        } else {
            self.moved.insert(to.to_string(), at);
        }
    }

    /// `own` then `away`, a project's rows here and on Boat machines, each tree a moved session went to in the place
    /// it took.
    pub fn stand_in<T>(&self, own: Vec<T>, away: Vec<T>, key: impl Fn(&T) -> &str) -> Vec<T> {
        let (mut placed, mut rows): (Vec<(usize, T)>, Vec<T>) = (Vec::new(), Vec::new());
        for r in own.into_iter().chain(away) {
            match self.moved.get(key(&r)) {
                Some(&at) => placed.push((at, r)),
                None => rows.push(r),
            }
        }
        placed.sort_by_key(|(at, _)| *at);
        for (at, r) in placed {
            rows.insert(at.min(rows.len()), r);
        }
        rows
    }

    /// Moves `from` to `to`'s place among `keys`, the project's rows as shown, shifting those between.
    pub fn move_tree(&mut self, project: &str, mut keys: Vec<String>, from: &str, to: &str) {
        let (Some(i), Some(j)) = (keys.iter().position(|k| k == from), keys.iter().position(|k| k == to)) else { return };
        let key = keys.remove(i);
        keys.insert(j, key);
        self.trees.insert(project.to_string(), keys);
    }

    /// `projects`' places as indices into it: the pinned ones' places drop out of the rest, each group in `groups` order, then the ungrouped.
    /// `grouped` says which projects can be grouped or pinned; the others always go with the ungrouped.
    pub fn arrange(&self, projects: &[String], grouped: impl Fn(&str) -> bool) -> Arrangement {
        let mut groups: Vec<(u32, Vec<usize>)> = self.groups.iter().map(|g| (g.id, Vec::new())).collect();
        let mut other = Vec::new();
        for (i, p) in projects.iter().enumerate() {
            let can = grouped(p);
            if can && self.is_pinned(&Pin::Project(p.clone())) {
                continue;
            }
            match self.group_of(p).filter(|_| can).and_then(|id| groups.iter_mut().find(|(g, _)| *g == id)) {
                Some((_, members)) => members.push(i),
                None => other.push(i),
            }
        }
        let pinned = self.pinned.iter().filter(|pin| projects.iter().any(|p| p == pin.project() && grouped(p))).cloned().collect();
        Arrangement { pinned, groups, other }
    }
}

#[derive(Debug, PartialEq)]
pub struct Arrangement {
    pub pinned: Vec<Pin>,
    pub groups: Vec<(u32, Vec<usize>)>,
    pub other: Vec<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn projects() -> Vec<String> {
        ["/a", "/b", "/c", "/d"].map(String::from).to_vec()
    }

    #[test]
    fn a_lane_folds_and_unfolds_without_touching_the_others() {
        let mut s = Sections::default();
        s.toggle_lane(Lane::Idle);
        s.toggle_lane(Lane::Failed);
        assert!(s.lane_folded(Lane::Idle) && s.lane_folded(Lane::Failed) && !s.lane_folded(Lane::Working));
        s.toggle_lane(Lane::Idle);
        assert!(!s.lane_folded(Lane::Idle) && s.lane_folded(Lane::Failed));
        s.unfold_lane(Lane::Failed);
        s.unfold_lane(Lane::Failed);
        assert!(!s.lane_folded(Lane::Failed));
    }

    #[test]
    fn sections_saved_before_group_by_existed_group_by_project() {
        let s: Sections = serde_json::from_str("{}").unwrap();
        assert_eq!(s.group_by, GroupBy::Project);
        let back: Sections = serde_json::from_str(&serde_json::to_string(&Sections { group_by: GroupBy::Status, ..s }).unwrap()).unwrap();
        assert_eq!(back.group_by, GroupBy::Status);
    }

    #[test]
    fn a_group_holds_projects_from_every_machine_and_one_that_doesnt_exist_holds_none() {
        let mut s = Sections::default();
        let work = s.add_group("Work");
        s.set_group("//devbox/api", Some(work));
        s.set_group("/a", Some(work));
        s.set_group("/b", Some(99));
        assert_eq!((s.group_of("//devbox/api"), s.group_of("/a"), s.group_of("/b")), (Some(work), Some(work), None));
        let all = s.arrange(&["/a".to_string(), "//devbox/api".to_string()], |_| true);
        assert_eq!(all.groups, vec![(work, vec![0, 1])]);
    }

    #[test]
    fn groups_saved_with_a_machine_load_and_keep_their_members() {
        let raw = r#"{"groups": [{"id": 1, "name": "Mixed"}, {"id": 2, "name": "Box", "host": "devbox"}],
            "members": {"/a": 1, "//devbox/web": 2}}"#;
        let s: Sections = serde_json::from_str(raw).unwrap();
        assert_eq!((s.group_of("/a"), s.group_of("//devbox/web")), (Some(1), Some(2)));
    }

    fn canon(key: &str) -> String {
        if key == "//devbox/app" { "/app".into() } else { key.into() }
    }

    #[test]
    fn a_checkout_merged_into_another_hands_its_group_pin_and_tree_order_to_the_project() {
        let mut s = Sections::default();
        let (work, side) = (s.add_group("Work"), s.add_group("Side"));
        s.set_group("//devbox/app", Some(work));
        s.set_group("/other", Some(side));
        s.pin(Pin::Project("//devbox/app".into()));
        s.pin(Pin::Tree { project: "//devbox/app".into(), tree: "//devbox/app-wt".into() });
        s.trees.insert("//devbox/app".into(), keys(&["//devbox/app-wt"]));
        s.rekey(canon);
        assert_eq!((s.group_of("/app"), s.group_of("//devbox/app"), s.group_of("/other")), (Some(work), None, Some(side)));
        assert_eq!(s.pinned, vec![Pin::Project("/app".into()), Pin::Tree { project: "//devbox/app".into(), tree: "//devbox/app-wt".into() }]);
        assert_eq!(s.trees.keys().collect::<Vec<_>>(), ["/app"]);
    }

    #[test]
    fn what_the_leading_checkout_already_has_wins_and_a_second_pass_changes_nothing() {
        let mut s = Sections::default();
        let (work, side) = (s.add_group("Work"), s.add_group("Side"));
        s.set_group("/app", Some(work));
        s.set_group("//devbox/app", Some(side));
        s.pin(Pin::Project("/app".into()));
        s.pin(Pin::Project("//devbox/app".into()));
        s.trees.insert("/app".into(), keys(&["/a", "/b"]));
        s.trees.insert("//devbox/app".into(), keys(&["/b", "//devbox/c"]));
        s.rekey(canon);
        assert_eq!(
            (s.group_of("/app"), s.pinned.clone(), s.trees["/app"].clone()),
            (Some(work), vec![Pin::Project("/app".into())], keys(&["/a", "/b", "//devbox/c"]))
        );
        let once = s.clone();
        s.rekey(canon);
        assert_eq!(s, once);
    }

    #[test]
    fn projects_sit_in_their_groups_in_list_order_and_the_rest_after() {
        let mut s = Sections::default();
        let (work, side) = (s.add_group("Work"), s.add_group("Side"));
        s.set_group("/c", Some(work));
        s.set_group("/a", Some(work));
        s.set_group("/b", Some(side));
        let got = s.arrange(&projects(), |_| true);
        assert_eq!(got, Arrangement { pinned: vec![], groups: vec![(work, vec![0, 2]), (side, vec![1])], other: vec![3] });
    }

    #[test]
    fn a_pinned_project_leaves_its_group_and_a_pinned_tree_leaves_its_project_in_place() {
        let mut s = Sections::default();
        let work = s.add_group("Work");
        s.set_group("/a", Some(work));
        s.toggle_pin(Pin::Project("/a".into()));
        s.toggle_pin(Pin::Tree { project: "/b".into(), tree: "/wt".into() });
        let got = s.arrange(&projects(), |_| true);
        assert_eq!(got.pinned, vec![Pin::Project("/a".into()), Pin::Tree { project: "/b".into(), tree: "/wt".into() }]);
        assert_eq!((got.groups, got.other), (vec![(work, vec![])], vec![1, 2, 3]));
    }

    #[test]
    fn a_project_that_cant_be_grouped_stays_with_the_rest_and_its_pins_hide() {
        let mut s = Sections::default();
        let work = s.add_group("Work");
        s.set_group("/a", Some(work));
        s.toggle_pin(Pin::Project("/b".into()));
        let got = s.arrange(&projects(), |p| p == "/c" || p == "/d");
        assert_eq!(got, Arrangement { pinned: vec![], groups: vec![(work, vec![])], other: vec![0, 1, 2, 3] });
    }

    #[test]
    fn pins_on_projects_no_longer_listed_hide() {
        let mut s = Sections::default();
        s.toggle_pin(Pin::Project("/gone".into()));
        assert_eq!(s.arrange(&projects(), |_| true).pinned, vec![]);
    }

    #[test]
    fn pinning_twice_unpins() {
        let mut s = Sections::default();
        let pin = Pin::Tree { project: "/a".into(), tree: "/wt".into() };
        s.toggle_pin(pin.clone());
        assert!(s.is_pinned(&pin));
        s.toggle_pin(pin.clone());
        assert!(!s.is_pinned(&pin));
    }

    #[test]
    fn moving_a_pinned_project_to_a_group_or_out_of_one_unpins_it_but_keeps_its_tree_pins() {
        let mut s = Sections::default();
        let work = s.add_group("Work");
        let tree = Pin::Tree { project: "/a".into(), tree: "/wt".into() };
        for group in [Some(work), None] {
            s.pin(Pin::Project("/a".into()));
            s.pin(tree.clone());
            s.set_group("/a", group);
            assert_eq!(s.pinned, vec![tree.clone()]);
        }
    }

    #[test]
    fn pinning_what_is_already_pinned_keeps_one_pin() {
        let mut s = Sections::default();
        s.pin(Pin::Project("/a".into()));
        s.pin(Pin::Project("/a".into()));
        assert_eq!(s.pinned, vec![Pin::Project("/a".into())]);
    }

    #[test]
    fn revealing_a_row_unfolds_pinned_when_it_sits_there_else_its_group_else_other() {
        let mut s = Sections { pins_folded: true, ..Default::default() };
        let work = s.add_group("Work");
        s.set_group("/a", Some(work));
        s.toggle_group(work);
        s.pin(Pin::Tree { project: "/a".into(), tree: "/wt".into() });
        s.reveal("/a", Some("/wt"));
        assert_eq!((s.pins_folded, s.group(work).unwrap().folded), (false, true));
        s.pins_folded = true;
        s.reveal("/a", Some("/other"));
        assert_eq!((s.pins_folded, s.group(work).unwrap().folded), (true, false));
        s.other_folded = true;
        s.reveal("/a", None);
        assert!(s.other_folded);
        s.reveal("/b", None);
        assert!(!s.other_folded);
    }

    #[test]
    fn deleting_a_tree_drops_only_its_pin() {
        let mut s = Sections::default();
        s.pin(Pin::Project("/a".into()));
        s.pin(Pin::Tree { project: "/a".into(), tree: "/wt".into() });
        s.pin(Pin::Tree { project: "/a".into(), tree: "/wt2".into() });
        s.unpin_tree("/wt");
        assert_eq!(s.pinned, vec![Pin::Project("/a".into()), Pin::Tree { project: "/a".into(), tree: "/wt2".into() }]);
    }

    #[test]
    fn deleting_a_group_ungroups_its_projects() {
        let mut s = Sections::default();
        let (work, side) = (s.add_group("Work"), s.add_group("Side"));
        s.set_group("/a", Some(work));
        s.set_group("/b", Some(side));
        s.delete_group(work);
        assert_eq!((s.group_of("/a"), s.group_of("/b")), (None, Some(side)));
        assert_eq!(s.groups.iter().map(|g| g.id).collect::<Vec<_>>(), vec![side]);
    }

    #[test]
    fn picking_a_groups_icon_sets_it_and_picking_it_again_takes_it_off() {
        let mut s = Sections::default();
        let g = s.add_group("Work");
        s.pick_group_icon(g, "🚀");
        assert_eq!(s.group(g).unwrap().icon.as_deref(), Some("🚀"));
        s.pick_group_icon(g, "🔥");
        assert_eq!(s.group(g).unwrap().icon.as_deref(), Some("🔥"));
        s.pick_group_icon(g, "🔥");
        assert_eq!(s.group(g).unwrap().icon, None);
    }

    #[test]
    fn a_new_group_never_reuses_a_live_groups_id() {
        let mut s = Sections::default();
        let (a, b) = (s.add_group("A"), s.add_group("B"));
        s.delete_group(a);
        let c = s.add_group("C");
        assert!(a != b && c != b);
    }

    #[test]
    fn a_project_joins_only_a_group_that_exists_and_moving_it_leaves_the_old_one() {
        let mut s = Sections::default();
        let (work, side) = (s.add_group("Work"), s.add_group("Side"));
        s.set_group("/a", Some(99));
        assert_eq!(s.group_of("/a"), None);
        s.set_group("/a", Some(work));
        s.set_group("/a", Some(side));
        assert_eq!(s.group_of("/a"), Some(side));
        s.set_group("/a", None);
        assert_eq!(s.group_of("/a"), None);
    }

    #[test]
    fn a_blank_rename_keeps_the_name() {
        let mut s = Sections::default();
        let id = s.add_group("Work");
        s.rename_group(id, "  ");
        s.rename_group(id, " Clients ");
        s.rename_group(id, "");
        assert_eq!(s.group(id).unwrap().name, "Clients");
    }

    #[test]
    fn forgetting_a_project_drops_its_group_and_every_pin_in_it() {
        let mut s = Sections::default();
        let work = s.add_group("Work");
        s.set_group("/a", Some(work));
        s.toggle_pin(Pin::Project("/a".into()));
        s.toggle_pin(Pin::Tree { project: "/a".into(), tree: "/wt".into() });
        s.toggle_pin(Pin::Project("/b".into()));
        s.move_tree("/a", keys(&["/x", "/y"]), "/y", "/x");
        s.forget("/a");
        assert_eq!((s.group_of("/a"), s.pinned.clone()), (None, vec![Pin::Project("/b".into())]));
        assert!(s.trees.is_empty());
    }

    fn keys(k: &[&str]) -> Vec<String> {
        k.iter().map(|k| k.to_string()).collect()
    }

    fn ordered(s: &Sections, project: &str, rows: &[&str]) -> Vec<String> {
        s.order_trees(project, keys(rows), |k| k.as_str())
    }

    #[test]
    fn a_tree_dragged_down_lands_below_the_row_it_was_dropped_on_and_up_above_it() {
        let mut s = Sections::default();
        s.move_tree("/a", keys(&["/w1", "/w2", "/w3"]), "/w1", "/w2");
        assert_eq!(ordered(&s, "/a", &["/w1", "/w2", "/w3"]), keys(&["/w2", "/w1", "/w3"]));
        s.move_tree("/a", ordered(&s, "/a", &["/w1", "/w2", "/w3"]), "/w3", "/w2");
        assert_eq!(ordered(&s, "/a", &["/w1", "/w2", "/w3"]), keys(&["/w3", "/w2", "/w1"]));
    }

    #[test]
    fn a_project_never_dragged_keeps_its_rows_and_another_projects_order_leaves_them_alone() {
        let mut s = Sections::default();
        s.move_tree("/b", keys(&["/w1", "/w2"]), "/w2", "/w1");
        assert_eq!(ordered(&s, "/a", &["/w1", "/w2"]), keys(&["/w1", "/w2"]));
    }

    #[test]
    fn rows_the_order_never_named_keep_their_places_around_the_dragged_ones() {
        let mut s = Sections::default();
        s.move_tree("/a", keys(&["/w1", "/w2"]), "/w2", "/w1");
        assert_eq!(ordered(&s, "/a", &["/own", "/w1", "/gone-and-back", "/w2", "/new"]), keys(&["/own", "/w2", "/gone-and-back", "/w1", "/new"]));
        assert_eq!(ordered(&s, "/a", &["/w1"]), keys(&["/w1"]), "a row deleted since drops out");
    }

    #[test]
    fn dropping_a_tree_on_itself_or_on_a_row_no_longer_shown_changes_nothing() {
        let mut s = Sections::default();
        s.move_tree("/a", keys(&["/w1", "/w2"]), "/w1", "/gone");
        s.move_tree("/a", keys(&["/w1", "/w2"]), "/gone", "/w1");
        assert!(s.trees.is_empty());
        s.move_tree("/a", keys(&["/w1", "/w2"]), "/w1", "/w1");
        assert_eq!(ordered(&s, "/a", &["/w1", "/w2"]), keys(&["/w1", "/w2"]));
    }

    fn shown(s: &Sections, own: &[&str], away: &[&str]) -> Vec<String> {
        s.stand_in(own.iter().map(|k| k.to_string()).collect(), away.iter().map(|k| k.to_string()).collect(), |k| k.as_str())
    }

    #[test]
    fn a_session_moved_to_boat_takes_the_place_of_the_tree_it_left() {
        let mut s = Sections::default();
        assert_eq!(shown(&s, &["/p/a", "/p/b"], &["//boat/p/b"]), ["/p/a", "/p/b", "//boat/p/b"]);
        s.move_session("/p/a", "//boat/p/a", 0);
        assert_eq!(shown(&s, &["/p/b"], &["//boat/p/a"]), ["//boat/p/a", "/p/b"]);
    }

    #[test]
    fn replaying_a_completed_move_after_restart_preserves_its_saved_sidebar_position() {
        let mut s = Sections::default();
        s.move_session("/p/a", "//host/p/a", 1);
        let mut restored: Sections = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        restored.move_session("/p/a", "//host/p/a", usize::MAX);
        assert_eq!(shown(&restored, &["/p/b", "/p/c"], &["//host/p/a"]), ["/p/b", "//host/p/a", "/p/c"]);
        restored.move_session("/p/a", "//host/p/a", 0);
        assert_eq!(shown(&restored, &["/p/b", "/p/c"], &["//host/p/a"]), ["//host/p/a", "/p/b", "/p/c"]);
    }

    #[test]
    fn moving_back_to_this_mac_keeps_the_place() {
        let mut s = Sections::default();
        s.move_session("/p/a", "//boat/p/a", 1);
        s.move_session("//boat/p/a", "/p/a-2", 1);
        assert_eq!(shown(&s, &["/p/b", "/p/c", "/p/a-2"], &[]), ["/p/b", "/p/a-2", "/p/c"]);
    }

    #[test]
    fn a_place_past_the_end_puts_the_tree_last() {
        let mut s = Sections::default();
        s.move_session("/p/a", "//boat/p/a", 5);
        assert_eq!(shown(&s, &["/p/b"], &["//boat/p/a"]), ["/p/b", "//boat/p/a"]);
    }

    #[test]
    fn sections_saved_before_trees_could_be_dragged_still_read() {
        let s: Sections = serde_json::from_str(r#"{"pins_folded": true, "sort": "name"}"#).unwrap();
        assert_eq!((s.pins_folded, s.sort, s.trees.is_empty()), (true, Sort::Name, true));
    }
}
