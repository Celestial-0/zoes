//! Inspector for the selected bot's activity, schedules and saved work.

mod library;
pub(crate) mod logic;
mod review;
mod sheets;
mod worker_log;

use super::soul::settings::link_word;
use super::tab::Tab;
use crate::bots::colors::*;
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use agents::bots::{BotInfo, Suggestion};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use logic::{EARLIER_SHOWN, Line, Open, Section, Shelf, Tone};
use std::time::Duration;
use theme::{Token, icon, spinner};
use ui::{Look, Mood};

pub(crate) const WIDTH: f32 = 288.;
/// How long the Library's search waits for typing to stop before asking pocketd.
const SEARCH_AFTER: Duration = Duration::from_millis(250);

/// The panel's own state: what it shows, how far Earlier is unfolded, and the Library's search and pages.
pub(crate) struct Panel {
    pub(crate) earlier_open: bool,
    pub(crate) search: Entity<InputState>,
    /// The search as typed when it last settled; the Library asks for this, not each keystroke.
    pub(crate) searched: String,
    pub(crate) filter: logic::Filter,
    pub(crate) oldest_first: bool,
    pub(crate) shelf: Shelf,
    pub(crate) scroll: ScrollHandle,
    typed: u64,
    editor: Option<sheets::Editor>,
    searching: bool,
    pub(crate) locate: Option<String>,
    reviews: review::Reviews,
}

