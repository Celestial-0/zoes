use super::groups::{DisplayChoice, Grouping};
use super::logic::{Order, Props};
use super::{Board, BoardEvent, Layout, Message};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

type PropField = fn(&mut Props) -> &mut bool;

const PROPS: [(&str, PropField); 7] = [
    ("ID", |p| &mut p.id),
    ("Priority", |p| &mut p.priority),
    ("Labels", |p| &mut p.labels),
    ("Project", |p| &mut p.project),
    ("Agent", |p| &mut p.agent),
    ("Updated", |p| &mut p.updated),
    ("Branch", |p| &mut p.branch),
];

const ORDERS: [(Order, &str); 4] = [(Order::Activity, "Updated"), (Order::Created, "Created"), (Order::Priority, "Priority"), (Order::Name, "Name")];
const MAX_BOARD_LIMIT: usize = 12;

fn setting_row(label: impl IntoElement) -> Div {
    div().min_h(px(38.)).flex().items_center().justify_between().gap(px(10.)).text_size(px(13.)).text_color(TEXT_BODY).child(label)
}

impl Board {
    pub(super) fn set_order(&mut self, order: Order, cx: &mut Context<Self>) {
        self.order = order;
        self.groups.close_choices();
        cx.emit(BoardEvent::Changed);
        cx.notify();
    }

    fn display_selector(&self, choice: DisplayChoice, selected: &str, rows: impl IntoIterator<Item = Stateful<Div>>, cx: &mut Context<Self>) -> Div {
        let open = self.groups.choice == Some(choice);
        let control = div()
            .id(("board-display-select", choice as usize))
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(14.))
            .bg(FILL_3)
            .text_color(TEXT)
            .cursor_pointer()
            .child(selected.to_string())
            .child(icon("chevron-down", 10., TEXT_2))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.groups.choice = (!open).then_some(choice);
                cx.notify();
            }));
        div()
            .relative()
            .child(control)
            .children(open.then(|| ui::dropdown_right(29., ui::pop(div()).w(px(128.)).p(px(4.)).flex().flex_col().occlude().children(rows))))
    }

    pub(super) fn display_menu(&self, cx: &mut Context<Self>) -> Div {
        let layouts = [(Layout::List, "list", "List"), (Layout::Board, "blocks", "Board")]
            .into_iter()
            .enumerate()
            .map(|(i, (layout, glyph, label))| {
                let on = self.layout == layout;
                div()
                    .id(("board-layout", i))
                    .flex_1()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .rounded(px(14.))
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if on { TEXT } else { TEXT_2 })
                    .when(on, |d| d.bg(SURFACE_SOLID).shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)]))
                    .child(icon(glyph, 13., if on { TEXT } else { TEXT_2 }))
                    .child(i18n::t(label))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.layout = layout;
                        this.groups.close_choices();
                        cx.emit(BoardEvent::Layout(layout));
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        let grouping = Grouping::ALL
            .into_iter()
            .enumerate()
            .map(|(i, by)| {
                ui::menu_pick(("board-display-group", i), div(), by.name(), self.groups.by == by)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_grouping(by, cx)))
            })
            .collect::<Vec<_>>();
        let orders = ORDERS
            .into_iter()
            .enumerate()
            .map(|(i, (order, label))| {
                ui::menu_pick(("board-order", i), div(), i18n::t(label), self.order == order)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_order(order, cx)))
            })
            .collect::<Vec<_>>();
        let order_name = i18n::t(ORDERS.iter().find_map(|(order, label)| (*order == self.order).then_some(*label)).unwrap_or("Updated"));
        let props = PROPS
            .into_iter()
            .enumerate()
            .map(|(i, (label, pick))| {
                let mut current = self.props;
                let on = *pick(&mut current);
                div()
                    .id(("board-prop", i))
                    .h(px(24.))
                    .px(px(10.))
                    .rounded(px(12.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(if on { TEXT } else { TEXT_3 })
                    .when(on, |d| d.bg(FILL_4))
                    .when(!on, |d| d.shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)]))
                    .hover(|d| d.bg(FILL_4))
                    .child(i18n::t(label))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let flag = pick(&mut this.props);
                        *flag = !*flag;
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        let limit = self.tickets.limit;
        let step = |id: &'static str, glyph: &'static str, next, enabled| {
            ui::icon_button_sized(id, glyph, 28., TEXT_2)
                .when(enabled, |d| d.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Send(Message::Limit(next))))))
                .when(!enabled, |d| d.opacity(0.35).cursor_default())
        };
        let stepper = div()
            .h(px(28.))
            .flex()
            .items_center()
            .rounded(px(14.))
            .bg(FILL_3)
            .text_color(TEXT)
            .child(step("board-limit-less", "minus", limit.saturating_sub(1), limit > 1))
            .child(div().min_w(px(20.)).font_family(MONO).text_center().child(limit.to_string()))
            .child(step("board-limit-more", "plus", limit + 1, limit < MAX_BOARD_LIMIT));
        let closed = div().id("board-show-closed").cursor_pointer().child(ui::toggle("board-show-closed-switch", self.show_closed)).on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                this.show_closed = !this.show_closed;
                cx.emit(BoardEvent::Changed);
                cx.notify();
            },
        ));
        let workload = div()
            .flex()
            .flex_col()
            .child(i18n::t("Work on at once"))
            .child(div().text_size(px(11.5)).text_color(TEXT_3).child(i18n::tf("{} of {} working now", &[&self.busy.to_string(), &limit.to_string()])));
        let body = div()
            .p(px(7.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().gap(px(2.)).p(px(2.)).rounded(px(16.)).bg(FILL_2).children(layouts))
            .child(setting_row(i18n::t("Grouping")).child(self.display_selector(DisplayChoice::Grouping, self.groups.by.name(), grouping, cx)))
            .child(setting_row(i18n::t("Ordering")).child(self.display_selector(DisplayChoice::Ordering, order_name, orders, cx)))
            .child(setting_row(i18n::t("Show closed tickets")).child(closed))
            .child(setting_row(workload).child(stepper))
            .child(
                div()
                    .mt(px(8.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(HAIRLINE)
                    .text_size(px(11.5))
                    .text_color(TEXT_3)
                    .child(i18n::t(if self.layout == Layout::Board { "Card properties" } else { "Row properties" }))
                    .child(div().mt(px(4.)).flex().flex_wrap().gap(px(5.)).children(props)),
            );
        ui::dropdown_right(30., ui::menu_in("board-display-in", self.popup("board-display-menu", 320., cx).child(body)))
    }
}
