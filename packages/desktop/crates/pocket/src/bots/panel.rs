//! The Activity panel beside a bot's chat: the bot itself, what it does now, what is up next, its automations, what it
//! finished lately and the computer it runs on. Each row goes to the chat or the Board.

pub(crate) mod logic;

use super::soul::settings::link_word;
use super::tab::Tab;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use logic::{Line, Open, Section, Tone};
use theme::*;
use ui::{Look, Mood};

pub(crate) const WIDTH: f32 = 288.;

fn tone_color(tone: Tone) -> Token {
    match tone {
        Tone::Working => WORKING,
        Tone::Needs => WAITING,
        Tone::Failed => FAILED,
        Tone::Done => SUCCESS,
        Tone::Quiet => TEXT_4,
    }
}

/// A titled group, as the prototype's `tg`: none when it holds nothing.
fn group(title: &str, end: Option<AnyElement>, rows: Vec<AnyElement>) -> Option<Div> {
    (!rows.is_empty()).then(|| {
        let head = div()
            .px(px(4.))
            .pb(px(8.))
            .flex()
            .items_center()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_3)
            .child(title.to_string())
            .children(end);
        div().child(head).child(div().p(px(4.)).flex().flex_col().rounded(px(14.)).bg(CARD).shadow(vec![ui::ring(HAIRLINE, 0.5)]).children(rows))
    })
}

/// A row with an icon column, a title and a line under it, as the prototype's `arow`.
fn arow(id: SharedString, lead: AnyElement, title: String, sub: String, end: Option<AnyElement>) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .min_h(px(50.))
        .pl(px(10.))
        .pr(px(8.))
        .py(px(6.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(10.))
        .child(div().w(px(20.)).flex_none().flex().justify_center().child(lead))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(div().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(title))
                .when(!sub.is_empty(), |d| d.child(div().truncate().text_size(px(12.5)).text_color(TEXT_3).child(sub))),
        )
        .children(end)
}

/// A one-line row, as the prototype's `trow`: its state's mark, the title, and a word at the end.
fn trow(id: SharedString, lead: AnyElement, title: String, meta: String, past: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(10.))
        .hover(|s| s.bg(FILL_2))
        .child(div().w(px(14.)).flex_none().flex().justify_center().child(lead))
        .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(if past { TEXT_3 } else { TEXT_BODY }).child(title))
        .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_4).child(meta))
}

fn mark(tone: Tone, id: SharedString) -> AnyElement {
    match tone {
        Tone::Working => spinner(id, 13., TEXT_3).into_any_element(),
        Tone::Done => icon("check", 13., SUCCESS_TEXT).into_any_element(),
        Tone::Quiet => icon("status-todo", 13., TEXT_3).into_any_element(),
        tone => ui::dot(7., tone_color(tone)).into_any_element(),
    }
}

