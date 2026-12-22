use super::logic::Col;
use super::parts::status_glyph;
use super::{Board, Layout};
use agents::tickets::Status;
use gpui_kit::*;
use theme::*;

fn line(width: f32, height: f32) -> Div {
    div().w(px(width)).h(px(height)).flex_none().rounded(px(6.)).bg(FILL_4)
}

impl Board {
    pub(super) fn loading_board(&self) -> AnyElement {
        if self.layout == Layout::List {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .children((0..3).flat_map(|_| {
                    std::iter::once(div().h(px(36.)).px(px(16.)).flex().items_center().bg(FILL_1).child(line(76., 10.))).chain((0..3).map(|_| {
                        div()
                            .h(px(38.))
                            .px(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .border_b_1()
                            .border_color(HAIRLINE)
                            .child(line(13., 13.))
                            .child(line(42., 9.))
                            .child(line(256., 11.))
                            .child(line(66., 11.))
                    }))
                }))
                .into_any_element();
        }
        let columns = [(Col::Todo, 3), (Col::Queued, 2), (Col::Working, 4), (Col::NeedsYou, 2), (Col::Done, 3)];
        div()
            .id("board-loading")
            .flex_1()
            .min_h_0()
            .overflow_x_scroll()
            .px(px(16.))
            .pt(px(2.))
            .pb(px(16.))
            .flex()
            .gap(px(10.))
            .children(columns.into_iter().map(|(col, count)| {
                let header = div()
                    .h(px(40.))
                    .pl(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(status_glyph(col, Status::None))
                    .child(i18n::t(col.name()))
                    .child(line(16., 10.));
                let cards = (0..count).map(|_| {
                    div()
                        .h(px(82.))
                        .px(px(12.))
                        .py(px(9.))
                        .rounded(px(12.))
                        .bg(FILL_3)
                        .flex()
                        .flex_col()
                        .gap(px(7.))
                        .child(line(48., 9.))
                        .child(line(224., 11.))
                        .child(line(153., 11.))
                        .child(line(102., 9.))
                });
                div()
                    .w(px(292.))
                    .flex_none()
                    .rounded(px(14.))
                    .bg(FILL_1)
                    .child(header)
                    .child(div().px(px(8.)).pt(px(2.)).flex().flex_col().gap(px(6.)).children(cards))
            }))
            .into_any_element()
    }
}
