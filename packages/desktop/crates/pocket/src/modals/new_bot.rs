//! The New bot sheet, in steps: who it is (a mascot, a colour, a name and a job, with the bot drawn live above them),
//! then the computer it lives on and the projects, harness, new work and instructions it starts with, each shown only
//! when there is a choice to make. It also edits a bot's look, and turns an automation into a bot, in one step.

pub(crate) mod draft;

use self::draft::{Draft, FromAutomation, Step, Submitted, request, shuffled, step_words, steps, turn_request};
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::modals::bot_fields::{Choices, NEW_WORK, new_work_label, project_name, projects_value, toggled};
use crate::modals::form::footer;
use agents::bots::{BotError, BotInfo, BotPatch, NewBot};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{Acc, Body, Look, Mood, Variant};

const SHEET_TOP: f32 = 120.;
const WIDTH: f32 = 440.;

/// Where the sheet's `bot.create` stands. Enter reaches both the name field and the sheet, so a create asked for and
/// not yet sent already holds off a second.
#[derive(Default, PartialEq)]
enum Sending {
    #[default]
    Idle,
    Asked,
    Sent(String),
}

pub(crate) enum NewBotEvent {
    Close,
    Create(Box<NewBot>, Box<Submitted>),
    Edit(String, Box<BotPatch>),
}

/// A row of the Work step whose choices show under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    Projects,
    Harness,
    NewWork,
}

pub(crate) struct NewBotForm {
    name: Entity<InputState>,
    job: Entity<InputState>,
    instructions: Entity<TextareaState>,
    draft: Draft,
    pub(crate) choices: Choices,
    step: usize,
    open: Option<Pick>,
    adding: bool,
    /// The automation the sheet turns into a bot; none makes a new one.
    from: Option<FromAutomation>,
    bots: Vec<BotInfo>,
    sending: Sending,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<NewBotEvent> for NewBotForm {}

impl NewBotForm {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name your bot"));
        let job = cx.new(|cx| InputState::new(window, cx).placeholder("What it\u{2019}s for, e.g. Bug triager"));
        let instructions = cx.new(|cx| TextareaState::new(window, cx).placeholder("Stack, habits, things to avoid. Sent with every turn.").auto_grow(3, 8));
        let enter = |this: &mut Self, _, ev: &InputEvent, cx: &mut Context<Self>| {
            if let InputEvent::PressEnter { .. } = ev {
                this.advance(cx);
            } else {
                this.error = None;
            }
            cx.notify();
        };
        let subs = vec![cx.subscribe(&name, enter), cx.subscribe(&job, enter)];
        Self {
            name,
            job,
            instructions,
            draft: Draft::default(),
            choices: Choices::default(),
            step: 0,
            open: None,
            adding: false,
            from: None,
            bots: Vec::new(),
            sending: Sending::Idle,
            error: None,
            _subs: subs,
        }
    }

