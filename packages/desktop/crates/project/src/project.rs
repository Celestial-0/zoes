pub mod merged;
pub mod open_in;
pub mod origin;
pub mod scratch;
pub mod start;
pub mod watch;

use git::Worktree;
use std::collections::{HashMap, HashSet};

/// Each saved project's git worktrees, keyed by the project's folder.
pub type Worktrees = HashMap<String, Vec<Worktree>>;

fn under(cwd: &str, project: &str) -> bool {
    cwd == project || cwd.strip_prefix(project).is_some_and(|rest| rest.starts_with('/'))
}

/// The saved projects, then the folders of this Mac's terminals none of them holds. A host's terminals add nothing:
/// its own desktop starts them in its worktrees, which this Mac knows nothing about.
pub fn projects<'a>(saved: &[String], cwds: impl IntoIterator<Item = &'a str>, worktrees: &Worktrees) -> Vec<String> {
    let mut out = saved.to_vec();
    for cwd in cwds {
        if !cwd.starts_with("//") && project_of(cwd, &out, worktrees).is_none() {
            out.push(cwd.to_string());
        }
    }
    out
}

/// Whether every `saved` project git can read has its worktrees listed. Until then, a terminal in a worktree would pass for a project of its own.
pub fn all_listed(saved: &[String], worktrees: &Worktrees, readable: impl Fn(&str) -> bool) -> bool {
    saved.iter().all(|p| worktrees.contains_key(p) || !readable(p))
}

/// The project owning `cwd`: the one whose folder or worktree holds it most closely.
pub fn project_of<'a>(cwd: &str, projects: &'a [String], worktrees: &Worktrees) -> Option<&'a String> {
    let reach = |p: &String| {
        let trees = worktrees.get(p).into_iter().flatten().map(|w| w.path.as_str());
        std::iter::once(p.as_str()).chain(trees).filter(|root| under(cwd, root)).map(str::len).max()
    };
    projects.iter().filter_map(|p| Some((reach(p)?, p))).max_by_key(|(n, _)| *n).map(|(_, p)| p)
}

/// Whether `w` is a tree of its own rather than a folder of its project's main tree: the main worktree, one Anywhere made, or one `tracked`.
fn lists(w: &Worktree, tracked: impl Fn(&str) -> bool) -> bool {
    w.main || w.made || tracked(&w.path)
}

/// The worktree of its own holding `cwd` most closely.
pub fn worktree_of<'a>(cwd: &str, worktrees: &'a Worktrees, tracked: impl Fn(&str) -> bool) -> Option<&'a Worktree> {
    worktrees.values().flatten().filter(|w| under(cwd, &w.path) && lists(w, &tracked)).max_by_key(|w| w.path.len())
}

/// The worktrees git has that aren't trees of their own, to import. Their folders belong to the project's main tree.
pub fn untracked(trees: &[Worktree], tracked: impl Fn(&str) -> bool) -> Vec<Worktree> {
    trees.iter().filter(|w| !lists(w, &tracked)).cloned().collect()
}

/// The folders a git refresh reads: the project, its `sessions`' folders, its worktrees and the tree on screen.
pub fn git_cwds(project: Option<&str>, sessions: Vec<String>, worktrees: &Worktrees, shown: Option<String>) -> Vec<String> {
    let mut cwds: Vec<String> = project.map(str::to_string).into_iter().chain(sessions).collect();
    if let Some(p) = project {
        cwds.extend(worktrees.get(p).into_iter().flatten().map(|w| w.path.clone()));
    }
    cwds.extend(shown);
    cwds.sort();
    cwds.dedup();
    cwds
}

/// The `known` trees gone from both git and disk. A folder still on disk stays, as git may have failed to list its project.
pub fn vanished(known: impl IntoIterator<Item = String>, worktrees: &Worktrees, exists: impl Fn(&str) -> bool) -> Vec<String> {
    let listed: HashSet<&str> = worktrees.values().flatten().map(|w| w.path.as_str()).collect();
    known.into_iter().filter(|t| !listed.contains(t.as_str()) && !exists(t)).collect()
}

