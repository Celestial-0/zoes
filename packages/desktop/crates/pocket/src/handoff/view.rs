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
fn move_button(m: &Move, name: &'static str, label: &str, variant: ui::Variant, cx: &mut Context<Desktop>) -> Stateful<Div> {
    let request = m.request_id.clone();
    ui::button(crate::desktop::chrome::id(format!("move-{name}")), variant, None, label.to_string())
        .h(px(26.))
        .text_size(px(12.5))
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| d.move_action(&request, name, window, cx)))
}
fn action(m: &Move, name: &'static str, label: &str, cx: &mut Context<Desktop>) -> Stateful<Div> {
    let request = m.request_id.clone();
    ui::link(crate::desktop::chrome::id(format!("move-action:{name}")), label.to_string())
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| d.move_action(&request, name, window, cx)))
}
pub(super) fn panel(m: &Move, opened: bool, retrying: bool, glyph: &'static str, cx: &mut Context<Desktop>) -> Div {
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
    if !m.moving() && !m.waiting() && !m.failed() {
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
    let failed = m.failed();
    let rows = steps.into_iter().enumerate().map(|(i, text)| {
        let (marker, color) = if i < current {
            (icon("circle-check", 16., SUCCESS).into_any_element(), TEXT_3)
        } else if i > current {
            (div().size(px(10.)).rounded_full().border(px(1.5)).border_color(TEXT_4).into_any_element(), TEXT_3)
        } else if failed {
            (icon("circle-x", 16., FAILED).into_any_element(), FAILED_TEXT)
        } else {
            (spinner(("move-step", i), 14., TEXT_2).into_any_element(), TEXT)
        };
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .child(div().size(px(18.)).flex_none().flex().items_center().justify_center().child(marker))
            .child(
                div()
                    .flex_1()
                    .pt(px(1.))
                    .text_color(color)
                    .child(text)
                    .when(failed && i == current, |d| d.child(div().mt(px(4.)).text_size(px(12.5)).text_color(TEXT_2).child(m.reason.clone()))),
            )
            .when(i == 0 && m.bytes > 0, |d| d.child(div().pt(px(1.)).child(format!("{} KB", m.bytes / 1024))))
    });
    let title = if failed { format!("Couldn't move to {}", m.machine_name) } else { format!("Moving to {}", m.machine_name) };
    let sheet = ui::sheet(div().w(px(440.)).p(px(20.)).flex().flex_col().gap(px(14.)).text_size(px(13.)).text_color(TEXT_3))
        .rounded(px(R_DIALOG))
        .child(div().mb(px(4.)).flex().items_center().gap(px(10.)).text_size(px(14.)).text_color(TEXT).child(icon(glyph, 16., TEXT_2)).child(title))
        .children(rows)
        .when(failed || m.waiting(), |d| {
            let (name, label) = if failed { ("retry", "Try again") } else { ("now", "Move now") };
            d.child(div().mt(px(6.)).flex().justify_end().gap(px(8.)).child(move_button(m, "cancel", "Cancel", ui::Variant::Ghost, cx)).child(move_button(
                m,
                name,
                label,
                ui::Variant::Primary,
                cx,
            )))
        });
    // Over the chat, not the window: the moving chat is locked, the rest of the app isn't.
    div().absolute().inset_0().flex().items_center().justify_center().child(ui::scrim("move-scrim")).child(sheet)
}