    fn name(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    /// Opens on a new bot with a fresh look, landing in `folder` if a folder's + opened it.
    pub(crate) fn reset(&mut self, folder: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let harness = self.choices.sole_harness();
        self.start(Draft { look: shuffled(seed()), folder, new_work: "ask".into(), harness, ..Draft::default() }, "", window, cx);
        self.from = None;
    }

    /// Opens on bot `bot`'s look and name, to change them.
    pub(crate) fn reset_edit(&mut self, bot: &BotInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.start(Draft { look: Look::decode(&bot.avatar), editing: Some(bot.id.clone()), ..Draft::default() }, &bot.name.clone(), window, cx);
        self.from = None;
    }

    /// Opens on turning `from` into a bot, named as the automation is.
    pub(crate) fn reset_from(&mut self, from: FromAutomation, window: &mut Window, cx: &mut Context<Self>) {
        self.start(Draft { look: shuffled(seed()), ..Draft::default() }, &from.name.clone(), window, cx);
        self.from = Some(from);
    }

    fn start(&mut self, draft: Draft, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = draft;
        self.sending = Sending::Idle;
        self.error = None;
        (self.step, self.open, self.adding) = (0, None, false);
        self.job.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        self.instructions.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        self.name.update(cx, |s, cx| {
            s.set_value(name.to_string(), window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// The steps this sheet walks: editing a look or turning an automation into a bot takes one.
    fn steps(&self) -> Vec<Step> {
        if self.from.is_some() || self.draft.editing.is_some() {
            return vec![Step::Who];
        }
        let c = &self.choices;
        steps(c.computers.len(), c.projects.len(), c.pickable_harnesses())
    }

    pub(crate) fn capture_step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.name.update(cx, |s, cx| s.set_value("Echo", window, cx));
        self.job.update(cx, |s, cx| s.set_value("Triages the morning bug reports", window, cx));
        self.step = self.steps().iter().position(|s| *s == step).expect("missing New bot step");
        cx.notify();
    }

    fn take_fields(&mut self, cx: &App) {
        self.draft.job = self.job.read(cx).value().to_string();
        self.draft.instructions = if self.adding { self.instructions.read(cx).value().to_string() } else { String::new() };
    }

    /// Continue: on to the next step once the name is good, or Create on the last.
    fn advance(&mut self, cx: &mut Context<Self>) {
        let last = self.steps().len().saturating_sub(1);
        if self.step >= last {
            return self.submit(cx);
        }
        self.take_fields(cx);
        if let Err(e) = request(&self.draft, &self.name(cx), &self.bots) {
            self.error = Some(e);
            self.step = 0;
        } else {
            self.step += 1;
            self.open = None;
        }
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.step == 0 {
            return cx.emit(NewBotEvent::Close);
        }
        self.step -= 1;
        self.open = None;
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        self.take_fields(cx);
        if self.sending != Sending::Idle {
            return;
        }
        let name = self.name(cx);
        if let Some(bot) = self.draft.editing.as_ref().and_then(|id| self.bots.iter().find(|b| b.id == *id)) {
            match draft::edit(bot, self.draft.look, &name, &self.bots) {
                Ok(Some(patch)) => cx.emit(NewBotEvent::Edit(bot.id.clone(), Box::new(patch))),
                Ok(None) => cx.emit(NewBotEvent::Close),
                Err(e) => self.error = Some(e),
            }
            cx.notify();
            return;
        }
        let req = match &self.from {
            Some(from) => turn_request(&self.draft, &name, from, &self.bots),
            None => request(&self.draft, &name, &self.bots),
        };
        match req {
            Ok(req) => {
                self.sending = Sending::Asked;
                cx.emit(NewBotEvent::Create(Box::new(req), Box::new(Submitted::of(&self.draft, &name))));
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }

    fn set(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        change(&mut self.draft);
        cx.notify();
    }

    fn computers(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.choices.computers.iter().enumerate().map(|(i, c)| {
            let id = c.computer.id.clone();
            let on = self.draft.computer == id;
            let tile = div().size(px(36.)).flex_none().flex().items_center().justify_center().rounded(px(10.)).bg(FILL_2).child(icon(
                if id.is_empty() { "laptop" } else { "server" },
                18.,
                TEXT_2,
            ));
            let state = c.state.unwrap_or("This computer");
            div()
                .id(("new-bot-computer", i))
                .px(px(12.))
                .py(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(12.))
                .cursor_pointer()
                .when(on, |d| d.bg(SURFACE).shadow(vec![ui::ring(TEXT, 1.5)]))
                .when(!on, |d| d.shadow(vec![ui::ring(HAIRLINE, 1.)]).hover(|s| s.bg(FILL_1)))
                .child(tile)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(c.computer.name.clone()))
                        .child(div().text_size(px(12.5)).text_color(TEXT_3).child(state)),
                )
                .children(on.then(|| icon("check", 14., TEXT)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let id = id.clone();
                    this.set(|d| d.computer = id, cx)
                }))
        });
        div().flex().flex_col().gap(px(8.)).children(rows)
    }

    fn work_row(&self, pick: Pick, key: &str, value: impl IntoElement, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.open == Some(pick);
        div()
            .id(SharedString::from(format!("new-bot-{pick:?}")))
            .w_full()
            .h(px(40.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_1))
            .child(div().w(px(84.)).flex_none().text_size(px(13.)).text_color(TEXT_3).child(key.to_string()))
            .child(div().flex_1().min_w_0().flex().items_center().gap(px(6.)).text_size(px(13.)).text_color(TEXT).child(value))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 14., TEXT_3))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open = if this.open == Some(pick) { None } else { Some(pick) };
                cx.notify();
            }))
    }

    fn work_choices(&self, pick: Pick, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let d = &self.draft;
        match pick {
            Pick::Projects => self
                .choices
                .projects
                .clone()
                .into_iter()
                .enumerate()
                .map(|(i, p)| {
                    ui::menu_pick(("new-bot-project", i), icon("folder", 13., TEXT_2), &project_name(&p), d.projects.contains(&p))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set(|d| d.projects = toggled(&d.projects, &p), cx)))
                        .into_any_element()
                })
                .collect(),
            Pick::Harness => {
                let chosen = d.harness.clone().unwrap_or_else(|| "claude".into());
                self.choices
                    .harnesses
                    .iter()
                    .filter(|h| h.pickable())
                    .enumerate()
                    .map(|(i, h)| {
                        let id = h.id;
                        ui::menu_pick(("new-bot-harness", i), theme::provider_icon(id, 13., TEXT), theme::provider_name(id), chosen == id)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open = None;
                                this.set(|d| d.harness = Some(id.into()), cx)
                            }))
                            .into_any_element()
                    })
                    .collect()
            }
            Pick::NewWork => NEW_WORK
                .iter()
                .enumerate()
                .map(|(i, (wire, label, what))| {
                    let on = d.new_work == *wire;
                    div()
                        .id(("new-bot-new-work", i))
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
                            this.set(|d| d.new_work = wire.to_string(), cx)
                        }))
                        .into_any_element()
                })
                .collect(),
        }
    }

    fn work(&self, cx: &mut Context<Self>) -> Div {
        let d = self.draft.clone();
        let harness = d.harness.clone().unwrap_or_else(|| "claude".into());
        let rows: [(Pick, &str, AnyElement); 3] = [
            (
                Pick::Projects,
                "Projects",
                div().flex().items_center().gap(px(6.)).child(icon("folder", 14., TEXT_2)).child(projects_value(&d.projects)).into_any_element(),
            ),
            (
                Pick::Harness,
                "Harness",
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(theme::provider_icon(&harness, 13., TEXT))
                    .child(theme::provider_name(&harness))
                    .into_any_element(),
            ),
            (Pick::NewWork, "New work", div().child(new_work_label(&d.new_work)).into_any_element()),
        ];
        let mut list = div().flex().flex_none().flex_col().rounded(px(12.)).bg(CARD).shadow(vec![ui::ring(HAIRLINE, 0.5)]).overflow_hidden();
        for (i, (pick, key, value)) in rows.into_iter().enumerate() {
            let under = (self.open == Some(pick)).then(|| div().px(px(6.)).pb(px(6.)).flex().flex_col().children(self.work_choices(pick, cx)));
            list = list.child(div().when(i > 0, |d| d.border_t(px(0.5)).border_color(HAIRLINE)).child(self.work_row(pick, key, value, cx)).children(under));
        }
        let instructions = if self.adding {
            ui::field_box()
                .h_auto()
                .py(px(8.))
                .child(Textarea::new(&self.instructions).appearance(false).flex_1().text_size(px(13.)).line_height(px(19.)))
                .into_any_element()
        } else {
            div()
                .child(ui::button("new-bot-add-instructions", Variant::Ghost, Some("plus"), "Add instructions").h(px(30.)).on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| {
                        this.adding = true;
                        this.instructions.update(cx, |s, cx| s.focus(window, cx));
                        cx.notify();
                    },
                )))
                .into_any_element()
        };
        div().flex().flex_col().gap(px(14.)).child(list).child(instructions)
    }

    fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.draft.look = look;
        cx.notify();
    }

    fn accessories(&self, cx: &mut Context<Self>) -> Div {
        let look = self.draft.look;
        let tiles = Acc::ALL.into_iter().enumerate().map(|(i, acc)| {
            let on = look.acc == acc;
            div()
                .id(("new-bot-acc", i))
                .size(px(52.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .cursor_pointer()
                .when(on, |d| d.bg(SURFACE).shadow(vec![ui::ring(TEXT, 1.5)]))
                .when(!on, |d| d.hover(|s| s.bg(FILL_2)))
                .child(ui::mascot(Look { acc, ..look }, 40., Mood::Idle))
                .tooltip(move |window, cx| Tooltip::new(acc.label()).build(window, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_look(Look { acc, ..this.draft.look }, cx)))
        });
        div().flex().justify_between().children(tiles)
    }

    fn colours(&self, cx: &mut Context<Self>) -> Div {
        let look = self.draft.look;
        let swatch = |i: usize, body: Body, cx: &mut Context<Self>| {
            let on = look.body == body;
            div()
                .id(("new-bot-body", i))
                .size(px(30.))
                .rounded_full()
                .cursor_pointer()
                .bg(body.tint())
                .shadow(if on { vec![ui::ring(SURFACE, 2.), ui::ring(TEXT, 4.)] } else { vec![ui::ring(HAIRLINE, 1.)] })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_look(Look { body, ..this.draft.look }, cx)))
        };
        let (top, bottom) = Body::ALL.split_at(6);
        let row = |bodies: &[Body], from: usize, cx: &mut Context<Self>| {
            div().flex().justify_center().gap(px(16.)).children(bodies.iter().enumerate().map(|(i, b)| swatch(from + i, *b, cx)).collect::<Vec<_>>())
        };
        div().flex().flex_col().gap(px(12.)).child(row(top, 0, cx)).child(row(bottom, 6, cx))
    }
}

