use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use crate::sidebar::aside::{
    Body, Bucket, GroupBody, GroupFrame, PinnedFrame, PinnedItem, ProjectFrame, RowMark, SectionsFrame, SidebarEvent, Tail, TreeFrame,
};
use crate::sidebar::filter::FIELD_H;
use crate::sidebar::fold::Fold;
use crate::sidebar::header::{HeaderFrame, ProjectsHeader};
use crate::sidebar::rename::rename_field;
use crate::sidebar::{ProjectRow, Sidebar, rolled, tree_label, tree_place};
use crate::status::{Card, Status};
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use std::time::Instant;
use store::sections::{GroupBy, Lane, Pin, Sort};

#[derive(Default)]
pub(crate) struct Organize {
    pub(crate) rename: Option<GroupRename>,
}

pub(crate) struct GroupRename {
    pub(crate) group: u32,
    pub(crate) input: Entity<InputState>,
    _sub: Subscription,
}

/// A section header's row, as tall as the filter's field so opening that doesn't push the list down.
pub(super) fn section_head() -> Div {
    div().pt(px(10.)).pb(px(4.)).pr(px(10.)).h(px(10. + FIELD_H + 4.)).flex().flex_none().items_center().gap(px(2.))
}

/// Where a project row sits, and so what dropping a project on it does.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Section {
    Pinned,
    Group(u32),
    Other,
}

/// What a project block lists: `only` holds the tree keys the filter lets through, `None` unfiltered.
pub(crate) struct Block {
    pub(crate) ix: usize,
    pub(crate) project: String,
    pub(crate) only: Option<Vec<String>>,
    /// The project's own name matches the filter.
    pub(crate) named: bool,
}

pub(crate) enum Item {
    Project(Block),
    Tree { project: String, key: String },
}

/// The sidebar's projects, sectioned.
pub(crate) struct Listed {
    pub(crate) pinned: Vec<Item>,
    pub(crate) groups: Vec<(u32, Vec<Block>)>,
    pub(crate) other: Vec<Block>,
}

/// The kind of row a tree has under its project.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// The project's own Local, keyed by its main worktree's path; listed only while it has a terminal or tab open.
    Own,
    Local,
    Worktree,
}

/// A tree row under a project: its key, label and hover tip.
pub(crate) struct TreeRow {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) tip: String,
    pub(crate) kind: Kind,
    /// Its place among its project's rows.
    pub(crate) ix: usize,
}

pub(super) fn matches(text: &str, query: &str) -> bool {
    text.to_lowercase().contains(query)
}

/// The keys of `trees` (key, label) a project named `name` lists under `query`: all when the name matches, else those whose label does; `None` when nothing matches.
fn shown(query: &str, name: &str, trees: &[(String, String)]) -> Option<Vec<String>> {
    let all = query.is_empty() || matches(name, query);
    let keys: Vec<String> = trees.iter().filter(|(_, label)| all || matches(label, query)).map(|(k, _)| k.clone()).collect();
    (all || !keys.is_empty()).then_some(keys)
}

/// `recent` is an item's last activity.
fn sort_listed<T>(items: &mut [T], sort: Sort, name: impl Fn(&T) -> String, recent: impl Fn(&T) -> i64) {
    match sort {
        Sort::Manual => {}
        Sort::Name => items.sort_by_cached_key(|p| name(p).to_lowercase()),
        Sort::Recent => items.sort_by_cached_key(|p| std::cmp::Reverse(recent(p))),
    }
}

/// The status a session row is listed under when the sidebar groups by status.
pub(super) fn lane_of(state: Option<ui::State>, mark: &RowMark) -> Lane {
    match (mark, state) {
        (RowMark::Failed, _) | (_, Some(ui::State::Failed)) => Lane::Failed,
        (RowMark::Setting, _) | (_, Some(ui::State::Working | ui::State::Sent | ui::State::Moving)) => Lane::Working,
        (_, Some(ui::State::NeedsYou)) => Lane::NeedsYou,
        _ => Lane::Idle,
    }
}

pub(crate) fn lane_name(lane: Lane) -> &'static str {
    match lane {
        Lane::Working => "Working",
        Lane::NeedsYou => "Needs you",
        Lane::Failed => "Failed",
        Lane::Idle => "Idle",
    }
}

