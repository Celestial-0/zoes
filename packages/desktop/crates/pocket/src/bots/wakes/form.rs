//! The wake editor's choices over plain data: its kind tab, a schedule's days, and the ticket changes.

use crate::automations::logic::WEEK;
use agents::automations::{Automation, Schedule};
use agents::bots::{BotInfo, BotPatch, BotWake};

const WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];
const DEFAULT_HOURS: u32 = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    Schedule,
    Webhook,
    Bot,
    Ticket,
}

impl Kind {
    pub(crate) const ALL: [(Kind, &'static str); 4] = [(Kind::Schedule, "Schedule"), (Kind::Webhook, "Webhook"), (Kind::Bot, "Bot"), (Kind::Ticket, "Ticket")];

    pub(crate) fn of(a: &Automation) -> Self {
        if a.schedule == Schedule::Webhook { Kind::Webhook } else { Kind::Schedule }
    }
}

/// The editor's choices, apart from the time field.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Form {
    pub(crate) kind: Kind,
    /// Opened on a wake that exists: its own kind is the only tab.
    pub(crate) edit: bool,
    pub(crate) days: Vec<u8>,
    /// An interval wake's minutes, shown as they are: the editor sets only days and a time.
    pub(crate) every: Option<u32>,
    pub(crate) quiet: Vec<String>,
    /// A schedule's IANA time zone; empty is this Mac's.
    pub(crate) zone: String,
    /// "home" or "new": where the wake's results go. The ticket wake's always go to the home chat.
    pub(crate) results_to: String,
    /// Whether a run that found nothing stays out of the chat.
    pub(crate) only_found: bool,
    /// A hand-off rule's sender, as a bot id; empty until picked.
    pub(crate) from: String,
    /// A hand-off rule's wait for an answer, in hours.
    pub(crate) hours: u32,
    /// What the About field opens with: the rule's own, else nothing.
    pub(crate) about: String,
}

impl Form {
    /// On the automation `editing`, on the ticket wake, on the hand-off `rule`, or on a new schedule on weekdays.
    pub(crate) fn new(bot: &BotInfo, editing: Option<&Automation>, ticket: bool, rule: Option<&BotWake>) -> Self {
        let kind = match editing {
            _ if ticket => Kind::Ticket,
            _ if rule.is_some() => Kind::Bot,
            Some(a) => Kind::of(a),
            None => Kind::Schedule,
        };
        let (days, every) = match editing.map(|a| &a.schedule) {
            Some(Schedule::Days { days, .. }) => (days.clone(), None),
            Some(Schedule::Interval { every_min }) => (Vec::new(), Some(*every_min)),
            _ => (WEEKDAYS.to_vec(), None),
        };
        let zone = editing.map(|a| a.time_zone.clone()).unwrap_or_default();
        let (results_to, only_found) = match editing {
            _ if ticket => ("home", bot.ticket_only_found),
            Some(a) => (if a.results_to == "home" { "home" } else { "new" }, a.only_when_found),
            None => ("home", false),
        };
        let (from, hours, about) = rule.map_or((String::new(), DEFAULT_HOURS, String::new()), |w| (w.from.clone(), w.answer_within_hours, w.about.clone()));
        Self {
            kind,
            edit: ticket || editing.is_some() || rule.is_some(),
            days,
            every,
            quiet: bot.ticket_quiet.clone(),
            zone,
            results_to: results_to.into(),
            only_found,
            from,
            hours,
            about,
        }
    }

    pub(crate) fn may_pick(&self, kind: Kind) -> bool {
        !self.edit || kind == self.kind
    }

    pub(crate) fn toggle_day(&mut self, day: u8) {
        match self.days.iter().position(|d| *d == day) {
            Some(i) => _ = self.days.remove(i),
            None => self.days.push(day),
        }
    }

    pub(crate) fn home(&self) -> bool {
        self.results_to == "home"
    }

    pub(crate) fn wakes(&self, change: &str) -> bool {
        !self.quiet.iter().any(|q| q == change)
    }

    pub(crate) fn toggle_change(&mut self, change: &str) {
        match self.quiet.iter().position(|q| q == change) {
            Some(i) => _ = self.quiet.remove(i),
            None => self.quiet.push(change.to_string()),
        }
    }

    /// The schedule to save: the days on the week's order, or an interval wake's own interval, which the editor never changes.
    pub(crate) fn schedule(&self, time: &str) -> Option<Schedule> {
        if let Some(every_min) = self.every {
            return Some(Schedule::Interval { every_min });
        }
        let days = WEEK.into_iter().filter(|d| self.days.contains(d)).collect();
        Some(Schedule::Days { days, time: time.trim().to_string() })
    }

