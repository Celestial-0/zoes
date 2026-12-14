//! Which file changes make git refresh due, and the watch on the file system that sees them.
//!
//! A tree is read again when one of its files changes or git's own state there moves (HEAD, the index, a branch,
//! a worktree added or removed), rather than every few seconds whether anything changed or not. Files git ignores,
//! such as build output and dependencies, don't count. Until a root's watch is in place, or when the system refuses
//! one, `covers` says so and refresh reads on its timer as before.

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

/// A folder git refresh reads, and what of it a change there can touch.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Root {
    /// A tree whose files are read: its changes, its listed folders, a file shown from it.
    Tree(PathBuf),
    /// A checkout whose worktrees are listed: only git's state there counts, and the folder going away.
    Git(PathBuf),
}

impl Root {
    fn path(&self) -> &Path {
        match self {
            Root::Tree(p) | Root::Git(p) => p,
        }
    }
}

/// The roots of what refresh reads on this Mac: `trees` whose files it reads, `checkouts` whose worktrees it lists or
/// whose folders it checks are still there. Also whether one of `files` it reads lies outside every tree, so no watch
/// stands in for its timer.
pub fn roots(
    trees: impl IntoIterator<Item = String>,
    checkouts: impl IntoIterator<Item = String>,
    files: impl IntoIterator<Item = String>,
) -> (BTreeSet<Root>, bool) {
    let trees: BTreeSet<String> = trees.into_iter().collect();
    let outside = files.into_iter().any(|f| !trees.iter().any(|t| crate::under(&f, t)));
    let roots = trees.into_iter().map(|t| Root::Tree(t.into())).chain(checkouts.into_iter().map(|c| Root::Git(c.into()))).collect();
    (roots, outside)
}

/// Where a tree keeps git's state: `own` its HEAD and index, `common` what its repository's worktrees share
/// (branches, the worktree list). They are one folder in a main checkout and two in a linked worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDirs {
    pub own: PathBuf,
    pub common: PathBuf,
}

/// The tree holding a folder, and its git folders when it is in a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub tree: PathBuf,
    pub git: Option<GitDirs>,
}

/// The layout of the repository holding `dir`, found by walking up to its `.git`, a folder in a main checkout and a
/// file naming one in a linked worktree. A folder outside any repository is a tree of its own.
pub fn layout(dir: &Path) -> Layout {
    for tree in dir.ancestors() {
        let dot = tree.join(".git");
        let own = if dot.is_dir() {
            dot
        } else {
            match std::fs::read_to_string(&dot).ok().as_deref().and_then(|s| s.strip_prefix("gitdir:")) {
                Some(dir) => tree.join(dir.trim()),
                None => continue,
            }
        };
        let common = std::fs::read_to_string(own.join("commondir")).map_or_else(|_| own.clone(), |c| own.join(c.trim()));
        return Layout { tree: tree.to_path_buf(), git: Some(GitDirs { own: real(&own), common: real(&common) }) };
    }
    Layout { tree: dir.to_path_buf(), git: None }
}

/// `path` with its links and `..` resolved, as the system names it in the changes it reports (macOS reports
/// `/private/var` for `/var`); unchanged when it doesn't exist.
fn real(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether a change at `path` can change what refresh reads of a root laid out as `layout`: a tree's files that git
/// doesn't ignore, git's state, or the root's folder itself coming or going. `is_dir` says whether `path` is a folder,
/// for patterns that only match one (`target/`); a removed folder can't tell, and counts once.
pub fn counts(root: &Root, layout: &Layout, ignored: &Gitignore, path: &Path, is_dir: bool) -> bool {
    if path == layout.tree {
        return true;
    }
    if let Some(git) = &layout.git {
        let own = path.strip_prefix(&git.own).ok();
        let common = path.strip_prefix(&git.common).ok();
        if own.is_some() || common.is_some() {
            return own.is_some_and(own_state) || common.is_some_and(shared_state);
        }
    }
    let Root::Tree(_) = root else { return false };
    let Ok(rest) = path.strip_prefix(&layout.tree) else { return false };
    !rest.components().any(|c| c.as_os_str() == ".git") && !ignored.matched_path_or_any_parents(path, is_dir).is_ignore()
}

/// A tree's HEAD and index: what a checkout, a commit, a reset or staging moves. Git writes each through a `.lock`
/// it renames into place, so the lock files themselves don't count.
fn own_state(rest: &Path) -> bool {
    rest == Path::new("HEAD") || rest == Path::new("index")
}

/// What a repository's worktrees share: HEAD, branches and remote-tracking branches (loose, packed or in a reftable),
/// the config naming each branch's upstream, and the worktree list, with each listed worktree's HEAD and index. A
/// `git fetch` run outside the app moves only remote-tracking branches, which ahead, behind and unpushed are read
/// against.
fn shared_state(rest: &Path) -> bool {
    if rest.extension().is_some_and(|e| e == "lock") {
        return false;
    }
    let parts: Vec<_> = rest.components().map(|c| c.as_os_str().to_string_lossy()).collect();
    match parts.iter().map(|p| &**p).collect::<Vec<_>>()[..] {
        ["HEAD" | "packed-refs" | "config"] => true,
        ["refs", "heads" | "remotes", ..] | ["reftable", ..] => true,
        ["worktrees"] | ["worktrees", _] => true,
        ["worktrees", _, last] => last == "HEAD" || last == "index",
        _ => false,
    }
}

/// How much of a folder a watch covers: the folder's own entries, or everything under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Depth {
    Folder,
    All,
}

