//! What the Wakes view and editor show and send, over plain data: a wake's title and lines, the ticket wake's
//! switch, and the automation a schedule saves as.

use super::form::Form;
use crate::automations::glyph;
use crate::automations::logic::{stamp, when_label};
use crate::bots::soul::settings::TICKET_WAKES;
use agents::automations::{Automation, AutomationDraft, Run, Schedule};
use agents::bots::{BotInfo, BotPatch, BotWake};
use chrono::TimeZone;
use std::fmt::Display;

pub(crate) fn title(s: &Schedule) -> String {
    match s {
        Schedule::Webhook => "When its webhook is called".into(),
        s => when_label(s),
    }
}

/// The zones the editor offers beside this Mac's own: IANA id, name, and the label with its offset where the zone has
/// no daylight saving to change it.
pub(crate) const ZONES: [(&str, &str, &str); 11] = [
    ("UTC", "UTC", "UTC"),
    ("Asia/Ho_Chi_Minh", "Vietnam", "Vietnam (UTC+7)"),
    ("Asia/Singapore", "Singapore", "Singapore (UTC+8)"),
    ("Asia/Tokyo", "Japan", "Japan (UTC+9)"),
    ("Asia/Kolkata", "India", "India (UTC+5:30)"),
    ("Australia/Sydney", "Sydney", "Sydney"),
    ("Europe/London", "London", "London"),
    ("Europe/Berlin", "Berlin", "Berlin"),
    ("America/New_York", "New York", "New York"),
    ("America/Chicago", "Chicago", "Chicago"),
    ("America/Los_Angeles", "Los Angeles", "Los Angeles"),
];

/// "Vietnam" for a zone the editor offers; any other IANA id by its city.
pub(crate) fn zone_name(id: &str) -> String {
    match ZONES.iter().find(|(z, ..)| *z == id) {
        Some((_, name, _)) => name.to_string(),
        None => id.rsplit('/').next().unwrap_or(id).replace('_', " "),
    }
}

/// What the zone field shows: "Vietnam (UTC+7)", or "This Mac" for a wake on pocketd's own clock.
pub(crate) fn zone_label(id: &str) -> String {
    match ZONES.iter().find(|(z, ..)| *z == id) {
        _ if id.is_empty() => "This Mac".into(),
        Some((_, _, label)) => label.to_string(),
        None => zone_name(id),
    }
}

/// Where a wake's results go, in a row's words.
pub(crate) fn results_line(home: bool, only_found: bool) -> &'static str {
    match (home, only_found) {
        (true, false) => "results to the home chat",
        (true, true) => "results to the home chat only when something is found",
        (false, false) => "results in a new chat each time",
        (false, true) => "results only when something is found",
    }
}

/// "Schedule · Vietnam time · results to the home chat"; a wake on pocketd's own clock leaves out the zone.
pub(crate) fn meta(a: &Automation) -> String {
    let kind = if a.schedule == Schedule::Webhook { "Webhook" } else { "Schedule" };
    let results = results_line(a.results_to == "home", a.only_when_found);
    match a.time_zone.as_str() {
        "" => format!("{kind} · {results}"),
        zone => format!("{kind} · {} time · {results}", zone_name(zone)),
    }
}

/// The ticket wake's line: its results always go to the home chat.
pub(crate) fn ticket_meta(only_found: bool) -> String {
    format!("Ticket · {}", results_line(true, only_found))
}

/// "today 09:00" from `stamp`'s "Today 09:00"; a weekday or date keeps its capital.
fn in_line<Tz: TimeZone>(ms: i64, now: i64, tz: &Tz) -> String
where
    Tz::Offset: Display,
{
    let s = stamp(ms, now, tz);
    match ["Today", "Yesterday", "Tomorrow"].iter().any(|d| s.starts_with(d)) {
        true => s[..1].to_lowercase() + &s[1..],
        false => s,
    }
}

