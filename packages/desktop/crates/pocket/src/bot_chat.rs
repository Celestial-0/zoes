//! A bot's chat on the Bots page, built apart from the session chat: its conversation in a centred column (the owner's
//! tinted bubbles on the right, the bot's card-colour bubbles, cards for workers, questions, reports and files, lines
//! for what happened) over a pill composer with suggestion chips. Hover a message for its time and React, Reply, Quote,
//! More; right-click it for the same.

mod ask;
mod attach;
mod cards;
mod composer;
pub(crate) mod logic;
mod merge;
mod message;
pub(crate) mod proof;
pub(crate) mod proposal;
mod question;
mod text;
mod tray;
mod workers;

pub(crate) use workers::{step_list as worker_steps, tag as worker_tag};

use crate::desktop::Desktop;
use crate::lightbox::Gallery as _;
use agents::bots::thread::{self, Entry, Kind};
use agents::bots::{BotInfo, Mark};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use logic::Row;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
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

type RowsKey = (String, u64, usize, Option<String>, usize, bool, bool);

pub(crate) struct BotChat {
    pub(crate) input: Entity<TextareaState>,
    list: ListState,
    /// The list's width at its last layout, read before the list renders: its rows can't ask it while it lays them out.
    pane: Rc<Cell<f32>>,
    /// The composer's height at its last paint, as its pill will end its glide: the list runs under it, so its last row
    /// leaves this much room.
    pub(crate) composer_h: Rc<Cell<f32>>,
    /// The composer's text field's height at its last paint, and whether its text sits over + and send.
    input_h: Rc<Cell<f32>>,
    /// The empty field's height: one line.
    one_line_h: f32,
    stacked: bool,
    /// The composer pill's content height at its last paint, and the height the pill eases to it with.
    pill_h: Rc<Cell<f32>>,
    pill_glide: Option<crate::glide::Glide>,
    /// The pill's content height with nothing typed: what a send returns it to.
    rest_pill_h: f32,
    rows: Rc<Vec<Row>>,
    /// The agent, revision, delegations, divider, unsent count, unfolding and working state the rows were made from.
    made: Option<RowsKey>,
    entries: Rc<Vec<Entry>>,
    /// What the owner sent, with how many entries there were then, until pocketd echoes it.
    sent: Vec<(String, usize)>,
    pub(crate) reply: Option<Reply>,
    /// The owner's reactions by message id, made from the bot's `bot.marks` and the live chat they were for.
    marks: Rc<HashMap<String, Mark>>,
    marks_from: Option<(Arc<[Mark]>, Option<String>)>,
    /// Each joined item's entry, so a mark on it shows on the message it was joined into.
    joined_into: HashMap<String, String>,
    /// The older days show, not folded behind one row.
    unfold: bool,
    /// When the bot side's newest message was sent the last time the chat was at its end, for the "N new messages" pill.
    seen: i64,
    /// The list showed its end at the last render.
    at_end: bool,
    /// The jump-down button fading in while the owner is scrolled up.
    down: Option<crate::glide::Glide>,
    /// A message to jump to once the rows that hold it are made.
    jump: Option<String>,
    /// The long messages shown whole, and the hand-off lines opened to their brief, by id.
    pub(crate) open: HashSet<String>,
    /// What the owner attached to the next message.
    attached: Vec<crate::board::DraftFile>,
    pub(crate) images: attach::Images,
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
    pub(crate) proofs: proof::Proofs,
    /// Where each open question's pages stand, by request id.
    pub(crate) wizards: HashMap<String, crate::inbox::question::Wizard>,
    /// The questions answered or skipped here, by request id, so a second press sends nothing.
    pub(crate) answered: HashSet<String>,
    /// The open question card's, so keys 1–9 answer it once clicked.
    pub(crate) question_focus: FocusHandle,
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
            input_h: Rc::new(Cell::new(0.)),
            one_line_h: 0.,
            pill_h: Rc::new(Cell::new(0.)),
            pill_glide: None,
            rest_pill_h: 0.,
            stacked: false,
            rows: Rc::new(Vec::new()),
            made: None,
            entries: Rc::new(Vec::new()),
            sent: Vec::new(),
            reply: None,
            marks: Rc::default(),
            marks_from: None,
            joined_into: HashMap::new(),
            unfold: false,
            seen: 0,
            at_end: true,
            down: None,
            jump: None,
            open: HashSet::new(),
            attached: Vec::new(),
            images: attach::Images::default(),
            copied: None,
            menu: None,
            pick: 0,
            hidden_suggestions: HashSet::new(),
            library: false,
            lit: None,
            paged_at: None,
            placeholder_for: None,
            proofs: proof::Proofs::default(),
            wizards: HashMap::new(),
            answered: HashSet::new(),
            question_focus: cx.focus_handle(),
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

