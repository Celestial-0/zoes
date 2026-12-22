use super::access_pill::Shown;
use super::model_pill::Pill;
use super::voice;
use super::{
    ChatBoxEvent, ComposerState, INPUT_LINE_HEIGHT, INPUT_TEXT_SIZE, MIN_ROWS, attachments, frame_on, guess, marks_overlay, pointer_left, send_button,
    shows_button,
};
use crate::desktop::Desktop;
use crate::desktop::chrome::id;
use agents::Summary;
use gpui_kit::component::input::{IndentInline, MoveRight, Textarea};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;
use theme::*;

pub(super) struct Face {
    pub(super) terminal: String,
    pub(super) locked: Option<&'static str>,
    pub(super) busy: bool,
    pub(super) offline: bool,
    pub(super) stopping: bool,
    pub(super) caps: chat::Capabilities,
    pub(super) pill: Pill,
    pub(super) access: Option<Shown>,
    pub(super) map: Option<Stateful<Div>>,
    pub(super) listed: bool,
    pub(super) suggestions: Option<Div>,
    pub(super) attachments: PathBuf,
}

impl Desktop {
    pub(super) fn prompt_face(&self, terminal: &str, agent: &Summary, locked: Option<&'static str>, cx: &mut Context<Self>) -> Face {
        let view_only = locked.is_some();
        let composer = self.chats.composer.clone();
        let held = composer.read(cx).holds(&agent.id);
        let map = self.chats.views.get(&agent.id).map(|v| v.read(cx).transcript()).and_then(|t| self.chats.map.update(cx, |m, cx| m.chip(agent, &t, cx)));
        Face {
            terminal: terminal.to_string(),
            locked,
            busy: self.chat_busy(agent, cx),
            offline: self.offline_note(hosts::split(&agent.cwd).0).is_some(),
            stopping: self.chat_stopping(agent, cx),
            caps: self.chat_caps(&agent.provider),
            pill: self.chat_model(agent, view_only, &composer, cx),
            access: self.chat_access(agent, view_only),
            map,
            listed: composer.read(cx).owner().is_some_and(|id| self.agents.get(id).is_some()),
            suggestions: (!view_only && held).then(|| self.suggest_list(cx)).flatten(),
            attachments: self.store.home().join("attachments"),
        }
    }
}

