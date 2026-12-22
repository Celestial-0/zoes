use crate::desktop::Desktop;
use crate::desktop::chrome::{Confirm, Screen};
use crate::explorer::preview;
use crate::fs::fs_for;
use crate::git_ui::diff;
use crate::git_ui::diff::detail::{CHANGES_PREVIEW, FILES_PREVIEW};
use crate::status::{self, Card};
use crate::terminals::sessions::Session;
use crate::util;
use agents::Summary;
use agents::locals::is_local;
use git::Repo;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};
use store::prefs::sidebar::SessionSort;
use theme::*;
use workspace::tree::PaneId;
use workspace::{Panel, Workspace};

/// A terminal, the tree it is placed in if any, and whether it is hidden: a delegated session's or a sign-in's.
type Placed = (String, Option<String>, bool);

fn hidden_terminals<'a>(list: &'a [Summary], sessions: &'a [Session]) -> HashSet<&'a str> {
    let mut hidden = status::hidden_terminals(list);
    hidden.extend(sessions.iter().filter(|s| s.info.signin).map(|s| s.info.id.as_str()));
    hidden
}

/// Home chats can arrive in the bot roster before their agent summaries.
fn bot_terminals<'a>(list: &'a [Summary], bots: &'a [agents::bots::BotInfo]) -> HashSet<&'a str> {
    let tagged = list.iter().filter(|a| a.bot.is_some()).map(|a| a.terminal_id.as_str());
    tagged.chain(bots.iter().map(|b| b.terminal_id.as_str())).filter(|id| !id.is_empty()).collect()
}

/// The terminals `tree` holds, and those it doesn't: a delegated session is held by no tree, so it never gets a tab there.
fn held(tree: &str, terminals: &[Placed]) -> (Vec<String>, Vec<String>) {
    let mut split = (Vec::new(), Vec::new());
    for (id, place, hidden) in terminals {
        match place {
            Some(t) if t == tree && !hidden => split.0.push(id.clone()),
            Some(_) => split.1.push(id.clone()),
            None if *hidden => split.1.push(id.clone()),
            None => {}
        }
    }
    split
}

/// The worktrees a pocketd listed for a project's sidebar, as git's.
fn listed(trees: &[agents::worktrees::Tree]) -> Vec<git::Worktree> {
    let created = |ms: u64| UNIX_EPOCH + Duration::from_millis(ms);
    trees
        .iter()
        .map(|t| git::Worktree { path: t.path.clone(), branch: t.branch.clone(), main: t.is_main, made: false, created: t.created_at.map(created) })
        .collect()
}

/// Whether the user can delete `tree`. A project's main worktree never can be, though a thread's (`scratch`) can. One `forgotten` has no row to delete it from.
fn removable<'a>(tree: &str, scratch: bool, forgotten: bool, mut listed: impl Iterator<Item = &'a agents::worktrees::Tree>) -> bool {
    !forgotten && (scratch || is_local(tree) || listed.any(|t| t.path == tree && !t.is_main))
}

/// Every project, and each one's sessions as cards, worked out once while the sidebar draws.
pub(crate) struct Placement {
    projects: Vec<String>,
    cards: HashMap<String, Vec<Card>>,
    /// Where each folder a row asked about sits, as every row asks again for each card in its project.
    trees: RefCell<HashMap<String, Option<String>>>,
}

/// Each project's cards, sorted as one project's are.
fn by_project<'a>(placed: impl Iterator<Item = (&'a String, Card)>, by: SessionSort) -> HashMap<String, Vec<Card>> {
    let mut cards: HashMap<String, Vec<Card>> = HashMap::new();
    for (p, card) in placed {
        cards.entry(p.clone()).or_default().push(card);
    }
    for list in cards.values_mut() {
        status::sort(list, by);
    }
    cards
}

impl Desktop {
    pub fn projects(&self, cx: &App) -> Vec<String> {
        if let Some(placed) = self.sidebar.read(cx).placement.borrow().as_ref() {
            return placed.projects.clone();
        }
        self.project_roots(cx, &HashSet::new())
    }

    fn project_roots(&self, cx: &App, bots: &HashSet<&str>) -> Vec<String> {
        let placeable = self.git_refresh.done > 0 || project::all_listed(&self.store.projects, &self.worktrees, readable);
        let hidden = hidden_terminals(&self.agents.list, &self.terminals.read(cx).sessions.items);
        let sessions = if placeable { self.terminals.read(cx).sessions.items.as_slice() } else { &[] };
        let visible = sessions.iter().filter(|s| !hidden.contains(s.info.id.as_str()) && !bots.contains(s.info.id.as_str()));
        project::projects(&self.store.projects, visible.map(|s| s.info.cwd.as_str()), &self.worktrees)
    }

