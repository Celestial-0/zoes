//! The Inspector's Logs tab: the app in front's log as it is written, and the crashes, each of which can go to the chat.

use super::{Load, menu_item, note};
use ::device::logs::{Change, Crash, Level, Line, Log, Logged, crashes, watch};
use ::device::{Events, api};
use chrono::{Local, TimeZone};
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;
use std::time::Duration;
use theme::*;

/// How many lines, and frames of a crash, go to a chat: enough to say what happened.
const LINES: usize = 80;
const FRAMES: usize = 20;
const LOOK_EVERY: Duration = Duration::from_secs(3);

pub(super) enum LogsEvent {
    /// Put this in the chat's composer.
    Quote(String),
    /// The crash of this id was dismissed, which a log opened again must know.
    PutAway(String),
}

/// The crashes dismissed on each device, which outlive the log they were dismissed in: the Logs tab makes its log anew
/// each time it is opened.
#[derive(Default)]
pub(super) struct PutAway(HashSet<(String, String)>);

impl PutAway {
    pub(super) fn add(&mut self, device: &str, crash: String) {
        self.0.insert((device.to_string(), crash));
    }

    pub(super) fn on(&self, device: &str) -> HashSet<String> {
        self.0.iter().filter(|(d, _)| d == device).map(|(_, crash)| crash.clone()).collect()
    }
}

/// Which app's log shows.
#[derive(Clone, Debug, PartialEq)]
enum Of {
    /// The one in front, and once it is gone the last that was.
    Front(Option<api::App>),
    Device,
}

impl Of {
    /// Takes the app now in front; true when the log is another app's from here on.
    fn follow(&mut self, now: api::App) -> bool {
        let Of::Front(last) = self else { return false };
        if now.home || now.id.is_empty() {
            return false;
        }
        let other = last.as_ref().is_none_or(|l| l.id != now.id);
        *last = Some(now);
        other
    }

    fn app(&self) -> Option<&str> {
        match self {
            Of::Front(app) => app.as_ref().map(|a| a.id.as_str()),
            Of::Device => Some(""),
        }
    }

    fn name(&self) -> String {
        match self {
            Of::Front(Some(app)) => app.name.clone(),
            Of::Front(None) => "App in front".into(),
            Of::Device => "Whole device".into(),
        }
    }
}

/// The crashes the device knows of, the newest first.
#[derive(Default)]
struct Crashes {
    all: Vec<Crash>,
    /// Those there were when the log was opened; None until the device has told.
    old: Option<HashSet<String>>,
    put_away: HashSet<String>,
}

impl Crashes {
    /// Takes what the device knows of now; true when that has changed.
    fn told(&mut self, all: Vec<Crash>) -> bool {
        self.old.get_or_insert_with(|| all.iter().map(|c| c.id.clone()).collect());
        let changed = all != self.all;
        self.all = all;
        changed
    }

    /// The one to show: the newest of the app whose log shows, or of any with the whole device's, unless put away.
    fn newest(&self, of: &Of) -> Option<&Crash> {
        let app = of.app()?;
        self.all.iter().find(|c| app.is_empty() || c.app == app).filter(|c| !self.put_away.contains(&c.id))
    }

    /// Whether the one to show happened while the log was open.
    fn just_now(&self, of: &Of) -> bool {
        self.newest(of).is_some_and(|c| self.old.as_ref().is_some_and(|old| !old.contains(&c.id)))
    }
}

const LEVELS: [(Level, &str); 3] = [(Level::Debug, "Everything"), (Level::Warn, "Warnings"), (Level::Error, "Errors")];

pub(super) struct Logs {
    page: String,
    device: api::Info,
    of: Of,
    least: Level,
    log: Load<Log>,
    list: ListState,
    crashes: Crashes,
    /// The open dropdown.
    open: Option<&'static str>,
    query: Entity<InputState>,
    _query: Subscription,
    _events: Option<(Events, Task<()>)>,
    _look: Task<()>,
}

impl EventEmitter<LogsEvent> for Logs {}

