//! One row of the bot chat: a day line, the "New messages" line, a line saying what happened, a card, or a message
//! with its hover tools, reactions and right-click menu; and the menus those open.

use super::logic::{self, COLUMN, Row};
use super::text::{Ctx, Follow, LINE, SIZE};
use super::{Menu, Pin, Reply};
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use agents::bots::thread::{Entry, Kind, Via};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::Arc;
use theme::*;
use ui::Look;

pub(super) const EMOJI: [&str; 6] = ["👍", "❤️", "🎉", "👀", "✅", "🙏"];
/// The toolbar floats over the chat's first rows.
const TOP: f32 = 68.;

/// A row's place in the centred column.
pub(super) fn column(inner: impl IntoElement) -> Div {
    div().w_full().flex().justify_center().px(px(16.)).child(div().w_full().max_w(px(COLUMN)).child(inner))
}

/// The tint the owner's bubbles take: the bot's body, or its light when the body is near black or white.
pub(super) fn bubble_tint(look: Look) -> Hsla {
    let h = look.body.hex();
    let lum = 0.299 * ((h >> 16) & 0xff) as f32 + 0.587 * ((h >> 8) & 0xff) as f32 + 0.114 * (h & 0xff) as f32;
    if (60. ..=200.).contains(&lum) { look.body.tint() } else { Hsla::from(rgb(look.acc.light())) }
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

fn quote_block(id: &str, text: &str, cx: &mut Context<Desktop>) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("{id}-quote")))
        .max_w(relative(0.78))
        .flex()
        .gap(px(9.))
        .py(px(6.))
        .pr(px(10.))
        .rounded(px(8.))
        .hover(|s| s.bg(FILL_1))
        .child(div().w(px(3.)).flex_none().rounded(px(2.)).bg(TEXT_5))
        .child(div().min_w_0().text_size(px(12.5)).line_height(px(18.)).text_color(TEXT_2).line_clamp(2).child(text.to_string()))
        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.notify()))
}

impl Desktop {
    pub(super) fn bot_chat_row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.bot_screens.chat.rows.clone();
        let Some(bot) = self.shown_bot() else { return div().into_any_element() };
        let Some(row) = rows.get(ix) else { return div().into_any_element() };
        let el = match row {
            Row::Day(d) => day(d),
            Row::NewMessages => new_messages(),
            Row::Sending(text) => self.bot_owner_message(&bot, &format!("sending-{ix}"), text, None, true, window, cx),
            Row::Entry(e) => self.bot_entry(&bot, e, window, cx),
        };
        let last = ix + 1 == rows.len();
        el.when(ix == 0, |d| d.pt(px(TOP))).when(last, |d| d.pb(px(16.))).into_any_element()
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

    fn bot_entry(&mut self, bot: &BotInfo, e: &Entry, window: &mut Window, cx: &mut Context<Self>) -> Div {
        match &e.kind {
            Kind::Owner { text } => self.bot_owner_message(bot, &e.id, text, Some(e.at), false, window, cx),
            Kind::Bot { text, via, live } => self.bot_message(bot, e, text, via.as_ref(), *live, cx),
            Kind::Act { icon, text } => act(icon, text),
            Kind::Worked { ms } => act("clock", &format!("{} worked for {}", bot.name, logic::duration(*ms))),
            Kind::NewChat => day(&format!("New chat · {}", logic::day(e.at, crate::util::now_ms()))),
            _ => column(div().px(px(16.)).py(px(6.)).child(self.bot_card(bot, e, cx))),
        }
    }

