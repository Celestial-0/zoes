//! What a design pane shows of an agent at work: its pointer on the element it named, or only a line of status when
//! there is none to point at. Pure state; the pane measures, draws and clears.

use super::agent::{Activity, Phase};

/// The operation the pane follows.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Op {
    id: String,
    phase: Phase,
    rev: i64,
    selector: Option<String>,
}

/// The page instance the pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub rev: i64,
    /// Laid out, fonts and images in: it can be measured.
    pub ready: bool,
}

/// Why nothing is drawn on the page while an operation runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The user paused the follow.
    Paused,
    /// The user picked an element: that selection comes first.
    Picked,
    /// The call named no element.
    NoTarget,
    /// The page is not yet the revision the agent works on, or not yet laid out.
    Waiting,
    /// The page is already past the revision the agent works on.
    Behind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// No operation: no pointer, no status.
    Idle,
    /// An operation runs, with the pointer not on the page.
    Quiet(Why),
    /// The pointer goes to the one element `selector` names, if the page finds one.
    Aim(String),
}

/// What the agent is up to, for a pane that follows one chat on one design.
#[derive(Default, Debug)]
pub struct Follow {
    op: Option<Op>,
    paused: bool,
    picked: bool,
}

impl Follow {
    /// Takes an activity the gate admitted for this pane. An operation that ends is forgotten, and says whether it failed.
    pub fn activity(&mut self, a: &Activity) -> Ended {
        if a.phase.ends() {
            self.op = None;
            return if a.phase == Phase::Failed { Ended::Failed } else { Ended::Quietly };
        }
        let kept = self.op.as_ref().filter(|o| o.id == a.operation_id).and_then(|o| o.selector.clone());
        self.op = Some(Op { id: a.operation_id.clone(), phase: a.phase, rev: a.content_rev, selector: a.selector.clone().or(kept) });
        Ended::No
    }

    /// Drops the operation: the pane closed, the link dropped or the page changed under it.
    pub fn clear(&mut self) {
        self.op = None;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// The user has an element picked: the overlay waits until they are done with it.
    pub fn set_picked(&mut self, picked: bool) {
        self.picked = picked;
    }

    pub fn working(&self) -> bool {
        self.op.is_some()
    }

    pub fn phase(&self) -> Option<Phase> {
        self.op.as_ref().map(|o| o.phase)
    }

    pub fn selector(&self) -> Option<&str> {
        self.op.as_ref().and_then(|o| o.selector.as_deref())
    }

    /// What to draw now, given the page. Nothing in it is replayed: it is always about the operation as it stands.
    pub fn plan(&self, page: Page) -> Plan {
        let Some(op) = &self.op else { return Plan::Idle };
        let Some(selector) = &op.selector else { return Plan::Quiet(Why::NoTarget) };
        if self.paused {
            return Plan::Quiet(Why::Paused);
        }
        if self.picked {
            return Plan::Quiet(Why::Picked);
        }
        match op.rev {
            r if r < page.rev => Plan::Quiet(Why::Behind),
            r if r > page.rev || !page.ready => Plan::Quiet(Why::Waiting),
            _ => Plan::Aim(selector.clone()),
        }
    }
}

/// How an operation ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    No,
    Quietly,
    Failed,
}

