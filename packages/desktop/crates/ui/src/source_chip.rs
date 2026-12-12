use gpui_kit::*;
use theme::*;

/// A small grey chip naming where something came from or stands: an icon, then a label that clips past 170px.
pub fn source_chip(icon_name: Option<&str>, label: impl Into<SharedString>) -> Div {
    div()
        .h(px(20.))
        .pl(px(6.))
        .pr(px(8.))
        .max_w(px(170.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .rounded(px(10.))
        .bg(FILL_2)
        .text_size(px(11.5))
        .text_color(TEXT_2)
        .whitespace_nowrap()
        .overflow_hidden()
        .children(icon_name.map(|n| icon(n, 12., TEXT_2)))
        .child(label.into())
}