/// `rows` split by lane, in lane order, keeping their order within each; empty lanes are left out.
pub(super) fn by_lane<T>(rows: Vec<T>, lane: impl Fn(&T) -> Lane) -> Vec<(Lane, Vec<T>)> {
    let mut lanes: Vec<(Lane, Vec<T>)> = Vec::new();
    for row in rows {
        let l = lane(&row);
        match lanes.iter_mut().find(|(at, _)| *at == l) {
            Some((_, rows)) => rows.push(row),
            None => lanes.push((l, vec![row])),
        }
    }
    lanes.sort_by_key(|(l, _)| *l);
    lanes
}

pub(crate) fn emoji_mark(e: String) -> Div {
    div().text_size(px(13.)).line_height(px(16.)).child(ui::emoji(&e, 18.))
}

impl Desktop {
    /// `p`'s trees, less those being deleted, plus those being made; `None` until git lists them.
    pub(super) fn trees_shown(&self, p: &str, cx: &App) -> Option<Vec<git::Worktree>> {
        let in_flight = &self.handoff.read(cx).in_flight;
        let staging = |w: &git::Worktree| {
            self.agents.moves.values().any(|m| {
                in_flight.contains(&m.request_id)
                    && (w.path.ends_with(&format!("/move-{}", m.request_id)) || !m.new_path.is_empty() && w.path.ends_with(&m.new_path))
            })
        };
        self.listed_trees(p).map(|w| self.removals.hide(self.creates.read(cx).trees(p, &w)).into_iter().filter(|w| !staging(w)).collect())
    }

    /// The rows under the checkout `p`: its own Local while in use, the Locals added to it, then its worktrees.
    pub(super) fn tree_rows(&self, p: &str, trees: &[git::Worktree], cx: &App) -> Vec<TreeRow> {
        if trees.is_empty() {
            return vec![];
        }
        let main = self.tree_of(p, cx).unwrap_or_else(|| p.to_string());
        let tip = trees.iter().find(|w| w.main).map(tree_place).unwrap_or_default();
        let mut rows = Vec::new();
        if self.in_use(&main, cx) {
            rows.push(TreeRow { label: self.local_name(&main), key: main, tip: tip.clone(), kind: Kind::Own, ix: 0 });
        }
        rows.extend(self.agents.locals_in(p).map(|l| TreeRow { key: l.id.clone(), label: self.local_name(&l.id), tip: tip.clone(), kind: Kind::Local, ix: 0 }));
        rows.extend(trees.iter().filter(|w| !w.main).map(|w| {
            let (label, tip) = tree_label(w, &self.agents);
            TreeRow { key: w.path.clone(), label, tip, kind: Kind::Worktree, ix: 0 }
        }));
        rows
    }

    fn shown_checkouts(&self, id: &str) -> impl Iterator<Item = &String> {
        self.aside.merges.checkouts(id).iter().filter(|c| self.aside.machines.shown().admits_key(c))
    }

    pub(super) fn project_rows(&self, id: &str, cx: &App) -> Vec<(String, TreeRow)> {
        let mut rows = Vec::new();
        for c in self.shown_checkouts(id) {
            let trees = self.trees_shown(c, cx).unwrap_or_default();
            rows.extend(self.tree_rows(c, &trees, cx).into_iter().map(|r| (c.clone(), r)));
        }
        let sections = &self.store.sections;
        let rows = sections.stand_in(sections.order_trees(id, rows, |(_, r)| r.key.as_str()), Vec::new(), |(_, r)| r.key.as_str());
        rows.into_iter().enumerate().map(|(ix, (c, r))| (c, TreeRow { ix, ..r })).collect()
    }

    fn merged_trees(&self, id: &str, cx: &App) -> Option<Vec<git::Worktree>> {
        self.shown_checkouts(id).filter_map(|c| self.trees_shown(c, cx)).reduce(|mut all, more| {
            all.extend(more);
            all
        })
    }

    pub(super) fn project_cards(&self, id: &str, cx: &App) -> Vec<Card> {
        self.shown_checkouts(id).flat_map(|c| self.cards(c, cx)).collect()
    }

    fn checkout_offline(&self, project: &str) -> bool {
        self.space_offline(&crate::spaces::space_of(project))
    }

    pub(super) fn tree_pinned(&self, p: &str, key: &str) -> bool {
        self.store.sections.is_pinned(&Pin::Tree { project: p.into(), tree: key.into() })
    }

