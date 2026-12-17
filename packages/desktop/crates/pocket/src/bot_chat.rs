mod ask;
mod attach;
mod cards;
mod composer;
pub(crate) mod logic;
mod merge;
mod message;
pub(crate) mod pixels;
pub(crate) mod proof;
pub(crate) mod proposal;
mod question;
pub(crate) mod review;
mod text;
pub(crate) mod threads;
mod tray;
mod workers;

pub(crate) use workers::{earlier as worker_earlier, tag as worker_tag, tag_pill as worker_tag_pill};

use crate::bots::colors::*;
use crate::composer::quotes::{self, HeldQuote};
use crate::desktop::Desktop;
use crate::lightbox::Gallery as _;
use agents::bots::BotInfo;
use agents::bots::thread::{self, Entry, Kind, Quote};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use logic::Row;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What a reply over the composer points at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reply {
    pub id: String,
    pub who: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Menu {
    /// A message's menu, from More or a right-click.
    Message { id: String, at: Point<Pixels> },
    /// The composer's +.
    Plus { at: Point<Pixels> },
}

type RowsKey = (String, u64, usize, Option<String>, usize, bool, bool, bool);

#[derive(Default)]
struct Draft {
    text: String,
    reply: Option<Reply>,
    held: Option<HeldQuote>,
    quotes: Vec<HeldQuote>,
    files: Vec<crate::board::DraftFile>,
    sent: Vec<Entry>,
    after: Option<String>,
}

pub(crate) const BAR_HEIGHT: f32 = 60.;
const RISE: Duration = Duration::from_millis(220);

struct Rise {
    start: Instant,
    shift: f32,
}

impl Rise {
    fn progress(&self) -> f32 {
        let t = self.start.elapsed().as_secs_f32() / RISE.as_secs_f32();
        ui::ease::cubic_bezier(0.3, 0.1, 0.25, 1.)(t.min(1.))
    }
}

pub(crate) struct BotChat {
    drafts: HashMap<String, Draft>,
    activity: HashMap<String, logic::Activity>,
    rising: HashMap<String, Rise>,
    pub(crate) input: Entity<TextareaState>,
    list: ListState,
    showing: String,
    positions: HashMap<String, (String, Pixels, bool)>,
    /// The list's width at its last layout, read before the list renders: its rows can't ask it while it lays them out.
    pane: Rc<Cell<f32>>,
    /// The composer's height at its last paint, as its pill will end its glide: the list runs under it, so its last row
    /// leaves this much room.
    pub(crate) composer_h: Rc<Cell<f32>>,
    /// The composer pill's content height at its last paint, and the height the pill eases to it with.
    pill_h: Rc<Cell<f32>>,
    pill_glide: Option<crate::glide::Glide>,
    /// The pill's content height with nothing typed: what a send returns it to.
    rest_pill_h: f32,
    rows: Rc<Vec<Row>>,
    /// The agent, revision, delegations, divider, unsent count, unfolding and working state the rows were made from.
    made: Option<RowsKey>,
    queued: Vec<agents::queue::Entry>,
    entries: Rc<Vec<Entry>>,
    sent: Vec<Entry>,
    after: Option<String>,
    next_send: usize,
    saving_roles: HashMap<String, (String, String)>,
    pub(crate) reply: Option<Reply>,
    /// The reply's message, typed as a quote token at the head of the composer, as the session composer quotes.
    held: Option<HeldQuote>,
    quotes: Vec<HeldQuote>,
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
    inset_jump: bool,
    /// Expanded hand-offs and permission receipts by entry id.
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
                let chat = &mut this.bot_screens.chat;
                chat.pick = 0;
                quotes::retoken(&chat.input, &chat.quotes, cx);
                if let Some(held) = chat.held.clone() {
                    let typed = chat.input.read(cx).value().to_string();
                    if crate::composer::quotes::named(&typed, std::slice::from_ref(&held)).is_empty() {
                        (chat.reply, chat.held) = (None, None);
                    } else {
                        crate::composer::quotes::retoken(&chat.input, &[held], cx);
                    }
                }
                cx.notify();
            }
            _ => {}
        })];
        let chat = Self {
            drafts: HashMap::new(),
            activity: HashMap::new(),
            rising: HashMap::new(),
            input,
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            showing: String::new(),
            positions: HashMap::new(),
            pane: Rc::new(Cell::new(0.)),
            composer_h: Rc::new(Cell::new(44.)),
            pill_h: Rc::new(Cell::new(0.)),
            pill_glide: None,
            rest_pill_h: 0.,
            rows: Rc::new(Vec::new()),
            made: None,
            queued: Vec::new(),
            entries: Rc::new(Vec::new()),
            sent: Vec::new(),
            after: None,
            next_send: 0,
            saving_roles: HashMap::new(),
            reply: None,
            held: None,
            quotes: Vec::new(),
            unfold: false,
            seen: 0,
            at_end: true,
            down: None,
            jump: None,
            inset_jump: false,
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

    fn switch_to(&mut self, bot: &str, window: &mut Window, cx: &mut App) {
        if self.showing == bot {
            return;
        }
        let text = self.input.read(cx).value().to_string();
        if !text.is_empty() || !self.attached.is_empty() || !self.sent.is_empty() {
            self.drafts.insert(
                self.showing.clone(),
                Draft {
                    text,
                    reply: self.reply.take(),
                    held: self.held.take(),
                    quotes: std::mem::take(&mut self.quotes),
                    files: std::mem::take(&mut self.attached),
                    sent: std::mem::take(&mut self.sent),
                    after: self.after.take(),
                },
            );
        }
        let draft = self.drafts.remove(bot).unwrap_or_default();
        self.reply = draft.reply;
        self.held = draft.held;
        self.quotes = draft.quotes;
        self.attached = draft.files;
        self.input.update(cx, |s, cx| s.set_value(draft.text, window, cx));
        quotes::retoken(&self.input, self.held.as_slice(), cx);
        quotes::retoken(&self.input, &self.quotes, cx);
        self.sent = draft.sent;
        self.after = draft.after;
        self.inset_jump = false;
        (self.menu, self.lit, self.paged_at, self.jump) = (None, None, None, None);
        self.seen = 0;
        self.rising.clear();
        let top = self.list.logical_scroll_top();
        if !self.list.is_following_tail()
            && let Some(row) = self.rows.get(top.item_ix)
        {
            self.positions.insert(self.showing.clone(), (row.key(), top.offset_in_item, self.unfold));
        }
        self.showing = bot.to_owned();
        self.unfold = self.positions.get(bot).is_some_and(|p| p.2);
        self.made = None;
        self.list.set_follow_mode(FollowMode::Tail);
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

    fn send(&mut self, text: &str, reply: Option<Quote>, files: Vec<agents::ItemFile>) -> String {
        if self.sent.is_empty() {
            self.after = logic::last_owner(&self.entries);
        }
        self.next_send += 1;
        let id = format!("sending-{}", self.next_send);
        // Only a full, tail-following chat moves on send. A shrinking draft already frees some room.
        let shift = if self.at_end && self.list.scroll_px_offset_for_scrollbar().y < px(0.) && files.is_empty() {
            let joined = matches!(self.rows.as_slice(), [.., Row::Entry(Entry { kind: Kind::Owner { .. }, .. }, _), Row::Typing { .. }]);
            let freed = (self.pill_h.get() - self.rest_pill_h).max(0.);
            message::send_shift(text, joined, freed)
        } else {
            0.
        };
        self.rising.insert(id.clone(), Rise { start: Instant::now(), shift });
        self.sent.push(Entry { id: id.clone(), seq: 0, at: crate::util::now_ms(), joined: Vec::new(), kind: Kind::Owner { text: text.into(), reply, files } });
        self.made = None;
        self.list.set_follow_mode(FollowMode::Tail);
        id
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
        let viewport = self.list.viewport_bounds();
        let visible = self
            .list
            .bounds_for_item(ix)
            .is_some_and(|b| b.top() >= viewport.top() + px(message::TOP) && b.bottom() <= viewport.bottom() - px(self.composer_h.get()));
        if !visible {
            self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.) });
            // Offscreen rows above the target may have no height until the list prepaints.
            self.inset_jump = ix > 0 && !self.list.laid_out(ix - 1);
            if ix > 0 && !self.inset_jump {
                self.list.scroll_by(-px(message::TOP));
            }
        }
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
        if agent.is_none() && self.bot_screens.chat.made.is_some() {
            return;
        }
        let merged = agent.and_then(|a| self.bot_chat_items(a));
        let revision = match (&merged, agent) {
            (Some((r, _)), _) => *r,
            (None, Some(a)) => self.agents.revision(a),
            (None, None) => 0,
        };
        let groups = agent.map(|a| self.agents.bot_delegations(&bot.id, a)).unwrap_or_default();
        let shape = groups.iter().flat_map(|g| g.iter()).map(|d| d.created_at as usize + 1).sum();
        let divider = self.bot_divider(&bot.id);
        let working = agent.and_then(|a| self.agents.get(a)).is_some_and(|a| a.status == "working");
        let chat = &self.bot_screens.chat;
        let offer = bot.first_run && bot.job.trim().is_empty() && bot.kickoff() == agents::bots::Kickoff::Replied;
        let key = (agent.unwrap_or_default().to_string(), revision, shape, divider.clone(), chat.sent.len(), chat.unfold, working, offer);
        let queued = agent.map_or(&[][..], |id| self.agents.queues.of(id));
        if chat.made.as_ref() == Some(&key) && chat.queued == queued {
            return;
        }
        let items = match &merged {
            Some((_, items)) => &items[..],
            None => agent.and_then(|a| self.agents.timelines.get(a)).map_or(&[][..], Vec::as_slice),
        };
        let combined;
        let delegations = match groups.as_slice() {
            [] => &[][..],
            [only] => *only,
            _ => {
                combined = groups.concat();
                &combined
            }
        };
        let mut entries = thread::fold(items, delegations);
        if working {
            // The reply still being written shows whole once the turn ends, as one step of the chat, not one per chunk;
            // the activity line says the bot is at it meanwhile.
            entries.retain(|e| !matches!(e.kind, Kind::Bot { live: true, .. }));
        } else {
            for e in &mut entries {
                if let Kind::Bot { live, .. } = &mut e.kind {
                    *live = false;
                }
            }
        }
        let chat = &mut self.bot_screens.chat;
        logic::echoes(&mut chat.after, &entries, &mut chat.sent, |from, to| {
            if let Some(rise) = chat.rising.remove(&from) {
                chat.rising.insert(to.to_string(), rise);
            }
        });
        let key = (key.0, key.1, key.2, key.3, chat.sent.len(), key.5, key.6, key.7);
        queued.clone_into(&mut chat.queued);
        let now = crate::util::now_ms();
        let pending = logic::pending_messages(&chat.sent, queued, now);
        let mut rows = logic::rows(&entries, &pending, divider.as_deref(), now, chat.unfold);
        logic::onboarding(&mut rows, offer, crate::util::now_ms());
        let active = working
            || (bot.first_run
                && matches!(bot.kickoff(), agents::bots::Kickoff::Starting | agents::bots::Kickoff::Running)
                && !entries.iter().any(|e| matches!(e.kind, Kind::Bot { .. })));
        let activity = chat.activity.entry(bot.id.clone()).or_default();
        if active {
            if activity.update(items) {
                cx.spawn(async |this, cx| {
                    cx.background_executor().timer(logic::ACTIVITY_DELAY).await;
                    this.update(cx, |_, cx| cx.notify()).ok();
                })
                .detach();
            }
        } else {
            activity.started = None;
        }
        if active || !rows.is_empty() {
            rows.push(Row::Typing { active });
        }
        if let Some((old, ..)) = &chat.made
            && !old.is_empty()
            && Some(old.as_str()) != agent
        {
            if let Some(reply) = &mut chat.reply
                && !reply.id.contains(':')
            {
                reply.id = format!("{old}:{}", reply.id);
            }
            let top = chat.list.logical_scroll_top();
            if !chat.list.is_following_tail()
                && let Some(row) = chat.rows.get(top.item_ix)
            {
                let key = row.key();
                let key = if matches!(row, Row::Entry(..)) && !key.contains(':') { format!("{old}:{key}") } else { key };
                chat.positions.insert(bot.id.clone(), (key, top.offset_in_item, chat.unfold));
            }
        }
        chat.entries = Rc::new(entries);
        chat.set_rows(rows);
        if let Some((key, offset, _)) = chat.positions.get(&bot.id)
            && let Some(item_ix) = chat.rows.iter().position(|r| r.key() == *key)
        {
            chat.list.scroll_to(ListOffset { item_ix, offset_in_item: *offset });
            chat.positions.remove(&bot.id);
        }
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
        self.bot_screens.chat.switch_to(&bot.id, window, cx);
        let rising = &mut self.bot_screens.chat.rising;
        rising.retain(|_, rise| !cx.reduce_motion() && rise.start.elapsed() < RISE);
        let shift = rising.values().map(|rise| rise.shift * (1. - rise.progress())).sum::<f32>();
        if !rising.is_empty() {
            window.request_animation_frame();
        }
        if let Some(id) = agent.as_deref()
            && self.agents.holds_queue(id)
            && self.agents.queues.ask(id)
        {
            self.outbox.queue_list(id);
        }
        self.bot_chat_rows(bot, agent.as_deref(), cx);
        if let Some(id) = self.bot_screens.pane.locate.take() {
            self.locate_attachment(&id, cx);
        }
        self.page_older_at_top(agent.as_deref());
        let chat = &mut self.bot_screens.chat;
        let inset_list = std::mem::take(&mut chat.inset_jump).then(|| chat.list.clone());
        let pane = chat.pane.clone();
        let rows = list(chat.list.clone(), cx.processor(move |this: &mut Desktop, ix: usize, _, cx| this.bot_chat_row(ix, shift, cx)))
            .with_sizing_behavior(ListSizingBehavior::Auto)
            .flex_grow(1.)
            .size_full();
        let empty = chat.rows.is_empty();
        let body = if empty {
            self.bot_chat_empty(bot, cx).into_any_element()
        } else if theme::see_through() {
            crate::chat::below(BAR_HEIGHT, rows).into_any_element()
        } else {
            rows.into_any_element()
        };
        let body = self.bot_selection(&bot.id, body, cx);
        let menu = self.bot_chat_menu(cx);
        let unseen = self.bot_screens.chat.unseen();
        let composer = self.bot_composer(bot, unseen, window, cx);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .on_children_prepainted(move |bounds, window, _| {
                if let Some(list) = &inset_list {
                    list.scroll_by(-px(message::TOP));
                    window.request_animation_frame();
                }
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
            .child(ui::mascot::preview(
                SharedString::from(format!("empty-preview-{}", bot.id)),
                ui::Look::decode(&bot.avatar),
                84.,
                ui::Mood::Idle,
                cx.reduce_motion(),
            ))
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
    /// what it answers.
    pub(crate) fn bot_send(&mut self, said: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        let Some(agent) = self.live_chat(&bot) else { return };
        let chip = said.is_some();
        let chat = &self.bot_screens.chat;
        let typed = said.unwrap_or_else(|| quotes::expanded(&chat.input.read(cx).value(), &chat.quotes));
        let files = !chip && !self.bot_screens.chat.attached.is_empty();
        if typed.trim().is_empty() && !files {
            return;
        }
        self.bot_screens.chat.quotes.clear();
        if !chip && !files && self.bot_screens.chat.reply.is_none() && self.bot_type_answer(&agent, typed.trim(), cx) {
            self.bot_screens.chat.input.update(cx, |s, cx| s.set_value("", window, cx));
            cx.notify();
            return;
        }
        if !chip && !files && self.bot_screens.chat.reply.as_ref().is_some_and(|r| r.id == question::ROLE_ID) && self.bot_screens.chat.rows.contains(&Row::Role)
        {
            self.choose_role(&bot, typed.trim(), cx);
            let chat = &mut self.bot_screens.chat;
            chat.reply = None;
            chat.held = None;
            chat.input.update(cx, |s, cx| s.set_value("", window, cx));
            return;
        }
        let reply = self.bot_screens.chat.reply.take();
        self.bot_screens.chat.held = None;
        let (text, to) = match &reply {
            Some(r) => (typed.trim().to_string(), crate::bots::history::item_of(Some(&agent), &r.id)),
            None => (typed.trim().to_string(), None),
        };
        let chat = &mut self.bot_screens.chat;
        let quote = reply.zip(to.clone()).map(|(r, to)| Quote { id: r.id, snippet: r.text, to });
        let previews = if files { chat.attached.iter().map(|f| agents::ItemFile { name: f.name(), ..Default::default() }).collect() } else { Vec::new() };
        let pending = chat.send(&text, quote, previews);
        chat.input.update(cx, |s, cx| s.set_value("", window, cx));
        // The list lays out before the composer measures itself, so the new row's room under it would be the sent
        // draft's for a frame and the chat would overshoot, then snap back.
        if chat.rest_pill_h > 0. {
            chat.composer_h.set(chat.composer_h.get() - chat.pill_h.get() + chat.rest_pill_h);
        }
        if files {
            self.bot_send_files(agent, text, pending, to, window, cx);
        } else {
            let queue = self.agents.holds_queue(&agent);
            self.outbox.prompt_bot(&agent, &text, queue, to.as_ref().map(|(a, i)| (a.as_str(), i.as_str())), &[]);
        }
        cx.notify();
    }

    pub(crate) fn role_saved(&mut self, request: &str, ok: bool, cx: &mut Context<Self>) {
        let Some((id, role)) = self.bot_screens.chat.saving_roles.remove(request) else {
            return;
        };
        if !ok {
            return;
        }
        let text = format!("{}{role}", logic::ROLE_PREFIX);
        if self.shown_bot().is_some_and(|b| b.id == id) {
            self.bot_resend(&text, None, vec![], cx);
        } else if let Some(agent) = self.agents.bots.bot(&id).and_then(|b| self.live_chat(b)) {
            self.outbox.prompt_bot(&agent, &text, false, None, &[]);
        }
    }

    /// Sends a message again as it was first sent, its files already with pocketd, leaving the composer as it is.
    pub(crate) fn bot_resend(&mut self, text: &str, reply: Option<Quote>, files: Vec<agents::ItemFile>, cx: &mut Context<Self>) {
        let Some(agent) = self.shown_bot().and_then(|b| self.live_chat(&b)) else { return };
        let chat = &mut self.bot_screens.chat;
        let to = reply.as_ref().map(|r| r.to.clone());
        let ids: Vec<_> = files.iter().map(|f| f.file_id.clone()).collect();
        chat.send(text, reply, files);
        let queue = self.agents.holds_queue(&agent);
        self.outbox.prompt_bot(&agent, text, queue, to.as_ref().map(|(a, i)| (a.as_str(), i.as_str())), &ids);
        cx.notify();
    }

    /// Scrolls to message `id` and lights it; one in a folded day unfolds them first, and one not loaded yet does nothing.
    pub(crate) fn locate_attachment(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        if self.bot_screens.chat.entries.iter().any(|e| e.id == id) {
            self.bot_jump(id, cx);
        } else if self.agents.bots.history.get(&bot.id).is_some_and(|h| h.has_older)
            && let Some(agent) = self.live_chat(&bot)
        {
            self.bot_screens.pane.locate = Some(id.to_string());
            self.chat_reached_top(&agent);
        } else {
            self.fail("The original message is no longer available", cx)
        }
    }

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

    pub(crate) fn quote_in_bot(&mut self, target: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.agents.observe_only() || self.overlay.is_some() || self.bot_screens.tab != crate::bots::tab::Tab::Chat {
            return;
        }
        let Some(quote) = crate::add_to_chat::Quote::chat(text) else { return };
        self.chats.select.update(cx, |s, _| s.dismiss());
        gpui_kit::base::TextSelection::clear(window, cx);
        if self.shown_bot().is_some_and(|b| b.id == target) {
            let chat = &mut self.bot_screens.chat;
            chat.menu = None;
            insert_quote(&chat.input, &mut chat.quotes, quote, window, cx);
        } else {
            self.add_thread_selection(target, quote, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn bot_set_reply(&mut self, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        let Some(quote) = crate::add_to_chat::Quote::chat(&reply.text) else { return };
        let held = quotes::HeldQuote { id: quotes::next_id(&[]), quote };
        let chat = &mut self.bot_screens.chat;
        // One reply at a time: a new one takes the old one's token out, and goes where the cursor is, as a quote does.
        if let Some(old) = &chat.held {
            quotes::drop_quote(&chat.input, old, window, cx);
        }
        quotes::type_quote(&chat.input, quotes::token(&held), "", window, cx);
        chat.input.update(cx, |s, cx| s.replace_text_in_range(None, " ", window, cx));
        (chat.reply, chat.held, chat.menu) = (Some(reply), Some(held), None);
        chat.input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }
}

fn insert_quote(input: &Entity<TextareaState>, held: &mut Vec<HeldQuote>, quote: crate::add_to_chat::Quote, window: &mut Window, cx: &mut App) {
    let item = HeldQuote { id: quotes::next_id(held), quote };
    let token = quotes::token(&item);
    held.push(item);
    input.update(cx, |s, cx| s.focus(window, cx));
    quotes::type_quote(input, token, "", window, cx);
}
