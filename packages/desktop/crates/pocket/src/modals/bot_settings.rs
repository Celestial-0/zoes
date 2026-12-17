//! The bot settings sheet: look, name, job, projects, harness, workers, computer, how new work starts, the folders it
//! keeps to, its instructions, Pin to top and the commands it runs without asking, saved together by Save.

pub(crate) mod draft;

use crate::bots::colors::*;
use crate::bots::soul::settings::ACCESSES;
use crate::bots::soul::settings::Harness;
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::modals::bot_fields::{Choices, NEW_WORK, folders, new_work_label, project_name, projects_value, toggled};
use agents::bots::{BotError, BotFile, BotInfo, BotPatch};
use draft::{Fields, Save};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::{MONO, icon};
use ui::{Acc, Look, Mood, Variant};

const WIDTH: f32 = 456.;
const SOUL: &str = "SOUL.md";

/// The row whose choices show under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Projects,
    Harness,
    Workers,
    Computer,
    Access,
    NewWork,
}

pub(crate) enum BotSettingsEvent {
    Close,
    Read(String),
    Save { bot: String, patch: Option<Box<BotPatch>>, soul: Option<(String, String)> },
    Delete(String),
}

pub(crate) struct BotSettingsForm {
    bot: BotInfo,
    bots: Vec<BotInfo>,
    choices: Choices,
    was: Fields,
    now: Fields,
    /// SOUL.md's revision once read, which its write names as its base.
    revision: Option<String>,
    reading: Option<String>,
    open: Option<Row>,
    error: Option<String>,
    name: Entity<InputState>,
    job: Entity<TextareaState>,
    advanced: bool,
    folders: Entity<InputState>,
    instructions: Entity<TextareaState>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<BotSettingsEvent> for BotSettingsForm {}

impl BotSettingsForm {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name"));
        let job = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 2));
        let folders = cx.new(|cx| InputState::new(window, cx).placeholder("apps/web/**, packages/ui/**"));
        let instructions = cx.new(|cx| TextareaState::new(window, cx).placeholder("Stack, habits, things to avoid. Sent with every turn.").auto_grow(3, 10));
        let typed = |this: &mut Self, _, _: &InputEvent, cx: &mut Context<Self>| {
            this.error = None;
            cx.notify();
        };
        let subs = vec![cx.subscribe(&name, typed), cx.subscribe(&folders, typed)];
        Self {
            bot: BotInfo::default(),
            bots: Vec::new(),
            choices: Choices::default(),
            was: Fields::default(),
            now: Fields::default(),
            revision: None,
            reading: None,
            open: None,
            error: None,
            name,
            job,
            advanced: false,
            folders,
            instructions,
            _subs: subs,
        }
    }

    /// Opens on `bot` as it is now, and asks for its SOUL.md for the instructions.
    pub(crate) fn reset(&mut self, bot: &BotInfo, bots: Vec<BotInfo>, choices: Choices, window: &mut Window, cx: &mut Context<Self>) {
        let fields = Fields::of(bot);
        self.advanced = false;
        self.bot = bot.clone();
        self.bots = bots;
        self.choices = choices;
        (self.was, self.now) = (fields.clone(), fields.clone());
        (self.revision, self.reading, self.open, self.error) = (None, None, None, None);
        self.name.update(cx, |s, cx| {
            s.set_value(fields.name.clone(), window, cx);
            s.focus(window, cx);
        });
        self.job.update(cx, |s, cx| s.set_value(fields.job.clone(), window, cx));
        self.folders.update(cx, |s, cx| s.set_value(fields.folders.join(", "), window, cx));
        self.instructions.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        cx.emit(BotSettingsEvent::Read(bot.id.clone()));
        cx.notify();
    }

    pub(crate) fn reading(&mut self, request: String) {
        self.reading = Some(request);
    }

    pub(crate) fn owns(&self, request: &str) -> bool {
        self.reading.as_deref() == Some(request)
    }

    pub(crate) fn on_file(&mut self, file: &BotFile, window: &mut Window, cx: &mut Context<Self>) {
        self.reading = None;
        let was = std::mem::take(&mut self.was).with_soul(&file.content);
        let text = was.instructions.clone().unwrap_or_default();
        (self.was, self.now.instructions, self.revision) = (was, Some(text.clone()), Some(file.revision.clone()));
        self.instructions.update(cx, |s, cx| s.set_value(text, window, cx));
        cx.notify();
    }

    pub(crate) fn on_error(&mut self, err: &BotError, cx: &mut Context<Self>) {
        self.reading = None;
        self.error = Some(format!("Couldn\u{2019}t read the instructions: {}", crate::bots::reply_message(err)));
        cx.notify();
    }

    fn fields(&self, cx: &App) -> Fields {
        Fields {
            name: self.name.read(cx).value().to_string(),
            job: self.job.read(cx).value().to_string(),
            folders: folders(&self.folders.read(cx).value()),
            instructions: self.now.instructions.as_ref().map(|_| self.instructions.read(cx).value().to_string()),
            ..self.now.clone()
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let mut now = self.fields(cx);
        let provider = self.provider();
        if provider.is_none() && (self.was.computer != now.computer || self.was.harness != now.harness || self.was.access != now.access) {
            self.error = Some("Choose an available computer and harness.".into());
            cx.notify();
            return;
        }
        if provider.is_some_and(|p| p.ask_only) {
            now.access.clone_from(&self.was.access);
        }

        match draft::save(&self.bot, &self.was, &now, &self.bots) {
            Ok(Save { patch, soul }) => {
                let soul = soul.zip(self.revision.clone());
                cx.emit(BotSettingsEvent::Save { bot: self.bot.id.clone(), patch: patch.map(Box::new), soul });
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }

    fn toggle(&mut self, row: Row, cx: &mut Context<Self>) {
        self.open = if self.open == Some(row) { None } else { Some(row) };
        cx.notify();
    }

    fn set(&mut self, change: impl FnOnce(&mut Fields), cx: &mut Context<Self>) {
        self.error = None;
        change(&mut self.now);
        cx.notify();
    }

    fn looks(&self, cx: &mut Context<Self>) -> Div {
        let look = self.now.look;
        let accs = Acc::ALL.into_iter().enumerate().map(|(i, acc)| {
            let on = look.acc == acc;
            div()
                .id(("bot-set-acc", i))
                .size(px(50.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .cursor_pointer()
                .when(on, |d| d.bg(SEARCH_FIELD).border_2().border_color(TEXT))
                .when(!on, |d| d.hover(|s| s.bg(FILL_2)))
                .child(ui::mascot(Look { acc, ..look }, 38., Mood::Idle))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set(|f| f.look.acc = acc, cx)))
        });
        div().flex().flex_wrap().gap(px(5.)).justify_center().children(accs)
    }

    fn provider(&self) -> Option<&Harness> {
        self.choices.available(&self.now.computer).iter().find(|h| h.id == self.now.harness && h.pickable())
    }

    fn selector(&self, row: Row, title: &str, value: String, enabled: bool, cx: &mut Context<Self>) -> Div {
        let open = self.open == Some(row) && enabled;
        let button = div()
            .id(SharedString::from(format!("bot-set-{row:?}")))
            .h(px(38.))
            .flex()
            .items_center()
            .px(px(12.))
            .gap(px(6.))
            .text_color(TEXT)
            .text_size(px(14.))
            .child(div().flex_1().truncate().child(value))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(FILL_1))
                    .child(icon(if open { "chevron-up" } else { "chevron-down" }, 14., TEXT_2))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(row, cx)))
            });
        field(
            title,
            div()
                .bg(SEARCH_FIELD)
                .rounded(px(11.))
                .overflow_hidden()
                .child(button)
                .when(open, |d| d.child(div().p(px(5.)).flex().flex_col().children(self.choices_of(row, cx)))),
        )
    }

    fn row(&self, row: Row, key: &str, value: impl IntoElement, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.open == Some(row);
        div()
            .id(SharedString::from(format!("bot-set-{row:?}")))
            .w_full()
            .h(px(40.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_1))
            .child(div().w(px(92.)).flex_none().text_size(px(13.)).text_color(TEXT_3).child(key.to_string()))
            .child(div().flex_1().min_w_0().flex().items_center().gap(px(6.)).text_size(px(13.)).text_color(TEXT).child(value))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 14., TEXT_3))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(row, cx)))
    }

    fn choices_of(&self, row: Row, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = &self.now;
        let pick = |id: (&'static str, usize), lead: AnyElement, label: String, on: bool| ui::menu_pick(id, lead, &label, on);
        match row {
            Row::Projects => {
                let mut paths = self.choices.projects.clone();
                paths.extend(now.projects.iter().filter(|p| !paths.contains(p)).cloned().collect::<Vec<_>>());
                paths
                    .into_iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let on = now.projects.contains(&p);
                        pick(("bot-set-project", i), icon("folder", 13., TEXT_2).into_any_element(), project_name(&p), on)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set(|f| f.projects = toggled(&f.projects, &p), cx)))
                            .into_any_element()
                    })
                    .collect()
            }
            Row::Access => ACCESSES
                .into_iter()
                .enumerate()
                .map(|(i, (wire, name))| {
                    pick(("bot-set-access", i), div().into_any_element(), name.into(), now.access == wire)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open = None;
                            this.set(|f| f.access = wire.into(), cx)
                        }))
                        .into_any_element()
                })
                .collect(),
            Row::Harness => self
                .choices
                .available(&now.computer)
                .iter()
                .filter(|h| h.pickable())
                .enumerate()
                .map(|(i, h)| {
                    let id = h.id;
                    pick(("bot-set-harness", i), theme::provider_icon(id, 13., TEXT).into_any_element(), theme::provider_name(id).into(), now.harness == id)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open = None;
                            this.set(|f| f.harness = id.into(), cx)
                        }))
                        .into_any_element()
                })
                .collect(),
            Row::Workers => {
                let order: Vec<&'static str> = self.choices.available(&now.computer).iter().filter(|h| h.runs_bots).map(|h| h.id).collect();
                self.choices
                    .available(&now.computer)
                    .iter()
                    .filter(|h| h.runs_bots)
                    .enumerate()
                    .map(|(i, h): (usize, &Harness)| {
                        let (id, order) = (h.id, order.clone());
                        pick(("bot-set-worker", i), theme::provider_icon(id, 13., TEXT).into_any_element(), theme::provider_name(id).into(), now.may_start(id))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set(|f| f.toggle_worker(id, &order), cx)))
                            .into_any_element()
                    })
                    .collect()
            }
            Row::Computer => self
                .choices
                .computers
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let id = c.computer.id.clone();
                    let ready = id.is_empty() || c.state == Some("Online");
                    let lead = icon(if id.is_empty() { "laptop" } else { "server" }, 13., TEXT_2).into_any_element();
                    pick(("bot-set-computer", i), lead, c.computer.name.clone(), now.computer == id)
                        .children(c.state.map(|s| div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(s)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open = None;
                            if ready {
                                this.set(|f| f.computer = id.clone(), cx)
                            } else {
                                this.error = Some("This computer is offline.".into());
                                cx.notify();
                            }
                        }))
                        .into_any_element()
                })
                .collect(),
            Row::NewWork => NEW_WORK
                .iter()
                .enumerate()
                .map(|(i, (wire, label, what))| {
                    let on = now.new_work == *wire;
                    div()
                        .id(("bot-set-new-work", i))
                        .px(px(10.))
                        .py(px(7.))
                        .flex()
                        .items_start()
                        .gap(px(10.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(FILL_2))
                        .child(div().w(px(14.)).pt(px(2.)).flex_none().children(on.then(|| icon("check", 13., TEXT))))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(*label))
                                .child(div().text_size(px(12.)).text_color(TEXT_3).child(*what)),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open = None;
                            this.set(|f| f.new_work = wire.to_string(), cx)
                        }))
                        .into_any_element()
                })
                .collect(),
        }
    }

    fn rows(&self, cx: &mut Context<Self>) -> Div {
        let now = self.now.clone();

        let workers: Vec<&'static str> = self.choices.available(&now.computer).iter().filter(|h| now.may_start(h.id)).map(|h| h.id).collect();
        let workers_value =
            div().flex().items_center().gap(px(10.)).children(
                workers.iter().map(|w| div().flex().items_center().gap(px(5.)).child(theme::provider_icon(w, 13., TEXT)).child(theme::provider_name(w))),
            );
        let entries: [(Row, &str, AnyElement); 3] = [
            (
                Row::Projects,
                "Projects",
                div().flex().items_center().gap(px(6.)).child(icon("folder", 14., TEXT_2)).child(projects_value(&now.projects)).into_any_element(),
            ),
            (Row::Workers, "Workers", workers_value.into_any_element()),
            (Row::NewWork, "New work", div().child(new_work_label(&now.new_work)).into_any_element()),
        ];
        let mut list = div().flex().flex_none().flex_col().rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(HAIRLINE, 0.5)]).overflow_hidden();
        for (i, (row, key, value)) in entries.into_iter().enumerate() {
            let open = self.open == Some(row);
            let under = open.then(|| div().px(px(6.)).pb(px(6.)).flex().flex_col().children(self.choices_of(row, cx)));
            list = list.child(div().when(i > 0, |d| d.border_t(px(0.5)).border_color(HAIRLINE)).child(self.row(row, key, value, cx)).children(under));
        }
        list
    }

    fn allow_rows(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.now.allow.iter().enumerate().map(|(i, rule)| {
            let gone = rule.clone();
            div()
                .min_h(px(38.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .when(i > 0, |d| d.border_t(px(0.5)).border_color(HAIRLINE))
                .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.5)).text_color(TEXT).child(rule.clone()))
                .child(ui::button(("bot-set-allow-remove", i), Variant::Ghost, None, "Remove").h(px(26.)).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        let gone = gone.clone();
                        this.set(|f| f.allow.retain(|r| *r != gone), cx)
                    },
                )))
        });
        if self.now.allow.is_empty() {
            return div().text_size(px(12.5)).text_color(TEXT_3).child("None yet. \u{201c}Always\u{201d} on an ask adds one.");
        }
        div().flex().flex_none().flex_col().rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(HAIRLINE, 0.5)]).children(rows)
    }
}