/// A seed for the starting look that differs sheet to sheet.
fn seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as u64 / 1000)
}

impl Render for NewBotForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.sending != Sending::Idle;
        let named = !self.name(cx).trim().is_empty();
        let steps = self.steps();
        self.step = self.step.min(steps.len() - 1);
        let step = steps[self.step];
        let last = self.step + 1 == steps.len();
        let title = match (&self.from, &self.draft.editing, steps.len()) {
            (Some(f), ..) => format!("Turn \u{201c}{}\u{201d} into a bot", f.name),
            (None, Some(_), _) => "Edit look".into(),
            (None, None, 1) => "New bot".into(),
            (None, None, _) => step.title().into(),
        };
        let close = ui::icon_button("new-bot-close", "x").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewBotEvent::Close)));
        let words = step_words(self.step, steps.len()).map(|w| div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(TEXT_3).child(w));
        let header = div()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(words)
                    .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title)),
            )
            .child(close);
        let preview = div().flex().justify_center().py(px(4.)).child(ui::mascot(self.draft.look, 120., if named { Mood::Happy } else { Mood::Idle }));
        let new = self.from.is_none() && self.draft.editing.is_none();
        let name = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(ui::field_box().h(px(44.)).child(Input::new(&self.name).appearance(false).flex_1().mx(px(-10.)).text_center().text_size(px(15.))))
            .when(new, |d| d.child(ui::field_box().child(Input::new(&self.job).appearance(false).flex_1().mx(px(-10.)).text_center().text_size(px(13.5)))))
            .children(self.error.clone().map(|e| div().text_center().text_size(px(12.)).text_color(FAILED_TEXT).child(e)));
        let note = self.from.as_ref().map(|f| {
            div().text_size(px(12.)).line_height(px(17.)).text_color(TEXT_3).child(format!(
                "Its prompt becomes the first draft of its soul and the {} becomes its automation, so it doesn't run twice.",
                if f.webhook { "webhook" } else { "schedule" }
            ))
        });
        let go = match (&self.from, &self.draft.editing, busy) {
            (_, _, true) => "Creating\u{2026}",
            _ if !last => "Continue",
            (Some(_), _, false) => "Turn into bot",
            (None, Some(_), false) => "Save",
            (None, None, false) => "Create",
        };
        let ready = named && !busy;
        let cancel = ui::large(ui::button("new-bot-cancel", Variant::Secondary, None, if self.step == 0 { "Cancel" } else { "Back" }))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.back(cx)));
        let submit = ui::large(ui::button("new-bot-create", Variant::Primary, None, go))
            .when(ready, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.advance(cx))))
            .when(!ready, |d| d.opacity(0.45).cursor_default());
        let max_h = window.viewport_size().height - px(SHEET_TOP + 24.);
        let body = div().id("new-bot-scroll").flex_1().min_h_0().overflow_y_scroll().px(px(22.)).flex().flex_col().gap(px(18.));
        let body = match step {
            Step::Who => body.child(preview).child(name).child(self.accessories(cx)).child(self.colours(cx)).children(note),
            Step::Computer => body.child(self.computers(cx)),
            Step::Work => body.child(self.work(cx)),
        };
        ui::sheet(div().w(px(WIDTH)).max_h(max_h).pt(px(18.)).pb(px(18.)).flex().flex_col().gap(px(16.)))
            .id("new-bot")
            .rounded(px(R_DIALOG))
            .occlude()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "enter" && ev.keystroke.modifiers.platform {
                    this.advance(cx);
                }
            }))
            .child(header.px(px(22.)))
            .child(body)
            .child(footer(div(), cancel, submit).px(px(22.)))
    }
}