impl ComposerState {
    pub(super) fn prompt_box(&self, agent: &Summary, face: Face, ghost: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Face { terminal, locked, busy, offline, stopping, caps, pill, access, map, listed, suggestions, attachments: dir } = face;
        let view_only = locked.is_some();
        let held = self.holds(&agent.id);
        let (typed, draft) = self.draft_of(&agent.id, cx);
        let empty = typed.trim().is_empty() && !draft.is_some_and(crate::composer::Draft::sends_without_text);
        let typing = !empty || (held && self.input.read(cx).focus_handle(cx).is_focused(window));
        let action = chat::action(busy, stopping, empty);
        let transfer = self.transfers.get(&agent.id);
        let blocked = offline || !caps.allows(action) || (!empty && transfer.is_some_and(|h| busy || h.blocked()));
        let press = |t: &str| {
            let t = t.to_string();
            cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(ChatBoxEvent::Press { terminal: t.clone(), action }))
        };
        let left = cx.listener(|this, over: &bool, _, _| {
            if pointer_left(*over, this.pressing_send) {
                this.clicked_send = None;
            }
        });
        let released = || cx.listener(|this, _: &MouseUpEvent, _, _| this.pressing_send = false);
        // The id names the action so the tooltip of the button a send was clicked on doesn't stay on the Stop that replaced it.
        let dictating = self.voice.owns(&voice::Target::Chat(agent.id.clone()));
        let send = if view_only {
            None
        } else if transfer.is_some_and(|h| h.sending()) {
            Some(send_button::transferring(id(format!("chat-handoff:{terminal}")), cx.reduce_motion()))
        } else if shows_button(action, empty) && !(dictating && matches!(action, chat::Action::Send | chat::Action::Steer | chat::Action::Queue)) {
            Some(
                send_button::send_button(id(format!("chat-send:{terminal}:{action:?}")), action, empty, blocked)
                    .on_hover(left)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, _| this.pressing_send = true))
                    .on_mouse_up(MouseButton::Left, released())
                    .on_mouse_up_out(MouseButton::Left, released())
                    .when(!blocked, |b| b.on_click(press(&terminal))),
            )
        } else {
            None
        };
        let voice = (!view_only)
            .then(|| voice::control(&cx.entity(), &self.voice, voice::Target::Chat(agent.id.clone()), id(format!("chat-mic:{terminal}")), cx.reduce_motion()))
            .flatten();
        let attach = (!view_only).then(|| {
            attachments::attach_button(
                id(format!("chat-attach:{terminal}")),
                "paperclip",
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(ChatBoxEvent::Attach);
                }),
            )
        });
        let strip = draft.and_then(|d| attachments::strip(d, cx));
        // A locked box keeps the height of the one it stands in for, so the composer doesn't jump when a move starts or ends.
        let input = if let Some(why) = locked {
            div()
                .px(px(10.))
                .py(px(8.))
                .min_h(px(MIN_ROWS as f32 * INPUT_LINE_HEIGHT + 16.))
                .line_height(px(INPUT_LINE_HEIGHT))
                .text_color(TEXT_3)
                .child(why)
                .into_any_element()
        } else if !held {
            // Another chat's draft is in the input; this one's shows until a press here takes the input.
            let shown = if typed.is_empty() { (self.placeholder.borrow().clone(), TEXT_3) } else { (readable(&typed, draft), TEXT) };
            div()
                .px(px(10.))
                .py(px(8.))
                .min_h(px(MIN_ROWS as f32 * INPUT_LINE_HEIGHT + 16.))
                .line_height(px(INPUT_LINE_HEIGHT))
                .text_color(shown.1)
                .child(shown.0)
                .into_any_element()
        } else {
            let (this, input) = (cx.weak_entity(), self.input.clone());
            let textarea = crate::composer::pills::with_pills(Textarea::new(&self.input))
                .appearance(false)
                .text_size(px(INPUT_TEXT_SIZE))
                .line_height(px(INPUT_LINE_HEIGHT))
                .on_paste(move |item, window, cx| crate::composer::paste_in(&this, &input, &dir, item, window, cx));
            let field = div().child(textarea).child(marks_overlay(self.input.clone()));
            match ghost {
                // The guess sets the box's height, which an empty input's two rows would cut short; the input lies over it.
                Some(text) => div().relative().child(guess::ghost(text)).child(field.absolute().top_0().left_0().right_0()).into_any_element(),
                None => field.into_any_element(),
            }
        };
        let (t, a, g, dictating) = (terminal.clone(), agent.id.clone(), agent.id.clone(), voice::Target::Chat(agent.id.clone()));
        let accept = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if this.take_guess(&g, window, cx) {
                cx.stop_propagation();
            }
        };
        let accept_right = accept.clone();
        let text = crate::composer::prompt_text().child(input);
        let divider = attach.is_some().then(crate::composer::well::divider);
        // The bar's padding around a send button's height, so it stands as tall with no button as with one.
        let bar = crate::composer::prompt_bar()
            .min_h(px(4. + send_button::SIZE + 11.))
            .children(attach)
            .children(divider)
            .children(self.goal_pill(agent, view_only, cx))
            .child(self.model_pill(&pill, cx))
            .children(map)
            .child(div().flex_1().min_w_0().truncate().text_right().text_size(px(12.)).text_color(TEXT_4).children(ghost.map(|_| "Tab to use the suggestion")))
            .children(access.map(|shown| self.access_pill(&agent.id, shown, cx)))
            .children(voice)
            .children(send);
        crate::composer::rich::rich_keys(&self.input, frame_on(self.suggest_keys(listed, div(), cx), typing), cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    this.take_input(&a, window, cx);
                    this.input.update(cx, |s, cx| s.focus(window, cx));
                }),
            )
            .on_key_down(cx.listener(move |this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    if this.cancel_dictation(&dictating, window, cx) {
                        return cx.stop_propagation();
                    }
                    if this.draft.escape_account() || this.draft.escape_model() {
                        cx.stop_propagation();
                        return cx.notify();
                    }
                    cx.emit(ChatBoxEvent::Escape(t.clone()));
                }
            }))
            .when(ghost.is_some(), |d| {
                d.capture_action(cx.listener(move |this, _: &IndentInline, window, cx| accept(this, window, cx)))
                    .capture_action(cx.listener(move |this, _: &MoveRight, window, cx| accept_right(this, window, cx)))
            })
            .children(suggestions)
            .children(strip)
            .child(text)
            .child(bar)
    }
}

/// A parked draft's words as they read outside the textarea, its quotes by their labels.
fn readable(typed: &str, draft: Option<&crate::composer::Draft>) -> String {
    draft.map_or_else(|| typed.to_string(), |d| crate::composer::quotes::readable(typed, &d.quotes))
}
