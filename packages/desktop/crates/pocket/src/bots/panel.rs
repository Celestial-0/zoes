//! The panel beside a bot's chat: the bot itself, then Activity (what it does now, what is up next, its automations,
//! what it did this week and before, and the computer it runs on) or Library (the images, links, files and pins from
//! its chat). Opening a thread replaces the panel with its chat.

mod library;
pub(crate) mod logic;
mod worker_log;

use super::soul::settings::link_word;
use super::tab::Tab;
use crate::bots::colors::*;
use crate::desktop::Desktop;
use agents::bots::BotInfo;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use logic::{EARLIER_SHOWN, Line, Open, Section, Shelf, Tone, View};
use std::time::Duration;
use theme::{Token, icon, spinner};
use ui::{Look, Mood};

pub(crate) const WIDTH: f32 = 288.;
/// How long the Library's search waits for typing to stop before asking pocketd.
const SEARCH_AFTER: Duration = Duration::from_millis(250);

/// The panel's own state: what it shows, how far Earlier is unfolded, and the Library's search and pages.
pub(crate) struct Panel {
    pub(crate) view: View,
    pub(crate) earlier_open: bool,
    pub(crate) search: Entity<InputState>,
    /// The search as typed when it last settled; the Library asks for this, not each keystroke.
    pub(crate) searched: String,
    pub(crate) filter: logic::Filter,
    pub(crate) oldest_first: bool,
    pub(crate) shelf: Shelf,
    pub(crate) scroll: ScrollHandle,
    typed: u64,
}

impl Panel {
    /// Back to the home, Earlier folded and no search: how a newly shown bot's panel starts.
    pub(crate) fn reset(&mut self, window: &mut Window, cx: &mut App) {
        self.view = View::Home;
        self.earlier_open = false;
        self.searched.clear();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Desktop>) -> (Self, Vec<Subscription>) {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search this chat"));
        let subs = vec![cx.subscribe(&search, |this: &mut Desktop, s, ev: &InputEvent, cx| {
            if !matches!(ev, InputEvent::Change) {
                return;
            }
            let text = s.read(cx).value().trim().to_string();
            this.bot_screens.pane.typed += 1;
            let typed = this.bot_screens.pane.typed;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SEARCH_AFTER).await;
                this.update(cx, |d, cx| {
                    if d.bot_screens.pane.typed == typed {
                        d.bot_screens.pane.searched = text;
                        cx.notify();
                    }
                })
            })
            .detach();
        })];
        let panel = Self {
            view: View::Home,
            earlier_open: false,
            search,
            searched: String::new(),
            filter: logic::Filter::All,
            oldest_first: false,
            shelf: Shelf::default(),
            scroll: ScrollHandle::new(),
            typed: 0,
        };
        (panel, subs)
    }
}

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
fn trow(id: SharedString, lead: AnyElement, title: String, meta: String) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(36.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(10.))
        .hover(|s| s.bg(FILL_2))
        .child(div().min_w(px(14.)).flex_none().flex().justify_center().child(lead))
        .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(TEXT_BODY).child(title))
        .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_4).child(meta))
}

fn mark(tone: Tone, id: SharedString) -> AnyElement {
    match logic::mark(tone) {
        Some(m) => ui::step_mark(m, 14.).into_any_element(),
        None => spinner(id, 13., tone_color(tone)).into_any_element(),
    }
}

