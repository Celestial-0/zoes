pub(crate) mod view;

use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::modals::add_to_machine::{Access, Choice, Method};
use crate::modals::ignored_files::Picks;
use crate::spaces::{Reach, Space};
use agents::moves::Move;
use gpui_kit::component::input::InputState;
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
/// A machine the session can move to, and where it already holds the project.
#[derive(Clone)]
pub(crate) struct Dest {
    pub id: String,
    pub name: String,
    pub glyph: &'static str,
    pub online: bool,
    pub has: Option<String>,
}

pub(crate) struct HandoffState {
    source: Option<String>,
    machines: Vec<Dest>,
    chosen: Option<String>,
    project: String,
    provider: String,
    /// The session is a thread, which lands in a new Scratch folder there: no project to add, no worktree to name.
    thread: bool,
    /// Where a machine without the project clones it.
    into: Entity<InputState>,
    /// Where the moved session's worktree goes; empty for pocketd's own folder.
    worktree: Entity<InputState>,
    picks: Picks,
    /// The request whose answer lists the ignored files the session's checkout could bring.
    files_request: Option<String>,
    /// The project's remote and its GitHub name, and what the session's machine is called: where a copy comes from.
    origin: String,
    repo: String,
    from: String,
    /// How a machine without the project gets it, following what that machine can read.
    choice: Choice,
    access: HashMap<String, Access>,
    /// Access checks under way: the machine each request asked.
    checking: HashMap<String, String>,
    moves: HashMap<String, Move>,
    settled: HashSet<String>,
    /// Moves seen under way since launch and not yet settled: their destination worktree stays off the sidebar till then.
    pub(crate) in_flight: HashSet<String>,
    /// Moved sessions whose new transcript was asked for before switching to it, and when.
    prefetched: HashMap<String, Instant>,
    opened: HashMap<String, Instant>,
    old: Option<String>,
    old_text: String,
    confirming: HashSet<String>,
    marks: Marks,
    /// The Add to another machine dialog, which asks machines the same way.
    pub(crate) add_to: Entity<crate::modals::add_to_machine::AddTo>,
    follow: HashSet<String>,
    positions: HashMap<String, usize>,
}
impl EventEmitter<HandoffEvent> for HandoffState {}
impl HandoffState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            source: None,
            machines: Vec::new(),
            chosen: None,
            project: String::new(),
            provider: String::new(),
            thread: false,
            into: cx.new(|cx| InputState::new(window, cx)),
            worktree: cx.new(|cx| InputState::new(window, cx).placeholder("Zoes' worktrees folder")),
            picks: Picks::default(),
            files_request: None,
            origin: String::new(),
            repo: String::new(),
            from: String::new(),
            choice: Choice::new(Access::Unknown, false),
            access: HashMap::new(),
            checking: HashMap::new(),
            moves: HashMap::new(),
            settled: HashSet::new(),
            prefetched: HashMap::new(),
            in_flight: HashSet::new(),
            add_to: cx.new(|cx| crate::modals::add_to_machine::AddTo::new(window, cx)),
            opened: HashMap::new(),
            old: None,
            old_text: String::new(),
            confirming: HashSet::new(),
            marks: Marks::default(),
            follow: HashSet::new(),
            positions: HashMap::new(),
        }
    }
    pub fn listed(&mut self, request: &str, files: &[agents::setup::IgnoredFile], cx: &mut Context<Self>) {
        if self.files_request.as_deref() == Some(request) {
            self.picks = Picks::new(files.to_vec());
            cx.notify();
        }
    }

    /// Picks `machine`, taking up what it is known to read.
    fn choose(&mut self, machine: &str) {
        self.chosen = Some(machine.to_string());
        self.choice = Choice::new(self.access.get(machine).copied().unwrap_or_default(), false);
    }

    fn asking(&mut self, request: String, machine: &str) {
        self.checking.insert(request, machine.to_string());
        self.access.insert(machine.to_string(), Access::Checking);
    }

    pub fn answered(&mut self, request: &str, access: Result<(), agents::setup::Kind>, cx: &mut Context<Self>) {
        let Some(machine) = self.checking.remove(request) else { return };
        let access = match access {
            Ok(()) => Access::Ok,
            Err(agents::setup::Kind::NoAccess) => Access::No,
            Err(_) => Access::Unknown,
        };
        self.access.insert(machine.clone(), access);
        if self.chosen.as_deref() == Some(machine.as_str()) {
            self.choice.checked(access);
            cx.notify();
        }
    }

    /// Whether the move can go: a machine without the project must be able to get it the way picked.
    fn ready(&self) -> bool {
        self.machines.iter().find(|m| Some(&m.id) == self.chosen.as_ref()).is_some_and(|m| self.thread || m.has.is_some() || self.choice.ready())
    }

    /// What the dialog chose for a move to `machine`, for a pocketd that takes it.
    fn options(&self, machine: &str, cx: &App) -> agents::moves::MoveOptions {
        let typed = |input: &Entity<InputState>| Some(input.read(cx).value().trim().to_string()).filter(|v| !v.is_empty());
        let has = self.machines.iter().find(|m| m.id == machine).is_some_and(|m| m.has.is_some());
        let files = self.files_request.is_some().then(|| self.picks.chosen()).filter(|_| !self.picks.files.is_empty());
        move_options(self.thread, has, files, typed(&self.worktree), typed(&self.into), self.choice.method == Method::Copy)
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
    pub(crate) fn begin_move(&mut self, agent: &str, machine: &str, now: bool, options: Option<agents::moves::MoveOptions>, cx: &mut Context<Self>) {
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
        let options = options.filter(|_| self.agents.machine_can("", agents::moves::MOVE_OPTIONS_CAP));
        self.outbox.local.move_session(&request, agent, host_of(machine).unwrap_or_default(), now, options.as_ref());
        cx.notify();
    }
    pub(crate) fn open_handoff(&mut self, id: &str, host: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.agents.get(id) else { return };
        let source = machine_of(&agent.cwd).0.to_string();
        let project = self.project_of(&agent.cwd, &self.store.projects).cloned();
        let checkouts = project.as_ref().map(|p| self.aside.merges.checkouts(p).to_vec()).unwrap_or_default();
        let offline = self.fleet.hosts.list.iter().map(|h| h.id.clone()).filter(|h| !self.fleet.hosts.links.online(h));
        let machines: Vec<Dest> = self
            .destinations(&source)
            .into_iter()
            .chain(offline.filter(|h| *h != source))
            .map(|id| {
                let space = Space::on(host_of(&id));
                Dest {
                    name: self.machine_label(&id),
                    glyph: self.space_glyph(&space),
                    online: self.space_reach(&space) == Reach::Online,
                    has: project::start::checkout(&checkouts, host_of(&id)).map(|c| {
                        let home = host_of(&id).map_or_else(crate::modals::form::home, |h| self.host_agents.home_of(&format!("//{h}/")));
                        crate::util::tilde_in(hosts::split(c).1, &home)
                    }),
                    id,
                }
            })
            .collect();
        let name = project.as_deref().map(|p| self.repo_name(p)).unwrap_or_default();
        let thread = project.as_deref().is_some_and(|p| self.store.is_scratch(p) && *p == agent.cwd);
        let provider = agent.provider.clone();
        let origin = checkouts.iter().find_map(|c| self.store.origins.get(c)).cloned().unwrap_or_default();
        let from = self.machine_label(&source);
        let chosen =
            machines.iter().find(|m| m.online && host.as_ref().is_none_or(|h| *h == m.id)).or_else(|| machines.iter().find(|m| m.online)).map(|m| m.id.clone());
        let unasked: Vec<String> = machines
            .iter()
            .filter(|m| m.online && m.has.is_none() && !origin.is_empty())
            .map(|m| m.id.clone())
            .filter(|m| self.handoff.read(cx).access.get(m).is_none_or(|a| *a == Access::Unknown))
            .collect();
        for machine in unasked {
            let on = host_of(&machine).unwrap_or_default();
            let request = format!("check-{}", agents::request_id());
            if self.agents.machine_can(on, agents::setup::SETUP_CHECK_CAP) && self.outbox.project_setup_check(on, &request, &origin) {
                let tagged = if on.is_empty() { request } else { hosts::session::tag(on, &request) };
                self.handoff.update(cx, |h, _| h.asking(tagged, &machine));
            }
        }
        self.handoff.update(cx, |h, cx| {
            h.source = Some(id.into());
            h.repo = project::origin::https_url(&origin).trim_start_matches("https://github.com/").trim_end_matches(".git").to_string();
            h.origin = origin;
            h.from = from;
            h.machines = machines;
            match chosen {
                Some(m) => h.choose(&m),
                None => h.chosen = None,
            }
            h.into.update(cx, |s, cx| s.set_value(format!("~/code/{name}"), window, cx));
            h.worktree.update(cx, |s, cx| s.set_value("", window, cx));
            h.project = name;
            h.provider = provider;
            h.thread = thread;
            h.picks = Picks::default();
            h.files_request = None;
        });
        if self.agents.machine_can(host_of(&source).unwrap_or_default(), agents::setup::IGNORED_CAP)
            && self.agents.machine_can("", agents::moves::MOVE_OPTIONS_CAP)
        {
            let id = format!("ignored-move-{}", agents::request_id());
            let cwd = agent.cwd.clone();
            if self.outbox.project_ignored(&cwd, &id) {
                let tagged = host_of(&source).map_or_else(|| id.clone(), |h| hosts::session::tag(h, &id));
                self.handoff.update(cx, |h, _| h.files_request = Some(tagged));
            }
        }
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
            let mut options = self.handoff.read(cx).options(machine, cx);
            let home = host_of(machine).map_or_else(crate::modals::form::home, |h| self.host_agents.home_of(&format!("//{h}/")));
            for path in [&mut options.worktree, &mut options.into].into_iter().flatten() {
                if let Some(rest) = path.strip_prefix("~/") {
                    *path = format!("{}/{rest}", home.trim_end_matches('/'));
                }
            }
            self.begin_move(&agent, machine, true, Some(options), cx)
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
            h.in_flight.retain(|id| moves.get(id).is_some_and(|m| m.waiting() || m.moving() || m.state == "moved"));
            for m in moves.values() {
                if m.waiting() || m.moving() {
                    h.in_flight.insert(m.request_id.clone());
                }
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
            let target = if m.machine_id.is_empty() { m.new_path.clone() } else { hosts::place(&m.machine_id, &m.new_path) };
            let source = if m.source_machine.is_empty() { m.source_path.clone() } else { hosts::place(&m.source_machine, &m.source_path) };
            let following = self.handoff.read(cx).follow.contains(&m.agent_id);
            if !self.handoff.read(cx).settled.contains(&m.request_id) {
                self.know_tree(&target);
            }
            // A followed chat switches once its new transcript and terminal are here, so it doesn't blank between the two;
            // its worktree stays hidden until then, so the sidebar changes in the same frame.
            if following && !self.move_landed(&m, cx) {
                let since = self.handoff.read(cx).prefetched.get(&m.request_id).copied();
                if since.is_none() {
                    self.handoff.update(cx, |h, _| h.prefetched.insert(m.request_id.clone(), Instant::now()));
                    if !self.agents.timelines.contains_key(&m.new_agent_id) {
                        self.outbox.timeline(&m.new_agent_id);
                    }
                }
                if since.is_none_or(|at| at.elapsed() < Duration::from_secs(3)) {
                    continue;
                }
            }
            if self.handoff.update(cx, |h, _| h.in_flight.remove(&m.request_id) | h.settled.insert(m.request_id.clone())) {
                let at = self.handoff.update(cx, |h, _| h.positions.remove(&m.agent_id)).unwrap_or(usize::MAX);
                self.store.sections.move_session(&source, &target, at);
                self.save_soon(cx);
            }
            if following {
                self.handoff.update(cx, |h, _| h.follow.remove(&m.agent_id));
                self.carry_panes(&m, &source, &target, cx);
                self.focus_agent(&m.new_agent_id, window, cx)
            }
        }
    }
    /// Adds the worktree pocketd made for a move to the ones git read, until a refresh reads the machine it's on,
    /// so its session is placed in it and its project found.
    fn know_tree(&mut self, tree: &str) {
        if self.worktrees.values().flatten().any(|w| w.path == tree) {
            return;
        }
        let listed = self.agents.projects.keys().find_map(|p| Some((p.clone(), self.listed_trees(p)?.into_iter().find(|w| w.path == tree)?)));
        if let Some((p, w)) = listed {
            self.worktrees.entry(p).or_default().push(git::Worktree { made: true, ..w });
        }
    }
    fn move_landed(&self, m: &Move, cx: &App) -> bool {
        let term = self.agents.get(&m.new_agent_id).map(|a| a.terminal_id.clone()).unwrap_or_default();
        self.agents.timelines.contains_key(&m.new_agent_id) && self.terminals.read(cx).sessions.get(&term).and_then(|s| self.place_of(&s.info, cx)).is_some()
    }
    /// Gives the moved session's new worktree the panes its old one had, so following it changes only what moved.
    fn carry_panes(&mut self, m: &Move, source: &str, target: &str, cx: &mut Context<Self>) {
        let (Some(old), Some(new)) = (self.agents.get(&m.agent_id), self.agents.get(&m.new_agent_id)) else { return };
        let (old, new) = (old.terminal_id.clone(), new.terminal_id.clone());
        let tree = |t: &str, cx: &App| self.terminals.read(cx).sessions.get(t).and_then(|s| self.place_of(&s.info, cx));
        let (from, to) = (tree(&old, cx).unwrap_or_else(|| source.to_string()), tree(&new, cx).unwrap_or_else(|| target.to_string()));
        let (source, target) = (from.as_str(), to.as_str());
        self.workspaces.update(cx, |w, _| {
            if w.get(target).is_some_and(|t| !t.is_empty()) {
                return;
            }
            if let Some(carried) = w.get(source).filter(|s| s.tab_of(&old).is_some()).map(|s| s.moved_session(&old, &new, source, target)) {
                w.insert(target.to_string(), carried);
            }
        });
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
        let m = self.move_of(agent).filter(|m| m.state != "moved")?;
        let retrying = self.handoff.read(cx).marks.panel(m)?;
        Some(view::panel(m, retrying, cx))
    }

    /// The line a moved chat's timeline shows where it moved, with what can still be done with the old folder.
    pub(crate) fn moved_mark(&self, agent: &str, cx: &App) -> Option<crate::chat::transcript::Moved> {
        let m = self.move_of(agent).filter(|m| m.state == "moved")?;
        let opened = self.handoff.read(cx).opened.get(&m.request_id).is_some_and(|t| t.elapsed() < Duration::from_millis(1600));
        let time = chrono::DateTime::from_timestamp_millis(m.moved_at).map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default();
        let mut label = format!("Moved from {} · {time}", m.source_name);
        let mut actions = Vec::new();
        if m.source_machine.is_empty() {
            if m.old_deleted {
                label.push_str(" · Old folder deleted");
            } else {
                actions.push(("reveal", if opened { "Opened in Finder" } else { "Open old folder" }.to_string()));
                if m.can_delete {
                    actions.push(("delete", "Delete it".to_string()));
                }
            }
        }
        if m.summary_only {
            actions.push(("old", "View old conversation".to_string()));
        }
        let glyph = self.space_glyph(&Space::on((!m.machine_id.is_empty()).then_some(m.machine_id.as_str())));
        Some(crate::chat::transcript::Moved { request: m.request_id.clone(), at: m.moved_at, glyph, label, actions })
    }
}

