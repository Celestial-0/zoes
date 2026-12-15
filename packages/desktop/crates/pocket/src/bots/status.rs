//! A bot's one status line, over plain data: the word that is the signal, what follows it, its antenna light, and the
//! rail's count of bots waiting on the owner.

use crate::status::Status;
use agents::bots::{BotInfo, Kickoff};
use agents::{Permission, Summary};
use std::collections::HashSet;
use ui::Light;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Waiting,
    /// Its first run: the kickoff, then the owner's first message, until that is answered.
    SettingUp,
    Working,
    Failed,
    Quiet,
    Paused,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub word: String,
    pub rest: String,
    pub tone: Tone,
    pub light: Light,
}

impl Line {
    fn new(word: &str, rest: String, tone: Tone, light: Light) -> Self {
        Line { word: word.into(), rest, tone, light }
    }

    pub(crate) fn waiting(&self) -> bool {
        self.tone == Tone::Waiting
    }
}

/// The bot's sessions: the ones playing it, its home chat, and every session they delegated or forked, at any depth.
pub(crate) fn sessions_of<'a>(bot: &BotInfo, list: &'a [Summary]) -> Vec<&'a Summary> {
    let home = |a: &Summary| !bot.terminal_id.is_empty() && a.terminal_id == bot.terminal_id;
    let mut ids: HashSet<&str> = list.iter().filter(|a| a.bot.as_ref().is_some_and(|b| b.bot_id == bot.id) || home(a)).map(|a| a.id.as_str()).collect();
    loop {
        let before = ids.len();
        ids.extend(list.iter().filter(|a| !a.parent.is_empty() && ids.contains(a.parent.as_str())).map(|a| a.id.as_str()).collect::<Vec<_>>());
        if ids.len() == before {
            break;
        }
    }
    list.iter().filter(|a| ids.contains(a.id.as_str())).collect()
}

fn finished_ago(ms: i64, now: i64) -> String {
    match (now - ms).max(0) / 60_000 {
        0 => "just now".into(),
        m if m < 60 => format!("{m}m ago"),
        m if m < 24 * 60 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / (24 * 60)),
    }
}

/// Bot `bot`'s line, from its sessions in `list` and the asks in `pending`, at `now` (ms). Most pressing first: paused,
/// an ask waiting on the owner, its first run under way, a run at work, its last run failing, its last run finishing.
pub(crate) fn line(bot: &BotInfo, list: &[Summary], pending: &[Permission], now: i64) -> Line {
    if bot.paused {
        return Line::new("Paused", String::new(), Tone::Paused, Light::Off);
    }
    let own = sessions_of(bot, list);
    let asked = pending.iter().any(|p| own.iter().any(|a| a.id == p.agent_id));
    if asked || own.iter().any(|a| Status::of(a) == Some(Status::NeedsYou)) {
        return Line::new("Waiting on you", String::new(), Tone::Waiting, Light::Waiting);
    }
    let working = own.iter().any(|a| Status::of(a) == Some(Status::Working));
    if bot.first_run && !matches!(bot.kickoff(), Kickoff::StartFailed | Kickoff::NoReply) {
        return Line::new("Getting set up", String::new(), Tone::SettingUp, if working { Light::Working } else { Light::Off });
    }
    if working {
        return Line::new("Working", String::new(), Tone::Working, Light::Working);
    }
    match own.iter().max_by_key(|a| a.updated_at) {
        Some(last) if Status::of(last) == Some(Status::Failed) => Line::new("Failed", String::new(), Tone::Failed, Light::Failed),
        Some(last) => Line::new("Finished", format!(" {}", finished_ago(last.updated_at, now)), Tone::Quiet, Light::Off),
        None => Line::new("Idle", String::new(), Tone::Quiet, Light::Off),
    }
}

/// Whether the bot waits on its owner: pocketd says what for, or one of its chats here asks.
pub(crate) fn needs_you(bot: &BotInfo, list: &[Summary], pending: &[Permission]) -> bool {
    !bot.paused && (!bot.needs.is_empty() || line(bot, list, pending, 0).waiting())
}

/// How many bots wait on the owner: the rail's Bots badge, and the sidebar's Needs you group.
pub(crate) fn waiting(bots: &[BotInfo], list: &[Summary], pending: &[Permission]) -> usize {
    bots.iter().filter(|b| needs_you(b, list, pending)).count()
}

