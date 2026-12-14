//! The Bots sidebar over plain data: which bot is pinned on top, the folders and the bots in each, in the order this
//! desktop keeps, and each row's second line and mood.

use crate::bots::status::{self, Tone};
use crate::status::Status;
use agents::bots::{BotInfo, Group};
use agents::{Permission, Summary};
use store::prefs::Bots as Prefs;
use ui::{Light, Mood};

/// The sidebar's bots by id: the main one pinned on top, those in no folder, then each folder with its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Arranged {
    pub main: Option<String>,
    pub loose: Vec<String>,
    pub folders: Vec<(Group, Vec<String>)>,
}

/// The main bot: the one chosen if it still exists, else the oldest.
pub(crate) fn main_bot<'a>(bots: &'a [BotInfo], chosen: Option<&str>) -> Option<&'a BotInfo> {
    chosen.and_then(|id| bots.iter().find(|b| b.id == id)).or_else(|| bots.iter().min_by_key(|b| (b.created_at, b.id.clone())))
}

/// The bot whose Home chat runs in `terminal`: such a chat sits in the bot's own folder, in no project's worktree.
pub(crate) fn home_of<'a>(bots: &'a [BotInfo], terminal: &str) -> Option<&'a BotInfo> {
    bots.iter().find(|b| !terminal.is_empty() && b.terminal_id == terminal)
}

/// `ids` in the order `order` lists them, then the rest by `key`.
fn ordered<T, K: Ord>(mut items: Vec<T>, id: impl Fn(&T) -> &str, order: &[String], key: impl Fn(&T) -> K) -> Vec<T> {
    items.sort_by_key(|t| (order.iter().position(|o| o == id(t)).unwrap_or(usize::MAX), key(t)));
    items
}

pub(crate) fn arrange(bots: &[BotInfo], groups: &[Group], prefs: &Prefs) -> Arranged {
    let main = main_bot(bots, prefs.main.as_deref()).map(|b| b.id.clone());
    let rest: Vec<&BotInfo> = bots.iter().filter(|b| Some(&b.id) != main.as_ref()).collect();
    let rest = ordered(rest, |b| &b.id, &prefs.order, |b| (b.created_at, b.id.clone()));
    let folder_of = |b: &BotInfo| groups.iter().position(|g| g.members.contains(&b.id));
    let loose = rest.iter().filter(|b| folder_of(b).is_none()).map(|b| b.id.clone()).collect();
    let folders = ordered(groups.to_vec(), |g| &g.id, &prefs.folders, |g| (g.created_at, g.id.clone()))
        .into_iter()
        .map(|g| {
            let ids = rest.iter().filter(|b| g.members.contains(&b.id)).map(|b| b.id.clone()).collect();
            (g, ids)
        })
        .collect();
    Arranged { main, loose, folders }
}

/// The name a new folder starts with: "New folder", numbered past the ones taken.
pub(crate) fn free_folder_name(groups: &[Group]) -> String {
    let taken = |n: &str| groups.iter().any(|g| g.name.eq_ignore_ascii_case(n));
    (1..).map(|i| if i == 1 { "New folder".to_string() } else { format!("New folder {i}") }).find(|n| !taken(n)).unwrap_or_default()
}

/// A row's second line and the mascot's mood, from what the bot's sessions are doing.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Said {
    pub line: String,
    pub mood: Mood,
    pub needs_you: bool,
    pub working: bool,
}

fn home<'a>(bot: &BotInfo, list: &'a [Summary]) -> Option<&'a Summary> {
    list.iter().find(|a| !bot.terminal_id.is_empty() && a.terminal_id == bot.terminal_id)
}

fn first_line(text: &str) -> String {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().to_string()
}

fn after(word: &str, rest: &str) -> String {
    if rest.is_empty() { word.to_string() } else { format!("{word} · {rest}") }
}

