//! What Soul & skills shows and sends, over plain data: the agent's choices, where the bot's tickets land, which
//! ticket changes wake it, and its skills in the order the owner deals with them.

use agents::ListedModel;
use agents::bots::{BotInfo, BotPatch, Draft, Skill};
use agents::hosts::Link;
use agents::providers::{self, ProviderInfo};

pub(crate) const MODELS: [(&str, &str); 4] = [("", "Default"), ("haiku", "Haiku"), ("sonnet", "Sonnet"), ("opus", "Opus")];

pub(crate) const ACCESSES: [(&str, &str); 4] = [("ask", "Ask"), ("edits", "Edits"), ("auto", "Auto"), ("full", "Full")];

/// What happens when the bot needs code changed: nothing, or a ticket in To do or in Queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CodeWork {
    Never,
    Todo,
    Queued,
}

impl CodeWork {
    pub(crate) const ALL: [(CodeWork, &'static str); 3] = [(CodeWork::Never, "Never"), (CodeWork::Todo, "To do"), (CodeWork::Queued, "Queued")];

    pub(crate) fn of(wire: &str) -> Self {
        match wire {
            "never" => CodeWork::Never,
            "queued" => CodeWork::Queued,
            _ => CodeWork::Todo,
        }
    }

    pub(crate) fn wire(self) -> &'static str {
        match self {
            CodeWork::Never => "never",
            CodeWork::Todo => "todo",
            CodeWork::Queued => "queued",
        }
    }
}

/// Under the code-work choice; `limit` is the Board's, how many tickets work at once.
pub(crate) fn code_work_hint(limit: usize) -> String {
    format!("Queued starts on its own when a slot frees ({limit} at once; a ticket that needs you keeps its slot). To do waits for you to press Start.")
}

/// The changes to a ticket the bot filed that can wake it, as (wire, label).
pub(crate) const TICKET_WAKES: [(&str, &str); 3] = [("merged", "Merged"), ("failed", "Failed"), ("closed", "Closed by you")];

pub(crate) const OPEN_AT_ONCE: std::ops::RangeInclusive<u32> = 1..=12;

/// A provider as the harness picker lists it, with what pocketd says of running bots on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Harness {
    pub(crate) id: &'static str,
    pub(crate) runs_bots: bool,
    pub(crate) ask_only: bool,
    pub(crate) installed: bool,
}

impl Harness {
    pub(crate) fn of(id: &'static str, info: &ProviderInfo) -> Self {
        Self { id, runs_bots: !info.bots.is_empty(), ask_only: info.bots == "ask", installed: info.available }
    }

    pub(crate) fn pickable(&self) -> bool {
        self.runs_bots && self.installed
    }

    pub(crate) fn note(&self) -> Option<&'static str> {
        match self {
            Harness { runs_bots: false, .. } => Some("Not yet"),
            Harness { installed: false, .. } => Some("Not installed"),
            Harness { ask_only: true, .. } if providers::known(self.id).transport == providers::Transport::Acp => Some("Ask · no skills"),
            Harness { ask_only: true, .. } => Some("Runs at Ask"),
            _ => None,
        }
    }
}

pub(crate) fn acp_hint(id: &str) -> Option<String> {
    let detail = match id {
        "opencode" => "Home chats use the bot’s folder and a private AGENTS.md. Group folders require extra folder support.",
        "antigravity" => "Antigravity gets extra folders when it reports support for them.",
        _ if providers::known(id).transport == providers::Transport::Acp => {
            "Without a system prompt, the harness must read AGENTS.md in a private folder. The bot and group folders require extra folder support."
        }
        _ => return None,
    };
    Some(format!("This bot runs at Ask without skills and may need its own API key. {detail}"))
}

/// The models the bot may reply with, as (wire, label). Claude's are its aliases, which outlast its CLI's list.
pub(crate) fn model_choices(harness: &str, listed: &[ListedModel]) -> Vec<(String, String)> {
    if harness == "claude" {
        return MODELS.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect();
    }
    let own = listed.iter().filter(|m| !m.value.is_empty()).map(|m| (m.value.clone(), m.name.clone()));
    std::iter::once((String::new(), "Default".to_string())).chain(own).collect()
}

/// A computer the bot may run on, as the picker lists it: this one with an empty id, or a linked host.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Computer {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Choice {
    pub(crate) computer: Computer,
    /// A linked host's link; none for this computer.
    pub(crate) state: Option<&'static str>,
}

