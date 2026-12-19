use super::Editor;
use crate::design::edit::Action;
use agents::design::editing::Phase;
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::Segment;
use web::design::{Device, Mode};

fn status_text(e: &Editor) -> String {
    match e.phase() {
        Phase::Failed(why) => format!("Couldn't save: {why}"),
        Phase::Conflict => "This design was changed somewhere else. Your edit is kept.".into(),
        Phase::Disconnected => "Offline. Your edit is kept and goes when Zoes is back.".into(),
        Phase::Saved | Phase::Saving => e.notice.clone().unwrap_or_else(|| {
            let project = e.project.as_deref().unwrap_or("Project unavailable");
            format!("{project} · revision {}", e.rev())
        }),
    }
}

impl Editor {
    /// Select or Preview, the three devices and zoom, in one quiet row under the stage.
    pub(super) fn tools(&self, cx: &mut Context<Self>) -> Div {
        let live = self.surface_ready();
        let mode = div().id("design-mode").child(ui::segmented(
            vec![
                Segment { icon: Some("pointer"), value: Mode::Select, label: "Select".into(), badge: None },
                Segment { icon: Some("play"), value: Mode::Preview, label: "Preview".into(), badge: None },
            ],
            self.mode(),
            true,
            false,
            |this: &mut Self, mode, cx| this.set_mode(mode, cx),
            cx,
        ));
        let devices = div().id("design-device").child(ui::segmented(
            [(Device::Desktop, "1280"), (Device::Tablet, "768"), (Device::Phone, "390")]
                .into_iter()
                .map(|(value, label)| Segment { icon: None, value, label: label.into(), badge: None })
                .collect(),
            self.device(),
            true,
            false,
            |this: &mut Self, device, cx| this.set_device(device, cx),
            cx,
        ));
        let step = |id: &'static str, glyph: &'static str, name: &'static str, up: bool| {
            ui::icon_button_sized(id, glyph, 24., TEXT_2)
                .tooltip(move |window, cx| Tooltip::new(name).build(window, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.zoom(Some(up), cx)))
        };
        let fit = div()
            .id("design-fit")
            .h(px(24.))
            .min_w(px(44.))
            .px(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .text_size(px(12.))
            .text_color(TEXT_2)
            .tooltip(|window, cx| Tooltip::new("Fit design").build(window, cx))
            .child(self.percent().map_or("Fit".to_string(), |p| format!("{p}%")))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.zoom(None, cx)));
        div().h(px(44.)).flex_none().px(px(10.)).flex().items_center().justify_center().gap(px(8.)).when(live, |d| {
            d.child(mode).child(devices).child(step("design-zoom-out", "minus", "Zoom out", false)).child(fit).child(step(
                "design-zoom-in",
                "plus",
                "Zoom in",
                true,
            ))
        })
    }

    /// The strip under the stage: where the design stands, and what to do about trouble.
    pub(super) fn status(&self, cx: &mut Context<Self>) -> Div {
        let text = status_text(self);
        let hint =
            (self.mode() == Mode::Select && self.selected.is_none() && matches!(self.phase(), Phase::Saved)).then_some("Click an element to add it to chat");
        let trouble = !matches!(self.phase(), Phase::Saved | Phase::Saving);
        let link = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(8.))
                .h(px(22.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(FILL_2))
                .text_size(px(12.))
                .text_color(TEXT)
                .child(label)
        };
        let retry = matches!(self.phase(), Phase::Failed(_) | Phase::Disconnected) && self.reading.is_none() && self.draft().is_some();
        div()
            .h(px(30.))
            .flex_none()
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(6.))
            .border_t_1()
            .border_color(SEPARATOR)
            .text_size(px(12.))
            .text_color(if trouble { FAILED } else { TEXT_3 })
            .child(div().min_w_0().truncate().child(text))
            .child(div().flex_1())
            .children(trouble.then(|| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .when(retry, |d| d.child(link("design-retry", "Retry").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retry(cx)))))
                    .child(link("design-reload", "Reload").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.discard_draft(cx);
                        this.reload(cx);
                    })))
                    .child(link("design-export-draft", "Export draft").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export(true, cx))))
            }))
            .children(hint.map(|h| div().text_color(TEXT_4).child(h)))
    }

    /// The picked element: what it is, how to change it, and why not when the source can't be patched for it.
    pub(super) fn edit_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let selected = self.selected.as_ref()?;
        let name = format!("<{}> {}", selected.pick.tag, selected.pick.label);
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon("pointer", 13., TEXT_2))
            .child(div().min_w_0().flex_1().truncate().text_size(px(12.5)).text_color(TEXT).child(name))
            .child(
                ui::icon_button_sized("design-pick-dismiss", "x", 20., TEXT_3)
                    .tooltip(|window, cx| Tooltip::new("Drop the selection").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.dismiss_pick(cx))),
            );
        let body = match selected.refusal.as_ref().filter(|_| selected.text.is_none()) {
            Some(why) if selected.pick.font_px <= 0. || !self.can_edit() => {
                div().text_size(px(12.)).text_color(TEXT_3).child(format!("{} It is in the chat for the agent to change.", why.reason()))
            }
            _ => {
                let actions = div().id("design-action").child(ui::segmented(
                    Action::ALL
                        .into_iter()
                        .filter(|(a, _)| *a != Action::Text || selected.text.is_some())
                        .map(|(value, label)| Segment { icon: None, value, label: label.into(), badge: None })
                        .collect(),
                    self.action,
                    true,
                    false,
                    |this: &mut Self, action, cx| {
                        // `choose` sets the field, which needs the window.
                        this.pending_action = Some(action);
                        cx.notify();
                    },
                    cx,
                ));
                let takes = self.action.takes_value();
                let busy = !self.can_edit();
                let apply = div()
                    .id("design-apply")
                    .h(px(26.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(13.))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .bg(if busy { FILL_2 } else { PRIMARY })
                    .text_color(if busy { TEXT_4 } else { ON_PRIMARY })
                    .when(!busy, |d| d.cursor_pointer().on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.apply(window, cx))))
                    .child("Apply");
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(actions)
                    .children(takes.then(|| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(26.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .rounded(px(8.))
                            .bg(FILL_2)
                            .text_size(px(12.5))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(Input::new(&self.value).appearance(false).p_0().text_size(px(12.5)))
                    }))
                    .children((!takes).then(|| div().flex_1()))
                    .child(apply)
            }
        };
        Some(
            div()
                .flex_none()
                .mx(px(10.))
                .mb(px(8.))
                .p(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(12.))
                .bg(WELL)
                .border_1()
                .border_color(SEPARATOR)
                .child(head)
                .child(body),
        )
    }
}
