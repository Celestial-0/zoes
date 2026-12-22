use super::{Changes, ChangesEvent};
use crate::desktop::Desktop;
use crate::git_ui::diff::At;
use crate::modals::new_session::listed_branches;
use git::FileStat;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use store::scope::{Against, Scope};
use workspace::Doc;

/// A branch the Compare menu offers: the worktree's base, which a pick keeps following, or another.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Base(String),
    Branch(String),
}

impl Choice {
    pub fn against(&self) -> Against {
        match self {
            Choice::Base(_) => Against::Base,
            Choice::Branch(b) => Against::Ref(b.clone()),
        }
    }
}

/// The branch `against` names in a worktree whose base is `base`, or a turn's `start..end`; `None` for a base it doesn't have.
pub fn branch_named(against: &Against, base: Option<&str>) -> Option<String> {
    match against {
        Against::Base => base.map(str::to_string),
        Against::Ref(b) => Some(b.clone()),
        Against::Turn { range, .. } => Some(range.clone()),
    }
}

/// A chat turn the scope's turn list offers, as pocketd checkpointed it.
#[derive(Clone, Debug, PartialEq)]
pub struct TurnChoice {
    /// The chat's title and the turn's number in it.
    pub label: String,
    /// The turn's number in its chat, from 1.
    pub number: usize,
    /// The chat's title.
    pub chat: String,
    /// The prompt that started the turn; "" when the chat's timeline isn't held.
    pub prompt: String,
    pub range: String,
    pub files: usize,
    pub added: usize,
    pub removed: usize,
    pub at: i64,
}

impl TurnChoice {
    pub fn against(&self) -> Against {
        Against::Turn { range: self.range.clone(), label: self.label.clone() }
    }
}

/// How many turns' files are kept before they're all let go.
const KEPT_TURNS: usize = 200;

/// How many turns the list offers, newest first.
pub(crate) const TURNS_LISTED: usize = 20;

/// The ended turns of the chats in a work tree, newest first, each numbered among its chat's turns, named by `title`, its chat's
/// title, and carrying the `prompt` at its item seq.
pub fn turn_choices<'a>(
    turns: impl Iterator<Item = (&'a str, &'a agents::checkpoints::Turn)>,
    title: impl Fn(&str) -> String,
    prompt: impl Fn(&str, i64) -> Option<String>,
) -> Vec<TurnChoice> {
    let mut by_chat: std::collections::BTreeMap<&str, Vec<&agents::checkpoints::Turn>> = Default::default();
    for (agent, turn) in turns {
        by_chat.entry(agent).or_default().push(turn);
    }
    let mut out = Vec::new();
    for (agent, mut turns) in by_chat {
        turns.sort_by_key(|t| t.item_seq);
        let name = title(agent);
        for (n, turn) in turns.into_iter().enumerate() {
            let Some(range) = turn.range() else { continue };
            if turn.files == 0 {
                continue;
            }
            let label = format!("Turn {} · {name}", n + 1);
            let prompt = prompt(agent, turn.item_seq).unwrap_or_default();
            out.push(TurnChoice {
                label,
                number: n + 1,
                chat: name.clone(),
                prompt,
                range,
                files: turn.files,
                added: turn.added,
                removed: turn.removed,
                at: turn.at,
            });
        }
    }
    out.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.label.cmp(&b.label)));
    out
}

/// The branches holding `search`: the base, then the others as the new session's branch menu lists them, less `current`.
pub fn choices(base: Option<&str>, current: &str, branches: &[(String, Option<i64>)], remote: &[String], search: &str) -> Vec<Choice> {
    let needle = search.trim().to_lowercase();
    let mut out: Vec<Choice> = base.filter(|b| b.to_lowercase().contains(&needle)).map(|b| Choice::Base(b.to_string())).into_iter().collect();
    let listed = listed_branches(branches, remote, search).into_iter().map(|(local, b)| if local.is_some() { b.to_string() } else { format!("origin/{b}") });
    out.extend(listed.filter(|b| Some(b.as_str()) != base && b != current).map(Choice::Branch));
    out
}

