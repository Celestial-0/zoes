use crate::desktop::chrome::Screen;
use agents::automations::{Automation, Automations as Snapshot, Run, RunStatus, Schedule};
use chrono::{DateTime, Datelike, TimeZone, Timelike};
use std::fmt::Display;
use std::sync::Arc;

pub const DEFAULT_TIME: &str = "09:00";
pub const DEFAULT_EVERY: &str = "60";
pub const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const DAYS_PLURAL: [&str; 7] = ["Sundays", "Mondays", "Tuesdays", "Wednesdays", "Thursdays", "Fridays", "Saturdays"];
/// Days as the schedule numbers them (0 = Sunday), in the order the week is shown: Monday first.
pub const WEEK: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];
const NAME_CHARS: usize = 40;
const STRIP: usize = 12;
const WEEK_MS: i64 = 7 * 24 * 60 * 60_000;
/// The most runs the Recent runs feed lists.
const FEED: usize = 25;
/// The space between cards, across and down.
pub const GAP: f32 = 12.;

/// The automations of no bot, with their runs: a bot's wakes show on the bot's own page.
pub(crate) fn without_wakes(data: Arc<Snapshot>) -> Arc<Snapshot> {
    if data.items.iter().all(|a| a.bot_id.is_empty()) {
        return data;
    }
    let items: Vec<Automation> = data.items.iter().filter(|a| a.bot_id.is_empty()).cloned().collect();
    let runs = data.runs.iter().filter(|r| items.iter().any(|a| a.id == r.automation_id)).cloned().collect();
    Arc::new(Snapshot { items, runs, loaded: data.loaded })
}

/// The enabled automations due soonest, at most `n`, as indices into `autos`.
pub fn up_next(autos: &[Automation], n: usize) -> Vec<usize> {
    let mut due: Vec<usize> = (0..autos.len()).filter(|&i| autos[i].enabled && autos[i].next_run_at > 0).collect();
    due.sort_by_key(|&i| autos[i].next_run_at);
    due.truncate(n);
    due
}

fn local<Tz: TimeZone>(ms: i64, tz: &Tz) -> DateTime<Tz> {
    DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(tz)
}

fn days_ago<Tz: TimeZone>(ms: i64, now: i64, tz: &Tz) -> i64 {
    local(now, tz).date_naive().signed_duration_since(local(ms, tz).date_naive()).num_days()
}

/// "09:41".
pub fn clock<Tz: TimeZone>(ms: i64, tz: &Tz) -> String {
    let at = local(ms, tz);
    format!("{:02}:{:02}", at.hour(), at.minute())
}

fn weekday<Tz: TimeZone>(ms: i64, tz: &Tz) -> &'static str {
    DAYS[local(ms, tz).weekday().num_days_from_sunday() as usize]
}

/// "Today 09:00", "Tomorrow 09:00", "Mon 09:00" within the week either way, otherwise "Mon 5 Oct 09:00".
pub fn stamp<Tz: TimeZone>(ms: i64, now: i64, tz: &Tz) -> String
where
    Tz::Offset: Display,
{
    if ms <= 0 {
        return String::new();
    }
    let clock = clock(ms, tz);
    match days_ago(ms, now, tz) {
        0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        -1 => format!("Tomorrow {clock}"),
        -6..=-2 | 2..=6 => format!("{} {clock}", weekday(ms, tz)),
        _ => format!("{} {clock}", local(ms, tz).format("%a %-d %b")),
    }
}

