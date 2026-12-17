use super::{HandoffEvent, HandoffState};
use crate::desktop::Desktop;
use agents::moves::Move;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

impl Render for HandoffState {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.old.is_some() {
            return div().absolute().inset_0().flex().items_center().justify_center().child(
                ui::sheet(div().w(px(800.)).p(px(20.)).flex().flex_col().gap(px(16.)))
                    .child(ui::menu_label("Old conversation · View only"))
                    .child(div().id("old-conversation").h(px(520.)).overflow_y_scroll().text_size(px(14.)).text_color(TEXT_2).child(self.old_text.clone()))
                    .child(
                        ui::menu_row("old-earlier", "arrow-up", "Load earlier messages", None)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(HandoffEvent::Older))),
                    )
                    .child(ui::menu_row("old-close", "x", "Close", None).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(HandoffEvent::Close)))),
            );
        }
        let chosen = self.chosen.clone();
        let rows = self.machines.iter().enumerate().map(|(i, m)| {
            let on = chosen.as_deref() == Some(m.id.as_str());
            let sub = if !m.online {
                "Offline".to_string()
            } else if self.thread {
                "Lands in Threads there".to_string()
            } else if let Some(path) = &m.has {
                format!("{} is in {}", self.project, path)
            } else {
                format!("No {} yet, it'll be added first", self.project)
            };
            let id = m.id.clone();
            div()
                .id(("move-machine", i))
                .min_h(px(48.))
                .px(px(12.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(11.))
                .when(i > 0, |d| d.border_t(px(0.5)).border_color(SEPARATOR))
                .when(on, |d| d.bg(FILL_2))
                .when(!m.online, |d| d.opacity(0.45))
                .when(m.online, |d| {
                    d.cursor_pointer().hover(|s| s.bg(FILL_1)).on_click(cx.listener(move |h, _: &ClickEvent, _, cx| {
                        h.choose(&id);
                        cx.notify();
                    }))
                })
                .child(ui::radio(on))
                .child(icon(m.glyph, 16., TEXT_2))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(m.name.clone())
                                .child(ui::dot(6., if m.online { SUCCESS } else { TEXT_5 })),
                        )
                        .child(div().mt(px(2.)).truncate().text_size(px(11.5)).text_color(TEXT_3).child(sub)),
                )
        });
        let rows: Vec<_> = rows.collect();
        let dest = self.machines.iter().find(|m| Some(&m.id) == self.chosen.as_ref()).cloned();
        let field = |label: String, input: &Entity<InputState>, hint: Option<String>| {
            div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .child(ui::field_label(label))
                .child(
                    ui::field_box()
                        .child(icon("folder", 13., TEXT_3))
                        .child(div().flex_1().font_family(MONO).child(Input::new(input).appearance(false).p_0().text_size(px(13.)))),
                )
                .children(hint.map(|h| div().text_size(px(12.)).text_color(TEXT_3).child(h)))
        };
        let place = dest.as_ref().filter(|_| !self.thread).map(|d| match &d.has {
            Some(path) => field(format!("New worktree on {}", d.name), &self.worktree, Some(format!("From the {} already in {}.", self.project, path))),
            None => div()
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(crate::modals::add_to_machine::method_field(
                    self.choice,
                    &d.name,
                    &self.repo,
                    &self.from,
                    |h: &mut Self, v, cx| {
                        h.choice.pick(v);
                        cx.notify();
                    },
                    None::<fn(&mut Self, &mut Context<Self>)>,
                    cx,
                ))
                .child(field(format!("Folder on {}", d.name), &self.into, None)),
        });
        let agent = match self.provider.as_str() {
            "claude" => "Claude",
            "codex" => "Codex",
            p => p,
        };
        let close = ui::icon_button("move-close", "x").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(HandoffEvent::Close)));
        let cancel = ui::large(ui::button("move-cancel", ui::Variant::Secondary, None, "Cancel"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(HandoffEvent::Close)));
        let submit = match dest.as_ref().filter(|_| self.ready()) {
            Some(d) => {
                let id = d.id.clone();
                ui::large(ui::button("move-submit", ui::Variant::Primary, None, format!("Move to {}", d.name)))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(HandoffEvent::Start(id.clone()))))
            }
            None => ui::large(ui::button("move-submit", ui::Variant::Primary, None, "Move")).opacity(0.5).cursor_default(),
        };
        let mut body = vec![
            div()
                .mt(px(-8.))
                .text_size(px(13.))
                .text_color(TEXT_3)
                .child(format!("{agent} stops its current turn, then carries this conversation and your changes over and picks up there. The folder here stays until you delete it."))
                .into_any_element(),
            div()
                .flex()
                .flex_col()
                .gap(px(7.))
                .child(ui::field_label("To"))
                .child(div().rounded(px(10.)).border_1().border_color(SEPARATOR).overflow_hidden().children(rows))
                .into_any_element(),
        ];
        body.extend(place.map(IntoElement::into_any_element));
        if !self.picks.files.is_empty() {
            body.push(
                crate::modals::ignored_files::field(
                    &self.picks,
                    |h: &mut Self, path, cx| {
                        match path {
                            Some(p) => h.picks.toggle(&p),
                            None => h.picks.toggle_all(),
                        }
                        cx.notify();
                    },
                    cx,
                )
                .into_any_element(),
            );
        }
        body.push(crate::modals::form::footer(div(), cancel, submit).into_any_element());
        div().absolute().inset_0().child(ui::modal("Move to another machine", 520., 72., close, body))
    }
}
fn move_button(m: &Move, name: &'static str, label: &str, variant: ui::Variant, cx: &mut Context<Desktop>) -> Stateful<Div> {
    let request = m.request_id.clone();
    ui::button(crate::desktop::chrome::id(format!("move-{name}")), variant, None, label.to_string())
        .h(px(26.))
        .text_size(px(12.5))
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| d.move_action(&request, name, window, cx)))
}
pub(crate) fn action_link(id: String, label: String) -> Stateful<Div> {
    ui::link(crate::desktop::chrome::id(id), label).font_weight(FontWeight::NORMAL).text_color(TEXT_2).hover(|s| s.text_color(TEXT))
}

