//! One row of the bot chat: a day line, the "New messages" line, a line saying what happened, a card, or a message
//! with its hover tools, reactions and right-click menu; and the menus those open.

use super::logic::{self, Row, Run};
use super::text::{Ctx, Follow, LINE, SIZE};
use super::{Menu, Reply};
use crate::desktop::Desktop;
use agents::ItemFile;
use agents::bots::BotInfo;
use agents::bots::thread::{Entry, Kind, Quote, Via};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Duration;
use theme::*;
use ui::Look;

pub(super) const EMOJI: [&str; 6] = ["👍", "❤️", "🎉", "👀", "✅", "🙏"];
/// The toolbar floats over the chat's first rows.
const TOP: f32 = 68.;

/// A row's place in the centred column.
pub(super) fn column(inner: impl IntoElement) -> Div {
    div().w_full().px(px(16.)).child(inner)
}

fn luma(h: u32) -> f32 {
    0.299 * ((h >> 16) & 0xff) as f32 + 0.587 * ((h >> 8) & 0xff) as f32 + 0.114 * (h & 0xff) as f32
}

/// The owner's bubble fill and text: the bot's body, or its light when the body is near black or white, with dark text
/// on a light fill.
pub(super) fn bubble(look: Look) -> (Hsla, Hsla) {
    let h = look.body.hex();
    let fill = if (60. ..=200.).contains(&luma(h)) { h } else { look.acc.light() };
    let ink = [0xffffff, 0x000000].into_iter().max_by(|a, b| contrast(fill, *a).total_cmp(&contrast(fill, *b))).unwrap_or(0xffffff);
    (Hsla::from(rgb(fill)), Hsla::from(rgb(ink)))
}

/// WCAG contrast ratio between two colours.
fn contrast(a: u32, b: u32) -> f32 {
    let lum = |h: u32| {
        let c = |v: u32| {
            let v = v as f32 / 255.;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * c((h >> 16) & 0xff) + 0.7152 * c((h >> 8) & 0xff) + 0.0722 * c(h & 0xff)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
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
    column(div().mt(px(14.)).mb(px(6.)).flex().justify_center().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3).child(text.to_string()))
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

/// The thin outlined pill above the owner's bubble saying what it answers, tucked under the bubble's top; a click
/// jumps to `to`, the message answered.
fn replied(id: &str, text: &str, to: Option<String>, cx: &mut Context<Desktop>) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("{id}-replied")))
        .max_w(px(320.))
        .h(px(42.))
        .mb(px(-20.))
        .px(px(13.))
        .pb(px(12.))
        .flex()
        .items_center()
        .rounded(px(15.))
        .border_1()
        .border_color(SEPARATOR_STRONG)
        .text_size(px(13.))
        .text_color(TEXT_3)
        .when(to.is_some(), |d| d.cursor_pointer().hover(|s| s.bg(FILL_1).text_color(TEXT_2)))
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

/// Long messages fold to this height until Show more.
const FOLD_H: f32 = 300.;
/// How long a reaction badge takes to pop in.
const POP: Duration = Duration::from_millis(220);

fn spinner(id: &str) -> AnyElement {
    icon("spinner", 12., TEXT_3)
        .with_animation(SharedString::from(format!("{id}-spin")), Animation::new(Duration::from_millis(1600)).repeat_synced().with_max_fps(20.), |s, t| {
            s.with_transformation(Transformation::rotate(percentage(t)))
        })
        .into_any_element()
}