impl Desktop {
    pub(crate) fn bot_panel(&mut self, bot: &BotInfo, mood: Mood, line: String, cx: &mut Context<Self>) -> Div {
        let shell = |content: AnyElement| div().w(px(WIDTH)).flex_none().h_full().bg(SIDE).border_l(px(0.5)).border_color(SEPARATOR).child(content);
        if let View::Worker(task) = self.bot_screens.pane.view.clone()
            && let Some(log) = self.bot_worker_log(bot, &task, cx)
        {
            return shell(log);
        }
        let round = |id: &'static str, glyph: &str| {
            div().id(id).size(px(32.)).rounded_full().flex().items_center().justify_center().bg(FILL_2).hover(|s| s.bg(FILL_4)).child(icon(glyph, 16., TEXT_2))
        };
        let settings = round("bot-panel-settings", "settings").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_bot_settings(window, cx)));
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
                if v {
                    this.bot_screens.pane.shelf.forget();
                }
                this.bot_screens.chat.library = v;
                cx.notify();
            },
            cx,
        ));
        let (lead, groups) = if library { (Some(self.library_bar(cx)), self.bot_library(bot, cx)) } else { (None, self.bot_activity(bot, cx)) };
        let body = if groups.is_empty() {
            div()
                .pt(px(30.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(ui::mascot(look, 40., Mood::Asleep))
                .child(div().text_size(px(13.)).text_color(TEXT_3).child(if library { "Nothing kept yet" } else { "Nothing yet" }))
        } else {
            div().flex().flex_col().gap(px(18.)).children(groups)
        };
        let scroll = self.bot_screens.pane.scroll.clone();
        shell(
            div()
                .id("bot-panel")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .px(px(16.))
                .pb(px(28.))
                .when(library, |d| d.on_scroll(cx.listener(|this, _: &ScrollEvent, _, cx| this.library_scrolled(cx))))
                .child(top)
                .child(hero)
                .child(seg)
                .children(lead)
                .child(body)
                .into_any_element(),
        )
    }

    fn bot_activity(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Vec<Div> {
        let entries = self.agents.bots.activity.get(&bot.id).cloned().unwrap_or_default();
        let now_ms = crate::util::now_ms();
        let mut now: Vec<AnyElement> = Vec::new();
        if let Some(home) = self.live_chat(bot) {
            for (i, d) in self.agents.delegations.of(&home).iter().filter(|d| !d.phase().settled()).enumerate() {
                let meta = logic::age(d.created_at, now_ms);
                let thread = trow(SharedString::from(format!("bot-now-w-{i}")), crate::bot_chat::pixels::worker_mark(d, "panel", cx), d.title.clone(), meta)
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .on_click(self.open_thread_action(bot, d, cx));
                let split = ui::icon_button_sized(SharedString::from(format!("bot-now-split-{i}")), "split-right", 14., TEXT_2)
                    .on_click(self.open_thread_action(bot, d, cx));
                now.push(div().flex().items_center().child(thread).child(split).into_any_element());
            }
        }
        let lines = |of: Section| logic::lines(&entries, of);
        for (i, l) in lines(Section::Now).into_iter().enumerate() {
            now.push(self.panel_row(Section::Now, i, l, now_ms, cx).into_any_element());
        }
        let next: Vec<AnyElement> =
            lines(Section::UpNext).into_iter().enumerate().map(|(i, l)| self.panel_row(Section::UpNext, i, l, now_ms, cx).into_any_element()).collect();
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
        let (week, earlier) = logic::done_by_week(&entries, now_ms);
        let week: Vec<AnyElement> = week.into_iter().enumerate().map(|(i, l)| self.panel_row(Section::Done, i, l, now_ms, cx).into_any_element()).collect();
        let open = self.bot_screens.pane.earlier_open;
        let folded = earlier.len() > EARLIER_SHOWN && !open;
        let mut before: Vec<AnyElement> = earlier
            .into_iter()
            .take(if open { usize::MAX } else { EARLIER_SHOWN })
            .enumerate()
            .map(|(i, l)| self.panel_row(Section::Done, week.len() + i, l, now_ms, cx).into_any_element())
            .collect();
        if folded {
            let more = div().py(px(2.)).flex().justify_center().child(ui::button("bot-panel-more", ui::Variant::Ghost, None, "Show more").h(px(26.)).on_click(
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.bot_screens.pane.earlier_open = true;
                    cx.notify();
                }),
            ));
            before.push(more.into_any_element());
        }
        [
            group(
                if self.thread_list(bot).is_empty() { "Now" } else { "Threads" },
                (!self.thread_list(bot).is_empty()).then(|| {
                    div()
                        .id("agent-activity")
                        .ml_auto()
                        .cursor_pointer()
                        .text_color(TEXT_2)
                        .text_size(px(12.))
                        .child("Agent activity")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.show_threads(crate::bot_chat::threads::View::Activity, cx)))
                        .into_any_element()
                }),
                now,
            ),
            group("Up next", None, next),
            group("Automations", None, autos),
            group("This week", None, week),
            group("Earlier", None, before),
            group("Computer", None, vec![comp.into_any_element()]),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn panel_row(&mut self, of: Section, i: usize, l: Line, now_ms: i64, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = l.open.clone();
        let when = match (of, l.at > 0) {
            (Section::Done, _) => logic::age(l.at, now_ms),
            (_, true) => format!("{} · {}", l.word.to_lowercase(), logic::age(l.at, now_ms)),
            (_, false) => l.word.to_lowercase(),
        };
        let meta = match &l.pr {
            Some((_, n)) => format!("#{n} · {when}"),
            None => when,
        };
        trow(SharedString::from(format!("bot-panel-{of:?}-{i}")), mark(l.tone, SharedString::from(format!("bot-panel-spin-{of:?}-{i}"))), l.title, meta)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| match &open {
                Some(Open::Ticket(id)) => this.show_ticket_on_board(id, window, cx),
                Some(Open::Chat(agent)) => this.open_bot_session(agent, window, cx),
                None => {}
            }))
    }

    /// Shows worker `task`'s log in the panel, opening the panel if it was shut; the chat keeps its place.
    pub(crate) fn open_worker_log(&mut self, task: &str, cx: &mut Context<Self>) {
        self.bot_screens.threads.reset();
        self.bot_screens.pane.view = View::Worker(task.to_string());
        self.bot_screens.panel = Some(true);
        self.bot_screens.pane.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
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
