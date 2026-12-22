use super::{NewForm, NewFormEvent, Target};
use crate::chat::composer::drop_zone;
use crate::chat::composer::send_button::send_button;
use crate::chat::composer::suggest::{Press, launch_list};
use crate::chat::composer::voice;
use crate::composer::Frame;
use crate::composer::rich::rich_keys;
use crate::composer::well::{chevron, context_row, well};
use crate::field::{self, with_field};
use chat::Action;
use gpui_kit::component::input::{Enter, Escape, IndentInline, MoveDown, MoveUp, Textarea};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

impl NewForm {
    fn suggesting(&self, cx: &App) -> (Option<String>, String) {
        (self.side.as_ref().and_then(|s| s.suggest_key.clone()), self.prompt.read(cx).value().to_string())
    }

    fn walk(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let (key, text) = self.suggesting(cx);
        let taken = self.suggest.walk(key.as_deref(), &text, down);
        if taken {
            cx.notify();
        }
        taken
    }

    fn take_pick(&mut self, cx: &mut Context<Self>) -> bool {
        let (key, text) = self.suggesting(cx);
        let Some(i) = self.suggest.chosen(key.as_deref(), &text) else { return false };
        cx.emit(NewFormEvent::Suggest(i));
        true
    }

    fn dismiss_list(&mut self, cx: &mut Context<Self>) -> bool {
        let (key, text) = self.suggesting(cx);
        let taken = self.suggest.dismiss(key.as_deref(), &text);
        if taken {
            cx.notify();
        }
        taken
    }

    /// Takes the list's keys while it shows, before the input's own bindings do.
    fn suggest_keys(&self, d: Div, cx: &mut Context<Self>) -> Div {
        let stop = |cx: &mut Context<Self>, taken: bool| {
            if taken {
                cx.stop_propagation();
            }
        };
        d.capture_action(cx.listener(move |this, _: &MoveUp, _, cx| {
            let taken = this.walk(false, cx);
            stop(cx, taken);
        }))
        .capture_action(cx.listener(move |this, _: &MoveDown, _, cx| {
            let taken = this.walk(true, cx);
            stop(cx, taken);
        }))
        .capture_action(cx.listener(move |this, _: &IndentInline, _, cx| {
            let taken = this.take_pick(cx);
            stop(cx, taken);
        }))
        .capture_action(cx.listener(move |this, e: &Enter, _, cx| {
            let taken = !e.secondary && !e.shift && this.take_pick(cx);
            stop(cx, taken);
        }))
        .capture_action(cx.listener(move |this, _: &Escape, _, cx| {
            let taken = this.dismiss_list(cx);
            stop(cx, taken);
        }))
    }
}

impl NewForm {
    fn ticket_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.tickets
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let remove = ui::icon_button_sized(("form-ticket-remove", i), "x", 22., TEXT_3)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if i < this.tickets.len() {
                            this.tickets.remove(i);
                        }
                        cx.notify();
                    }));
                let head = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .text_color(TEXT_3)
                    .children(t.key.clone())
                    .child(icon("branch", 11., TEXT_3))
                    .child(div().flex_1().min_w_0().truncate().child(t.branch.clone()))
                    .child(remove);
                let meta = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(TEXT_3)
                    .child(div().flex().items_center().gap(px(5.)).child(icon("folder", 12., TEXT_3)).child(t.project.clone()))
                    .children(
                        t.draft.labels.iter().map(|label| div().px(px(7.)).py(px(1.)).rounded(px(6.)).bg(FILL_3).text_color(TEXT_2).child(label.clone())),
                    );
                div()
                    .mb(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .rounded(px(10.))
                    .bg(FILL_2)
                    .child(head)
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).truncate().child(t.draft.title.clone()))
                    .child(meta)
                    .into_any_element()
            })
            .collect()
    }
}