/// Which of the scope's segments is picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Uncommitted,
    Turns,
    Branch,
}

impl Segment {
    pub fn of(scope: &Scope) -> Segment {
        match &scope.against {
            _ if !scope.compare => Segment::Uncommitted,
            Against::Turn { .. } => Segment::Turns,
            _ => Segment::Branch,
        }
    }
}

/// A Compare read for a worktree: the ref it was against, and the files it found; `None` when the ref named no commit.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub cwd: String,
    pub against: String,
    pub files: Option<Arc<[FileStat]>>,
}

#[derive(Debug, PartialEq)]
pub enum Landed {
    Same,
    Changed,
    /// The scope fell back to the base, which is to be read now.
    Again,
}

/// The Compare on screen and why a worktree's scope last fell back to the base; plain data, so it tests without GPUI.
#[derive(Debug, Default, PartialEq)]
pub struct CompareView {
    pub(crate) shown: Option<Shown>,
    /// The worktree whose scope fell back, and what to say there until its scope changes.
    notice: Option<(String, String)>,
    /// The read last started and not shown, so a redraw doesn't start another; kept when git failed to answer, leaving the retry to the next refresh.
    pub(crate) pending: Option<(String, String)>,
    /// Turns read before, by worktree and range: a turn's two checkpoints never move, so neither do its files.
    turns: HashMap<(String, String), Arc<[FileStat]>>,
    /// Turns read ahead of a pick, or being read: each once, as one that failed or lost a checkpoint is read again only when picked.
    reading: HashSet<(String, String)>,
}

impl CompareView {
    /// The Compare on screen, if it was read for `cwd` against `against`.
    pub fn get(&self, cwd: &str, against: &str) -> Option<&Shown> {
        self.shown.as_ref().filter(|s| s.cwd == cwd && s.against == against)
    }

    /// Whether `cwd`'s Compare against `against` is neither on screen nor being read.
    pub fn needs_read(&self, cwd: &str, against: &str) -> bool {
        self.get(cwd, against).is_none() && self.pending.as_ref().is_none_or(|(c, a)| c != cwd || a != against)
    }

    /// Keeps a turn's files, read for `cwd` across `range`.
    pub fn keep_turn(&mut self, cwd: &str, range: &str, files: Arc<[FileStat]>) {
        let key = (cwd.to_string(), range.to_string());
        if self.turns.len() >= KEPT_TURNS {
            self.turns.clear();
        }
        self.turns.insert(key, files);
    }

    /// Shows the turn `range` of `cwd` at once if it was read before; false when it has to be read.
    pub fn show_kept(&mut self, cwd: &str, range: &str) -> bool {
        let Some(files) = self.turns.get(&(cwd.to_string(), range.to_string())) else { return false };
        self.shown = Some(Shown { cwd: cwd.to_string(), against: range.to_string(), files: Some(files.clone()) });
        true
    }

