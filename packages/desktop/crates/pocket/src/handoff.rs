mod view;

use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::spaces::Space;
use agents::moves::Move;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub(crate) const THIS_MAC: &str = "@this-mac";
pub(crate) fn machine_of(key: &str) -> (&str, &str) {
    match hosts::split(key) {
        (Some(id), path) => (id, path),
        (None, path) => (THIS_MAC, path),
    }
}
pub(crate) fn host_of(id: &str) -> Option<&str> {
    (id != THIS_MAC).then_some(id)
}
pub(crate) fn menu_label(underway: bool) -> &'static str {
    if underway { "Show move" } else { "Move to a host…" }
}
#[derive(Clone)]
pub(crate) enum Mark {
    Moving(String),
}
impl Mark {
    pub fn composer(&self) -> &'static str {
        "Prompts wait until the move finishes"
    }
}

/// What this desktop did to moves that pocketd hasn't reflected yet.
#[derive(Default)]
struct Marks {
    /// Failed moves cancelled here: pocketd builds before cancel-on-failed keep them failed.
    dismissed: HashSet<String>,
    /// Retried moves: their modal stays up while pocketd holds them as waiting, instead of dropping to the waiting banner.
    retrying: HashSet<String>,
}
impl Marks {
    fn acted(&mut self, m: &Move, action: &str) {
        match action {
            "cancel" if m.failed() => self.dismissed.insert(m.request_id.clone()),
            "retry" => self.retrying.insert(m.request_id.clone()),
            _ => false,
        };
    }
    fn prune(&mut self, moves: &HashMap<String, Move>) {
        self.dismissed.retain(|id| moves.get(id).is_some_and(Move::failed));
        self.retrying.retain(|id| moves.get(id).is_some_and(|m| m.waiting() || m.failed()));
    }
    /// Whether `m`'s panel shows, and whether as a retry still under way.
    fn panel(&self, m: &Move) -> Option<bool> {
        (!self.dismissed.contains(&m.request_id)).then(|| self.retrying.contains(&m.request_id))
    }
}

pub(crate) enum HandoffEvent {
    Start(String),
    Close,
    Older,
}
pub(crate) struct HandoffState {
    source: Option<String>,
    machines: Vec<(String, String)>,
    moves: HashMap<String, Move>,
    settled: HashSet<String>,
    opened: HashMap<String, Instant>,
    old: Option<String>,
    old_text: String,
    confirming: HashSet<String>,
    marks: Marks,
    follow: HashSet<String>,
    positions: HashMap<String, usize>,
}
impl EventEmitter<HandoffEvent> for HandoffState {}
impl HandoffState {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            source: None,
            machines: Vec::new(),
            moves: HashMap::new(),
            settled: HashSet::new(),
            opened: HashMap::new(),
            old: None,
            old_text: String::new(),
            confirming: HashSet::new(),
            marks: Marks::default(),
            follow: HashSet::new(),
            positions: HashMap::new(),
        }
    }
    pub fn moving(&self, agent: &str) -> bool {
        self.moves.values().any(|m| m.agent_id == agent && (m.waiting() || m.moving()))
    }
}
impl Desktop {
    pub(crate) fn can_hand_off(&self) -> bool {
        !self.agents.observe_only() && self.agents.caps.iter().any(|c| c == "session-move.v1")
    }
    pub(crate) fn is_boat(&self, id: &str) -> bool {
        self.fleet.hosts.list.iter().any(|h| h.id == id && h.boat.is_some())
    }
    pub(crate) fn machine_label(&self, id: &str) -> String {
        self.space_name(&Space::on(host_of(id)))
    }
    pub(crate) fn destinations(&self, source: &str) -> Vec<String> {
        std::iter::once(THIS_MAC.to_string())
            .chain(self.fleet.hosts.list.iter().filter(|h| self.fleet.hosts.links.online(&h.id)).map(|h| h.id.clone()))
            .filter(|id| id != source)
            .collect()
    }
    pub(crate) fn begin_move(&mut self, agent: &str, machine: &str, now: bool, cx: &mut Context<Self>) {
        if !self.can_hand_off() {
            return;
        }
        let at = self
            .agents
            .get(agent)
            .and_then(|a| {
                self.project_of(&a.cwd, &self.store.projects).map(|p| self.row_keys(p, cx).iter().position(|key| key == &a.cwd).unwrap_or(usize::MAX))
            })
            .unwrap_or(usize::MAX);
        let request = format!("move-{}", crate::util::now_ms());
        self.handoff.update(cx, |h, _| {
            h.follow.insert(agent.into());
            h.positions.insert(agent.into(), at);
        });
        self.outbox.local.move_session(&request, agent, host_of(machine).unwrap_or_default(), now);
        cx.notify();
    }
    pub(crate) fn open_handoff(&mut self, id: &str, host: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(host) = host {
            self.begin_move(id, &host, false, cx);
            return;
        }
        let Some(agent) = self.agents.get(id) else { return };
        let machines = self
            .destinations(machine_of(&agent.cwd).0)
            .into_iter()
            .map(|id| {
                let name = self.machine_label(&id);
                (id, name)
            })
            .collect();
        self.handoff.update(cx, |h, _| {
            h.source = Some(id.into());
            h.machines = machines
        });
        self.open(Overlay::Handoff, window, cx);
    }
    pub(crate) fn handoff_view(&mut self, cx: &mut Context<Self>) -> Div {
        if let Some(agent) = self.handoff.read(cx).old.clone() {
            let text = self
                .agents
                .timelines
                .get(&agent)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| match i.kind.as_str() {
                            "user" => Some(format!(
                                "You
{}",
                                i.text
                            )),
                            "assistant" => Some(format!(
                                "Agent
{}",
                                i.text
                            )),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(
                            "

",
                        )
                })
                .unwrap_or_default();
            self.handoff.update(cx, |h, _| h.old_text = text);
        }

