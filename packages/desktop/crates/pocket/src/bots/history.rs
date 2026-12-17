//! A bot's chat as one history across its home chats: the earlier chats `bot.timeline` pages in above the live one,
//! each after a "New chat" break, paging older on scroll-up, and its unread mark, sent as the chat shows.

use super::tab::Tab;
use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use agents::Item;
use agents::bots::{BotChat, BotInfo, History};
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// The bot chat's history state: what was asked, what was read, and the merged items each home chat last showed.
#[derive(Default)]
pub(crate) struct ChatHistory {
    /// The live chat already joined to each bot's earlier pages.
    asked: HashMap<String, String>,
    /// The bots with a page on its way.
    paging: HashSet<String>,
    /// The read mark last sent for each bot: its home chat and seq.
    read: HashMap<String, (String, i64)>,
    /// The bot the "New messages" line was placed for, and the item it goes over.
    divider: Option<(String, Option<String>)>,
    /// Each live home chat's merged items, by agent id, with what they were made from.
    merged: HashMap<String, (Made, Rc<[Item]>)>,
    /// The bots the owner marked unread: their chats aren't marked read again until the owner opens them.
    held: HashSet<String>,
}

impl ChatHistory {
    pub(crate) fn held_unread(&self, bot: &str) -> bool {
        self.held.contains(bot)
    }

    pub(crate) fn hold_unread(&mut self, bot: &str) {
        self.held.insert(bot.to_string());
        self.read.remove(bot);
    }

    pub(crate) fn release_unread(&mut self, bot: &str) {
        self.held.remove(bot);
    }
}

/// The live chat's revision and the history's generation a merge was made from.
type Made = (u64, u64);

/// An earlier chat's item id, apart from the same id in another chat.
fn prefixed(agent: &str, id: &str) -> String {
    format!("{agent}:{id}")
}

/// The home chat and item pocketd names message `id` of the merged chat by: an earlier chat's item is `agent:item`,
/// the live chat's is bare. None for a row made of no one item, as a hand-off's workers or a break.
pub(crate) fn item_of(live: Option<&str>, id: &str) -> Option<(String, String)> {
    if id.starts_with("break:") || id.starts_with("workers-") || id.starts_with("sending-") {
        return None;
    }
    match id.split_once(':') {
        Some((agent, item)) => Some((agent.to_string(), item.to_string())),
        None => live.map(|l| (l.to_string(), id.to_string())),
    }
}

/// The item id the "New messages" line goes over: as the merged chat names item `item` of home chat `agent`.
pub(crate) fn unread_item(live: Option<&str>, agent: &str, item: &str) -> String {
    if live == Some(agent) { item.to_string() } else { prefixed(agent, item) }
}

/// The earlier chats, then the live one, as one timeline: a `chat_break` item where each chat after the first starts,
/// earlier items renamed apart and numbered below the live chat's own seqs, which stay as they are.
pub(crate) fn merged(earlier: &[BotChat], live_started: i64, live: &[Item]) -> Vec<Item> {
    let count = earlier.iter().map(|c| c.items.len() + 1).sum::<usize>() as i64;
    let floor = live.iter().map(|i| i.seq).min().unwrap_or(1).min(1);
    let mut seq = floor - count - 1;
    let mut out = Vec::with_capacity(count as usize + live.len() + 1);
    let chat_break = |out: &mut Vec<Item>, agent: &str, at: i64, seq: i64| {
        out.push(Item { id: format!("break:{agent}"), kind: "chat_break".into(), seq, ts: at, ..Default::default() })
    };
    for (n, chat) in earlier.iter().enumerate() {
        if n > 0 && !chat.items.iter().any(Item::is_harness_switch) {
            chat_break(&mut out, &chat.agent_id, chat.started_at, seq);
        }
        seq += 1;
        for item in &chat.items {
            let mut item = item.clone();
            item.id = prefixed(&chat.agent_id, &item.id);
            if let Some(call) = item.call.as_mut().filter(|c| !c.tool_use_id.is_empty()) {
                call.tool_use_id = prefixed(&chat.agent_id, &call.tool_use_id);
            }
            if let Some(parent) = item.parent_tool_use_id.as_mut().filter(|p| !p.is_empty()) {
                *parent = prefixed(&chat.agent_id, parent);
            }
            item.seq = seq;
            seq += 1;
            out.push(item);
        }
    }
    if !earlier.is_empty() && !live.is_empty() && !live.iter().any(Item::is_harness_switch) {
        chat_break(&mut out, "live", live_started, seq);
    }
    out.extend_from_slice(live);
    out
}