/// The line the pane shows while `name` works: what it is doing, and to what.
pub fn status(name: &str, phase: Phase, selector: Option<&str>, found: bool, why: Option<Why>) -> String {
    let doing = match phase {
        Phase::Inspect => "is looking at",
        Phase::Edit => "is editing",
        Phase::Saved => "saved a change to",
        _ => "is working on",
    };
    let on = match (selector, found) {
        (Some(s), true) => format!(" {s}"),
        (Some(_), false) if why.is_none() => " an element it can't find in this page".to_string(),
        (Some(s), false) => format!(" {s}"),
        (None, _) => " this design".to_string(),
    };
    let tail = match why {
        Some(Why::Paused) => " · following paused",
        Some(Why::Picked) => " · waiting while you edit",
        _ => "",
    };
    format!("{name} {doing}{on}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Page = Page { rev: 8, ready: true };

    fn act(op: &str, seq: u64, phase: Phase, rev: i64, selector: Option<&str>) -> Activity {
        Activity {
            host_id: "h".into(),
            design_id: "d".into(),
            content_rev: rev,
            agent_id: "a".into(),
            operation_id: op.into(),
            seq,
            phase,
            selector: selector.map(str::to_string),
        }
    }

    fn working(selector: Option<&str>) -> Follow {
        let mut f = Follow::default();
        f.activity(&act("op", 1, Phase::Inspect, 8, selector));
        f
    }

    #[test]
    fn with_no_operation_nothing_is_drawn() {
        assert_eq!(Follow::default().plan(PAGE), Plan::Idle);
    }

    #[test]
    fn an_operation_on_an_element_of_the_revision_shown_aims_at_it() {
        assert_eq!(working(Some("#hero")).plan(PAGE), Plan::Aim("#hero".into()));
    }

    #[test]
    fn a_call_that_named_no_element_shows_status_only() {
        assert_eq!(working(None).plan(PAGE), Plan::Quiet(Why::NoTarget));
    }

    #[test]
    fn a_save_waits_for_the_new_revision_to_be_laid_out_before_it_aims() {
        let mut f = working(Some("#hero"));
        f.activity(&act("op", 2, Phase::Saved, 9, None));
        assert_eq!(f.plan(PAGE), Plan::Quiet(Why::Waiting), "the page is still the preceding revision");
        assert_eq!(f.plan(Page { rev: 9, ready: false }), Plan::Quiet(Why::Waiting), "its page is not laid out");
        assert_eq!(f.plan(Page { rev: 9, ready: true }), Plan::Aim("#hero".into()), "the target of the call outlives the save");
    }

    #[test]
    fn an_operation_on_an_older_revision_than_the_page_does_not_point_into_it() {
        assert_eq!(working(Some("#hero")).plan(Page { rev: 9, ready: true }), Plan::Quiet(Why::Behind));
    }

    #[test]
    fn pausing_stops_the_pointer_but_not_the_operation_and_resuming_aims_where_it_stands() {
        let mut f = working(Some("#hero"));
        f.set_paused(true);
        assert_eq!(f.plan(PAGE), Plan::Quiet(Why::Paused));
        f.activity(&act("op", 2, Phase::Edit, 8, Some("#cta")));
        assert_eq!(f.plan(PAGE), Plan::Quiet(Why::Paused));
        f.set_paused(false);
        assert_eq!(f.plan(PAGE), Plan::Aim("#cta".into()), "the latest target, with no backlog replayed");
    }

    #[test]
    fn the_users_pick_comes_first_and_the_pointer_returns_when_they_are_done() {
        let mut f = working(Some("#hero"));
        f.set_picked(true);
        assert_eq!(f.plan(PAGE), Plan::Quiet(Why::Picked));
        f.set_picked(false);
        assert_eq!(f.plan(PAGE), Plan::Aim("#hero".into()));
    }

    #[test]
    fn a_pause_is_the_users_own_and_outlives_an_operation() {
        let mut f = working(Some("#hero"));
        f.set_paused(true);
        assert_eq!(f.activity(&act("op", 2, Phase::Done, 8, None)), Ended::Quietly);
        f.activity(&act("op2", 1, Phase::Inspect, 8, Some("#a")));
        assert!(f.paused());
    }

    #[test]
    fn finishing_cancelling_or_failing_clears_the_pointer_and_failure_is_told_apart() {
        for (phase, ended) in [(Phase::Done, Ended::Quietly), (Phase::Cancelled, Ended::Quietly), (Phase::Failed, Ended::Failed)] {
            let mut f = working(Some("#hero"));
            assert_eq!(f.activity(&act("op", 2, phase, 8, None)), ended);
            assert_eq!((f.plan(PAGE), f.working()), (Plan::Idle, false));
        }
    }

    #[test]
    fn a_new_target_replaces_the_old_and_a_new_operation_does_not_inherit_one() {
        let mut f = working(Some("#hero"));
        f.activity(&act("op", 2, Phase::Edit, 8, Some("#cta")));
        assert_eq!(f.selector(), Some("#cta"));
        f.activity(&act("op2", 1, Phase::Inspect, 8, None));
        assert_eq!(f.selector(), None);
    }

    #[test]
    fn clearing_forgets_the_operation() {
        let mut f = working(Some("#hero"));
        f.clear();
        assert_eq!(f.plan(PAGE), Plan::Idle);
    }

    #[test]
    fn the_status_names_the_agent_what_it_does_and_to_what() {
        assert_eq!(status("Codex", Phase::Inspect, Some("#hero"), true, None), "Codex is looking at #hero");
        assert_eq!(status("Codex", Phase::Edit, None, false, Some(Why::NoTarget)), "Codex is editing this design");
        assert_eq!(status("Codex", Phase::Saved, Some("#hero"), true, None), "Codex saved a change to #hero");
    }

    #[test]
    fn the_status_says_when_the_element_is_not_in_the_page_and_when_the_follow_is_held_back() {
        assert_eq!(status("Codex", Phase::Inspect, Some("#gone"), false, None), "Codex is looking at an element it can't find in this page");
        assert!(status("Codex", Phase::Inspect, Some("#a"), false, Some(Why::Paused)).ends_with("following paused"));
        assert!(status("Codex", Phase::Inspect, Some("#a"), false, Some(Why::Picked)).ends_with("waiting while you edit"));
    }
}