/// The folders a root watches, and how. A tree's files are watched whole where the system watches a folder and
/// everything under it at once (macOS, Windows); Linux watches one folder at a time, so there `planned` lists the
/// folders instead.
fn plan(root: &Root, layout: &Layout, whole_trees: bool) -> BTreeMap<PathBuf, Depth> {
    let mut out = BTreeMap::new();
    let tree_depth = if whole_trees && matches!(root, Root::Tree(_)) { Depth::All } else { Depth::Folder };
    out.insert(layout.tree.clone(), tree_depth);
    if let Some(git) = &layout.git {
        out.insert(git.own.clone(), Depth::Folder);
        out.insert(git.common.clone(), Depth::Folder);
        // `refs` itself, so `refs/remotes` is watched once the first fetch makes it.
        let subs =
            [("refs", Depth::Folder), ("refs/heads", Depth::All), ("refs/remotes", Depth::All), ("reftable", Depth::Folder), ("worktrees", Depth::Folder)];
        for (sub, depth) in subs {
            let dir = git.common.join(sub);
            if dir.is_dir() {
                out.insert(dir, depth);
            }
        }
    }
    out
}

/// `plan` as this system watches it. On Linux each folder is its own watch: a tree's folders are the ones git doesn't
/// ignore, from `walk`, and a whole git folder is every folder under it. `None` when the tree is too big to watch.
fn planned(root: &Root, layout: &Layout) -> Option<BTreeMap<PathBuf, Depth>> {
    let mut folders = plan(root, layout, WHOLE_TREES);
    if WHOLE_TREES {
        return Some(folders);
    }
    let whole: Vec<PathBuf> = folders.iter().filter(|(_, d)| **d == Depth::All).map(|(dir, _)| dir.clone()).collect();
    for dir in whole {
        folders.insert(dir.clone(), Depth::Folder);
        folders.extend(subfolders(&dir).into_iter().map(|d| (d, Depth::Folder)));
    }
    if matches!(root, Root::Tree(_)) {
        folders.extend(walk(&layout.tree)?.into_iter().map(|d| (d, Depth::Folder)));
    }
    Some(folders)
}

/// Every folder under `dir`, without following links.
fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut next = vec![dir.to_path_buf()];
    while let Some(dir) = next.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                out.push(entry.path());
                next.push(entry.path());
            }
        }
    }
    out
}

/// The most folders a tree's watch may take on Linux, where each one costs a watch out of the user's whole allowance
/// (`fs.inotify.max_user_watches`). A bigger tree is read on the timer instead.
const MAX_FOLDERS: usize = 20_000;

/// The folders under `dir` that git doesn't ignore, `dir` among them, or `None` past `MAX_FOLDERS`.
fn walk(dir: &Path) -> Option<Vec<PathBuf>> {
    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(dir).hidden(false).ignore(false).parents(true).follow_links(false).filter_entry(|e| e.file_name() != ".git").build();
    for entry in walker.flatten() {
        if entry.file_type().is_some_and(|t| t.is_dir()) {
            out.push(entry.into_path());
            if out.len() > MAX_FOLDERS {
                return None;
            }
        }
    }
    Some(out)
}

