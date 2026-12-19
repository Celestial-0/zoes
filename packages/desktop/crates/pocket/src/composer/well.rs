use crate::chat::composer::RADIUS;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

pub(crate) fn well(context: Div, card: impl IntoElement) -> Div {
    div().flex().flex_col().rounded(px(RADIUS + 4.)).bg(WELL).border_1().border_color(SEPARATOR).px(px(4.)).pb(px(4.)).child(context).child(card)
}

pub(crate) fn context_row(left: impl IntoIterator<Item = AnyElement>, right: impl IntoIterator<Item = AnyElement>) -> Div {
    let side = || div().flex().items_center().gap(px(2.));
    div()
        .min_h(px(38.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(12.5))
        .text_color(TEXT_2)
        .child(side().min_w_0().children(left))
        .child(side().flex_none().children(right))
}

pub(crate) fn chevron() -> AnyElement {
    icon("chevron-right", 11., TEXT_4).into_any_element()
}

pub(crate) fn quiet(chip: Stateful<Div>, open: bool) -> Stateful<Div> {
    chip.h(px(28.)).px(px(7.)).gap(px(6.)).when(!open, |d| d.bg(transparent_black()))
}

pub(crate) fn divider() -> Div {
    div().flex_none().w(px(1.)).h(px(16.)).mx(px(4.)).bg(SEPARATOR)
}