    pub(crate) fn reactions(&self, id: &str) -> &[String] {
        self.marks.get(id).map_or(&[], |m| m.reactions.as_slice())
    }

    /// Rebuilds the marks by message id when the bot's `bot.marks` or its live chat changed.
    fn set_marks(&mut self, marks: Option<&Vec<Mark>>, live: Option<&str>) {
        let marks: Arc<[Mark]> = marks.map_or_else(|| Arc::from([]), |m| m.as_slice().into());
        let from = (marks, live.map(str::to_string));
        if self.marks_from.as_ref() == Some(&from) {
            return;
        }
        let mut marks: HashMap<String, Mark> = HashMap::new();
        for m in from.0.iter() {
            let id = crate::bots::history::unread_item(live, &m.agent_id, &m.item_id);
            let id = self.joined_into.get(&id).cloned().unwrap_or(id);
            match marks.get_mut(&id) {
                Some(had) => {
                    had.reactions.extend(m.reactions.iter().cloned());
                    had.pinned |= m.pinned;
                }
                None => {
                    marks.insert(id, m.clone());
                }
            }
        }
        self.marks = Rc::new(marks);
        self.marks_from = Some(from);
    }

    /// A newly shown bot starts with no reply, menu, highlight or unfolded days from the last one.
    pub(crate) fn leave(&mut self) {
        (self.reply, self.menu, self.lit, self.paged_at, self.jump) = (None, None, None, None, None);
        (self.unfold, self.seen) = (false, 0);
        self.sent.clear();
        self.attached.clear();
    }

    /// The "N new messages" pill's count: what the bot said since the chat was last at its end, which it is again now.
    fn unseen(&mut self) -> usize {
        // `is_scrolled_to_end` knows nothing while any row is unmeasured, which a long chat always has; the offset does.
        let at_end = self.list.max_offset_for_scrollbar().y + self.list.scroll_px_offset_for_scrollbar().y < px(2.);
        self.at_end = at_end;
        if at_end {
            self.seen = logic::newest(&self.rows);
        }
        logic::news(&self.rows, self.seen)
    }