/// Where the next older page starts: before the oldest earlier chat held, else before the live chat's oldest item.
pub(crate) fn cursor<'a>(history: Option<&'a History>, live: Option<&'a str>, live_items: &[Item]) -> Option<(&'a str, i64)> {
    if let Some(at) = history.and_then(History::cursor) {
        return Some(at);
    }
    Some((live?, live_items.iter().map(|i| i.seq).min().unwrap_or(1 << 53)))
}

/// The read mark the chat on screen asks for: its live chat's newest item.
pub(crate) fn read_point(live: &str, items: &[Item]) -> Option<(String, i64)> {
    items.iter().map(|i| i.seq).max().map(|seq| (live.to_string(), seq))
}

impl Desktop {
    /// The bot whose home chat runs in `agent`'s terminal.
    fn bot_of_agent(&self, agent: &str) -> Option<&BotInfo> {
        let terminal = &self.agents.get(agent)?.terminal_id;
        self.agents.bots.bots.iter().find(|b| !b.terminal_id.is_empty() && b.terminal_id == *terminal)
    }

    /// The live home chat of `bot`, once listed.
    pub(crate) fn live_chat(&self, bot: &BotInfo) -> Option<String> {
        (!bot.terminal_id.is_empty()).then(|| self.agents.in_terminal(&bot.terminal_id).map(|a| a.id.clone())).flatten()
    }

    /// What `agent`'s chat folds when it is a bot's home chat with earlier chats held: their items over its own, under
    /// a revision that moves with either. None for any other chat, which folds its own timeline.
    pub(crate) fn bot_chat_items(&mut self, agent: &str) -> Option<(u64, Rc<[Item]>)> {
        let bot = self.bot_of_agent(agent)?;
        let history = self.agents.bots.history.get(&bot.id).filter(|h| !h.chats.is_empty())?;
        let key = (self.agents.revision(agent), history.generation);
        if let Some((at, items)) = self.bot_screens.history.merged.get(agent)
            && *at == key
        {
            return Some((key.0.wrapping_add(key.1 << 40), items.clone()));
        }
        let live = self.agents.timelines.get(agent).map_or(&[][..], Vec::as_slice);
        let started = self.agents.get(agent).map_or(0, |a| a.created_at);
        let items: Rc<[Item]> = merged(&history.chats, started, live).into();
        self.bot_screens.history.merged.insert(agent.to_string(), (key, items.clone()));
        Some((key.0.wrapping_add(key.1 << 40), items))
    }

    /// Asks for the first page of the shown bot's earlier chats, once its live chat is known or it has none.
    pub(crate) fn ask_bot_history(&mut self) {
        let Some(bot) = self.shown_bot() else { return };
        let live = self.live_chat(&bot);
        let history = &mut self.bot_screens.history;
        if let Some(old) = history.asked.get_mut(&bot.id) {
            if let Some(agent) = live
                && old != &agent
            {
                let old = std::mem::replace(old, agent);
                history.merged.remove(&old);
                if let Some(items) = self.agents.timelines.get(&old).filter(|items| !items.is_empty()) {
                    let started_at = self.agents.get(&old).map_or(items[0].ts, |a| a.created_at);
                    let held = Arc::make_mut(&mut self.agents.bots).history.entry(bot.id).or_default();
                    held.chats.push(BotChat { agent_id: old, started_at, items: items.clone() });
                    held.generation += 1;
                }
            }
            return;
        }
        if live.is_none() && !bot.terminal_id.is_empty() {
            return;
        }
        if let Some(agent) = &live
            && !self.agents.away(agent)
            && !self.agents.loaded.contains(agent)
        {
            return;
        }
        history.asked.insert(bot.id.clone(), live.clone().unwrap_or_default());
        self.page_bot_history(&bot.id, live.as_deref());
    }

    fn page_bot_history(&mut self, bot: &str, live: Option<&str>) {
        if !self.bot_screens.history.paging.insert(bot.to_string()) {
            return;
        }
        let live_items = live.and_then(|a| self.agents.timelines.get(a)).map_or(&[][..], Vec::as_slice);
        let at = cursor(self.agents.bots.history.get(bot), live, live_items).map(|(a, s)| (a.to_string(), s));
        self.outbox.local.bot_timeline(bot, at.as_ref().map(|(a, s)| (a.as_str(), *s)));
    }

