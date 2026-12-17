//! One row of the bot chat: a day line, the "New messages" line, a line saying what happened, a card, or a message
//! with its hover tools and right-click menu; and the menus those open.

use super::logic::{self, Row, Run};
use super::text::{Ctx, Follow, LINE, SIZE};
use super::{Menu, Reply};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::ItemFile;
use agents::bots::BotInfo;
use agents::bots::thread::{Entry, Kind, Quote, Via};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Duration;
use theme::{R_POPOVER, Token, icon};
use ui::Look;

/// How much of the column a bot's bubble may take.
const BOT_W: f32 = 0.65;
const OWNER_PAD: f32 = 9.;
const ROW_PAD: f32 = 5.;
const JOIN_GAP: f32 = 4.;

pub(super) fn send_shift(text: &str, joined: bool, freed: f32) -> f32 {
    let padding = OWNER_PAD * 2. + if joined { JOIN_GAP } else { ROW_PAD * 2. };
    (text.lines().count() as f32 * LINE + padding - freed).clamp(0., LINE + padding)
}

/// The toolbar floats over the chat's first rows.
pub(super) const TOP: f32 = 68.;

/// A row's place in the centred column.
pub(super) fn column(inner: impl IntoElement) -> Div {
    div().w_full().px(px(16.)).child(inner)
}

/// A line of `text` with `**bold**` parts in `TEXT`.
pub(super) fn bolded(text: &str, size: f32, colour: Token) -> Div {
    let parts = text.split("**").enumerate().filter(|(_, p)| !p.is_empty()).map(|(i, p)| {
        let s = div().child(p.replace('`', ""));
        if i % 2 == 1 { s.text_color(TEXT).font_weight(FontWeight::SEMIBOLD) } else { s }
    });
    div().flex().flex_wrap().text_size(px(size)).text_color(colour).children(parts.collect::<Vec<_>>())
}

/// A centred line with an icon: what happened in the chat.
pub(super) fn act(icon_name: &str, text: &str) -> Div {
    column(
        div().px(px(16.)).py(px(3.)).flex().justify_center().items_center().gap(px(8.)).child(icon(icon_name, 13., TEXT_4)).child(bolded(text, 12.5, TEXT_3)),
    )
}

fn day(text: &str) -> Div {
    column(div().mt(px(14.)).mb(px(6.)).flex().justify_center().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(TEXT_2).child(text.to_string()))
}

fn new_messages() -> Div {
    let line = div().flex_1().h(px(1.)).bg(Hsla::from(FAILED).opacity(0.4));
    column(
        div()
            .mt(px(14.))
            .mb(px(6.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(FAILED).child("New messages"))
            .child(line),
    )
}

/// What a message's text quotes: its leading `> ` lines, and the rest.
fn quoted(text: &str) -> (Option<String>, &str) {
    let mut end = 0;
    let mut quote = Vec::new();
    for line in text.split_inclusive('\n') {
        match line.strip_prefix("> ") {
            Some(q) => {
                quote.push(q.trim_end());
                end += line.len();
            }
            None => break,
        }
    }
    if quote.is_empty() { (None, text) } else { (Some(quote.join(" ")), text[end..].trim_start()) }
}

fn replied(id: &str, text: &str, to: Option<String>, ink: Token, cx: &mut Context<Desktop>) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("{id}-replied")))
        .max_w_full()
        .mb(px(6.))
        .px(px(8.))
        .py(px(2.))
        .border_l(px(2.))
        .border_color(ink)
        .text_size(px(12.))
        .line_height(px(16.))
        .when(to.is_some(), |d| d.cursor_pointer())
        .child(div().min_w_0().truncate().child(text.to_string()))
        .when_some(to, |d, to| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_jump(&to, cx))))
}