pub(crate) fn link_word(link: Option<&Link>) -> &'static str {
    match link {
        Some(Link::Online { .. }) => "Online",
        Some(Link::Connecting) => "Connecting\u{2026}",
        Some(Link::Asleep) => "Asleep \u{b7} wakes when you open it",
        Some(Link::Waking) => "Waking\u{2026}",
        Some(Link::Retrying(_)) => "Reconnecting\u{2026}",
        Some(Link::Failed(_)) => "Can\u{2019}t connect",
        None => "Not connected",
        Some(Link::Unknown) => "Status unknown",
    }
}

pub(crate) fn computers<'a>(here: &str, hosts: impl IntoIterator<Item = (Computer, Option<&'a Link>)>) -> Vec<Choice> {
    let this = Choice { computer: Computer { id: String::new(), name: here.into() }, state: None };
    std::iter::once(this).chain(hosts.into_iter().map(|(computer, link)| Choice { computer, state: Some(link_word(link)) })).collect()
}

pub(crate) fn may_start(bot: &BotInfo, harness: &str) -> bool {
    if bot.workers.is_empty() { bot.harness() == harness } else { bot.workers.iter().any(|w| w == harness) }
}

/// The workers list with `harness` on or off. Only its own harness is sent as empty, so it follows a later switch.
fn workers(bot: &BotInfo, harness: &str, on: bool) -> Vec<String> {
    let next: Vec<String> = providers::IDS.into_iter().filter(|id| if *id == harness { on } else { may_start(bot, id) }).map(String::from).collect();
    if next == [bot.harness()] { Vec::new() } else { next }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    Harness(String),
    /// The switch for a harness its workers may run on.
    Worker(String, bool),
    Model(String),
    Effort(String),
    Access(String),
    CodeWork(CodeWork),
    OpenAtOnce(i32),
    /// The switch for a ticket change, by wire name: on wakes the bot.
    Wake(String, bool),
    /// It may file Board tickets.
    Tickets(bool),
    /// The computer it runs on: a linked host's id, or empty for this one.
    Computer(String),
}

pub(crate) fn patch(bot: &BotInfo, change: Change) -> Option<BotPatch> {
    let p = match change {
        Change::Harness(h) if h != bot.harness() => BotPatch { agent: Some(h), ..Default::default() },
        Change::Worker(h, on) if may_start(bot, &h) != on => {
            let next = workers(bot, &h, on);
            if next == bot.workers {
                return None;
            }
            BotPatch { workers: Some(next), ..Default::default() }
        }
        Change::Model(m) if m != bot.model => BotPatch { model: Some(m), ..Default::default() },
        Change::Effort(e) if e != bot.effort => BotPatch { effort: Some(e), ..Default::default() },
        Change::Access(a) if a != bot.access => BotPatch { access: Some(a), ..Default::default() },
        Change::CodeWork(w) if w != CodeWork::of(&bot.code_work) => BotPatch { code_work: Some(w.wire().into()), ..Default::default() },
        Change::OpenAtOnce(step) => {
            let now = bot.open_at_once;
            let next = now.saturating_add_signed(step).clamp(*OPEN_AT_ONCE.start(), *OPEN_AT_ONCE.end());
            if next == now {
                return None;
            }
            BotPatch { open_at_once: Some(next), ..Default::default() }
        }
        Change::Computer(host) if host != bot.host => BotPatch { host: Some(host), ..Default::default() },
        Change::Tickets(on) if on != bot.tickets => BotPatch { tickets: Some(on), ..Default::default() },
        Change::Wake(name, on) if wakes(bot, &name) != on => {
            let mut quiet: Vec<String> = bot.ticket_quiet.iter().filter(|q| **q != name).cloned().collect();
            if !on {
                quiet.push(name);
            }
            BotPatch { ticket_quiet: Some(quiet), ..Default::default() }
        }
        _ => return None,
    };
    Some(p)
}

pub(crate) fn wakes(bot: &BotInfo, name: &str) -> bool {
    !bot.ticket_quiet.iter().any(|q| q == name)
}

/// Where one of a bot's skills stands with its owner.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SkillState {
    /// The bot proposed it (`propose_skill`); it is a draft, never a file, until the owner accepts it.
    Proposed {
        draft: String,
        why: String,
    },
    /// Its file changed since the owner approved it, or was never approved: runs don't load it.
    Unapproved {
        sha: String,
    },
    Approved,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SkillRow {
    pub(crate) name: String,
    pub(crate) state: SkillState,
}

impl SkillRow {
    pub(crate) fn hint(&self) -> String {
        match &self.state {
            SkillState::Proposed { why, .. } if !why.trim().is_empty() => format!("Proposed: {}", why.trim()),
            SkillState::Proposed { .. } => "Proposed, needs your approval".into(),
            SkillState::Unapproved { .. } => "Runs don't get it until you approve it".into(),
            SkillState::Approved => "Approved".into(),
        }
    }