    /// The chat reached its top: a bot's home chat pages in what came before across its chats, any other its own.
    pub(crate) fn chat_reached_top(&mut self, agent: &str) {
        let Some(bot) = self.bot_of_agent(agent).cloned() else { return self.outbox.older(agent) };
        if self.agents.bots.history.get(&bot.id).is_some_and(|h| !h.has_older) {
            return;
        }
        self.page_bot_history(&bot.id, Some(agent));
    }

    pub(crate) fn on_bot_page(&mut self, bot: &str) {
        self.bot_screens.history.paging.remove(bot);
    }

    /// Marks the shown bot's chat read up to its newest item while it shows, once per item.
    pub(crate) fn mark_bot_read(&mut self) {
        if self.screen != Screen::Bots || self.bot_screens.tab != Tab::Chat {
            return;
        }
        let Some(bot) = self.shown_bot().filter(|b| b.unread && !self.bot_screens.history.held_unread(&b.id)) else { return };
        let Some(live) = self.live_chat(&bot) else { return };
        let Some(point) = read_point(&live, self.agents.timelines.get(&live).map_or(&[][..], Vec::as_slice)) else { return };
        if self.bot_screens.history.read.get(&bot.id) == Some(&point) {
            return;
        }
        self.outbox.local.bot_read(&bot.id, &point.0, point.1);
        self.bot_screens.history.read.insert(bot.id.clone(), point);
    }

    /// Places the "New messages" line once each time a bot's chat comes on screen, over what was unread then.
    pub(crate) fn place_bot_divider(&mut self) {
        let Some(bot) = self.shown_bot() else { return };
        if self.bot_screens.history.divider.as_ref().is_some_and(|(b, _)| *b == bot.id) {
            return;
        }
        let live = self.live_chat(&bot);
        let item = bot.unread.then(|| unread_item(live.as_deref(), &bot.unread_agent_id, &bot.unread_item_id)).filter(|_| !bot.unread_item_id.is_empty());
        self.bot_screens.history.divider = Some((bot.id, item));
    }

    /// The item the "New messages" line goes over in `bot`'s chat.
    pub(crate) fn bot_divider(&self, bot: &str) -> Option<String> {
        self.bot_screens.history.divider.as_ref().filter(|(b, _)| b == bot).and_then(|(_, item)| item.clone())
    }

    /// Another bot or page took the screen: the line goes, to be placed afresh next time.
    pub(crate) fn forget_bot_divider(&mut self) {
        self.bot_screens.history.divider = None;
    }

    /// A new connection: a page on its way is lost and read marks are sent again; the earlier chats held stay.
    pub(crate) fn reset_bot_history(&mut self) {
        let h = &mut self.bot_screens.history;
        h.paging.clear();
        h.read.clear();
        h.merged.clear();
    }

    /// pocketd sent a file a bot made: it goes to Downloads under a name of its own, then opens.
    pub(crate) fn save_bot_file(&mut self, name: String, data: Vec<u8>, cx: &mut Context<Self>) {
        let Some(dir) = std::env::home_dir().map(|h| h.join("Downloads")) else { return self.fail("Couldn't find your Downloads folder.", cx) };
        let task = cx.background_spawn(async move { write_free(&dir, &name, &data) });
        cx.spawn(async move |this, cx| {
            let saved = task.await;
            this.update(cx, |this, cx| match saved {
                Ok(path) => cx.open_with_system(&path),
                Err(e) => this.fail(format!("Couldn't save the file: {e}"), cx),
            })
            .ok();
        })
        .detach();
    }
}

/// Writes `data` into `dir` under `name`'s last part, numbered past a file already there.
fn write_free(dir: &std::path::Path, name: &str, data: &[u8]) -> std::io::Result<std::path::PathBuf> {
    let path = free_path(dir, name, |p| p.exists());
    std::fs::write(&path, data)?;
    Ok(path)
}

/// Where a file named `name` by a bot goes in `dir`: only its last part counts, and a taken name gets " 2", " 3"….
pub(crate) fn free_path(dir: &std::path::Path, name: &str, taken: impl Fn(&std::path::Path) -> bool) -> std::path::PathBuf {
    let base = std::path::Path::new(name).file_name().and_then(|n| n.to_str()).filter(|n| !n.starts_with('.')).unwrap_or("file");
    let (stem, ext) = match base.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (base, String::new()),
    };
    (1..).map(|n| dir.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem} {n}{ext}") })).find(|p| !taken(p)).expect("a free name")
}

