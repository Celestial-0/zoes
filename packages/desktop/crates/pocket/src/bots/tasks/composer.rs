use crate::bots::colors::*;
use crate::desktop::Desktop;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::Textarea;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::icon;

pub(super) fn owner_mark(size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(linear_gradient(135., linear_color_stop(rgb(0xf59e0b), 0.), linear_color_stop(rgb(0xe11d48), 1.)))
        .text_size(px(10.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xffffff))
        .child("You")
}

impl Desktop {
    pub(super) fn task_composer(&mut self, bot: &str, task: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let input = self.task_draft(bot, task, window, cx);
        let empty = input.read(cx).value().trim().is_empty();
        let (b, t) = (bot.to_string(), task.to_string());
        let send = div()
            .id("task-send")
            .size(px(29.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if empty { FILL_3 } else { PRIMARY })
            .child(icon("arrow-up", 17., if empty { TEXT_3 } else { ON_PRIMARY }))
            .when(!empty, |s| s.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.send_task_comment(&b, &t, window, cx))));
        let focused = input.focus_handle(cx).is_focused(window);
        let field = Textarea::new(&input).appearance(false).text_color(TEXT).xsmall().text_size(px(14.)).line_height(px(20.));
        div()
            .flex_none()
            .px(px(10.))
            .py(px(7.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .bg(FILL_1)
            .border_1()
            .border_color(if focused { ACCENT_RING } else { SEPARATOR })
            .child(owner_mark(28.))
            .child(div().flex_1().min_w_0().child(field))
            .child(send)
    }
}