impl Render for NewForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if crate::util::language_changed(&mut self.placeholder_locale) {
            let prompt = self.composer.read(cx).prompt.clone();
            prompt.update(cx, |s, cx| s.set_placeholder(i18n::t(super::PLACEHOLDER), window, cx));
        }
        let Some(side) = &self.side else { return div() };
        let f = &self.draft;
        let machine = self.machine_select(side, cx);
        let notice = self.machine_notice(side, cx);
        let project = self.project_select(side, cx);
        let scratch = f.scratch;
        let checkout = (!scratch).then(|| self.checkout_select(side, cx));
        let pr = f.linked_pr();
        let branch = match pr {
            Some(n) => Some(
                div()
                    .h(px(30.))
                    .px(px(6.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(7.))
                    .text_color(TEXT_3)
                    .child(icon("pull-request", 14., TEXT_3))
                    .child(i18n::tf("based off PR #{}", &[&n.to_string()])),
            ),
            None => (!scratch && f.target() == Target::Worktree).then(|| self.branch_select(side, cx)),
        };
        let here = self.here.is_some();
        let link = (!scratch && !here && pr.is_none() && side.opens).then(|| self.pr_select(cx));
        let prompt = &self.prompt;
        let empty = prompt.read(cx).value().trim().is_empty() && !self.composer.read(cx).draft.sends_without_text() && self.tickets.is_empty();
        let typing = !empty || prompt.read(cx).focus_handle(cx).is_focused(window);
        let ready = self.ready() && side.blocker.is_none() && side.preparation.as_ref().is_none_or(|p| matches!(p.phase, agents::setup::Phase::Ready(_)));
        let dictating = side.composer.read(cx).voice.owns(&voice::Target::Prompt(prompt.clone()));
        let send = send_button("form-start".into(), Action::Send, empty, !ready || dictating)
            .when(ready && !empty && !dictating, |d| d.on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Start))));
        let pill = pr.map(|n| {
            let unlink = div()
                .id("pr-unlink")
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(9.))
                .cursor_pointer()
                .hover(|s| s.bg(FILL_3))
                .child(icon("x", 10., TEXT_3))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.draft.unlink_pr();
                    cx.notify();
                }));
            div()
                .h(px(26.))
                .pl(px(9.))
                .pr(px(4.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .bg(FILL_2)
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .child(icon("pull-request", 13., TEXT_2))
                .child(format!("#{n}"))
                .child(unlink)
                .into_any_element()
        });
        let textarea = Textarea::new(&self.prompt);
        let trailing = link.map(IntoElement::into_any_element).into_iter().collect();
        let cards = self.ticket_cards(cx);
        let voice =
            voice::control(&side.composer, &side.composer.read(cx).voice, voice::Target::Prompt(self.prompt.clone()), "form-mic".into(), cx.reduce_motion());
        let frame = Frame {
            project: f.repo.clone(),
            typing,
            chips: &side.chips,
            attachments: &side.attachments,
            pills: pill.into_iter().collect(),
            cards,
            trailing,
            voice,
            send,
        };
        let composer = self.composer.update(cx, |c, cx| c.frame(textarea, frame, cx));
        let (key, text) = self.suggesting(cx);
        let list = launch_list(
            &self.suggest,
            key.as_deref(),
            &text,
            &side.chips.launch.pick.provider,
            |i| -> Press { Box::new(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Suggest(i)))) },
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.suggest.forget_list();
                cx.notify();
            }),
        );
        let composer = self.suggest_keys(composer, cx);
        let composer = rich_keys(&self.prompt, composer, cx).children(list);
        let error = f.reply.error.clone().map(|(message, detail)| ui::failure(message, detail).w_full().max_w(px(600.)).mt(px(10.)));
        let composer = if here {
            composer
        } else {
            let left = [Some(project.into_any_element()), branch.is_some().then(chevron), branch.map(IntoElement::into_any_element)];
            let right = [Some(machine.into_any_element()), checkout.map(IntoElement::into_any_element)];
            // Over a background image the well's own tint would let the picture through.
            well(context_row(left.into_iter().flatten(), right.into_iter().flatten()), composer).when(side.background.is_some(), |d| d.bg(field::veil()))
        };
        let escape = (!side.idle)
            .then(|| div().w_full().max_w(px(600.)).mt(px(8.)).flex().justify_end().text_size(px(12.)).text_color(TEXT_4).child(i18n::t("esc to cancel")));
        let content = div()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div().text_size(px(21.)).line_height(px(25.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(i18n::t("What should we build next?")),
            )
            .child(div().w_full().max_w(px(600.)).mt(px(20.)).child(composer))
            .children(error)
            .children(escape)
            .children(notice);
        let background = side.background.clone();
        let prompt = self.prompt.clone();
        // Not a `cx.listener`: the prompt's drop handler updates the composer.
        let drop = drop_zone(move |paths, window, cx| prompt.update(cx, |s, cx| s.drop_paths(paths, window, cx)));
        with_field(&mut self.field, |this| &mut this.field, background, "new-session-body", content, cx).relative().child(drop)
    }
}