/// What git listed now, with what `old` had for the projects it couldn't read: a host offline keeps its worktrees on screen.
pub fn refreshed(mut listed: Worktrees, old: &Worktrees, unread: &[String]) -> Worktrees {
    for p in unread {
        if let Some(trees) = old.get(p) {
            listed.insert(p.clone(), trees.clone());
        }
    }
    listed
}

/// The folders of sessions no project held, each listed on its own once, and when each project was last listed that
/// way, so a `refresh_git` begun before doesn't bring back what it read then.
#[derive(Default)]
pub struct Lookups {
    asked: HashSet<String>,
    listed: HashMap<String, u64>,
}

impl Lookups {
    /// The `cwds` no project in `projects` holds, by its folder or a worktree, and not asked of before.
    pub fn ask<'a>(&mut self, cwds: impl IntoIterator<Item = &'a str>, projects: &[String], worktrees: &Worktrees) -> Vec<String> {
        cwds.into_iter().filter(|c| project_of(c, projects, worktrees).is_none() && self.asked.insert(c.to_string())).map(str::to_string).collect()
    }

    /// `project`'s worktrees were listed while `run` was the latest `refresh_git`.
    pub fn listed(&mut self, project: &str, run: u64) {
        self.listed.insert(project.to_string(), run);
    }

    /// The projects listed since `refresh_git` run `run` began; those listed before it are forgotten.
    pub fn since(&mut self, run: u64) -> Vec<String> {
        self.listed.retain(|_, at| *at >= run);
        self.listed.keys().cloned().collect()
    }
}

/// The worktree a folder belongs to: the listed worktree holding it, else the project it is in.
/// `projects` runs only when no worktree holds `cwd`, as listing them walks every terminal.
pub fn tree_of(cwd: &str, worktrees: &Worktrees, tracked: impl Fn(&str) -> bool, projects: impl FnOnce() -> Vec<String>) -> Option<String> {
    worktree_of(cwd, worktrees, tracked).map(|w| w.path.clone()).or_else(|| project_of(cwd, &projects(), worktrees).cloned())
}

/// Which side a refresh is due to read: this Mac's trees, the hosts', or both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Due {
    pub here: bool,
    pub hosts: bool,
}

impl Due {
    pub const ALL: Due = Due { here: true, hosts: true };
    pub const HERE: Due = Due { here: true, hosts: false };
    pub const HOSTS: Due = Due { here: false, hosts: true };

    /// Whether a key on a host (`remote`) or on this Mac is read.
    pub fn reads(self, remote: bool) -> bool {
        if remote { self.hosts } else { self.here }
    }
}

/// What a refresh reads of `all`, and what it leaves for a later run: what is on the side, or sides, it is `due` for.
pub fn reads<T>(all: impl IntoIterator<Item = T>, due: Due, remote: impl Fn(&T) -> bool) -> Reads<T> {
    let (read, left) = all.into_iter().partition(|item| due.reads(remote(item)));
    Reads { read, left }
}

#[derive(Debug, PartialEq)]
pub struct Reads<T> {
    pub read: Vec<T>,
    pub left: Vec<T>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Landed {
    pub this_mac: bool,
    pub hosts: bool,
}

impl Landed {
    pub fn note(&mut self, on_host: bool, changed: bool) {
        *(if on_host { &mut self.hosts } else { &mut self.this_mac }) |= changed;
    }