/// "42s", "7m" or "1h 5m" between a run's start and finish; empty while it has none.
pub fn duration_text(started_at: i64, finished_at: i64) -> String {
    if finished_at <= started_at {
        return String::new();
    }
    let secs = (finished_at - started_at) / 1000;
    match secs {
        0..=59 => format!("{secs}s"),
        60..=3599 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

fn days_text(days: &[u8]) -> String {
    let mut days = days.to_vec();
    days.sort_unstable_by_key(|&d| (d + 6) % 7);
    days.dedup();
    match days[..] {
        [1, 2, 3, 4, 5, 6, 0] => "Every day".into(),
        [1, 2, 3, 4, 5] => "Weekdays".into(),
        [6, 0] => "Weekends".into(),
        [d] => DAYS_PLURAL[d as usize].into(),
        _ => days.iter().map(|&d| DAYS[d as usize]).collect::<Vec<_>>().join(", "),
    }
}

fn every(n: u32, unit: &str) -> String {
    if n == 1 { format!("Every {unit}") } else { format!("Every {n} {unit}s") }
}

/// "Weekdays at 09:00", "Fridays at 17:00", "Every 2 hours".
pub fn when_label(s: &Schedule) -> String {
    match s {
        Schedule::Days { days, time } => format!("{} at {time}", days_text(days)),
        Schedule::Interval { every_min } => match every_min {
            m if m % 1440 == 0 => every(m / 1440, "day"),
            m if m % 60 == 0 => every(m / 60, "hour"),
            m => every(*m, "minute"),
        },
        Schedule::Webhook => "Webhook".into(),
    }
}

/// The first time after `now` the schedule fires, as pocketd would work it out on this clock.
pub fn next_fire<Tz: TimeZone>(s: &Schedule, now: i64, tz: &Tz) -> Option<i64> {
    match s {
        Schedule::Interval { every_min } => Some(now + i64::from(*every_min) * 60_000),
        Schedule::Webhook => None,
        Schedule::Days { days, time } => {
            let (h, m) = time.split_once(':')?;
            let (h, m) = (h.parse().ok()?, m.parse().ok()?);
            let today = local(now, tz).date_naive();
            (0..=7).find_map(|ahead| {
                let date = today + chrono::Days::new(ahead);
                let on = days.contains(&(date.weekday().num_days_from_sunday() as u8));
                let at = tz.from_local_datetime(&date.and_hms_opt(h, m, 0)?).earliest()?.timestamp_millis();
                (on && at > now).then_some(at)
            })
        }
    }
}

/// A card's "Next": its time, "Paused" while off, or what a webhook one waits for.
pub fn next_run_text<Tz: TimeZone>(a: &Automation, now: i64, tz: &Tz) -> String
where
    Tz::Offset: Display,
{
    match (a.enabled, a.next_run_at, &a.schedule) {
        (true, at, _) if at > 0 => stamp(at, now, tz),
        (true, _, Schedule::Webhook) => "When its webhook is called".into(),
        _ => "Paused".into(),
    }
}

/// "Scheduled 09:00" or "Run now".
pub fn trigger_text<Tz: TimeZone>(r: &Run, tz: &Tz) -> String {
    if r.trigger == "manual" { "Run now".into() } else { format!("Scheduled {}", clock(r.started_at, tz)) }
}

/// The statuses of the newest `STRIP` runs, oldest first.
pub fn strip<'a>(newest_first: impl Iterator<Item = &'a Run>) -> Vec<RunStatus> {
    let mut recent: Vec<RunStatus> = newest_first.take(STRIP).map(|r| r.status).collect();
    recent.reverse();
    recent
}

fn first_line(prompt: &str) -> &str {
    prompt.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default()
}

/// A title for an automation left untitled: its prompt's first line.
pub fn fallback_name(prompt: &str) -> String {
    first_line(prompt).chars().take(NAME_CHARS).collect()
}

/// A session by its title: a session that is gone has no title to give.
pub fn session_text(title: Option<&str>) -> &str {
    match title {
        Some("") => "an untitled session",
        Some(title) => title,
        None => "a closed session",
    }
}

/// What an automation that has never run says in place of its last run.
pub fn never_run_text<Tz: TimeZone>(a: &Automation, now: i64, tz: &Tz) -> String
where
    Tz::Offset: Display,
{
    match (a.enabled, a.next_run_at, &a.schedule) {
        (true, at, _) if at > 0 => format!("Never run · first run {}", stamp(at, now, tz)),
        (true, _, Schedule::Webhook) => "Never run · waits for its webhook".into(),
        (false, _, Schedule::Webhook) => "Never run · turn it on to accept webhook calls".into(),
        (false, ..) => "Never run · turn it on to schedule it".into(),
        _ => "Never run".into(),
    }
}

/// The automation whose page shows, while it is still listed.
pub fn keep_open(open: Option<String>, autos: &[Automation]) -> Option<String> {
    open.filter(|id| autos.iter().any(|a| &a.id == id))
}

fn this_week(r: &Run, now: i64) -> bool {
    r.started_at > now - WEEK_MS
}

/// Automation `id`'s runs, newest first as pocketd sends them, at most `FEED`.
pub fn feed<'a>(runs: &'a [Run], id: &str) -> Vec<&'a Run> {
    runs.iter().filter(|r| r.automation_id == id).take(FEED).collect()
}

