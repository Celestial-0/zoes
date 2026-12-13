use super::Activity;
use super::logic::{Entry, docks, row_fit};
use crate::desktop::Desktop;
use gpui_kit::*;
use std::time::Instant;
use theme::*;

impl Render for Activity {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = f32::from(self.list.viewport_bounds().size.width);
        let docked = self.previewed.is_some() && docks(width, self.docked);
        if docked != self.docked {
            // The list's width changes with it, and the rows read it next frame.
            window.request_animation_frame();
        }
        self.docked = docked;
        self.fit = row_fit(width);
        let rows = list(
            self.list.clone(),
            cx.processor(|this, ix, _, cx| match this.entries.get(ix).copied() {
                Some(Entry::Head(col)) => this.activity_head(col, cx),
                Some(Entry::Row(i)) => this.activity_row(i, cx),
                None => div().into_any_element(),
            }),
        )
        .size_full();
        // A click on the list closes the preview; rows and their buttons stop it.
        let body = div().id("activity-list").flex_1().min_w_0().h_full().child(rows).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.previewed = None;
            cx.notify();
        }));
        let flights = self.activity_flights(cx);
        let panel = self.activity_panel(cx).map(|p| {
            if docked {
                p
            } else {
                p.absolute().top_0().right_0().bottom_0().bg(POPOVER).shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(rgba(0x00000040), 12., 32.)])
            }
        });
        div().relative().flex_1().min_w_0().min_h_0().flex().child(body).children(panel).children(flights)
    }
}

impl Activity {
    /// Copies of the rows changing place, above the list's clipping, each where its move has it now.
    fn activity_flights(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = Instant::now();
        let flights = {
            let mut motion = self.motion.borrow_mut();
            motion.reduce = cx.reduce_motion();
            motion.frame(now);
            motion.flights(now)
        };
        flights
            .into_iter()
            .filter_map(|(id, at, width)| {
                let row = self
                    .activity_row_body(self.grouped.item(&id)?, self.side.extras.get(&id)?, cx)
                    .w(width)
                    .bg(POPOVER)
                    .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(rgba(0x00000066), 8., 24.)]);
                // Zero-sized, so `anchored` never pushes a copy that runs past the window's edge back inside it.
                let frames = div().size_0().on_children_prepainted(|_, window, _| window.request_animation_frame()).child(row.absolute().top_0().left_0());
                Some(deferred(anchored().position(at).child(frames)).with_priority(1).into_any_element())
            })
            .collect()
    }
}

impl Desktop {
    pub(crate) fn activity_page(&mut self, cx: &mut Context<Self>) -> Div {
        let side = self.activity_side(cx);
        self.activity.update(cx, |a, _| a.set(side));
        let filters = self.activity.update(cx, |a, cx| a.filters(cx));
        let summary = self.activity.read(cx).summary();
        let title = div()
            .ml(px(2.))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon("radar", 14., TEXT_2))
            .child(div().flex_none().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Activity"))
            .child(div().min_w_0().truncate().text_size(px(12.)).line_height(px(16.)).text_color(TEXT_2).child(summary));
        let bar = self.detail_bar(title, filters, cx).h(px(48.)).border_color(HAIRLINE);
        div().relative().flex_1().min_w_0().min_h_0().flex().flex_col().bg(CANVAS).child(bar).child(self.activity.clone())
    }
}