    pub fn any(&self) -> bool {
        self.this_mac || self.hosts
    }
}

pub fn trees_changed(old: &Worktrees, new: &Worktrees, of: impl Fn(&str) -> bool) -> bool {
    let pick = |all: &Worktrees| all.iter().filter(|(p, _)| of(p)).map(|(p, w)| (p.clone(), w.clone())).collect::<Worktrees>();
    pick(old) != pick(new)
}

#[derive(Debug, Default)]
pub struct GitRefresh {
    pub run: u64,
    pub done: u64,
    /// What run `run` reads: a newer run discards an older one's result, and may not read what it did.
    pub reading: Due,
    pub cadence: GitCadence,
    pub local: LocalReads,
    pub watch: watch::Watch,
}

impl GitRefresh {
    /// A run that read `due` was discarded for a newer one. What it read on this Mac and the newer one doesn't is
    /// asked for again: the watch's changes were cleared when it started, so nothing else would read them.
    pub fn dropped(&mut self, due: Due) {
        if due.here && !self.reading.here {
            self.watch.mark();
        }
    }
}

/// When this Mac's part of `refresh_git` is due. A tree under a watch is read when a change there counts, at most every
/// `base` ticks; one the watch doesn't cover yet, or can't, every `base` ticks as before. The hosts' poll reads this
/// Mac only when it is due here too.
#[derive(Debug, Default)]
pub struct LocalReads {
    last: Option<u64>,
}

impl LocalReads {
    pub fn due(&self, tick: u64, base: u64, watched: bool, changed: bool) -> bool {
        let gap = self.last.is_none_or(|last| tick.saturating_sub(last) >= base.max(1));
        gap && (changed || !watched)
    }

    /// A read of this Mac's trees started at `tick`.
    pub fn started(&mut self, tick: u64) {
        self.last = Some(tick);
    }
}

/// When a host's part of `refresh_git` is due: every `base` ticks, backing off to every `MAX_TICKS` while refreshes find nothing there.
#[derive(Debug, Default)]
pub struct GitCadence {
    quiet: u32,
    last: Option<u64>,
    epoch: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Poll(u64);

impl GitCadence {
    const MAX_TICKS: u64 = 30;

    fn interval(&self, base: u64) -> u64 {
        let base = base.max(1);
        base.saturating_mul(1u64 << self.quiet.min(8)).min(Self::MAX_TICKS.max(base))
    }

    pub fn due(&self, tick: u64, base: u64) -> bool {
        self.last.is_none_or(|last| tick.saturating_sub(last) >= self.interval(base))
    }

    pub fn started(&mut self, tick: u64) -> Poll {
        self.last = Some(tick);
        Poll(self.epoch)
    }

    pub fn finished(&mut self, polled: Option<Poll>, changed: bool) {
        match polled {
            None if changed => self.quiet = 0,
            None => {}
            Some(poll) if poll.0 == self.epoch => self.quiet = if changed { 0 } else { self.quiet.saturating_add(1) },
            Some(_) => {}
        }
    }