/// The counts the tiles over the cards show.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stats {
    pub active: usize,
    pub total: usize,
    pub week: usize,
    pub failed: usize,
    pub waiting: usize,
}

pub fn stats(autos: &[Automation], runs: &[Run], now: i64) -> Stats {
    let week = runs.iter().filter(|r| this_week(r, now));
    Stats {
        active: autos.iter().filter(|a| a.enabled).count(),
        total: autos.len(),
        week: week.clone().count(),
        failed: week.filter(|r| r.status == RunStatus::Failed).count(),
        waiting: runs.iter().filter(|r| r.status == RunStatus::Waiting).count(),
    }
}

/// How many cards at least `min` wide fit across `width` with `GAP` between them, from one to six.
pub fn columns(width: f32, min: f32) -> u16 {
    ((width + GAP) / (min + GAP)).floor().clamp(1., 6.) as u16
}

/// Where Esc leaves the screen, the editor and an automation's page: the editor closes first, then the page, then the screen.
pub fn after_escape(screen: Screen, editing: bool, open: bool) -> (Screen, bool, bool) {
    match (screen, editing, open) {
        (Screen::Automations, true, _) => (Screen::Automations, false, open),
        (Screen::Automations, false, true) => (Screen::Automations, false, false),
        (Screen::Automations, false, false) => (Screen::Sessions, false, false),
        other => other,
    }
}