/// What git ignores in `layout`'s tree: its top `.gitignore`, the repository's `info/exclude` and the user's global
/// excludes. A deeper `.gitignore` only makes a change count that needn't; on Linux `walk` honours them all.
fn ignores(layout: &Layout) -> Gitignore {
    let mut b = GitignoreBuilder::new(&layout.tree);
    // The global file first, so the tree's own `!` lines can take a file back.
    let global = ignore::gitignore::gitconfig_excludes_path()
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(|c| PathBuf::from(c).join("git").join("ignore")))
        .or_else(|| std::env::home_dir().map(|h| h.join(".config").join("git").join("ignore")));
    let files = global.into_iter().chain(layout.git.as_ref().map(|g| g.common.join("info").join("exclude"))).chain([layout.tree.join(".gitignore")]);
    for file in files {
        // A file that isn't there ignores nothing.
        let _ = b.add(file);
    }
    b.build().unwrap_or_else(|_| Gitignore::empty())
}

/// One root's watch: its layout, what it ignores, and the folders it watches.
struct Watched {
    layout: Layout,
    ignored: Gitignore,
    folders: BTreeMap<PathBuf, Depth>,
}

/// What the system reported: paths that changed, or that it lost some, so anything may have.
enum Seen {
    Paths(Vec<PathBuf>),
    Lost,
}

enum Msg {
    Roots(BTreeSet<Root>),
    Seen(Seen),
}

/// Why a folder isn't watched: it went away first, or the system refused it (out of watches, no permission).
enum Unwatched {
    Gone,
    Refused,
}

/// The system's watch over folders, whose changes it sends as `Msg::Seen`.
trait Backend {
    fn watch(&mut self, dir: &Path, depth: Depth) -> Result<(), Unwatched>;
    fn unwatch(&mut self, dir: &Path);
}

#[derive(Default)]
struct Shared {
    changed: AtomicBool,
    covered: Mutex<BTreeSet<Root>>,
}

/// The watch over the roots refresh reads. It starts its thread on the first `watch`.
#[derive(Default)]
pub struct Watch {
    to: Option<mpsc::Sender<Msg>>,
    shared: Arc<Shared>,
    asked: BTreeSet<Root>,
}

impl fmt::Debug for Watch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Watch").field("asked", &self.asked).field("changed", &self.changed()).finish()
    }
}

impl Watch {
    /// Watches exactly `roots` from now on. A root's changes count once its watch is in place: see `covers`.
    pub fn watch(&mut self, roots: &BTreeSet<Root>) {
        if *roots == self.asked {
            return;
        }
        let to = self.to.get_or_insert_with(|| start(self.shared.clone()));
        if to.send(Msg::Roots(roots.clone())).is_err() {
            self.shared.covered.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }
        self.asked = roots.clone();
    }

    /// Whether each of `roots` is watched, so a change there will be seen.
    pub fn covers<'a>(&self, roots: impl IntoIterator<Item = &'a Root>) -> bool {
        let covered = self.shared.covered.lock().unwrap_or_else(PoisonError::into_inner);
        roots.into_iter().all(|r| covered.contains(r))
    }

    /// Whether a watched root changed since the last `clear`.
    pub fn changed(&self) -> bool {
        self.shared.changed.load(Ordering::Acquire)
    }

    /// Asks for a read as a change would, for one that started but never landed.
    pub fn mark(&self) {
        self.shared.changed.store(true, Ordering::Release);
    }

    /// Forgets the changes seen so far, as a read is about to start: one landing after this asks for the next.
    pub fn clear(&self) {
        self.shared.changed.store(false, Ordering::Release);
    }
}

fn start(shared: Arc<Shared>) -> mpsc::Sender<Msg> {
    let (to, from) = mpsc::channel();
    let seen = to.clone();
    let spawned = std::thread::Builder::new().name("git-watch".into()).spawn(move || {
        if let Some(backend) = system::backend(seen) {
            Worker { backend, shared, roots: HashMap::new(), watching: BTreeMap::new() }.run(&from);
        }
    });
    if spawned.is_err() {
        // Nothing is ever covered, so refresh keeps its timer.
        return mpsc::channel().0;
    }
    to
}

struct Worker<B: Backend> {
    backend: B,
    shared: Arc<Shared>,
    roots: HashMap<Root, Watched>,
    /// Every folder watched, as the union of the roots' plans: shared git folders are watched once.
    watching: BTreeMap<PathBuf, Depth>,
}

/// Whether the system watches a folder and everything under it at once, rather than each folder on its own.
const WHOLE_TREES: bool = !cfg!(target_os = "linux");