/// A bubble's corners: `r` all round, but 6 where it hugs the message before or after it on side `left`.
fn corners(d: Div, r: f32, run: Run, left: bool) -> Div {
    let tight = px(6.);
    let d = d.rounded(px(r));
    match (left, run.join, run.lead) {
        (true, j, l) => d.when(j, |d| d.rounded_tl(tight)).when(l, |d| d.rounded_bl(tight)),
        (false, j, l) => d.when(j, |d| d.rounded_tr(tight)).when(l, |d| d.rounded_br(tight)),
    }
}

fn typing(bot: &BotInfo, label: String, still: bool) -> Div {
    let tint = Look::decode(&bot.avatar).body.tint();
    let dot = |i: usize| {
        let dot = div().size(px(6.)).rounded_full().bg(tint);
        if still {
            return dot.into_any_element();
        }
        dot.with_animation(("bot-typing-dot", i), Animation::new(Duration::from_millis(1000)).repeat_synced().with_max_fps(20.), move |d, t| {
            let phase = (t - i as f32 * 0.15).rem_euclid(1.);
            let x = 1. - (phase * 2. - 1.).abs();
            let k = x * x * (3. - 2. * x);
            d.relative().top(px(-2. * k)).opacity(0.5 + 0.5 * k)
        })
        .into_any_element()
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(14.))
        .child(div().flex_none().flex().gap(px(4.)).children((0..3).map(dot)))
        .child(div().flex_1().min_w_0().child(crate::chat::shimmer::live_shimmer("bot-activity", label, still)))
}

/// The "Stopped" chip under a turn that was stopped.
fn stopped_chip() -> Div {
    div().mt(px(4.)).flex().items_center().gap(px(4.)).text_size(px(11.5)).text_color(TEXT_3).child(icon("stop", 10., TEXT_3)).child("Stopped")
}

impl Desktop {
    pub(super) fn bot_chat_row(&mut self, ix: usize, shift: f32, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.bot_screens.chat.rows.clone();
        let Some(bot) = self.shown_bot() else { return div().into_any_element() };
        let Some(row) = rows.get(ix) else { return div().into_any_element() };
        let el = match row {
            Row::Day(d) | Row::Time(d) => day(d),
            Row::Earlier(n) => self.bot_earlier(*n, cx),
            Row::NewMessages => new_messages(),
            Row::WelcomeTime(text) => day(text).pb(px(11.)),
            Row::Role => self.role_card(&bot, cx),
            Row::RoleAnswer(answer) => column(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .text_size(px(13.))
                    .text_color(TEXT_2)
                    .child(icon("check", 16., SUCCESS_TEXT))
                    .child(div().flex_1().truncate().child(answer.clone())),
            ),
            Row::Typing { active } => {
                let mut line = div().px(px(16.)).h(px(40.)).flex().flex_col().justify_center();
                if *active && let Some(activity) = self.bot_screens.chat.activity.get(&bot.id) {
                    let report = self.live_chat(&bot).and_then(|id| self.agents.get(&id)).map_or("", |a| a.activity.as_str());
                    if let Some(label) = activity.label(report) {
                        line = line.child(typing(&bot, label, cx.reduce_motion()));
                    }
                }
                column(line)
            }
            Row::Entry(e, run) => self.bot_entry(&bot, e, *run, cx),
        };
        let last = ix + 1 == rows.len();
        let el = el
            .when(ix == 0, |d| d.pt(px(TOP)))
            .when(!last && shift > 0., |d| d.relative().top(px(shift)))
            .when(last, |d| d.pb(px(self.bot_screens.chat.composer_h.get() - super::composer::TUCK + 16.)));
        div().w_full().flex().justify_center().child(div().w_full().max_w(self.bot_column()).child(el)).into_any_element()
    }

    /// The chat column's width, from the list's last layout; the whole pane until it has one.
    pub(super) fn bot_column(&self) -> Length {
        let pane = self.bot_screens.chat.pane.get();
        if pane > 0. { px(logic::column_width(pane)).into() } else { relative(1.).into() }
    }