/// The bot's dots while it thinks, and what it's doing under them.
fn typing(doing: Option<String>) -> Div {
    let dot = |i: usize| {
        div().size(px(6.)).rounded_full().bg(TEXT_3).with_animation(
            ("bot-typing-dot", i),
            Animation::new(Duration::from_millis(1000)).repeat_synced().with_max_fps(30.),
            move |d, t| d.opacity(0.35 + 0.65 * (1. - ((t - i as f32 * 0.15).rem_euclid(1.) * 2. - 1.).abs())),
        )
    };
    column(
        div()
            .px(px(16.))
            .pb(px(10.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().py(px(8.)).flex().gap(px(4.)).child(dot(0)).child(dot(1)).child(dot(2)))
            .children(
                doing.map(|d| div().pl(px(2.)).flex().items_center().gap(px(7.)).text_size(px(12.5)).text_color(TEXT_3).child(spinner("bot-doing")).child(d)),
            ),
    )
}

/// The "Stopped" chip under a turn that was stopped.
fn stopped_chip() -> Div {
    div().mt(px(4.)).flex().items_center().gap(px(4.)).text_size(px(11.5)).text_color(TEXT_3).child(icon("stop", 10., TEXT_3)).child("Stopped")
}

impl Desktop {
    pub(super) fn bot_chat_row(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.bot_screens.chat.rows.clone();
        let Some(bot) = self.shown_bot() else { return div().into_any_element() };
        let Some(row) = rows.get(ix) else { return div().into_any_element() };
        let el = match row {
            Row::Day(d) | Row::Time(d) => day(d),
            Row::Earlier(n) => self.bot_earlier(*n, cx),
            Row::NewMessages => new_messages(),
            Row::Sending(text, run) => self.bot_owner_message(&bot, &format!("sending-{ix}"), text, None, None, &[], *run, true, cx),
            Row::Entry(e, run) => self.bot_entry(&bot, e, *run, cx),
        };
        let last = ix + 1 == rows.len();
        let working =
            last.then(|| self.live_chat(&bot).and_then(|a| self.agents.get(&a).filter(|a| a.status == "working").map(|a| a.activity.clone()))).flatten();
        let el = el.when_some(working, |d, doing| d.child(typing(Some(doing).filter(|d| !d.is_empty()))));
        let el = el.when(ix == 0, |d| d.pt(px(TOP))).when(last, |d| d.pb(px(self.bot_screens.chat.composer_h.get() - super::composer::TUCK + 16.)));
        div().w_full().flex().justify_center().child(div().w_full().max_w(self.bot_column()).child(el)).into_any_element()
    }

    /// The chat column's width, from the list's last layout; the whole pane until it has one.
    pub(super) fn bot_column(&self) -> Length {
        let pane = self.bot_screens.chat.pane.get();
        if pane > 0. { px(logic::column_width(pane)).into() } else { relative(1.).into() }
    }

    pub(super) fn bot_text_ctx(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Ctx {
        let bots = self.agents.bots.bots.iter().map(|b| (b.id.clone(), b.name.clone(), Look::decode(&b.avatar))).collect();
        let home = self.live_chat(bot);
        let repo = home.and_then(|a| self.agents.delegations.of(&a).iter().find_map(|d| d.pr.as_ref().map(|p| p.repo.clone())));
        let this = cx.entity().downgrade();
        let follow: Follow = Arc::new(move |url, window, cx| {
            if let Some(id) = url.strip_prefix("bot:") {
                let id = id.to_string();
                this.update(cx, |d, cx| d.open_bot(&id, window, cx)).ok();
            } else if url.starts_with("http") {
                cx.open_url(url);
            }
        });
        Ctx { bots, repo, follow, copied: self.bot_screens.chat.copied_key() }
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
            Kind::Owner { text, reply, files } => self.bot_owner_message(bot, &e.id, text, Some(e.at), reply.as_ref(), files, run, false, cx),
            Kind::Bot { text, via, stopped, .. } => self.bot_message(bot, e, text, via.as_ref(), *stopped, run, cx),
            Kind::Act { icon, text } => act(icon, text),
            Kind::Worked { ms } => act("clock", &format!("{} worked for {}", bot.name, logic::duration(*ms))),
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
            Kind::HandOff { task_id, to, brief, state, started_at } => self.bot_handoff(bot, &e.id, task_id, to, brief, state, *started_at, cx),
            _ => column(div().px(px(16.)).py(px(6.)).child(self.bot_card(bot, e, cx))),
        }
    }

    /// The hover tools: time, React and Reply, then Copy for the owner's or Quote and Pin for the bot's, then More.
    fn bot_tools(&self, bot: &BotInfo, id: &str, text: &str, at: Option<i64>, mine: bool, cx: &mut Context<Self>) -> Div {
        let group = SharedString::from(format!("bot-msg-{id}"));
        let button = |name: &str, glyph: &str| {
            div()
                .id(SharedString::from(format!("{id}-tool-{name}")))
                .w(px(28.))
                .h(px(26.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(FILL_3))
                .child(icon(glyph, 15., TEXT_3))
        };
        let mid = id.to_string();
        let reacting = matches!(&self.bot_screens.chat.menu, Some(Menu::React { id: m, .. }) if m == id);
        let react = ui::popover_trigger(
            button("react", "smile"),
            reacting,
            cx.listener({
                let id = mid.clone();
                move |this, e: &MouseDownEvent, _, cx| {
                    this.bot_screens.chat.menu = Some(Menu::React { id: id.clone(), at: e.position });
                    cx.notify();
                }
            }),
        );
        let who = if mine { "You".to_string() } else { bot.name.clone() };
        let reply = Reply { id: mid.clone(), who, text: logic::excerpt(text, 120), quote: false };
        let mut middle = vec![button("reply", "reply").on_click(cx.listener({
            let reply = reply.clone();
            move |this, _: &ClickEvent, window, cx| this.bot_set_reply(reply.clone(), window, cx)
        }))];
        if mine {
            let t = text.to_string();
            middle.push(
                button("copy", "copy").on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone())))),
            );
        } else {
            let quote = Reply { quote: true, ..reply };
            let pin = mid.clone();
            middle.push(button("quote", "quote").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.bot_set_reply(quote.clone(), window, cx))));
            middle.push(button("pin", "pin").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_toggle_pin(&pin, cx))));
        }
        let showing_more = matches!(&self.bot_screens.chat.menu, Some(Menu::Message { id: m, .. }) if m == id);
        let more = ui::popover_trigger(
            button("more", "more"),
            showing_more,
            cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                this.bot_screens.chat.menu = Some(Menu::Message { id: mid.clone(), at: e.position + point(px(0.), px(16.)) });
                cx.notify();
            }),
        );
        let time = at.map(|at| div().pl(px(6.)).pr(px(4.)).text_size(px(11.5)).text_color(TEXT_4).child(logic::clock(at)));
        ui::pop(div())
            .absolute()
            .top(px(-14.))
            .right(px(12.))
            .p(px(2.))
            .rounded(px(9.))
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(rgba(0x0000002e), 6., 18.)])
            .flex()
            .items_center()
            .children(time)
            .child(react)
            .children(middle)
            .child(more)
            .when(!reacting && !showing_more, |d| d.invisible().group_hover(group, |s| s.visible()))
    }

    /// The owner's reactions as round badges pinned to the bubble's top corner: the left one for the owner's bubble.
    fn bot_badges(&self, id: &str, left: bool, cx: &mut Context<Self>) -> Option<Div> {
        let list = self.bot_screens.chat.reactions(id);
        if list.is_empty() {
            return None;
        }
        let mention = Hsla::from(MENTION);
        let badges = list.iter().map(|emoji| {
            let (mid, e) = (id.to_string(), emoji.clone());
            div()
                .id(SharedString::from(format!("{id}-rx-{emoji}")))
                .h(px(28.))
                .min_w(px(28.))
                .px(px(6.))
                .rounded(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .bg(POPOVER)
                .shadow(vec![ui::ring(WINDOW, 2.), ui::ring(mention.opacity(0.55), 1.)])
                .text_size(px(14.))
                .cursor_pointer()
                .child(emoji.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_react(&mid, &e, cx)))
                .with_animation(SharedString::from(format!("{id}-rx-{emoji}-pop")), Animation::new(POP), |d, t| d.opacity(t).mt(px(4. * (1. - t))))
        });
        let row = div().absolute().top(px(-14.)).flex().gap(px(3.)).children(badges.collect::<Vec<_>>());
        Some(if left { row.left(px(-10.)) } else { row.right(px(-10.)) })
    }

    /// A long message's body, cut to `FOLD_H` until its Show more is pressed, and that button.
    fn bot_fold(&self, id: &str, text: &str, body: impl IntoElement, cx: &mut Context<Self>) -> (Div, Option<Stateful<Div>>) {
        if !logic::long(text) {
            return (div().child(body), None);
        }
        let open = self.bot_screens.chat.open.contains(id);
        let key = id.to_string();
        let more = div()
            .id(SharedString::from(format!("{id}-more")))
            .mt(px(4.))
            .h(px(26.))
            .px(px(10.))
            .rounded(px(13.))
            .flex()
            .items_center()
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_2)
            .bg(FILL_2)
            .hover(|s| s.bg(FILL_3).text_color(TEXT))
            .cursor_pointer()
            .child(if open { "Show less" } else { "Show more" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let open = &mut this.bot_screens.chat.open;
                if !open.remove(&key) {
                    open.insert(key.clone());
                }
                cx.notify();
            }));
        (div().when(!open, |d| d.max_h(px(FOLD_H)).overflow_hidden()).child(body), Some(more))
    }

    /// The frame every message shares: hover group, the lit flash, right-click menu, and its tools; a message that hugs
    /// the one before sits close under it.
    fn bot_frame(&self, id: &str, tools: Div, col: Div, run: Run, cx: &mut Context<Self>) -> Div {
        let mid = id.to_string();
        let lit = self.bot_screens.chat.is_lit(id);
        column(
            div()
                .id(SharedString::from(format!("bot-msg-frame-{id}")))
                .group(SharedString::from(format!("bot-msg-{id}")))
                .relative()
                .w_full()
                .px(px(16.))
                .pt(px(if run.join { 2. } else { 10. }))
                .pb(px(if run.lead { 0. } else { 10. }))
                .rounded(px(16.))
                .when(lit, |d| d.bg(ACCENT_TINT))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.bot_screens.chat.menu = Some(Menu::Message { id: mid.clone(), at: e.position });
                        cx.notify();
                    }),
                )
                .child(col)
                .child(tools),
        )
    }

    #[expect(clippy::too_many_arguments, reason = "a message's parts, each drawn once")]
    fn bot_owner_message(
        &mut self,
        bot: &BotInfo,
        id: &str,
        text: &str,
        at: Option<i64>,
        reply: Option<&Quote>,
        files: &[ItemFile],
        run: Run,
        sending: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let (fill, ink) = bubble(Look::decode(&bot.avatar));
        let (quote, body) = quoted(text);
        let pill = match reply {
            Some(q) => Some(replied(id, &q.snippet, Some(q.id.clone()), cx)),
            None => quote.map(|q| replied(id, &q, None, cx)),
        };
        let mut badges = self.bot_badges(id, true, cx);
        let (folded, more) = self.bot_fold(id, body, body.to_string(), cx);
        let bubble = (!body.is_empty()).then(|| {
            corners(div().relative().max_w(relative(0.78)), 20., run, false)
                .when(badges.is_some(), |d| d.mt(px(10.)))
                .bg(fill)
                .px(px(12.))
                .py(px(7.))
                .text_size(px(SIZE))
                .line_height(px(LINE))
                .text_color(ink)
                .child(folded)
                .children(badges.take())
        });
        let state = sending.then(|| {
            div().mt(px(4.)).flex().items_center().gap(px(4.)).text_size(px(11.5)).text_color(TEXT_3).child(icon("clock", 11., TEXT_3)).child(if bot.paused {
                format!("Held until you wake {}", bot.name)
            } else {
                "Sending".to_string()
            })
        });
        let col = div()
            .flex()
            .flex_col()
            .items_end()
            .children(pill)
            .children(bubble)
            .children(more)
            .children((!files.is_empty()).then(|| {
                let grid = self.bot_files(&bot.id, id, files, true, cx).relative();
                // With no text there is no bubble, so the badges hang off the files instead.
                match badges.take() {
                    Some(b) => grid.mt(px(18.)).child(b),
                    None => grid.mt(px(8.)),
                }
            }))
            .children(state);
        let tools = self.bot_tools(bot, id, body, at, true, cx);
        self.bot_frame(id, tools, col, run, cx)
    }

    #[expect(clippy::too_many_arguments, reason = "a message's parts, each drawn once")]
    fn bot_message(&mut self, bot: &BotInfo, e: &Entry, text: &str, via: Option<&Via>, stopped: bool, run: Run, cx: &mut Context<Self>) -> Div {
        let id = e.id.clone();
        let pinned = self.bot_screens.chat.pinned(&id);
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
        let head = (head.is_some() || pinned).then(|| {
            div().min_h(px(18.)).flex().items_center().gap(px(7.)).text_size(px(12.)).children(head).when(pinned, |d| {
                d.child(
                    div().flex().items_center().gap(px(4.)).text_size(px(11.5)).text_color(WAITING_TEXT).child(icon("pin", 11., WAITING_TEXT)).child("Pinned"),
                )
            })
        });
        let ctx = self.bot_text_ctx(bot, cx);
        let body = self.bot_text(&id, text, &ctx, cx);
        let badges = self.bot_badges(&id, logic::badges_left(&e.kind), cx);
        let (folded, more) = self.bot_fold(&id, text, body, cx);
        let bubble = corners(div().relative().max_w_full(), 18., run, true)
            .when(badges.is_some(), |d| d.mt(px(10.)))
            .px(px(12.))
            .py(px(7.))
            .bg(BOT_BUBBLE)
            .shadow(vec![ui::ring(SEPARATOR, 0.5)])
            .child(folded)
            .children(badges);
        let col = div().flex().flex_col().items_start().gap(px(8.)).children(head).child(bubble).children(more).children(stopped.then(stopped_chip));
        let tools = self.bot_tools(bot, &id, text, Some(e.at), false, cx);
        self.bot_frame(&id, tools, col, run, cx)
    }

    /// Sends the owner's `emoji` on message `id`, or takes it off; pocketd's `bot.marks` brings it back.
    pub(super) fn bot_react(&mut self, id: &str, emoji: &str, cx: &mut Context<Self>) {
        self.bot_screens.chat.menu = None;
        if let Some((bot, agent, item)) = self.bot_item(id) {
            self.outbox.local.bot_react(&bot, &agent, &item, emoji);
        }
        cx.notify();
    }

    pub(super) fn bot_toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let chat = &mut self.bot_screens.chat;
        chat.menu = None;
        let pin = !chat.pinned(id);
        if let Some((bot, agent, item)) = self.bot_item(id) {
            self.outbox.local.bot_pin(&bot, &agent, &item, pin);
            self.bot_screens.chat.library |= pin;
            self.bot_screens.pane.shelf.forget();
        }
        cx.notify();
    }

    /// The shown bot, and the home chat and item message `id` is, as pocketd names them.
    pub(super) fn bot_item(&self, id: &str) -> Option<(String, String, String)> {
        let bot = self.shown_bot()?;
        let live = self.live_chat(&bot);
        let (agent, item) = crate::bots::history::item_of(live.as_deref(), id)?;
        Some((bot.id, agent, item))
    }

    /// The menu open over the chat: a message's, the emoji row, or the composer's +.
    pub(super) fn bot_chat_menu(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.bot_screens.chat.menu.clone()?;
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.bot_screens.chat.menu = None;
            cx.notify();
        });
        let (at, el): (Point<Pixels>, AnyElement) = match menu {
            Menu::React { id, at } => {
                let row = EMOJI.iter().map(|emoji| {
                    let (mid, e) = (id.clone(), emoji.to_string());
                    div()
                        .id(SharedString::from(format!("react-{emoji}")))
                        .size(px(34.))
                        .rounded(px(17.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(19.))
                        .hover(|s| s.bg(FILL_2))
                        .child(emoji.to_string())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_react(&mid, &e, cx)))
                });
                let pop = ui::pop(div().occlude().p(px(4.)).rounded(px(22.)).flex().gap(px(2.)))
                    .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(rgba(0x00000047), 10., 30.)])
                    .children(row.collect::<Vec<_>>())
                    .on_mouse_down_out(close);
                (at - point(px(120.), px(52.)), pop.into_any_element())
            }
            Menu::Message { id, at } => {
                let entry = self.bot_screens.chat.entries.iter().find(|e| e.id == id).cloned();
                let (text, mine) = match entry.as_ref().map(|e| &e.kind) {
                    Some(Kind::Owner { text, .. }) => (quoted(text).1.to_string(), true),
                    Some(Kind::Bot { text, .. }) => (text.clone(), false),
                    _ => (String::new(), false),
                };
                let who = if mine { "You".to_string() } else { bot.name.clone() };
                let reply = Reply { id: id.clone(), who, text: logic::excerpt(&text, 120), quote: false };
                let quote = Reply { quote: true, ..reply.clone() };
                let pinned = self.bot_screens.chat.pinned(&id);
                let (t, link, pin) = (text.clone(), format!("zoes://bots/{}/{id}", bot.id), id.clone());
                let mut rows = vec![
                    ui::menu_row("bot-msg-reply", "reply", "Reply", None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.bot_set_reply(reply.clone(), window, cx)))
                        .into_any_element(),
                ];
                if !mine {
                    rows.push(
                        ui::menu_row("bot-msg-quote", "quote", "Quote", None)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.bot_set_reply(quote.clone(), window, cx)))
                            .into_any_element(),
                    );
                }
                rows.push(
                    ui::menu_row("bot-msg-copy", "copy", "Copy text", None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(t.clone()));
                            this.bot_screens.chat.menu = None;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
                if !mine {
                    rows.push(
                        ui::menu_row("bot-msg-link", "link", "Copy link", None)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                                this.bot_screens.chat.menu = None;
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                rows.push(
                    ui::menu_row("bot-msg-pin", "pin", if pinned { "Unpin" } else { "Pin" }, None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_toggle_pin(&pin, cx)))
                        .into_any_element(),
                );
                let list = ui::pop(div().occlude().w(px(200.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col()).children(rows).on_mouse_down_out(close);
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
    use super::bubble;
    use gpui_kit::{Hsla, rgb};
    use ui::{Acc, Body, Look};

    #[test]
    fn the_owner_bubble_takes_the_bot_colour() {
        assert_eq!(bubble(Look { acc: Acc::None, body: Body::Pink }), (Hsla::from(rgb(0xdf3f8c)), Hsla::from(rgb(0x000000))));
        assert_eq!(
            bubble(Look { acc: Acc::Glasses, body: Body::Ink }),
            (Hsla::from(rgb(0xb9a2ff)), Hsla::from(rgb(0x000000))),
            "a near-black body gives way to its accessory's light colour, under dark text"
        );
    }
}
