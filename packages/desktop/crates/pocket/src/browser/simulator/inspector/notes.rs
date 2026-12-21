//! The notes pinned on the device, under the Notes tab: what each says, and what its agent made of it.

use super::super::canvas_view::number;
use super::{Inspector, InspectorEvent, heading, note, section, soft_button};
use ::device::notes::{Note, State, remove, reopen};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// What became of a note, in the agent's words when it has any.
fn became(n: &Note) -> Option<(&'static str, String)> {
    let how = match n.state {
        State::Open => return None,
        State::Fixed => "Fixed",
        State::Asks => "Needs you",
    };
    Some((how, if n.by.is_empty() { n.reply.clone() } else { format!("{} — {}", n.reply, n.by) }))
}

impl Inspector {
    pub(crate) fn set_notes(&mut self, notes: Vec<Note>, cx: &mut Context<Self>) {
        self.notes = notes;
        cx.notify();
    }

    /// Runs `job` on note `n` off the UI thread, and has the chat told what it answers.
    fn on_note(&mut self, n: u32, job: impl FnOnce(&str, u32) -> Result<Option<String>, String> + Send + 'static, cx: &mut Context<Self>) {
        let page = self.page.clone();
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { job(&page, n) }).await;
            this.update(cx, |_, cx| match done {
                Ok(Some(text)) => cx.emit(InspectorEvent::Noted(text, n)),
                Ok(None) => {}
                Err(e) => cx.emit(InspectorEvent::Failed(format!("Couldn't change the note: {e}"))),
            })
        })
        .detach();
    }

    fn note_row(&self, first: bool, n: &Note, cx: &mut Context<Self>) -> AnyElement {
        let id = n.n;
        let closed = became(n);
        let fixed = n.state == State::Fixed;
        div()
            .py(px(9.))
            .flex()
            .gap(px(9.))
            .when(!first, |d| d.border_t_1().border_color(SEPARATOR))
            .child(number(id))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .text_size(px(12.5))
                    .text_color(TEXT)
                    .child(n.text.clone())
                    .child(div().truncate().text_size(px(11.)).text_color(TEXT_3).child(n.on.name().to_string()))
                    .when_some(closed.clone(), |d, (how, reply)| {
                        d.child(
                            div()
                                .pt(px(3.))
                                .text_size(px(12.))
                                .text_color(TEXT_2)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.))
                                        .text_color(TEXT)
                                        .child(div().size(px(6.)).rounded(px(3.)).bg(if fixed { SUCCESS } else { ACCENT }))
                                        .child(how),
                                )
                                .child(reply),
                        )
                    })
                    .when(closed.is_some(), |d| {
                        d.child(
                            div().pt(px(4.)).flex().child(
                                soft_button(("note-reopen", id as usize), "Reopen")
                                    .tooltip(|window, cx| Tooltip::new("Open it again and tell the chat").build(window, cx))
                                    .on_click(cx.listener(move |i, _: &ClickEvent, _, cx| i.on_note(id, |page, n| reopen(page, n).map(Some), cx))),
                            ),
                        )
                    }),
            )
            .child(
                ui::icon_button_sized(("note-remove", id as usize), "trash", 24., TEXT_3)
                    .tooltip(|window, cx| Tooltip::new("Remove").build(window, cx))
                    .on_click(cx.listener(move |i, _: &ClickEvent, _, cx| i.on_note(id, |page, n| remove(page, n).map(|()| None), cx))),
            )
            .into_any_element()
    }

    pub(super) fn notes_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(info) = &self.info else { return note("No device selected.") };
        let mine: Vec<&Note> = self.notes.iter().filter(|n| n.device == info.steady).collect();
        let body = if mine.is_empty() {
            note("None yet. Pin one on what is wrong on the screen, and the chat's agent gets it with the marked screenshot.")
        } else {
            section().children(mine.iter().enumerate().map(|(i, n)| self.note_row(i == 0, n, cx))).into_any_element()
        };
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(heading("Pinned"))
                    .child(div().flex_1())
                    .child(soft_button("note-pin", "Pin a note").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(InspectorEvent::Pin)))),
            )
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Note, State, became};

    #[test]
    fn a_closed_note_says_how_it_went_and_whose_word_it_is() {
        let mut n = Note { reply: "Which blue?".into(), by: "Fix login".into(), state: State::Asks, ..Default::default() };
        assert_eq!(became(&n), Some(("Needs you", "Which blue? — Fix login".into())));
        (n.state, n.by) = (State::Fixed, String::new());
        assert_eq!(became(&n), Some(("Fixed", "Which blue?".into())));
        assert_eq!(became(&Note::default()), None);
    }
}
