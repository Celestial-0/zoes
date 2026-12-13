use super::{HandoffEvent, HandoffState};
use crate::desktop::Desktop;
use agents::moves::Move;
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
        let rows = self.machines.iter().enumerate().map(|(i, (id, name))| {
            let id = id.clone();
            ui::menu_row(("move-machine", i), "server", name, None)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(HandoffEvent::Start(id.clone()))))
        });
        div().absolute().inset_0().flex().items_center().justify_center().child(
            ui::sheet(div().w(px(320.)).p(px(10.)).flex().flex_col())
                .child(ui::menu_label("Move to"))
                .children(rows)
                .child(ui::menu_row("move-close", "x", "Cancel", None).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(HandoffEvent::Close)))),
        )
    }
}
fn waiting_action(m: &Move, name: &'static str, label: &str, cx: &mut Context<Desktop>) -> Stateful<Div> {
    let request = m.request_id.clone();
    ui::button(crate::desktop::chrome::id(format!("move-{name}")), ui::Variant::Ghost, None, label.to_string())
        .h(px(26.))
        .text_size(px(12.5))
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| d.move_action(&request, name, window, cx)))
}
fn action(m: &Move, name: &'static str, label: &str, cx: &mut Context<Desktop>) -> Stateful<Div> {
    let request = m.request_id.clone();
    ui::link(crate::desktop::chrome::id(format!("move-action:{name}")), label.to_string())
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| d.move_action(&request, name, window, cx)))
}
pub(super) fn panel(m: &Move, opened: bool, glyph: &'static str, cx: &mut Context<Desktop>) -> Div {
    let frame = div().px(px(32.)).pb(px(12.)).flex().justify_center();
    let body = div().w_full().max_w(px(816.)).text_size(px(12.5)).text_color(TEXT_3);
    if m.waiting() {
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
            .child(waiting_action(m, "cancel", "Cancel", cx))
            .child(waiting_action(m, "now", "Move now", cx));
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
    if m.state == "moved" {
        let time = chrono::DateTime::from_timestamp_millis(m.moved_at).map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default();
        let line = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .child(div().flex_1().h(px(0.5)).bg(SEPARATOR))
            .child(icon(glyph, 13., TEXT_3))
            .child(format!("Moved from {} · {time}", m.source_name));
        let line = if m.source_machine.is_empty() {
            if m.old_deleted {
                line.child("Old folder deleted")
            } else {
                line.child(action(m, "reveal", if opened { "Opened in Finder" } else { "Open old folder" }, cx))
                    .when(m.can_delete, |d| d.child(action(m, "delete", "Delete it", cx)))
            }
        } else {
            line
        };
        let line = line.when(m.summary_only, |d| d.child(action(m, "old", "View old conversation", cx))).child(div().flex_1().h(px(0.5)).bg(SEPARATOR));
        return frame.child(body.child(line));
    }
    if !m.moving() && m.state != "failed" {
        return frame;
    }
    let steps = [
        format!("Pack {} and {}", crate::util::plural(m.commits, "commit", "commits"), crate::util::plural(m.files, "changed file", "changed files")),
        format!("Send to {}", m.machine_name),
        format!(
            "Open {} there with this conversation",
            if m.provider == "claude" {
                "Claude"
            } else if m.provider == "codex" {
                "Codex"
            } else {
                &m.provider
            }
        ),
    ];
    let current = match m.step.as_str() {
        "sending" => 1,
        "opening" => 2,
        _ => 0,
    };
    let rows = steps.into_iter().enumerate().map(|(i, text)| {
        let failed = m.state == "failed" && i == current;
        let glyph = if i < current {
            icon("check-seal", 13., TEXT_3).into_any_element()
        } else if i == current && !failed {
            spinner(("move-step", i), 13., TEXT_3).into_any_element()
        } else {
            div().w(px(13.)).child("·").into_any_element()
        };
        div()
            .flex()
            .items_start()
            .gap(px(9.))
            .child(glyph)
            .child(
                div()
                    .flex_1()
                    .text_color(if failed { FAILED_TEXT } else { TEXT_2 })
                    .child(text)
                    .when(failed, |d| d.child(div().mt(px(3.)).child(m.reason.clone()))),
            )
            .when(i == 0 && m.bytes > 0, |d| d.child(format!("{} KB", m.bytes / 1024)))
    });
    frame.child(
        ui::sheet(body.p(px(16.)).flex().flex_col().gap(px(12.)))
            .child(div().flex().items_center().gap(px(9.)).text_color(TEXT).child(icon(glyph, 16., TEXT_2)).child(format!("Moving to {}", m.machine_name)))
            .children(rows)
            .when(m.state == "failed", |d| d.child(action(m, "retry", "Try again", cx))),
    )
}
