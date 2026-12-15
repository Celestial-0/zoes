//! A bot's chat on the Bots page, built apart from the session chat: its conversation in a centred column (the owner's
//! tinted bubbles on the right, the bot's card-colour bubbles, cards for workers, questions, reports and files, lines
//! for what happened) over a pill composer with suggestion chips. Hover a message for its time and React, Reply, Quote,
//! Pin and More; right-click it for the same.

mod cards;
mod composer;
pub(crate) mod logic;
mod message;
pub(crate) mod proposal;
mod text;

use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::bots::thread::{self, Entry, Kind};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use logic::Row;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};
use theme::*;

/// What a reply or quote over the composer points at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reply {
    pub id: String,
    pub who: String,
    pub text: String,
    pub quote: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Menu {
    /// A message's menu, from More or a right-click.
    Message { id: String, at: Point<Pixels> },
    /// The emoji row over a message.
    React { id: String, at: Point<Pixels> },
    /// The composer's +.
    Plus { at: Point<Pixels> },
}

/// A message pinned to the Library: its id and the text the Library lists.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pin {
    pub id: String,
    pub text: String,
    pub who: String,
}

pub(crate) struct BotChat {
    pub(crate) input: Entity<TextareaState>,
    list: ListState,
    /// The list's width at its last layout, read before the list renders: its rows can't ask it while it lays them out.
    pane: Rc<Cell<f32>>,
    /// The composer's height at its last paint: the list runs under it, so its last row leaves this much room.
    pub(crate) composer_h: Rc<Cell<f32>>,
    rows: Rc<Vec<Row>>,
    /// The agent, revision and delegations the rows were made from.
    made: Option<(String, u64, usize, Option<String>, usize)>,
    entries: Rc<Vec<Entry>>,
    /// What the owner sent, with how many entries there were then, until pocketd echoes it.
    sent: Vec<(String, usize)>,
    pub(crate) reply: Option<Reply>,
    /// The owner's reactions by message id. pocketd keeps none yet, so they last as long as the app.
    pub(crate) reactions: HashMap<String, Vec<String>>,
    /// Pinned messages by bot id; kept here only, as reactions are.
    pub(crate) pins: HashMap<String, Vec<Pin>>,
    copied: Option<(String, Instant)>,
    pub(crate) menu: Option<Menu>,
    /// The `@` or `/` popover's highlighted row.
    pub(crate) pick: usize,
    pub(crate) hidden_suggestions: HashSet<String>,
    /// The bot panel shows its Library rather than its Activity.
    pub(crate) library: bool,
    /// The message a jump landed on, lit for a moment.
    lit: Option<(String, Instant)>,
    /// The row count the top was last paged at, so a page is asked once per top.
    paged_at: Option<usize>,
    /// The bot name the composer's placeholder was last set for.
    pub(crate) placeholder_for: Option<String>,
    _subs: Vec<Subscription>,
}

/// How long a pressed Copy reads Copied.
const COPIED_FOR: Duration = Duration::from_millis(1600);
const LIT_FOR: Duration = Duration::from_millis(1400);