impl Desktop {
    pub(crate) fn bot_panel(&mut self, bot: &BotInfo, mood: Mood, line: String, cx: &mut Context<Self>) -> Div {
        let round = |id: &'static str, glyph: &str| {
            div().id(id).size(px(32.)).rounded_full().flex().items_center().justify_center().bg(FILL_2).hover(|s| s.bg(FILL_4)).child(icon(glyph, 16., TEXT_2))
        };
        let settings = round("bot-panel-settings", "settings").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.change_tab(Tab::Settings, cx)));
        let close = round("bot-panel-close", "x").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.bot_screens.panel = Some(false);
            cx.notify();
        }));
        let top = crate::desktop::chrome::drag_area(div()).h(px(56.)).flex().items_center().justify_between().child(settings).child(close);
        let look = Look::decode(&bot.avatar);
        let look_of = bot.id.clone();
        let glow = Hsla::from(rgb(look.acc.light()));
        let hero = div()
            .pb(px(14.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(3.))
            .child(
                div()
                    .id("bot-panel-look")
                    .relative()
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .child(div().absolute().top(px(6.)).size(px(72.)).rounded_full().bg(glow.opacity(0.12)))
                    .child(ui::mascot(look, 84., mood))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_edit_look(&look_of, window, cx))),
            )
            .child(div().mt(px(8.)).text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(bot.name.clone()))
            .child(div().max_w(px(240.)).text_center().text_size(px(12.5)).line_height(px(17.)).text_color(TEXT_3).child(line))
            .child(self.bot_run_controls(bot, cx).mt(px(12.)));
        let library = self.bot_screens.chat.library;
        let seg = div().mb(px(18.)).flex().justify_center().child(ui::segmented_compact(
            vec![(false, "Activity"), (true, "Library")],
            library,
            |this: &mut Self, v, cx| {
                this.bot_screens.chat.library = v;
                cx.notify();
            },
            cx,
        ));
        let groups = if library { self.bot_library(bot, cx) } else { self.bot_activity(bot, cx) };
        let body = if groups.is_empty() {
            div()
                .pt(px(30.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(ui::mascot(look, 40., Mood::Asleep))
                .child(div().text_size(px(13.)).text_color(TEXT_3).child("Nothing yet"))
        } else {
            div().flex().flex_col().gap(px(18.)).children(groups)
        };
        div()
            .w(px(WIDTH))
            .flex_none()
            .h_full()
            .bg(SIDE)
            .border_l(px(0.5))
            .border_color(SEPARATOR)
            .child(div().id("bot-panel").size_full().overflow_y_scroll().px(px(14.)).pb(px(28.)).child(top).child(hero).child(seg).child(body))
    }

    fn bot_activity(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Vec<Div> {
        let entries = self.agents.bots.activity.get(&bot.id).cloned().unwrap_or_default();
        let now_ms = crate::util::now_ms();
        let mut now: Vec<AnyElement> = Vec::new();
        if let Some(home) = self.live_chat(bot) {
            for (i, d) in self.agents.delegations.of(&home).iter().filter(|d| !d.phase().settled()).enumerate() {
                let tone = if d.phase() == agents::delegations::Phase::Asking { Tone::Needs } else { Tone::Working };
                let child = d.child_id.clone();
                let secs = d.elapsed_ms(now_ms) / 1000;
                now.push(
                    trow(
                        SharedString::from(format!("bot-now-w-{i}")),
                        mark(tone, SharedString::from(format!("bot-now-spin-{i}"))),
                        d.title.clone(),
                        format!("{}m", secs / 60),
                        false,
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.delegated_open(&child, window, cx)))
                    .into_any_element(),
                );
            }
        }
        let lines = |of: Section| logic::lines(&entries, of);
        for (i, l) in lines(Section::Now).into_iter().enumerate() {
            now.push(self.panel_row(Section::Now, i, l, cx).into_any_element());
        }
        let next: Vec<AnyElement> =
            lines(Section::UpNext).into_iter().enumerate().map(|(i, l)| self.panel_row(Section::UpNext, i, l, cx).into_any_element()).collect();
        let autos: Vec<AnyElement> = self
            .agents
            .automations
            .items
            .iter()
            .filter(|a| a.bot_id == bot.id)
            .map(|a| (a.id.clone(), a.name.clone(), a.enabled, crate::automations::logic::when_label(&a.schedule)))
            .collect::<Vec<_>>()
            .into_iter()
            .enumerate()
            .map(|(i, (id, name, on, when))| {
                let switch = ui::switch(("bot-panel-auto", i), on)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.outbox.local.automation_enable(&id, !on)));
                arow(
                    SharedString::from(format!("bot-auto-{i}")),
                    icon("clock", 15., TEXT_3).into_any_element(),
                    name,
                    if bot.paused && on { format!("{when} · paused") } else { when },
                    Some(switch.into_any_element()),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.change_tab(Tab::Automations, cx)))
                .into_any_element()
            })
            .collect();
        let model = if bot.model.is_empty() { String::new() } else { format!(" · {}", bot.model) };
        let harness = theme::provider_name(bot.harness());
        let (name, state) = if bot.host.is_empty() {
            (channel::this_machine!().to_string(), "Awake")
        } else {
            let state = if bot.host_error.is_empty() { link_word(self.fleet.hosts.links.get(&bot.host)) } else { "Unavailable" };
            (self.host_name(&bot.host), state)
        };
        let thumb = div().w(px(62.)).h(px(44.)).flex_none().flex().items_center().justify_center().rounded(px(10.)).bg(FILL_3).child(ui::mascot(
            Look::decode(&bot.avatar),
            30.,
            if bot.paused { Mood::Asleep } else { Mood::Idle },
        ));
        let comp = div()
            .id("bot-computer")
            .w_full()
            .min_h(px(50.))
            .pl(px(10.))
            .pr(px(8.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(10.))
            .hover(|s| s.bg(FILL_2))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(name))
                    .child(div().truncate().text_size(px(12.5)).text_color(TEXT_3).child(format!("{state} · {harness}{model}"))),
            )
            .child(thumb)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.change_tab(Tab::Settings, cx)));
        [group("Now", None, now), group("Up next", None, next), group("Automations", None, autos), group("Computer", None, vec![comp.into_any_element()])]
            .into_iter()
            .flatten()
            .collect()
    }

    fn bot_library(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Vec<Div> {
        let live = self.live_chat(bot);
        let pins = self.bot_screens.chat.pins(&bot.name, live.as_deref());
        let pinned: Vec<AnyElement> = pins
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let id = p.id.clone();
                trow(SharedString::from(format!("bot-pin-{i}")), icon("pin", 13., TEXT_3).into_any_element(), p.text, p.who, false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.bot_jump(&id, cx)))
                    .into_any_element()
            })
            .collect();
        let lib = |id: &'static str, glyph: &str, title: &str, sub: String, tab: Tab, cx: &mut Context<Self>| {
            arow(id.into(), icon(glyph, 15., TEXT_3).into_any_element(), title.to_string(), sub, Some(icon("chevron-right", 12., TEXT_4).into_any_element()))
                .hover(|s| s.bg(FILL_2))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change_tab(tab, cx)))
                .into_any_element()
        };
        let memory = vec![
            lib("bot-lib-soul", "file", "soul.md", "Who it is and how it works".into(), Tab::Memory, cx),
            lib("bot-lib-memory", "memory-stick", "MEMORY.md", "What it has learned".into(), Tab::Memory, cx),
        ];
        let conns = if bot.connectors.is_empty() { "None yet".to_string() } else { bot.connectors.join(", ") };
        let abilities = vec![
            lib("bot-lib-skills", "sparkle", "Skills and tools", "What it can do".into(), Tab::Abilities, cx),
            lib("bot-lib-connectors", "link", "Connectors", conns, Tab::Connectors, cx),
        ];
        let entries = self.agents.bots.activity.get(&bot.id).cloned().unwrap_or_default();
        let history: Vec<AnyElement> = logic::lines(&entries, Section::Done)
            .into_iter()
            .take(8)
            .enumerate()
            .map(|(i, l)| self.panel_row(Section::Done, i, l, cx).into_any_element())
            .collect();
        [group("Pinned", None, pinned), group("Memory", None, memory), group("Abilities", None, abilities), group("History", None, history)]
            .into_iter()
            .flatten()
            .collect()
    }

    fn panel_row(&mut self, of: Section, i: usize, l: Line, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = l.open.clone();
        let meta = match &l.pr {
            Some((_, n)) => format!("#{n} · {}", l.word),
            None => l.word.to_string(),
        };
        trow(
            SharedString::from(format!("bot-panel-{of:?}-{i}")),
            mark(l.tone, SharedString::from(format!("bot-panel-spin-{of:?}-{i}"))),
            l.title,
            meta,
            of == Section::Done,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| match &open {
            Some(Open::Ticket(id)) => this.show_ticket_on_board(id, window, cx),
            Some(Open::Chat(agent)) => this.open_bot_session(agent, window, cx),
            None => {}
        }))
    }

    /// A run or hand-off's session: the bot's own chat shows here; any other opens where it lives.
    fn open_bot_session(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        let home = self.shown_bot().is_some_and(|b| !b.terminal_id.is_empty() && self.agents.get(agent).is_some_and(|a| a.terminal_id == b.terminal_id));
        if home {
            self.change_tab(Tab::Chat, cx);
        } else {
            self.focus_agent(agent, window, cx);
        }
    }
}