impl Logs {
    /// `put_away` is the crashes of the device that were dismissed before, in a log since closed.
    pub(super) fn new(page: String, device: api::Info, put_away: HashSet<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let _query = cx.subscribe(&query, |l, query, _: &InputEvent, cx| {
            let what = query.read(cx).value().to_string();
            if let Load::Ready(log) = &mut l.log
                && log.look_for(&what)
            {
                l.list.reset(log.shown().len());
                cx.notify();
            }
        });
        let (at, id) = (page.clone(), device.id.clone());
        let _look = cx.spawn(async move |this, cx| {
            loop {
                let (at, id) = (at.clone(), id.clone());
                let (front, died) = cx.background_executor().spawn(async move { (api::front_app(&at, &id), crashes(&at, &id)) }).await;
                if this.update(cx, |l, cx| l.looked(front, died, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(LOOK_EVERY).await;
            }
        });
        Self {
            page,
            device,
            of: Of::Front(None),
            least: Level::Debug,
            log: Load::Waiting,
            list: ListState::new(0, ListAlignment::Bottom, px(200.)),
            crashes: Crashes { put_away, ..Crashes::default() },
            open: None,
            query,
            _query,
            _events: None,
            _look,
        }
    }

    fn looked(&mut self, front: Result<api::App, String>, died: Result<Vec<Crash>, String>, cx: &mut Context<Self>) {
        if died.is_ok_and(|died| self.crashes.told(died)) {
            cx.notify();
        }
        match front {
            // The app under one that crashed comes to the front, but the crash is what the user wants to read about.
            Ok(_) if self.crashes.just_now(&self.of) => {}
            Ok(app) => {
                if self.of.follow(app) {
                    self.read(cx);
                }
            }
            Err(why) if matches!((&self.log, &self.of), (Load::Waiting, Of::Front(None))) => {
                self.log = Load::Failed(why);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Reads the log afresh, as what is asked of it has changed.
    fn read(&mut self, cx: &mut Context<Self>) {
        (self.log, self._events) = (Load::Waiting, None);
        self.list.reset(0);
        cx.notify();
        let Some(app) = self.of.app() else { return };
        let (tell, mut told) = unbounded();
        let events = watch(&self.page, &self.device.id, app, self.least, move |l| drop(tell.unbounded_send(l)));
        let heard = cx.spawn(async move |this, cx| {
            while let Some(logged) = told.next().await {
                if this.update(cx, |l, cx| l.heard(logged, cx)).is_err() {
                    break;
                }
            }
        });
        self._events = Some((events, heard));
    }

    /// None is the log starting over, which tells its last minutes again.
    fn heard(&mut self, logged: Option<Logged>, cx: &mut Context<Self>) {
        match logged {
            Some(Logged { error, .. }) if !error.is_empty() => {
                if !matches!(&self.log, Load::Ready(log) if !log.is_empty()) {
                    self.log = Load::Failed(error);
                }
            }
            Some(Logged { lines, dropped, .. }) => {
                let Load::Ready(log) = &mut self.log else { return };
                log.miss(dropped);
                let Change { gone, new } = log.add(lines);
                self.list.splice(0..gone, 0);
                let end = self.list.item_count();
                self.list.splice(end..end, new);
            }
            None => {
                let mut log = Log::default();
                log.look_for(&self.query.read(cx).value());
                self.log = Load::Ready(log);
                self.list.reset(0);
            }
        }
        cx.notify();
    }

    fn pick(&mut self, of: Of, cx: &mut Context<Self>) {
        (self.of, self.open) = (of, None);
        self.read(cx);
    }

    fn set_least(&mut self, least: Level, cx: &mut Context<Self>) {
        (self.least, self.open) = (least, None);
        self.read(cx);
    }

    fn ask_lines(&mut self, cx: &mut Context<Self>) {
        if let Load::Ready(log) = &self.log
            && !log.shown().is_empty()
        {
            cx.emit(LogsEvent::Quote(format!("{}’s log on {}:\n\n```\n{}\n```\n\n", self.of.name(), on(&self.device), log.tail(LINES))));
        }
    }

    fn dropdown(&self, id: &'static str, now: String, items: impl IntoIterator<Item = Stateful<Div>>, cx: &mut Context<Self>) -> Div {
        let open = self.open == Some(id);
        let shut = cx.listener(move |l, _: &MouseDownEvent, _, cx| {
            if l.open == Some(id) {
                l.open = None;
                cx.notify();
            }
        });
        let menu = open.then(|| ui::dropdown(26., ui::pop(div().occlude().w(px(180.)).p(px(5.)).flex().flex_col()).children(items).on_mouse_down_out(shut)));
        div()
            .relative()
            .min_w_0()
            .child(ui::popover_trigger(
                div()
                    .id(id)
                    .h(px(24.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(TEXT_2)
                    .hover(|s| s.bg(FILL_2))
                    .child(div().min_w_0().truncate().child(now))
                    .child(icon("chevron-down", 13., TEXT_2)),
                open,
                {
                    let this = cx.entity().downgrade();
                    move |_, _, cx| {
                        _ = this.update(cx, |l, cx| {
                            l.open = if l.open == Some(id) { None } else { Some(id) };
                            cx.notify();
                        })
                    }
                },
            ))
            .children(menu)
    }

    fn bar(&self, cx: &mut Context<Self>) -> Div {
        let apps = [(Of::Front(None), "App in front"), (Of::Device, "Whole device")].map(|(of, name)| {
            let on = matches!((&of, &self.of), (Of::Front(_), Of::Front(_)) | (Of::Device, Of::Device));
            menu_item(name, name, on).on_click(cx.listener(move |l, _: &ClickEvent, _, cx| l.pick(of.clone(), cx)))
        });
        let levels = LEVELS
            .map(|(level, name)| menu_item(name, name, level == self.least).on_click(cx.listener(move |l, _: &ClickEvent, _, cx| l.set_least(level, cx))));
        let level = LEVELS.iter().find(|(l, _)| *l == self.least).map_or("Everything", |(_, name)| name);
        div()
            .flex_none()
            .px(px(8.))
            .pb(px(6.))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.dropdown("log-of", self.of.name(), apps, cx))
            .child(self.dropdown("log-level", level.into(), levels, cx))
            .child(div().flex_1())
            .child(glyph("log-clear", "trash", "Clear").on_click(cx.listener(|l, _: &ClickEvent, _, cx| {
                if let Load::Ready(log) = &mut l.log {
                    log.clear();
                    l.list.reset(0);
                    cx.notify();
                }
            })))
            .child(glyph("log-ask", "conversation", "Send to chat").on_click(cx.listener(|l, _: &ClickEvent, _, cx| l.ask_lines(cx))))
    }

    fn crash(&self, crash: &Crash, cx: &mut Context<Self>) -> Div {
        let (ask, id) = (about(crash, &self.device), crash.id.clone());
        div()
            .mx(px(12.))
            .mb(px(8.))
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(10.))
            .bg(FILL_1)
            .shadow(vec![ui::ring(SEPARATOR, 1.)])
            .text_size(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(icon("warning", 13., FAILED_TEXT))
                    .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(format!(
                        "{} {}",
                        crash.app,
                        if crash.hang { "stopped answering" } else { "crashed" }
                    )))
                    .child(div().text_size(px(11.)).text_color(TEXT_3).child(clock(crash.at))),
            )
            .child(div().line_clamp(4).text_color(TEXT_2).child(crash.what.clone()))
            .when(!crash.r#where.is_empty(), |d| d.child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(TEXT_3).child(crash.r#where.clone())))
            .child(
                div()
                    .pt(px(4.))
                    .flex()
                    .gap(px(6.))
                    .child(
                        ui::quick_button(SharedString::from(format!("ask-{id}")), Some("conversation"), "Send to chat")
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(LogsEvent::Quote(ask.clone())))),
                    )
                    .child(ui::quick_button(SharedString::from(format!("hide-{id}")), None, "Dismiss").on_click(cx.listener(
                        move |l, _: &ClickEvent, _, cx| {
                            l.crashes.put_away.insert(id.clone());
                            cx.emit(LogsEvent::PutAway(id.clone()));
                            cx.notify();
                        },
                    ))),
            )
    }
}

/// What the log says of lines the device wrote faster than they could be sent.
fn missed(lines: usize) -> Option<String> {
    match lines {
        0 => None,
        1 => Some("1 line came too fast to show.".into()),
        n => Some(format!("{n} lines came too fast to show.")),
    }
}

fn glyph(id: &'static str, name: &'static str, tip: &'static str) -> Stateful<Div> {
    ui::icon_button_sized(id, name, 24., TEXT_2).tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
}

fn clock(at: i64) -> String {
    Local.timestamp_millis_opt(at).single().map(|t| t.format("%H:%M:%S").to_string()).unwrap_or_default()
}

fn on(device: &api::Info) -> String {
    if device.os.is_empty() {
        return device.name.clone();
    }
    let os = if device.platform == "android" { format!("Android {}", device.os) } else { device.os.clone() };
    format!("{} ({os})", device.name)
}

/// What a chat is told of a crash.
fn about(crash: &Crash, device: &api::Info) -> String {
    let what = if crash.hang { "stopped answering" } else { "crashed" };
    let mut text = format!("{} {what} on {}: {}\n", crash.app, on(device), crash.what);
    if !crash.r#where.is_empty() {
        text += &format!("In {}\n", crash.r#where);
    }
    if !crash.stack.is_empty() {
        text += &format!("\n```\n{}\n```\n", crash.stack[..crash.stack.len().min(FRAMES)].join("\n"));
    }
    text + "\n"
}

fn row(line: &Line, whole: bool) -> Div {
    let color: Token = match line.level {
        Level::Error | Level::Fatal => FAILED_TEXT,
        Level::Warn => WAITING,
        Level::Debug => TEXT_3,
        Level::Info => TEXT_2,
    };
    let from = match (whole, line.tag.is_empty()) {
        (true, false) => format!("{} · {}", line.app, line.tag),
        (true, true) => line.app.clone(),
        (false, _) => line.tag.clone(),
    };
    div()
        .w_full()
        .px(px(14.))
        .py(px(3.))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .text_size(px(10.5))
                .text_color(TEXT_4)
                .child(div().flex_none().child(clock(line.at)))
                .child(div().min_w_0().truncate().child(from)),
        )
        .child(div().font_family(MONO).text_size(px(11.)).line_clamp(8).text_color(color).child(line.text.clone()))
}

impl Render for Logs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let whole = self.of == Of::Device;
        let body = match &self.log {
            Load::Failed(why) => div().px(px(12.)).child(note(&format!("Couldn't read the log: {why}"))).into_any_element(),
            Load::Waiting if self.of.app().is_none() => div().px(px(12.)).child(note("Open an app on the device to see its log.")).into_any_element(),
            Load::Waiting => div().px(px(12.)).child(note("Reading the log…")).into_any_element(),
            Load::Ready(log) if log.is_empty() => div().px(px(12.)).child(note("Nothing logged in the last 5 minutes.")).into_any_element(),
            Load::Ready(log) if log.shown().is_empty() => div().px(px(12.)).child(note("No line matches.")).into_any_element(),
            Load::Ready(_) => list(
                self.list.clone(),
                cx.processor(move |l, i, _, _| match &l.log {
                    Load::Ready(log) => log.shown().get(i).map_or_else(div, |line| row(line, whole)).into_any_element(),
                    _ => div().into_any_element(),
                }),
            )
            .size_full()
            .into_any_element(),
        };
        let crash = self.crashes.newest(&self.of).map(|c| self.crash(c, cx));
        let missed = match &self.log {
            Load::Ready(log) => missed(log.missed()),
            _ => None,
        };
        let missed = missed.map(|said| div().flex_none().px(px(14.)).pb(px(6.)).text_size(px(11.)).text_color(TEXT_3).child(said));
        let search = div()
            .mx(px(12.))
            .mb(px(8.))
            .h(px(28.))
            .flex_none()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(14.))
            .bg(FILL_1)
            .child(icon("search", 12., TEXT_3))
            .child(div().flex_1().min_w_0().text_color(TEXT).child(Input::new(&self.query).appearance(false).p_0().text_size(px(12.))));
        div().size_full().flex().flex_col().child(self.bar(cx)).child(search).children(crash).children(missed).child(div().flex_1().min_h_0().child(body))
    }
}