impl BotChat {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Desktop>) -> (Self, Vec<Subscription>) {
        let input = cx.new(|cx| TextareaState::new(window, cx).placeholder("Message").auto_grow(1, 7).submit_on_enter(true));
        let subs = vec![cx.subscribe_in(&input, window, |this: &mut Desktop, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { secondary: false, .. } => this.bot_send(None, window, cx),
            InputEvent::Change => {
                this.bot_screens.chat.pick = 0;
                cx.notify();
            }
            _ => {}
        })];
        let chat = Self {
            input,
            list: ListState::new(0, ListAlignment::Bottom, px(600.)),
            pane: Rc::new(Cell::new(0.)),
            composer_h: Rc::new(Cell::new(44.)),
            rows: Rc::new(Vec::new()),
            made: None,
            entries: Rc::new(Vec::new()),
            sent: Vec::new(),
            reply: None,
            reactions: HashMap::new(),
            pins: HashMap::new(),
            copied: None,
            menu: None,
            pick: 0,
            hidden_suggestions: HashSet::new(),
            library: false,
            lit: None,
            paged_at: None,
            placeholder_for: None,
            _subs: Vec::new(),
        };
        (chat, subs)
    }

    /// Takes `rows`, keeping the list's measured heights for the rows before the first that changed.
    fn set_rows(&mut self, rows: Vec<Row>) {
        let old = self.rows.len();
        let same = self.rows.iter().zip(&rows).take_while(|(a, b)| a == b).count();
        if same == old && same == rows.len() {
            return;
        }
        self.list.splice(same..old, rows.len() - same);
        self.rows = Rc::new(rows);
    }

    pub(crate) fn copied(&mut self, key: String, cx: &mut Context<Desktop>) {
        self.copied = Some((key, Instant::now()));
        cx.spawn(async |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn copied_key(&self) -> Option<String> {
        self.copied.as_ref().filter(|(_, at)| at.elapsed() < COPIED_FOR).map(|(k, _)| k.clone())
    }

    pub(super) fn is_lit(&self, id: &str) -> bool {
        self.lit.as_ref().is_some_and(|(l, at)| l == id && at.elapsed() < LIT_FOR)
    }

    pub(crate) fn react(&mut self, id: &str, emoji: &str) {
        let list = self.reactions.entry(id.to_string()).or_default();
        if let Some(i) = list.iter().position(|e| e == emoji) {
            list.remove(i);
        } else {
            list.push(emoji.to_string());
        }
        self.menu = None;
    }

    pub(crate) fn pinned(&self, bot: &str, id: &str) -> bool {
        self.pins.get(bot).is_some_and(|p| p.iter().any(|p| p.id == id))
    }

    pub(crate) fn toggle_pin(&mut self, bot: &str, pin: Pin) {
        let list = self.pins.entry(bot.to_string()).or_default();
        match list.iter().position(|p| p.id == pin.id) {
            Some(i) => _ = list.remove(i),
            None => {
                list.push(pin);
                self.library = true;
            }
        }
        self.menu = None;
    }

    /// A newly shown bot starts with no reply, menu or highlight from the last one.
    pub(crate) fn leave(&mut self) {
        (self.reply, self.menu, self.lit, self.paged_at) = (None, None, None, None);
        self.sent.clear();
    }
}

impl Desktop {
    /// The entries of `bot`'s chat, refolded when its timeline, history or workers moved.
    fn bot_chat_rows(&mut self, bot: &BotInfo, agent: Option<&str>) {
        let merged = agent.and_then(|a| self.bot_chat_items(a));
        let revision = match (&merged, agent) {
            (Some((r, _)), _) => *r,
            (None, Some(a)) => self.agents.revision(a),
            (None, None) => 0,
        };
        let delegations = agent.map_or(&[][..], |a| self.agents.delegations.of(a));
        let shape = delegations.iter().map(|d| d.created_at as usize).sum::<usize>() + delegations.len();
        let divider = self.bot_divider(&bot.id);
        let key = (agent.unwrap_or_default().to_string(), revision, shape, divider.clone(), self.bot_screens.chat.sent.len());
        if self.bot_screens.chat.made.as_ref() == Some(&key) {
            return;
        }
        let items = match &merged {
            Some((_, items)) => &items[..],
            None => agent.and_then(|a| self.agents.timelines.get(a)).map_or(&[][..], Vec::as_slice),
        };
        let mut entries = thread::fold(items, delegations);
        if !agent.and_then(|a| self.agents.get(a)).is_some_and(|a| a.status == "working") {
            for e in &mut entries {
                if let Kind::Bot { live, .. } = &mut e.kind {
                    *live = false;
                }
            }
        }
        let chat = &mut self.bot_screens.chat;
        chat.sent.retain(|(t, from)| !entries.iter().skip(*from).any(|e| matches!(&e.kind, Kind::Owner { text } if text.trim() == t.trim())));
        let key = (key.0, key.1, key.2, key.3, chat.sent.len());
        let sending = logic::unsent(&chat.sent, &entries);
        let rows = logic::rows(&entries, &sending, divider.as_deref(), crate::util::now_ms());
        chat.entries = Rc::new(entries);
        chat.set_rows(rows);
        chat.made = Some(key);
    }

    /// The chat of `bot` under the floating title: its rows in the centred column, then the composer.
    pub(crate) fn bot_chat_view(&mut self, bot: &BotInfo, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let agent = self.live_chat(bot);
        self.ask_bot_history();
        self.mark_bot_read();
        self.bot_chat_rows(bot, agent.as_deref());
        self.page_older_at_top(agent.as_deref());
        let chat = &self.bot_screens.chat;
        let pane = chat.pane.clone();
        let rows = list(chat.list.clone(), cx.processor(|this: &mut Desktop, ix: usize, window, cx| this.bot_chat_row(ix, window, cx)))
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .flex_grow(1.)
            .size_full();
        let empty = chat.rows.is_empty();
        let body = if empty { self.bot_chat_empty(bot, cx).into_any_element() } else { rows.into_any_element() };
        let menu = self.bot_chat_menu(bot, cx);
        let composer = self.bot_composer(bot, agent.as_deref(), window, cx);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .on_children_prepainted(move |bounds, window, _| {
                let w = bounds.first().map_or(0., |b| f32::from(b.size.width));
                if pane.replace(w) != w {
                    window.request_animation_frame();
                }
            })
            .child(div().flex_1().min_h_0().mb(px(composer::BOTTOM + composer::TUCK)).overflow_hidden().flex().flex_col().child(body))
            .child(div().absolute().bottom_0().left_0().right_0().child(composer))
            .children(menu)
    }

    fn bot_chat_empty(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Div {
        let line = logic::empty_line(&bot.job);
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(24.))
            .child(ui::mascot(ui::Look::decode(&bot.avatar), 84., ui::Mood::Idle))
            .child(div().mt(px(2.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(bot.name.clone()))
            .child(div().max_w(px(420.)).text_center().text_size(px(13.)).line_height(px(19.)).text_color(TEXT_2).child(line))
            .children(self.bot_chips(bot, cx))
    }

    /// Pages in what came before once the list's first row shows.
    fn page_older_at_top(&mut self, agent: Option<&str>) {
        let chat = &mut self.bot_screens.chat;
        let top = chat.list.logical_scroll_top();
        let n = chat.rows.len();
        if n == 0 || top.item_ix != 0 || top.offset_in_item > px(1.) || chat.paged_at == Some(n) {
            return;
        }
        chat.paged_at = Some(n);
        if let Some(agent) = agent {
            self.chat_reached_top(agent);
        }
    }

    /// Sends the composer's text, or `said` (a suggestion chip), to the shown bot's live chat.
    pub(crate) fn bot_send(&mut self, said: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        let Some(agent) = self.live_chat(&bot) else { return };
        let typed = said.unwrap_or_else(|| self.bot_screens.chat.input.read(cx).value().to_string());
        if typed.trim().is_empty() {
            return;
        }
        let chat = &mut self.bot_screens.chat;
        let reply = chat.reply.take();
        let text = logic::with_quote(typed.trim(), reply.as_ref().map(|r| r.text.as_str()));
        chat.sent.push((text.clone(), chat.entries.len()));
        chat.made = None;
        chat.input.update(cx, |s, cx| s.set_value("", window, cx));
        chat.list.scroll_to_end();
        let busy = self.agents.get(&agent).is_some_and(|a| a.status == "working");
        if busy && self.agents.holds_queue(&agent) {
            self.outbox.prompt_queued(&agent, &text);
        } else {
            self.outbox.prompt(&agent, &text);
        }
        cx.notify();
    }

    pub(crate) fn bot_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(agent) = self.shown_bot().and_then(|b| self.live_chat(&b)) {
            self.outbox.interrupt(&agent);
        }
        cx.notify();
    }

    /// Scrolls to message `id` and lights it.
    pub(crate) fn bot_jump(&mut self, id: &str, cx: &mut Context<Self>) {
        let chat = &mut self.bot_screens.chat;
        if let Some(ix) = chat.rows.iter().position(|r| r.key() == id) {
            chat.list.scroll_to_reveal_item(ix);
            chat.lit = Some((id.to_string(), Instant::now()));
            cx.spawn(async |this, cx| {
                cx.background_executor().timer(LIT_FOR).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        if self.bot_screens.tab != crate::bots::tab::Tab::Chat {
            self.change_tab(crate::bots::tab::Tab::Chat, cx);
        }
        cx.notify();
    }

    pub(crate) fn bot_set_reply(&mut self, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let chat = &mut self.bot_screens.chat;
        (chat.reply, chat.menu) = (Some(reply), None);
        chat.input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }
}
