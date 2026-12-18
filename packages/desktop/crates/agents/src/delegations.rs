use serde::Deserialize;
use std::collections::HashMap;

/// One session a chat delegated to, as pocketd lists it.
#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Delegation {
    pub environment_id: String,
    pub machine_name: String,
    pub placed_auto: bool,
    pub result_branch: String,
    pub task_id: String,
    pub parent_id: String,
    pub child_id: String,
    pub title: String,
    /// The provider the child runs on.
    pub agent: String,
    /// `queued`, `starting`, `working`, `completed`, `failed` or `cancelled`.
    pub status: String,
    /// What the child asks the user, while it waits on the answer.
    pub question: String,
    /// Unix ms.
    pub created_at: i64,
    /// Unix ms; 0 until it settles.
    pub settled_at: i64,
    /// The pull request it opened.
    pub pr: Option<crate::bots::PrRef>,
    /// What it found, once it completed.
    pub summary: String,
    /// Its latest steps, at most 5, oldest first; `earlier` came before them.
    pub steps: Vec<WorkStep>,
    pub earlier: u32,
    /// How many steps its own task list has, when it keeps one.
    pub total: Option<u32>,
    pub branch: String,
    /// What it changed on its branch, once it settled.
    pub diff: Option<WorkDiff>,
    /// Why it is queued: "slot" (a free slot) or "start" (the owner's Start).
    pub queued_for: String,
    /// The permission it waits on.
    pub ask: Option<WorkerAsk>,
    /// The goal it works toward, shared by every task of it.
    pub goal: Option<Box<crate::goals::Goal>>,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct WorkStep {
    pub text: String,
    /// "done", "cur", "todo" or "fail".
    pub state: String,
}

#[derive(Deserialize, Default, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct WorkDiff {
    pub additions: u32,
    pub deletions: u32,
    pub files: u32,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct WorkerAsk {
    pub request_id: String,
    pub agent_id: String,
    pub command: String,
}

/// Where a delegation stands, as its row shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Working,
    /// Waiting on the user's answer.
    Asking,
    Done,
    Failed,
    Stopped,
}

impl Phase {
    pub fn settled(self) -> bool {
        matches!(self, Phase::Done | Phase::Failed | Phase::Stopped)
    }
}

impl Delegation {
    pub fn pr_child(&self) -> Option<&str> {
        (self.pr.is_none() && !self.branch.is_empty() && !self.child_id.is_empty()).then_some(self.child_id.as_str())
    }

    pub fn phase(&self) -> Phase {
        match self.status.as_str() {
            "queued" | "starting" => Phase::Starting,
            "completed" => Phase::Done,
            "failed" => Phase::Failed,
            "cancelled" => Phase::Stopped,
            _ if !self.question.is_empty() || self.ask.is_some() => Phase::Asking,
            _ => Phase::Working,
        }
    }

    /// "Step 5 of 5": the step it is on, or the last it did, of all it has; none without steps.
    pub fn step_of(&self) -> Option<(u32, u32)> {
        let shown = self.steps.len() as u32;
        let at = self.steps.iter().rposition(|s| s.state != "todo").map_or(0, |i| i as u32 + 1);
        (shown > 0).then(|| (self.earlier + at, self.total.unwrap_or(self.earlier + shown).max(self.earlier + at)))
    }

    /// Ms from creation to `now`, or to when it settled.
    pub fn elapsed_ms(&self, now: i64) -> i64 {
        let end = if self.phase().settled() && self.settled_at > 0 { self.settled_at } else { now };
        (end - self.created_at).max(0)
    }
}

/// A follow-up is a new delegation in the same conversation. Queued tasks have no child yet. Hand-offs of two goals
/// to one Home chat share its child, so each goal keeps its own row.
pub fn threads(items: &[Delegation]) -> Vec<&Delegation> {
    let mut seen = std::collections::HashSet::new();
    let mut rows: Vec<_> = items.iter().rev().filter(|d| d.child_id.is_empty() || seen.insert((&d.child_id, d.goal.as_ref().map(|g| &g.id)))).collect();
    rows.reverse();
    rows
}

