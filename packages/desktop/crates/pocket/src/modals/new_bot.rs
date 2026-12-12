//! The New bot sheet: a mascot, a colour and a name, with the bot drawn live above them. It also edits a bot's look,
//! and turns an automation into a bot.

pub(crate) mod draft;

use self::draft::{Draft, FromAutomation, Submitted, request, shuffled, turn_request};
use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::modals::form::footer;
use agents::bots::{BotError, BotInfo, BotPatch, NewBot};
use gpui_kit::component::input::{Input, InputEvent, InputState};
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

pub(crate) struct NewBotForm {
    name: Entity<InputState>,
    draft: Draft,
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
        let subs = vec![cx.subscribe(&name, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.submit(cx);
            } else {
                this.error = None;
            }
            cx.notify();
        })];
        Self { name, draft: Draft::default(), from: None, bots: Vec::new(), sending: Sending::Idle, error: None, _subs: subs }
    }

    fn name(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    /// Opens on a new bot with a fresh look, landing in `folder` if a folder's + opened it.
    pub(crate) fn reset(&mut self, folder: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.start(Draft { look: shuffled(seed()), folder, editing: None }, "", window, cx);
        self.from = None;
    }

    /// Opens on bot `bot`'s look and name, to change them.
    pub(crate) fn reset_edit(&mut self, bot: &BotInfo, window: &mut Window, cx: &mut Context<Self>) {
        self.start(Draft { look: Look::decode(&bot.avatar), folder: None, editing: Some(bot.id.clone()) }, &bot.name.clone(), window, cx);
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
        let title = match (&self.from, &self.draft.editing) {
            (Some(f), _) => format!("Turn \u{201c}{}\u{201d} into a bot", f.name),
            (None, Some(_)) => "Edit look".into(),
            (None, None) => "New bot".into(),
        };
        let close = ui::icon_button("new-bot-close", "x").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewBotEvent::Close)));
        let header =
            div().flex().items_center().child(div().flex_1().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title)).child(close);
        let preview = div().flex().justify_center().py(px(4.)).child(ui::mascot(self.draft.look, 120., if named { Mood::Happy } else { Mood::Idle }));
        let name = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(ui::field_box().h(px(44.)).child(Input::new(&self.name).appearance(false).flex_1().mx(px(-10.)).text_center().text_size(px(15.))))
            .children(self.error.clone().map(|e| div().text_center().text_size(px(12.)).text_color(FAILED_TEXT).child(e)));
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
        let cancel = ui::large(ui::button("new-bot-cancel", Variant::Secondary, None, "Cancel"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewBotEvent::Close)));
        let submit = ui::large(ui::button("new-bot-create", Variant::Primary, None, go))
            .when(ready, |d| d.on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit(cx))))
            .when(!ready, |d| d.opacity(0.45).cursor_default());
        let max_h = window.viewport_size().height - px(SHEET_TOP + 24.);
        let body = div()
            .id("new-bot-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(22.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(preview)
            .child(name)
            .child(self.accessories(cx))
            .child(self.colours(cx))
            .children(note);
        ui::sheet(div().w(px(WIDTH)).max_h(max_h).pt(px(18.)).pb(px(18.)).flex().flex_col().gap(px(16.)))
            .id("new-bot")
            .rounded(px(R_DIALOG))
            .occlude()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "enter" && ev.keystroke.modifiers.platform {
                    this.submit(cx);
                }
            }))
            .child(header.px(px(22.)))
            .child(body)
            .child(footer(div(), cancel, submit).px(px(22.)))
    }
}

impl Desktop {
    pub(crate) fn reset_new_bot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bot_screens.new_bot.update(cx, |f, cx| f.reset(None, window, cx));
    }

    /// New bot from a folder's +: the bot lands in that folder.
    pub(crate) fn open_new_bot_in(&mut self, folder: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.open(Overlay::NewBot, window, cx);
        self.bot_screens.new_bot.update(cx, |f, cx| f.reset(folder, window, cx));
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
                cx.notify();
            });
        }
        if error.is_none() {
            if here && self.overlay == Some(Overlay::NewBot) {
                self.close_overlay(window, cx);
            }
            self.await_created_bot(submitted.name, submitted.folder, window, cx);
        }
        cx.notify();
        true
    }
}