    /// The hover tools: time, then React, and Reply, Quote and Pin for the bot's or Copy for the owner's, then More.
    fn bot_tools(&self, bot: &BotInfo, id: &str, text: &str, at: Option<i64>, mine: bool, cx: &mut Context<Self>) -> Div {
        let group = SharedString::from(format!("bot-msg-{id}"));
        let button = |name: &str, glyph: &str, tip: &'static str| {
            div()
                .id(SharedString::from(format!("{id}-tool-{name}")))
                .w(px(28.))
                .h(px(26.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(FILL_3))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx))
                .child(icon(glyph, 15., TEXT_3))
        };
        let (mid, bid) = (id.to_string(), bot.id.clone());
        let react = button("react", "smile", "React").on_click(cx.listener({
            let id = mid.clone();
            move |this, e: &ClickEvent, _, cx| {
                this.bot_screens.chat.menu = Some(Menu::React { id: id.clone(), at: e.position() });
                cx.notify();
            }
        }));
        let who = if mine { "You".to_string() } else { bot.name.clone() };
        let middle: Vec<Stateful<Div>> = if mine {
            let t = text.to_string();
            vec![
                button("copy", "copy", "Copy text")
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone())))),
            ]
        } else {
            let reply = Reply { id: mid.clone(), who: who.clone(), text: logic::excerpt(text, 120), quote: false };
            let quote = Reply { quote: true, ..reply.clone() };
            let pin = Pin { id: mid.clone(), text: logic::excerpt(text, 80), who };
            let pinned = self.bot_screens.chat.pinned(&bid, &mid);
            vec![
                button("reply", "reply", "Reply").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.bot_set_reply(reply.clone(), window, cx))),
                button("quote", "quote", "Quote").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.bot_set_reply(quote.clone(), window, cx))),
                button("pin", "pin", if pinned { "Unpin" } else { "Pin to Library" }).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.bot_screens.chat.toggle_pin(&bid, pin.clone());
                    cx.notify();
                })),
            ]
        };
        let more = button("more", "more", "More").on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
            this.bot_screens.chat.menu = Some(Menu::Message { id: mid.clone(), at: e.position() });
            cx.notify();
        }));
        let time = at.map(|at| div().pl(px(6.)).pr(px(4.)).text_size(px(11.5)).text_color(TEXT_4).child(logic::clock(at)));
        let open = matches!(&self.bot_screens.chat.menu, Some(Menu::Message { id: m, .. } | Menu::React { id: m, .. }) if m == id);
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
            .when(!open, |d| d.invisible().group_hover(group, |s| s.visible()))
    }

    /// The owner's reactions under a message, and an add button that shows on hover.
    fn bot_reactions(&self, id: &str, mine: bool, cx: &mut Context<Self>) -> Option<Div> {
        let list = self.bot_screens.chat.reactions.get(id).filter(|l| !l.is_empty())?;
        let pills = list.iter().map(|emoji| {
            let (mid, e) = (id.to_string(), emoji.clone());
            let mention = Hsla::from(MENTION);
            div()
                .id(SharedString::from(format!("{id}-rx-{emoji}")))
                .h(px(24.))
                .px(px(8.))
                .rounded(px(12.))
                .flex()
                .items_center()
                .gap(px(4.))
                .bg(mention.opacity(0.16))
                .border_1()
                .border_color(mention.opacity(0.45))
                .text_size(px(13.))
                .text_color(MENTION)
                .child(emoji.clone())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.bot_screens.chat.react(&mid, &e);
                    cx.notify();
                }))
        });
        Some(div().mt(px(6.)).flex().flex_wrap().gap(px(4.)).when(mine, |d| d.justify_end()).children(pills.collect::<Vec<_>>()))
    }

    /// The frame every message shares: hover group, the lit flash, right-click menu, and its tools.
    fn bot_frame(&self, id: &str, tools: Div, col: Div, cx: &mut Context<Self>) -> Div {
        let mid = id.to_string();
        let lit = self.bot_screens.chat.is_lit(id);
        column(
            div()
                .id(SharedString::from(format!("bot-msg-frame-{id}")))
                .group(SharedString::from(format!("bot-msg-{id}")))
                .relative()
                .w_full()
                .px(px(16.))
                .py(px(10.))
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
    fn bot_owner_message(&mut self, bot: &BotInfo, id: &str, text: &str, at: Option<i64>, sending: bool, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let tint = bubble_tint(Look::decode(&bot.avatar));
        let (quote, body) = quoted(text);
        let bubble = div().max_w(relative(0.78)).rounded(px(18.)).bg(BUBBLE).child(
            div()
                .rounded(px(18.))
                .bg(tint.opacity(0.22))
                .border_1()
                .border_color(tint.opacity(0.3))
                .px(px(16.))
                .py(px(9.))
                .text_size(px(SIZE))
                .line_height(px(LINE))
                .text_color(TEXT)
                .child(body.to_string()),
        );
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
            .gap(px(8.))
            .children(quote.map(|q| quote_block(id, &q, cx)))
            .child(bubble)
            .children(state)
            .children(self.bot_reactions(id, true, cx));
        let tools = self.bot_tools(bot, id, body, at, true, cx);
        self.bot_frame(id, tools, col, cx)
    }

    fn bot_message(&mut self, bot: &BotInfo, e: &Entry, text: &str, via: Option<&Via>, live: bool, cx: &mut Context<Self>) -> Div {
        let id = e.id.clone();
        let pinned = self.bot_screens.chat.pinned(&bot.id, &id);
        let head = match via {
            Some(Via::Wake(name)) => Some(("clock", name.clone())),
            Some(Via::HandOff(from)) => Some(("corner-down-right", format!("{from} handed this to you"))),
            None => None,
        };
        let head = (head.is_some() || pinned).then(|| {
            div()
                .min_h(px(18.))
                .flex()
                .items_center()
                .gap(px(7.))
                .text_size(px(12.))
                .children(head.map(|(glyph, t)| div().flex().items_center().gap(px(4.)).text_color(TEXT_2).child(icon(glyph, 12., TEXT_2)).child(t)))
                .when(pinned, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(11.5))
                            .text_color(WAITING_TEXT)
                            .child(icon("pin", 11., WAITING_TEXT))
                            .child("Pinned"),
                    )
                })
        });
        let ctx = self.bot_text_ctx(bot, cx);
        let long = logic::is_long(text) && !live;
        let open = self.bot_screens.chat.expanded.contains(&id);
        let body = self.bot_text(&id, text, &ctx, cx);
        let caret = live.then(|| div().w(px(7.)).h(px(15.)).rounded(px(2.)).bg(TEXT_2));
        let clamp = long && !open;
        let bubble = div()
            .relative()
            .max_w_full()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(16.))
            .bg(CARD)
            .shadow(vec![ui::ring(SEPARATOR, 0.5)])
            .when(clamp, |d| d.max_h(px(300.)).overflow_hidden())
            .child(body)
            .children(caret)
            .when(clamp, |d| {
                let page = Hsla::from(WINDOW_SOLID);
                d.child(div().absolute().bottom_0().left_0().right_0().h(px(90.)).bg(linear_gradient(
                    180.,
                    linear_color_stop(page.opacity(0.), 0.),
                    linear_color_stop(page.opacity(0.9), 1.),
                )))
            });
        let more = long.then(|| {
            let mid = id.clone();
            div()
                .id(SharedString::from(format!("{id}-more")))
                .ml(px(14.))
                .h(px(26.))
                .px(px(10.))
                .rounded(px(13.))
                .flex()
                .items_center()
                .bg(FILL_2)
                .hover(|s| s.bg(FILL_3))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(TEXT_2)
                .child(if open { "Show less" } else { "Show more" })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let ex = &mut this.bot_screens.chat.expanded;
                    if !ex.remove(&mid) {
                        ex.insert(mid.clone());
                    }
                    cx.notify();
                }))
        });
        let col = div().flex().flex_col().items_start().gap(px(8.)).children(head).child(bubble).children(more).children(self.bot_reactions(&id, false, cx));
        let tools = self.bot_tools(bot, &id, text, Some(e.at), false, cx);
        self.bot_frame(&id, tools, col, cx)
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
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.bot_screens.chat.react(&mid, &e);
                            cx.notify();
                        }))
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
                    Some(Kind::Owner { text }) => (quoted(text).1.to_string(), true),
                    Some(Kind::Bot { text, .. }) => (text.clone(), false),
                    _ => (String::new(), false),
                };
                let who = if mine { "You".to_string() } else { bot.name.clone() };
                let reply = Reply { id: id.clone(), who: who.clone(), text: logic::excerpt(&text, 120), quote: false };
                let quote = Reply { quote: true, ..reply.clone() };
                let pin = Pin { id: id.clone(), text: logic::excerpt(&text, 80), who };
                let pinned = self.bot_screens.chat.pinned(&bot.id, &id);
                let (t, link, bid) = (text.clone(), format!("zoes://bots/{}/{id}", bot.id), bot.id.clone());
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
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.bot_screens.chat.toggle_pin(&bid, pin.clone());
                            cx.notify();
                        }))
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
                (at - point(px(0.), px(150.)), list.into_any_element())
            }
        };
        Some(
            deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(ui::menu_in("bot-chat-menu-in", div().child(el))))
                .with_priority(2)
                .into_any_element(),
        )
    }
}