fn move_options(thread: bool, has: bool, files: Option<Vec<String>>, worktree: Option<String>, into: Option<String>, copy: bool) -> agents::moves::MoveOptions {
    match (thread, has) {
        (true, _) => agents::moves::MoveOptions { files, ..Default::default() },
        (false, true) => agents::moves::MoveOptions { files, worktree, ..Default::default() },
        (false, false) => agents::moves::MoveOptions { files, into, copy, worktree: None },
    }
}

#[cfg(test)]
mod tests {
    use super::{Marks, move_options};
    use agents::moves::Move;
    use std::collections::HashMap;

    fn moves(state: &str) -> HashMap<String, Move> {
        HashMap::from([("m1".into(), Move { request_id: "m1".into(), state: state.into(), ..Default::default() })])
    }

    #[test]
    fn a_thread_asks_for_no_project_folder_or_worktree() {
        let typed = |s: &str| Some(s.to_string());
        let thread = move_options(true, false, None, typed("/w"), typed("~/code/Chạy report"), true);
        assert_eq!(thread, agents::moves::MoveOptions::default());
        let lacking = move_options(false, false, None, typed("/w"), typed("~/code/app"), true);
        assert_eq!((lacking.worktree, lacking.into.as_deref(), lacking.copy), (None, Some("~/code/app"), true));
        let holding = move_options(false, true, None, typed("/w"), typed("~/code/app"), true);
        assert_eq!((holding.worktree.as_deref(), holding.into, holding.copy), (Some("/w"), None, false));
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
