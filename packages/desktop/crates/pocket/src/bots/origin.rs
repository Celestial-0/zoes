//! Who a ticket or a session is for, over plain data: the bot that filed a ticket, and what a session's alerts say
//! about the ticket it runs or the bot whose chat it is.

use super::status::sessions_of;
use crate::status::Status;
use agents::bots::BotInfo;
use agents::tickets::Ticket;
use agents::{Agents, Summary};
use chrono::{Local, NaiveDateTime};
use std::collections::HashSet;
use ui::Face;

/// The bot that filed a ticket, as the Board and the ticket page name it.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Filer {
    pub(crate) name: String,
    pub(crate) face: Face,
    pub(crate) deleted: bool,
}

impl Filer {
    /// `t`'s filer: the listed bot, else the name the ticket kept of a bot since deleted. `None` for the owner's own.
    pub(crate) fn of(t: &Ticket, bots: &[BotInfo]) -> Option<Self> {
        if t.filed_by.is_empty() {
            return None;
        }
        Some(match bots.iter().find(|b| b.id == t.filed_by) {
            Some(bot) => Filer { name: bot.name.clone(), face: Face::decode(&bot.avatar), deleted: false },
            None => Filer { name: t.filed_by_name.clone(), face: Face::default(), deleted: true },
        })
    }

    /// The name as a line reads it; a deleted bot's carries that.
    pub(crate) fn label(&self) -> String {
        match (self.name.is_empty(), self.deleted) {
            (true, _) => "A bot (deleted)".into(),
            (false, true) => format!("{} (deleted)", self.name),
            (false, false) => self.name.clone(),
        }
    }
}

/// `at` (ms) as a bot's run is dated: "Dec 1 9:00".
pub(crate) fn run_stamp(at: i64) -> Option<String> {
    let date = chrono::DateTime::from_timestamp_millis(at).filter(|_| at > 0)?;
    Some(stamp(date.with_timezone(&Local).naive_local()))
}

fn stamp(date: NaiveDateTime) -> String {
    date.format("%b %-d %-H:%M").to_string()
}

/// A ticket page's "Filed by CI Watch · run Dec 1 9:00".
pub(crate) fn filed_line(t: &Ticket, filer: &Filer) -> String {
    match run_stamp(t.filed_run_at) {
        Some(run) => format!("Filed by {} · run {run}", filer.label()),
        None => format!("Filed by {}", filer.label()),
    }
}

/// A ticket as a line names it: "#42 Fix flaky login test", then who filed it when a bot did.
pub(crate) fn ticket_line(t: &Ticket, filer: Option<&Filer>) -> String {
    let head = if t.number > 0 { format!("#{} {}", t.number, t.title) } else { t.title.clone() };
    match filer {
        Some(f) => format!("{head} · filed by {}", f.label()),
        None => head,
    }
}

/// The ticket that runs in `tree`'s worktree, as its row's hover card names it.
pub(crate) fn tree_ticket_line(agents: &Agents, tree: &str) -> Option<String> {
    let t = agents.board.tickets.iter().find(|t| !t.worktree.is_empty() && t.worktree == tree)?;
    Some(ticket_line(t, Filer::of(t, &agents.bots.bots).as_ref()))
}

/// What a session is for.
#[derive(Debug, PartialEq)]
pub(crate) enum Origin<'a> {
    Plain,
    Ticket { ticket: &'a Ticket, filer: Option<Filer> },
    Bot(&'a BotInfo),
}

/// The ticket `a` runs, else the bot whose chat or run it belongs to.
pub(crate) fn origin<'a>(a: &Summary, agents: &'a Agents) -> Origin<'a> {
    if let Some(ticket) = agents.board.tickets.iter().find(|t| !t.agent_id.is_empty() && t.agent_id == a.id) {
        return Origin::Ticket { ticket, filer: Filer::of(ticket, &agents.bots.bots) };
    }
    match agents.bots.bots.iter().find(|b| sessions_of(b, &agents.list).iter().any(|s| s.id == a.id)) {
        Some(bot) => Origin::Bot(bot),
        None => Origin::Plain,
    }
}