    pub(crate) fn capture_row(&self, id: &str, cx: &mut Context<Desktop>) {
        let item_ix = self.rows.iter().position(|r| r.key() == id).unwrap_or_else(|| panic!("missing bot chat row {id}"));
        self.list.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) });
        cx.notify();
    }

    fn light(&mut self, id: &str, cx: &mut Context<Desktop>) -> bool {
        let Some(ix) = self.rows.iter().position(|r| r.key() == id) else { return false };
        self.list.scroll_to_reveal_item(ix);
        self.lit = Some((id.to_string(), Instant::now()));
        cx.spawn(async |this, cx| {
            cx.background_executor().timer(LIT_FOR).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        true
    }
}

impl Desktop {
    /// The entries of `bot`'s chat, refolded when its timeline, history or workers moved.
    fn bot_chat_rows(&mut self, bot: &BotInfo, agent: Option<&str>, cx: &mut Context<Self>) {
        let merged = agent.and_then(|a| self.bot_chat_items(a));
        let revision = match (&merged, agent) {
            (Some((r, _)), _) => *r,
            (None, Some(a)) => self.agents.revision(a),
            (None, None) => 0,
        };
        let delegations = agent.map_or(&[][..], |a| self.agents.delegations.of(a));
        let shape = delegations.iter().map(|d| d.created_at as usize).sum::<usize>() + delegations.len();
        let divider = self.bot_divider(&bot.id);
        let live = self.live_chat(bot);
        self.bot_screens.chat.set_marks(self.agents.bots.marks.get(&bot.id), live.as_deref());
        let working = agent.and_then(|a| self.agents.get(a)).is_some_and(|a| a.status == "working");
        let chat = &self.bot_screens.chat;
        let key = (agent.unwrap_or_default().to_string(), revision, shape, divider.clone(), chat.sent.len(), chat.unfold, working);
        if chat.made.as_ref() == Some(&key) {
            return;
        }
        let items = match &merged {
            Some((_, items)) => &items[..],
            None => agent.and_then(|a| self.agents.timelines.get(a)).map_or(&[][..], Vec::as_slice),
        };
        let mut entries = thread::fold(items, delegations);
        if working {
            // The reply still being written shows whole once the turn ends, as one step of the chat, not one per chunk;
            // the status over the composer says the bot is at it meanwhile.
            entries.retain(|e| !matches!(e.kind, Kind::Bot { live: true, .. }));
        } else {
            for e in &mut entries {
                if let Kind::Bot { live, .. } = &mut e.kind {
                    *live = false;
                }
            }
        }
        let joined_into: HashMap<String, String> = entries.iter().flat_map(|e| e.joined.iter().map(|j| (j.clone(), e.id.clone()))).collect();
        let chat = &mut self.bot_screens.chat;
        if chat.joined_into != joined_into {
            chat.joined_into = joined_into;
            chat.marks_from = None;
            chat.set_marks(self.agents.bots.marks.get(&bot.id), live.as_deref());
        }
        chat.sent.retain(|(t, from)| !entries.iter().skip(*from).any(|e| matches!(&e.kind, Kind::Owner { text, .. } if text.trim() == t.trim())));
        let key = (key.0, key.1, key.2, key.3, chat.sent.len(), key.5, key.6);
        let sending = logic::unsent(&chat.sent, &entries);
        let mut rows = logic::rows(&entries, &sending, divider.as_deref(), crate::util::now_ms(), chat.unfold);
        if working {
            rows.push(Row::Typing);
        }
        chat.entries = Rc::new(entries);
        chat.set_rows(rows);
        chat.made = Some(key);
        if let Some(id) = chat.jump.take()
            && !chat.light(&id, cx)
        {
            chat.jump = Some(id);
        }
    }

    /// The chat of `bot` under the floating title: its rows in the centred column, then the composer.
    pub(crate) fn bot_chat_view(&mut self, bot: &BotInfo, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let agent = self.live_chat(bot);
        self.ask_bot_history();
        self.mark_bot_read();
        self.bot_chat_rows(bot, agent.as_deref(), cx);
        self.page_older_at_top(agent.as_deref());
        let chat = &self.bot_screens.chat;
        let pane = chat.pane.clone();
        let rows = list(chat.list.clone(), cx.processor(|this: &mut Desktop, ix: usize, _, cx| this.bot_chat_row(ix, cx)))
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .flex_grow(1.)
            .size_full();
        let empty = chat.rows.is_empty();
        let body = if empty { self.bot_chat_empty(bot, cx).into_any_element() } else { rows.into_any_element() };
        let menu = self.bot_chat_menu(bot, cx);
        let unseen = self.bot_screens.chat.unseen();
        let composer = self.bot_composer(bot, agent.as_deref(), unseen, window, cx);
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
            .child(crate::chat::composer::drop_zone(
                cx.listener(|this, paths: &ExternalPaths, _, cx| this.bot_attach(paths.paths().iter().cloned().map(crate::board::DraftFile::Path), cx)),
            ))
            .children(menu)
            .children(self.lightbox_view(window, cx))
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

    /// Pages in what came before once the list's first row shows, unless older days are folded there.
    fn page_older_at_top(&mut self, agent: Option<&str>) {
        let chat = &mut self.bot_screens.chat;
        let top = chat.list.logical_scroll_top();
        let n = chat.rows.len();
        if n == 0 || matches!(chat.rows.first(), Some(Row::Earlier(_))) || top.item_ix != 0 || top.offset_in_item > px(1.) || chat.paged_at == Some(n) {
            return;
        }
        chat.paged_at = Some(n);
        if let Some(agent) = agent {
            self.chat_reached_top(agent);
        }
    }

    /// Sends the composer's text and files, or `said` (a suggestion chip), to the shown bot's live chat. A reply names
    /// what it answers; a quote puts it above the text.
    pub(crate) fn bot_send(&mut self, said: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        let Some(agent) = self.live_chat(&bot) else { return };
        let chip = said.is_some();
        let typed = said.unwrap_or_else(|| self.bot_screens.chat.input.read(cx).value().to_string());
        let files = !chip && !self.bot_screens.chat.attached.is_empty();
        if typed.trim().is_empty() && !files {
            return;
        }
        if !chip && !files && self.bot_screens.chat.reply.is_none() && self.bot_type_answer(&agent, typed.trim(), cx) {
            self.bot_screens.chat.input.update(cx, |s, cx| s.set_value("", window, cx));
            cx.notify();
            return;
        }
        let reply = self.bot_screens.chat.reply.take();
        let (text, to) = match &reply {
            Some(r) if r.quote => (logic::with_quote(typed.trim(), Some(&r.text)), None),
            Some(r) => (typed.trim().to_string(), crate::bots::history::item_of(Some(&agent), &r.id)),
            None => (typed.trim().to_string(), None),
        };
        let chat = &mut self.bot_screens.chat;
        chat.sent.push((text.clone(), chat.entries.len()));
        chat.made = None;
        chat.input.update(cx, |s, cx| s.set_value("", window, cx));
        // The list lays out before the composer measures itself, so the new row's room under it would be the sent
        // draft's for a frame and the chat would overshoot, then snap back.
        if chat.rest_pill_h > 0. {
            chat.composer_h.set(chat.composer_h.get() - chat.pill_h.get() + chat.rest_pill_h);
        }
        chat.list.scroll_to_end();
        let queue = self.agents.get(&agent).is_some_and(|a| a.status == "working") && self.agents.holds_queue(&agent);
        if files {
            self.bot_send_files(agent, text, queue, to, window, cx);
        } else {
            self.outbox.prompt_bot(&agent, &text, queue, to.as_ref().map(|(a, i)| (a.as_str(), i.as_str())), &[]);
        }
        cx.notify();
    }

    /// Sends a message again as it was first sent, its files already with pocketd, leaving the composer as it is.
    pub(crate) fn bot_resend(&mut self, text: &str, to: Option<&(String, String)>, files: &[String], cx: &mut Context<Self>) {
        let Some(agent) = self.shown_bot().and_then(|b| self.live_chat(&b)) else { return };
        let chat = &mut self.bot_screens.chat;
        chat.sent.push((text.to_string(), chat.entries.len()));
        chat.made = None;
        chat.list.scroll_to_end();
        let queue = self.agents.get(&agent).is_some_and(|a| a.status == "working") && self.agents.holds_queue(&agent);
        self.outbox.prompt_bot(&agent, text, queue, to.map(|(a, i)| (a.as_str(), i.as_str())), files);
        cx.notify();
    }

    pub(crate) fn bot_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(agent) = self.shown_bot().and_then(|b| self.live_chat(&b)) {
            self.outbox.interrupt(&agent);
        }
        cx.notify();
    }

    /// Scrolls to message `id` and lights it; one in a folded day unfolds them first, and one not loaded yet does nothing.
    pub(crate) fn bot_jump(&mut self, id: &str, cx: &mut Context<Self>) {
        let chat = &mut self.bot_screens.chat;
        if !chat.light(id, cx) && chat.entries.iter().any(|e| e.id == id) {
            chat.unfold = true;
            chat.jump = Some(id.to_string());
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