/// How many of a chat's delegations are in each phase.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub total: usize,
    pub starting: usize,
    pub working: usize,
    pub asking: usize,
    pub done: usize,
    pub failed: usize,
    pub stopped: usize,
}

/// What a collapsed panel says first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Headline {
    Asking(usize),
    Working(usize),
    /// All settled: how many ended well and how many failed.
    Settled {
        done: usize,
        failed: usize,
    },
}

impl Counts {
    pub fn of<'a>(items: impl Iterator<Item = &'a Delegation>) -> Self {
        let mut c = Counts::default();
        for d in items {
            c.total += 1;
            match d.phase() {
                Phase::Starting => c.starting += 1,
                Phase::Working => c.working += 1,
                Phase::Asking => c.asking += 1,
                Phase::Done => c.done += 1,
                Phase::Failed => c.failed += 1,
                Phase::Stopped => c.stopped += 1,
            }
        }
        c
    }

    /// There are tasks and every one has ended.
    pub fn settled(&self) -> bool {
        self.total > 0 && self.starting + self.working + self.asking == 0
    }

    pub fn headline(&self) -> Headline {
        if self.asking > 0 {
            Headline::Asking(self.asking)
        } else if self.starting + self.working > 0 {
            Headline::Working(self.starting + self.working)
        } else {
            Headline::Settled { done: self.done + self.stopped, failed: self.failed }
        }
    }
}

/// Each chat's delegations, by the chat's agent id.
#[derive(Default, Debug)]
pub struct Delegations {
    by_parent: HashMap<String, Vec<Delegation>>,
}

impl Delegations {
    pub fn of(&self, parent: &str) -> &[Delegation] {
        self.by_parent.get(parent).map_or(&[], Vec::as_slice)
    }

    /// Takes `parent`'s whole list, as `agent.delegations` answers it.
    pub fn replace(&mut self, parent: &str, mut items: Vec<Delegation>) {
        items.sort_by_key(|d| d.created_at);
        if items.is_empty() {
            self.by_parent.remove(parent);
        } else {
            self.by_parent.insert(parent.to_string(), items);
        }
    }