impl Panel {
    /// Back to the home, Earlier folded and no search: how a newly shown bot's panel starts.
    pub(crate) fn reset(&mut self, window: &mut Window, cx: &mut App) {
        self.locate = None;
        self.earlier_open = false;
        self.typed += 1;
        self.searching = false;
        self.filter = logic::Filter::All;
        self.oldest_first = false;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.editor = None;
        self.reviews.clear();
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
            earlier_open: false,
            locate: None,
            search,
            searched: String::new(),
            filter: logic::Filter::All,
            oldest_first: false,
            shelf: Shelf::default(),
            scroll: ScrollHandle::new(),
            typed: 0,
            editor: None,
            searching: false,
            reviews: review::Reviews::default(),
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
            .justify_between()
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
        .min_h(px(48.))
        .pl(px(8.))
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
    pub(crate) fn bot_panel(&mut self, bot: &BotInfo, mood: Mood, cx: &mut Context<Self>) -> Div {
        let shell = |content: AnyElement| div().w(px(WIDTH)).flex_none().h_full().border_l(px(0.5)).border_color(SEPARATOR).child(content);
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
        let (line, ink) = self.panel_status(bot);
        let hero = div()
            .mt(px(24.))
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
                    .child(ui::mascot::preview(SharedString::from(format!("panel-preview-{}", bot.id)), look, 84., mood, cx.reduce_motion() || self.capturing))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_bot_settings(window, cx))),
            )
            .child(div().mt(px(8.)).text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(bot.name.clone()))
            .child(div().max_w(px(240.)).text_center().text_size(px(12.5)).line_height(px(17.)).text_color(ink).truncate().child(line))
            .child(self.bot_run_controls(bot, cx).mt(px(14.)));
        let library = self.bot_screens.chat.library;
        let seg = div().mb(px(18.)).flex().justify_center().child(ui::segmented_compact(
            vec![(false, "Activity"), (true, "Library")],
            library,
            |this: &mut Self, v, cx| {
                if v {
                    this.bot_screens.pane.shelf.forget();
                }
                this.bot_screens.chat.library = v;
                this.bot_screens.pane.scroll.set_offset(point(px(0.), px(0.)));
                this.ask_memory();
                cx.notify();
            },
            cx,
        ));
        let (lead, groups) = if library {
            (self.bot_screens.pane.searching.then(|| self.library_bar(cx)), self.bot_library(bot, cx))
        } else {
            (None, self.bot_activity(bot, cx))
        };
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
                .size_full()
                .flex()
                .flex_col()
                .px(px(16.))
                .child(top)
                .child(
                    div()
                        .id("bot-panel")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .pb(px(28.))
                        .when(library, |d| d.on_scroll(cx.listener(|this, _: &ScrollEvent, _, cx| this.library_scrolled(cx))))
                        .child(hero)
                        .child(seg)
                        .children(lead)
                        .child(body),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn panel_status(&self, bot: &BotInfo) -> (&'static str, Token) {
        use super::status::{Tone, line};
        if !bot.host.is_empty() && (!bot.host_error.is_empty() || link_word(self.fleet.hosts.links.get(&bot.host)) != "Online") {
            return ("Offline", FAILED_TEXT);
        }
        if bot.paused {
            return ("Paused", TEXT_2);
        }
        let state = line(bot, &self.agents.list, &self.agents.pending, crate::util::now_ms());
        if !bot.needs.is_empty() || state.tone == Tone::Waiting {
            return ("Needs you", WAITING_TEXT);
        }
        if bot.running > 0 || state.tone == Tone::Working {
            return ("Working", WORKING);
        }
        match state.tone {
            Tone::Failed => ("Failed", FAILED_TEXT),
            Tone::SettingUp => ("Getting set up", TEXT_2),
            _ => ("Available", SUCCESS_TEXT),
        }
    }

    fn bot_activity(&mut self, bot: &BotInfo, cx: &mut Context<Self>) -> Vec<Div> {
        let mut entries = self.agents.bots.activity.get(&bot.id).map_or_else(Vec::new, |e| e.to_vec());
        entries.retain(|e| e.kind != "worker" && e.kind != "memory");
        let now_ms = crate::util::now_ms();
        let mut now = Vec::new();
        let mut threads: Vec<_> = self
            .thread_list(bot)
            .into_iter()
            .rev()
            .enumerate()
            .map(|(i, d)| {
                div()
                    .id(("panel-thread", i))
                    .h(px(36.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(10.))
                    .hover(|s| s.bg(FILL_2))
                    .cursor_pointer()
                    .child(crate::bot_chat::pixels::worker_mark(d, "panel", cx))
                    .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(TEXT_BODY).child(d.title.clone()))
                    .child(icon("split-right", 14., TEXT_2))
                    .on_click(self.open_thread_action(bot, d, cx))
                    .into_any_element()
            })
            .collect();
        threads.push(
            trow("new-panel-thread".into(), icon("plus", 14., TEXT_2).into_any_element(), "New thread".into(), String::new())
                .cursor_pointer()
                .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open(Overlay::NewThread, w, cx)))
                .into_any_element(),
        );
        let activity = div()
            .id("agent-activity")
            .cursor_pointer()
            .text_color(TEXT_2)
            .text_size(px(12.))
            .child("Agent activity")
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open(Overlay::BotActivity, w, cx)));
        let lines = |of: Section| logic::lines(&entries, of);
        for (i, l) in lines(Section::Now).into_iter().enumerate() {
            now.push(self.panel_row(Section::Now, i, l, now_ms, cx).into_any_element());
        }
        let next: Vec<AnyElement> =
            lines(Section::UpNext).into_iter().enumerate().map(|(i, l)| self.panel_row(Section::UpNext, i, l, now_ms, cx).into_any_element()).collect();
        let autos = self.schedule_rows(bot, cx);
        let plus = ui::icon_button_sized("panel-add-auto", "plus", 22., TEXT_2)
            .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open_panel_editor(false, w, cx)));
        let name = if bot.host.is_empty() { channel::this_machine!().to_string() } else { self.host_name(&bot.host) };
        let choices = self.bot_choices();
        let provider = choices.available(&bot.host).iter().find(|h| h.id == bot.harness() && h.pickable());
        let access = match provider {
            None => "Unavailable",
            Some(h) if h.ask_only => "Ask",
            _ => super::soul::settings::ACCESSES.iter().find(|(v, _)| *v == bot.access).map_or("Ask", |(_, v)| *v),
        };
        let comp = arow(
            "bot-computer".into(),
            icon("machine-laptop", 19., TEXT_2).into_any_element(),
            name,
            access.to_string(),
            Some(icon("chevron-right", 13., TEXT_2).into_any_element()),
        )
        .cursor_pointer()
        .hover(|s| s.bg(FILL_2))
        .on_click(cx.listener(|this, _: &ClickEvent, w, cx| this.open_bot_settings(w, cx)));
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
        let suggested = self.agents.bots.suggestions.get(&bot.id).cloned().unwrap_or_default();
        let suggestions = suggested.iter().enumerate().map(|(i, s)| self.suggestion_row(&bot.id, i, s, cx).into_any_element()).collect();
        [
            group("Suggestions", None, suggestions),
            group("Threads", Some(activity.into_any_element()), threads),
            group("Automations", Some(plus.into_any_element()), autos),
            group("Computer", None, vec![comp.into_any_element()]),
            group("Now", None, now),
            group("Up next", None, next),
            group("This week", None, week),
            group("Earlier", None, before),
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
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_line(open.as_ref(), window, cx)))
    }

    fn open_line(&mut self, open: Option<&Open>, window: &mut Window, cx: &mut Context<Self>) {
        match open {
            Some(Open::Ticket(id)) => self.show_ticket_on_board(id, window, cx),
            Some(Open::Chat(agent)) => self.open_bot_session(agent, window, cx),
            Some(Open::Log(task)) => self.open_worker_log(task, window, cx),
            None => {}
        }
    }

    /// A suggestion: what failed and why, opening its evidence when pressed, with Ask bot and Dismiss.
    fn suggestion_row(&mut self, bot: &str, i: usize, s: &Suggestion, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = logic::evidence(s);
        let (bot_id, suggestion) = (bot.to_string(), s.clone());
        let ask = ui::button(("bot-suggestion-ask", i), ui::Variant::Ghost, None, "Ask bot").h(px(24.)).on_click(cx.listener({
            let (bot_id, suggestion) = (bot_id.clone(), suggestion.clone());
            move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.ask_about_suggestion(&bot_id, &suggestion, window, cx);
            }
        }));
        let dismiss = ui::button(("bot-suggestion-dismiss", i), ui::Variant::Ghost, None, "Dismiss").h(px(24.)).on_click(cx.listener(
            move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.outbox.local.bot_suggestion_dismiss(&bot_id, &suggestion.id);
            },
        ));
        let buttons = div().pt(px(4.)).flex().gap(px(6.)).child(ask).child(dismiss);
        div()
            .id(("bot-suggestion", i))
            .px(px(8.))
            .py(px(6.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .rounded(px(10.))
            .hover(|s| s.bg(FILL_2))
            .cursor_pointer()
            .child(div().truncate().text_size(px(13.)).text_color(TEXT_BODY).child(s.title.clone()))
            .when(!s.why.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(TEXT_3).line_clamp(2).child(s.why.clone())))
            .child(buttons)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_line(open.as_ref(), window, cx)))
    }

    /// Tells the shown bot about suggestion `s` in its Home chat, where its own start and approval settings apply, and
    /// takes the suggestion down. With no Home chat open the text is added to the composer instead.
    fn ask_about_suggestion(&mut self, bot: &str, s: &Suggestion, window: &mut Window, cx: &mut Context<Self>) {
        let text = logic::ask_text(s);
        if self.shown_bot().is_some_and(|b| b.id == bot && self.live_chat(&b).is_some()) {
            self.bot_resend(&text, None, Vec::new(), cx);
            self.outbox.local.bot_suggestion_dismiss(bot, &s.id);
        } else {
            self.bot_screens.chat.input.update(cx, |i, cx| {
                let draft = i.value();
                if !draft.contains(&text) {
                    let value = if draft.trim().is_empty() { text } else { format!("{}\n\n{text}", draft.trim_end()) };
                    i.set_value(value, window, cx);
                }
            });
        }
        self.change_tab(Tab::Chat, cx);
    }

    pub(crate) fn open_worker_log(&mut self, task: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open(crate::desktop::chrome::Overlay::WorkerLog(task.into()), window, cx)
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