fn label(text: &str) -> Div {
    div().text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT_2).child(text.to_string())
}

fn field(name: &str, input: impl IntoElement) -> Div {
    div().flex_none().flex().flex_col().gap(px(7.)).child(label(name)).child(input)
}

impl Render for BotSettingsForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close = ui::icon_button("bot-set-close", "x")
            .size(px(32.))
            .rounded_full()
            .bg(FILL_2)
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BotSettingsEvent::Close)));
        let header = div()
            .flex()
            .items_center()
            .flex_none()
            .justify_between()
            .mx(px(24.))
            .text_size(px(20.))
            .font_weight(FontWeight::BOLD)
            .text_color(TEXT)
            .child("Bot settings")
            .child(close);
        let input = |state: &Entity<InputState>, cx: &App| {
            div()
                .h(px(38.))
                .rounded(px(11.))
                .flex()
                .items_center()
                .px(px(12.))
                .bg(SEARCH_FIELD)
                .when(state.read(cx).focus_handle(cx).is_focused(window), |d| d.shadow(vec![ui::ring(ACCENT_RING, 3.)]))
                .child(Input::new(state).appearance(false).flex_1().mx(px(-10.)).text_size(px(14.)).text_color(TEXT))
        };
        let job = div()
            .h(px(62.))
            .flex()
            .px(px(2.))
            .py(px(2.))
            .rounded(px(11.))
            .bg(SEARCH_FIELD)
            .child(Textarea::new(&self.job).appearance(false).flex_1().text_size(px(14.)).line_height(px(21.)).text_color(TEXT));
        let computer =
            self.choices.computers.iter().find(|c| c.computer.id == self.now.computer).map_or(self.now.computer.clone(), |c| c.computer.name.clone());
        let available = self.choices.available(&self.now.computer).iter().any(Harness::pickable);
        let access = match self.provider() {
            None => "Unavailable",
            Some(h) if h.ask_only => "Ask",
            Some(_) => ACCESSES.iter().find(|(wire, _)| self.now.access == *wire).map_or("Ask", |(_, label)| *label),
        };
        let basic = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.looks(cx))
            .child(field("Name", input(&self.name, cx)))
            .child(field("Job", job))
            .child(self.selector(Row::Computer, "Computer", computer, true, cx))
            .child(self.selector(Row::Harness, "Harness", theme::provider_name(&self.now.harness).into(), available, cx))
            .child(self.selector(Row::Access, "Permissions", access.into(), self.provider().is_some_and(|h| !h.ask_only), cx));
        let folders = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(label("Folders"))
            .child(input(&self.folders, cx))
            .child(div().text_size(px(12.)).text_color(TEXT_3).child("Edits outside these get flagged before merge."));
        let instructions = div().flex().flex_col().gap(px(6.)).child(label("Instructions")).child(match self.now.instructions {
            Some(_) => ui::field_box()
                .h_auto()
                .py(px(8.))
                .child(Textarea::new(&self.instructions).appearance(false).flex_1().text_size(px(13.)).line_height(px(19.)))
                .into_any_element(),
            None => div().text_size(px(12.5)).text_color(TEXT_3).child("Reading SOUL.md\u{2026}").into_any_element(),
        });
        let pinned = self.now.pinned;
        let pin = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child("Pin to top"))
                    .child(div().text_size(px(12.5)).text_color(TEXT_3).child("Shows in the strip under Zoe.")),
            )
            .child(ui::switch("bot-set-pin", pinned).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set(|f| f.pinned = !pinned, cx))));
        let allow = div().flex().flex_col().gap(px(6.)).child(label("Runs without asking")).child(self.allow_rows(cx));
        let advanced = div().flex().flex_col().gap(px(12.)).child(self.rows(cx)).child(folders).child(instructions).child(pin).child(allow);
        let body = div()
            .id("bot-set-scroll")
            .min_h_0()
            .overflow_y_scroll()
            .px(px(24.))
            .py(px(4.))
            .child(if self.advanced { advanced } else { basic })
            .children(self.error.clone().map(|e| div().text_size(px(12.)).text_color(FAILED_TEXT).child(e)));
        let bot = self.bot.id.clone();
        let delete = ui::button("bot-set-delete", Variant::Ghost, None, "Delete\u{2026}")
            .text_color(FAILED_TEXT)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BotSettingsEvent::Delete(bot.clone()))));
        let cancel = ui::large(ui::button("bot-set-cancel", Variant::Secondary, None, "Cancel"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BotSettingsEvent::Close)));
        let save = ui::large(ui::button("bot-set-save", Variant::Primary, None, "Save")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit(cx)));
        let more = ui::icon_button("bot-set-more", if self.advanced { "arrow-left" } else { "more" }).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.advanced = !this.advanced;
            this.open = None;
            cx.notify();
        }));
        let footer = div()
            .px(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(more)
            .when(self.advanced, |d| d.child(delete))
            .child(div().flex_1())
            .child(cancel)
            .child(save);
        div()
            .w(px(WIDTH))
            .max_h(window.viewport_size().height - px(32.))
            .pt(px(20.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .gap(px(17.))
            .font_weight(FontWeight::NORMAL)
            .bg(GLASS)
            .shadow(vec![ui::ring(HAIRLINE, 1.)])
            .id("bot-settings")
            .rounded(px(16.))
            .occlude()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "enter" && ev.keystroke.modifiers.platform {
                    this.submit(cx);
                }
            }))
            .child(header)
            .child(body)
            .child(footer)
    }
}