    /// Of `ranges`, the turns of `cwd` neither kept nor being read, now marked as being read.
    pub fn claim_unread<'a>(&mut self, cwd: &str, ranges: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut out = Vec::new();
        for range in ranges {
            let key = (cwd.to_string(), range.to_string());
            if !self.turns.contains_key(&key) && self.reading.insert(key) {
                out.push(range.to_string());
            }
        }
        out
    }

    /// The ref the Compare on screen is against, which its rows open.
    pub fn against(&self) -> Option<&str> {
        self.shown.as_ref().map(|s| s.against.as_str())
    }

    /// Why `cwd`'s scope fell back to the base, if it did.
    pub fn notice(&self, cwd: &str) -> Option<&str> {
        self.notice.as_ref().filter(|(c, _)| c == cwd).map(|(_, n)| n.as_str())
    }

    /// Forgets why `cwd`'s scope fell back, as it changed since.
    pub fn forget_notice(&mut self, cwd: &str) {
        if self.notice(cwd).is_some() {
            self.notice = None;
        }
    }

    /// Points `cwd`'s `scope` back at the base after `gone`, what it compared against, went away, and says so; false when it was on the base already.
    pub fn fall_back(&mut self, cwd: &str, scope: &mut Scope, gone: &str) -> bool {
        let notice = match &scope.against {
            Against::Base => return false,
            Against::Turn { label, .. } => i18n::tf("{} isn't checkpointed any more, so this compares with the base.", &[label]),
            Against::Ref(_) => i18n::tf("Can't find {}, so this compares with the base.", &[gone]),
        };
        scope.against = Against::Base;
        self.notice = Some((cwd.to_string(), notice));
        true
    }

    /// Shows `read`, the Compare of `cwd` against `against`; a ref that named no commit points `scope` back at the base, to read again, and git failing to answer keeps what's shown.
    pub fn land(&mut self, cwd: &str, against: String, read: Result<Option<Vec<FileStat>>, String>, scope: &mut Scope) -> Landed {
        let Ok(read) = read else { return Landed::Same };
        if self.pending.as_ref().is_some_and(|(c, a)| c == cwd && *a == against) {
            self.pending = None;
        }
        if read.is_none() && self.fall_back(cwd, scope, &against) {
            return Landed::Again;
        }
        let shown = Shown { cwd: cwd.to_string(), against, files: read.map(Arc::from) };
        if self.shown.as_ref() == Some(&shown) {
            return Landed::Same;
        }
        self.shown = Some(shown);
        Landed::Changed
    }
}

impl Desktop {
    pub(crate) fn scope(&self, cwd: &str) -> Scope {
        self.store.scopes.get(cwd).cloned().unwrap_or_default()
    }

    /// The name the turn list gives `agent`'s turns: its chat's title.
    pub(crate) fn turn_title(&self, agent: &str) -> String {
        self.agents.get(agent).map(|a| a.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| i18n::t("Chat").into())
    }

    /// Shows in Changes what the turn `agent`'s prompt at `item_seq` started changed, as a Compare of its two checkpoints.
    pub(crate) fn show_turn(&mut self, agent: &str, item_seq: i64, cx: &mut Context<Self>) {
        let Some(turn) = self.agents.checkpoints.turn(agent, item_seq) else { return };
        let top = turn.top.clone();
        let Some(range) = turn.range() else { return };
        let turns = self.agents.checkpoints.of(agent).iter().map(|t| (agent, t));
        let Some(choice) = turn_choices(turns, |a| self.turn_title(a), |_, _| None).into_iter().find(|c| c.range == range) else { return };
        self.set_scope(top, Scope { compare: true, against: choice.against() }, cx);
        self.show_panel(workspace::Panel::Changes, cx);
    }

    /// The first line of the prompt at `item_seq` in `agent`'s chat, if its timeline is held.
    pub(crate) fn turn_prompt(&self, agent: &str, item_seq: i64) -> Option<String> {
        let item = self.agents.timelines.get(agent)?.iter().find(|i| i.seq == item_seq && i.kind == "user")?;
        item.text.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
    }

    pub(super) fn set_scope(&mut self, cwd: String, scope: Scope, cx: &mut Context<Self>) {
        if scope == Scope::default() {
            self.store.scopes.remove(&cwd);
        } else {
            self.store.scopes.insert(cwd, scope);
        }
        self.save_soon(cx);
    }
}

impl Changes {
    pub(super) fn compare_branch(&self) -> Option<String> {
        let scope = &self.inputs.scope;
        let base = self.inputs.repo.as_ref().and_then(|r| r.base.as_deref());
        scope.compare.then(|| branch_named(&scope.against, base)).flatten()
    }