    /// Something the refresh shows may have changed: the next tick reads at once, at the base interval again.
    pub fn wake(&mut self) {
        self.quiet = 0;
        self.last = None;
        self.epoch += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_of_this_mac_discarded_for_a_hosts_only_read_is_asked_for_again() {
        let mut r = GitRefresh { reading: Due::HOSTS, ..GitRefresh::default() };
        r.dropped(Due::HERE);
        assert!(r.watch.changed());

        let mut r = GitRefresh { reading: Due::ALL, ..GitRefresh::default() };
        r.dropped(Due::HERE);
        assert!(!r.watch.changed(), "the newer read covers this Mac");

        let mut r = GitRefresh { reading: Due::HERE, ..GitRefresh::default() };
        r.dropped(Due::HOSTS);
        assert!(!r.watch.changed(), "the hosts' poll keeps its own cadence");
    }

    fn local_reads(base: u64, watched: bool, changes: &[u64], until: u64) -> Vec<u64> {
        let mut local = LocalReads::default();
        let mut pending = false;
        let mut reads = Vec::new();
        for tick in 1..=until {
            pending |= changes.contains(&tick);
            if local.due(tick, base, watched, pending) {
                local.started(tick);
                pending = false;
                reads.push(tick);
            }
        }
        reads
    }

    #[test]
    fn a_watched_tree_with_no_changes_is_never_read_on_its_own() {
        assert_eq!(local_reads(2, true, &[], 120), Vec::<u64>::new());
    }

    #[test]
    fn a_watched_change_is_read_at_once_and_changes_close_together_wait_out_the_base_gap() {
        assert_eq!(local_reads(2, true, &[5, 6, 7, 30], 40), [5, 7, 30]);
    }

    #[test]
    fn battery_saver_keeps_its_gap_between_watched_reads() {
        assert_eq!(local_reads(10, true, &[3, 4, 5, 6], 40), [3, 13]);
    }

    #[test]
    fn a_tree_the_watch_does_not_cover_is_read_every_base_ticks_as_before() {
        assert_eq!(local_reads(2, false, &[], 9), [1, 3, 5, 7, 9]);
    }

    fn quiet_reads(base: u64, first: u64, until: u64) -> Vec<u64> {
        let mut cadence = GitCadence::default();
        let mut reads = Vec::new();
        for tick in first..=until {
            if cadence.due(tick, base) {
                let poll = cadence.started(tick);
                cadence.finished(Some(poll), tick == first);
                reads.push(tick);
            }
        }
        reads
    }

    #[test]
    fn a_quiet_project_is_read_at_twice_the_gap_each_time_up_to_thirty_ticks() {
        assert_eq!(quiet_reads(2, 0, 100), [0, 2, 6, 14, 30, 60, 90]);
    }

    #[test]
    fn a_base_of_thirty_or_more_is_kept() {
        assert_eq!(quiet_reads(30, 0, 100), [0, 30, 60, 90]);
        assert_eq!(quiet_reads(45, 0, 200), [0, 45, 90, 135, 180]);
    }

    #[test]
    fn battery_saver_reads_every_ten_then_twenty_then_thirty_ticks() {
        assert_eq!(quiet_reads(10, 0, 100), [0, 10, 30, 60, 90]);
    }

    #[test]
    fn a_change_returns_the_gap_to_the_base() {
        let mut c = GitCadence::default();
        for tick in [0, 2, 6] {
            let poll = c.started(tick);
            c.finished(Some(poll), false);
        }
        assert!(!c.due(13, 2));
        let poll = c.started(14);
        c.finished(Some(poll), true);
        assert!(!c.due(15, 2));
        assert!(c.due(16, 2));
    }

    #[test]
    fn waking_makes_the_next_tick_due_and_returns_the_gap_to_the_base() {
        let mut c = GitCadence::default();
        for tick in [0, 2, 6, 14, 30] {
            let poll = c.started(tick);
            c.finished(Some(poll), false);
        }
        assert!(!c.due(31, 2));
        c.wake();
        assert!(c.due(31, 2));
        let poll = c.started(31);
        c.finished(Some(poll), false);
        assert!(!c.due(32, 2));
        assert!(c.due(35, 2));
    }

    #[test]
    fn the_gap_stops_growing_however_many_refreshes_find_nothing() {
        let mut c = GitCadence::default();
        let poll = c.started(0);
        for _ in 0..1000 {
            c.finished(Some(poll), false);
        }
        assert!(!c.due(29, 2));
        assert!(c.due(30, 2));
    }

    #[test]
    fn refreshes_the_poll_did_not_begin_never_grow_the_gap() {
        let mut c = GitCadence::default();
        let poll = c.started(0);
        c.finished(Some(poll), true);
        for _ in 0..10 {
            c.finished(None, false);
        }
        assert!(c.due(2, 2));
    }

    #[test]
    fn a_refresh_the_poll_did_not_begin_that_finds_a_change_returns_the_gap_to_the_base() {
        let mut c = GitCadence::default();
        for tick in [0, 2, 6, 14] {
            let poll = c.started(tick);
            c.finished(Some(poll), false);
        }
        assert!(!c.due(16, 2));
        c.finished(None, true);
        assert!(c.due(16, 2));
    }

    #[test]
    fn a_poll_already_under_way_when_woken_does_not_undo_the_wake() {
        let mut c = GitCadence::default();
        for tick in [0, 2, 6] {
            let poll = c.started(tick);
            c.finished(Some(poll), false);
        }
        let in_flight = c.started(14);
        c.wake();
        c.finished(Some(in_flight), false);
        assert!(c.due(15, 2));
        let poll = c.started(15);
        c.finished(Some(poll), false);
        assert!(c.due(19, 2));
        assert!(!c.due(18, 2));
    }

    #[test]
    fn a_refresh_right_after_a_wake_that_finds_nothing_leaves_the_gap_at_the_base() {
        let mut c = GitCadence::default();
        for tick in [0, 2, 6] {
            let poll = c.started(tick);
            c.finished(Some(poll), false);
        }
        c.wake();
        c.finished(None, false);
        let poll = c.started(7);
        c.finished(Some(poll), false);
        assert!(!c.due(8, 2));
        assert!(c.due(11, 2));
    }

    #[test]
    fn a_change_counts_toward_the_side_it_was_found_on() {
        let mut landed = Landed::default();
        landed.note(true, false);
        landed.note(false, true);
        assert_eq!(landed, Landed { this_mac: true, hosts: false });
        landed.note(true, true);
        landed.note(false, false);
        assert_eq!(landed, Landed { this_mac: true, hosts: true });
        assert!(!Landed::default().any());
    }

    fn trees(project: &str, paths: &[&str]) -> Worktrees {
        let list = paths
            .iter()
            .enumerate()
            .map(|(i, p)| Worktree { path: p.to_string(), branch: format!("b{i}"), main: i == 0, made: false, created: None })
            .collect();
        HashMap::from([(project.to_string(), list)])
    }

    fn list(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    fn on_host(key: &str) -> bool {
        key.starts_with("//")
    }

    #[test]
    fn a_run_not_due_for_hosts_reads_only_this_mac_and_leaves_the_rest() {
        let all = list(&["/a/foo", "//devbox/app", "/a/bar", "//box2/x"]);
        assert_eq!(reads(all.clone(), Due::HERE, |k| on_host(k)), Reads { read: list(&["/a/foo", "/a/bar"]), left: list(&["//devbox/app", "//box2/x"]) });
        assert_eq!(reads(all.clone(), Due::ALL, |k| on_host(k)), Reads { read: all, left: Vec::new() });
    }

    #[test]
    fn a_run_due_only_for_hosts_leaves_this_macs_trees_to_the_watch() {
        let all = list(&["/a/foo", "//devbox/app", "/a/bar"]);
        assert_eq!(reads(all, Due::HOSTS, |k| on_host(k)), Reads { read: list(&["//devbox/app"]), left: list(&["/a/foo", "/a/bar"]) });
    }

    #[test]
    fn with_nothing_on_a_host_every_run_reads_all_in_order_and_leaves_nothing() {
        let all = list(&["/b", "/a", "/c"]);
        for due in [Due::ALL, Due::HERE] {
            assert_eq!(reads(all.clone(), due, |k| on_host(k)), Reads { read: all.clone(), left: Vec::new() });
        }
    }

    #[test]
    fn worktrees_of_a_host_left_unread_stay_listed_and_their_trees_are_not_gone() {
        let mut old = trees("/a/foo", &["/a/foo", "/a/wt"]);
        old.extend(trees("//devbox/app", &["//devbox/app", "//devbox/wt"]));
        let projects = reads(list(&["/a/foo", "//devbox/app"]), Due::HERE, |k| on_host(k));
        let listed: Worktrees = projects.read.iter().map(|p| (p.clone(), old[p].clone())).collect();
        let known = reads(list(&["/a/wt", "//devbox/wt"]), Due::HERE, |k| on_host(k)).read;
        let unvisited = |t: &str| {
            assert!(!on_host(t), "{t} is on a host this run didn't read");
            false
        };
        assert_eq!(vanished(known, &listed, unvisited), ["/a/wt"; 0]);
        let kept = refreshed(listed, &old, &projects.left);
        assert_eq!(kept, old);
        assert!(!trees_changed(&old, &kept, on_host));
    }

    #[test]
    fn only_the_hosts_worktrees_count_toward_a_hosts_change() {
        let old = trees("/a/foo", &["/a/foo"]);
        let mut new = old.clone();
        new.extend(trees("//devbox/app", &["//devbox/app"]));
        assert!(trees_changed(&old, &new, on_host));
        assert!(!trees_changed(&old, &new, |k| !on_host(k)));
        let local = trees("/a/foo", &["/a/foo", "/a/wt"]);
        assert!(!trees_changed(&old, &local, on_host));
        assert!(trees_changed(&old, &local, |k| !on_host(k)));
    }

    #[test]
    fn only_a_terminal_on_this_mac_adds_its_folder_as_a_project() {
        let saved = list(&["/a/foo", "//devbox/app"]);
        let trees = trees("//devbox/app", &["//devbox/app", "//devbox/wt/feat"]);
        let cwds = ["/tmp/scratch", "//mini/Users/me/.anywhere/worktrees/api/brave-otter", "//devbox/wt/feat/src", "//devbox/app"];
        assert_eq!(projects(&saved, cwds, &trees), list(&["/a/foo", "//devbox/app", "/tmp/scratch"]));
    }

    #[test]
    fn a_session_folder_no_project_holds_is_looked_up_once() {
        let projects = list(&["/a/foo"]);
        let worktrees = trees("/a/foo", &["/a/foo", "/w/foo-fix"]);
        let mut l = Lookups::default();
        assert_eq!(l.ask(["/a/foo/src", "/w/foo-fix", "/w/foo-new", "/w/foo-new"], &projects, &worktrees), list(&["/w/foo-new"]));
        assert_eq!(l.ask(["/w/foo-new"], &projects, &worktrees), Vec::<String>::new());
    }

    #[test]
    fn a_refresh_begun_before_a_lookup_keeps_what_the_lookup_listed() {
        let mut l = Lookups::default();
        l.listed("/a/foo", 7);
        assert_eq!(l.since(7), list(&["/a/foo"]), "run 7 read git before the lookup listed it");
        assert_eq!(l.since(8), Vec::<String>::new(), "run 8 began after, so it reads what git has now");
        assert_eq!(l.since(7), Vec::<String>::new());
    }

    #[test]
    fn a_project_holds_its_folder_and_what_is_below_it() {
        let projects = list(&["/a/foo"]);
        let none = Worktrees::new();
        assert_eq!(project_of("/a/foo", &projects, &none), Some(&projects[0]));
        assert_eq!(project_of("/a/foo/src", &projects, &none), Some(&projects[0]));
    }

    #[test]
    fn an_offline_hosts_worktrees_stay_until_it_can_be_read_again() {
        let old = trees("//devbox/app", &["//devbox/app", "//devbox/wt/feat"]);
        let listed = trees("/a/foo", &["/a/foo"]);
        let kept = refreshed(listed, &old, &list(&["//devbox/app"]));
        assert_eq!(kept.get("//devbox/app"), old.get("//devbox/app"));
        assert!(kept.contains_key("/a/foo"));
        assert!(!refreshed(Worktrees::new(), &old, &[]).contains_key("//devbox/app"), "a project read again shows what git lists now");
    }

    #[test]
    fn a_project_does_not_hold_a_sibling_sharing_its_prefix() {
        let projects = list(&["/a/foo"]);
        assert_eq!(project_of("/a/foobar", &projects, &Worktrees::new()), None);
        assert_eq!(project_of("/a", &projects, &Worktrees::new()), None);
    }

    #[test]
    fn a_project_saved_with_a_trailing_slash_holds_only_that_exact_path() {
        let projects = list(&["/a/foo/"]);
        let none = Worktrees::new();
        assert_eq!(project_of("/a/foo/", &projects, &none), Some(&projects[0]));
        assert_eq!(project_of("/a/foo", &projects, &none), None);
        assert_eq!(project_of("/a/foo/src", &projects, &none), None);
    }

    #[test]
    fn a_project_on_a_host_holds_neither_this_macs_path_nor_another_hosts() {
        let projects = list(&["//devbox/a/foo"]);
        let none = Worktrees::new();
        assert_eq!(project_of("//devbox/a/foo/src", &projects, &none), Some(&projects[0]));
        assert_eq!(project_of("/a/foo/src", &projects, &none), None);
        assert_eq!(project_of("//devbox-2/a/foo", &projects, &none), None);
        assert_eq!(project_of("//devbox/a/foo", &list(&["/a/foo"]), &none), None);
    }

    #[test]
    fn the_innermost_of_nested_projects_owns_a_folder() {
        let projects = list(&["/a/foo/pkg", "/a/foo"]);
        let none = Worktrees::new();
        assert_eq!(project_of("/a/foo/pkg/src", &projects, &none), Some(&projects[0]));
        assert_eq!(project_of("/a/foo/src", &projects, &none), Some(&projects[1]));
    }

    #[test]
    fn a_project_owns_its_worktrees_outside_its_folder() {
        let projects = list(&["/a/foo", "/w"]);
        let worktrees = trees("/a/foo", &["/a/foo", "/w/foo-fix"]);
        assert_eq!(project_of("/w/foo-fix/src", &projects, &worktrees), Some(&projects[0]));
        assert_eq!(project_of("/w/other", &projects, &worktrees), Some(&projects[1]));
    }

    #[test]
    fn a_later_project_inside_a_repo_ties_with_the_repo_and_takes_its_folders() {
        let projects = list(&["/a/foo", "/a/foo/pkg"]);
        let mut worktrees = trees("/a/foo", &["/a/foo"]);
        worktrees.extend(trees("/a/foo/pkg", &["/a/foo"]));
        assert_eq!(project_of("/a/foo/src", &projects, &worktrees), Some(&projects[1]));
    }

    #[test]
    fn a_folder_belongs_to_the_innermost_worktree_holding_it() {
        let worktrees = trees("/a/foo", &["/a/foo", "/a/foo/.worktrees/fix"]);
        let path = |cwd| worktree_of(cwd, &worktrees, |_| true).map(|w| w.path.as_str());
        assert_eq!(path("/a/foo/.worktrees/fix/src"), Some("/a/foo/.worktrees/fix"));
        assert_eq!(path("/a/foo/src"), Some("/a/foo"));
        assert_eq!(path("/a/foobar"), None);
    }

    #[test]
    fn a_folders_tree_is_its_worktree_else_its_project() {
        let worktrees = trees("/a/foo", &["/a/foo", "/w/fix"]);
        let projects = || list(&["/a/foo", "/b"]);
        assert_eq!(tree_of("/w/fix/src", &worktrees, |_| true, projects), Some("/w/fix".to_string()));
        assert_eq!(tree_of("/b/src", &worktrees, |_| true, projects), Some("/b".to_string()));
        assert_eq!(tree_of("/c", &worktrees, |_| true, projects), None);
    }

    #[test]
    fn a_folder_in_an_untracked_worktree_belongs_to_its_projects_main_tree() {
        let worktrees = trees("/a/foo", &["/a/foo", "/w/fix", "/a/foo/.worktrees/spike"]);
        let projects = || list(&["/a/foo"]);
        assert_eq!(tree_of("/w/fix/src", &worktrees, |_| false, projects), Some("/a/foo".to_string()));
        assert_eq!(tree_of("/a/foo/.worktrees/spike", &worktrees, |_| false, projects), Some("/a/foo".to_string()));
    }

    #[test]
    fn a_worktree_anywhere_made_holds_its_folders_untracked_and_one_made_elsewhere_is_left_to_import() {
        let mut worktrees = trees("/a/foo", &["/a/foo", "/w/ours", "/w/theirs"]);
        worktrees.get_mut("/a/foo").unwrap()[1].made = true;
        let paths = |trees: Vec<Worktree>| trees.into_iter().map(|w| w.path).collect::<Vec<_>>();
        assert_eq!(paths(untracked(&worktrees["/a/foo"], |_| false)), ["/w/theirs"]);
        assert_eq!(worktree_of("/w/ours/src", &worktrees, |_| false).map(|w| w.path.as_str()), Some("/w/ours"));
        assert_eq!(worktree_of("/w/theirs/src", &worktrees, |_| false), None);
    }

    #[test]
    fn terminals_outside_every_project_add_their_folders_after_the_saved_ones() {
        let saved = list(&["/b", "/a/foo"]);
        let worktrees = trees("/a/foo", &["/a/foo", "/w/fix"]);
        let cwds = ["/a/foo/src", "/x", "/w/fix", "/c", "/x"];
        assert_eq!(projects(&saved, cwds, &worktrees), list(&["/b", "/a/foo", "/x", "/c"]));
    }

    #[test]
    fn worktrees_are_all_listed_once_every_project_git_can_read_has_its_own() {
        let saved = list(&["/a/foo", "/b", "//devbox/app"]);
        let local = |p: &str| !p.starts_with("//");
        let mut worktrees = trees("/a/foo", &["/a/foo", "/w/fix"]);
        assert!(!all_listed(&saved, &worktrees, local));
        worktrees.extend(trees("/b", &[]));
        assert!(all_listed(&saved, &worktrees, local), "an offline host's project isn't waited on");
        assert!(!all_listed(&saved, &worktrees, |_| true));
    }

    #[test]
    fn an_unsaved_folder_absorbs_later_terminals_below_it_but_not_earlier_ones() {
        let none = Worktrees::new();
        assert_eq!(projects(&[], ["/x", "/x/y"], &none), list(&["/x"]));
        assert_eq!(projects(&[], ["/x/y", "/x"], &none), list(&["/x/y", "/x"]));
    }

    #[test]
    fn a_terminal_left_in_a_removed_project_shows_its_own_folder() {
        let stale = trees("/a/foo", &["/a/foo", "/w/fix"]);
        assert_eq!(projects(&list(&["/b"]), ["/a/foo/src", "/w/fix"], &stale), list(&["/b", "/a/foo/src", "/w/fix"]));
    }

    #[test]
    fn git_refresh_reads_the_projects_folders_sorted_once_each() {
        let mut worktrees = trees("/a/foo", &["/a/foo", "/w/fix"]);
        worktrees.extend(trees("/b", &["/b", "/w/other"]));
        let sessions = list(&["/a/foo/src", "/w/fix"]);
        let cwds = git_cwds(Some("/a/foo"), sessions, &worktrees, Some("/w/fix".to_string()));
        assert_eq!(cwds, list(&["/a/foo", "/a/foo/src", "/w/fix"]));
    }

    #[test]
    fn git_refresh_without_a_project_reads_only_the_tree_on_screen() {
        let worktrees = trees("/a/foo", &["/a/foo", "/w/fix"]);
        assert_eq!(git_cwds(None, Vec::new(), &worktrees, Some("/w/fix".to_string())), list(&["/w/fix"]));
        assert_eq!(git_cwds(None, Vec::new(), &worktrees, None), list(&[]));
    }

    #[test]
    fn only_the_worktrees_nobody_tracked_are_left_to_import() {
        let worktrees = trees("/a/foo", &["/a/foo", "/w/fix", "/w/spike"]);
        let hidden: Vec<String> = untracked(&worktrees["/a/foo"], |t| t == "/w/fix").into_iter().map(|w| w.path).collect();
        assert_eq!(hidden, list(&["/w/spike"]));
    }

    #[test]
    fn a_tree_gone_from_git_and_disk_has_vanished() {
        let worktrees = trees("/a/foo", &["/a/foo", "/w/fix"]);
        let gone = vanished(list(&["/w/fix", "/w/old"]), &worktrees, |_| false);
        assert_eq!(gone, list(&["/w/old"]));
    }

    #[test]
    fn a_tree_whose_folder_remains_has_not_vanished_though_git_lists_nothing() {
        let gone = vanished(list(&["/w/fix", "/w/old"]), &Worktrees::new(), |t| t == "/w/fix");
        assert_eq!(gone, list(&["/w/old"]));
    }
}