    pub(super) fn listed(&self, query: &str, cx: &App) -> Listed {
        let filter = self.aside.machines.shown();
        let mut projects: Vec<String> =
            self.aside.merges.projects().iter().filter(|m| m.checkouts.iter().any(|c| filter.admits_key(c))).map(|m| m.id.clone()).collect();
        let sections = &self.store.sections;
        sort_listed(&mut projects, sections.sort, |p| self.repo_name(p), |p| self.project_cards(p, cx).iter().map(|c| c.at).max().unwrap_or(0));
        let arranged = self.aside.merges.arrange(sections, &projects, |p| self.store.projects.iter().any(|k| k == p));
        let block = |ix: usize| {
            let p = &projects[ix];
            let only = if query.is_empty() {
                None
            } else {
                let trees: Vec<(String, String)> =
                    self.project_rows(p, cx).into_iter().filter(|(c, r)| !self.tree_pinned(c, &r.key)).map(|(_, r)| (r.key, r.label)).collect();
                Some(shown(query, &self.repo_name(p), &trees)?)
            };
            Some(Block { ix, project: p.clone(), only, named: !query.is_empty() && matches(&self.repo_name(p), query) })
        };
        let pinned = arranged
            .pinned
            .iter()
            .filter_map(|pin| match pin {
                Pin::Project(p) => block(projects.iter().position(|x| x == p)?).map(Item::Project),
                Pin::Tree { project, tree } => {
                    if !filter.admits_key(project) {
                        return None;
                    }
                    // Kept shut until its project's trees are listed, so it springs open then.
                    let Some(trees) = self.trees_shown(project, cx) else {
                        return query.is_empty().then(|| Item::Tree { project: project.clone(), key: tree.clone() });
                    };
                    let row = self.tree_rows(project, &trees, cx).into_iter().find(|r| &r.key == tree)?;
                    let shows = query.is_empty() || matches(&self.repo_name(project), query) || matches(&row.label, query);
                    shows.then(|| Item::Tree { project: project.clone(), key: row.key })
                }
            })
            .collect();
        let groups = arranged.groups.into_iter().map(|(id, ixs)| (id, ixs.into_iter().filter_map(block).collect())).collect();
        Listed { pinned, groups, other: arranged.other.into_iter().filter_map(block).collect() }
    }

    pub(super) fn projects_header(&self, cx: &mut Context<Self>) -> Entity<ProjectsHeader> {
        let sections = &self.store.sections;
        let frame = HeaderFrame { sort: sections.sort, group_by: sections.group_by, host: self.space_host_name(&self.filtered_machine()) };
        let header = self.sidebar.read(cx).header.clone();
        header.update(cx, |h, cx| h.set(frame, cx));
        header
    }

    /// Adds a group, holding `project` if given, and names it in place.
    pub(super) fn new_group(&mut self, project: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let sections = &mut self.store.sections;
        let id = sections.add_group("New group");
        if let Some(p) = project {
            sections.set_group(&p, Some(id));
        }
        self.store.save();
        self.start_group_rename(id, window, cx);
    }

    pub(super) fn start_group_rename(&mut self, group: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.store.sections.group(group).map(|g| g.name.clone()) else { return };
        self.row_menu = None;
        self.sidebar.update(cx, |s, cx| s.begin_group_rename(group, name, window, cx));
        cx.notify();
    }

    /// Moves the dragged project `path` into `to`.
    pub(super) fn drop_into(&mut self, path: &str, to: Section) {
        let sections = &mut self.store.sections;
        match to {
            Section::Pinned => sections.pin(Pin::Project(path.to_string())),
            Section::Group(g) => sections.set_group(path, Some(g)),
            Section::Other => sections.set_group(path, None),
        }
        self.store.save();
    }