    /// Reads the shown worktree's Compare off the UI thread; a turn read before shows at once.
    pub(crate) fn load_compare(&mut self, cx: &mut Context<Self>) {
        let Some(cwd) = self.inputs.cwd.clone() else { return };
        let Some(against) = self.compare_branch() else { return };
        if self.turn_scope() && self.view.show_kept(&cwd, &against) {
            return cx.notify();
        }
        self.view.pending = Some((cwd.clone(), against.clone()));
        let task = cx.background_executor().spawn({
            let (cwd, against) = (cwd.clone(), against.clone());
            async move { git::compare::read(&hosts::runner_for(&cwd), &cwd, &against) }
        });
        cx.spawn(async move |this, cx| {
            let read = task.await;
            this.update(cx, |_, cx| cx.emit(ChangesEvent::Compared { cwd, against, read })).ok();
        })
        .detach();
    }

    pub(crate) fn land_compare(&mut self, cwd: String, against: String, read: Result<Option<Vec<FileStat>>, String>, cx: &mut Context<Self>) {
        if self.inputs.cwd.as_ref() != Some(&cwd) || self.compare_branch().as_ref() != Some(&against) {
            return;
        }
        if let (true, Ok(Some(files))) = (self.turn_scope(), &read) {
            self.view.keep_turn(&cwd, &against, Arc::from(files.clone()));
        }
        let mut scope = self.inputs.scope.clone();
        match self.view.land(&cwd, against, read, &mut scope) {
            Landed::Same => {}
            Landed::Changed => cx.notify(),
            Landed::Again => {
                self.inputs.scope = scope.clone();
                cx.emit(ChangesEvent::Scope(cwd, scope));
                cx.notify();
                self.load_compare(cx);
            }
        }
    }

    fn turn_scope(&self) -> bool {
        matches!(self.inputs.scope.against, Against::Turn { .. })
    }