pub(crate) fn wants_open(bot: &BotInfo, sent: &HashSet<String>) -> bool {
    bot.terminal_id.is_empty() && bot.host_error.is_empty() && !bot.paused && !sent.contains(&bot.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use agents::Bot as BotRole;

    const MIN: i64 = 60_000;

    fn bot() -> BotInfo {
        BotInfo { id: "bot_ci".into(), name: "CI Watch".into(), terminal_id: "t-home".into(), ..Default::default() }
    }

    fn session(id: &str, status: &str, updated: i64) -> Summary {
        Summary { id: id.into(), terminal_id: format!("t-{id}"), status: status.into(), attached: true, updated_at: updated, ..Default::default() }
    }

    fn home(status: &str, updated: i64) -> Summary {
        Summary { terminal_id: "t-home".into(), ..session("home", status, updated) }
    }

    fn ask(agent: &str) -> Permission {
        Permission { request_id: "r1".into(), agent_id: agent.into(), ..Default::default() }
    }

    #[test]
    fn a_paused_bot_says_paused_whatever_its_runs_do() {
        let mut b = bot();
        b.paused = true;
        let l = line(&b, &[home("working", 0)], &[ask("home")], 0);
        assert_eq!((l.word.as_str(), l.tone, l.light), ("Paused", Tone::Paused, Light::Off));
    }

    #[test]
    fn an_ask_in_a_worker_it_delegated_is_waiting_on_you() {
        let worker = Summary { parent: "home".into(), ..session("w1", "working", 0) };
        let l = line(&bot(), &[home("working", 0), worker], &[ask("w1")], 0);
        assert_eq!((l.word.as_str(), l.light), ("Waiting on you", Light::Waiting));
        assert!(l.waiting());
    }

    #[test]
    fn a_run_at_work_says_working_with_the_antenna_lit() {
        let run = Summary { bot: Some(BotRole { bot_id: "bot_ci".into(), ..Default::default() }), ..session("run", "working", 0) };
        let l = line(&bot(), &[home("idle", 0), run], &[], 0);
        assert_eq!((l.word.as_str(), l.light), ("Working", Light::Working));
    }

    #[test]
    fn a_finished_run_says_how_long_ago() {
        let now = 1_000 * MIN;
        let at = |updated| line(&bot(), &[home("done", updated)], &[], now);
        assert_eq!(at(now).rest, " just now");
        assert_eq!(at(now - 9 * MIN).rest, " 9m ago");
        assert_eq!(at(now - 120 * MIN).rest, " 2h ago");
        assert_eq!(at(now - 25 * 60 * MIN).word, "Finished");
        assert_eq!(at(now - 25 * 60 * MIN).rest, " 1d ago");
    }

    #[test]
    fn a_failed_last_run_lights_the_antenna_red_and_a_bot_that_never_ran_is_idle() {
        let failed = Summary { failed: true, ..home("done", 5) };
        assert_eq!(line(&bot(), &[failed], &[], 10).light, Light::Failed);
        assert_eq!(line(&bot(), &[session("other", "working", 0)], &[], 10).word, "Idle");
    }

    #[test]
    fn the_rail_counts_each_bot_waiting_on_you_once() {
        let mut other = bot();
        other.id = "bot_dep".into();
        other.terminal_id = "t-dep".into();
        let list = [home("needsYou", 0), Summary { terminal_id: "t-dep".into(), ..session("dep", "idle", 0) }];
        assert_eq!(waiting(&[bot(), other.clone()], &list, &[ask("home"), ask("home")]), 1);
        let told = BotInfo { needs: "Wants to merge #812".into(), ..other };
        assert_eq!(waiting(&[told], &[], &[]), 1, "pocketd's word counts for a bot on another computer");
    }

    #[test]
    fn a_ticket_a_bot_filed_that_needs_you_never_counts_toward_the_rail() {
        let ticket_session = session("tk", "needsYou", 0);
        assert_eq!(waiting(&[bot()], &[home("idle", 0), ticket_session], &[ask("tk")]), 0);
        assert_eq!(waiting(&[bot()], &[home("needsYou", 0)], &[]), 1);
    }

    #[test]
    fn a_bot_in_its_first_run_is_getting_set_up_until_its_kickoff_fails() {
        let mut b = BotInfo { first_run: true, kickoff: "running".into(), ..bot() };
        assert_eq!((line(&b, &[home("working", 0)], &[], 0).word.as_str(), line(&b, &[home("working", 0)], &[], 0).light), ("Getting set up", Light::Working));
        assert_eq!(line(&b, &[home("idle", 0)], &[], 0).word, "Getting set up");
        assert_eq!(line(&b, &[home("needsYou", 0)], &[], 0).word, "Waiting on you");
        b.kickoff = "no_reply".into();
        assert_eq!(line(&b, &[Summary { failed: true, ..home("done", 0) }], &[], 0).word, "Failed");
        b.first_run = false;
        assert_eq!(line(&b, &[home("working", 0)], &[], 0).word, "Working");
    }
}
