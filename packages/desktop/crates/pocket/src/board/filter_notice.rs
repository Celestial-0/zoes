use super::logic::{Col, FilterCat, Filters, Tab, on_page, shown};
use super::parts::bar_button;
use super::{Board, BoardEvent};
use gpui_kit::*;
use theme::*;
use ui::Variant;

fn recovery_row(label: impl IntoElement, action: Stateful<Div>) -> Div {
    div()
        .px(px(12.))
        .py(px(8.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .border_b_1()
        .border_color(HAIRLINE)
        .child(label)
        .child(div().flex_1())
        .child(action)
}

fn recovery_label(field: &str, value: impl IntoElement) -> Div {
    div()
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(px(12.))
        .bg(FILL_2)
        .text_size(px(12.))
        .child(div().px(px(8.)).font_weight(FontWeight::MEDIUM).child(field.to_string()))
        .child(div().h_full().px(px(8.)).flex().items_center().border_l_1().border_color(HAIRLINE).child(value))
}

impl Board {
    pub(super) fn filtered_out(&self, cx: &mut Context<Self>) -> Div {
        let count = |filters: &Filters| {
            let keep = filters.keeper();
            self.tickets.tickets.iter().filter(|ticket| on_page(shown(ticket), self.tab, self.show_closed) && keep(ticket)).count()
        };
        let fields: Vec<_> = FilterCat::ALL.into_iter().filter(|cat| self.filters.count(*cat) != 0).collect();
        let query = !self.filters.query.is_empty();
        let search = query.then(|| {
            let mut filters = self.filters.clone();
            filters.query.clear();
            let n = count(&filters);
            let clear = if n == 0 { i18n::t("Clear search").to_string() } else { i18n::tf("Clear search · shows {}", &[&n.to_string()]) };
            recovery_row(
                recovery_label(i18n::t("Search"), format!("“{}”", self.filters.query)),
                bar_button("board-filtered-search", Variant::Secondary, None, clear)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.set_search(false, window, cx))),
            )
        });
        let rules = fields.iter().copied().enumerate().map(|(i, cat)| {
            let mut filters = self.filters.clone();
            filters.clear(cat);
            let n = count(&filters);
            let remove = if n == 0 { i18n::t("Remove").to_string() } else { i18n::tf("Remove · shows {}", &[&n.to_string()]) };
            let operator = i18n::t(if self.filters.is_not(cat) { "is not" } else { "is" });
            let value = div().flex().items_center().gap(px(6.)).child(div().text_color(TEXT_2).child(operator)).child(self.filter_token_value(cat));
            recovery_row(
                recovery_label(i18n::t(cat.name()), value),
                bar_button(("board-remove-rule", i), Variant::Secondary, None, remove).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.filters.clear(cat);
                    cx.emit(BoardEvent::Filtered);
                    cx.notify();
                })),
            )
        });
        let matches_closed = (!self.show_closed && self.tab == Tab::All)
            .then(|| {
                let keep = self.filters.keeper();
                self.tickets.tickets.iter().filter(|ticket| shown(ticket) == Col::Closed && keep(ticket)).count()
            })
            .filter(|n| *n != 0);
        let closed = matches_closed.map(|n| {
            recovery_row(
                div().text_size(px(12.)).text_color(TEXT_3).child(if n == 1 {
                    i18n::t("1 closed ticket matches").to_string()
                } else {
                    i18n::tf("{} closed tickets match", &[&n.to_string()])
                }),
                bar_button("board-filtered-closed", Variant::Secondary, None, i18n::t("Show closed")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.show_closed = true;
                    cx.emit(BoardEvent::Changed);
                    cx.notify();
                })),
            )
        });
        let combined = fields.len() + usize::from(query) > 1;
        let clear = combined.then(|| {
            bar_button("board-filtered-clear", Variant::Ghost, None, i18n::t("Clear all"))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_filters(window, cx)))
        });
        div()
            .pt(px(56.))
            .px(px(16.))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .child(div().size(px(40.)).rounded(px(20.)).bg(FILL_2).flex().items_center().justify_center().child(icon("filter", 20., TEXT_2)))
            .child(div().mt(px(6.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(i18n::t("No tickets match")))
            .child(div().text_size(px(13.)).text_color(TEXT_3).child(i18n::t(if combined {
                "Together these hide everything. Remove one to see tickets again:"
            } else {
                "This is hiding everything:"
            })))
            .child(div().w_full().max_w(px(560.)).rounded(px(14.)).border_1().border_color(HAIRLINE).children(search).children(rules).children(closed))
            .children(clear)
    }
}