/// "Next run tomorrow 09:00"; in a zone of its own the clock is this Mac's, so the line says so.
pub(crate) fn next_run_line<Tz: TimeZone>(at: i64, now: i64, tz: &Tz, zoned: bool) -> String
where
    Tz::Offset: Display,
{
    let line = format!("Next run {}", in_line(at, now, tz));
    if zoned { format!("{line} on this Mac's clock.") } else { format!("{line}.") }
}

/// "Done today 09:00 · next tomorrow 09:00", or "Not woken yet" before its first run.
pub(crate) fn status_line<Tz: TimeZone>(a: &Automation, last: Option<&Run>, now: i64, tz: &Tz) -> String
where
    Tz::Offset: Display,
{
    let ran = match last {
        Some(r) => format!("{} {}", if r.quiet { "Quiet" } else { glyph::label(r.status) }, in_line(r.started_at, now, tz)).trim().to_string(),
        None => "Not woken yet".into(),
    };
    match a.enabled && a.next_run_at > 0 {
        true => format!("{ran} · next {}", in_line(a.next_run_at, now, tz)),
        false => ran,
    }
}

fn or_list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// Names the changes that wake the bot; with none, the ones its switch turns back on.
pub(crate) fn ticket_title(quiet: &[String]) -> String {
    let short = |label: &'static str| label.split(' ').next().unwrap_or(label);
    let waking: Vec<&str> = TICKET_WAKES.iter().filter(|(w, _)| !quiet.iter().any(|q| q == w)).map(|(_, l)| short(l)).collect();
    let named = if waking.is_empty() { TICKET_WAKES.map(|(_, l)| short(l)).to_vec() } else { waking };
    format!("When a ticket I filed is {}", or_list(&named))
}

pub(crate) fn ticket_on(quiet: &[String]) -> bool {
    TICKET_WAKES.iter().any(|(w, _)| !quiet.iter().any(|q| q == w))
}

/// The `ticketQuiet` the switch sends: on, every change wakes the bot; off, none does.
pub(crate) fn ticket_switch(on: bool) -> Vec<String> {
    if on { Vec::new() } else { TICKET_WAKES.map(|(w, _)| w.to_string()).to_vec() }
}

/// The automation as `automation.save` takes it back, kept as it is.
pub(crate) fn draft_of(a: &Automation) -> AutomationDraft {
    AutomationDraft {
        id: Some(a.id.clone()),
        name: a.name.clone(),
        prompt: a.prompt.clone(),
        provider: a.provider.clone(),
        folder: a.folder.clone(),
        schedule: a.schedule.clone(),
        enabled: a.enabled,
        access: a.access.clone(),
        new_worktree: a.new_worktree,
        base: a.base.clone(),
        model: a.model.clone(),
        effort: a.effort.clone(),
        bot_id: String::new(),
        time_zone: a.time_zone.clone(),
        results_to: a.results_to.clone(),
        only_when_found: a.only_when_found,
    }
}

/// Off, so the owner turns the copy on deliberately. A webhook's copy gets an address of its own.
pub(crate) fn duplicate(a: &Automation) -> AutomationDraft {
    AutomationDraft { id: None, bot_id: a.bot_id.clone(), enabled: false, ..draft_of(a) }
}

/// The bots whose hand-offs `bot` may take a rule for: all but itself and the ones it has a rule for. Editing `rule`,
/// only its own sender, whose name is as `all` has it.
pub(crate) fn senders(bot: &BotInfo, all: &[BotInfo], rule: Option<&BotWake>) -> Vec<(String, String)> {
    all.iter()
        .filter(|b| match rule {
            Some(w) => b.id == w.from,
            None => b.id != bot.id && !bot.bot_wakes.iter().any(|w| w.from == b.id),
        })
        .map(|b| (b.id.clone(), b.name.clone()))
        .collect()
}