impl<B: Backend> Worker<B> {
    fn run(mut self, from: &mpsc::Receiver<Msg>) {
        while let Ok(msg) = from.recv() {
            match msg {
                Msg::Roots(roots) => self.set(roots),
                Msg::Seen(Seen::Paths(paths)) => self.saw(&paths),
                // A dropped change or an overflowed queue: whatever it was, read again.
                Msg::Seen(Seen::Lost) => self.shared.changed.store(true, Ordering::Release),
            }
        }
    }

    fn set(&mut self, roots: BTreeSet<Root>) {
        self.roots.retain(|r, _| roots.contains(r));
        self.covered(|c| c.retain(|r| roots.contains(r)));
        let new: Vec<Root> = roots.into_iter().filter(|r| !self.roots.contains_key(r)).collect();
        for root in new {
            let layout = layout(&real(root.path()));
            let Some(folders) = planned(&root, &layout) else { continue };
            self.roots.insert(root, Watched { ignored: ignores(&layout), layout, folders });
        }
        let refused = self.apply();
        let ok: Vec<Root> = self.roots.iter().filter(|(_, w)| !w.folders.keys().any(|f| refused.contains(f))).map(|(r, _)| r.clone()).collect();
        self.covered(|c| c.extend(ok));
        // A tree just watched may have changed before its watch was in place.
        self.shared.changed.store(true, Ordering::Release);
    }

    /// Watches the union of the roots' folders and stops watching the rest; returns the folders the system refused.
    fn apply(&mut self) -> BTreeSet<PathBuf> {
        let mut want: BTreeMap<PathBuf, Depth> = BTreeMap::new();
        for w in self.roots.values() {
            for (dir, depth) in &w.folders {
                let entry = want.entry(dir.clone()).or_insert(*depth);
                if *depth == Depth::All {
                    *entry = Depth::All;
                }
            }
        }
        let gone: Vec<PathBuf> = self.watching.iter().filter(|(d, m)| want.get(*d) != Some(*m)).map(|(d, _)| d.clone()).collect();
        for dir in gone {
            self.backend.unwatch(&dir);
            self.watching.remove(&dir);
        }
        let mut refused = BTreeSet::new();
        for (dir, depth) in want {
            if self.watching.contains_key(&dir) {
                continue;
            }
            match self.backend.watch(&dir, depth) {
                Ok(()) => {
                    self.watching.insert(dir, depth);
                }
                // A folder that went away before its watch: its parent's watch saw it go.
                Err(Unwatched::Gone) => {}
                Err(Unwatched::Refused) if !dir.exists() => {}
                Err(Unwatched::Refused) => {
                    refused.insert(dir);
                }
            }
        }
        refused
    }

    fn saw(&mut self, paths: &[PathBuf]) {
        let mut replan = BTreeSet::new();
        let mut rewatch = BTreeSet::new();
        for path in paths {
            let is_dir = path.is_dir();
            for (root, w) in &self.roots {
                if !counts(root, &w.layout, &w.ignored, path, is_dir) {
                    continue;
                }
                self.shared.changed.store(true, Ordering::Release);
                // A folder new to the watch (a tree's on Linux, git's worktree list appearing), or a watched one gone,
                // so one made again in its place is watched again.
                let moved = is_dir != w.folders.contains_key(path) && *path != w.layout.tree;
                if moved || path.file_name().is_some_and(|n| n == ".gitignore") {
                    replan.insert(root.clone());
                }
                // On Linux, a watched folder named by an event was made, removed or moved. Already made again by the time its
                // removal is read, it looks unchanged, but its watch went with the old one.
                if !WHOLE_TREES && is_dir && !moved && w.folders.contains_key(path) && *path != w.layout.tree {
                    rewatch.insert(path.clone());
                    // Its new folders went unseen too.
                    replan.insert(root.clone());
                }
            }
        }
        for dir in &rewatch {
            if self.watching.remove(dir).is_some() {
                self.backend.unwatch(dir);
            }
        }
        if replan.is_empty() {
            return;
        }
        for root in &replan {
            self.replan(root);
        }
        let refused = self.apply();
        // A folder watched again may have changed between its old watch and its new one.
        self.shared.changed.store(true, Ordering::Release);
        if !refused.is_empty() {
            let lost: Vec<Root> = self.roots.iter().filter(|(_, w)| w.folders.keys().any(|f| refused.contains(f))).map(|(r, _)| r.clone()).collect();
            self.covered(|c| lost.iter().for_each(|r| _ = c.remove(r)));
        }
    }

    /// Plans `root`'s watch again, after a folder came or went in it or what it ignores changed.
    fn replan(&mut self, root: &Root) {
        let Some(w) = self.roots.get_mut(root) else { return };
        w.ignored = ignores(&w.layout);
        match planned(root, &w.layout) {
            Some(folders) => w.folders = folders,
            None => {
                self.roots.remove(root);
                self.covered(|c| _ = c.remove(root));
            }
        }
    }

