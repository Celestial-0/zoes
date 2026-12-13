//! The Add a machine sheet's walk: SSH details, pocketd's install, then the agents to put on the new machine.

use crate::accounts;
use crate::agent_cli::{Job, set};
use ::agents::providers;
use daemon::Account;
use std::collections::HashMap;

pub(crate) const OFFERED: [&str; 3] = ["claude", "codex", "pi"];

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Step {
    #[default]
    Form,
    Installing(String),
    Agents(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AgentState {
    Checking,
    Missing,
    Installing,
    Failed(String),
    SignedOut,
    /// Signed in as this person; none for an agent that keeps its own login.
    Ready(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum View {
    Form,
    Installing(String),
    Agents(String),
    SigningIn { host: String, provider: &'static str },
}

#[derive(Default)]
pub(crate) struct Onboard {
    pub step: Step,
    jobs: Vec<(&'static str, Job)>,
    attempts: HashMap<&'static str, String>,
}

fn job<'a>(jobs: &'a [(&'static str, Job)], id: &str) -> Option<&'a Job> {
    jobs.iter().find(|(i, _)| *i == id).map(|(_, j)| j)
}

impl Onboard {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn host(&self) -> Option<&str> {
        match &self.step {
            Step::Form => None,
            Step::Installing(h) | Step::Agents(h) => Some(h),
        }
    }

    pub fn installing(&self, host: &str) -> bool {
        matches!(&self.step, Step::Installing(id) if id == host)
    }

    pub fn continue_to_agents(&mut self) -> Option<String> {
        let Step::Installing(host) = &self.step else { return None };
        let host = host.clone();
        self.step = Step::Agents(host.clone());
        Some(host)
    }

    pub fn view(&self, signing: Option<&'static str>) -> View {
        match (&self.step, signing) {
            (Step::Form, _) => View::Form,
            (Step::Installing(host), _) => View::Installing(host.clone()),
            (Step::Agents(host), Some(provider)) => View::SigningIn { host: host.clone(), provider },
            (Step::Agents(host), None) => View::Agents(host.clone()),
        }
    }

    pub fn start_install(&mut self, provider: &'static str) -> Option<(&'static str, String)> {
        if matches!(job(&self.jobs, provider), Some(Job::Running | Job::Finding(_))) {
            return None;
        }
        let command = Some(providers::known(provider).install.command).filter(|c| !c.is_empty())?;
        let attempt = ::agents::request_id();
        self.attempts.insert(provider, attempt.clone());
        set(&mut self.jobs, provider, Job::Running);
        Some((command, attempt))
    }

    pub fn install_ran(&mut self, provider: &'static str, attempt: &str, ran: Result<String, String>) -> bool {
        if self.attempts.get(provider).map(String::as_str) != Some(attempt) || job(&self.jobs, provider) != Some(&Job::Running) {
            return false;
        }
        self.attempts.remove(provider);
        let command = providers::known(provider).install.command;
        match ran {
            Ok(output) => set(&mut self.jobs, provider, Job::Finding(output)),
            Err(e) => set(&mut self.jobs, provider, Job::Failed(format!("$ {command}\n{e}"))),
        }
        matches!(job(&self.jobs, provider), Some(Job::Finding(_)))
    }

    /// Lets go of an install under way: its result is ignored, though the command goes on running there.
    pub fn cancel_install(&mut self, provider: &str) {
        if matches!(job(&self.jobs, provider), Some(Job::Running | Job::Finding(_))) {
            self.jobs.retain(|(id, _)| *id != provider);
            self.attempts.remove(provider);
        }
    }

    pub fn found(&mut self, installed: impl Fn(&str) -> Option<bool>) {
        for (id, j) in &mut self.jobs {
            let Job::Finding(output) = j else { continue };
            match installed(id) {
                Some(true) => *j = Job::Done,
                Some(false) => {
                    let (command, name) = (providers::known(id).install.command, providers::known(id).command);
                    *j = Job::Failed(format!("$ {command}\n{output}\nInstalled, but pocketd doesn't find {name} on its PATH."));
                }
                None => {}
            }
        }
    }

    pub fn agent_state(&self, provider: &str, installed: Option<bool>, accounts: &[Account]) -> AgentState {
        match job(&self.jobs, provider) {
            Some(Job::Running | Job::Finding(_)) => return AgentState::Installing,
            Some(Job::Failed(e)) => return AgentState::Failed(e.clone()),
            Some(Job::Done) | None => {}
        }
        match installed {
            None => AgentState::Checking,
            Some(false) => AgentState::Missing,
            Some(true) if !providers::get(provider).is_some_and(|b| b.adds_accounts) => AgentState::Ready(None),
            Some(true) => match accounts::listed(accounts, provider).find(|a| a.signed_in) {
                Some(a) => AgentState::Ready(Some(who(a))),
                None => AgentState::SignedOut,
            },
        }
    }
}

fn who(a: &Account) -> String {
    let plan = Some(a.plan.as_str()).filter(|p| !p.is_empty());
    [Some(accounts::name(a)), plan].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

pub(crate) fn sign_in_key(host: accounts::Host, provider: &str, list: &[Account]) -> accounts::Key {
    let id = accounts::listed(list, provider).find(|a| !a.signed_in).map(|a| a.id.clone()).unwrap_or_default();
    accounts::Key { host, provider: provider.into(), id }
}

pub(crate) fn any_ready(states: &[AgentState]) -> bool {
    states.iter().any(|s| matches!(s, AgentState::Ready(_)))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    Text(String),
    Code(String),
}

fn text(s: impl Into<String>) -> Piece {
    Piece::Text(s.into())
}

fn code(s: impl Into<String>) -> Piece {
    Piece::Code(s.into())
}

fn why(output: &str) -> &str {
    output.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default()
}

pub(crate) fn row_line(provider: &str, state: &AgentState, host: &str) -> Vec<Piece> {
    let b = providers::known(provider);
    match state {
        AgentState::Checking => vec![text(format!("Looking for it on {host}\u{2026}"))],
        AgentState::Missing => vec![text("Not installed \u{b7} "), code(b.install.command)],
        AgentState::Installing => vec![text(format!("Installing on {host}\u{2026}"))],
        AgentState::Failed(e) => vec![text(format!("Couldn\u{2019}t install on {host} \u{b7} {}", why(e)))],
        AgentState::SignedOut => {
            let how = if b.pastes_code { "Signs in at claude.ai, then you paste its code here" } else { "Signs in with a one-time code in your browser" };
            vec![text(format!("Installed \u{b7} not signed in \u{b7} {how}"))]
        }
        AgentState::Ready(Some(who)) => vec![text(format!("Signed in as {who}"))],
        AgentState::Ready(None) => {
            vec![text("Installed \u{b7} Pi keeps its own login: "), code("/login"), text(" in its first chat, or a model API key")]
        }
    }
}

pub(crate) fn fine_print(host: &str) -> String {
    format!("Logins stay on {host}. Nothing is copied from this Mac.")
}

pub(crate) fn title(view: &View, name: &str) -> String {
    match view {
        View::Form => "Add a machine".into(),
        View::Installing(_) => "Installing pocketd".into(),
        View::Agents(_) => format!("Agents on {name}"),
        View::SigningIn { provider, .. } => format!("Sign in to {} on {name}", theme::provider_name(provider)),
    }
}

pub(crate) fn machine_line(address: &str, system: &str, memory_gb: Option<String>) -> String {
    let memory = memory_gb.map(|gb| format!("{gb} GB"));
    [Some(address.to_string()), Some(system.to_string()).filter(|s| !s.is_empty()), memory].into_iter().flatten().collect::<Vec<_>>().join(" \u{b7} ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(provider: &str, signed_in: bool) -> Account {
        Account { id: "builtin".into(), provider: provider.into(), email: "mingo@claude.ai".into(), plan: "Max".into(), signed_in, ..Default::default() }
    }

    fn flat(line: &[Piece]) -> String {
        line.iter()
            .map(|p| match p {
                Piece::Text(t) | Piece::Code(t) => t.as_str(),
            })
            .collect()
    }

    #[test]
    fn the_sheet_moves_to_the_agents_only_from_the_install() {
        let mut flow = Onboard::default();
        assert_eq!(flow.continue_to_agents(), None, "the form has no install to leave");
        flow.step = Step::Installing("gpu".into());
        assert_eq!(flow.continue_to_agents(), Some("gpu".into()));
        assert_eq!(flow.step, Step::Agents("gpu".into()));
        assert_eq!(flow.continue_to_agents(), None);
    }

    #[test]
    fn a_sign_in_running_on_the_host_covers_its_agent_list_until_it_ends() {
        let mut flow = Onboard::default();
        assert_eq!(flow.view(Some("claude")), View::Form);
        flow.step = Step::Installing("gpu".into());
        assert_eq!(flow.view(Some("claude")), View::Installing("gpu".into()));
        flow.step = Step::Agents("gpu".into());
        assert_eq!(flow.view(Some("claude")), View::SigningIn { host: "gpu".into(), provider: "claude" });
        assert_eq!(flow.view(None), View::Agents("gpu".into()));
    }

    #[test]
    fn an_agent_is_missing_signed_out_or_ready_by_what_the_host_finds_and_its_accounts_say() {
        let flow = Onboard::default();
        let signed = [account("claude", true)];
        assert_eq!(flow.agent_state("claude", None, &[]), AgentState::Checking);
        assert_eq!(flow.agent_state("claude", Some(false), &signed), AgentState::Missing);
        assert_eq!(flow.agent_state("claude", Some(true), &[account("claude", false)]), AgentState::SignedOut);
        assert_eq!(flow.agent_state("claude", Some(true), &signed), AgentState::Ready(Some("mingo@claude.ai \u{b7} Max".into())));
        assert_eq!(flow.agent_state("codex", Some(true), &signed), AgentState::SignedOut, "another agent's account doesn't count");
    }

    #[test]
    fn pi_is_ready_once_installed_as_it_keeps_its_own_login() {
        let flow = Onboard::default();
        assert_eq!(flow.agent_state("pi", Some(true), &[]), AgentState::Ready(None));
        assert_eq!(flow.agent_state("pi", Some(false), &[]), AgentState::Missing);
    }

    #[test]
    fn an_install_runs_until_the_host_finds_the_agent_then_the_row_follows_the_host() {
        let mut flow = Onboard::default();
        let (command, attempt) = flow.start_install("claude").unwrap();
        assert_eq!(command, "curl -fsSL https://claude.ai/install.sh | bash");
        assert_eq!(flow.start_install("claude"), None, "one at a time");
        assert_eq!(flow.agent_state("claude", Some(false), &[]), AgentState::Installing);
        assert!(flow.install_ran("claude", &attempt, Ok("done".into())), "pocketd is asked what it finds");
        flow.found(|_| None);
        assert_eq!(flow.agent_state("claude", Some(false), &[]), AgentState::Installing, "still waiting on pocketd");
        flow.found(|id| Some(id == "claude"));
        assert_eq!(flow.agent_state("claude", Some(true), &[]), AgentState::SignedOut);
    }

    #[test]
    fn an_install_pocketd_does_not_find_fails_with_what_it_printed() {
        let mut flow = Onboard::default();
        let (_, attempt) = flow.start_install("codex").unwrap();
        flow.install_ran("codex", &attempt, Ok("ok".into()));
        flow.found(|_| Some(false));
        let AgentState::Failed(e) = flow.agent_state("codex", Some(false), &[]) else { panic!("not failed") };
        assert!(e.starts_with("$ curl -fsSL https://chatgpt.com/codex/install.sh | sh\nok\n"));
        assert!(flow.start_install("codex").is_some(), "it can be tried again");
    }

    #[test]
    fn an_install_that_cannot_run_fails_and_says_why() {
        let mut flow = Onboard::default();
        let (_, attempt) = flow.start_install("pi").unwrap();
        assert!(!flow.install_ran("pi", &attempt, Err("npm: command not found".into())));
        let state = flow.agent_state("pi", Some(false), &[]);
        assert_eq!(flat(&row_line("pi", &state, "gpu")), "Couldn\u{2019}t install on gpu \u{b7} npm: command not found");
    }

    #[test]
    fn a_cancelled_install_ignores_its_result() {
        let mut flow = Onboard::default();
        let (_, attempt) = flow.start_install("claude").unwrap();
        flow.cancel_install("claude");
        assert_eq!(flow.agent_state("claude", Some(false), &[]), AgentState::Missing);
        assert!(!flow.install_ran("claude", &attempt, Ok("late".into())));
        assert_eq!(flow.agent_state("claude", Some(false), &[]), AgentState::Missing);
    }

    #[test]
    fn a_cancelled_install_cannot_settle_the_replacement_attempt() {
        for result in [Ok("old output".into()), Err("old failure".into())] {
            let mut flow = Onboard::default();
            let (_, cancelled) = flow.start_install("claude").unwrap();
            flow.cancel_install("claude");
            let (_, attempt) = flow.start_install("claude").unwrap();
            assert!(!flow.install_ran("claude", &cancelled, result));
            assert_eq!(flow.agent_state("claude", Some(false), &[]), AgentState::Installing);
            assert!(flow.install_ran("claude", &attempt, Ok("new output".into())));
            flow.found(|_| Some(true));
            assert_eq!(flow.agent_state("claude", Some(true), &[]), AgentState::SignedOut);
        }
    }

    #[test]
    fn a_sign_in_takes_up_the_signed_out_account_before_adding_another() {
        let signed_out = Account { id: "work".into(), ..account("claude", false) };
        let key = |list: &[Account]| sign_in_key(Some("gpu".into()), "claude", list).id;
        assert_eq!(key(&[]), "", "a new account");
        assert_eq!(key(&[account("claude", true)]), "");
        assert_eq!(key(&[account("claude", true), signed_out]), "work");
    }

    #[test]
    fn the_footer_says_done_once_any_agent_is_ready() {
        assert!(!any_ready(&[AgentState::Missing, AgentState::SignedOut, AgentState::Installing]));
        assert!(any_ready(&[AgentState::Missing, AgentState::Ready(None)]));
    }

    #[test]
    fn each_row_says_what_the_designs_table_says() {
        let line = |p, s: AgentState| flat(&row_line(p, &s, "gpu"));
        assert_eq!(line("claude", AgentState::Missing), "Not installed \u{b7} curl -fsSL https://claude.ai/install.sh | bash");
        assert_eq!(line("codex", AgentState::Missing), "Not installed \u{b7} curl -fsSL https://chatgpt.com/codex/install.sh | sh");
        assert_eq!(line("pi", AgentState::Missing), "Not installed \u{b7} npm i -g @earendil-works/pi-coding-agent");
        assert_eq!(line("claude", AgentState::Installing), "Installing on gpu\u{2026}");
        assert_eq!(line("claude", AgentState::SignedOut), "Installed \u{b7} not signed in \u{b7} Signs in at claude.ai, then you paste its code here");
        assert_eq!(line("codex", AgentState::SignedOut), "Installed \u{b7} not signed in \u{b7} Signs in with a one-time code in your browser");
        assert_eq!(line("claude", AgentState::Ready(Some("mingo@claude.ai \u{b7} Max".into()))), "Signed in as mingo@claude.ai \u{b7} Max");
        assert_eq!(line("pi", AgentState::Ready(None)), "Installed \u{b7} Pi keeps its own login: /login in its first chat, or a model API key");
    }

    #[test]
    fn the_sheet_is_titled_for_each_view_and_names_where_logins_stay() {
        assert_eq!(title(&View::Form, "gpu"), "Add a machine");
        assert_eq!(title(&View::Installing("gpu".into()), "gpu"), "Installing pocketd");
        assert_eq!(title(&View::Agents("gpu".into()), "gpu"), "Agents on gpu");
        assert_eq!(title(&View::SigningIn { host: "gpu".into(), provider: "claude" }, "gpu"), "Sign in to Claude Code on gpu");
        assert_eq!(title(&View::SigningIn { host: "gpu".into(), provider: "codex" }, "gpu"), "Sign in to Codex on gpu");
        assert_eq!(fine_print("gpu"), "Logins stay on gpu. Nothing is copied from this Mac.");
    }

    #[test]
    fn a_finished_install_says_where_the_machine_is_what_it_runs_and_its_memory() {
        assert_eq!(machine_line("root@gpu.mingo.dev", "Ubuntu 24.04", Some("32".into())), "root@gpu.mingo.dev \u{b7} Ubuntu 24.04 \u{b7} 32 GB");
        assert_eq!(machine_line("root@gpu.mingo.dev", "", None), "root@gpu.mingo.dev");
    }
}