    pub(super) fn bot_text_ctx(&self, bot: &BotInfo, target: &str, cx: &mut Context<Self>) -> Ctx {
        let bots = self.agents.bots.bots.iter().map(|b| (b.id.clone(), b.name.clone(), Look::decode(&b.avatar))).collect();
        let home = self.live_chat(bot);
        let repo = home.and_then(|a| self.agents.delegations.of(&a).iter().find_map(|d| d.pr.as_ref().map(|p| p.repo.clone())));
        let this = cx.entity().downgrade();
        let target = target.to_owned();
        let follow: Follow = Arc::new(move |url, label, window, cx| {
            if let Some(id) = url.strip_prefix("bot:") {
                let id = id.to_string();
                this.update(cx, |d, cx| d.open_bot(&id, window, cx)).ok();
            } else if url.starts_with("http") {
                if let Some(label) = label {
                    this.update(cx, |d, cx| d.bot_link_menu(&target, url, label, window, cx)).ok();
                } else {
                    cx.open_url(url);
                }
            }
        });
        Ctx { bots, repo, follow, copied: self.bot_screens.chat.copied_key() }
    }

    /// "Messaged <bot> 10:43 AM": a bot this one made, folded; open, the first message it sent it.
    fn bot_messaged(&mut self, id: &str, at: i64, bot_id: &str, name: &str, text: &str, cx: &mut Context<Self>) -> Div {
        let (name, look) = self.bot_face(bot_id).unwrap_or_else(|| (name.to_string(), Look::decode("")));
        let open = self.bot_screens.chat.open.contains(id);
        let key = id.to_string();
        let toggle = div()
            .id(SharedString::from(format!("{id}-messaged")))
            .size(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(FILL_3))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 12., TEXT_3))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let open = &mut this.bot_screens.chat.open;
                if !open.remove(&key) {
                    open.insert(key.clone());
                }
                cx.notify();
            }));
        let line = div()
            .px(px(16.))
            .py(px(3.))
            .flex()
            .justify_center()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.5))
            .child(div().text_color(TEXT_3).child("Messaged"))
            .child(ui::mascot(look, 14., ui::Mood::Idle))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(TEXT_2).child(name))
            .child(div().text_color(TEXT_4).child(logic::clock_12(at)))
            .child(toggle);
        let message = open.then(|| {
            div().px(px(16.)).pt(px(4.)).pb(px(6.)).flex().flex_col().gap(px(6.)).child(div().text_size(px(12.)).text_color(TEXT_3).child("New bot")).child(
                div()
                    .px(px(13.))
                    .py(px(10.))
                    .rounded(px(16.))
                    .bg(BOT_BUBBLE)
                    .shadow(vec![ui::ring(SEPARATOR, 0.5)])
                    .text_size(px(13.5))
                    .line_height(px(21.))
                    .text_color(TEXT_BODY)
                    .child(text.to_string()),
            )
        });
        column(div().flex().flex_col().child(line).children(message))
    }

    /// A bot of the roster, by id: its name and look.
    pub(super) fn bot_face(&self, id: &str) -> Option<(String, Look)> {
        self.agents.bots.bot(id).map(|b| (b.name.clone(), Look::decode(&b.avatar)))
    }

    fn bot_earlier(&self, n: usize, cx: &mut Context<Self>) -> Div {
        let label = format!("Show {n} earlier {}", if n == 1 { "day" } else { "days" });
        column(
            div().pt(px(4.)).pb(px(8.)).flex().justify_center().child(
                div()
                    .id("bot-earlier")
                    .h(px(26.))
                    .px(px(10.))
                    .rounded(px(13.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(12.5))
                    .text_color(TEXT_2)
                    .hover(|s| s.bg(FILL_2).text_color(TEXT))
                    .cursor_pointer()
                    .child(icon("chevron-down", 12., TEXT_3))
                    .child(label)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.bot_screens.chat.unfold = true;
                        cx.notify();
                    })),
            ),
        )
    }

    fn bot_entry(&mut self, bot: &BotInfo, e: &Entry, run: Run, cx: &mut Context<Self>) -> Div {
        match &e.kind {
            Kind::Owner { text, reply, files } => self.bot_owner_message(bot, &e.id, text, reply.as_ref(), files, run, cx),
            Kind::Bot { text, via, stopped, .. } => self.bot_message(bot, e, text, via.as_ref(), *stopped, run, cx),
            Kind::Act { icon, text } => act(icon, text),
            Kind::NewChat => day(&format!("New chat · {}", logic::day(e.at, crate::util::now_ms()))),
            Kind::StoppedBy { bot: by } => {
                let (name, look) = self.bot_face(by).unwrap_or_else(|| ("A bot".into(), Look::decode("")));
                column(
                    div().px(px(16.)).py(px(3.)).flex().justify_center().items_center().gap(px(8.)).child(ui::mascot(look, 14., ui::Mood::Idle)).child(bolded(
                        &format!("**{name}** stopped this"),
                        12.5,
                        TEXT_3,
                    )),
                )
            }
            Kind::Messaged { bot_id, name, text } => self.bot_messaged(&e.id, e.at, bot_id, name, text, cx),
            Kind::HandOff { task_id, to, brief, state, started_at } => self.bot_handoff(bot, &e.id, task_id, to, brief, state, *started_at, cx),
            _ => column(div().px(px(16.)).py(px(6.)).child(self.bot_card(bot, e, cx))),
        }
    }

    /// The hover tools beside a bubble, on its inner side: Reply, and More with Copy. The owner's read More then Reply.
    fn bot_tools(&self, bot: &BotInfo, id: &str, text: &str, mine: bool, cx: &mut Context<Self>) -> Div {
        let group = SharedString::from(format!("bot-msg-{id}"));
        let button = |name: &str, glyph: &str| {
            div()
                .id(SharedString::from(format!("{id}-tool-{name}")))
                .size(px(28.))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(FILL_3))
                .child(icon(glyph, if name == "reply" { 19. } else { 16. }, TEXT_2))
        };
        let mid = id.to_string();
        let who = if mine { "You".to_string() } else { bot.name.clone() };
        let reply = Reply { id: mid.clone(), who, text: logic::excerpt(text, 120) };
        let reply = button("reply", "reply-back").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.bot_set_reply(reply.clone(), window, cx)));
        let showing_more = matches!(&self.bot_screens.chat.menu, Some(Menu::Message { id: m, .. }) if m == id);
        let more = ui::popover_trigger(
            button("more", "more"),
            showing_more,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                this.bot_screens.chat.menu = Some(Menu::Message { id: mid.clone(), at: e.position + point(px(-70.), px(22.)) });
                cx.notify();
            }),
        );
        let row = div().flex_none().flex().items_center();
        let row = if mine { row.child(more).child(reply) } else { row.child(reply).child(more) };
        row.when(!showing_more, |d| d.invisible().group_hover(group, |s| s.visible()))
    }

    /// The frame every message shares: hover group, the lit flash and right-click menu; a message that hugs the one
    /// before sits close under it.
    fn bot_frame(&self, id: &str, col: Div, run: Run, cx: &mut Context<Self>) -> Div {
        let mid = id.to_string();
        let lit = self.bot_screens.chat.is_lit(id);
        column(
            div()
                .id(SharedString::from(format!("bot-msg-frame-{id}")))
                .group(SharedString::from(format!("bot-msg-{id}")))
                .relative()
                .w_full()
                .px(px(16.))
                .pt(px(if run.join { JOIN_GAP } else { ROW_PAD }))
                .pb(px(if run.lead { 0. } else { ROW_PAD }))
                .rounded(px(16.))
                .when(lit, |d| d.bg(ACCENT_TINT))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                        if !gpui_kit::base::TextSelection::selected_text(window, cx).trim().is_empty() {
                            return;
                        }
                        this.bot_screens.chat.menu = Some(Menu::Message { id: mid.clone(), at: e.position });
                        cx.notify();
                    }),
                )
                .child(col),
        )
    }

    #[expect(clippy::too_many_arguments, reason = "a message's parts, each drawn once")]
    fn bot_owner_message(&mut self, bot: &BotInfo, id: &str, text: &str, reply: Option<&Quote>, files: &[ItemFile], run: Run, cx: &mut Context<Self>) -> Div {
        let (fill, ink) = owner_colors(&bot.avatar);
        let (quote, body) = if reply.is_some() { (None, text) } else { quoted(text) };
        let pill = match reply {
            Some(q) => Some(replied(id, &q.snippet, Some(q.id.clone()), ink, cx)),
            None => quote.map(|q| replied(id, &q, None, ink, cx)),
        };
        let sending = id.starts_with("sending-");
        let mut tools = (!sending).then(|| self.bot_tools(bot, id, body, true, cx));
        let beside = |el: Div, tools: Option<Div>| div().w_full().flex().justify_end().items_center().gap(px(4.)).children(tools).child(el);
        let bubble = (!body.is_empty() || pill.is_some()).then(|| {
            let b = corners(div().min_w_0().max_w(relative(0.78)), 18., run, false)
                .bg(fill)
                .px(px(14.))
                .py(px(OWNER_PAD))
                .text_size(px(SIZE))
                .line_height(px(LINE))
                .text_color(ink)
                .children(pill)
                .children((!body.is_empty()).then(|| super::text::selectable(id, body.to_string())));
            beside(b, tools.take())
        });
        // No "Sending" line: pocketd echoes the message within a moment, and the line going would drop the chat a step.
        let state = (sending && bot.paused).then(|| {
            div()
                .mt(px(4.))
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(11.5))
                .text_color(TEXT_3)
                .child(icon("clock", 11., TEXT_3))
                .child(format!("Held until you wake {}", bot.name))
        });
        let col = div()
            .flex()
            .flex_col()
            .items_end()
            .children(bubble)
            .children((!files.is_empty()).then(|| beside(self.bot_files(&bot.id, id, files, true, cx), tools.take()).mt(px(8.))))
            .children(state);
        let col = col.when_some(self.bot_screens.chat.rising.get(id), |d, rise| {
            let progress = rise.progress();
            d.when(rise.shift == 0., |d| d.relative().top(px(6. * (1. - progress)))).opacity(progress)
        });
        self.bot_frame(id, col, run, cx)
    }

    #[expect(clippy::too_many_arguments, reason = "a message's parts, each drawn once")]
    fn bot_message(&mut self, bot: &BotInfo, e: &Entry, text: &str, via: Option<&Via>, stopped: bool, run: Run, cx: &mut Context<Self>) -> Div {
        let id = e.id.clone();
        let head = match via {
            Some(Via::Wake(name)) => Some(div().flex().items_center().gap(px(4.)).text_color(TEXT_2).child(icon("clock", 12., TEXT_2)).child(name.clone())),
            Some(Via::HandOff(from)) => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_color(TEXT_2)
                    .child(icon("corner-down-right", 12., TEXT_2))
                    .child(format!("{from} handed this to you")),
            ),
            Some(Via::Report(from)) => {
                let (name, look) = self.bot_face(from).unwrap_or_else(|| ("A bot".into(), Look::decode("")));
                Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(ui::mascot(look, 18., ui::Mood::Idle))
                        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(name)),
                )
            }
            None => None,
        };
        let head = head.map(|h| div().min_h(px(18.)).flex().items_center().gap(px(7.)).text_size(px(12.)).child(h));
        let ctx = self.bot_text_ctx(bot, &bot.id, cx);
        let body = self.bot_text(&id, text, &ctx, cx);
        let bubble = corners(div().min_w_0().max_w(relative(BOT_W)), 16., run, true)
            .px(px(13.))
            .py(px(10.))
            .bg(BOT_BUBBLE)
            .shadow(vec![ui::ring(SEPARATOR, 0.5)])
            .child(body);
        let tools = self.bot_tools(bot, &id, text, false, cx);
        let line = div().w_full().flex().items_center().gap(px(4.)).child(bubble).child(tools);
        let col = div().flex().flex_col().items_start().gap(px(8.)).children(head).child(line).children(stopped.then(stopped_chip));
        self.bot_frame(&id, col, run, cx)
    }

    /// The menu open over the chat: a message's, or the composer's +.
    pub(super) fn bot_chat_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.bot_screens.chat.menu.clone()?;
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.bot_screens.chat.menu = None;
            cx.notify();
        });
        let (at, el): (Point<Pixels>, AnyElement) = match menu {
            Menu::Message { id, at } => {
                let chat = &self.bot_screens.chat;
                let entry = chat.entries.iter().chain(&chat.sent).find(|e| e.id == id).cloned();
                let text = match entry.map(|e| e.kind) {
                    Some(Kind::Owner { text, .. }) => quoted(&text).1.to_string(),
                    Some(Kind::Bot { text, .. }) => text,
                    _ => String::new(),
                };
                let rows = vec![
                    ui::menu_row("bot-msg-copy", "copy", "Copy", None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                            this.bot_screens.chat.menu = None;
                            cx.notify();
                        }))
                        .into_any_element(),
                ];
                let list = ui::pop(div().occlude().w(px(140.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col()).children(rows).on_mouse_down_out(close);
                (at, list.into_any_element())
            }
            Menu::Plus { at } => {
                let insert = |ch: &'static str| {
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let chat = &mut this.bot_screens.chat;
                        chat.menu = None;
                        chat.input.update(cx, |s, cx| {
                            let v = s.value().to_string();
                            let sep = if v.is_empty() || v.ends_with(' ') { "" } else { " " };
                            s.set_value(format!("{v}{sep}{ch}"), window, cx);
                            s.focus(window, cx);
                        });
                        cx.notify();
                    })
                };
                let rows = vec![
                    ui::menu_row("bot-plus-attach", "paperclip", "Attach images or files", None)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.bot_pick_files(window, cx)))
                        .into_any_element(),
                    ui::menu_row("bot-plus-mention", "comment", "Mention a bot", Some("@")).on_click(insert("@")).into_any_element(),
                    ui::menu_row("bot-plus-commands", "prompt", "Commands", Some("/")).on_click(insert("/")).into_any_element(),
                    ui::menu_divider().into_any_element(),
                    ui::menu_row("bot-plus-auto", "clock", "Add an automation", None)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.bot_screens.chat.menu = None;
                            this.change_tab(crate::bots::tab::Tab::Automations, cx);
                        }))
                        .into_any_element(),
                ];
                let list = ui::pop(div().occlude().w(px(220.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col()).children(rows).on_mouse_down_out(close);
                (at - point(px(0.), px(186.)), list.into_any_element())
            }
        };
        Some(
            deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(ui::menu_in("bot-chat-menu-in", div().child(el))))
                .with_priority(2)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{owner_colors_at, send_shift};

    #[test]
    fn sending_moves_only_the_room_not_freed_by_the_composer() {
        assert_eq!(send_shift("hi", false, 0.), 52.);
        assert_eq!(send_shift("again", true, 0.), 46.);
        assert_eq!(send_shift("one\ntwo\nthree", false, 80.), 20.);
        assert_eq!(send_shift("hi", false, 80.), 0.);
    }

    #[test]
    fn owner_messages_match_the_bot_and_keep_text_legible() {
        for body in ui::Body::ALL.into_iter().chain([ui::Body::Ink, ui::Body::Sky, ui::Body::Moss]) {
            let avatar = ui::Look { body, ..Default::default() }.encode();
            let (fill, ink) = owner_colors_at(&avatar, 4.5);
            assert_eq!(fill.pick(false), (body.hex() << 8) | 0xff);
            assert_eq!(ink.pick(true), 0xffffffff);
            for (min, (fill, ink)) in [(4.5, (fill, ink)), (7., owner_colors_at(&avatar, 7.))] {
                for dark in [false, true] {
                    assert!(matches!(ink.pick(dark), 0x000000ff | 0xffffffff));
                    assert!(theme::contrast::ratio(ink.pick(dark), fill.pick(dark)) >= min);
                }
            }
        }
    }
}
