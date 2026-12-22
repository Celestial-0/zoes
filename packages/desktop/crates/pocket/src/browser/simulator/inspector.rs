//! The Simulator's floating Inspector: the selected device's settings, details, app in front, accessibility tree and
//! buttons. It shows only what zoes-device can read or change.

mod apps;
mod logs;
mod notes;
mod recorded;

use super::device_view::DeviceView;
use apps::Apps;
use device::api;
use device::notes::Note;
use device::wire::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use logs::{Logs, LogsEvent, PutAway};
use recorded::Tests;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use theme::*;

pub(crate) enum InspectorEvent {
    Close,
    /// Show this device instead.
    Pick(String),
    Shot,
    /// Put this in the chat's composer.
    Quote(String),
    /// Tell the chat this of the note with that number, open again.
    Noted(String, u32),
    /// Pin notes on the device's screen.
    Pin,
    /// Record a test that starts by opening this app anew, or at the home screen.
    Record(Option<api::App>),
    /// Something asked for didn't happen, in a sentence.
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    Settings,
    Info,
    Apps,
    Logs,
    Notes,
    Tests,
    Accessibility,
    Actions,
}

impl Tab {
    pub(crate) const ALL: [Tab; 8] = [Tab::Settings, Tab::Info, Tab::Apps, Tab::Logs, Tab::Notes, Tab::Tests, Tab::Accessibility, Tab::Actions];

    fn name(self) -> &'static str {
        match self {
            Tab::Settings => "Settings",
            Tab::Info => "Info",
            Tab::Apps => "Apps",
            Tab::Logs => "Logs",
            Tab::Notes => "Notes",
            Tab::Tests => "Tests",
            Tab::Accessibility => "Accessibility",
            Tab::Actions => "Actions",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Tab::Settings => "sliders",
            Tab::Info => "info",
            Tab::Apps => "layout-grid",
            Tab::Logs => "terminal",
            Tab::Notes => "pin",
            Tab::Tests => "flask",
            Tab::Accessibility => "eye",
            Tab::Actions => "bolt",
        }
    }
}

/// Settings changed on screen that zoes-device hasn't answered yet, each with the value it last confirmed.
#[derive(Default)]
struct Edits(HashMap<String, Edit>);

struct Edit {
    confirmed: Option<String>,
    pending: u32,
}

impl Edits {
    /// Notes an edit of `key`; `shown` is what the row showed before it.
    fn begin(&mut self, key: &str, shown: Option<String>) {
        self.0.entry(key.to_string()).or_insert(Edit { confirmed: shown, pending: 0 }).pending += 1;
    }

    /// Notes zoes-device's answer to the edit that set `value`. When it was the last one out, what the row settles on:
    /// the value zoes-device last confirmed, or none.
    fn answered(&mut self, key: &str, value: &str, accepted: bool) -> Option<Option<String>> {
        let edit = self.0.get_mut(key)?;
        edit.pending -= 1;
        if accepted {
            edit.confirmed = Some(value.to_string());
        }
        if edit.pending > 0 {
            return None;
        }
        self.0.remove(key).map(|edit| edit.confirmed)
    }
}

enum Load<T> {
    Waiting,
    Ready(T),
    Failed(String),
}

pub(crate) struct Inspector {
    page: String,
    device: Option<Entity<DeviceView>>,
    info: Option<api::Info>,
    /// Every device on the canvas, id and name, for the header's picker.
    devices: Vec<(String, String)>,
    tab: Tab,
    settings: Load<api::Settings>,
    /// A setting zoes-device refused, and why; the row shows its old value.
    refused: Option<(String, String)>,
    tree: Load<Vec<api::Element>>,
    app: Load<(api::App, Option<api::Usage>)>,
    /// The Apps tab's lists by device: the one that shows, and any still doing something or with a failure nobody read,
    /// so that an install outlives the tab and nothing else is started on its device meanwhile.
    apps: HashMap<String, (Entity<Apps>, Subscription)>,
    /// The Logs tab, read only while it shows, and the crashes dismissed in it.
    logs: Option<(Entity<Logs>, Subscription)>,
    /// Every note pinned, of every device.
    notes: Vec<Note>,
    tests: Tests,
    put_away: PutAway,
    /// The open dropdown: the picker or a setting's key.
    open: Option<String>,
    /// Changes with the device shown, so an answer for a device since left is ignored.
    generation: u64,
    edits: Edits,
    _poll: Task<()>,
}

