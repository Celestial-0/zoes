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
        let agent = agent_name(&self.provider);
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
fn progress(m: &Move) -> String {
    let plural = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    match m.step.as_str() {
        // pocketd counts the commits and files only once packing is done.
        "packing" => "Packing changes".into(),
        "sending" => {
            format!("Sending {} and {}, {}", plural(m.commits, "commit"), plural(m.files, "file"), crate::settings::monitor::size(m.bytes.max(0) as u64))
        }
        _ => format!("Opening on {}", m.machine_name),
    }
}

fn agent_name(provider: &str) -> &str {
    match provider {
        "claude" => "Claude",
        "codex" => "Codex",
        other => other,
    }
}

/// pocketd refuses to cancel a move under way, so that tray offers nothing to press.
pub(super) fn tray(m: &Move, retrying: bool, cx: &mut Context<Desktop>) -> Option<Div> {
    let waiting = m.waiting() && !retrying;
    let (lead, title, detail) = if m.failed() {
        (icon("circle-x", 14., FAILED).into_any_element(), format!("Couldn't move to {}", m.machine_name), m.reason.clone())
    } else if waiting {
        (icon("clock", 14., TEXT_3).into_any_element(), format!("Moves to {}", m.machine_name), format!("when {} finishes", agent_name(&m.provider)))
    } else if m.moving() || m.waiting() {
        let mark = if cx.reduce_motion() {
            icon("spinner", 13., TEXT_3).into_any_element()
        } else {
            ui::own_view("move-wait", || spinner("move-wait", 13., TEXT_3).into_any_element()).into_any_element()
        };
        (mark, format!("Moving to {}", m.machine_name), progress(m))
    } else {
        return None;
    };
    let head = div()
        .min_h(px(26.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(lead)
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title))
        .child(div().flex_1().min_w_0().truncate().text_color(TEXT_3).child(detail))
        .when(waiting || m.failed(), |d| d.child(move_button(m, "cancel", "Cancel", ui::Variant::Ghost, cx)))
        .when(waiting, |d| d.child(move_button(m, "now", "Move now", ui::Variant::Secondary, cx)))
        .when(m.failed(), |d| d.child(move_button(m, "retry", "Try again", ui::Variant::Secondary, cx)));
    let output = (m.failed() && !m.detail.is_empty()).then(|| {
        div()
            .id("move-output")
            .mt(px(4.))
            .max_h(px(120.))
            .overflow_y_scroll()
            .px(px(10.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(FILL_2)
            .font_family(MONO)
            .text_size(px(11.5))
            .child(m.detail.clone())
    });
    let held = waiting.then(|| m.held.iter()).into_iter().flatten().map(|h| {
        div()
            .min_h(px(26.))
            .pl(px(22.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon("arrow-up", 12., TEXT_4))
            .child(div().flex_1().min_w_0().truncate().text_color(TEXT_2).child(h.text.clone()))
    });
    Some(crate::chat::composer::queue::surface().py(px(6.)).text_size(px(12.5)).text_color(TEXT_2).child(head).children(output).children(held))
}

#[cfg(test)]
mod tests {
    use super::progress;
    use agents::moves::Move;

    #[test]
    fn a_move_under_way_says_what_it_packs_sends_or_opens() {
        let m = |step: &str| Move { step: step.into(), commits: 1, files: 4, bytes: 217_088, machine_name: "vps".into(), ..Default::default() };
        assert_eq!(progress(&m("packing")), "Packing changes");
        assert_eq!(progress(&m("sending")), "Sending 1 commit and 4 files, 217 KB");
        assert_eq!(progress(&m("opening")), "Opening on vps");
    }
}