        div().absolute().inset_0().child(self.handoff.clone())
    }
    pub(crate) fn on_handoff_event(&mut self, _: &Entity<HandoffState>, ev: &HandoffEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let HandoffEvent::Older = ev {
            if let Some(agent) = self.handoff.read(cx).old.clone() {
                self.outbox.older(&agent);
            }
            return;
        }
        if let HandoffEvent::Start(machine) = ev
            && let Some(agent) = self.handoff.read(cx).source.clone()
        {
            self.begin_move(&agent, machine, false, cx)
        }
        self.close_overlay(window, cx);
    }
    pub(crate) fn handoff_closed(&mut self, cx: &mut Context<Self>) {
        self.handoff.update(cx, |h, _| {
            h.source = None;
            h.old = None
        })
    }
    pub(crate) fn handoff_mark(&self, agent: &str, _: &App) -> Option<Mark> {
        self.move_of(agent).filter(|m| m.moving()).map(|m| Mark::Moving(m.machine_name.clone()))
    }
    pub(crate) fn handoff_notice(&self, agent: &str, cx: &App) -> Option<ui::Notice> {
        self.handoff_mark(agent, cx).map(|Mark::Moving(host)| ui::Notice { icon: Some("server"), text: format!("Moving to {host}").into(), warn: false })
    }
    pub(crate) fn move_of(&self, agent: &str) -> Option<&Move> {
        self.agents.move_of(agent)
    }
    pub(crate) fn sync_moves(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let moves = self.agents.moves.clone();
        let ready: Vec<_> = moves.values().filter(|m| m.state == "moved" && self.agents.get(&m.new_agent_id).is_some()).cloned().collect();
        let focused = self.summary(self.terminal.focused.as_deref().unwrap_or_default()).map(|a| a.id.clone());
        self.handoff.update(cx, |h, _| {
            for m in moves.values() {
                if (m.waiting() || m.moving()) && focused.as_deref() == Some(&m.agent_id) {
                    h.follow.insert(m.agent_id.clone());
                }
            }
            h.marks.prune(&moves);
            h.moves = moves;
        });
        let confirms: Vec<_> = self.agents.moves.values().filter(|m| m.needs_confirm).map(|m| m.request_id.clone()).collect();
        for id in confirms {
            if self.handoff.update(cx, |h, _| h.confirming.remove(&id)) {
                self.move_action(&id, "delete", window, cx);
            }
        }

        for m in ready {
            let first = self.handoff.update(cx, |h, _| h.settled.insert(m.request_id.clone()));
            if !first {
                continue;
            }
            let target = if m.machine_id.is_empty() { m.new_path.clone() } else { hosts::place(&m.machine_id, &m.new_path) };
            let source = if m.source_machine.is_empty() { m.source_path.clone() } else { hosts::place(&m.source_machine, &m.source_path) };
            let at = self.handoff.update(cx, |h, _| h.positions.remove(&m.agent_id)).unwrap_or(usize::MAX);
            self.store.sections.move_session(&source, &target, at);
            self.save_soon(cx);
            if self.handoff.update(cx, |h, _| h.follow.remove(&m.agent_id)) {
                self.focus_agent(&m.new_agent_id, window, cx)
            }
        }
    }
    pub(crate) fn move_action(&mut self, request: &str, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self.agents.moves.get(request).cloned() else { return };
        match action {
            "reveal" => {
                cx.reveal_path(std::path::Path::new(&m.source_path));
                self.handoff.update(cx, |h, _| {
                    h.opened.insert(request.into(), Instant::now());
                });
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1600)).await;
                    _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            "old" => {
                self.outbox.timeline(&m.agent_id);
                self.handoff.update(cx, |h, _| h.old = Some(m.agent_id.clone()));
                self.open(Overlay::Handoff, window, cx);
            }

            "delete" if m.needs_confirm => {
                let answer = window.prompt(
                    PromptLevel::Warning,
                    "Delete the old folder?",
                    Some("The folder changed after this session moved."),
                    &[PromptButton::ok("Delete it"), PromptButton::cancel("Cancel")],
                    cx,
                );
                let id = request.to_string();
                cx.spawn(async move |this, cx| {
                    if answer.await == Ok(0) {
                        _ = this.update(cx, |d, _| d.outbox.local.move_action(&id, "delete", true));
                    }
                })
                .detach();
            }
            _ => {
                self.handoff.update(cx, |h, _| h.marks.acted(&m, action));
                if action == "delete" {
                    self.handoff.update(cx, |h, _| {
                        h.confirming.insert(request.into());
                    });
                }
                self.outbox.local.move_action(request, action, false)
            }
        }
        cx.notify();
    }
    pub(crate) fn move_panel(&self, agent: &str, cx: &mut Context<Self>) -> Option<Div> {
        let m = self.move_of(agent)?;
        let h = self.handoff.read(cx);
        let retrying = h.marks.panel(m)?;
        let opened = h.opened.get(&m.request_id).is_some_and(|t| t.elapsed() < Duration::from_millis(1600));
        let glyph = self.space_glyph(&Space::on((!m.machine_id.is_empty()).then_some(m.machine_id.as_str())));
        Some(view::panel(m, opened, retrying, glyph, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::Marks;
    use agents::moves::Move;
    use std::collections::HashMap;

    fn moves(state: &str) -> HashMap<String, Move> {
        HashMap::from([("m1".into(), Move { request_id: "m1".into(), state: state.into(), ..Default::default() })])
    }

    #[test]
    fn a_failed_move_cancelled_here_stays_hidden_until_it_leaves_failed() {
        let mut marks = Marks::default();
        let failed = moves("failed");
        marks.acted(&failed["m1"], "cancel");
        marks.prune(&failed);
        assert_eq!(marks.panel(&failed["m1"]), None);
        let retried = moves("waiting");
        marks.prune(&retried);
        assert_eq!(marks.panel(&retried["m1"]), Some(false));
    }

    #[test]
    fn cancelling_a_waiting_move_leaves_it_to_pocketd() {
        let mut marks = Marks::default();
        let waiting = moves("waiting");
        marks.acted(&waiting["m1"], "cancel");
        assert_eq!(marks.panel(&waiting["m1"]), Some(false));
    }

    #[test]
    fn a_retry_counts_as_under_way_until_the_move_starts() {
        let mut marks = Marks::default();
        let failed = moves("failed");
        marks.acted(&failed["m1"], "retry");
        for state in ["failed", "waiting"] {
            let now = moves(state);
            marks.prune(&now);
            assert_eq!(marks.panel(&now["m1"]), Some(true), "{state}");
        }
        let packing = moves("packing");
        marks.prune(&packing);
        assert_eq!(marks.panel(&packing["m1"]), Some(false));
    }
}