pub(crate) fn said(bot: &BotInfo, list: &[Summary], pending: &[Permission], now: i64) -> Said {
    let l = status::line(bot, list, pending, now);
    let own = status::sessions_of(bot, list);
    let pick = |s: Status| own.iter().filter(|a| Status::of(a) == Some(s)).max_by_key(|a| a.updated_at).copied();
    let what = |a: Option<&Summary>| a.map(|a| first_line(if a.activity.is_empty() { &a.title } else { &a.activity })).unwrap_or_default();
    let last = home(bot, list).map(|h| first_line(&h.recap.said)).unwrap_or_default();
    let (line, mood) = match l.tone {
        Tone::Paused => ("Paused by you".to_string(), Mood::Asleep),
        Tone::Waiting => (after("Needs you", &what(pick(Status::NeedsYou))), Mood::Pointing),
        Tone::SettingUp => (l.word.clone(), if l.light == Light::Working { Mood::Thinking } else { Mood::Idle }),
        Tone::Working => (after("Working", &what(pick(Status::Working))), Mood::Thinking),
        Tone::Failed => (after("Failed", &own.iter().max_by_key(|a| a.updated_at).map(|a| first_line(&a.error)).unwrap_or_default()), Mood::Oops),
        Tone::Quiet if !last.is_empty() => (last, Mood::Idle),
        Tone::Quiet if bot.terminal_id.is_empty() => ("Say hi to get started".to_string(), Mood::Idle),
        Tone::Quiet => (format!("{}{}", l.word, l.rest), Mood::Idle),
    };
    Said { line, mood, needs_you: l.tone == Tone::Waiting, working: l.light == Light::Working }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(id: &str, created_at: i64) -> BotInfo {
        BotInfo { id: id.into(), name: id.into(), created_at, terminal_id: format!("t-{id}"), ..Default::default() }
    }

    fn group(id: &str, members: &[&str], created_at: i64) -> Group {
        Group { id: id.into(), name: id.into(), members: members.iter().map(|m| m.to_string()).collect(), created_at }
    }

    #[test]
    fn the_oldest_bot_is_pinned_on_top_unless_another_was_chosen() {
        let bots = [bot("scout", 2), bot("zoe", 1), bot("specs", 3)];
        assert_eq!(main_bot(&bots, None).map(|b| b.id.as_str()), Some("zoe"));
        assert_eq!(main_bot(&bots, Some("specs")).map(|b| b.id.as_str()), Some("specs"));
        assert_eq!(main_bot(&bots, Some("gone")).map(|b| b.id.as_str()), Some("zoe"));
        assert!(main_bot(&[], None).is_none());
    }

    #[test]
    fn a_terminal_belongs_to_the_bot_whose_home_chat_runs_in_it() {
        let bots = [bot("zoe", 1), bot("scout", 2), BotInfo { id: "new".into(), ..Default::default() }];
        assert_eq!(home_of(&bots, "t-scout").map(|b| b.id.as_str()), Some("scout"));
        assert!(home_of(&bots, "t-other").is_none());
        assert!(home_of(&bots, "").is_none());
    }

    #[test]
    fn bots_sit_in_their_folder_and_the_main_bot_in_none() {
        let bots = [bot("zoe", 1), bot("scout", 2), bot("specs", 3), bot("quill", 4)];
        let groups = [group("releases", &["quill"], 2), group("quality", &["specs", "scout", "zoe"], 1)];
        let a = arrange(&bots, &groups, &Prefs::default());
        assert_eq!(a.main.as_deref(), Some("zoe"));
        assert!(a.loose.is_empty());
        let folders: Vec<(&str, Vec<&str>)> = a.folders.iter().map(|(g, ids)| (g.id.as_str(), ids.iter().map(String::as_str).collect())).collect();
        assert_eq!(folders, [("quality", vec!["scout", "specs"]), ("releases", vec!["quill"])]);
    }

    #[test]
    fn the_order_this_desktop_keeps_comes_first_and_the_rest_follow_oldest_first() {
        let bots = [bot("zoe", 1), bot("a", 2), bot("b", 3), bot("c", 4)];
        let groups = [group("g1", &[], 1), group("g2", &[], 2)];
        let prefs = Prefs { order: vec!["c".into()], folders: vec!["g2".into()], ..Default::default() };
        let a = arrange(&bots, &groups, &prefs);
        assert_eq!(a.loose, ["c", "a", "b"]);
        assert_eq!(a.folders.iter().map(|(g, _)| g.id.as_str()).collect::<Vec<_>>(), ["g2", "g1"]);
    }

    #[test]
    fn a_new_folder_takes_the_first_free_name() {
        assert_eq!(free_folder_name(&[]), "New folder");
        let mut g = group("g1", &[], 1);
        g.name = "new folder".into();
        assert_eq!(free_folder_name(&[g]), "New folder 2");
    }

    fn session(id: &str, terminal: &str, status: &str) -> Summary {
        Summary { id: id.into(), terminal_id: terminal.into(), status: status.into(), attached: true, updated_at: 5, ..Default::default() }
    }

    #[test]
    fn a_row_says_what_its_bot_is_doing_or_last_said() {
        let b = bot("scout", 1);
        let mut working = session("h", "t-scout", "working");
        working.activity = "Review PR #712".into();
        assert_eq!(said(&b, &[working], &[], 0), Said { line: "Working · Review PR #712".into(), mood: Mood::Thinking, needs_you: false, working: true });
        let mut idle = session("h", "t-scout", "idle");
        idle.recap.said = "\nNext on my list once this ships.\nMore".into();
        assert_eq!(said(&b, &[idle], &[], 0).line, "Next on my list once this ships.");
        let asks = Permission { request_id: "r".into(), agent_id: "h".into(), ..Default::default() };
        let s = said(&b, &[session("h", "t-scout", "idle")], &[asks], 0);
        assert_eq!((s.line.as_str(), s.mood, s.needs_you), ("Needs you", Mood::Pointing, true));
        let paused = BotInfo { paused: true, ..b.clone() };
        assert_eq!(said(&paused, &[], &[], 0).mood, Mood::Asleep);
        assert_eq!(said(&BotInfo { terminal_id: String::new(), ..b }, &[], &[], 0).line, "Say hi to get started");
    }

    #[test]
    fn a_bot_in_its_first_run_says_it_is_getting_set_up() {
        let b = BotInfo { first_run: true, kickoff: "running".into(), ..bot("scout", 1) };
        let mut working = session("h", "t-scout", "working");
        working.activity = "Plan the release".into();
        assert_eq!(said(&b, &[working], &[], 0), Said { line: "Getting set up".into(), mood: Mood::Thinking, needs_you: false, working: true });
        assert_eq!(
            said(&b, &[session("h", "t-scout", "idle")], &[], 0),
            Said { line: "Getting set up".into(), mood: Mood::Idle, needs_you: false, working: false }
        );
    }
}