    fn covered(&self, f: impl FnOnce(&mut BTreeSet<Root>)) {
        f(&mut self.shared.covered.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

/// Linux's watch: inotify, one watch per folder, asking only for changes. notify's watch there also asks for every
/// file opened, and git and the build tools open files in a busy tree thousands of times a second.
#[cfg(target_os = "linux")]
mod system {
    use super::{Backend, Depth, Msg, Seen, Unwatched};
    use inotify::{EventMask, Inotify, WatchDescriptor, WatchMask, Watches};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex, PoisonError, mpsc};

    const MASK: WatchMask = WatchMask::CREATE
        .union(WatchMask::DELETE)
        .union(WatchMask::MODIFY)
        .union(WatchMask::CLOSE_WRITE)
        .union(WatchMask::MOVED_FROM)
        .union(WatchMask::MOVED_TO)
        .union(WatchMask::ATTRIB)
        .union(WatchMask::DELETE_SELF)
        .union(WatchMask::MOVE_SELF)
        .union(WatchMask::DONT_FOLLOW)
        .union(WatchMask::ONLYDIR);

    /// Which folder each watch is on, as the events name only the watch.
    type Names = Arc<Mutex<HashMap<WatchDescriptor, PathBuf>>>;

    pub(super) struct Inotified {
        watches: Watches,
        names: Names,
        by_path: HashMap<PathBuf, WatchDescriptor>,
        /// How many watched paths share each watch: a folder moved in the tree is one watch under its old and new name.
        uses: HashMap<WatchDescriptor, usize>,
    }

    /// Starts reading the system's changes on a thread of their own, sending them to `to`.
    pub(super) fn backend(to: mpsc::Sender<Msg>) -> Option<Inotified> {
        let mut inotify = Inotify::init().ok()?;
        let watches = inotify.watches();
        let names = Names::default();
        let read = names.clone();
        std::thread::Builder::new()
            .name("git-watch-read".into())
            .spawn(move || {
                let mut buf = vec![0; 64 * 1024];
                loop {
                    let seen = match inotify.read_events_blocking(&mut buf) {
                        Ok(events) => {
                            let names = read.lock().unwrap_or_else(PoisonError::into_inner);
                            let mut lost = false;
                            let mut paths = Vec::new();
                            for e in events {
                                if e.mask.contains(EventMask::Q_OVERFLOW) {
                                    lost = true;
                                } else if let Some(dir) = names.get(&e.wd) {
                                    paths.push(e.name.map_or_else(|| dir.clone(), |n| dir.join(n)));
                                }
                            }
                            if lost { Seen::Lost } else { Seen::Paths(paths) }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        // Not seen in practice; refresh then reads on its base gap, as it would on a timer.
                        Err(_) => {
                            std::thread::sleep(std::time::Duration::from_secs(1));
                            Seen::Lost
                        }
                    };
                    if matches!(&seen, Seen::Paths(p) if p.is_empty()) {
                        continue;
                    }
                    if to.send(Msg::Seen(seen)).is_err() {
                        return;
                    }
                }
            })
            .ok()?;
        Some(Inotified { watches, names, by_path: HashMap::new(), uses: HashMap::new() })
    }

    impl Backend for Inotified {
        fn watch(&mut self, dir: &Path, _depth: Depth) -> Result<(), Unwatched> {
            match self.watches.add(dir, MASK) {
                Ok(wd) => {
                    self.names.lock().unwrap_or_else(PoisonError::into_inner).insert(wd.clone(), dir.to_path_buf());
                    if self.by_path.insert(dir.to_path_buf(), wd.clone()).is_none() {
                        *self.uses.entry(wd).or_default() += 1;
                    }
                    Ok(())
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(Unwatched::Gone),
                Err(_) => Err(Unwatched::Refused),
            }
        }

        fn unwatch(&mut self, dir: &Path) {
            let Some(wd) = self.by_path.remove(dir) else { return };
            let uses = self.uses.entry(wd.clone()).or_default();
            *uses = uses.saturating_sub(1);
            if *uses == 0 {
                self.uses.remove(&wd);
                self.names.lock().unwrap_or_else(PoisonError::into_inner).remove(&wd);
                // Fails when the folder went away, which took its watch with it.
                let _ = self.watches.remove(wd);
            }
        }
    }
}

/// macOS's and Windows's watch: notify, over FSEvents and ReadDirectoryChangesW, which watch a folder whole.
#[cfg(not(target_os = "linux"))]
mod system {
    use super::{Backend, Depth, Msg, Seen, Unwatched};
    use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
    use std::path::Path;
    use std::sync::mpsc;

    pub(super) fn backend(to: mpsc::Sender<Msg>) -> Option<RecommendedWatcher> {
        notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let seen = match e {
                Ok(e) if matches!(e.kind, EventKind::Access(_)) => return,
                Ok(e) if e.need_rescan() => Seen::Lost,
                Ok(e) => Seen::Paths(e.paths),
                Err(_) => Seen::Lost,
            };
            let _ = to.send(Msg::Seen(seen));
        })
        .ok()
    }

    impl Backend for RecommendedWatcher {
        fn watch(&mut self, dir: &Path, depth: Depth) -> Result<(), Unwatched> {
            let mode = if depth == Depth::All { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
            Watcher::watch(self, dir, mode).map_err(|e| if matches!(e.kind, notify::ErrorKind::PathNotFound) { Unwatched::Gone } else { Unwatched::Refused })
        }

        fn unwatch(&mut self, dir: &Path) {
            let _ = Watcher::unwatch(self, dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Layout, Msg, Root, Seen, Watch, Worker, counts, layout, roots, shared_state, system, walk};
    use ignore::gitignore::{Gitignore, GitignoreBuilder};
    use std::collections::{BTreeMap, BTreeSet, HashMap};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A repository with one commit, `target/` ignored, and a linked worktree beside it.
    fn repo(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pocket-watch-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let main = dir.join("main");
        std::fs::create_dir_all(main.join("src")).unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        std::fs::write(main.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(main.join("src/a.rs"), "a\n").unwrap();
        git(&main, &["add", "."]);
        git(&main, &["commit", "-qm", "init"]);
        let linked = dir.join("linked");
        git(&main, &["worktree", "add", "-q", "-b", "fix", linked.to_str().unwrap()]);
        (super::real(&dir), super::real(&main), super::real(&linked))
    }

    fn none() -> Gitignore {
        Gitignore::empty()
    }

    fn target_ignored(tree: &Path) -> Gitignore {
        let mut b = GitignoreBuilder::new(tree);
        b.add_line(None, "target/").unwrap();
        b.build().unwrap()
    }

    fn main_checkout() -> Layout {
        Layout { tree: "/r".into(), git: Some(super::GitDirs { own: "/r/.git".into(), common: "/r/.git".into() }) }
    }

    fn linked_worktree() -> Layout {
        Layout { tree: "/w".into(), git: Some(super::GitDirs { own: "/r/.git/worktrees/w".into(), common: "/r/.git".into() }) }
    }

    #[test]
    fn a_file_git_tracks_or_could_counts_and_one_it_ignores_does_not() {
        let tree = Root::Tree("/r".into());
        let ignored = target_ignored(Path::new("/r"));
        assert!(counts(&tree, &main_checkout(), &ignored, Path::new("/r/src/a.rs"), false));
        assert!(counts(&tree, &main_checkout(), &ignored, Path::new("/r/new.txt"), false));
        assert!(!counts(&tree, &main_checkout(), &ignored, Path::new("/r/target/debug/build.o"), false));
        assert!(!counts(&tree, &main_checkout(), &ignored, Path::new("/r/target"), true));
    }

    #[test]
    fn git_counts_only_what_moves_head_the_index_a_branch_an_upstream_or_the_worktree_list() {
        let tree = Root::Tree("/r".into());
        let l = main_checkout();
        let moved = [
            "/r/.git/HEAD",
            "/r/.git/index",
            "/r/.git/packed-refs",
            "/r/.git/refs/heads/fix/a",
            "/r/.git/refs/remotes/origin/main",
            "/r/.git/refs/remotes",
            "/r/.git/config",
            "/r/.git/worktrees/w",
            "/r/.git/worktrees",
        ];
        for moved in moved {
            assert!(counts(&tree, &l, &none(), Path::new(moved), false), "{moved}");
        }
        for churn in [
            "/r/.git/objects/ab/cdef",
            "/r/.git/index.lock",
            "/r/.git/logs/HEAD",
            "/r/.git/FETCH_HEAD",
            "/r/.git/refs/tags/v1",
            "/r/.git/refs/heads/main.lock",
            "/r/.git/config.lock",
        ] {
            assert!(!counts(&tree, &l, &none(), Path::new(churn), false), "{churn}");
        }
    }

    #[test]
    fn a_linked_worktree_counts_its_own_head_and_index_and_the_branches_it_shares() {
        let tree = Root::Tree("/w".into());
        let l = linked_worktree();
        assert!(counts(&tree, &l, &none(), Path::new("/r/.git/worktrees/w/index"), false));
        assert!(counts(&tree, &l, &none(), Path::new("/r/.git/worktrees/w/HEAD"), false));
        assert!(counts(&tree, &l, &none(), Path::new("/r/.git/refs/heads/fix"), false));
        assert!(!counts(&tree, &l, &none(), Path::new("/r/.git/worktrees/w/logs/HEAD"), false));
        assert!(counts(&tree, &l, &none(), Path::new("/w/src/a.rs"), false));
    }

    #[test]
    fn a_checkout_read_for_its_worktrees_counts_git_and_its_folder_but_not_its_files() {
        let checkout = Root::Git("/r".into());
        let l = main_checkout();
        assert!(counts(&checkout, &l, &none(), Path::new("/r/.git/worktrees/w"), false));
        assert!(counts(&checkout, &l, &none(), Path::new("/r"), false));
        assert!(!counts(&checkout, &l, &none(), Path::new("/r/src/a.rs"), false));
    }

    #[test]
    fn a_nested_repository_inside_a_tree_does_not_count_its_git_folder() {
        let tree = Root::Tree("/r".into());
        assert!(!counts(&tree, &main_checkout(), &none(), Path::new("/r/vendor/lib/.git/index"), false));
        assert!(counts(&tree, &main_checkout(), &none(), Path::new("/r/vendor/lib/src.c"), false));
    }

    #[test]
    fn a_file_shown_from_outside_every_tree_leaves_the_timer_on() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (r, outside) = roots(s(&["/r", "/w"]), s(&["/r", "/p"]), s(&["/r/src/a.rs", "/w/b"]));
        assert!(!outside);
        assert_eq!(r.len(), 4);
        assert!(r.contains(&Root::Tree("/w".into())) && r.contains(&Root::Git("/p".into())));
        assert!(roots(s(&["/r"]), s(&[]), s(&["/rx/a"])).1);
    }

    #[test]
    fn lock_files_never_count_as_git_writes_through_them() {
        assert!(!shared_state(Path::new("HEAD.lock")));
        assert!(!shared_state(Path::new("packed-refs.lock")));
        assert!(shared_state(Path::new("packed-refs")));
    }

    #[test]
    fn a_linked_worktree_is_laid_out_with_its_own_git_folder_and_the_shared_one() {
        let (_dir, main, linked) = repo("layout");
        let l = layout(&linked.join("src"));
        assert_eq!(l.tree, linked);
        let git = l.git.unwrap();
        assert_eq!(git.own, main.join(".git/worktrees/linked"));
        assert_eq!(git.common, main.join(".git"));
        let m = layout(&main);
        assert_eq!(m.git.unwrap().own, main.join(".git"));
    }

    #[test]
    fn walking_a_tree_leaves_out_git_and_what_it_ignores() {
        let (_dir, main, _linked) = repo("walk");
        std::fs::create_dir_all(main.join("target/debug/deps")).unwrap();
        let found: BTreeSet<PathBuf> = walk(&main).unwrap().into_iter().collect();
        assert!(found.contains(&main) && found.contains(&main.join("src")));
        assert!(!found.iter().any(|d| d.starts_with(main.join("target")) || d.starts_with(main.join(".git"))));
    }

    fn until(what: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    /// Waits for the system's report of anything already done to arrive, then forgets it.
    fn settle(w: &Watch) {
        std::thread::sleep(Duration::from_millis(400));
        w.clear();
    }

    #[test]
    fn the_watch_sees_an_edit_a_commit_in_a_linked_worktree_and_not_build_output() {
        let (_dir, main, linked) = repo("live");
        let roots: BTreeSet<Root> = [Root::Tree(main.clone()), Root::Tree(linked.clone())].into();
        let mut w = Watch::default();
        w.watch(&roots);
        assert!(until(|| w.covers(&roots)), "both trees are watched");
        settle(&w);

        std::fs::create_dir_all(main.join("target/debug")).unwrap();
        std::fs::write(main.join("target/debug/out.o"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(600));
        assert!(!w.changed(), "build output doesn't count");

        std::fs::write(main.join("src/a.rs"), "b\n").unwrap();
        assert!(until(|| w.changed()), "an edit counts");
        settle(&w);

        std::fs::create_dir_all(linked.join("src/new")).unwrap();
        std::fs::write(linked.join("src/new/b.rs"), "b\n").unwrap();
        assert!(until(|| w.changed()), "a file in a new folder counts");
        settle(&w);
        std::fs::write(linked.join("src/new/b.rs"), "c\n").unwrap();
        assert!(until(|| w.changed()), "the new folder is watched too");
        settle(&w);

        git(&linked, &["add", "."]);
        git(&linked, &["commit", "-qm", "b"]);
        assert!(until(|| w.changed()), "a commit counts");
    }

    #[test]
    fn reading_files_does_not_count_and_a_folder_made_again_or_a_branch_folder_is_watched() {
        let (_dir, main, _linked) = repo("again");
        let roots: BTreeSet<Root> = [Root::Tree(main.clone())].into();
        let mut w = Watch::default();
        w.watch(&roots);
        assert!(until(|| w.covers(&roots)));
        settle(&w);

        // A plain status may write the index, to note files it found unchanged; that is a change.
        git(&main, &["--no-optional-locks", "status", "--porcelain"]);
        let _ = std::fs::read_to_string(main.join("src/a.rs")).unwrap();
        std::thread::sleep(Duration::from_millis(600));
        assert!(!w.changed(), "git reading the tree and opening its files don't count");

        std::fs::remove_dir_all(main.join("src")).unwrap();
        assert!(until(|| w.changed()), "a folder removed counts");
        std::fs::create_dir(main.join("src")).unwrap();
        settle(&w);
        std::fs::write(main.join("src/c.rs"), "c\n").unwrap();
        assert!(until(|| w.changed()), "the folder made again is watched");
        settle(&w);

        git(&main, &["branch", "feature/one"]);
        assert!(until(|| w.changed()), "a branch counts");
        settle(&w);
        git(&main, &["branch", "feature/two"]);
        assert!(until(|| w.changed()), "a branch in the folder the first one made counts");
    }

    #[test]
    fn a_fetch_from_outside_and_a_new_upstream_count() {
        let (_dir, main, _linked) = repo("fetch");
        let roots: BTreeSet<Root> = [Root::Tree(main.clone())].into();
        let mut w = Watch::default();
        w.watch(&roots);
        assert!(until(|| w.covers(&roots)));
        settle(&w);

        // What a first fetch writes, without a network: `refs/remotes` doesn't exist until then.
        git(&main, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        assert!(until(|| w.changed()), "the first remote-tracking branch counts");
        settle(&w);
        git(&main, &["update-ref", "refs/remotes/origin/fix", "HEAD"]);
        assert!(until(|| w.changed()), "a later fetch counts, as the folder the first one made is watched");
        settle(&w);

        git(&main, &["config", "branch.main.remote", "origin"]);
        assert!(until(|| w.changed()), "setting an upstream counts");
    }

    #[test]
    fn a_root_no_longer_asked_for_is_not_covered() {
        let (_dir, main, linked) = repo("drop");
        let mut w = Watch::default();
        w.watch(&[Root::Tree(main.clone()), Root::Git(linked.clone())].into());
        assert!(until(|| w.covers(&[Root::Tree(main.clone()), Root::Git(linked.clone())])));
        w.watch(&[Root::Tree(main.clone())].into());
        assert!(until(|| !w.covers(&[Root::Git(linked.clone())])));
        assert!(w.covers(&[Root::Tree(main)]));
    }

    #[test]
    fn a_folder_made_again_before_its_removal_is_read_is_watched_again() {
        let (_dir, main, _linked) = repo("race");
        let (to, from) = mpsc::channel();
        let backend = system::backend(to).unwrap();
        let mut w = Worker { backend, shared: Arc::default(), roots: HashMap::new(), watching: BTreeMap::new() };
        w.set([Root::Tree(main.clone())].into());
        let read = |w: &mut Worker<_>| {
            std::thread::sleep(Duration::from_millis(400));
            while let Ok(msg) = from.try_recv() {
                if let Msg::Seen(Seen::Paths(paths)) = msg {
                    w.saw(&paths);
                }
            }
            w.shared.changed.swap(false, Ordering::AcqRel)
        };
        read(&mut w);

        std::fs::remove_dir_all(main.join("src")).unwrap();
        std::fs::create_dir(main.join("src")).unwrap();
        assert!(read(&mut w), "the folder removed and made again counts");
        std::fs::write(main.join("src/c.rs"), "c\n").unwrap();
        assert!(read(&mut w), "a file in the folder made again counts");
    }
}