    /// The session rows `listed` shows, out of their projects, as (checkout, row), sorted as the sidebar sorts.
    pub(super) fn session_rows(&self, listed: &Listed, cx: &App) -> Vec<(String, TreeRow)> {
        let block = |b: &Block| {
            self.project_rows(&b.project, cx)
                .into_iter()
                .filter(|(c, r)| b.only.as_ref().is_none_or(|o| o.contains(&r.key)) && !self.tree_pinned(c, &r.key))
                .collect::<Vec<_>>()
        };
        let pinned = listed.pinned.iter().flat_map(|item| match item {
            Item::Project(b) => block(b),
            Item::Tree { project, key } => {
                let trees = self.trees_shown(project, cx).unwrap_or_default();
                self.tree_rows(project, &trees, cx).into_iter().filter(|r| &r.key == key).map(|r| (project.clone(), r)).collect::<Vec<_>>()
            }
        });
        let blocks = listed.groups.iter().flat_map(|(_, bs)| bs.iter()).chain(listed.other.iter()).flat_map(block);
        let mut rows: Vec<(String, TreeRow)> = pinned.chain(blocks).collect();
        sort_listed(
            &mut rows,
            self.store.sections.sort,
            // A checkout's own row shows its repository's name, so it sorts by that.
            |(c, r)| if r.kind == Kind::Own { self.repo_name(c) } else { r.label.clone() },
            |(c, r)| self.tree_cards(c, &r.key, cx).iter().map(|c| c.at).max().unwrap_or(0),
        );
        rows
    }

    /// A row for each of the sidebar's sessions, each naming its project.
    pub(super) fn session_frames(&self, listed: &Listed, cx: &App) -> Vec<TreeFrame> {
        let setups = self.creates.read(cx).setups(&self.terminals.read(cx).setups);
        self.session_rows(listed, cx)
            .iter()
            .map(|(c, row)| {
                let current = self.place(cx).filter(|_| self.screen == Screen::Sessions && self.project.as_deref() == Some(c.as_str()));
                self.tree_frame(c, row, current.as_deref(), &setups, Some(self.repo_name(c)), cx)
            })
            .collect()
    }

    /// The sidebar's sessions, flat or by status.
    fn sessions_frame(&self, listed: &Listed, query: &str, cx: &App) -> Body {
        let frames = self.session_frames(listed, cx);
        let empty = frames.is_empty().then(|| match query.is_empty() {
            true => "No sessions yet.".to_string(),
            false => format!("No sessions match “{}”.", self.sidebar.read(cx).header.read(cx).filter.input.read(cx).value().trim()),
        });
        let closing = &self.sidebar.read(cx).closing;
        let buckets = match self.store.sections.group_by {
            GroupBy::Status => by_lane(frames, |f| lane_of(f.state, &f.mark))
                .into_iter()
                .map(|(lane, rows)| {
                    let open = !query.is_empty() || !self.store.sections.lane_folded(lane);
                    let rows = if closing.drawn(&Fold::Lane(lane), open) { rows } else { vec![] };
                    Bucket { lane: Some(lane), open, rows }
                })
                .collect(),
            _ if frames.is_empty() => vec![],
            _ => vec![Bucket { lane: None, open: true, rows: frames }],
        };
        Body::Sessions { buckets, empty }
    }

    pub(super) fn body_frame(&self, query: &str, cx: &mut Context<Self>) -> Body {
        let filtering = !query.is_empty();
        let listed = self.listed(query, cx);
        let sections = &self.store.sections;
        let nothing = listed.pinned.is_empty() && listed.other.is_empty() && listed.groups.iter().all(|(_, blocks)| blocks.is_empty());
        if !filtering && nothing {
            return Body::Empty(self.space_name(&self.filtered_machine()));
        }
        if sections.group_by != GroupBy::Project {
            return self.sessions_frame(&listed, query, cx);
        }
        let pinned_open = filtering || !sections.pins_folded;
        let pinned = (!listed.pinned.is_empty()).then(|| {
            let items = if self.sidebar.read(cx).closing.drawn(&Fold::Pinned, pinned_open) {
                listed
                    .pinned
                    .iter()
                    .map(|item| match item {
                        Item::Project(b) => PinnedItem::Project(self.project_frame(b.ix, &b.project, b.only.as_deref(), Section::Pinned, cx)),
                        Item::Tree { project, key } => PinnedItem::Tree { key: key.clone(), row: self.pinned_tree_frame(project, key, cx).map(Box::new) },
                    })
                    .collect()
            } else {
                vec![]
            };
            PinnedFrame { open: pinned_open, items }
        });
        let mut groups = Vec::new();
        for (id, blocks) in &listed.groups {
            let Some(group) = sections.group(*id) else { continue };
            if filtering && blocks.is_empty() {
                continue;
            }
            let open = filtering || !group.folded;
            let body = match (self.sidebar.read(cx).closing.drawn(&Fold::Group(*id), open), blocks.is_empty()) {
                (false, _) => GroupBody::Hidden,
                (true, true) => GroupBody::Hint,
                (true, false) => {
                    GroupBody::Blocks(blocks.iter().map(|b| self.project_frame(b.ix, &b.project, b.only.as_deref(), Section::Group(*id), cx)).collect())
                }
            };
            groups.push(GroupFrame { id: *id, name: group.name.clone(), icon: group.icon.clone(), open, body });
        }
        let above = pinned.is_some() || !groups.is_empty();
        let tail = if filtering && listed.other.is_empty() {
            if above { Tail::None } else { Tail::NoMatch(self.sidebar.read(cx).header.read(cx).filter.input.read(cx).value().trim().to_string()) }
        } else {
            let headed = above || !listed.groups.is_empty();
            let open = !headed || filtering || listed.other.is_empty() || !sections.other_folded;
            let blocks = match self.sidebar.read(cx).closing.drawn(&Fold::Other, open) {
                true => listed.other.iter().map(|b| self.project_frame(b.ix, &b.project, b.only.as_deref(), Section::Other, cx)).collect(),
                false => vec![],
            };
            Tail::Other { blocks, headed, open }
        };
        Body::Sections(SectionsFrame { pinned_open, pinned, groups, tail })
    }