/// The answer times the editor offers, in hours.
pub(crate) const ANSWER_HOURS: [u32; 6] = [1, 4, 12, 24, 72, 168];

/// "1 hour", "24 hours", "3 days".
pub(crate) fn hours_label(hours: u32) -> String {
    match hours {
        1 => "1 hour".into(),
        h if h >= 48 && h % 24 == 0 => format!("{} days", h / 24),
        h => format!("{h} hours"),
    }
}

/// A hand-off rule's row: "When Dep Review hands off".
pub(crate) fn rule_title(from: &str) -> String {
    format!("When {from} hands off")
}

/// "Bot · a test that fails after a bump · answer within 24 hours".
pub(crate) fn rule_meta(w: &BotWake) -> String {
    format!("Bot · {} · answer within {}", w.about.trim(), hours_label(w.answer_within_hours))
}

/// The update that saves a rule for hand-offs from `from`: a new one, or the one for that bot as it now reads.
pub(crate) fn rule_patch(bot: &BotInfo, from: &str, about: &str, hours: u32) -> Result<BotPatch, String> {
    let about = about.trim();
    if from.is_empty() {
        return Err("Pick the bot that hands off".into());
    }
    if about.is_empty() {
        return Err("Say what it hands off".into());
    }
    let mut rules = bot.bot_wakes.clone();
    let rule = BotWake { from: from.into(), about: about.into(), answer_within_hours: hours, enabled: true };
    match rules.iter_mut().find(|w| w.from == from) {
        Some(w) => *w = BotWake { enabled: w.enabled, ..rule },
        None => rules.push(rule),
    }
    Ok(BotPatch { bot_wakes: Some(rules), ..Default::default() })
}

/// The update that turns the rule for `from` on or off.
pub(crate) fn rule_switch(bot: &BotInfo, from: &str) -> BotPatch {
    let rules = bot.bot_wakes.iter().cloned().map(|w| if w.from == from { BotWake { enabled: !w.enabled, ..w } } else { w }).collect();
    BotPatch { bot_wakes: Some(rules), ..Default::default() }
}

/// The update that drops the rule for `from`.
pub(crate) fn rule_delete(bot: &BotInfo, from: &str) -> BotPatch {
    BotPatch { bot_wakes: Some(bot.bot_wakes.iter().filter(|w| w.from != from).cloned().collect()), ..Default::default() }
}

