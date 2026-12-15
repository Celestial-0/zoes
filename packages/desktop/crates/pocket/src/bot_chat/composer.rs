//! The bot chat's composer: the reply or quote it carries, the files attached, and one pill holding +, the text and
//! send (Stop while the bot works). Typing `@` or `/` opens a list of bots or commands to pick from; a pill over it
//! jumps down to what came in while the owner was scrolled up.

use super::logic;
use super::{Menu, Reply};
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::Textarea;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{Look, Mood};

const COMMANDS: [(&str, &str); 4] = [
    ("/fix-ci", "Fix the failing checks"),
    ("/review", "Review a pull request"),
    ("/digest", "Summarise what happened"),
    ("/changelog", "Draft the changelog"),
];

fn round(id: &str, glyph: &str, bg: Token, fg: Token) -> Stateful<Div> {
    div()
        .id(SharedString::from(id.to_string()))
        .size(px(32.))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .cursor_pointer()
        .child(icon(glyph, 16., fg))
}

/// "N new messages" over the composer while the owner is scrolled up; a click jumps to the end.
fn new_pill(n: usize, cx: &mut Context<Desktop>) -> Div {
    let label = if n == 1 { "1 new message".to_string() } else { format!("{n} new messages") };
    div().absolute().top(px(-38.)).left_0().right_0().flex().justify_center().child(
        div()
            .id("bot-new-pill")
            .h(px(30.))
            .pl(px(10.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(15.))
            .bg(rgb(0x0d9488))
            .shadow(vec![ui::shadow(rgba(0x00000040), 6., 18.)])
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(0xffffff))
            .cursor_pointer()
            .child(icon("arrow-down", 13., rgb(0xffffff)))
            .child(label)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.bot_screens.chat.list.scroll_to_end();
                cx.notify();
            })),
    )
}

/// The room under the composer.
pub(super) const BOTTOM: f32 = 18.;
/// How far the list ends above the composer's bottom edge, so its rounded bottom corners show the page.
pub(super) const TUCK: f32 = 22.;