    /// A pinned tree's row, naming its project; `None` once the tree is gone.
    fn pinned_tree_frame(&self, p: &str, key: &str, cx: &App) -> Option<TreeFrame> {
        let trees = self.trees_shown(p, cx)?;
        let row = self.tree_rows(p, &trees, cx).into_iter().find(|r| r.key == key)?;
        let current = self.place(cx).filter(|_| self.screen == Screen::Sessions && self.project.as_deref() == Some(p));
        Some(self.tree_frame(p, &row, current.as_deref(), &self.creates.read(cx).setups(&self.terminals.read(cx).setups), Some(self.repo_name(p)), cx))
    }

    pub(crate) fn row_keys(&self, p: &str, cx: &App) -> Vec<String> {
        let id = self.aside.merges.id_of(p);
        self.project_rows(id, cx).into_iter().filter(|(c, r)| !self.tree_pinned(c, &r.key)).map(|(_, r)| r.key).collect()
    }

    /// `only` holds the trees the filter lets through, unfolding it; `section` is where it sits, so where a project dropped on it goes.
    fn project_frame(&self, ix: usize, p: &str, only: Option<&[String]>, section: Section, cx: &App) -> ProjectFrame {
        let current = self.place(cx).filter(|_| self.screen == Screen::Sessions && self.project.as_deref().is_some_and(|c| self.aside.merges.id_of(c) == p));
        let trees = self.merged_trees(p, cx);
        let setups = self.creates.read(cx).setups(&self.terminals.read(cx).setups);
        let fold = ProjectRow::new(trees.as_deref(), only.is_none() && self.store.collapsed.contains(p), &setups);
        let selected = fold.selected(current.as_deref());
        let ProjectRow { git, open, setting_up } = fold;
        let lead = if open { None } else { rolled(&self.calm_cards(p, cx)).filter(|_| !setting_up) };
        let name = self.repo_name(p);
        let offline = self.shown_checkouts(p).all(|c| self.checkout_offline(c));
        let rows = if self.sidebar.read(cx).closing.drawn(&Fold::Project(p.to_string()), open) {
            self.project_rows(p, cx)
                .iter()
                .filter(|(c, r)| only.is_none_or(|o| o.contains(&r.key)) && !self.tree_pinned(c, &r.key))
                .map(|(c, row)| self.tree_frame(c, row, current.as_deref(), &setups, None, cx))
                .collect()
        } else {
            vec![]
        };
        ProjectFrame {
            ix,
            path: p.to_string(),
            mark: self.project_mark(p, ui::mark_letter(&name)),
            name,
            git,
            open,
            setting_up,
            selected,
            rolled: lead,
            offline,
            lit: self.sidebar.read(cx).lit(cx, p, None),
            flashed: self.aside.flashed.lit(p, Instant::now()),
            section,
            manual: self.store.sections.sort == Sort::Manual,
            rows,
        }
    }