/// The screen to show: Automations is left once pocketd doesn't offer it, since it would never fill.
pub fn reachable(screen: Screen, offered: bool) -> Screen {
    if screen == Screen::Automations && !offered { Screen::Sessions } else { screen }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    const MIN: i64 = 60_000;
    const HOUR: i64 = 60 * MIN;
    const DAY_MS: i64 = 24 * HOUR;

    fn auto(id: &str, enabled: bool, next: i64) -> Automation {
        Automation {
            id: id.into(),
            name: id.into(),
            prompt: "p".into(),
            provider: "claude".into(),
            folder: "/code/app".into(),
            schedule: Schedule::Interval { every_min: 60 },
            enabled,
            access: String::new(),
            new_worktree: false,
            base: String::new(),
            model: String::new(),
            effort: String::new(),
            next_run_at: next,
            created_by: String::new(),
            bound: String::new(),
            webhook: false,
            webhook_url: String::new(),
            bot_id: String::new(),
            time_zone: String::new(),
            results_to: String::new(),
            only_when_found: false,
        }
    }

    fn run(id: &str, automation: &str, status: RunStatus, started_at: i64) -> Run {
        Run {
            id: id.into(),
            automation_id: automation.into(),
            status,
            trigger: "schedule".into(),
            why: String::new(),
            summary: String::new(),
            started_at,
            finished_at: 0,
            agent_id: String::new(),
            terminal_id: String::new(),
            access: String::new(),
            worktree: String::new(),
            quiet: false,
        }
    }

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    /// Wednesday 7 Oct 2026, 12:00 UTC.
    const NOW: i64 = 1_791_374_400_000;

    #[test]
    fn up_next_lists_the_enabled_automations_due_soonest_and_skips_paused_ones() {
        let autos = [auto("late", true, 30), auto("off", false, 0), auto("soon", true, 10), auto("mid", true, 20), auto("last", true, 40)];
        let ids: Vec<_> = up_next(&autos, 3).iter().map(|&i| autos[i].id.as_str()).collect();
        assert_eq!(ids, ["soon", "mid", "late"]);
    }

    #[test]
    fn a_stamp_reads_as_today_tomorrow_a_weekday_or_a_date() {
        let at = |ms| stamp(ms, NOW, &utc());
        assert_eq!(at(NOW - 3 * HOUR), "Today 09:00");
        assert_eq!(at(NOW - 15 * HOUR), "Yesterday 21:00");
        assert_eq!(at(NOW + 21 * HOUR), "Tomorrow 09:00");
        assert_eq!(at(NOW + DAY_MS + 21 * HOUR), "Fri 09:00");
        assert_eq!(at(NOW - 2 * DAY_MS), "Mon 12:00");
        assert_eq!(at(NOW - 9 * DAY_MS), "Mon 28 Sep 12:00");
        assert_eq!(at(0), "");
    }

    #[test]
    fn a_schedule_reads_as_days_at_a_time_or_as_an_interval() {
        let days = |d: &[u8]| when_label(&Schedule::Days { days: d.to_vec(), time: "09:00".into() });
        assert_eq!(days(&[0, 1, 2, 3, 4, 5, 6]), "Every day at 09:00");
        assert_eq!(days(&[5, 4, 3, 2, 1]), "Weekdays at 09:00");
        assert_eq!(days(&[6, 0]), "Weekends at 09:00");
        assert_eq!(days(&[5]), "Fridays at 09:00");
        assert_eq!(days(&[0, 5, 1]), "Mon, Fri, Sun at 09:00");
        let every = |m| when_label(&Schedule::Interval { every_min: m });
        assert_eq!(
            [every(30), every(60), every(120), every(1440), every(2880), every(90)],
            ["Every 30 minutes", "Every hour", "Every 2 hours", "Every day", "Every 2 days", "Every 90 minutes"]
        );
    }

    #[test]
    fn a_webhook_trigger_reads_as_webhook_and_never_has_a_next_time() {
        assert_eq!(when_label(&Schedule::Webhook), "Webhook");
        assert_eq!(next_fire(&Schedule::Webhook, NOW, &utc()), None);
    }

    #[test]
    fn a_webhook_automation_waits_for_its_call_while_on_and_is_paused_while_off() {
        let hook = |enabled| Automation { schedule: Schedule::Webhook, ..auto("a", enabled, 0) };
        assert_eq!(next_run_text(&hook(true), NOW, &utc()), "When its webhook is called");
        assert_eq!(next_run_text(&hook(false), NOW, &utc()), "Paused");
        assert_eq!(next_run_text(&auto("a", true, 0), NOW, &utc()), "Paused");
        assert_eq!(next_run_text(&auto("a", true, NOW + 21 * HOUR), NOW, &utc()), "Tomorrow 09:00");
    }

    #[test]
    fn the_next_fire_of_days_is_the_next_listed_day_at_that_time_and_of_an_interval_its_length_away() {
        let days = |d: &[u8], time: &str| next_fire(&Schedule::Days { days: d.to_vec(), time: time.into() }, NOW, &utc()).map(|ms| stamp(ms, NOW, &utc()));
        assert_eq!(days(&[1, 2, 3, 4, 5], "13:00").as_deref(), Some("Today 13:00"));
        assert_eq!(days(&[1, 2, 3, 4, 5], "09:00").as_deref(), Some("Tomorrow 09:00"));
        assert_eq!(days(&[1], "09:00").as_deref(), Some("Mon 09:00"));
        assert_eq!(days(&[3], "11:00").as_deref(), Some("Wed 14 Oct 11:00"));
        assert_eq!(days(&[], "09:00"), None);
        assert_eq!(days(&[1], "soon"), None);
        assert_eq!(next_fire(&Schedule::Interval { every_min: 90 }, NOW, &utc()), Some(NOW + 90 * MIN));
    }

    #[test]
    fn the_strip_holds_the_newest_twelve_runs_oldest_first() {
        let runs: Vec<Run> = (0..15).map(|i| run(&i.to_string(), "a", if i == 0 { RunStatus::Failed } else { RunStatus::Succeeded }, NOW - i)).collect();
        let got = strip(runs.iter());
        assert_eq!((got.len(), got.first(), got.last()), (12, Some(&RunStatus::Succeeded), Some(&RunStatus::Failed)));
    }

    #[test]
    fn an_untitled_automation_takes_its_prompts_first_line_up_to_forty_characters() {
        assert_eq!(fallback_name("\n Check CI\nmore"), "Check CI");
        assert_eq!(fallback_name(&"y".repeat(50)).len(), 40);
        assert_eq!(fallback_name("  "), "");
    }

    #[test]
    fn escape_closes_the_editor_then_the_automations_page_then_leaves_the_screen() {
        assert_eq!(after_escape(Screen::Automations, true, true), (Screen::Automations, false, true));
        assert_eq!(after_escape(Screen::Automations, false, true), (Screen::Automations, false, false));
        assert_eq!(after_escape(Screen::Automations, false, false), (Screen::Sessions, false, false));
    }

    #[test]
    fn automations_is_left_only_when_pocketd_stops_offering_it() {
        assert_eq!(reachable(Screen::Automations, false), Screen::Sessions);
        assert_eq!(reachable(Screen::Automations, true), Screen::Automations);
        assert_eq!(reachable(Screen::Board, false), Screen::Board);
    }

    #[test]
    fn duration_reads_in_seconds_minutes_or_hours_and_is_empty_until_finished() {
        let got = [duration_text(0, 0), duration_text(1000, 43_000), duration_text(0, 7 * 60_000 + 59_000), duration_text(0, HOUR + 5 * 60_000)];
        assert_eq!(got, ["", "42s", "7m", "1h 5m"]);
    }

    #[test]
    fn a_session_reads_as_its_title_an_untitled_one_or_a_closed_one() {
        assert_eq!([session_text(Some("Nightly")), session_text(Some("")), session_text(None)], ["Nightly", "an untitled session", "a closed session"]);
    }

    #[test]
    fn a_card_that_never_ran_says_when_it_first_will_or_what_holds_it_back() {
        let text = |a: Automation| never_run_text(&a, NOW, &utc());
        let hook = |enabled| Automation { schedule: Schedule::Webhook, ..auto("a", enabled, 0) };
        assert_eq!(text(auto("a", true, NOW + 21 * HOUR)), "Never run · first run Tomorrow 09:00");
        assert_eq!(text(hook(true)), "Never run · waits for its webhook");
        assert_eq!(text(hook(false)), "Never run · turn it on to accept webhook calls");
        assert_eq!(text(auto("a", false, 0)), "Never run · turn it on to schedule it");
        assert_eq!(text(auto("a", true, 0)), "Never run");
    }

    #[test]
    fn an_automations_page_lists_only_its_own_runs_and_holds_twenty_five() {
        let runs = [
            run("1", "a", RunStatus::Waiting, NOW - HOUR),
            run("2", "b", RunStatus::Failed, NOW - 2 * HOUR),
            run("3", "a", RunStatus::Succeeded, NOW - 3 * HOUR),
        ];
        let ids = |id| feed(&runs, id).iter().map(|r| r.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("a"), ["1", "3"]);
        assert!(ids("gone").is_empty());
        let many: Vec<Run> = (0..30).map(|i| run(&i.to_string(), "a", RunStatus::Succeeded, NOW - i)).collect();
        assert_eq!(feed(&many, "a").len(), 25);
    }

    #[test]
    fn an_automations_page_shuts_once_it_is_deleted() {
        let autos = [auto("a", true, 1)];
        assert_eq!(keep_open(Some("a".into()), &autos), Some("a".into()));
        assert_eq!(keep_open(Some("gone".into()), &autos), None);
    }

    #[test]
    fn the_tiles_count_active_automations_the_weeks_runs_and_failures_and_every_run_waiting() {
        let autos = [auto("a", true, 1), auto("b", false, 0), auto("c", true, 2)];
        let runs = [
            run("1", "a", RunStatus::Failed, NOW - HOUR),
            run("2", "a", RunStatus::Succeeded, NOW - 2 * DAY_MS),
            run("3", "b", RunStatus::Failed, NOW - 8 * DAY_MS),
            run("4", "c", RunStatus::Waiting, NOW - 9 * DAY_MS),
        ];
        assert_eq!(stats(&autos, &runs, NOW), Stats { active: 2, total: 3, week: 2, failed: 1, waiting: 1 });
    }

    #[test]
    fn as_many_cards_fit_across_as_their_least_width_allows_and_never_none() {
        assert_eq!([columns(1124., 330.), columns(700., 330.), columns(300., 330.), columns(1124., 260.)], [3, 2, 1, 4]);
    }

    #[test]
    fn a_bots_wakes_and_their_runs_leave_the_automations_screen() {
        let wake = Automation { bot_id: "bot_1".into(), ..auto("wake", true, 0) };
        let data = Arc::new(Snapshot {
            items: vec![auto("own", true, 0), wake],
            runs: vec![run("r1", "own", RunStatus::Succeeded, 1), run("r2", "wake", RunStatus::Succeeded, 2)],
            loaded: true,
        });
        let shown = without_wakes(data);
        assert_eq!(shown.items.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["own"]);
        assert_eq!(shown.runs.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["r1"]);
        assert!(shown.loaded);
    }
}
