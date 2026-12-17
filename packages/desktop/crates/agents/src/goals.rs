//! A bot goal: one request an owner made, followed across the workers and hand-offs it takes.

use crate::delegations::Delegation;
use serde::Deserialize;

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub text: String,
    /// The bot that answers for it, by id.
    pub owner: String,
    /// `open`, `done` or `closed`.
    pub state: String,
    /// What it waits on.
    pub blocker: String,
    /// The decision only the owner can make.
    pub needs_you: String,
    pub next: String,
    pub retries: u32,
    pub attempts: u32,
    pub criteria: Vec<Criterion>,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Criterion {
    pub text: String,
    /// Only a check the bot ran meets it, never a worker's word.
    pub verify: bool,
    /// `unchecked`, `passed`, `failed` or `unverified`.
    pub status: String,
    /// The result before this one, as a retry's before and after.
    pub previous: String,
    pub stale: bool,
    pub claim: bool,
    pub how: String,
    pub evidence: String,
    pub revision: String,
    pub reason: String,
    pub next: String,
}

/// Where a criterion stands, as its row marks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Met,
    Failed,
    /// Nobody could check it.
    Unverified,
    /// Only a worker said it holds, and it must be verified.
    Claimed,
    /// It held before a later edit.
    Stale,
    Unchecked,
}

impl Criterion {
    pub fn standing(&self) -> Standing {
        if self.stale && self.status != "unchecked" {
            return Standing::Stale;
        }
        match self.status.as_str() {
            "passed" if self.claim && self.verify => Standing::Claimed,
            "passed" => Standing::Met,
            "failed" => Standing::Failed,
            "unverified" => Standing::Unverified,
            _ => Standing::Unchecked,
        }
    }

    /// The line under it: what was checked and seen, why it couldn't be, or what a worker said.
    pub fn detail(&self) -> String {
        let mut parts = Vec::new();
        match self.standing() {
            Standing::Unchecked => return String::new(),
            Standing::Unverified => parts.extend([self.reason.as_str(), self.next.as_str()]),
            Standing::Claimed => parts.push("A worker says so; not checked"),
            Standing::Stale => parts.push("Edited since it was checked"),
            Standing::Met | Standing::Failed if self.claim => parts.push("A worker says so"),
            Standing::Met | Standing::Failed => parts.extend([self.how.as_str(), self.evidence.as_str()]),
        }
        let revision = (!self.revision.is_empty()).then(|| format!("at {}", short(&self.revision)));
        let before = (!self.previous.is_empty() && self.previous != self.status).then(|| format!("was {}", self.previous));
        let mut out: Vec<String> = parts.into_iter().filter(|s| !s.trim().is_empty()).map(str::to_owned).collect();
        out.extend(revision);
        out.extend(before);
        out.join(" · ")
    }
}

fn short(revision: &str) -> &str {
    revision.get(..7).unwrap_or(revision)
}

impl Goal {
    pub fn open(&self) -> bool {
        self.state == "open"
    }

    /// "2 of 3 met", or none without criteria.
    pub fn progress(&self) -> Option<String> {
        let met = self.criteria.iter().filter(|c| c.standing() == Standing::Met).count();
        (!self.criteria.is_empty()).then(|| format!("{met} of {} met", self.criteria.len()))
    }
}

/// One row of a bot's Activity: a goal with every task of it, or a task of none.
#[derive(Debug, PartialEq)]
pub enum Entry<'a> {
    Goal { goal: &'a Goal, tasks: Vec<&'a Delegation> },
    Task(&'a Delegation),
}

/// Rows in order, each goal once, where its first task is, carrying the newest task's view of it.
pub fn by_goal<'a>(rows: &[&'a Delegation]) -> Vec<Entry<'a>> {
    let mut out: Vec<Entry<'a>> = Vec::new();
    for d in rows {
        let Some(g) = d.goal.as_deref() else {
            out.push(Entry::Task(d));
            continue;
        };
        let at = out.iter().position(|e| matches!(e, Entry::Goal { goal, .. } if goal.id == g.id));
        match at.map(|i| &mut out[i]) {
            Some(Entry::Goal { goal, tasks }) => {
                if tasks.iter().all(|t| t.created_at <= d.created_at) {
                    *goal = g;
                }
                tasks.push(d);
            }
            _ => out.push(Entry::Goal { goal: g, tasks: vec![d] }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, goal: Option<Goal>, at: i64) -> Delegation {
        Delegation { task_id: id.into(), status: "working".into(), created_at: at, goal: goal.map(Box::new), ..Default::default() }
    }

    fn goal(id: &str, state: &str) -> Goal {
        Goal { id: id.into(), state: state.into(), ..Default::default() }
    }

    #[test]
    fn two_workers_of_one_goal_show_once_with_both_and_the_newest_view_of_it() {
        let (a, b, solo) = (task("a", Some(goal("g", "open")), 1), task("b", Some(goal("g", "done")), 3), task("s", None, 2));
        let rows = [&a, &solo, &b];
        let entries = by_goal(&rows);
        assert_eq!(entries.len(), 2);
        let Entry::Goal { goal, tasks } = &entries[0] else { panic!("{entries:?}") };
        assert_eq!((goal.state.as_str(), tasks.iter().map(|t| t.task_id.as_str()).collect::<Vec<_>>()), ("done", vec!["a", "b"]));
        assert_eq!(entries[1], Entry::Task(&solo));
    }

    fn criterion(status: &str) -> Criterion {
        Criterion { text: "Submits once".into(), status: status.into(), ..Default::default() }
    }

    #[test]
    fn a_criterion_is_met_only_by_a_fresh_pass_and_by_a_claim_only_when_it_needs_no_verifying() {
        assert_eq!(criterion("passed").standing(), Standing::Met);
        assert_eq!(Criterion { claim: true, ..criterion("passed") }.standing(), Standing::Met);
        assert_eq!(Criterion { claim: true, verify: true, ..criterion("passed") }.standing(), Standing::Claimed);
        assert_eq!(Criterion { stale: true, ..criterion("passed") }.standing(), Standing::Stale);
        assert_eq!(criterion("unverified").standing(), Standing::Unverified);
        assert_eq!(criterion("unchecked").standing(), Standing::Unchecked);
        let g = Goal { criteria: vec![criterion("passed"), Criterion { claim: true, verify: true, ..criterion("passed") }], ..Default::default() };
        assert_eq!(g.progress().as_deref(), Some("1 of 2 met"));
    }

    #[test]
    fn a_criterions_detail_says_what_was_seen_at_which_commit_and_what_it_was_before() {
        let c = Criterion {
            how: "go test -run TestDouble".into(),
            evidence: "ok".into(),
            revision: "abc1234def".into(),
            previous: "failed".into(),
            ..criterion("passed")
        };
        assert_eq!(c.detail(), "go test -run TestDouble · ok · at abc1234 · was failed");
        let u = Criterion { reason: "No browser here".into(), next: "Run it on a Mac".into(), ..criterion("unverified") };
        assert_eq!(u.detail(), "No browser here · Run it on a Mac");
        assert_eq!(criterion("unchecked").detail(), "");
    }
}
