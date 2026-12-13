//! The sidebar's projects: each repository once, however many machines hold a checkout of it.

use project::merged::{Merged, merge};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use store::Store;

/// What `merge` made of the saved projects, kept until they or their origins change, as the sidebar reads it every frame.
#[derive(Default)]
pub(crate) struct Merges {
    seen: Option<u64>,
    list: Vec<Merged>,
    id_of: HashMap<String, usize>,
}

fn fingerprint(store: &Store) -> u64 {
    let mut h = DefaultHasher::new();
    for p in store.projects.iter().filter(|p| !store.is_scratch(p)) {
        (p, store.origins.get(p)).hash(&mut h);
    }
    store.project_merges.same.hash(&mut h);
    store.project_merges.separate.hash(&mut h);
    h.finish()
}

impl Merges {
    pub(crate) fn refresh(&mut self, store: &mut Store) -> bool {
        let now = fingerprint(store);
        if self.seen == Some(now) {
            return false;
        }
        self.list = merge(&store.checkouts(), &store.project_merges);
        self.id_of = self.list.iter().enumerate().flat_map(|(i, m)| m.checkouts.iter().map(move |c| (c.clone(), i))).collect();
        store.settle_merged(&self.list);
        self.seen = Some(now);
        true
    }

    pub(crate) fn arrange(&self, sections: &store::sections::Sections, projects: &[String], grouped: impl Fn(&str) -> bool) -> store::sections::Arrangement {
        let mut arranged = sections.arrange(projects, &grouped);
        arranged.pinned =
            sections.pinned.iter().filter(|pin| projects.iter().any(|p| p == self.id_of(pin.project())) && grouped(pin.project())).cloned().collect();
        arranged
    }

    pub(crate) fn projects(&self) -> &[Merged] {
        &self.list
    }

    pub(crate) fn id_of<'a>(&'a self, key: &'a str) -> &'a str {
        self.id_of.get(key).map_or(key, |i| self.list[*i].id.as_str())
    }

    pub(crate) fn checkouts(&self, id: &str) -> &[String] {
        self.id_of.get(id).map_or(&[], |i| &self.list[*i].checkouts)
    }
}

#[cfg(test)]
mod tests {
    use super::Merges;
    use store::Store;

    fn store() -> Store {
        let mut s = Store::default();
        s.projects = ["/me/app", "//devbox/app", "//devbox/api"].map(String::from).to_vec();
        s.origins = [("/me/app", "o"), ("//devbox/app", "o")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        s
    }

    #[test]
    fn a_pinned_tree_on_a_non_leading_checkout_stays_accessible_after_merging() {
        let (mut m, mut s) = (Merges::default(), store());
        let pin = store::sections::Pin::Tree { project: "//devbox/app".into(), tree: "//devbox/app-wt".into() };
        s.sections.pin(pin.clone());
        m.refresh(&mut s);
        let projects = m.projects().iter().map(|p| p.id.clone()).collect::<Vec<_>>();
        let arranged = m.arrange(&s.sections, &projects, |p| s.projects.iter().any(|c| c == p));
        assert_eq!(arranged.pinned, vec![pin]);
        assert_eq!(arranged.other, vec![0, 1]);
        assert!(m.arrange(&s.sections, &["//devbox/api".into()], |_| true).pinned.is_empty());
    }

    #[test]
    fn checkouts_of_one_origin_are_one_project_and_each_resolves_to_the_first() {
        let (mut m, mut s) = (Merges::default(), store());
        assert!(m.refresh(&mut s));
        assert_eq!(m.checkouts("/me/app"), ["/me/app", "//devbox/app"]);
        assert_eq!((m.id_of("//devbox/app"), m.id_of("//devbox/api"), m.id_of("/unknown")), ("/me/app", "//devbox/api", "/unknown"));
        assert_eq!(m.projects().len(), 2);
    }

    #[test]
    fn it_merges_again_only_when_the_projects_or_their_origins_change() {
        let (mut m, mut s) = (Merges::default(), store());
        assert!(m.refresh(&mut s));
        assert!(!m.refresh(&mut s));
        s.origins.remove("//devbox/app");
        assert!(m.refresh(&mut s));
        assert_eq!(m.projects().len(), 3);
        s.projects.push("/me/new".into());
        assert!(m.refresh(&mut s));
        assert!(!m.refresh(&mut s));
    }

    #[test]
    fn a_pin_on_a_checkout_that_joined_another_moves_to_it_once_they_merge() {
        let (mut m, mut s) = (Merges::default(), store());
        s.sections.pin(store::sections::Pin::Project("//devbox/app".into()));
        m.refresh(&mut s);
        assert_eq!(s.sections.pinned, [store::sections::Pin::Project("/me/app".into())]);
    }
}