impl Desktop {
    /// ⌘,: the shown bot's settings sheet on the Bots screen, the app's settings anywhere else.
    pub(crate) fn settings_key(&mut self, a: &crate::actions::OpenSettings, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen == crate::desktop::chrome::Screen::Bots && self.shown_bot().is_some() {
            self.open_bot_settings(window, cx);
        } else {
            self.open_settings(a, window, cx);
        }
    }

    /// The settings sheet of the bot shown, from the panel's settings button or ⌘,.
    pub(crate) fn open_bot_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.shown_bot() else { return };
        let choices = self.bot_choices();
        let bots = self.agents.bots.bots.clone();
        self.open(Overlay::BotSettings(bot.id.clone()), window, cx);
        if self.overlay.is_none() {
            return;
        }
        self.bot_screens.settings.update(cx, |f, cx| f.reset(&bot, bots, choices, window, cx));
    }

    /// What a bot may be set to here: the computers, their projects and the harnesses.
    pub(crate) fn bot_choices(&self) -> Choices {
        let projects = self.store.projects.iter().filter(|key| hosts::split(key).0.is_none()).cloned().collect();
        Choices {
            computers: self.bot_computers(),
            remote: self
                .agents
                .host_providers
                .iter()
                .map(|(host, list)| {
                    (host.clone(), agents::providers::IDS.into_iter().filter_map(|id| list.iter().find(|p| p.id == id).map(|p| Harness::of(id, p))).collect())
                })
                .collect(),
            projects,
            harnesses: agents::providers::IDS.into_iter().map(|id| Harness::of(id, self.agents.provider_info(id))).collect(),
        }
    }

    pub(crate) fn bot_settings_view(&mut self) -> Div {
        div().absolute().inset_0().flex().items_center().justify_center().child(self.bot_screens.settings.clone())
    }

    pub(crate) fn settings_sheet_owns(&self, ev: &agents::Event, cx: &App) -> bool {
        let f = self.bot_screens.settings.read(cx);
        match ev {
            agents::Event::BotFile { request, .. } => f.owns(request),
            agents::Event::BotError(e) => f.owns(&e.request),
            _ => false,
        }
    }

    pub(crate) fn on_settings_sheet_reply(&mut self, ev: agents::Event, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            agents::Event::BotFile { file, .. } => self.bot_screens.settings.update(cx, |f, cx| f.on_file(&file, window, cx)),
            agents::Event::BotError(e) => self.bot_screens.settings.update(cx, |f, cx| f.on_error(&e, cx)),
            _ => {}
        }
    }

    pub(crate) fn on_bot_settings_event(&mut self, form: &Entity<BotSettingsForm>, ev: &BotSettingsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            BotSettingsEvent::Close => self.close_overlay(window, cx),
            BotSettingsEvent::Read(bot) => {
                let request = self.outbox.local.bot_file_read(bot, SOUL);
                form.update(cx, |f, _| f.reading(request));
            }
            BotSettingsEvent::Save { bot, patch, soul } => {
                let name = self.agents.bots.bot(bot).map(|b| b.name.clone()).unwrap_or_default();
                if let Some(patch) = patch {
                    let request = self.outbox.local.bot_update(bot, patch);
                    self.bot_screens.note_saving(request, name.clone());
                }
                if let Some((content, base)) = soul {
                    let request = self.outbox.local.bot_file_write(bot, SOUL, content, base);
                    self.bot_screens.note_saving(request, name);
                }
                self.close_overlay(window, cx);
            }
            BotSettingsEvent::Delete(bot) => {
                let bot = bot.clone();
                self.close_overlay(window, cx);
                self.ask_delete_bot(&bot, window, cx);
            }
        }
    }
}