    fn placed_terminals(&self, cx: &App) -> Vec<Placed> {
        let hidden = hidden_terminals(&self.agents.list, &self.terminals.read(cx).sessions.items);
        self.terminals.read(cx).sessions.items.iter().map(|s| (s.info.id.clone(), self.place_of(&s.info, cx), hidden.contains(s.info.id.as_str()))).collect()
    }

    /// Lists each saved project's worktrees on its own, so the sidebar fills in as each lands instead of after the first `refresh_git`.
    pub(crate) fn list_worktrees(&mut self, cx: &mut Context<Self>) {
        for p in self.store.projects.iter().filter(|p| readable(p)).cloned() {
            let task = cx.background_executor().spawn({
                let p = p.clone();
                async move { git::worktrees(&hosts::runner_for(&p), &p) }
            });
            cx.spawn(async move |this, cx| {
                let trees = task.await;
                this.update(cx, |d, cx| {
                    // A finished refresh_git has listed them already.
                    if d.git_refresh.done == 0 {
                        d.worktrees.entry(p).or_insert(trees);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Lists the worktrees of each session's repo that no project holds yet, as one a handoff or a host's own desktop
    /// made, so its session shows in its project without waiting for `refresh_git` to read every tree.
    pub(crate) fn look_up_trees(&mut self, cx: &mut Context<Self>) {
        // Until every project is listed, each session would look unheld.
        if self.git_refresh.done == 0 && !project::all_listed(&self.store.projects, &self.worktrees, readable) {
            return;
        }
        let cwds: Vec<&str> = self.terminals.read(cx).sessions.items.iter().map(|s| s.info.cwd.as_str()).filter(|c| readable(c)).collect();
        for cwd in self.tree_lookups.ask(cwds, &self.store.projects, &self.worktrees) {
            let task = cx.background_executor().spawn(async move { git::worktrees(&hosts::runner_for(&cwd), &cwd) });
            cx.spawn(async move |this, cx| {
                let trees = task.await;
                this.update(cx, |d, cx| {
                    let Some(main) = trees.iter().find(|w| w.main).map(|w| w.path.clone()).filter(|m| d.store.projects.contains(m)) else { return };
                    d.tree_lookups.listed(&main, d.git_refresh.run);
                    d.worktrees.insert(main, trees);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    pub fn project_of<'a>(&self, cwd: &str, projects: &'a [String]) -> Option<&'a String> {
        project::project_of(cwd, projects, &self.worktrees)
    }

    /// The project `a` runs in: among `projects`, the one pocketd placed it in while its folder `cwd` is one of that
    /// project's, so its row shows it; else the one `cwd` is in.
    pub fn agent_project<'a>(&self, a: &agents::Summary, cwd: &str, projects: &'a [String]) -> Option<&'a String> {
        let host = hosts::session::untag(&a.id).0;
        let placed = Some(a.project_id.as_str()).filter(|id| !id.is_empty()).and_then(|id| self.store.project_with_id(host, id));
        let placed = placed.and_then(|p| projects.iter().find(|q| *q == p)).filter(|p| self.project_of(cwd, std::slice::from_ref(*p)).is_some());
        placed.or_else(|| self.project_of(cwd, projects))
    }

    /// The worktree holding `cwd`, from git: one an agent made places its sessions though the sidebar doesn't list it.
    pub fn worktree_of(&self, cwd: &str) -> Option<&git::Worktree> {
        project::worktree_of(cwd, &self.worktrees, |t| self.store.is_tracked(t))
    }

    /// The worktrees `p` lists on the sidebar; `None` until its pocketd has listed them.
    pub fn listed_trees(&self, p: &str) -> Option<Vec<git::Worktree>> {
        let mut trees = listed(self.agents.projects.get(p)?);
        trees.retain(|w| !self.store.forgotten.contains_key(&w.path));
        Some(trees)
    }

    pub(crate) fn untracked_trees(&self, p: &str) -> Vec<git::Worktree> {
        let (mut hidden, shown): (Vec<_>, Vec<_>) =
            self.worktrees.get(p).into_iter().flatten().cloned().partition(|w| self.store.forgotten.contains_key(&w.path));
        hidden.extend(project::untracked(&shown, |t| self.store.is_tracked(t)));
        hidden
    }

    pub(crate) fn import_worktrees(&mut self, p: &str, cx: &mut Context<Self>) {
        for w in self.untracked_trees(p) {
            self.store.track(&w.path);
        }
        self.store.collapsed.remove(p);
        self.save_soon(cx);
        cx.notify();
    }

    pub fn tree_of(&self, cwd: &str, cx: &App) -> Option<String> {
        let find = || project::tree_of(cwd, &self.worktrees, |t| self.store.is_tracked(t), || self.projects(cx));
        let sidebar = self.sidebar.read(cx);
        let placement = sidebar.placement.borrow();
        let Some(placed) = placement.as_ref() else { return find() };
        if let Some(tree) = placed.trees.borrow().get(cwd) {
            return tree.clone();
        }
        let tree = find();
        placed.trees.borrow_mut().insert(cwd.to_string(), tree.clone());
        tree
    }

    pub fn cards(&self, project: &str, cx: &App) -> Vec<Card> {
        if let Some(placed) = self.sidebar.read(cx).placement.borrow().as_ref() {
            return placed.cards.get(project).cloned().unwrap_or_default();
        }
        let projects = self.projects(cx);
        let mut out: Vec<Card> = self.placed_cards(&projects, &HashSet::new(), cx).filter(|(p, _)| *p == project).map(|(_, c)| c).collect();
        status::sort(&mut out, self.store.sidebar.sort);
        out
    }

    /// Each listed session's card, with the project it sits in.
    fn placed_cards<'a>(&'a self, projects: &'a [String], bots: &'a HashSet<&str>, cx: &'a App) -> impl Iterator<Item = (&'a String, Card)> + 'a {
        status::listed(&self.agents.list)
            .into_iter()
            .filter(|a| !self.agents.moves.values().any(|m| (m.state == "moved" && m.agent_id == a.id) || (m.moving() && m.new_agent_id == a.id)))
            .filter_map(|a| Some((a, self.terminals.read(cx).sessions.get(&a.terminal_id)?)))
            .filter_map(|(a, s)| {
                let p = self.agent_project(a, &s.info.cwd, projects)?;
                // A bot sharing a folder with a user session must not supply the thread's title or status.
                if bots.contains(a.terminal_id.as_str()) && (!self.store.projects.contains(p) || self.store.is_scratch(p)) {
                    return None;
                }
                Some((p, status::Card { local: s.info.local.clone(), ..status::card(a, &s.info.cwd) }))
            })
    }

    /// Runs `f` with `projects` and `cards` answered from one pass over the sessions. Every sidebar row asks for its
    /// project's cards, and placing each session again per row took most of a frame with 60 sessions.
    pub(crate) fn placed<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Context<Self>) -> R) -> R {
        let bots = bot_terminals(&self.agents.list, &self.agents.bots.bots);
        let projects = self.project_roots(cx, &bots);
        let cards = by_project(self.placed_cards(&projects, &bots, cx), self.store.sidebar.sort);
        self.sidebar.read(cx).placement.replace(Some(Placement { projects, cards, trees: RefCell::default() }));
        let out = f(cx);
        self.sidebar.read(cx).placement.take();
        out
    }

    /// The agent in `terminal`.
    pub fn summary(&self, terminal: &str) -> Option<&Summary> {
        self.agents.in_terminal(terminal)
    }

    /// The selected session: the agent in the focused pane.
    pub fn session(&self) -> Option<&str> {
        self.summary(self.terminal.focused.as_deref()?).map(|a| a.id.as_str())
    }

    pub fn cwd_of(&self, id: &str, cx: &App) -> Option<String> {
        self.agents.get(id).map(|a| a.cwd.clone()).or_else(|| self.terminals.read(cx).sessions.get(id).map(|s| s.info.cwd.clone()))
    }

    /// The tree on screen, by its worktree's path or its Local's id: the one picked, else the project's main worktree.
    pub fn place(&self, cx: &App) -> Option<String> {
        self.worktree.clone().or_else(|| self.tree_of(self.project.as_deref()?, cx))
    }

    pub fn cwd(&self, cx: &App) -> Option<String> {
        self.folder_of(&self.place(cx)?, cx)
    }

    /// A tree's folder; a Local's is its project's main worktree.
    pub(crate) fn folder_of(&self, key: &str, cx: &App) -> Option<String> {
        if !is_local(key) {
            return Some(key.to_string());
        }
        let project = self.agents.local(key).map(|l| l.project.clone()).or_else(|| self.project.clone())?;
        self.tree_of(&project, cx)
    }

    /// A tree's short name: the one it was given, else its folder's.
    pub(crate) fn place_name(&self, key: &str) -> String {
        self.agents.given_name(key).map_or_else(|| util::basename(key), str::to_string)
    }

    /// The tree a terminal belongs to: the Local it was opened in, else the worktree holding its folder.
    pub(crate) fn place_of(&self, info: &daemon::Info, cx: &App) -> Option<String> {
        if info.local.is_empty() { self.tree_of(&info.cwd, cx) } else { Some(info.local.clone()) }
    }

    pub fn repo(&self, cx: &App) -> Option<&Repo> {
        self.repos.get(&self.cwd(cx)?).map(|r| &**r)
    }

    pub(crate) fn repo_handle(&self, cx: &App) -> Option<Arc<Repo>> {
        self.repos.get(&self.cwd(cx)?).cloned()
    }

    /// Runs `f` on worktree `tree`'s panels, once the terminals pocketd holds for it are in.
    pub(crate) fn workspace<R>(&mut self, tree: &str, cx: &mut App, f: impl FnOnce(&mut Workspace) -> R) -> R {
        let (mine, theirs) = held(tree, &self.placed_terminals(cx));
        self.workspaces.update(cx, |all, _| {
            let w = all.entry(tree);
            w.sync(&mine, &theirs);
            f(w)
        })
    }

    pub(crate) fn project_terminals(&self, p: &str, cx: &App) -> Vec<String> {
        let projects = self.projects(cx);
        self.terminals
            .read(cx)
            .sessions
            .items
            .iter()
            .filter(|s| self.project_of(&s.info.cwd, &projects).is_some_and(|o| o == p))
            .map(|s| s.info.id.clone())
            .collect()
    }

    pub(crate) fn removable(&self, tree: &str) -> bool {
        removable(tree, self.store.is_scratch(tree), self.store.forgotten.contains_key(tree), self.agents.projects.values().flatten())
    }

    /// Whether `tree` has a terminal or a tab open.
    pub(crate) fn in_use(&self, tree: &str, cx: &App) -> bool {
        self.workspaces.read(cx).get(tree).is_some_and(|w| !w.is_empty()) || !held(tree, &self.placed_terminals(cx)).0.is_empty()
    }

    pub(crate) fn tree_terminals(&self, tree: &str, cx: &App) -> Vec<String> {
        self.terminals.read(cx).sessions.items.iter().filter(|s| self.place_of(&s.info, cx).as_deref() == Some(tree)).map(|s| s.info.id.clone()).collect()
    }

    fn git_cwds(&self, cx: &App) -> Vec<String> {
        let sessions = self.project.as_deref().map(|p| self.cards(p, cx).into_iter().map(|c| c.cwd).collect()).unwrap_or_default();
        let listed: project::Worktrees = self.project.iter().filter_map(|p| Some((p.clone(), self.listed_trees(p)?))).collect();
        project::git_cwds(self.project.as_deref(), sessions, &listed, self.cwd(cx))
    }

    /// Whether a panel's preview key still shows a file: a closed preview, or one in a hidden panel, isn't read again.
    fn preview_live(&self, pane: PaneId, cx: &App) -> bool {
        match pane {
            CHANGES_PREVIEW => self.changes.read(cx).preview.is_some() && self.panel_shown(Panel::Changes, cx),
            FILES_PREVIEW => self.explorer.read(cx).preview.path.is_some() && self.panel_shown(Panel::Files, cx),
            _ => true,
        }
    }

    pub fn refresh_git(&mut self, cx: &mut Context<Self>) {
        self.refresh_git_reading(Reach::All(None), cx);
    }

    /// Runs every tick: reads git when a watched tree changed, when the hosts' cadence is due, or every `git_every`
    /// ticks where no watch covers what refresh reads.
    pub(crate) fn poll_git(&mut self, tick: u64, cx: &mut Context<Self>) {
        let base = self.store.general.git_every();
        let (roots, outside) = self.watch_roots(cx);
        let r = &mut self.git_refresh;
        r.watch.watch(&roots);
        let watched = !outside && r.watch.covers(&roots);
        let here = r.local.due(tick, base, watched, r.watch.changed());
        let reach = if r.cadence.due(tick, base) {
            let polled = Some(r.cadence.started(tick));
            // The watch stands in for this Mac's share of the hosts' poll, as it does for the timer.
            if here { Reach::All(polled) } else { Reach::Hosts(polled) }
        } else if here {
            Reach::ThisMac
        } else {
            // They rode on every timed read; each keeps its own clock.
            if tick.is_multiple_of(base) {
                self.poll_prs(cx);
                self.detect_gh_account(cx);
            }
            return;
        };
        if here {
            r.local.started(tick);
            r.watch.clear();
        }
        self.refresh_git_reading(reach, cx);
    }

    /// What `refresh_git_reading` reads on this Mac, as roots for the watch; and whether it also reads a file outside them.
    fn watch_roots(&self, cx: &App) -> (BTreeSet<project::watch::Root>, bool) {
        let here = |p: &String| !on_host(p);
        let trees = self.git_cwds(cx).into_iter().chain(self.explore_root(cx)).filter(here);
        let checkouts = self
            .store
            .projects
            .iter()
            .chain(&self.store.tracked)
            .chain(&self.store.scratch)
            .cloned()
            .chain(self.worktrees.values().flatten().filter(|w| !w.main).map(|w| w.path.clone()))
            .filter(here);
        let preview = self.preview.read(cx);
        let files = preview.panes.iter().filter(|(p, _)| self.preview_live(**p, cx)).filter_map(|(_, pane)| pane.file.clone()).filter(here);
        project::watch::roots(trees, checkouts, files)
    }

    fn refresh_git_reading(&mut self, reach: Reach, cx: &mut Context<Self>) {
        let due = reach.due();
        let cwds = project::reads(self.git_cwds(cx), due, |c| on_host(c)).read;
        let project::Reads { read: projects, left: skipped } = project::reads(self.store.projects.clone(), due, |p| on_host(p));
        let shown = self.store.files.clone();
        let files: Vec<_> = self
            .preview
            .read(cx)
            .panes
            .iter()
            .filter(|(p, _)| self.preview_live(**p, cx))
            .filter_map(|(p, pane)| {
                let f = pane.file.clone()?;
                let changed = self.file_status(&f, cx).is_some();
                Some((*p, f, changed, pane.stamp))
            })
            .collect();
        let files = project::reads(files, due, |(_, f, _, _)| on_host(f)).read;
        let root = self.cwd(cx);
        let root_on_host = root.as_deref().is_some_and(on_host);
        let read_root = root.clone().filter(|_| due.reads(root_on_host));
        let known: BTreeSet<String> = self
            .store
            .tracked
            .iter()
            .chain(&self.store.scratch)
            .cloned()
            .chain(self.worktrees.values().flatten().filter(|w| !w.main).map(|w| w.path.clone()))
            .collect();
        let known = project::reads(known, due, |t| on_host(t)).read;
        let (untracked, options) = (self.store.git.untracked, self.diff.options);
        let diffs: Vec<_> = self
            .diff
            .views(cx)
            .filter(|(p, _)| self.preview_live(*p, cx))
            .filter_map(|(p, v)| Some((p, v.followed_file()?.to_string(), v.at.clone(), v.open.clone(), v.lines.clone())))
            .collect();
        let dirs = project::reads(self.explorer.read(cx).listed_dirs(self.explore_root(cx).as_deref()), due, |d| on_host(&d.to_string_lossy())).read;
        self.git_refresh.run += 1;
        self.git_refresh.reading = due;
        let run = self.git_refresh.run;
        let task = cx.background_executor().spawn(async move {
            let repos: Vec<(String, Option<Repo>)> = cwds
                .into_iter()
                .map(|c| {
                    let r = git::read(&hosts::runner_for(&c), &c, untracked);
                    (c, r)
                })
                .collect();
            let diffs: Vec<_> = read_root
                .map(|cwd| diffs.into_iter().map(|(p, path, at, open, shown)| (p, diff::read_diff(&cwd, path, at, open, options, &shown))).collect())
                .unwrap_or_default();
            let tree = util::list_dirs(dirs, &shown);
            let (projects, mut unread): (Vec<String>, Vec<String>) = projects.into_iter().partition(|p| readable(p));
            unread.extend(skipped);
            let worktrees: HashMap<String, Vec<git::Worktree>> = projects
                .into_iter()
                .map(|p| {
                    let w = git::worktrees(&hosts::runner_for(&p), &p);
                    (p, w)
                })
                .collect();
            let files: Vec<_> = files.into_iter().map(|(p, f, changed, known)| (p, preview::load(&f, changed, known))).collect();
            let gone = project::vanished(known, &worktrees, |t| fs_for(t).exists(Path::new(t)));
            (repos, diffs, tree, worktrees, unread, files, gone)
        });
        cx.spawn(async move |this, cx| {
            let (repos, diffs, tree, worktrees, unread, files, gone) = task.await;
            this.update(cx, |d, cx| {
                if run != d.git_refresh.run {
                    d.git_refresh.dropped(due);
                    return;
                }
                d.git_refresh.done = run;
                // Before `worktrees` is replaced, while it still places their terminals.
                for t in &gone {
                    if d.store.is_scratch(t) {
                        d.delete_scratch(t, cx);
                    } else {
                        d.forget_tree(t, cx);
                    }
                }
                let mut keep = unread;
                keep.extend(d.tree_lookups.since(run));
                let worktrees = project::refreshed(worktrees, &d.worktrees, &keep);
                d.renames.relisted(d.worktrees.values().flatten(), worktrees.values().flatten(), Instant::now());
                let (host_repos, repos): (Vec<_>, Vec<_>) = repos.into_iter().partition(|(c, _)| on_host(c));
                let (host_tree, tree): (HashMap<_, _>, HashMap<_, _>) = tree.into_iter().partition(|(dir, _)| on_host(&dir.to_string_lossy()));
                let root = d.explore_root(cx);
                let root = root.as_deref().map(std::path::Path::new);
                let mut changed = project::Landed::default();
                changed.note(false, gone.iter().any(|t| !on_host(t)));
                changed.note(true, gone.iter().any(|t| on_host(t)));
                changed.note(false, project::trees_changed(&d.worktrees, &worktrees, |p| !on_host(p)));
                changed.note(true, project::trees_changed(&d.worktrees, &worktrees, on_host));
                changed.note(false, merge_repos(&mut d.repos, repos));
                changed.note(true, merge_repos(&mut d.repos, host_repos));
                changed.note(false, d.explorer.update(cx, |e, cx| e.land_tree(tree, root, cx)));
                changed.note(true, d.explorer.update(cx, |e, cx| e.land_tree(host_tree, root, cx)));
                d.worktrees = worktrees;
                d.activity_changed(cx);
                if d.screen == Screen::Board {
                    d.rescue_board_composer(cx);
                }
                d.poll_prs(cx);
                d.detect_gh_account(cx);
                if d.panel_shown(workspace::Panel::Changes, cx) && due.reads(d.cwd(cx).as_deref().is_some_and(on_host)) {
                    d.load_compare(cx);
                }
                for (pane, file) in files {
                    let on = on_host(&file.0);
                    changed.note(on, d.preview.update(cx, |p, _| p.state.apply(pane, file)));
                }
                for (pane, load) in diffs {
                    changed.note(root_on_host, d.diff.apply(pane, load, cx));
                }
                if let Reach::All(polled) | Reach::Hosts(polled) = reach {
                    d.git_refresh.cadence.finished(polled, changed.hosts);
                }
                if changed.any() {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        if due.reads(root_on_host) {
            self.refresh_graph(cx);
        }
    }

    /// Reads only the tree on screen, so a switch shows its changes without waiting for `refresh_git` to read every tree.
    pub(crate) fn load_shown_repo(&mut self, cx: &mut Context<Self>) {
        let Some(cwd) = self.cwd(cx) else { return };
        let (run, untracked) = (self.git_refresh.run, self.store.git.untracked);
        let task = cx.background_executor().spawn({
            let cwd = cwd.clone();
            async move { git::read(&hosts::runner_for(&cwd), &cwd, untracked) }
        });
        cx.spawn(async move |this, cx| {
            let repo = task.await;
            this.update(cx, |d, cx| {
                // A newer refresh or a stage reads the index after this one did.
                if run == d.git_refresh.run && d.cwd(cx).as_ref() == Some(&cwd) && merge_repos(&mut d.repos, vec![(cwd, repo)]) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn repo_name(&self, path: &str) -> String {
        if self.store.is_scratch(path) { self.place_name(path) } else { self.store.repo_name(path) }
    }

    pub fn repo_color(&self, path: &str, cx: &App) -> u32 {
        let fallback = || PALETTE[self.projects(cx).iter().position(|p| p == path).unwrap_or(0) % PALETTE.len()];
        self.store.repos.get(path).map(|r| r.color).filter(|c| *c != 0).unwrap_or_else(fallback)
    }

    /// The project's tile mark, with `letters` where it has no icon of its own.
    pub fn project_mark(&self, path: &str, letters: String) -> ui::Mark {
        util::mark(self.store.repos.get(path).and_then(|r| r.icon.as_ref()), letters)
    }

    pub(crate) fn keep_project(&mut self, p: &str, cx: &mut Context<Self>) {
        self.store.add(p);
        self.store.save();
        self.publish_registry(cx);
        self.refresh_git(cx);
        cx.notify();
    }

    /// Closes the project's terminals, deletes its Locals and takes it off the sidebar; its folder is untouched.
    pub(crate) fn remove_project(&mut self, p: &str, cx: &mut Context<Self>) {
        for id in self.project_terminals(p, cx) {
            self.close_pane(&id, cx);
        }
        let locals: Vec<String> = self.agents.locals_removed_with(p).map(str::to_string).collect();
        for id in locals {
            self.delete_local(&id, cx);
        }
        self.store.remove(p);
        self.store.save();
        self.publish_registry(cx);
        let only = [p.to_string()];
        self.repos.retain(|cwd, _| project::project_of(cwd, &only, &self.worktrees).is_none());
        self.worktrees.remove(p);
        if self.project.as_deref() == Some(p) {
            self.set_project(None, cx);
            if let Some(next) = self.projects(cx).into_iter().next() {
                self.select_tree(next, None, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn ask_remove_project(&mut self, p: String, cx: &mut Context<Self>) {
        if self.project_terminals(&p, cx).is_empty() && self.agents.locals_removed_with(&p).next().is_none() {
            self.remove_project(&p, cx);
        } else {
            self.ask(Confirm::RemoveProject(p), cx);
        }
        cx.notify();
    }
}

#[derive(Clone, Copy)]
enum Reach {
    ThisMac,
    /// The hosts' poll, while the watch says nothing on this Mac changed.
    Hosts(Option<project::Poll>),
    All(Option<project::Poll>),
}

impl Reach {
    fn due(self) -> project::Due {
        match self {
            Reach::ThisMac => project::Due::HERE,
            Reach::Hosts(_) => project::Due::HOSTS,
            Reach::All(_) => project::Due::ALL,
        }
    }
}

fn on_host(key: &str) -> bool {
    hosts::split(key).0.is_some()
}

/// Whether git can read `p` now: it is on this Mac, or on a connected host.
fn readable(p: &str) -> bool {
    hosts::split(p).0.is_none_or(|h| hosts::remote::connected(h).is_some())
}

/// Applies `read`, keeping folders it skipped so switching back shows them at once, and those on a host that went offline,
/// whose failed read says nothing about the repo. Returns whether anything changed.
fn merge_repos(repos: &mut HashMap<String, Arc<Repo>>, read: Vec<(String, Option<Repo>)>) -> bool {
    let mut changed = false;
    for (cwd, repo) in read {
        changed |= match repo {
            Some(r) if repos.get(&cwd).map(|a| &**a) != Some(&r) => {
                repos.insert(cwd, Arc::new(r));
                true
            }
            Some(_) => false,
            None if !readable(&cwd) => false,
            None => repos.remove(&cwd).is_some(),
        };
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::{Arc, HashMap, Placed, Repo, SessionSort, bot_terminals, by_project, held, hidden_terminals, listed, merge_repos, removable};

    #[test]
    fn threads_exclude_tagged_runs_and_home_chats_even_before_both_lists_arrive() {
        let worker = agents::Summary { terminal_id: "worker".into(), bot: Some(agents::Bot::default()), ..Default::default() };
        let owner = agents::Summary { terminal_id: "mine".into(), cwd: "/tmp/bot_example".into(), ..Default::default() };
        let home = agents::bots::BotInfo { terminal_id: "home".into(), ..Default::default() };
        assert_eq!(bot_terminals(&[worker, owner], &[home, Default::default()]), ["worker", "home"].into());
    }

    #[test]
    fn every_place_but_a_main_unlisted_or_forgotten_worktree_can_be_deleted() {
        let tree = |path: &str, is_main| agents::worktrees::Tree { path: path.into(), is_main, ..Default::default() };
        let trees = [tree("/app", true), tree("/app-fix", false)];
        let can = |tree, scratch| removable(tree, scratch, false, trees.iter());
        assert_eq!([can("/app-fix", false), can("local-1", false), can("/thread", true)], [true; 3]);
        assert_eq!([can("/app", false), can("/agent-made", false)], [false; 2]);
        assert!(!removable("/app-fix", false, true, trees.iter()));
    }

    fn repo(branch: &str) -> Repo {
        Repo { branch: branch.into(), ..Repo::default() }
    }

    #[test]
    fn a_host_that_cannot_be_reached_keeps_the_repo_it_showed() {
        let mut repos = HashMap::from([("//devbox/home/me/app".to_string(), Arc::new(repo("main")))]);
        assert!(!merge_repos(&mut repos, vec![("//devbox/home/me/app".into(), None)]));
        assert_eq!(repos["//devbox/home/me/app"].branch, "main");
    }

    #[test]
    fn a_refresh_keeps_the_repos_it_did_not_read() {
        let mut repos = HashMap::from([("/a".to_string(), Arc::new(repo("main"))), ("/b".to_string(), Arc::new(repo("main")))]);
        assert!(merge_repos(&mut repos, vec![("/a".into(), Some(repo("fix")))]));
        assert_eq!((repos["/a"].branch.as_str(), repos["/b"].branch.as_str()), ("fix", "main"));
    }

    #[test]
    fn a_folder_no_longer_a_repo_is_dropped() {
        let mut repos = HashMap::from([("/a".to_string(), Arc::new(repo("main")))]);
        assert!(merge_repos(&mut repos, vec![("/a".into(), None)]));
        assert!(repos.is_empty());
    }

    #[test]
    fn reading_the_same_state_changes_nothing() {
        let mut repos = HashMap::from([("/a".to_string(), Arc::new(repo("main")))]);
        assert!(!merge_repos(&mut repos, vec![("/a".into(), Some(repo("main"))), ("/b".into(), None)]));
    }

    #[test]
    fn each_project_gets_only_its_own_cards_in_sort_order() {
        let card = |id: &str, created: i64| crate::status::card(&agents::Summary { id: id.into(), created_at: created, ..Default::default() }, "/w");
        let (a, b) = ("/a".to_string(), "/b".to_string());
        let placed = vec![(&a, card("a-old", 1)), (&b, card("b", 5)), (&a, card("a-new", 9))];
        let ids = |cards: &[crate::status::Card]| cards.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let grouped = by_project(placed.into_iter(), SessionSort::Newest);
        assert_eq!((ids(&grouped["/a"]), ids(&grouped["/b"]), grouped.len()), (vec!["a-new".to_string(), "a-old".to_string()], vec!["b".to_string()], 2));
    }

    fn at(id: &str, tree: Option<&str>, hidden: bool) -> Placed {
        (id.into(), tree.map(String::from), hidden)
    }

    #[test]
    fn a_delegated_session_is_held_by_no_tree_so_it_gets_no_tab() {
        let terminals = [
            at("mine", Some("/w"), false),
            at("other", Some("/v"), false),
            at("child", Some("/w"), true),
            at("lost-child", None, true),
            at("unplaced", None, false),
        ];
        assert_eq!(held("/w", &terminals), (vec!["mine".to_string()], vec!["other".to_string(), "child".to_string(), "lost-child".to_string()]));
    }

    #[test]
    fn a_delegated_sessions_worktree_pocketd_leaves_off_the_sidebar_still_places_its_folders() {
        let listed_tree = |path: &str, is_main| agents::worktrees::Tree { path: path.into(), branch: "b".into(), is_main, created_at: Some(1_000) };
        let rows = listed(&[listed_tree("/w", true), listed_tree("/wt/fix", false)]);
        assert_eq!(rows.iter().map(|w| w.path.as_str()).collect::<Vec<_>>(), ["/w", "/wt/fix"]);
        assert_eq!(rows[1].created, Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1)));
        let tree = |path: &str, main, made| git::Worktree { path: path.into(), branch: String::new(), main, made, created: None };
        let git = HashMap::from([("/w".to_string(), vec![tree("/w", true, false), tree("/wt/fix", false, true), tree("/wt/delegate-tests", false, true)])]);
        let placed = project::tree_of("/wt/delegate-tests/src", &git, |_| false, || vec!["/w".into()]);
        assert_eq!(placed.as_deref(), Some("/wt/delegate-tests"));
    }

    #[test]
    fn a_sign_in_terminal_is_hidden_but_a_shell_in_the_same_folder_is_not() {
        let session = |id: &str, signin: bool| crate::terminals::sessions::Session {
            info: daemon::Info { id: id.into(), cwd: "/Users/me".into(), signin, ..Default::default() },
            term: None,
            exit: None,
        };
        let sessions = [session("login", true), session("shell", false)];
        assert_eq!(hidden_terminals(&[], &sessions).into_iter().collect::<Vec<_>>(), ["login"]);
    }
}