/// A rule across the chat with what happened in its middle.
pub(crate) fn moved_line(glyph: &'static str, label: String, actions: impl IntoIterator<Item = Stateful<Div>>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(12.5))
        .text_color(TEXT_3)
        .child(div().flex_1().h(px(0.5)).bg(SEPARATOR))
        .child(icon(glyph, 13., TEXT_3))
        .child(label)
        .children(actions)
        .child(div().flex_1().h(px(0.5)).bg(SEPARATOR))
}
pub(super) fn panel(m: &Move, retrying: bool, cx: &mut Context<Desktop>) -> Div {
    let frame = div().px(px(32.)).pb(px(12.)).flex().justify_center();
    let body = div().w_full().max_w(px(816.)).text_size(px(12.5)).text_color(TEXT_3);
    if m.waiting() && !retrying {
        let note = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .child(icon("clock", 14., TEXT_3))
            .child(div().flex_1().child(format!(
                "Moves to {} when {} finishes",
                m.machine_name,
                if m.provider == "claude" {
                    "Claude"
                } else if m.provider == "codex" {
                    "Codex"
                } else {
                    &m.provider
                }
            )))
            .child(move_button(m, "cancel", "Cancel", ui::Variant::Ghost, cx))
            .child(move_button(m, "now", "Move now", ui::Variant::Ghost, cx));
        let bubbles = m.held.iter().map(|h| {
            div()
                .my(px(8.))
                .p(px(12.))
                .rounded(px(12.))
                .bg(FILL_2)
                .child(div().mb(px(5.)).text_size(px(11.)).text_color(TEXT_3).child(format!("Goes to {}", m.machine_name)))
                .child(div().text_color(TEXT).child(h.text.clone()))
        });
        return frame.child(body.children(bubbles).child(note));
    }
    if !m.moving() && !m.waiting() && !m.failed() {
        return frame;
    }
    let failed = m.failed();
    let (lead, text) = if failed {
        let text = div()
            .flex()
            .gap(px(8.))
            .child(div().flex_none().text_color(TEXT).font_weight(FontWeight::MEDIUM).child(format!("Couldn't move to {}.", m.machine_name)))
            .child(div().min_w_0().truncate().text_color(TEXT_3).child(m.reason.clone()));
        (icon("circle-x", 15., FAILED).into_any_element(), text)
    } else {
        (spinner("move-wait", 13., TEXT_3).into_any_element(), div().child(format!("Moving to {}…", m.machine_name)))
    };
    let line = div()
        .w_full()
        .max_w(px(crate::chat::composer::MAX_WIDTH))
        .min_h(px(44.))
        .pl(px(14.))
        .pr(px(8.))
        .py(px(7.))
        .rounded(px(12.))
        .bg(FILL_1)
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(13.))
        .text_color(TEXT_2)
        .child(lead)
        .child(div().flex_1().min_w_0().child(text))
        .child(move_button(m, "cancel", "Cancel", ui::Variant::Ghost, cx))
        .when(failed, |d| d.child(move_button(m, "retry", "Try again", ui::Variant::Secondary, cx)));
    frame.child(line)
}