#[cfg(test)]
mod tests {
    use super::{Crash, Crashes, Of, PutAway, about, api, missed};

    fn app(id: &str) -> api::App {
        api::App { id: id.into(), name: id.to_uppercase(), home: id == "home", ..Default::default() }
    }

    fn crash(id: &str, app: &str) -> Crash {
        Crash { id: id.into(), app: app.into(), what: "divide by zero".into(), ..Default::default() }
    }

    #[test]
    fn the_log_stays_with_an_app_that_closed_until_another_is_in_front() {
        let mut of = Of::Front(None);
        assert!(of.follow(app("shop")));
        assert!(!of.follow(app("shop")));
        assert!(!of.follow(app("home")));
        assert_eq!((of.app(), of.name().as_str()), (Some("shop"), "SHOP"));
        assert!(of.follow(app("mail")));
        assert!(!Of::Device.follow(app("mail")));
    }

    #[test]
    fn the_newest_crash_of_the_app_shows_until_it_is_put_away() {
        let mut crashes = Crashes::default();
        assert!(crashes.told(vec![crash("2", "mail"), crash("1", "shop"), crash("0", "shop")]));
        let shop = Of::Front(Some(app("shop")));
        let shows = |crashes: &Crashes, of: &Of| crashes.newest(of).map(|c| c.id.clone());
        assert_eq!(shows(&crashes, &shop).as_deref(), Some("1"));
        assert_eq!(shows(&crashes, &Of::Device).as_deref(), Some("2"));
        assert_eq!(shows(&crashes, &Of::Front(None)), None);
        crashes.put_away.insert("1".into());
        assert_eq!(shows(&crashes, &shop), None, "an older one isn't news");
    }

