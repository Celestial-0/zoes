pub(crate) mod draft;

use self::draft::{Draft, FromAutomation, Submitted, request, shuffled, turn_request};
use crate::bots::colors::*;
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::modals::bot_fields::Choices;
use agents::bots::{BotError, BotInfo, BotPatch, NewBot};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use ui::{Acc, Body, Look, Mood};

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

pub(crate) struct NewBotForm {
    name: Entity<InputState>,
    draft: Draft,
    pub(crate) choices: Choices,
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
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Name your Bot"));
        let enter = |this: &mut Self, _, ev: &InputEvent, cx: &mut Context<Self>| {
            if let InputEvent::PressEnter { .. } = ev {
                this.submit(cx);
            } else {
                this.error = None;
            }
            cx.notify();
        };
        let subs = vec![cx.subscribe(&name, enter)];
        Self { name, draft: Draft::default(), choices: Choices::default(), from: None, bots: Vec::new(), sending: Sending::Idle, error: None, _subs: subs }
    }

    fn name(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    /// Opens on a new bot with a fresh look, landing in `folder` if a folder's + opened it.
    pub(crate) fn reset(&mut self, folder: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let harness = self.choices.default_harness();
        self.start(Draft { look: Look { body: Body::Mint, acc: Acc::None }, folder, harness, ..Draft::default() }, "", window, cx);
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
        self.name.update(cx, |s, cx| {
            s.set_value(name.to_string(), window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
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
        if self.from.is_none() && name.trim().chars().count() > 24 {
            self.error = Some("Use up to 24 characters.".into());
            cx.notify();
            return;
        }
        if self.from.is_none() && self.draft.harness.is_none() {
            self.error = Some("Connect an installed agent that supports bots first.".into());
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

    fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.draft.look = look;
        cx.notify();
    }

    fn accessories(&self, cx: &mut Context<Self>) -> Div {
        let look = self.draft.look;
        let mut tiles = Acc::ALL.into_iter().enumerate().map(|(i, acc)| {
            let on = look.acc == acc;
            div()
                .id(("new-bot-acc", i))
                .size(px(49.8))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .when(on, |d| d.bg(CANVAS).border_1().border_color(ACCENT_RING))
                .when(!on, |d| d.hover(|s| s.bg(FILL_2)))
                .child(ui::mascot(Look { acc, ..look }, 40., Mood::Idle))
                .tooltip(move |window, cx| Tooltip::new(acc.label()).build(window, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_look(Look { acc, ..this.draft.look }, cx)))
        });
        let row = || div().flex().gap(px(4.)).justify_center();
        div().flex().flex_col().gap(px(8.)).child(row().children(tiles.by_ref().take(7))).child(row().children(tiles))
    }

    fn colours(&self, cx: &mut Context<Self>) -> Div {
        let look = self.draft.look;
        let swatch = |i: usize, body: Body, cx: &mut Context<Self>| {
            let on = look.body == body;
            div()
                .id(("new-bot-body", i))
                .size(px(28.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(on, |d| d.border_1().border_color(ACCENT_RING))
                .child(div().size(px(22.)).rounded_full().bg(body.tint()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_look(Look { body, ..this.draft.look }, cx)))
        };
        div()
            .mt(px(12.))
            .pt(px(14.))
            .border_t_1()
            .border_color(HAIRLINE)
            .flex()
            .justify_between()
            .children(Body::ALL.into_iter().enumerate().map(|(i, body)| swatch(i, body, cx)))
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
        let title = match (&self.from, &self.draft.editing) {
            (Some(f), _) => format!("Turn “{}” into a bot", f.name),
            (None, Some(_)) => "Edit look".into(),
            (None, None) => "Create new Bot".into(),
        };
        let close = ui::icon_button("new-bot-close", "x").absolute().right_0().on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewBotEvent::Close)));
        let header = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(24.))
            .child(div().max_w_full().px(px(32.)).truncate().text_size(px(17.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(title))
            .child(close);
        let mood = if self.error.is_some() {
            Mood::Oops
        } else if busy {
            Mood::Thinking
        } else {
            Mood::Idle
        };
        let preview = div().flex().justify_center().mb(px(8.)).child(ui::mascot::preview("new-bot-preview", self.draft.look, 100., mood, cx.reduce_motion()));
        let label = |text: &'static str| div().pl(px(16.)).text_size(px(12.)).line_height(px(16.)).text_color(TEXT_2).mb(px(6.)).child(text);
        let name = div()
            .h(px(38.))
            .flex()
            .items_center()
            .bg(COMPOSER_SURFACE)
            .rounded(px(12.))
            .px(px(16.))
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.)])
            .child(Input::new(&self.name).appearance(false).mx(px(-10.)).flex_1().text_size(px(14.)).text_color(TEXT));
        let picker = div()
            .flex()
            .flex_col()
            .rounded(px(12.))
            .bg(COMPOSER_SURFACE)
            .shadow(vec![ui::ring(HAIRLINE, 1.)])
            .px(px(16.))
            .pt(px(14.))
            .pb(px(13.))
            .child(self.accessories(cx))
            .child(self.colours(cx));
        let note = self.from.as_ref().map(|f| {
            div().text_size(px(12.)).line_height(px(17.)).text_color(TEXT_3).child(format!(
                "Its prompt becomes the first draft of its soul and the {} becomes its automation, so it doesn't run twice.",
                if f.webhook { "webhook" } else { "schedule" }
            ))
        });
        let go = match (&self.from, &self.draft.editing, busy) {
            (_, _, true) => "Creating\u{2026}",
            (Some(_), _, false) => "Turn into bot",
            (None, Some(_), false) => "Save",
            (None, None, false) => "Create",
        };
        let ready = named && !busy;
        let button = |id: &'static str, label: &'static str| {
            div().id(id).flex_1().h(px(32.)).flex().items_center().justify_center().text_size(px(14.)).rounded_full().cursor_pointer().child(label)
        };
        let cancel = button("new-bot-cancel", "Cancel")
            .bg(FILL_1)
            .text_color(TEXT)
            .hover(|d| d.bg(FILL_2))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewBotEvent::Close)));
        let submit = button("new-bot-create", go)
            .when(ready, |d| {
                d.bg(PRIMARY).text_color(ON_PRIMARY).hover(|s| s.opacity(0.9)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit(cx)))
            })
            .when(!ready, |d| d.bg(FILL_4).text_color(TEXT_2).opacity(0.65).cursor_default());
        let body = div()
            .id("new-bot-scroll")
            .min_h_0()
            .overflow_y_scroll()
            .px(px(16.))
            .pt(px(28.))
            .pb(px(2.))
            .child(preview)
            .child(label("Name"))
            .child(name)
            .children(self.error.clone().map(|e| div().text_size(px(12.)).text_color(FAILED_TEXT).child(e)))
            .child(div().mt(px(12.)).child(label("Avatar")))
            .child(picker)
            .children(note);
        div()
            .id("new-bot")
            .font_weight(FontWeight::NORMAL)
            .w(px(WIDTH))
            .max_h(window.viewport_size().height - px(32.))
            .py(px(16.))
            .flex()
            .flex_col()
            .rounded(px(20.))
            .bg(CANVAS)
            .shadow(vec![ui::ring(HAIRLINE, 1.)])
            .occlude()
            .child(header.mx(px(16.)))
            .child(body)
            .child(div().flex().flex_none().gap(px(8.)).mx(px(16.)).mt(px(18.)).child(cancel).child(submit))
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
        div().absolute().inset_0().flex().items_center().justify_center().child(form)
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