/// Sessions whose Done never alerts: the Board and a bot's Activity carry what a ticket or a run finished.
pub(crate) fn quiet_done(agents: &Agents) -> HashSet<String> {
    let tickets = agents.board.tickets.iter().filter(|t| !t.agent_id.is_empty()).map(|t| t.agent_id.clone());
    let bots = agents.bots.bots.iter().flat_map(|b| sessions_of(b, &agents.list)).map(|s| s.id.clone());
    // A deleted bot's runs keep their bot tag, so their Done stays quiet after it leaves the roster.
    let tagged = agents.list.iter().filter(|s| s.bot.is_some()).map(|s| s.id.clone());
    tickets.chain(bots).chain(tagged).collect()
}

/// The first line of a banner: a bot says what it did, a ticket is named with the bot that filed it.
pub(crate) fn alert_title(origin: &Origin, status: Status, plain: String) -> String {
    match (origin, status) {
        (Origin::Bot(bot), Status::NeedsYou) => format!("{} asks", bot.name),
        (Origin::Bot(bot), Status::Failed) => format!("{} failed", bot.name),
        (Origin::Ticket { ticket, filer }, _) => ticket_line_via(ticket, filer.as_ref()),
        _ => plain,
    }
}

/// "#42 Fix flaky login test · via CI Watch".
pub(crate) fn ticket_line_via(t: &Ticket, filer: Option<&Filer>) -> String {
    let head = ticket_line(t, None);
    match filer {
        Some(f) => format!("{head} · via {}", f.label()),
        None => head,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agents::bots::Roster;
    use agents::tickets::{Board, State};
    use chrono::NaiveDate;
    use std::sync::Arc;

    fn ci() -> BotInfo {
        BotInfo { id: "bot_ci".into(), name: "CI Watch".into(), avatar: "face:wink:sage".into(), terminal_id: "t-home".into(), ..Default::default() }
    }

    fn ticket(number: u64, by: &str) -> Ticket {
        Ticket {
            id: format!("tk{number}"),
            title: "Fix flaky login test".into(),
            prompt: String::new(),
            provider: "claude".into(),
            folder: "/repo".into(),
            base: String::new(),
            state: State::Live,
            order: 0,
            status: Default::default(),
            why: String::new(),
            agent_id: format!("a{number}"),
            terminal_id: String::new(),
            worktree: format!("/wt/{number}"),
            created_at: 0,
            changed_at: 0,
            closed_at: 0,
            closed_why: Default::default(),
            number,
            priority: 0,
            labels: Vec::new(),
            picked: String::new(),
            filed_by: by.into(),
            filed_by_name: if by.is_empty() { String::new() } else { "CI Watch".into() },
            filed_run_at: 0,
        }
    }

    fn agents(tickets: Vec<Ticket>, bots: Vec<BotInfo>, list: Vec<Summary>) -> Agents {
        Agents { board: Arc::new(Board { tickets, ..Default::default() }), bots: Arc::new(Roster { bots, ..Default::default() }), list, ..Default::default() }
    }

    fn session(id: &str, terminal: &str) -> Summary {
        Summary { id: id.into(), terminal_id: terminal.into(), status: "done".into(), attached: true, ..Default::default() }
    }

    #[test]
    fn a_ticket_the_owner_filed_has_no_filer_and_a_bots_shows_its_live_name_and_face() {
        let bots = [ci()];
        assert_eq!(Filer::of(&ticket(1, ""), &bots), None);
        let filer = Filer::of(&ticket(2, "bot_ci"), &bots).unwrap();
        assert_eq!((filer.name.as_str(), filer.face, filer.deleted), ("CI Watch", Face::decode("face:wink:sage"), false));
    }

    #[test]
    fn a_deleted_bots_ticket_keeps_the_name_it_was_filed_under() {
        let filer = Filer::of(&ticket(2, "bot_gone"), &[ci()]).unwrap();
        assert!(filer.deleted);
        assert_eq!(filer.label(), "CI Watch (deleted)");
        assert_eq!(Filer { name: String::new(), face: Face::default(), deleted: true }.label(), "A bot (deleted)");
    }

    #[test]
    fn a_runs_stamp_reads_month_day_and_time_without_padding() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap().and_hms_opt(9, 0, 0).unwrap();
        assert_eq!(stamp(date), "Dec 1 9:00");
        assert_eq!(run_stamp(0), None);
    }

    #[test]
    fn the_ticket_page_says_who_filed_it_and_from_which_run_when_it_knows() {
        let filer = Filer { name: "CI Watch".into(), face: Face::default(), deleted: false };
        assert_eq!(filed_line(&ticket(42, "bot_ci"), &filer), "Filed by CI Watch");
        let run = Ticket { filed_run_at: 1_795_000_000_000, ..ticket(42, "bot_ci") };
        assert!(filed_line(&run, &filer).starts_with("Filed by CI Watch · run "));
    }

    #[test]
    fn a_worktree_rows_tip_names_its_ticket_and_the_bot_that_filed_it() {
        let a = agents(vec![ticket(42, "bot_ci"), ticket(7, "")], vec![ci()], Vec::new());
        assert_eq!(tree_ticket_line(&a, "/wt/42").as_deref(), Some("#42 Fix flaky login test · filed by CI Watch"));
        assert_eq!(tree_ticket_line(&a, "/wt/7").as_deref(), Some("#7 Fix flaky login test"));
        assert_eq!(tree_ticket_line(&a, "/elsewhere"), None);
    }

    #[test]
    fn a_ticket_session_is_the_tickets_and_a_bots_chat_the_bots() {
        let a = agents(vec![ticket(42, "bot_ci")], vec![ci()], vec![session("a42", "t-a42"), session("home", "t-home"), session("mine", "t-mine")]);
        let of = |id: &str| origin(&session(id, ""), &a);
        assert!(matches!(of("a42"), Origin::Ticket { ticket, filer: Some(_) } if ticket.number == 42));
        assert!(matches!(of("home"), Origin::Bot(bot) if bot.id == "bot_ci"));
        assert_eq!(of("mine"), Origin::Plain);
    }

    #[test]
    fn done_never_alerts_for_a_ticket_session_or_a_bots_chat() {
        let a = agents(vec![ticket(42, "bot_ci")], vec![ci()], vec![session("a42", "t-a42"), session("home", "t-home"), session("mine", "t-mine")]);
        let quiet = quiet_done(&a);
        assert!(quiet.contains("a42") && quiet.contains("home") && !quiet.contains("mine"));
    }

    #[test]
    fn a_deleted_bots_run_stays_quiet() {
        let mut run = session("run", "t-run");
        run.bot = Some(agents::Bot { bot_id: "bot_gone".into(), ..Default::default() });
        let a = agents(Vec::new(), Vec::new(), vec![run, session("mine", "t-mine")]);
        let quiet = quiet_done(&a);
        assert!(quiet.contains("run") && !quiet.contains("mine"));
    }

    #[test]
    fn a_banner_names_the_bot_that_asks_or_failed_and_the_ticket_with_the_bot_that_filed_it() {
        let bot = ci();
        let (ask, fail) = (alert_title(&Origin::Bot(&bot), Status::NeedsYou, "x".into()), alert_title(&Origin::Bot(&bot), Status::Failed, "x".into()));
        assert_eq!((ask.as_str(), fail.as_str()), ("CI Watch asks", "CI Watch failed"));
        let t = ticket(42, "bot_ci");
        let filer = Filer::of(&t, &[ci()]);
        assert_eq!(alert_title(&Origin::Ticket { ticket: &t, filer }, Status::NeedsYou, "x".into()), "#42 Fix flaky login test · via CI Watch");
        assert_eq!(alert_title(&Origin::Ticket { ticket: &t, filer: None }, Status::Failed, "x".into()), "#42 Fix flaky login test");
        assert_eq!(alert_title(&Origin::Plain, Status::Failed, "Claude".into()), "Claude");
    }
}