    #[test]
    fn a_crash_put_away_stays_away_in_a_log_opened_again() {
        let mut put_away = PutAway::default();
        put_away.add("pixel", "1".into());
        put_away.add("iphone", "7".into());
        let shop = Of::Front(Some(app("shop")));
        let mut again = Crashes { put_away: put_away.on("pixel"), ..Crashes::default() };
        again.told(vec![crash("1", "shop"), crash("0", "shop")]);
        assert!(again.newest(&shop).is_none());
        let mut other = Crashes { put_away: put_away.on("tablet"), ..Crashes::default() };
        other.told(vec![crash("1", "shop")]);
        assert_eq!(other.newest(&shop).map(|c| c.id.as_str()), Some("1"), "another device's crash of the same id still shows");
    }

    #[test]
    fn lines_that_came_too_fast_are_said_only_when_there_are_any() {
        assert_eq!(missed(0), None);
        assert_eq!(missed(1).as_deref(), Some("1 line came too fast to show."));
        assert_eq!(missed(1200).as_deref(), Some("1200 lines came too fast to show."));
    }

    #[test]
    fn a_crash_while_the_log_is_open_keeps_it_on_the_app_until_put_away() {
        let (mut crashes, shop) = (Crashes::default(), Of::Front(Some(app("shop"))));
        crashes.told(vec![crash("0", "shop")]);
        assert!(!crashes.just_now(&shop), "that one is from before");
        crashes.told(vec![crash("1", "shop"), crash("0", "shop")]);
        assert!(crashes.just_now(&shop));
        assert!(!crashes.just_now(&Of::Front(Some(app("mail")))));
        crashes.put_away.insert("1".into());
        assert!(!crashes.just_now(&shop));
    }

    #[test]
    fn a_chat_is_told_why_where_and_on_what() {
        let device = api::Info {
            id: "e".into(),
            name: "Pixel 9".into(),
            platform: "android".into(),
            os: "16".into(),
            booted: true,
            kind: "emulator".into(),
            machine: String::new(),
            used_by: None,
            on: String::new(),
            steady: String::new(),
        };
        let mut c = crash("1", "shop");
        assert_eq!(about(&c, &device), "shop crashed on Pixel 9 (Android 16): divide by zero\n\n");
        (c.r#where, c.stack) = ("Cart.total".into(), vec!["Cart.total".into(), "Main.open".into()]);
        assert_eq!(about(&c, &device), "shop crashed on Pixel 9 (Android 16): divide by zero\nIn Cart.total\n\n```\nCart.total\nMain.open\n```\n\n");
    }
}