    /// Its file, to read; a proposal has none yet.
    pub(crate) fn path(&self) -> Option<String> {
        (!matches!(self.state, SkillState::Proposed { .. })).then(|| format!("skills/{}/SKILL.md", self.name))
    }
}

fn rank(s: &SkillState) -> u8 {
    match s {
        SkillState::Proposed { .. } => 0,
        SkillState::Unapproved { .. } => 1,
        SkillState::Approved => 2,
    }
}

/// `bot`'s skills and the skills it proposed that wait on the owner, what waits first, then by name.
/// The proposal shown, while it is still open: pocketd keeps an accepted or dismissed one in `drafts` with its new
/// status.
pub(crate) fn open_draft(shown: Option<String>, drafts: &[Draft]) -> Option<String> {
    shown.filter(|id| drafts.iter().any(|d| &d.id == id && d.status == "open"))
}

pub(crate) fn skill_rows(bot: &str, skills: &[Skill], drafts: &[Draft]) -> Vec<SkillRow> {
    let proposed = drafts.iter().filter(|d| d.bot_id == bot && d.kind == "skill" && d.status == "open").map(|d| SkillRow {
        name: d.body.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        state: SkillState::Proposed { draft: d.id.clone(), why: d.why.clone() },
    });
    let files = skills
        .iter()
        .map(|s| SkillRow { name: s.name.clone(), state: if s.approved { SkillState::Approved } else { SkillState::Unapproved { sha: s.sha.clone() } } });
    let mut rows: Vec<SkillRow> = proposed.chain(files).collect();
    rows.sort_by(|a, b| rank(&a.state).cmp(&rank(&b.state)).then_with(|| a.name.cmp(&b.name)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bot() -> BotInfo {
        BotInfo { id: "bot_ci".into(), name: "CI Watch".into(), access: "ask".into(), code_work: "todo".into(), open_at_once: 3, ..Default::default() }
    }

    #[test]
    fn moving_a_bot_sends_its_new_computer_and_this_one_as_empty() {
        let away = BotInfo { host: "devbox".into(), ..bot() };
        let sent = |b: &BotInfo, to: &str| patch(b, Change::Computer(to.into())).map(|p| serde_json::to_value(p).unwrap());
        assert_eq!(sent(&bot(), "devbox"), Some(json!({"host": "devbox"})));
        assert_eq!(sent(&away, ""), Some(json!({"host": ""})));
        assert_eq!(sent(&away, "devbox"), None);
    }

    #[test]
    fn the_picker_lists_this_computer_then_every_linked_host_with_its_link() {
        let devbox = Computer { id: "devbox".into(), name: "Dev box".into() };
        let listed = computers("This Mac", [(devbox, None)]);
        assert_eq!(listed.iter().map(|c| (c.computer.id.as_str(), c.state)).collect::<Vec<_>>(), [("", None), ("devbox", Some("Not connected"))]);
    }

    #[test]
    fn a_proposal_shown_closes_once_it_leaves_the_drafts() {
        let mut drafts = vec![Draft { id: "d1".into(), status: "open".into(), ..Default::default() }];
        assert_eq!(open_draft(Some("d1".into()), &drafts), Some("d1".into()));
        assert_eq!(open_draft(Some("d1".into()), &[]), None);
        drafts[0].status = "accepted".into();
        assert_eq!(open_draft(Some("d1".into()), &drafts), None);
    }

    #[test]
    fn turning_a_ticket_change_off_adds_it_to_the_quiet_list_and_on_takes_it_out() {
        let mut b = bot();
        assert_eq!(patch(&b, Change::Wake("closed".into(), false)), Some(BotPatch { ticket_quiet: Some(vec!["closed".into()]), ..Default::default() }));
        b.ticket_quiet = vec!["closed".into()];
        assert!(!wakes(&b, "closed"));
        assert_eq!(patch(&b, Change::Wake("closed".into(), true)), Some(BotPatch { ticket_quiet: Some(vec![]), ..Default::default() }));
        assert_eq!(patch(&b, Change::Wake("closed".into(), false)), None);
    }

    #[test]
    fn open_at_once_steps_between_one_and_twelve() {
        let mut b = bot();
        assert_eq!(patch(&b, Change::OpenAtOnce(1)).and_then(|p| p.open_at_once), Some(4));
        b.open_at_once = 12;
        assert_eq!(patch(&b, Change::OpenAtOnce(1)), None);
        b.open_at_once = 1;
        assert_eq!(patch(&b, Change::OpenAtOnce(-1)), None);
    }

    #[test]
    fn picking_where_tickets_land_sends_only_a_new_choice() {
        let b = bot();
        assert_eq!(patch(&b, Change::CodeWork(CodeWork::Todo)), None);
        assert_eq!(patch(&b, Change::CodeWork(CodeWork::Queued)), Some(BotPatch { code_work: Some("queued".into()), ..Default::default() }));
        assert_eq!(CodeWork::of(""), CodeWork::Todo);
        assert_eq!(patch(&b, Change::Model("opus".into())), Some(BotPatch { model: Some("opus".into()), ..Default::default() }));
        assert_eq!(patch(&b, Change::Access("ask".into())), None);
    }

    #[test]
    fn proposed_skills_come_first_then_unapproved_then_approved() {
        let skills = [Skill { name: "deploy".into(), sha: "a1".into(), approved: true }, Skill { name: "audit".into(), sha: "b2".into(), approved: false }];
        let proposal = Draft {
            id: "drf_1".into(),
            bot_id: "bot_ci".into(),
            kind: "skill".into(),
            status: "open".into(),
            body: json!({"name": "triage"}),
            ..Default::default()
        };
        let other = Draft { bot_id: "bot_dep".into(), ..proposal.clone() };
        let rows = skill_rows("bot_ci", &skills, &[proposal, other]);
        let names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["triage", "audit", "deploy"]);
        assert_eq!(rows[0].path(), None);
        assert_eq!(rows[1].path().as_deref(), Some("skills/audit/SKILL.md"));
        assert_eq!(rows[1].state, SkillState::Unapproved { sha: "b2".into() });
    }

    #[test]
    fn a_harness_without_a_bot_adapter_is_not_yet_and_cannot_be_picked() {
        let info = |bots: &str, available| ProviderInfo { bots: bots.into(), available, ..Default::default() };
        let said = |h: Harness| (h.pickable(), h.note());
        assert_eq!(said(Harness::of("claude", &info("hook", true))), (true, None));
        assert_eq!(said(Harness::of("codex", &info("ask", true))), (true, Some("Runs at Ask")));
        assert_eq!(said(Harness::of("codex", &info("ask", false))), (false, Some("Not installed")));
        assert_eq!(said(Harness::of("cursor", &info("", true))), (false, Some("Not yet")));
        assert_eq!(said(Harness::of("opencode", &info("ask", true))), (true, Some("Ask · no skills")));
        assert_eq!(said(Harness::of("cursor", &info("ask", false))), (false, Some("Not installed")));
    }

    #[test]
    fn acp_hints_explain_where_instructions_and_group_folders_go() {
        assert_eq!(acp_hint("codex"), None);
        let open = acp_hint("opencode").expect("OpenCode hint");
        assert!(open.contains("Home chats use the bot’s folder") && open.contains("private AGENTS.md") && open.contains("Group folders require"));
        assert!(acp_hint("antigravity").is_some_and(|s| s.contains("when it reports support")));
        let hermes = acp_hint("hermes").expect("Hermes hint");
        assert!(hermes.contains("AGENTS.md in a private folder") && hermes.contains("bot and group folders require extra folder support"));
    }

    #[test]
    fn picking_another_harness_sends_it_alone_so_pocketd_clears_the_model() {
        let b = BotInfo { model: "opus".into(), ..bot() };
        assert_eq!(patch(&b, Change::Harness("claude".into())), None);
        assert_eq!(patch(&b, Change::Harness("codex".into())), Some(BotPatch { agent: Some("codex".into()), ..Default::default() }));
    }

    #[test]
    fn workers_start_as_the_bots_own_harness_and_going_back_to_it_sends_none() {
        let mut b = bot();
        let sent = |b: &BotInfo, h: &str, on| patch(b, Change::Worker(h.into(), on)).and_then(|p| p.workers);
        assert!(may_start(&b, "claude") && !may_start(&b, "codex"));
        assert_eq!(sent(&b, "codex", true), Some(vec!["claude".to_string(), "codex".to_string()]));
        assert_eq!(sent(&b, "claude", false), None);
        b.workers = vec!["claude".into(), "codex".into()];
        assert_eq!(sent(&b, "codex", false), Some(vec![]));
        assert_eq!(sent(&b, "claude", false), Some(vec!["codex".to_string()]));
    }

    #[test]
    fn another_harness_offers_the_models_its_cli_listed_after_default() {
        let listed = [ListedModel { value: "gpt-5.5".into(), name: "GPT-5.5".into(), ..Default::default() }];
        let values = |h| model_choices(h, &listed).into_iter().map(|(v, _)| v).collect::<Vec<_>>();
        assert_eq!(values("codex"), ["", "gpt-5.5"]);
        assert_eq!(values("claude"), ["", "haiku", "sonnet", "opus"]);
    }
}