    fn calm_cards(&self, p: &str, cx: &App) -> Vec<Card> {
        self.shown_checkouts(p)
            .flat_map(|c| {
                let offline = self.checkout_offline(c);
                self.cards(c, cx).into_iter().filter(move |card| !(offline && card.status == Status::Working))
            })
            .collect()
    }
}

impl Sidebar {
    pub(crate) fn begin_group_rename(&mut self, group: u32, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let (input, sub) = rename_field(name, window, cx, Self::finish_group_rename);
        self.organize.rename = Some(GroupRename { group, input, _sub: sub });
        cx.notify();
    }

    fn finish_group_rename(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = self.organize.rename.take() {
            let name = r.input.read(cx).value().to_string();
            cx.emit(SidebarEvent::GroupRenamed { group: r.group, name });
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{by_lane, lane_of, shown, sort_listed};
    use crate::sidebar::aside::RowMark;
    use store::sections::{Lane, Sort};

    fn trees() -> Vec<(String, String)> {
        [("/p", "Local"), ("/wt/a", "fix-login"), ("/wt/b", "feat-search")].map(|(k, l)| (k.to_string(), l.to_string())).to_vec()
    }

    #[test]
    fn a_matching_project_lists_all_its_trees_and_otherwise_only_the_matching_ones() {
        assert_eq!(shown("pock", "coding-pocket", &trees()), Some(vec!["/p".into(), "/wt/a".into(), "/wt/b".into()]));
        assert_eq!(shown("login", "coding-pocket", &trees()), Some(vec!["/wt/a".into()]));
        assert_eq!(shown("nothing", "coding-pocket", &trees()), None);
    }

    #[test]
    fn a_project_without_trees_shows_when_its_name_matches() {
        assert_eq!(shown("pock", "coding-pocket", &[]), Some(vec![]));
        assert_eq!(shown("x", "coding-pocket", &[]), None);
    }

    #[test]
    fn sorting_by_name_ignores_case_and_by_recent_puts_the_latest_first() {
        let mut ps = vec!["/b".to_string(), "/a".into(), "/c".into()];
        let name = |p: &String| match p.as_str() {
            "/a" => "beta".to_string(),
            "/b" => "Alpha".into(),
            _ => "gamma".into(),
        };
        sort_listed(&mut ps, Sort::Name, name, |_| 0);
        assert_eq!(ps, ["/b", "/a", "/c"]);
        sort_listed(&mut ps, Sort::Recent, name, |p| if p == "/c" { 9 } else { 1 });
        assert_eq!(ps, ["/c", "/b", "/a"]);
        sort_listed(&mut ps, Sort::Manual, name, |_| 0);
        assert_eq!(ps, ["/c", "/b", "/a"]);
    }

    #[test]
    fn a_session_is_listed_under_its_status_and_everything_finished_or_unstarted_counts_as_idle() {
        let lane = |state, mark| lane_of(state, &mark);
        assert_eq!(lane(Some(ui::State::Working), RowMark::Status), Lane::Working);
        assert_eq!(lane(Some(ui::State::Sent), RowMark::Status), Lane::Working);
        assert_eq!(lane(None, RowMark::Setting), Lane::Working);
        assert_eq!(lane(Some(ui::State::NeedsYou), RowMark::Status), Lane::NeedsYou);
        assert_eq!(lane(Some(ui::State::Failed), RowMark::Status), Lane::Failed);
        assert_eq!(lane(None, RowMark::Failed), Lane::Failed);
        assert_eq!(lane(Some(ui::State::Done(0, 0)), RowMark::Status), Lane::Idle);
        assert_eq!(lane(Some(ui::State::Idle(0, 0)), RowMark::Status), Lane::Idle);
        assert_eq!(lane(None, RowMark::Status), Lane::Idle);
    }

    #[test]
    fn lanes_come_in_status_order_keep_their_rows_order_and_drop_when_empty() {
        let rows = vec![("a", Lane::Idle), ("b", Lane::Working), ("c", Lane::Idle), ("d", Lane::NeedsYou)];
        let lanes: Vec<(Lane, Vec<&str>)> = by_lane(rows, |r| r.1).into_iter().map(|(l, rs)| (l, rs.into_iter().map(|r| r.0).collect())).collect();
        assert_eq!(lanes, [(Lane::Working, vec!["b"]), (Lane::NeedsYou, vec!["d"]), (Lane::Idle, vec!["a", "c"])]);
    }
}