impl Desktop {
    /// Things to ask the bot, for its empty chat; one sent goes from the list.
    pub(super) fn bot_chips(&self, bot: &BotInfo, cx: &mut Context<Self>) -> Option<Div> {
        let chat = &self.bot_screens.chat;
        if !chat.input.read(cx).value().is_empty() {
            return None;
        }
        let chips = logic::suggestions(&bot.template, &format!("{} {}", bot.name, bot.job)).into_iter().filter(|s| !chat.hidden_suggestions.contains(*s));
        Some(div().mt(px(8.)).flex().flex_wrap().justify_center().gap(px(6.)).children(chips.map(|s| {
            div()
                .id(SharedString::from(format!("bot-chip-{s}")))
                .h(px(30.))
                .px(px(12.))
                .rounded(px(15.))
                .flex()
                .items_center()
                .bg(FILL_2)
                .hover(|d| d.bg(FILL_3).text_color(TEXT))
                .text_size(px(13.))
                .text_color(TEXT_2)
                .cursor_pointer()
                .child(s)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.bot_screens.chat.hidden_suggestions.insert(s.to_string());
                    this.bot_send(Some(s.to_string()), window, cx);
                }))
        })))
    }

    pub(super) fn bot_composer(&mut self, bot: &BotInfo, agent: Option<&str>, unseen: usize, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let placeholder = if self.bot_screens.chat.reply.is_some() { "Reply…".to_string() } else { format!("Message {}", bot.name) };
        // Setting the placeholder notifies, so only when it changes, or every frame would redraw.
        if self.bot_screens.chat.placeholder_for.as_deref() != Some(placeholder.as_str()) {
            self.bot_screens.chat.placeholder_for = Some(placeholder.clone());
            self.bot_screens.chat.input.update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
        }
        let chat = &self.bot_screens.chat;
        let typed = chat.input.read(cx).value().to_string();
        let busy = agent.and_then(|a| self.agents.get(a)).is_some_and(|a| a.status == "working");
        let reply = chat.reply.clone().map(|r| self.bot_reply_line(&r, cx));
        let attached = self.bot_attached(cx);
        let pill_news = (unseen > 0).then(|| new_pill(unseen, cx));
        let tray = self.bot_waiting_tray(bot, cx);
        let plus = ui::popover_trigger(
            round("bot-plus", "plus", FILL_2, TEXT_2).hover(|d| d.bg(FILL_3)),
            matches!(chat.menu, Some(Menu::Plus { .. })),
            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.bot_screens.chat.menu = Some(Menu::Plus { at: e.position });
                cx.notify();
            }),
        );
        let empty = typed.trim().is_empty() && chat.attached.is_empty();
        let send = if busy && empty {
            round("bot-stop", "stop", PRIMARY, ON_PRIMARY).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.bot_stop(cx)))
        } else {
            round("bot-send", "arrow-up", if empty { FILL_3 } else { PRIMARY }, if empty { TEXT_4 } else { ON_PRIMARY })
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.bot_send(None, window, cx)))
        };
        let pill = div()
            .p(px(6.))
            .rounded(px(24.))
            .bg(COMPOSER_SURFACE)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(rgba(0x0000001f), 2., 12.)])
            .flex()
            .items_end()
            .gap(px(6.))
            .child(plus)
            .child(div().flex_1().min_w_0().my(px(5.)).child(
                Textarea::new(&self.bot_screens.chat.input).appearance(false).xsmall().text_size(px(15.)).line_height(px(22.)).on_paste({
                    let this = cx.weak_entity();
                    move |item, _, cx| this.update(cx, |d, cx| d.bot_pasted(item, cx)).unwrap_or(false)
                }),
            ))
            .child(send);
        let measured = self.bot_screens.chat.composer_h.clone();
        let popover = logic::trigger(&typed).and_then(|(c, word)| self.bot_pick_list(bot, c, &word, &typed, cx));
        div()
            .w_full()
            .flex()
            .justify_center()
            .pb(px(BOTTOM))
            .on_children_prepainted(move |bounds, window, _| {
                let h = bounds.first().map_or(0., |b| f32::from(b.size.height));
                if measured.replace(h) != h {
                    window.request_animation_frame();
                }
            })
            .child(
                div()
                    .relative()
                    .w_full()
                    .max_w(self.bot_column())
                    .px(px(32.))
                    .flex()
                    .flex_col()
                    .children(pill_news)
                    .children(tray)
                    .children(reply)
                    .children(attached)
                    .child(pill)
                    .children(popover),
            )
    }

    /// The light line over the composer: a speech bubble, the message in quotes on one line, and ✕.
    fn bot_reply_line(&self, r: &Reply, cx: &mut Context<Self>) -> Div {
        let id = r.id.clone();
        div()
            .self_start()
            .max_w_full()
            .mb(px(6.))
            .pl(px(10.))
            .pr(px(4.))
            .py(px(4.))
            .rounded(px(16.))
            .bg(COMPOSER_SURFACE)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)])
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(13.5))
            .text_color(TEXT_2)
            .child(icon(if r.quote { "quote" } else { "comment" }, 15., TEXT_3))
            .child(
                div()
                    .id("bot-reply-jump")
                    .min_w_0()
                    .max_w(px(280.))
                    .truncate()
                    .cursor_pointer()
                    .child(format!("“{}”", r.text))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_jump(&id, cx))),
            )
            .child(
                div()
                    .id("bot-reply-close")
                    .size(px(22.))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(|d| d.bg(FILL_3))
                    .child(icon("x", 13., TEXT_3))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.bot_screens.chat.reply = None;
                        cx.notify();
                    })),
            )
    }

    /// The `@` list of bots (and the project) or the `/` list of commands, matching what follows the trigger.
    fn bot_pick_list(&self, bot: &BotInfo, c: char, word: &str, typed: &str, cx: &mut Context<Self>) -> Option<Div> {
        let w = word.to_lowercase();
        let rows: Vec<(String, AnyElement, String)> = if c == '@' {
            let bots = self.agents.bots.bots.iter().filter(|b| b.id != bot.id && b.name.to_lowercase().contains(&w));
            bots.map(|b| {
                let pick = format!("@{}", b.name.split_whitespace().next().unwrap_or(&b.name));
                (pick, ui::mascot(Look::decode(&b.avatar), 22., Mood::Idle).into_any_element(), b.name.clone())
            })
            .collect()
        } else {
            COMMANDS
                .iter()
                .filter(|(cmd, _)| cmd[1..].contains(&w))
                .map(|(cmd, what)| (cmd.to_string(), icon("prompt", 14., TEXT_3).into_any_element(), what.to_string()))
                .collect()
        };
        if rows.is_empty() {
            return None;
        }
        let pick = self.bot_screens.chat.pick.min(rows.len() - 1);
        let typed = typed.to_string();
        let list = rows.into_iter().enumerate().map(|(i, (value, lead, label))| {
            let t = typed.clone();
            let v = value.clone();
            div()
                .id(SharedString::from(format!("bot-pick-{i}")))
                .h(px(36.))
                .px(px(10.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .when(i == pick, |d| d.bg(FILL_2))
                .hover(|d| d.bg(FILL_2))
                .cursor_pointer()
                .child(div().w(px(22.)).flex().justify_center().child(lead))
                .child(div().text_size(px(13.5)).text_color(TEXT).child(value))
                .child(div().min_w_0().truncate().text_size(px(12.5)).text_color(TEXT_3).child(label))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    let next = logic::picked(&t, &v);
                    this.bot_screens.chat.input.update(cx, |s, cx| {
                        s.set_value(next, window, cx);
                        s.focus(window, cx);
                    });
                    cx.notify();
                }))
        });
        Some(
            ui::pop(div())
                .absolute()
                .bottom(px(58.))
                .left(px(32.))
                .w(px(300.))
                .p(px(4.))
                .rounded(px(R_POPOVER))
                .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(rgba(0x00000047), 10., 30.)])
                .flex()
                .flex_col()
                .children(list.collect::<Vec<_>>()),
        )
    }
}