/// What a schedule or a webhook saves: a new wake of `bot`, or `editing` on the new schedule. A wake still named for its
/// old schedule takes the new one's name. Only days have a clock, so only days have a zone.
pub(crate) fn schedule_draft(bot: &BotInfo, editing: Option<&Automation>, schedule: Schedule, form: &Form) -> Result<AutomationDraft, String> {
    if editing.is_none() && bot.project.is_empty() {
        return Err(format!("{} has no project, so a schedule has nowhere to run.", bot.name));
    }
    let name = title(&schedule);
    let zone = if matches!(schedule, Schedule::Days { .. }) { form.zone.clone() } else { String::new() };
    let draft = match editing {
        Some(a) => {
            let name = if a.name == title(&a.schedule) { name } else { a.name.clone() };
            AutomationDraft { name, schedule, time_zone: zone, results_to: form.results_to.clone(), only_when_found: form.only_found, ..draft_of(a) }
        }
        None => AutomationDraft {
            id: None,
            prompt: match schedule {
                Schedule::Webhook => "A webhook woke you. Do your job as your soul says.",
                _ => "You woke on your schedule. Do your job as your soul says.",
            }
            .into(),
            name,
            provider: bot.harness().into(),
            folder: bot.project.clone(),
            schedule,
            enabled: true,
            access: String::new(),
            new_worktree: false,
            base: String::new(),
            model: String::new(),
            effort: String::new(),
            bot_id: bot.id.clone(),
            time_zone: zone,
            results_to: form.results_to.clone(),
            only_when_found: form.only_found,
        },
    };
    draft.problem().map_or(Ok(draft), |p| Err(p.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, TimeZone};

    fn tz() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn at(d: u32, h: u32) -> i64 {
        tz().with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap().timestamp_millis()
    }

    fn weekdays() -> Schedule {
        Schedule::Days { days: vec![1, 2, 3, 4, 5], time: "09:00".into() }
    }

    fn wake(schedule: Schedule) -> Automation {
        serde_json::from_value(serde_json::json!({"id": "au1", "name": title(&schedule), "prompt": "Do your job.", "provider": "claude", "folder": "/app", "schedule": schedule, "enabled": true, "botId": "bot_ci"})).unwrap()
    }

    fn in_zone(zone: &str) -> Form {
        Form { zone: zone.into(), ..Default::default() }
    }

    fn run(status: &str, started_at: i64) -> Run {
        serde_json::from_value(serde_json::json!({"id": "r1", "automationId": "au1", "status": status, "trigger": "schedule", "startedAt": started_at}))
            .unwrap()
    }

    fn bot() -> BotInfo {
        BotInfo { id: "bot_ci".into(), name: "CI Watch".into(), project: "/app".into(), ..Default::default() }
    }

    #[test]
    fn a_wake_is_titled_by_its_schedule_and_a_webhook_by_its_call() {
        assert_eq!(title(&weekdays()), "Weekdays at 09:00");
        assert_eq!(title(&Schedule::Interval { every_min: 30 }), "Every 30 minutes");
        assert_eq!(title(&Schedule::Webhook), "When its webhook is called");
        assert_eq!(meta(&wake(Schedule::Webhook)), "Webhook · results in a new chat each time");
    }

    #[test]
    fn a_rows_line_says_where_the_results_go_in_each_of_the_four_ways() {
        let to = |results_to: &str, only_when_found| Automation { results_to: results_to.into(), only_when_found, ..wake(weekdays()) };
        assert_eq!(meta(&to("home", false)), "Schedule · results to the home chat");
        assert_eq!(meta(&to("new", false)), "Schedule · results in a new chat each time");
        assert_eq!(meta(&to("", false)), "Schedule · results in a new chat each time");
        assert_eq!(meta(&to("new", true)), "Schedule · results only when something is found");
        let hook = Automation { only_when_found: true, ..wake(Schedule::Webhook) };
        assert_eq!(meta(&hook), "Webhook · results only when something is found");
        assert_eq!(ticket_meta(true), "Ticket · results to the home chat only when something is found");
        assert_eq!(ticket_meta(false), "Ticket · results to the home chat");
    }

    #[test]
    fn a_schedule_saves_where_its_results_go_and_a_duplicate_and_an_unrelated_edit_keep_it() {
        let form = Form { results_to: "home".into(), only_found: true, ..Default::default() };
        let d = schedule_draft(&bot(), None, weekdays(), &form).unwrap();
        assert_eq!((d.results_to.as_str(), d.only_when_found), ("home", true));
        let kept = Automation { results_to: "home".into(), only_when_found: true, ..wake(weekdays()) };
        let copy = duplicate(&kept);
        assert_eq!((copy.results_to.as_str(), copy.only_when_found), ("home", true));
        let moved = schedule_draft(&bot(), Some(&kept), weekdays(), &Form { results_to: "new".into(), ..Default::default() }).unwrap();
        assert_eq!((moved.results_to.as_str(), moved.only_when_found), ("new", false));
    }

    #[test]
    fn a_wake_in_a_time_zone_names_it_in_its_line_and_one_on_pocketds_clock_does_not() {
        let vietnam = Automation { time_zone: "Asia/Ho_Chi_Minh".into(), ..wake(weekdays()) };
        assert_eq!(meta(&vietnam), "Schedule · Vietnam time · results in a new chat each time");
        let other = Automation { time_zone: "America/Argentina/Buenos_Aires".into(), ..wake(weekdays()) };
        assert_eq!(meta(&other), "Schedule · Buenos Aires time · results in a new chat each time");
        assert_eq!(meta(&wake(weekdays())), "Schedule · results in a new chat each time");
        assert_eq!((zone_label("Asia/Ho_Chi_Minh"), zone_label(""), zone_label("Europe/Paris")), ("Vietnam (UTC+7)".into(), "This Mac".into(), "Paris".into()));
    }

    #[test]
    fn the_next_run_is_told_on_this_macs_clock() {
        assert_eq!(next_run_line(at(3, 9), at(2, 12), &tz(), false), "Next run tomorrow 09:00.");
        assert_eq!(next_run_line(at(3, 2), at(2, 12), &tz(), true), "Next run tomorrow 02:00 on this Mac's clock.");
    }

    #[test]
    fn a_schedule_saves_in_the_zone_picked_and_an_edit_can_change_it() {
        let d = schedule_draft(&bot(), None, weekdays(), &in_zone("Asia/Ho_Chi_Minh")).unwrap();
        assert_eq!(d.time_zone, "Asia/Ho_Chi_Minh");
        let kept = Automation { time_zone: "Asia/Tokyo".into(), ..wake(weekdays()) };
        assert_eq!(schedule_draft(&bot(), Some(&kept), weekdays(), &in_zone("Asia/Tokyo")).unwrap().time_zone, "Asia/Tokyo");
        assert_eq!(schedule_draft(&bot(), Some(&kept), weekdays(), &Form::default()).unwrap().time_zone, "");
        assert_eq!(duplicate(&kept).time_zone, "Asia/Tokyo");
    }

    #[test]
    fn the_status_line_says_how_the_last_run_went_and_when_the_next_one_is() {
        let now = at(2, 12);
        let mut a = wake(weekdays());
        a.next_run_at = at(3, 9);
        assert_eq!(status_line(&a, Some(&run("succeeded", at(2, 9))), now, &tz()), "Done today 09:00 · next tomorrow 09:00");
        assert_eq!(status_line(&a, None, now, &tz()), "Not woken yet · next tomorrow 09:00");
        a.enabled = false;
        assert_eq!(status_line(&a, Some(&run("failed", at(1, 14))), now, &tz()), "Failed yesterday 14:00");
        let quiet = Run { quiet: true, ..run("succeeded", at(1, 14)) };
        assert_eq!(status_line(&a, Some(&quiet), now, &tz()), "Quiet yesterday 14:00");
    }

    #[test]
    fn the_ticket_wake_names_the_changes_that_wake_it() {
        assert_eq!(ticket_title(&[]), "When a ticket I filed is Merged, Failed or Closed");
        assert_eq!(ticket_title(&["closed".into()]), "When a ticket I filed is Merged or Failed");
        assert_eq!(ticket_title(&["merged".into(), "closed".into()]), "When a ticket I filed is Failed");
        assert_eq!(ticket_title(&ticket_switch(false)), "When a ticket I filed is Merged, Failed or Closed");
    }

    #[test]
    fn the_ticket_switch_is_on_while_any_change_wakes_and_turns_all_of_them_on_or_off() {
        assert!(ticket_on(&["closed".into()]));
        assert!(!ticket_on(&ticket_switch(false)));
        assert!(ticket_on(&ticket_switch(true)));
        assert_eq!(ticket_switch(false), ["merged", "failed", "closed"]);
    }

    #[test]
    fn a_new_schedule_is_a_claude_wake_of_the_bot_in_its_project_told_to_do_its_job() {
        let d = schedule_draft(&bot(), None, weekdays(), &Form::default()).unwrap();
        assert_eq!((d.id, d.bot_id.as_str(), d.folder.as_str(), d.provider.as_str()), (None, "bot_ci", "/app", "claude"));
        assert_eq!((d.name.as_str(), d.prompt.as_str()), ("Weekdays at 09:00", "You woke on your schedule. Do your job as your soul says."));
    }

    #[test]
    fn an_edited_schedule_keeps_its_wake_and_takes_the_new_name_unless_it_was_renamed() {
        let fridays = Schedule::Days { days: vec![5], time: "17:00".into() };
        let d = schedule_draft(&bot(), Some(&wake(weekdays())), fridays.clone(), &Form::default()).unwrap();
        assert_eq!((d.id.as_deref(), d.name.as_str(), d.prompt.as_str(), d.bot_id.as_str()), (Some("au1"), "Fridays at 17:00", "Do your job.", ""));
        let named = Automation { name: "Morning check".into(), ..wake(weekdays()) };
        assert_eq!(schedule_draft(&bot(), Some(&named), fridays, &Form::default()).unwrap().name, "Morning check");
    }

    #[test]
    fn a_schedule_needs_a_project_a_day_and_a_time() {
        let none = BotInfo { project: String::new(), ..bot() };
        assert_eq!(schedule_draft(&none, None, weekdays(), &Form::default()).unwrap_err(), "CI Watch has no project, so a schedule has nowhere to run.");
        let no_days = Schedule::Days { days: vec![], time: "09:00".into() };
        assert_eq!(schedule_draft(&bot(), None, no_days, &Form::default()).unwrap_err(), "Pick at least one day");
        let bad_time = Schedule::Days { days: vec![1], time: "9am".into() };
        assert_eq!(schedule_draft(&bot(), None, bad_time, &Form::default()).unwrap_err(), "Set a time as HH:MM");
    }

    #[test]
    fn a_wake_keeps_its_folder_when_its_bot_has_lost_its_project() {
        let lost = BotInfo { project: String::new(), ..bot() };
        let a = wake(weekdays());
        let d = schedule_draft(&lost, Some(&a), Schedule::Days { days: vec![5], time: "17:00".into() }, &Form::default()).unwrap();
        assert_eq!(d.folder, a.folder);
        assert!(schedule_draft(&lost, None, weekdays(), &Form::default()).is_err());
    }

    #[test]
    fn a_duplicate_is_a_new_wake_of_the_same_bot_turned_off() {
        let d = duplicate(&wake(weekdays()));
        assert_eq!((d.id, d.bot_id.as_str(), d.name.as_str(), d.enabled), (None, "bot_ci", "Weekdays at 09:00", false));
    }

    #[test]
    fn a_new_webhook_is_a_wake_of_the_bot_with_no_zone_and_a_prompt_that_says_a_webhook_woke_it() {
        let form = Form { zone: "Asia/Tokyo".into(), results_to: "home".into(), only_found: true, ..Default::default() };
        let d = schedule_draft(&bot(), None, Schedule::Webhook, &form).unwrap();
        assert_eq!((d.schedule, d.bot_id.as_str(), d.time_zone.as_str(), d.name.as_str()), (Schedule::Webhook, "bot_ci", "", "When its webhook is called"));
        assert_eq!((d.prompt.as_str(), d.results_to.as_str(), d.only_when_found), ("A webhook woke you. Do your job as your soul says.", "home", true));
        let kept = schedule_draft(&bot(), Some(&wake(Schedule::Webhook)), Schedule::Webhook, &Form::default()).unwrap();
        assert_eq!((kept.id.as_deref(), kept.prompt.as_str()), (Some("au1"), "Do your job."));
    }

    #[test]
    fn an_interval_wake_saves_its_results_and_never_a_zone() {
        let every = Schedule::Interval { every_min: 60 };
        let form = Form { zone: "Asia/Tokyo".into(), results_to: "home".into(), only_found: true, every: Some(60), ..Default::default() };
        let d = schedule_draft(&bot(), Some(&wake(every.clone())), form.schedule("09:00").unwrap(), &form).unwrap();
        assert_eq!((d.schedule, d.time_zone.as_str(), d.results_to.as_str(), d.only_when_found), (every, "", "home", true));
    }

    #[test]
    fn a_duplicate_of_a_webhook_is_a_new_one_turned_off() {
        let d = duplicate(&wake(Schedule::Webhook));
        assert_eq!((d.id, d.schedule, d.enabled), (None, Schedule::Webhook, false));
    }

    fn rule(from: &str, enabled: bool) -> BotWake {
        BotWake { from: from.into(), about: "a failing test".into(), answer_within_hours: 24, enabled }
    }

    #[test]
    fn a_hand_off_rule_reads_as_who_hands_off_what_and_how_soon_it_is_answered() {
        assert_eq!(rule_title("Dep Review"), "When Dep Review hands off");
        assert_eq!(rule_meta(&rule("bot_dep", true)), "Bot · a failing test · answer within 24 hours");
        assert_eq!(
            (hours_label(1), hours_label(12), hours_label(72), hours_label(168)),
            ("1 hour".into(), "12 hours".into(), "3 days".into(), "7 days".into())
        );
    }

    #[test]
    fn a_rule_needs_a_sender_and_an_about_and_saves_beside_the_ones_the_bot_has() {
        let has = BotInfo { bot_wakes: vec![rule("bot_dep", true)], ..bot() };
        assert_eq!(rule_patch(&has, "", "tests", 24).unwrap_err(), "Pick the bot that hands off");
        assert_eq!(rule_patch(&has, "bot_qa", "  ", 24).unwrap_err(), "Say what it hands off");
        let added = rule_patch(&has, "bot_qa", " docs ", 4).unwrap().bot_wakes.unwrap();
        assert_eq!(added.len(), 2);
        assert_eq!(added[1], BotWake { from: "bot_qa".into(), about: "docs".into(), answer_within_hours: 4, enabled: true });
    }

    #[test]
    fn editing_a_rule_keeps_its_switch_and_the_other_rules() {
        let has = BotInfo { bot_wakes: vec![rule("bot_dep", false), rule("bot_qa", true)], ..bot() };
        let edited = rule_patch(&has, "bot_dep", "slow builds", 72).unwrap().bot_wakes.unwrap();
        assert_eq!(edited[0], BotWake { from: "bot_dep".into(), about: "slow builds".into(), answer_within_hours: 72, enabled: false });
        assert_eq!(edited[1], has.bot_wakes[1]);
    }

    #[test]
    fn a_new_rule_may_take_hand_offs_from_any_other_bot_it_has_no_rule_for_and_an_edit_keeps_its_sender() {
        let named = |id: &str| BotInfo { id: id.into(), name: id.to_uppercase(), ..Default::default() };
        let all = [named("bot_ci"), named("bot_dep"), named("bot_qa")];
        let has = BotInfo { bot_wakes: vec![rule("bot_dep", true)], ..bot() };
        assert_eq!(senders(&bot(), &all, None), [("bot_dep".to_string(), "BOT_DEP".to_string()), ("bot_qa".to_string(), "BOT_QA".to_string())]);
        assert_eq!(senders(&has, &all, None), [("bot_qa".to_string(), "BOT_QA".to_string())]);
        assert_eq!(senders(&has, &all, Some(&has.bot_wakes[0])), [("bot_dep".to_string(), "BOT_DEP".to_string())]);
    }

    #[test]
    fn a_rules_switch_and_delete_change_only_that_rule() {
        let has = BotInfo { bot_wakes: vec![rule("bot_dep", true), rule("bot_qa", true)], ..bot() };
        let switched = rule_switch(&has, "bot_qa").bot_wakes.unwrap();
        assert_eq!((switched[0].enabled, switched[1].enabled), (true, false));
        assert_eq!(rule_delete(&has, "bot_dep").bot_wakes.unwrap(), [rule("bot_qa", true)]);
    }
}