    /// Takes one change, as `delegation.update` pushes it: a new task joins at its creation time.
    pub fn update(&mut self, parent: &str, d: Delegation) {
        let list = self.by_parent.entry(parent.to_string()).or_default();
        match list.iter_mut().find(|x| x.task_id == d.task_id) {
            Some(x) => *x = d,
            None => {
                let at = list.partition_point(|x| x.created_at <= d.created_at);
                list.insert(at, d);
            }
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &Delegation> {
        self.by_parent.values().flatten()
    }

    pub fn counts(&self, parent: &str) -> Counts {
        Counts::of(self.of(parent).iter())
    }

    /// Drops what host `source` held, whose chat ids start with `source/`.
    pub fn forget(&mut self, source: &str) {
        self.by_parent.retain(|id, _| id.split_once('/').map(|(h, _)| h) != Some(source));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_keep_distinct_queued_tasks_and_the_latest_turn_of_each_worker() {
        let mut first = task("one", "completed", 1);
        first.child_id = "worker".into();
        let mut next = task("two", "working", 4);
        next.child_id = first.child_id.clone();
        let items = [first, task("a", "queued", 2), task("b", "queued", 3), next];
        assert_eq!(threads(&items).iter().map(|d| d.task_id.as_str()).collect::<Vec<_>>(), ["a", "b", "two"]);
    }

    #[test]
    fn two_goals_handed_to_one_home_chat_keep_a_row_each() {
        let goal = |id: &str| Some(Box::new(crate::goals::Goal { id: id.into(), ..Default::default() }));
        let a = Delegation { child_id: "home".into(), goal: goal("ga"), ..task("a", "working", 1) };
        let b = Delegation { child_id: "home".into(), goal: goal("gb"), ..task("b", "working", 2) };
        let again = Delegation { child_id: "home".into(), goal: goal("gb"), ..task("b2", "working", 3) };
        assert_eq!(threads(&[a, b, again]).iter().map(|d| d.task_id.as_str()).collect::<Vec<_>>(), ["a", "b2"]);
    }

    fn task(id: &str, status: &str, at: i64) -> Delegation {
        Delegation { task_id: id.into(), title: id.into(), status: status.into(), created_at: at, ..Default::default() }
    }

    #[test]
    fn a_worker_offers_its_branch_until_it_has_a_pr() {
        let mut d = Delegation { child_id: "worker".into(), branch: "fix/cart".into(), ..task("a", "working", 1) };
        assert_eq!(d.pr_child(), Some("worker"));
        d.status = "completed".into();
        assert_eq!(d.pr_child(), Some("worker"));
        d.pr = Some(Default::default());
        assert_eq!(d.pr_child(), None);
    }

    #[test]
    fn bringing_a_branch_needs_both_a_child_and_a_branch() {
        assert_eq!(Delegation { child_id: "worker".into(), ..task("a", "working", 1) }.pr_child(), None);
        assert_eq!(Delegation { branch: "fix/cart".into(), ..task("a", "queued", 1) }.pr_child(), None);
    }

    #[test]
    fn a_working_task_with_a_question_is_asking() {
        let asks = Delegation { question: "Which runner?".into(), ..task("a", "working", 1) };
        assert_eq!(
            [
                task("a", "queued", 1).phase(),
                task("a", "working", 1).phase(),
                asks.phase(),
                task("a", "completed", 1).phase(),
                task("a", "failed", 1).phase(),
                task("a", "cancelled", 1).phase()
            ],
            [Phase::Starting, Phase::Working, Phase::Asking, Phase::Done, Phase::Failed, Phase::Stopped]
        );
    }

    #[test]
    fn a_settled_task_stops_counting_its_time() {
        let done = Delegation { settled_at: 9_000, ..task("a", "completed", 4_000) };
        assert_eq!((done.elapsed_ms(60_000), task("b", "working", 4_000).elapsed_ms(10_000), task("c", "working", 4_000).elapsed_ms(1_000)), (5_000, 6_000, 0));
    }

    #[test]
    fn an_update_replaces_its_task_and_a_new_one_joins_in_order_of_creation() {
        let mut d = Delegations::default();
        d.replace("p", vec![task("b", "working", 2), task("a", "working", 1)]);
        d.update("p", task("a", "completed", 1));
        d.update("p", task("c", "starting", 3));
        let got: Vec<_> = d.of("p").iter().map(|t| (t.task_id.as_str(), t.phase())).collect();
        assert_eq!(got, [("a", Phase::Done), ("b", Phase::Working), ("c", Phase::Starting)]);
    }

    #[test]
    fn settled_needs_a_task_and_every_one_ended() {
        let mut d = Delegations::default();
        assert!(!d.counts("p").settled());
        d.update("p", task("a", "completed", 1));
        d.update("p", task("b", "failed", 2));
        assert!(d.counts("p").settled());
        d.update("p", task("c", "working", 3));
        assert!(!d.counts("p").settled());
    }

    #[test]
    fn counts_read_asking_before_working_and_settled_once_none_is_left() {
        let mut d = Delegations::default();
        d.update("p", task("a", "working", 1));
        d.update("p", Delegation { question: "?".into(), ..task("b", "working", 2) });
        d.update("p", task("c", "completed", 3));
        assert_eq!(d.counts("p").headline(), Headline::Asking(1));
        d.update("p", task("b", "failed", 2));
        assert_eq!(d.counts("p").headline(), Headline::Working(1));
        d.update("p", task("a", "completed", 1));
        assert_eq!(d.counts("p").headline(), Headline::Settled { done: 2, failed: 1 });
    }

    #[test]
    fn a_host_forgotten_takes_only_its_own_chats() {
        let mut d = Delegations::default();
        d.update("h/a", task("a", "working", 1));
        d.update("a", task("b", "working", 1));
        d.forget("h");
        assert!(d.of("h/a").is_empty() && !d.of("a").is_empty());
    }

    #[test]
    fn the_golden_frames_decode() {
        #[derive(Deserialize)]
        struct Frame {
            items: Vec<Delegation>,
        }
        let f: Frame = serde_json::from_str(include_str!("../../../../pocketd/internal/proto/testdata/golden/server/agent_delegations.json")).unwrap();
        assert_eq!((f.items[0].phase(), f.items[1].phase(), f.items[0].agent.as_str()), (Phase::Working, Phase::Done, "codex"));
        assert_eq!(f.items[1].summary, "Two findings");
    }

    fn updated(raw: &str) -> Delegation {
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        serde_json::from_value(v["delegation"].clone()).unwrap()
    }

    #[test]
    fn a_worker_waiting_on_a_permission_is_asking_with_its_steps_and_branch() {
        let d = updated(include_str!("../../../../pocketd/internal/proto/testdata/golden/server/delegation_update_steps.json"));
        assert_eq!(d.phase(), Phase::Asking);
        assert_eq!(d.ask.as_ref().map(|a| (a.request_id.as_str(), a.command.as_str())), Some(("r1", "pnpm vitest run apps/web")));
        assert_eq!((d.steps.len(), d.earlier, d.total, d.branch.as_str()), (3, 2, Some(6), "fix/retry"));
        assert_eq!(d.step_of(), Some((4, 6)));
    }

    #[test]
    fn a_queued_worker_says_why_and_a_settled_one_its_change_size() {
        let q = updated(include_str!("../../../../pocketd/internal/proto/testdata/golden/server/delegation_update_queued.json"));
        assert_eq!((q.phase(), q.queued_for.as_str(), q.step_of()), (Phase::Starting, "start", None));
        let d = updated(include_str!("../../../../pocketd/internal/proto/testdata/golden/server/delegation_update_diff.json"));
        assert_eq!(d.diff, Some(WorkDiff { additions: 48, deletions: 12, files: 3 }));
        assert_eq!(d.step_of(), Some((1, 1)));
    }

    #[test]
    fn a_task_of_a_goal_carries_the_goal_with_each_criterions_result() {
        let d = updated(include_str!("../../../../pocketd/internal/proto/testdata/golden/server/delegation_update_goal.json"));
        let g = d.goal.expect("goal");
        assert_eq!((g.id.as_str(), g.needs_you.as_str(), g.retries, g.attempts), ("goal_1", "Keep the old cookie?", 1, 1));
        let marks: Vec<_> = g.criteria.iter().map(crate::goals::Criterion::standing).collect();
        assert_eq!(marks, [crate::goals::Standing::Met, crate::goals::Standing::Stale]);
        assert_eq!(g.criteria[0].previous, "failed");
    }

    #[test]
    fn a_done_worker_is_on_its_last_step_even_when_its_list_said_fewer() {
        let step = |state: &str| WorkStep { text: "s".into(), state: state.into() };
        let done = Delegation { steps: vec![step("done"); 3], earlier: 2, ..task("a", "completed", 1) };
        assert_eq!(done.step_of(), Some((5, 5)));
        let short = Delegation { total: Some(3), ..done };
        assert_eq!(short.step_of(), Some((5, 5)));
    }

    #[test]
    fn a_worker_asks_count_as_needs_you() {
        let mut d = Delegations::default();
        d.update("p", Delegation { ask: Some(WorkerAsk::default()), ..task("a", "working", 1) });
        assert_eq!(d.counts("p").headline(), Headline::Asking(1));
    }
}

#[cfg(test)]
mod sharing_tests {
    #[test]
    fn shared_tasks_keep_the_recorded_machine_and_returned_branch() {
        let raw = include_str!("../../../../pocketd/internal/proto/testdata/golden/server/delegation_update_shared.json");
        let value: serde_json::Value = serde_json::from_str(raw).unwrap();
        let task: super::Delegation = serde_json::from_value(value["delegation"].clone()).unwrap();
        assert_eq!(task.environment_id, "vps");
        assert_eq!(task.machine_name, "vps");
        assert_eq!(task.result_branch, "zoes/task-desktop-tests");
        assert!(task.placed_auto);
    }
}