    /// Reads the listed turns' files in the background, one after another, so picking one shows it at once.
    pub(super) fn read_turns_ahead(&mut self, cx: &mut Context<Self>) {
        let Some(cwd) = self.inputs.cwd.clone() else { return };
        let ranges = self.view.claim_unread(&cwd, self.inputs.turns.iter().map(|t| t.range.as_str()));
        if ranges.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for range in ranges {
                let read = cx.background_executor().spawn({
                    let (cwd, range) = (cwd.clone(), range.clone());
                    async move { git::compare::read(&hosts::runner_for(&cwd), &cwd, &range) }
                });
                let read = read.await;
                let kept = this.update(cx, |c, _| {
                    if let Ok(Some(files)) = read {
                        c.view.keep_turn(&cwd, &range, Arc::from(files));
                    }
                });
                if kept.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Changes the shown worktree's scope and reads its Compare again.
    pub(crate) fn change_scope(&mut self, change: impl FnOnce(&mut Scope), cx: &mut Context<Self>) {
        let Some(cwd) = self.inputs.cwd.clone() else { return };
        let mut scope = self.inputs.scope.clone();
        change(&mut scope);
        self.view.forget_notice(&cwd);
        self.inputs.scope = scope.clone();
        cx.emit(ChangesEvent::Scope(cwd, scope));
        self.load_compare(cx);
        cx.notify();
    }

    pub(super) fn pick_compare(&mut self, against: Against, cx: &mut Context<Self>) {
        self.compare_menu = false;
        self.change_scope(
            |s| {
                s.compare = true;
                s.against = against;
            },
            cx,
        );
    }

    /// Opens the branch menu emptied and focused, listing the worktree's branches once git has read them.
    pub(crate) fn toggle_compare_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare_menu = !self.compare_menu;
        (self.menu, self.commit_menu) = (false, false);
        cx.notify();
        let Some(cwd) = self.inputs.cwd.clone().filter(|_| self.compare_menu) else { return };
        self.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        let task = cx.background_executor().spawn({
            let cwd = cwd.clone();
            async move {
                let runner = hosts::runner_for(&cwd);
                (git::dated_branches(&runner, &cwd), git::origin_branches(&runner, &cwd))
            }
        });
        cx.spawn(async move |this, cx| {
            let (branches, remote) = task.await;
            this.update(cx, |c, cx| {
                if c.inputs.cwd.as_ref() == Some(&cwd) {
                    (c.branches, c.remote) = (branches, remote);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The branches the menu offers for what its search holds.
    pub(super) fn compare_choices(&self, cx: &App) -> Vec<Choice> {
        let Some(repo) = self.inputs.repo.as_deref() else { return Vec::new() };
        choices(repo.base.as_deref(), &repo.branch, &self.branches, &self.remote, &self.search.read(cx).value())
    }

    /// Opens `path` as the Compare on screen shows it.
    /// Shows a Compare's file beside the list; a double click opens it in a tab of its own.
    pub(crate) fn open_compare_file(&mut self, path: String, pin: bool, cx: &mut Context<Self>) {
        let Some(against) = self.view.against().map(str::to_string) else { return };
        if pin {
            cx.emit(ChangesEvent::OpenDoc(Doc::CompareFile { against, path }, true));
        } else {
            self.show(path, At::Compare(against), cx);
        }
    }

    pub(crate) fn compared_first(&self) -> Option<String> {
        self.view.shown.as_ref().and_then(|s| s.files.as_ref()?.first()).map(|f| f.path.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, CompareView, Landed, Segment, branch_named, choices, turn_choices};
    use agents::checkpoints::Turn;
    use git::FileStat;
    use store::scope::{Against, Scope};

    fn file(path: &str) -> FileStat {
        FileStat { path: path.into(), added: 1, removed: 0, staged: false, unstaged: false, status: 'M', old_path: None }
    }

    #[test]
    fn a_compare_is_against_the_base_when_there_is_one_or_the_branch_picked() {
        assert_eq!(branch_named(&Against::Base, Some("origin/main")), Some("origin/main".into()));
        assert_eq!(branch_named(&Against::Base, None), None);
        assert_eq!(branch_named(&Against::Ref("feat/x".into()), None), Some("feat/x".into()));
    }

    #[test]
    fn a_read_shows_once_and_again_only_when_it_changed() {
        let mut view = CompareView { pending: Some(("/w/fix".into(), "main".into())), ..CompareView::default() };
        let mut scope = Scope { compare: true, ..Scope::default() };
        let read = Ok(Some(vec![file("a.rs")]));
        assert_eq!(view.land("/w/fix", "main".into(), read.clone(), &mut scope), Landed::Changed);
        assert_eq!(view.pending, None);
        assert_eq!(view.land("/w/fix", "main".into(), read, &mut scope), Landed::Same);
        assert!(view.get("/w/fix", "main").is_some());
        assert!(view.get("/w/other", "main").is_none());
        assert!(view.get("/w/fix", "dev").is_none());
    }

    #[test]
    fn a_compare_needs_reading_unless_it_is_shown_or_being_read() {
        let mut view = CompareView::default();
        assert!(view.needs_read("/w/fix", "main"));
        view.pending = Some(("/w/fix".into(), "main".into()));
        assert!(!view.needs_read("/w/fix", "main"));
        assert!(view.needs_read("/w/fix", "dev"));
        view.land("/w/fix", "main".into(), Ok(Some(Vec::new())), &mut Scope { compare: true, ..Scope::default() });
        assert!(!view.needs_read("/w/fix", "main"));
    }

    #[test]
    fn git_failing_to_answer_keeps_what_is_shown_and_the_scope_and_waits_for_the_next_refresh() {
        let mut view = CompareView::default();
        let mut scope = Scope { compare: true, against: Against::Ref("feat".into()) };
        assert_eq!(view.land("/w/fix", "feat".into(), Ok(Some(Vec::new())), &mut scope), Landed::Changed);
        view.pending = Some(("/w/fix".into(), "feat".into()));
        assert_eq!(view.land("/w/fix", "feat".into(), Err("not connected".into()), &mut scope), Landed::Same);
        assert_eq!(scope.against, Against::Ref("feat".into()));
        assert!(view.get("/w/fix", "feat").is_some());
        assert_eq!(view.pending, Some(("/w/fix".into(), "feat".into())), "a redraw doesn't ask again");
    }

    #[test]
    fn a_ref_that_went_away_falls_back_to_the_base_and_says_so_in_that_worktree_until_its_scope_changes() {
        let mut view = CompareView::default();
        let mut scope = Scope { compare: true, against: Against::Ref("old-branch".into()) };
        assert_eq!(view.land("/w/fix", "old-branch".into(), Ok(None), &mut scope), Landed::Again);
        assert_eq!(scope, Scope { compare: true, against: Against::Base });
        assert_eq!(view.notice("/w/fix"), Some("Can't find old-branch, so this compares with the base."));
        assert_eq!(view.notice("/w/other"), None);
        view.forget_notice("/w/other");
        assert!(view.notice("/w/fix").is_some());
        view.forget_notice("/w/fix");
        assert_eq!(view.notice("/w/fix"), None);
    }

    #[test]
    fn a_base_that_names_no_commit_shows_as_missing_instead_of_falling_back() {
        let mut view = CompareView::default();
        let mut scope = Scope { compare: true, ..Scope::default() };
        assert_eq!(view.land("/w/fix", "origin/main".into(), Ok(None), &mut scope), Landed::Changed);
        assert_eq!(view.get("/w/fix", "origin/main").map(|s| s.files.is_none()), Some(true));
        assert_eq!(view.notice("/w/fix"), None);
    }

    fn labels(choices: &[Choice]) -> Vec<String> {
        choices
            .iter()
            .map(|c| match c {
                Choice::Base(b) => format!("base {b}"),
                Choice::Branch(b) => b.clone(),
            })
            .collect()
    }

    #[test]
    fn the_menu_offers_the_base_then_the_other_branches_but_not_the_one_checked_out() {
        let branches = [("main".to_string(), None), ("mine".to_string(), None), ("old".to_string(), None)];
        assert_eq!(labels(&choices(Some("origin/main"), "mine", &branches, &["remote-only".into()], "")), ["base origin/main", "main", "old"]);
    }

    #[test]
    fn a_search_filters_the_base_and_the_local_and_remote_branches() {
        let branches = [("feat/y".to_string(), None), ("main".to_string(), None)];
        let remote = ["feat/z".to_string(), "main".to_string()];
        assert_eq!(labels(&choices(Some("origin/main"), "mine", &branches, &remote, "feat")), ["feat/y", "origin/feat/z"]);
        assert_eq!(labels(&choices(Some("origin/main"), "mine", &branches, &remote, "main")), ["base origin/main", "main"]);
        assert!(choices(Some("origin/main"), "mine", &branches, &remote, "v1.2").is_empty());
    }

    #[test]
    fn picking_the_base_follows_it_and_another_branch_names_it() {
        assert_eq!(Choice::Base("origin/main".into()).against(), Against::Base);
        assert_eq!(Choice::Branch("origin/feat/z".into()).against(), Against::Ref("origin/feat/z".into()));
    }

    fn turn(item_seq: i64, at: i64, end: &str) -> Turn {
        Turn { item_seq, top: "/w/app".into(), start: format!("s{item_seq}"), end: end.into(), files: 2, at, ..Turn::default() }
    }

    #[test]
    fn the_menu_offers_each_chats_ended_turns_newest_first_numbered_within_their_chat() {
        let a = [turn(1, 10, "e1"), turn(5, 30, "e5"), turn(9, 50, "")];
        let b = [turn(3, 20, "e3")];
        let all = a.iter().map(|t| ("h/a", t)).chain(b.iter().map(|t| ("h/b", t)));
        let prompt = |agent: &str, seq| (agent == "h/a" && seq == 5).then(|| "make the button blue".to_string());
        let offered = turn_choices(all, |agent| if agent == "h/a" { "Fix login".into() } else { "Docs".into() }, prompt);
        let shown: Vec<_> = offered.iter().map(|t| (t.label.as_str(), t.range.as_str(), t.number, t.prompt.as_str())).collect();
        assert_eq!(
            shown,
            [("Turn 2 · Fix login", "s5..e5", 2, "make the button blue"), ("Turn 1 · Docs", "s3..e3", 1, ""), ("Turn 1 · Fix login", "s1..e1", 1, "")]
        );
    }

    #[test]
    fn a_turn_that_changed_no_file_is_left_out_but_keeps_the_numbering() {
        let quiet = Turn { files: 0, ..turn(3, 20, "e3") };
        let turns = [turn(1, 10, "e1"), quiet, turn(5, 30, "e5")];
        let offered = turn_choices(turns.iter().map(|t| ("h/a", t)), |_| "Fix login".into(), |_, _| None);
        let numbers: Vec<_> = offered.iter().map(|t| t.number).collect();
        assert_eq!(numbers, [3, 1]);
    }

    #[test]
    fn the_scope_picks_uncommitted_a_turn_or_a_branch() {
        let turn = Against::Turn { range: "s1..e1".into(), label: "Turn 1 · Docs".into() };
        assert_eq!(Segment::of(&Scope::default()), Segment::Uncommitted);
        assert_eq!(Segment::of(&Scope { compare: false, against: turn.clone() }), Segment::Uncommitted);
        assert_eq!(Segment::of(&Scope { compare: true, against: turn }), Segment::Turns);
        assert_eq!(Segment::of(&Scope { compare: true, against: Against::Ref("main".into()) }), Segment::Branch);
        assert_eq!(Segment::of(&Scope { compare: true, against: Against::Base }), Segment::Branch);
    }

    #[test]
    fn a_turn_compares_its_two_checkpoints() {
        let against = Against::Turn { range: "s1..e1".into(), label: "Turn 1 · Fix login".into() };
        assert_eq!(branch_named(&against, Some("origin/main")), Some("s1..e1".into()));
    }

    #[test]
    fn a_turn_whose_checkpoints_went_away_falls_back_to_the_base_and_names_the_turn() {
        let mut view = CompareView::default();
        let mut scope = Scope { compare: true, against: Against::Turn { range: "s1..e1".into(), label: "Turn 1 · Docs".into() } };
        assert_eq!(view.land("/w/fix", "s1..e1".into(), Ok(None), &mut scope), Landed::Again);
        assert_eq!(scope.against, Against::Base);
        assert_eq!(view.notice("/w/fix"), Some("Turn 1 · Docs isn't checkpointed any more, so this compares with the base."));
    }

    #[test]
    fn a_turn_read_before_shows_at_once_and_is_read_ahead_only_once() {
        let mut view = CompareView::default();
        assert!(!view.show_kept("/w/fix", "a..b"), "never read");
        assert_eq!(view.claim_unread("/w/fix", ["a..b", "b..c"]), ["a..b", "b..c"]);
        assert!(view.claim_unread("/w/fix", ["a..b", "b..c"]).is_empty(), "already being read");
        view.keep_turn("/w/fix", "a..b", vec![file("a.rs")].into());
        assert!(view.show_kept("/w/fix", "a..b"));
        assert_eq!(view.against(), Some("a..b"));
        assert!(view.get("/w/fix", "a..b").is_some());
        assert!(!view.show_kept("/w/other", "a..b"), "another worktree's turn");
        assert!(!view.show_kept("/w/fix", "b..c"), "read ahead without an answer, so read when picked");
        assert!(view.claim_unread("/w/fix", ["b..c"]).is_empty(), "and not read ahead again");
    }
}
