//! What the Design library shows, as plain data: the grid it lays out, the tiles and cards a set of filters leaves, and the selection a bulk move acts on.

use agents::design::{Design, Folder, UNFILED, folder_name_problem};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The label of a design whose project is gone.
pub(crate) const PROJECT_UNAVAILABLE: &str = "Project unavailable";

const PREVIEW_ASPECT: f32 = 860. / 1280.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub columns: usize,
    pub cell: f32,
    pub preview_height: f32,
    pub inset: f32,
    pub gap: f32,
}

pub(crate) const NARROW: f32 = 650.;
pub(crate) const COMPACT: f32 = 480.;

/// The grid of design cells for a library `width` px wide, measured after the sidebar.
pub(crate) fn grid(width: f32) -> Grid {
    const SMALLEST_CELL: f32 = 120.;
    let (inset, gap, min) = if width <= NARROW { (12., 10., 152.) } else { (20., 14., 180.) };
    let inner = (width - 2. * inset).max(0.);
    let columns =
        if width <= COMPACT { if (inner - gap) / 2. >= SMALLEST_CELL { 2 } else { 1 } } else { (((inner + gap) / (min + gap)).floor() as usize).max(1) };
    let cell = ((inner - (columns - 1) as f32 * gap) / columns as f32).max(0.);
    Grid { columns, cell, preview_height: cell * PREVIEW_ASPECT, inset, gap }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    All,
    Unfiled,
    Folder(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sort {
    /// Newest content first.
    #[default]
    Recent,
    Name,
    /// By the project's display name, then the title.
    Project,
}

impl Sort {
    pub(crate) const ALL: [Sort; 3] = [Sort::Recent, Sort::Name, Sort::Project];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Sort::Recent => "Recent activity",
            Sort::Name => "Name",
            Sort::Project => "Project",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Filters {
    /// Project ids, any of them; none is every project.
    pub projects: BTreeSet<String>,
    pub scope: Scope,
    pub query: String,
    pub sort: Sort,
}

impl Filters {
    fn needle(&self) -> String {
        self.query.trim().to_lowercase()
    }

    fn admits_project(&self, design: &Design) -> bool {
        self.projects.is_empty() || design.project_id.as_ref().is_some_and(|id| self.projects.contains(id))
    }

    fn admits_scope(&self, design: &Design) -> bool {
        match &self.scope {
            Scope::All => true,
            Scope::Unfiled => design.folder_id.is_none(),
            Scope::Folder(id) => design.folder_id.as_ref() == Some(id),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Tile {
    /// `None` is Unfiled.
    pub folder: Option<String>,
    pub name: String,
    pub designs: usize,
    /// Distinct projects; a design whose project is gone counts for none.
    pub projects: usize,
    /// Whether the folder can be renamed or deleted.
    pub manageable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Card {
    pub id: String,
    pub title: String,
    pub project: String,
    pub project_available: bool,
    pub folder: Option<String>,
    pub updated_at: i64,
    pub origin_host_id: String,
    pub content_rev: i64,
}

impl Card {
    pub(crate) fn details(&self) -> String {
        format!("{} · {}", self.project, self.folder.as_deref().unwrap_or(UNFILED))
    }

    pub(crate) fn tip(&self) -> String {
        format!("{}\n{}", self.title, self.details())
    }
}

/// Why there is nothing to show, which tells the screen what to offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Empty {
    /// Cards are shown.
    None,
    /// No design exists: point to saving a page from chat.
    Library,
    /// The folder or Unfiled holds nothing: Show all designs.
    Folder,
    /// The search left nothing: Clear search.
    Query,
    /// The project filter left nothing: Clear project filter.
    Projects,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct View {
    /// Folders in the catalog's order, Unfiled last.
    pub tiles: Vec<Tile>,
    pub cards: Vec<Card>,
    /// Designs left by the project filter and the folder scope, before the search.
    pub total_in_scope: usize,
    pub empty: Empty,
}

impl View {
    /// Works out the whole screen once for a change of input, so drawing only reads it. `project_name` gives a project's display name by id.
    pub(crate) fn build(designs: &[Design], folders: &[Folder], filters: &Filters, project_name: impl Fn(&str) -> Option<String>) -> Self {
        let mut names: HashMap<&str, Option<String>> = HashMap::new();
        for id in designs.iter().filter_map(|d| d.project_id.as_deref()) {
            names.entry(id).or_insert_with(|| project_name(id));
        }
        let label = |d: &Design| -> (String, bool) {
            match d.project_id.as_deref().and_then(|id| names[id].clone()) {
                Some(name) => (name, true),
                None => (PROJECT_UNAVAILABLE.to_string(), false),
            }
        };
        let folder_names: HashMap<&str, &str> = folders.iter().map(|f| (f.id.as_str(), f.name.as_str())).collect();
        let folder_of = |d: &Design| d.folder_id.as_deref().and_then(|id| folder_names.get(id).copied());

        let in_projects: Vec<&Design> = designs.iter().filter(|d| filters.admits_project(d)).collect();
        let tiles = tiles(&in_projects, folders);
        let in_scope: Vec<&Design> = in_projects.iter().copied().filter(|d| filters.admits_scope(d)).collect();

        let needle = filters.needle();
        let mut cards: Vec<Card> = in_scope
            .iter()
            .filter_map(|d| {
                let (project, project_available) = label(d);
                let folder = folder_of(d);
                let hit = needle.is_empty()
                    || d.title.to_lowercase().contains(&needle)
                    || project.to_lowercase().contains(&needle)
                    || folder.is_some_and(|f| f.to_lowercase().contains(&needle));
                hit.then(|| Card {
                    id: d.id.clone(),
                    title: d.title.clone(),
                    project,
                    project_available,
                    origin_host_id: d.origin_host_id.clone(),
                    content_rev: d.content_rev,
                    folder: folder.map(str::to_string),
                    updated_at: d.updated_at,
                })
            })
            .collect();
        match filters.sort {
            Sort::Recent => cards.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id))),
            Sort::Name => cards.sort_by_cached_key(|c| (c.title.to_lowercase(), c.id.clone())),
            Sort::Project => cards.sort_by_cached_key(|c| (c.project.to_lowercase(), c.title.to_lowercase(), c.id.clone())),
        }

        let empty = if designs.is_empty() {
            Empty::Library
        } else if !cards.is_empty() {
            Empty::None
        } else if !needle.is_empty() && !in_scope.is_empty() {
            Empty::Query
        } else if !filters.projects.is_empty() && designs.iter().any(|d| filters.admits_scope(d)) {
            Empty::Projects
        } else {
            Empty::Folder
        };
        Self { tiles, cards, total_in_scope: in_scope.len(), empty }
    }

    /// The ids of the cards in the order drawn.
    pub(crate) fn visible_ids(&self) -> Vec<&str> {
        self.cards.iter().map(|c| c.id.as_str()).collect()
    }
}

fn tiles(designs: &[&Design], folders: &[Folder]) -> Vec<Tile> {
    let mut held: HashMap<Option<&str>, (usize, HashSet<&str>)> = HashMap::new();
    for d in designs {
        let (count, projects) = held.entry(d.folder_id.as_deref()).or_default();
        *count += 1;
        projects.extend(d.project_id.as_deref());
    }
    let tile = |folder: Option<&Folder>| {
        let (designs, projects) = held.get(&folder.map(|f| f.id.as_str())).map_or((0, 0), |(n, p)| (*n, p.len()));
        Tile {
            folder: folder.map(|f| f.id.clone()),
            name: folder.map_or_else(|| UNFILED.to_string(), |f| f.name.clone()),
            designs,
            projects,
            manageable: folder.is_some(),
        }
    };
    folders.iter().map(|f| tile(Some(f))).chain([tile(None)]).collect()
}

/// Designs per project across the whole library, whatever its filters.
pub(crate) fn project_counts(designs: &[Design]) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for id in designs.iter().filter_map(|d| d.project_id.as_ref()) {
        *counts.entry(id.clone()).or_insert(0) += 1;
    }
    counts
}

/// The designs picked for a change to all of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Picks {
    pub(crate) picked: HashSet<String>,
    selecting: bool,
    anchor: Option<String>,
}

impl Picks {
    pub(crate) fn active(&self) -> bool {
        self.selecting || !self.picked.is_empty()
    }

    pub(crate) fn press_select(&mut self) {
        let selecting = !self.active();
        self.clear();
        self.selecting = selecting;
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.picked.contains(id)
    }

    pub(crate) fn toggle(&mut self, id: &str) {
        if !self.picked.remove(id) {
            self.picked.insert(id.to_string());
        }
        self.anchor = Some(id.to_string());
    }

    /// Picks everything from the anchor to `id` in the order shown, keeping what was picked. Without an anchor still shown, `id` becomes the anchor.
    pub(crate) fn range_to(&mut self, visible: &[&str], id: &str) {
        let Some(at) = visible.iter().position(|shown| *shown == id) else { return };
        let from = self.anchor.as_deref().and_then(|a| visible.iter().position(|shown| *shown == a)).unwrap_or(at);
        self.anchor = Some(visible[from].to_string());
        self.picked.extend(visible[from.min(at)..=from.max(at)].iter().map(|shown| shown.to_string()));
    }

    /// Forgets what is no longer shown, so a change never reaches a design out of sight.
    pub(crate) fn keep(&mut self, visible: &[&str]) {
        let shown: HashSet<&str> = visible.iter().copied().collect();
        self.picked.retain(|id| shown.contains(id.as_str()));
        self.anchor = self.anchor.take().filter(|id| shown.contains(id.as_str()));
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// The picked designs that are shown, in the order shown.
    pub(crate) fn targets(&self, visible: &[&str]) -> Vec<String> {
        visible.iter().filter(|id| self.picked.contains(**id)).map(|id| id.to_string()).collect()
    }

    /// What dragging `dragged` moves: the whole pick when it is part of it, else only itself.
    pub(crate) fn drag_set(&self, visible: &[&str], dragged: &str) -> Vec<String> {
        if self.picked.contains(dragged) {
            return self.targets(visible);
        }
        visible.contains(&dragged).then(|| dragged.to_string()).into_iter().collect()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Targets<'a> {
    pub folders: Vec<&'a Folder>,
    pub unfiled: bool,
}

/// Where `moving` can go to change something: not a folder all of them are in, and Unfiled when one is in a folder.
pub(crate) fn move_targets<'a>(moving: &[&Design], folders: &'a [Folder]) -> Targets<'a> {
    if moving.is_empty() {
        return Targets { folders: Vec::new(), unfiled: false };
    }
    Targets {
        folders: folders.iter().filter(|f| !moving.iter().all(|d| d.folder_id.as_deref() == Some(f.id.as_str()))).collect(),
        unfiled: moving.iter().any(|d| d.folder_id.is_some()),
    }
}

/// Whether moving `designs` to `destination` (`None` is Unfiled) would change nothing.
pub(crate) fn moving_is_noop(designs: &[&Design], destination: Option<&str>) -> bool {
    designs.iter().all(|d| d.folder_id.as_deref() == destination)
}

/// How many designs deleting a folder moves to Unfiled, hidden ones included.
pub(crate) fn delete_facts(designs: &[Design], folder_id: &str) -> usize {
    designs.iter().filter(|d| d.folder_id.as_deref() == Some(folder_id)).count()
}

/// Why a folder can't be named `name`; `renaming` is the folder being renamed, which its own name does not clash with.
pub(crate) fn name_problem(name: &str, folders: &[Folder], renaming: Option<&str>) -> Option<&'static str> {
    folder_name_problem(name, folders.iter().filter(|f| Some(f.id.as_str()) != renaming).map(|f| f.name.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn design(id: &str, project: Option<&str>, folder: Option<&str>, title: &str, updated_at: i64) -> Design {
        Design {
            id: id.into(),
            project_id: project.map(Into::into),
            folder_id: folder.map(Into::into),
            title: title.into(),
            content_rev: 1,
            origin_host_id: String::new(),
            created_at: 0,
            updated_at,
        }
    }

    fn folder(id: &str, name: &str) -> Folder {
        Folder { id: id.into(), name: name.into(), created_at: 0 }
    }

    fn names(id: &str) -> Option<String> {
        match id {
            "p1" => Some("Alpha".into()),
            "p2" => Some("Beta".into()),
            "p3" => Some("Alpha".into()),
            _ => None,
        }
    }

    fn build(designs: &[Design], folders: &[Folder], filters: &Filters) -> View {
        View::build(designs, folders, filters, names)
    }

    fn ids(view: &View) -> Vec<&str> {
        view.visible_ids()
    }

    fn projects(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn query(text: &str) -> Filters {
        Filters { query: text.into(), ..Filters::default() }
    }

    #[test]
    fn an_854_px_library_fits_four_cells_of_193_px() {
        let g = grid(854.);
        assert_eq!((g.columns, g.inset, g.gap), (4, 20., 14.));
        assert!((g.cell - 193.).abs() < 0.01, "{}", g.cell);
    }

    #[test]
    fn a_1014_px_library_fits_five_cards() {
        let g = grid(1014.);
        assert_eq!(g.columns, 5);
        assert!((g.cell - 183.6).abs() < 0.01, "{}", g.cell);
    }

    #[test]
    fn previews_keep_the_reference_aspect() {
        let g = grid(854.);
        assert!((g.preview_height - g.cell * 860. / 1280.).abs() < 0.001);
    }

    #[test]
    fn a_library_up_to_650_px_uses_the_tighter_inset_gap_and_cell() {
        let g = grid(650.);
        assert_eq!((g.columns, g.inset, g.gap), (3, 12., 10.));
        assert!(g.cell >= 152.);
        let wider = grid(651.);
        assert_eq!((wider.inset, wider.gap), (20., 14.));
    }

    #[test]
    fn a_library_of_480_px_or_less_keeps_two_compact_columns() {
        let g = grid(480.);
        assert_eq!((g.columns, g.inset, g.gap), (2, 12., 10.));
        assert!((g.cell - 223.).abs() < 0.01, "{}", g.cell);
        assert_eq!(grid(390.).columns, 2);
        assert_eq!(grid(481.).columns, 2);
    }

    #[test]
    fn compact_columns_fall_to_one_when_two_cells_would_be_under_120_px() {
        assert_eq!(grid(274.).columns, 2);
        assert_eq!(grid(273.).columns, 1);
    }

    #[test]
    fn a_cards_tip_gives_its_title_project_and_folder_whole() {
        let designs = [design("1", Some("p1"), Some("f"), "Form festival", 2), design("2", None, None, "Loose", 1)];
        let view = build(&designs, &[folder("f", "Launch assets")], &Filters::default());
        assert_eq!(view.cards[0].tip(), "Form festival\nAlpha · Launch assets");
        assert_eq!(view.cards[1].tip(), "Loose\nProject unavailable · Unfiled");
    }

    #[test]
    fn a_tiny_library_still_has_one_column_and_no_negative_cell() {
        for width in [100., 24., 10., 0., -5.] {
            let g = grid(width);
            assert_eq!(g.columns, 1, "{width}");
            assert!(g.cell >= 0. && g.preview_height >= 0., "{width}");
        }
    }

    #[test]
    fn selection_lasts_while_select_is_on_or_any_design_is_picked_and_clearing_ends_both() {
        let mut p = Picks::default();
        assert!(!p.active());
        p.toggle("a");
        assert!(p.active(), "a modifier pick selects without Select");
        p.toggle("a");
        assert!(!p.active(), "the last such pick taken back ends it");
        p.press_select();
        p.toggle("a");
        p.toggle("a");
        assert!(p.active(), "Select holds with nothing picked");
        p.toggle("b");
        p.clear();
        assert!(!p.active());
    }

    #[test]
    fn done_drops_picks_made_without_select() {
        let mut p = Picks::default();
        p.toggle("a");
        p.press_select();
        assert_eq!(p, Picks::default());
    }

    #[test]
    fn filters_start_at_all_designs_newest_first() {
        let f = Filters::default();
        assert_eq!((f.scope, f.sort, f.query.as_str(), f.projects.len()), (Scope::All, Sort::Recent, "", 0));
    }

    #[test]
    fn recent_puts_newest_first_and_breaks_ties_by_id_ascending() {
        let designs = [
            design("b", Some("p1"), None, "x", 10),
            design("a", Some("p1"), None, "x", 10),
            design("c", Some("p1"), None, "x", 30),
            design("d", Some("p1"), None, "x", 5),
        ];
        assert_eq!(ids(&build(&designs, &[], &Filters::default())), ["c", "a", "b", "d"]);
    }

    #[test]
    fn name_sort_ignores_case_and_breaks_ties_by_id() {
        let designs = [
            design("3", None, None, "banana", 1),
            design("2", None, None, "Apple", 1),
            design("1", None, None, "apple", 1),
            design("4", None, None, "Cherry", 1),
        ];
        let view = build(&designs, &[], &Filters { sort: Sort::Name, ..Filters::default() });
        assert_eq!(ids(&view), ["1", "2", "3", "4"]);
    }

    #[test]
    fn project_sort_goes_by_project_name_then_title_then_id() {
        let designs = [
            design("1", Some("p2"), None, "A", 1),
            design("2", Some("p3"), None, "B", 1),
            design("3", Some("p1"), None, "B", 1),
            design("4", Some("p1"), None, "A", 1),
            design("0", Some("p1"), None, "a", 1),
        ];
        let view = build(&designs, &[], &Filters { sort: Sort::Project, ..Filters::default() });
        assert_eq!(ids(&view), ["0", "4", "2", "3", "1"]);
    }

    #[test]
    fn an_empty_project_filter_shows_every_project() {
        let designs = [design("1", Some("p1"), None, "a", 1), design("2", None, None, "b", 2)];
        assert_eq!(build(&designs, &[], &Filters::default()).cards.len(), 2);
    }

    #[test]
    fn the_project_filter_takes_any_of_its_projects() {
        let designs = [design("1", Some("p1"), None, "a", 3), design("2", Some("p2"), None, "b", 2), design("3", Some("p3"), None, "c", 1)];
        let filters = Filters { projects: projects(&["p1", "p2"]), ..Filters::default() };
        assert_eq!(ids(&build(&designs, &[], &filters)), ["1", "2"]);
    }

    #[test]
    fn two_projects_with_one_name_are_told_apart_by_id() {
        let designs = [design("1", Some("p1"), None, "a", 2), design("2", Some("p3"), None, "b", 1)];
        let filters = Filters { projects: projects(&["p3"]), ..Filters::default() };
        let view = build(&designs, &[], &filters);
        assert_eq!(ids(&view), ["2"]);
        assert_eq!(view.cards[0].project, "Alpha");
    }

    #[test]
    fn a_design_of_a_removed_project_shows_only_while_no_project_is_filtered() {
        let designs = [design("1", None, None, "a", 2), design("2", Some("p1"), None, "b", 1)];
        let all = build(&designs, &[], &Filters::default());
        let gone = all.cards.iter().find(|c| c.id == "1").unwrap();
        assert_eq!((gone.project.as_str(), gone.project_available), (PROJECT_UNAVAILABLE, false));
        let filtered = build(&designs, &[], &Filters { projects: projects(&["p1", "p2", ""]), ..Filters::default() });
        assert_eq!(ids(&filtered), ["2"]);
    }

    #[test]
    fn a_project_the_lookup_misses_is_labelled_unavailable_but_still_filters_by_id() {
        let designs = [design("1", Some("p9"), None, "a", 1)];
        let view = build(&designs, &[], &Filters { projects: projects(&["p9"]), ..Filters::default() });
        assert_eq!((view.cards[0].project.as_str(), view.cards[0].project_available), (PROJECT_UNAVAILABLE, false));
    }

    #[test]
    fn search_matches_title_project_and_folder_name_ignoring_case() {
        let designs = [
            design("1", Some("p1"), None, "Landing Page", 4),
            design("2", Some("p2"), None, "x", 3),
            design("3", Some("p1"), Some("f1"), "y", 2),
            design("4", Some("p2"), Some("f1"), "z", 1),
        ];
        let folders = [folder("f1", "Onboarding")];
        assert_eq!(ids(&build(&designs, &folders, &query("LANDING"))), ["1"]);
        assert_eq!(ids(&build(&designs, &folders, &query("beta"))), ["2", "4"]);
        assert_eq!(ids(&build(&designs, &folders, &query("boarding"))), ["3", "4"]);
    }

    #[test]
    fn search_does_not_give_a_design_in_no_folder_the_name_unfiled() {
        let designs = [design("1", Some("p1"), None, "a", 2), design("2", Some("p1"), Some("f1"), "b", 1)];
        let view = build(&designs, &[folder("f1", "Work")], &query("unfiled"));
        assert!(view.cards.is_empty());
    }

    #[test]
    fn search_ignores_spaces_around_the_query() {
        let designs = [design("1", Some("p1"), None, "Landing", 1)];
        assert_eq!(build(&designs, &[], &query("  landing ")).cards.len(), 1);
        assert_eq!(build(&designs, &[], &query("   ")).cards.len(), 1);
    }

    #[test]
    fn search_finds_a_removed_project_by_its_label() {
        let designs = [design("1", None, None, "a", 1), design("2", Some("p1"), None, "b", 1)];
        assert_eq!(ids(&build(&designs, &[], &query("unavailable"))), ["1"]);
    }

    #[test]
    fn project_folder_and_search_narrow_together() {
        let designs = [
            design("1", Some("p1"), Some("f1"), "Pricing", 5),
            design("2", Some("p2"), Some("f1"), "Pricing", 4),
            design("3", Some("p1"), Some("f2"), "Pricing", 3),
            design("4", Some("p1"), Some("f1"), "Footer", 2),
        ];
        let folders = [folder("f1", "A"), folder("f2", "B")];
        let filters = Filters { projects: projects(&["p1"]), scope: Scope::Folder("f1".into()), query: "pric".into(), sort: Sort::Recent };
        assert_eq!(ids(&build(&designs, &folders, &filters)), ["1"]);
    }

    #[test]
    fn the_unfiled_scope_lists_only_designs_in_no_folder_and_all_lists_both() {
        let designs = [design("1", None, None, "a", 2), design("2", None, Some("f1"), "b", 1)];
        let folders = [folder("f1", "A")];
        assert_eq!(ids(&build(&designs, &folders, &Filters { scope: Scope::Unfiled, ..Filters::default() })), ["1"]);
        assert_eq!(ids(&build(&designs, &folders, &Filters::default())), ["1", "2"]);
    }

    #[test]
    fn cards_carry_their_folder_name_and_none_for_unfiled() {
        let designs = [design("1", None, Some("f1"), "a", 2), design("2", None, None, "b", 1)];
        let view = build(&designs, &[folder("f1", "Work")], &Filters::default());
        assert_eq!((view.cards[0].folder.as_deref(), view.cards[1].folder.as_deref()), (Some("Work"), None));
    }

    #[test]
    fn folder_counts_come_after_the_project_filter_and_before_the_scope_and_search() {
        let designs = [
            design("1", Some("p1"), Some("f1"), "alpha", 5),
            design("2", Some("p1"), Some("f2"), "beta", 4),
            design("3", Some("p2"), Some("f1"), "gamma", 3),
            design("4", Some("p1"), None, "delta", 2),
        ];
        let folders = [folder("f1", "One"), folder("f2", "Two")];
        let filters = Filters { projects: projects(&["p1"]), scope: Scope::Folder("f2".into()), query: "beta".into(), sort: Sort::Recent };
        let view = build(&designs, &folders, &filters);
        let counts: Vec<_> = view.tiles.iter().map(|t| (t.name.as_str(), t.designs)).collect();
        assert_eq!(counts, [("One", 1), ("Two", 1), ("Unfiled", 1)]);
        assert_eq!(ids(&view), ["2"]);
    }

    #[test]
    fn a_tile_counts_distinct_projects_by_id_and_skips_removed_ones() {
        let designs = [
            design("1", Some("p1"), Some("f1"), "a", 1),
            design("2", Some("p1"), Some("f1"), "b", 1),
            design("3", Some("p3"), Some("f1"), "c", 1),
            design("4", None, Some("f1"), "d", 1),
        ];
        let view = build(&designs, &[folder("f1", "One")], &Filters::default());
        assert_eq!((view.tiles[0].designs, view.tiles[0].projects), (4, 2));
    }

    #[test]
    fn an_empty_folder_keeps_a_tile_with_nothing_in_it() {
        let view = build(&[design("1", Some("p1"), None, "a", 1)], &[folder("f1", "Empty")], &Filters::default());
        assert_eq!((view.tiles[0].name.as_str(), view.tiles[0].designs, view.tiles[0].projects), ("Empty", 0, 0));
    }

    #[test]
    fn tiles_follow_the_catalog_order_with_unfiled_last_and_unmanageable() {
        let folders = [folder("f2", "Zed"), folder("f1", "Abe")];
        let view = build(&[], &folders, &Filters::default());
        let tiles: Vec<_> = view.tiles.iter().map(|t| (t.folder.as_deref(), t.name.as_str(), t.manageable)).collect();
        assert_eq!(tiles, [(Some("f2"), "Zed", true), (Some("f1"), "Abe", true), (None, "Unfiled", false)]);
    }

    #[test]
    fn total_in_scope_counts_before_the_search_but_after_project_and_folder() {
        let designs = [
            design("1", Some("p1"), Some("f1"), "alpha", 3),
            design("2", Some("p1"), Some("f1"), "beta", 2),
            design("3", Some("p2"), Some("f1"), "alpha", 1),
            design("4", Some("p1"), None, "alpha", 1),
        ];
        let filters = Filters { projects: projects(&["p1"]), scope: Scope::Folder("f1".into()), query: "beta".into(), sort: Sort::Recent };
        let view = build(&designs, &[folder("f1", "A")], &filters);
        assert_eq!((view.total_in_scope, view.cards.len()), (2, 1));
    }

    #[test]
    fn a_library_with_no_designs_is_empty_whatever_the_filters() {
        assert_eq!(build(&[], &[], &Filters::default()).empty, Empty::Library);
        assert_eq!(build(&[], &[folder("f1", "A")], &query("x")).empty, Empty::Library);
    }

    #[test]
    fn a_view_with_cards_is_not_empty() {
        assert_eq!(build(&[design("1", None, None, "a", 1)], &[], &Filters::default()).empty, Empty::None);
    }

    #[test]
    fn an_empty_folder_asks_to_show_all_designs() {
        let designs = [design("1", Some("p1"), None, "a", 1)];
        let folders = [folder("f1", "Empty")];
        let view = build(&designs, &folders, &Filters { scope: Scope::Folder("f1".into()), ..Filters::default() });
        assert_eq!(view.empty, Empty::Folder);
        let unfiled = build(&[design("1", None, Some("f1"), "a", 1)], &folders, &Filters { scope: Scope::Unfiled, ..Filters::default() });
        assert_eq!(unfiled.empty, Empty::Folder);
    }

    #[test]
    fn a_search_with_no_match_asks_to_clear_the_search() {
        let view = build(&[design("1", Some("p1"), None, "a", 1)], &[], &query("zzz"));
        assert_eq!(view.empty, Empty::Query);
    }

    #[test]
    fn a_project_filter_with_no_match_asks_to_clear_the_project_filter() {
        let filters = Filters { projects: projects(&["p2"]), ..Filters::default() };
        assert_eq!(build(&[design("1", Some("p1"), None, "a", 1)], &[], &filters).empty, Empty::Projects);
    }

    #[test]
    fn a_search_is_blamed_only_when_clearing_it_would_bring_designs_back() {
        let designs = [design("1", Some("p1"), None, "a", 1)];
        let filters = Filters { projects: projects(&["p2"]), query: "zzz".into(), ..Filters::default() };
        assert_eq!(build(&designs, &[], &filters).empty, Empty::Projects);
    }

    #[test]
    fn a_folder_with_designs_only_of_other_projects_asks_to_clear_the_project_filter() {
        let designs = [design("1", Some("p1"), Some("f1"), "a", 1)];
        let filters = Filters { projects: projects(&["p2"]), scope: Scope::Folder("f1".into()), ..Filters::default() };
        assert_eq!(build(&designs, &[folder("f1", "A")], &filters).empty, Empty::Projects);
    }

    #[test]
    fn an_empty_folder_stays_a_folder_problem_under_a_project_filter() {
        let designs = [design("1", Some("p1"), None, "a", 1)];
        let filters = Filters { projects: projects(&["p1"]), scope: Scope::Folder("f1".into()), ..Filters::default() };
        assert_eq!(build(&designs, &[folder("f1", "Empty")], &filters).empty, Empty::Folder);
    }

    #[test]
    fn project_counts_cover_every_folder_and_skip_removed_projects() {
        let designs = [
            design("1", Some("p1"), Some("f1"), "a", 1),
            design("2", Some("p1"), None, "b", 1),
            design("3", Some("p2"), Some("f2"), "c", 1),
            design("4", None, None, "d", 1),
        ];
        let counts = project_counts(&designs);
        assert_eq!((counts["p1"], counts["p2"], counts.len()), (2, 1, 2));
    }

    #[test]
    fn toggling_picks_then_unpicks_and_anchors_on_the_last_click() {
        let mut picks = Picks::default();
        picks.toggle("a");
        picks.toggle("b");
        assert!(picks.contains("a") && picks.contains("b"));
        picks.toggle("a");
        assert!(!picks.contains("a") && picks.contains("b"));
        picks.range_to(&["a", "b", "c", "d"], "d");
        assert_eq!(picks.targets(&["a", "b", "c", "d"]), ["a", "b", "c", "d"]);
    }

    #[test]
    fn a_shift_range_follows_the_order_shown_not_the_order_of_the_ids() {
        let shown = ["z", "m", "a", "k", "b"];
        let mut picks = Picks::default();
        picks.toggle("m");
        picks.range_to(&shown, "k");
        assert_eq!(picks.targets(&shown), ["m", "a", "k"]);
    }

    #[test]
    fn a_shift_range_runs_backwards_from_the_anchor() {
        let shown = ["a", "b", "c", "d"];
        let mut picks = Picks::default();
        picks.toggle("d");
        picks.range_to(&shown, "b");
        assert_eq!(picks.targets(&shown), ["b", "c", "d"]);
    }

    #[test]
    fn a_shift_range_adds_to_what_was_picked_and_keeps_its_anchor() {
        let shown = ["a", "b", "c", "d", "e"];
        let mut picks = Picks::default();
        picks.toggle("e");
        picks.toggle("b");
        picks.range_to(&shown, "d");
        assert_eq!(picks.targets(&shown), ["b", "c", "d", "e"]);
        picks.range_to(&shown, "a");
        assert_eq!(picks.targets(&shown), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn a_shift_click_with_no_anchor_picks_only_the_clicked_design_and_anchors_there() {
        let shown = ["a", "b", "c", "d"];
        let mut picks = Picks::default();
        picks.range_to(&shown, "b");
        assert_eq!(picks.targets(&shown), ["b"]);
        picks.range_to(&shown, "d");
        assert_eq!(picks.targets(&shown), ["b", "c", "d"]);
    }

    #[test]
    fn a_shift_click_whose_anchor_left_the_view_anchors_on_the_clicked_design() {
        let mut picks = Picks::default();
        picks.toggle("gone");
        picks.range_to(&["a", "b", "c"], "b");
        assert_eq!(picks.targets(&["a", "b", "c"]), ["b"]);
        picks.range_to(&["a", "b", "c"], "c");
        assert_eq!(picks.targets(&["a", "b", "c"]), ["b", "c"]);
    }

    #[test]
    fn a_shift_click_on_a_design_not_shown_changes_nothing() {
        let mut picks = Picks::default();
        picks.toggle("a");
        let before = picks.clone();
        picks.range_to(&["a", "b"], "nope");
        assert_eq!(picks, before);
    }

    #[test]
    fn keep_forgets_picks_and_an_anchor_that_are_no_longer_shown() {
        let mut picks = Picks::default();
        picks.toggle("a");
        picks.toggle("b");
        picks.keep(&["a", "c"]);
        assert_eq!(picks.targets(&["a", "b", "c"]), ["a"]);
        picks.range_to(&["a", "b", "c"], "c");
        assert_eq!(picks.targets(&["a", "b", "c"]), ["a", "c"]);
    }

    #[test]
    fn a_sort_change_keeps_every_pick_and_the_anchor() {
        let mut picks = Picks::default();
        picks.toggle("a");
        picks.toggle("c");
        let before = picks.clone();
        picks.keep(&["c", "b", "a"]);
        assert_eq!(picks, before);
        picks.range_to(&["c", "b", "a"], "a");
        assert_eq!(picks.targets(&["c", "b", "a"]), ["c", "b", "a"]);
    }

    #[test]
    fn targets_leave_out_hidden_picks_and_follow_the_order_shown() {
        let mut picks = Picks::default();
        for id in ["a", "b", "c"] {
            picks.toggle(id);
        }
        assert_eq!(picks.targets(&["c", "x", "a"]), ["c", "a"]);
        assert!(picks.targets(&[]).is_empty());
    }

    #[test]
    fn clear_forgets_picks_and_anchor() {
        let mut picks = Picks::default();
        picks.toggle("a");
        picks.clear();
        assert!(picks.picked.is_empty());
        picks.range_to(&["a", "b"], "b");
        assert_eq!(picks.targets(&["a", "b"]), ["b"]);
    }

    #[test]
    fn dragging_a_picked_design_moves_every_visible_pick_in_order() {
        let shown = ["a", "b", "c", "d"];
        let mut picks = Picks::default();
        for id in ["d", "a", "hidden"] {
            picks.toggle(id);
        }
        assert_eq!(picks.drag_set(&shown, "d"), ["a", "d"]);
    }

    #[test]
    fn dragging_an_unpicked_design_moves_only_that_one() {
        let shown = ["a", "b", "c"];
        let mut picks = Picks::default();
        picks.toggle("a");
        assert_eq!(picks.drag_set(&shown, "c"), ["c"]);
        assert!(picks.drag_set(&shown, "hidden").is_empty());
    }

    #[test]
    fn move_targets_leave_out_a_folder_every_moved_design_is_in() {
        let folders = [folder("f1", "A"), folder("f2", "B")];
        let a = design("1", None, Some("f1"), "a", 1);
        let b = design("2", None, Some("f1"), "b", 1);
        let c = design("3", None, Some("f2"), "c", 1);
        let same: Vec<_> = move_targets(&[&a, &b], &folders).folders.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(same, ["f2"]);
        let mixed: Vec<_> = move_targets(&[&a, &c], &folders).folders.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(mixed, ["f1", "f2"]);
    }

    #[test]
    fn move_targets_offer_unfiled_when_any_moved_design_is_in_a_folder() {
        let folders = [folder("f1", "A")];
        let filed = design("1", None, Some("f1"), "a", 1);
        let loose = design("2", None, None, "b", 1);
        assert!(move_targets(&[&filed, &loose], &folders).unfiled);
        assert!(!move_targets(&[&loose], &folders).unfiled);
    }

    #[test]
    fn move_targets_offer_nothing_when_nothing_is_moved() {
        let folders = [folder("f1", "A")];
        let targets = move_targets(&[], &folders);
        assert_eq!((targets.folders.len(), targets.unfiled), (0, false));
    }

    #[test]
    fn moving_to_where_every_design_already_is_changes_nothing() {
        let a = design("1", None, Some("f1"), "a", 1);
        let b = design("2", None, Some("f1"), "b", 1);
        let loose = design("3", None, None, "c", 1);
        assert!(moving_is_noop(&[&a, &b], Some("f1")));
        assert!(!moving_is_noop(&[&a, &b], Some("f2")));
        assert!(!moving_is_noop(&[&a, &loose], Some("f1")));
        assert!(moving_is_noop(&[&loose], None));
        assert!(!moving_is_noop(&[&a], None));
    }

    #[test]
    fn deleting_a_folder_counts_the_members_a_filter_hides() {
        let designs = [
            design("1", Some("p1"), Some("f1"), "a", 3),
            design("2", Some("p2"), Some("f1"), "b", 2),
            design("3", Some("p2"), Some("f1"), "c", 1),
            design("4", Some("p1"), Some("f2"), "d", 1),
        ];
        let folders = [folder("f1", "A"), folder("f2", "B")];
        let filters = Filters { projects: projects(&["p1"]), scope: Scope::Folder("f1".into()), ..Filters::default() };
        let view = build(&designs, &folders, &filters);
        assert_eq!(view.cards.len(), 1);
        assert_eq!(view.tiles[0].designs, 1);
        assert_eq!(delete_facts(&designs, "f1"), 3);
        assert_eq!(delete_facts(&designs, "missing"), 0);
    }

    #[test]
    fn renaming_a_folder_does_not_clash_with_its_own_name_but_does_with_others() {
        let folders = [folder("f1", "Work"), folder("f2", "Home")];
        assert_eq!(name_problem("work", &folders, Some("f1")), None);
        assert_eq!(name_problem("HOME", &folders, Some("f1")), Some("A folder with that name already exists."));
        assert_eq!(name_problem("work", &folders, None), Some("A folder with that name already exists."));
        assert_eq!(name_problem("Unfiled", &folders, Some("f1")), Some("Unfiled is reserved for designs in no folder."));
    }
}