impl Desktop {
    pub(crate) fn reset_new_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choices = self.bot_choices();
        self.bot_screens.new_bot.update(cx, |f, cx| {
            f.choices = choices;
            f.reset(None, window, cx)
        });
    }

    /// New bot from a folder's +: the bot lands in that folder.
    pub(crate) fn open_new_bot_in(&mut self, folder: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.open(Overlay::NewBot, window, cx);
        let choices = self.bot_choices();
        self.bot_screens.new_bot.update(cx, |f, cx| {
            f.choices = choices;
            f.reset(folder, window, cx)
        });
    }

    pub(crate) fn open_edit_look(&mut self, bot: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bot) = self.agents.bots.bot(bot).cloned() else { return };
        self.close_menus(cx);
        self.open(Overlay::NewBot, window, cx);
        self.bot_screens.new_bot.update(cx, |f, cx| {
            f.bots = self.agents.bots.bots.clone();
            f.reset_edit(&bot, window, cx)
        });
    }

    /// The sheet that turns automation `id` into a bot.
    pub(crate) fn open_turn_into_bot(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.agents.automations.items.iter().find(|a| a.id == id) else { return };
        let from = FromAutomation { id: a.id.clone(), name: a.name.clone(), webhook: a.webhook };
        self.close_menus(cx);
        self.open(Overlay::NewBot, window, cx);
        self.bot_screens.new_bot.update(cx, |f, cx| f.reset_from(from, window, cx));
    }

    pub(crate) fn new_bot_view(&mut self, cx: &mut Context<Self>) -> Div {
        let form = self.bot_screens.new_bot.clone();
        let bots = self.agents.bots.bots.clone();
        form.update(cx, |f, _| f.bots = bots);
        div().absolute().top(px(SHEET_TOP)).left_0().right_0().flex().justify_center().child(form)
    }

    pub(crate) fn on_new_bot_event(&mut self, form: &Entity<NewBotForm>, ev: &NewBotEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            NewBotEvent::Close => self.close_overlay(window, cx),
            NewBotEvent::Create(req, submitted) => {
                let id = self.outbox.local.bot_create(req);
                self.bot_screens.creating.insert(id.clone(), (**submitted).clone());
                form.update(cx, |f, cx| {
                    f.sending = Sending::Sent(id);
                    cx.notify();
                });
            }
            NewBotEvent::Edit(bot, patch) => {
                self.outbox.local.bot_update(bot, patch);
                self.close_overlay(window, cx);
            }
        }
    }

    /// Takes pocketd's answer to the sheet's `bot.create`: an ack selects the bot once listed and moves it into its
    /// folder, and closes the sheet if it still shows that create; a refusal shows under the name, or as a toast once
    /// the sheet moved on. False when the answer isn't the sheet's.
    pub(crate) fn new_bot_reply(&mut self, request: &str, error: Option<&BotError>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let form = self.bot_screens.new_bot.clone();
        let here = matches!(&form.read(cx).sending, Sending::Sent(id) if id == request);
        if error.is_some() && !here {
            self.bot_screens.creating.remove(request);
            return false;
        }
        let Some(submitted) = self.bot_screens.creating.remove(request) else { return false };
        if here {
            form.update(cx, |f, cx| {
                f.sending = Sending::Idle;
                f.error = error.map(crate::bots::reply_message);
                // The error shows under the name, on the first step.
                if f.error.is_some() {
                    f.step = 0;
                }
                cx.notify();
            });
        }
        if error.is_none() {
            if here && self.overlay == Some(Overlay::NewBot) {
                self.close_overlay(window, cx);
            }
            self.await_created_bot(submitted, window, cx);
        }
        cx.notify();
        true
    }
}