impl EventEmitter<InspectorEvent> for Inspector {}

impl Inspector {
    pub(crate) fn new(page: String, cx: &mut Context<Self>) -> Self {
        // The app in front and the stream's numbers change on their own.
        let _poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let Ok(tab) = this.update(cx, |i, _| i.tab) else { break };
                if matches!(tab, Tab::Info | Tab::Apps | Tab::Tests) {
                    let _ = this.update(cx, |i, cx| i.load_app(cx));
                }
            }
        });
        Self {
            page,
            device: None,
            info: None,
            devices: Vec::new(),
            tab: Tab::Settings,
            settings: Load::Waiting,
            refused: None,
            tree: Load::Waiting,
            app: Load::Waiting,
            apps: HashMap::new(),
            logs: None,
            notes: Vec::new(),
            tests: Tests::default(),
            put_away: PutAway::default(),
            open: None,
            generation: 0,
            edits: Edits::default(),
            _poll,
        }
    }

    pub(crate) fn set_page(&mut self, page: String) {
        self.page = page;
        // What they were doing went with the pocketd that had the old page.
        self.apps.clear();
    }

    /// Shows `device`; a different one than before loads afresh.
    pub(crate) fn show(&mut self, device: Option<(api::Info, Entity<DeviceView>)>, devices: Vec<(String, String)>, cx: &mut Context<Self>) {
        self.devices = devices;
        // A device's view is made anew when pocketd restarts, so the same id can come with a new view.
        let same = self.device.as_ref().map(Entity::entity_id) == device.as_ref().map(|(_, v)| v.entity_id());
        if same {
            return;
        }
        (self.info, self.device) = device.map_or((None, None), |(i, v)| (Some(i), Some(v)));
        (self.settings, self.tree, self.app, self.refused, self.open) = (Load::Waiting, Load::Waiting, Load::Waiting, None, None);
        self.generation += 1;
        self.edits = Edits::default();
        self.logs = None;
        self.tidy_apps(cx);
        self.load(cx);
        cx.notify();
    }

    /// Puts the app at `path` on the device shown, in its Apps tab.
    pub(crate) fn install(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.set_tab(Tab::Apps, cx);
        if let Some(apps) = self.installed(cx) {
            apps.update(cx, |a, cx| a.install(path, cx));
        }
    }

    fn installed(&mut self, cx: &mut Context<Self>) -> Option<Entity<Apps>> {
        let info = self.info.clone()?;
        if !self.apps.contains_key(&info.id) {
            let (page, id) = (self.page.clone(), info.id.clone());
            let apps = cx.new(|cx| Apps::new(page, info, cx));
            // One that ended what it was doing while another tab or device showed has no more to wait for.
            let ended = cx.observe(&apps, |_, _, cx| {
                cx.spawn(async move |this, cx| this.update(cx, |i, cx| i.tidy_apps(cx))).detach();
            });
            self.apps.insert(id.clone(), (apps, ended));
            return self.apps.get(&id).map(|(apps, _)| apps.clone());
        }
        self.apps.get(&info.id).map(|(apps, _)| apps.clone())
    }

    /// Lets go of the lists of apps that neither show nor have anything left to do or tell.
    fn tidy_apps(&mut self, cx: &App) {
        let shown = self.info.as_ref().filter(|_| self.tab == Tab::Apps).map(|i| i.id.clone());
        self.apps.retain(|id, (apps, _)| Some(id) == shown.as_ref() || !apps.read(cx).rests());
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Settings => self.load_settings(cx),
            Tab::Info | Tab::Apps | Tab::Tests => self.load_app(cx),
            Tab::Accessibility => self.load_tree(cx),
            // Made as it is drawn, since its search box needs the window.
            Tab::Logs | Tab::Notes | Tab::Actions => {}
        }
    }

    fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab != self.tab {
            self.logs = None;
        }
        (self.tab, self.open) = (tab, None);
        self.tidy_apps(cx);
        self.load(cx);
        cx.notify();
    }

    fn logs_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(info) = self.info.clone() else { return note("No device selected.") };
        let (page, logs) = (self.page.clone(), self.logs.take());
        let (logs, sub) = logs.unwrap_or_else(|| {
            let (device, put_away) = (info.id.clone(), self.put_away.on(&info.id));
            let logs = cx.new(|cx| Logs::new(page, info, put_away, window, cx));
            let sub = cx.subscribe(&logs, move |i, _, said: &LogsEvent, cx| match said {
                LogsEvent::Quote(text) => cx.emit(InspectorEvent::Quote(text.clone())),
                LogsEvent::PutAway(crash) => i.put_away.add(&device, crash.clone()),
            });
            (logs, sub)
        });
        self.logs = Some((logs.clone(), sub));
        logs.into_any_element()
    }

    fn target(&self) -> Option<(String, String, u64)> {
        Some((self.page.clone(), self.info.as_ref()?.id.clone(), self.generation))
    }

    fn load_settings(&mut self, cx: &mut Context<Self>) {
        let Some((page, id, generation)) = self.target() else { return };
        cx.spawn(async move |this, cx| {
            let got = cx.background_executor().spawn({
                let id = id.clone();
                async move { api::settings(&page, &id) }
            });
            let got = got.await;
            this.update(cx, |i, cx| {
                if i.generation == generation {
                    i.settings = got.map_or_else(Load::Failed, Load::Ready);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    fn load_tree(&mut self, cx: &mut Context<Self>) {
        let Some((page, id, generation)) = self.target() else { return };
        cx.spawn(async move |this, cx| {
            let got = cx.background_executor().spawn({
                let id = id.clone();
                async move { api::ui(&page, &id) }
            });
            let got = got.await;
            this.update(cx, |i, cx| {
                if i.generation == generation {
                    i.tree = got.map_or_else(Load::Failed, Load::Ready);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    fn load_app(&mut self, cx: &mut Context<Self>) {
        let Some((page, id, generation)) = self.target() else { return };
        cx.spawn(async move |this, cx| {
            let got = cx.background_executor().spawn({
                let id = id.clone();
                async move {
                    let app = api::front_app(&page, &id)?;
                    let usage = (!app.home && app.pid > 0).then(|| api::usage(&page, &id, &app).ok()).flatten();
                    Ok::<_, String>((app, usage))
                }
            });
            let got = got.await;
            this.update(cx, |i, cx| {
                if i.generation == generation {
                    i.app = got.map_or_else(Load::Failed, Load::Ready);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    /// Changes a setting at once and asks zoes-device in the background; a refusal puts it back.
    fn set(&mut self, key: String, value: String, cx: &mut Context<Self>) {
        let Some((page, id, generation)) = self.target() else { return };
        let Load::Ready(s) = &mut self.settings else { return };
        let shown = s.values.insert(key.clone(), value.clone());
        self.edits.begin(&key, shown);
        (self.open, self.refused) = (None, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn({
                let (key, value) = (key.clone(), value.clone());
                async move { api::set_setting(&page, &id, &key, &value) }
            });
            let done = done.await;
            this.update(cx, |i, cx| {
                if i.generation != generation {
                    return;
                }
                let back = i.edits.answered(&key, &value, done.is_ok());
                if let (Some(back), Load::Ready(s)) = (back, &mut i.settings) {
                    match back {
                        Some(confirmed) => s.values.insert(key.clone(), confirmed),
                        None => s.values.remove(&key),
                    };
                }
                if let Err(why) = done {
                    i.refused = Some((key, why));
                }
                cx.notify();
            })
        })
        .detach();
    }

    fn press(&self, button: &'static str, cx: &App) {
        if let Some(view) = &self.device {
            view.read(cx).send(Input::Press(button));
        }
    }

    fn rotate(&self, orientation: &'static str, cx: &App) {
        if let Some(view) = &self.device {
            view.read(cx).send(Input::Rotate(orientation));
        }
    }

    fn shut(&mut self, what: &str, cx: &mut Context<Self>) {
        if self.open.as_deref() == Some(what) {
            self.open = None;
            cx.notify();
        }
    }

    fn toggle_open(&mut self, what: &str, cx: &mut Context<Self>) {
        self.open = if self.open.as_deref() == Some(what) { None } else { Some(what.to_string()) };
        cx.notify();
    }
}

fn section() -> Div {
    div().flex().flex_col().px(px(11.)).mb(px(14.)).rounded(px(12.)).bg(FILL_1).shadow(vec![ui::ring(SEPARATOR, 1.)])
}

fn heading(title: &str) -> Div {
    div().mx(px(4.)).mt(px(14.)).mb(px(7.)).text_size(px(12.)).font_weight(FontWeight(550.)).text_color(TEXT_3).child(title.to_string())
}

/// A row in a section; every row but the first is ruled off from the one above.
fn row(first: bool) -> Div {
    div()
        .min_h(px(35.))
        .py(px(5.))
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.5))
        .text_color(TEXT)
        .when(!first, |d| d.border_t_1().border_color(SEPARATOR))
}

fn line(first: bool, title: &str, value: impl Into<SharedString>) -> Div {
    row(first)
        .child(div().flex_1().child(title.to_string()))
        .child(div().max_w(px(170.)).text_right().text_size(px(12.)).text_color(TEXT_2).child(value.into()))
}

fn soft_button(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded(px(7.))
        .bg(FILL_2)
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(TEXT)
        .hover(|s| s.bg(FILL_3))
        .child(label)
}

fn setting_glyph(key: &str) -> &'static str {
    match key {
        "appearance" | "increase_contrast" => "appearance",
        "text_size" => "text-wrap",
        "reduce_motion" => "activity",
        "show_borders" => "layout-grid",
        "reduce_transparency" => "layers",
        "voiceover" => "volume",
        "color_filter" => "palette",
        _ => "sliders",
    }
}

impl Inspector {
    fn settings_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = match &self.settings {
            Load::Waiting => return note("Reading settings…"),
            Load::Failed(why) => return note(&format!("Couldn't read this device's settings: {why}")),
            Load::Ready(s) => s,
        };
        let mut rows = section();
        for (i, setting) in s.settings.iter().enumerate() {
            let value = s.values.get(&setting.key).cloned().unwrap_or_default();
            let key = setting.key.clone();
            let control = match setting.kind.as_str() {
                "toggle" => {
                    let on = value == "on";
                    ui::switch(SharedString::from(format!("set-{key}")), on)
                        .on_click(cx.listener(move |i, _: &ClickEvent, _, cx| i.set(key.clone(), if on { "off" } else { "on" }.into(), cx)))
                        .into_any_element()
                }
                "steps" => steps(&key, &setting.options, &value, cx),
                _ => self.choice(&key, &setting.options, &value, cx),
            };
            let refused = self.refused.as_ref().filter(|(k, _)| *k == setting.key).map(|(_, why)| why.clone());
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .when(i > 0, |d| d.border_t_1().border_color(SEPARATOR))
                    .child(row(true).child(icon(setting_glyph(&setting.key), 16., TEXT_2)).child(div().flex_1().child(setting.label.clone())).child(control))
                    .when_some(refused, |d, why| d.child(div().pb(px(6.)).text_size(px(11.5)).text_color(FAILED_TEXT).child(why))),
            );
        }
        div().pt(px(4.)).child(rows).into_any_element()
    }

    fn choice(&self, key: &str, options: &[api::Choice], value: &str, cx: &mut Context<Self>) -> AnyElement {
        let current = options.iter().find(|o| o.value == value).map_or(value.to_string(), |o| o.label.clone());
        let open = self.open.as_deref() == Some(key);
        let menu = open.then(|| {
            let items = options.iter().map(|o| {
                let (key, v) = (key.to_string(), o.value.clone());
                menu_item(SharedString::from(format!("opt-{key}-{v}")), &o.label, o.value == value)
                    .on_click(cx.listener(move |i, _: &ClickEvent, _, cx| i.set(key.clone(), v.clone(), cx)))
            });
            let shut = {
                let key = key.to_string();
                cx.listener(move |i, _: &MouseDownEvent, _, cx| i.shut(&key, cx))
            };
            ui::dropdown_right(26., ui::pop(div().occlude().w(px(180.)).p(px(5.)).flex().flex_col()).children(items).on_mouse_down_out(shut))
        });
        let key = key.to_string();
        div()
            .relative()
            .child(ui::popover_trigger(
                div()
                    .id(SharedString::from(format!("choice-{key}")))
                    .h(px(24.))
                    .pl(px(6.))
                    .pr(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(TEXT_2)
                    .hover(|s| s.bg(FILL_2))
                    .child(current)
                    .child(icon("chevron-down", 13., TEXT_2)),
                open,
                {
                    let (this, key) = (cx.entity().downgrade(), key.clone());
                    move |_, _, cx| _ = this.update(cx, |i, cx| i.toggle_open(&key, cx))
                },
            ))
            .children(menu)
            .into_any_element()
    }

    fn info_tab(&self, cx: &App) -> AnyElement {
        let Some(info) = &self.info else { return note("No device selected.") };
        let view = self.device.as_ref().map(|v| v.read(cx));
        let kind = match info.kind.as_str() {
            "simulator" => "Simulator",
            "emulator" => "Emulator",
            _ => "Device",
        };
        let kind = match (view.is_some_and(DeviceView::local), info.on.as_str()) {
            (true, _) => format!("{kind} on this Mac"),
            (_, "") => kind.to_string(),
            (_, on) => format!("{kind} on {on}"),
        };
        let resolution = view.and_then(DeviceView::resolution).map_or("—".to_string(), |(w, h)| format!("{w} × {h}"));
        let stream = match (view.is_some_and(DeviceView::local), view.and_then(DeviceView::stats)) {
            (true, _) => "Framebuffer, no encoding".to_string(),
            (false, Some(s)) => format!("H.264 · {:.0} fps", s.fps),
            (false, None) => "H.264".to_string(),
        };
        let stats = view.and_then(DeviceView::stats);
        div()
            .child(heading("Device"))
            .child(
                section()
                    .child(line(true, "Model", info.name.clone()))
                    .child(line(false, "System", info.os.clone()))
                    .child(line(false, "Connection", kind))
                    .child(line(false, "Identifier", info.local_id().to_string())),
            )
            .child(heading("Display"))
            .child(section().child(line(true, "Resolution", resolution)).child(line(false, "Stream", stream)).when_some(stats, |d, s| {
                d.child(line(false, "Bitrate", format!("{:.1} Mbps", s.bitrate as f32 / 1e6))).child(line(false, "Delay", format!("{} ms", s.delay_ms)))
            }))
            .child(heading("App in front"))
            .child(self.app_card())
            .into_any_element()
    }

    fn app_card(&self) -> AnyElement {
        match &self.app {
            Load::Waiting => section().child(row(true).text_color(TEXT_2).child("Reading the app in front…")).into_any_element(),
            Load::Failed(why) => section().child(row(true).text_color(TEXT_2).child(why.clone())).into_any_element(),
            Load::Ready((app, usage)) => {
                let name = if app.home { "Home screen".to_string() } else { app.name.clone() };
                section()
                    .child(
                        div()
                            .py(px(13.))
                            .flex()
                            .items_center()
                            .gap(px(11.))
                            .child(div().size(px(39.)).flex().flex_none().items_center().justify_center().rounded(px(10.)).bg(FILL_3).child(icon(
                                if app.home { "layout-grid" } else { "phone" },
                                20.,
                                TEXT,
                            )))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(name))
                                    .when(!app.home, |d| d.child(div().text_size(px(11.5)).text_color(TEXT_3).child(app.id.clone()))),
                            ),
                    )
                    .when(app.pid > 0, |d| d.child(line(false, "Process ID", app.pid.to_string())))
                    .when_some(*usage, |d, u| d.child(line(false, "CPU", format!("{:.1}%", u.cpu))).child(line(false, "Memory", format!("{} MB", u.mem_mb))))
                    .into_any_element()
            }
        }
    }

    fn tree_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let refresh = soft_button("tree-refresh", "Refresh").on_click(cx.listener(|i, _: &ClickEvent, _, cx| {
            i.tree = Load::Waiting;
            i.load_tree(cx);
            cx.notify();
        }));
        let body = match &self.tree {
            Load::Waiting => note("Reading the screen…"),
            Load::Failed(why) => note(&format!("Couldn't read the screen: {why}")),
            Load::Ready(els) if els.is_empty() => note("Nothing on the screen has an accessibility label."),
            Load::Ready(els) => section()
                .children(els.iter().enumerate().map(|(i, e)| {
                    let label = [&e.label, &e.value, &e.id].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_else(|| e.r#type.clone());
                    row(i == 0)
                        .child(icon(if e.r#type.to_lowercase().contains("button") { "pointer" } else { "list-flat" }, 15., TEXT_2))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
                        .child(div().text_size(px(11.)).text_color(TEXT_3).child(e.r#type.clone()))
                }))
                .into_any_element(),
        };
        div().child(div().flex().items_center().child(heading("Screen elements")).child(div().flex_1()).child(refresh)).child(body).into_any_element()
    }

    fn actions_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let android = self.info.as_ref().is_some_and(|i| i.platform == "android");
        let button = |id: &'static str, label: &'static str, glyph: &'static str| {
            soft_button(id, label).child(icon(glyph, 14., TEXT_2)).flex_1().justify_center().h(px(32.))
        };
        let mut buttons = vec![
            button("act-home", "Home", "layout-grid").on_click(cx.listener(|i, _: &ClickEvent, _, cx| i.press("home", cx))).into_any_element(),
            button("act-lock", "Lock", "lock").on_click(cx.listener(|i, _: &ClickEvent, _, cx| i.press("lock", cx))).into_any_element(),
            button("act-shot", "Screenshot", "image").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(InspectorEvent::Shot))).into_any_element(),
        ];
        if android {
            buttons.push(button("act-back", "Back", "back").on_click(cx.listener(|i, _: &ClickEvent, _, cx| i.press("back", cx))).into_any_element());
        }
        let volume = div()
            .flex()
            .gap(px(8.))
            .py(px(8.))
            .child(button("act-vol-down", "Volume −", "volume").on_click(cx.listener(|i, _: &ClickEvent, _, cx| i.press("volume_down", cx))))
            .child(button("act-vol-up", "Volume +", "volume").on_click(cx.listener(|i, _: &ClickEvent, _, cx| i.press("volume_up", cx))));
        div()
            .child(heading("Buttons"))
            .child(section().child(div().flex().flex_wrap().gap(px(8.)).py(px(8.)).children(buttons)).child(volume))
            .when(android, |d| {
                d.child(heading("Orientation")).child(
                    section().child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .py(px(8.))
                            .child(button("rot-portrait", "Portrait", "phone").on_click(cx.listener(|i, _: &ClickEvent, _, cx| i.rotate("portrait", cx))))
                            .child(
                                button("rot-landscape", "Landscape", "reload").on_click(cx.listener(|i, _: &ClickEvent, _, cx| i.rotate("landscape_left", cx))),
                            ),
                    ),
                )
            })
            .into_any_element()
    }
}

fn note(text: &str) -> AnyElement {
    div().px(px(4.)).py(px(16.)).text_size(px(12.)).text_color(TEXT_2).child(text.to_string()).into_any_element()
}

fn menu_item(id: impl Into<ElementId>, label: &str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px(px(9.))
        .flex()
        .items_center()
        .gap(px(9.))
        .rounded(px(7.))
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(TEXT)
        .hover(|s| s.bg(FILL_2))
        .child(div().flex_1().child(label.to_string()))
        .when(on, |d| d.child(icon("check", 14., TEXT)))
}

/// A setting with a few steps in order: a track whose segments each pick their step.
fn steps(key: &str, options: &[api::Choice], value: &str, cx: &mut Context<Inspector>) -> AnyElement {
    let at = options.iter().position(|o| o.value == value).unwrap_or(0);
    let n = options.len().max(1);
    let filled = (at as f32 + 0.5) / n as f32;
    div()
        .w(px(106.))
        .h(px(18.))
        .relative()
        .flex()
        .items_center()
        .child(div().absolute().left_0().right_0().h(px(4.)).rounded(px(2.)).bg(FILL_3))
        .child(div().absolute().left_0().w(relative(filled)).h(px(4.)).rounded(px(2.)).bg(TEXT_2))
        .child(div().absolute().left(relative(filled)).ml(px(-7.)).size(px(14.)).rounded(px(7.)).bg(WHITE).shadow(vec![ui::shadow(rgba(0x00000040), 1., 2.)]))
        .child(div().absolute().inset_0().flex().children(options.iter().enumerate().map(|(i, o)| {
            let (key, v) = (key.to_string(), o.value.clone());
            div()
                .id(SharedString::from(format!("step-{key}-{i}")))
                .flex_1()
                .h_full()
                .cursor_pointer()
                .on_click(cx.listener(move |ins, _: &ClickEvent, _, cx| ins.set(key.clone(), v.clone(), cx)))
        })))
        .into_any_element()
}

impl Render for Inspector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs =
            div().h(px(40.)).flex_none().px(px(10.)).flex().items_center().gap(px(4.)).border_b_1().border_color(SEPARATOR).children(Tab::ALL.map(|t| {
                let on = t == self.tab;
                div()
                    .id(SharedString::from(format!("tab-{}", t.name())))
                    .w(px(32.))
                    .h(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(FILL_2))
                    .hover(|s| s.bg(FILL_2))
                    .child(icon(t.glyph(), 15., if on { TEXT } else { TEXT_2 }))
                    .tooltip(move |window, cx| Tooltip::new(t.name()).build(window, cx))
                    .on_click(cx.listener(move |i, _: &ClickEvent, _, cx| i.set_tab(t, cx)))
            }));
        let name = self.info.as_ref().map_or("No device".to_string(), |i| i.label());
        let picker_open = self.open.as_deref() == Some("picker");
        let picker = picker_open.then(|| {
            let current = self.info.as_ref().map(|i| i.id.clone());
            let items = self.devices.iter().map(|(id, name)| {
                let id = id.clone();
                menu_item(SharedString::from(format!("pick-{id}")), name, current.as_ref() == Some(&id)).on_click(cx.listener(
                    move |i, _: &ClickEvent, _, cx| {
                        i.open = None;
                        cx.emit(InspectorEvent::Pick(id.clone()));
                    },
                ))
            });
            let shut = cx.listener(|i, _: &MouseDownEvent, _, cx| i.shut("picker", cx));
            ui::dropdown(24., ui::pop(div().occlude().w(px(200.)).p(px(5.)).flex().flex_col()).children(items).on_mouse_down_out(shut))
        });
        let bar = div()
            .px(px(14.))
            .pt(px(12.))
            .pb(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(13.))
            .font_weight(FontWeight(620.))
            .text_color(TEXT)
            .child(self.tab.name())
            .child(div().text_color(TEXT_3).child("·"))
            .child(
                div()
                    .relative()
                    .child(ui::popover_trigger(
                        div()
                            .id("inspect-device")
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .px(px(4.))
                            .h(px(22.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .font_weight(FontWeight(450.))
                            .text_size(px(12.5))
                            .text_color(TEXT_2)
                            .hover(|s| s.bg(FILL_2))
                            .child(name)
                            .child(icon("chevron-down", 13., TEXT_2)),
                        picker_open,
                        {
                            let this = cx.entity().downgrade();
                            move |_, _, cx| _ = this.update(cx, |i, cx| i.toggle_open("picker", cx))
                        },
                    ))
                    .children(picker),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("inspector-close")
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_2))
                    .child(icon("x", 14., TEXT_2))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(InspectorEvent::Close))),
            );
        let content = match self.tab {
            Tab::Settings => self.settings_tab(cx),
            Tab::Info => self.info_tab(cx),
            Tab::Apps => div().child(heading("App in front")).child(self.app_card()).children(self.installed(cx)).into_any_element(),
            Tab::Logs => self.logs_tab(window, cx),
            Tab::Notes => self.notes_tab(cx),
            Tab::Tests => self.tests_tab(cx),
            Tab::Accessibility => self.tree_tab(cx),
            Tab::Actions => self.actions_tab(cx),
        };
        let content = if self.tab == Tab::Logs {
            // Its list scrolls by itself.
            div().flex_1().min_h_0().child(content).into_any_element()
        } else {
            div().id("inspector-content").flex_1().min_h_0().overflow_y_scroll().px(px(12.)).pb(px(10.)).child(content).into_any_element()
        };
        div().size_full().flex().flex_col().child(tabs).child(bar).child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::Edits;

    #[test]
    fn a_refused_edit_goes_back_to_what_zoes_device_confirmed_not_to_an_unanswered_edit() {
        let mut edits = Edits::default();
        edits.begin("dark", Some("off".into()));
        edits.begin("dark", Some("on".into()));
        assert_eq!(edits.answered("dark", "on", false), None, "the later edit is still out");
        assert_eq!(edits.answered("dark", "off", false), Some(Some("off".into())));
    }

    #[test]
    fn a_confirmed_edit_is_what_a_later_refusal_goes_back_to() {
        let mut edits = Edits::default();
        edits.begin("dark", Some("off".into()));
        edits.begin("dark", Some("on".into()));
        assert_eq!(edits.answered("dark", "on", true), None);
        assert_eq!(edits.answered("dark", "off", false), Some(Some("on".into())));
    }

    #[test]
    fn an_earlier_edit_confirmed_last_is_what_the_row_settles_on() {
        let mut edits = Edits::default();
        edits.begin("dark", Some("off".into()));
        edits.begin("dark", Some("on".into()));
        assert_eq!(edits.answered("dark", "off", false), None);
        assert_eq!(edits.answered("dark", "on", true), Some(Some("on".into())));
    }

    #[test]
    fn a_setting_that_was_never_set_is_taken_away_when_refused() {
        let mut edits = Edits::default();
        edits.begin("size", None);
        assert_eq!(edits.answered("size", "large", false), Some(None));
        assert_eq!(edits.answered("size", "large", false), None, "nothing left to answer");
    }
}