#[cfg(test)]
mod tests {
    use super::{cursor, free_path, item_of, merged, read_point, unread_item};
    use agents::Item;
    use agents::bots::{BotChat, History};

    fn item(id: &str, seq: i64) -> Item {
        Item { id: id.into(), seq, kind: "assistant".into(), text: id.into(), ..Default::default() }
    }

    fn chat(agent: &str, items: Vec<Item>) -> BotChat {
        BotChat { agent_id: agent.into(), started_at: 7, items }
    }

    #[test]
    fn a_message_is_named_back_as_pocketd_names_it_and_marks_find_it_again() {
        let pair = |a: &str, i: &str| Some((a.to_string(), i.to_string()));
        assert_eq!(item_of(Some("live"), "i4"), pair("live", "i4"));
        assert_eq!(item_of(Some("live"), "a0:i4"), pair("a0", "i4"));
        assert_eq!(item_of(Some("live"), "devbox/a0:i4"), pair("devbox/a0", "i4"));
        assert_eq!(item_of(None, "i4"), None);
        assert_eq!(item_of(Some("live"), "workers-t1"), None);
        for (agent, item) in [("live", "i4"), ("a0", "i4")] {
            assert_eq!(item_of(Some("live"), &unread_item(Some("live"), agent, item)), pair(agent, item));
        }
    }

    #[test]
    fn earlier_chats_sit_above_the_live_one_renamed_apart_with_a_break_where_each_starts() {
        let live = vec![item("i1", 1), item("i2", 2)];
        let all = merged(&[chat("a1", vec![item("i1", 1)]), chat("a2", vec![item("i1", 1)])], 9, &live);
        let ids: Vec<&str> = all.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["a1:i1", "break:a2", "a2:i1", "break:live", "i1", "i2"]);
        assert!(all.is_sorted_by_key(|i| i.seq), "the fold keeps them in this order");
        assert_eq!((all[3].kind.as_str(), all[3].ts), ("chat_break", 9));
        assert_eq!(&all[4..], &live[..], "the live chat's items stay as streamed");
    }

    #[test]
    fn switching_engines_keeps_one_conversation_even_after_another_switch() {
        let notice = Item { kind: "notice".into(), text: "Switched from Claude Code to Codex".into(), ..Default::default() };
        let chats = [chat("one", vec![item("a", 1)]), chat("two", vec![notice.clone(), item("b", 2)])];
        let all = merged(&chats, 9, &[notice, item("c", 2)]);
        let entries = agents::bots::thread::fold(&all, &[]);
        assert_eq!(entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["one:a", "two:b", "c"]);
    }

    #[test]
    fn with_no_earlier_chat_the_live_one_is_all_there_is() {
        assert_eq!(merged(&[], 0, &[item("i1", 1)]), vec![item("i1", 1)]);
    }

    #[test]
    fn the_unread_item_of_an_earlier_chat_is_named_as_merged() {
        assert_eq!(unread_item(Some("a2"), "a2", "i4"), "i4");
        assert_eq!(unread_item(Some("a2"), "a1", "i4"), "a1:i4");
    }

    #[test]
    fn the_next_page_starts_before_the_oldest_held_chat_else_the_live_chats_oldest_item() {
        let live = [item("i5", 5), item("i6", 6)];
        assert_eq!(cursor(None, Some("a2"), &live), Some(("a2", 5)));
        let mut h = History::default();
        h.prepend(vec![chat("a1", vec![item("i3", 3)])], true);
        assert_eq!(cursor(Some(&h), Some("a2"), &live), Some(("a1", 3)));
        assert_eq!(cursor(None, None, &[]), None);
    }

    #[test]
    fn reading_marks_up_to_the_live_chats_newest_item() {
        assert_eq!(read_point("a2", &[item("i1", 1), item("i9", 9)]), Some(("a2".to_string(), 9)));
        assert_eq!(read_point("a2", &[]), None);
    }

    #[test]
    fn a_bots_file_keeps_only_its_name_and_never_overwrites() {
        let dir = std::path::Path::new("/d");
        let taken = |p: &std::path::Path| p == std::path::Path::new("/d/report.pdf");
        assert_eq!(free_path(dir, "../../etc/report.pdf", taken), dir.join("report 2.pdf"));
        assert_eq!(free_path(dir, "notes", |_| false), dir.join("notes"));
        assert_eq!(free_path(dir, ".zshrc", |_| false), dir.join("file"));
    }
}