    /// The bot's update for the ticket changes and for whether a quiet run is kept out; none while both are as it has them.
    pub(crate) fn ticket_patch(&self, bot: &BotInfo) -> Option<BotPatch> {
        let same = self.quiet.len() == bot.ticket_quiet.len() && self.quiet.iter().all(|q| bot.ticket_quiet.contains(q));
        let patch = BotPatch {
            ticket_quiet: (!same).then(|| self.quiet.clone()),
            ticket_only_found: (self.only_found != bot.ticket_only_found).then_some(self.only_found),
            ..Default::default()
        };
        (patch != BotPatch::default()).then_some(patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot() -> BotInfo {
        BotInfo { id: "bot_ci".into(), name: "CI Watch".into(), project: "/app".into(), ticket_quiet: vec!["closed".into()], ..Default::default() }
    }

    fn wake(schedule: &str) -> Automation {
        let json = format!(r#"{{"id": "au1", "name": "n", "prompt": "p", "provider": "claude", "folder": "/app", "schedule": {schedule}, "enabled": true}}"#);
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn a_new_wake_starts_on_weekdays_and_an_edit_on_its_own_days() {
        assert_eq!(Form::new(&bot(), None, false, None).days, WEEKDAYS);
        let fridays = wake(r#"{"kind": "days", "days": [5], "time": "17:00"}"#);
        assert_eq!(Form::new(&bot(), Some(&fridays), false, None).days, [5]);
    }

    #[test]
    fn a_new_wake_reports_to_the_home_chat_and_an_edit_to_where_it_did() {
        let new = Form::new(&bot(), None, false, None);
        assert_eq!((new.results_to.as_str(), new.only_found), ("home", false));
        let mut quiet = wake(r#"{"kind": "webhook"}"#);
        quiet.only_when_found = true;
        let f = Form::new(&bot(), Some(&quiet), false, None);
        assert_eq!((f.results_to.as_str(), f.only_found, f.home()), ("new", true, false));
        quiet.results_to = "home".into();
        assert!(Form::new(&bot(), Some(&quiet), false, None).home());
    }

    #[test]
    fn the_ticket_wake_updates_the_bot_only_for_what_differs_from_it() {
        let found = BotInfo { ticket_only_found: true, ..bot() };
        let mut f = Form::new(&found, None, true, None);
        assert_eq!((f.results_to.as_str(), f.only_found, f.ticket_patch(&found)), ("home", true, None));
        f.only_found = false;
        assert_eq!(f.ticket_patch(&found), Some(BotPatch { ticket_only_found: Some(false), ..Default::default() }));
        f.toggle_change("failed");
        assert_eq!(
            f.ticket_patch(&found),
            Some(BotPatch { ticket_quiet: Some(vec!["closed".into(), "failed".into()]), ticket_only_found: Some(false), ..Default::default() })
        );
    }

    #[test]
    fn a_new_wake_is_on_this_macs_clock_and_an_edit_keeps_its_zone() {
        assert_eq!(Form::new(&bot(), None, false, None).zone, "");
        let mut vietnam = wake(r#"{"kind": "days", "days": [1], "time": "09:00"}"#);
        vietnam.time_zone = "Asia/Ho_Chi_Minh".into();
        assert_eq!(Form::new(&bot(), Some(&vietnam), false, None).zone, "Asia/Ho_Chi_Minh");
    }

    #[test]
    fn an_interval_wake_is_shown_as_it_is_and_saved_as_the_interval_it_is() {
        let f = Form::new(&bot(), Some(&wake(r#"{"kind": "interval", "everyMin": 60}"#)), false, None);
        assert_eq!((f.kind, f.every), (Kind::Schedule, Some(60)));
        assert_eq!(f.schedule("09:00"), Some(Schedule::Interval { every_min: 60 }));
    }

    #[test]
    fn an_edit_keeps_to_its_own_kind_and_a_new_wake_may_pick_any() {
        let hook = Form::new(&bot(), Some(&wake(r#"{"kind": "webhook"}"#)), false, None);
        assert!(hook.edit && hook.may_pick(Kind::Webhook) && !hook.may_pick(Kind::Schedule));
        let ticket = Form::new(&bot(), None, true, None);
        assert!(ticket.edit && ticket.may_pick(Kind::Ticket) && !ticket.may_pick(Kind::Schedule));
        let new = Form::new(&bot(), None, false, None);
        assert!(!new.edit && Kind::ALL.iter().all(|(k, _)| new.may_pick(*k)));
    }

    #[test]
    fn a_hand_off_rule_opens_on_the_bot_tab_with_its_sender_and_wait_and_a_new_one_waits_a_day() {
        let rule = BotWake { from: "bot_dep".into(), about: "tests".into(), answer_within_hours: 72, enabled: true };
        let f = Form::new(&bot(), None, false, Some(&rule));
        assert_eq!((f.kind, f.edit, f.from.as_str(), f.hours, f.about.as_str()), (Kind::Bot, true, "bot_dep", 72, "tests"));
        assert!(f.may_pick(Kind::Bot) && !f.may_pick(Kind::Webhook));
        let new = Form::new(&bot(), None, false, None);
        assert_eq!((new.from.as_str(), new.hours), ("", 24));
    }

    #[test]
    fn days_are_saved_monday_first_whatever_order_they_were_picked_in() {
        let mut f = Form { days: vec![], ..Default::default() };
        [0, 3, 1].into_iter().for_each(|d| f.toggle_day(d));
        f.toggle_day(3);
        assert_eq!(f.schedule(" 08:30 "), Some(Schedule::Days { days: vec![1, 0], time: "08:30".into() }));
    }

    #[test]
    fn ticket_checkboxes_update_the_bot_only_once_they_differ_from_it() {
        let mut f = Form::new(&bot(), None, true, None);
        assert!(!f.wakes("closed") && f.wakes("merged"));
        assert_eq!(f.ticket_patch(&bot()), None);
        f.toggle_change("closed");
        f.toggle_change("failed");
        assert_eq!(f.ticket_patch(&bot()), Some(BotPatch { ticket_quiet: Some(vec!["failed".into()]), ..Default::default() }));
    }
}
