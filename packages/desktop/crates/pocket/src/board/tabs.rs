use super::logic::{Filters, Tab, needs_only, toggle_needs};
use super::views::ViewEdit;
use super::{Board, BoardEvent, Menu};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

fn tab_chip(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(24.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .rounded(px(12.))
        .cursor_pointer()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .text_color(if on { TEXT } else { TEXT_2 })
        .when(on, |d| d.bg(FILL_3).border_1().border_color(SEPARATOR))
        .when(!on, |d| d.hover(|s| s.bg(FILL_2).text_color(TEXT)))
}

impl Board {
    pub(super) fn board_tabs(&self, cx: &mut Context<Self>) -> Div {
        let view_on = self.active_view().or(self.side.view_on);
        let tabs: Vec<_> = Tab::ALL
            .into_iter()
            .enumerate()
            .map(|(i, tab)| {
                tab_chip(("board-tab", i), self.tab == tab && view_on.is_none())
                    .child(tab.name())
                    .child(div().font_weight(FontWeight::NORMAL).text_size(px(12.)).text_color(TEXT_3).child(self.counts[i].to_string()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if view_on.is_some() {
                            this.filters = Filters { query: std::mem::take(&mut this.filters.query), ..Default::default() };
                            this.clear_active_view();
                        }
                        this.tab = tab;
                        cx.emit(BoardEvent::Changed);
                        cx.notify();
                    }))
            })
            .collect();
        let views: Vec<_> = self
            .side
            .views
            .iter()
            .enumerate()
            .map(|(i, name)| {
                if matches!(self.menu, Some(Menu::ViewEditor { edit: ViewEdit::Rename(index), .. }) if i == index) {
                    return div()
                        .id(("board-view-rename-field", i))
                        .w(px(150.))
                        .h(px(24.))
                        .flex_none()
                        .px(px(11.))
                        .rounded(px(12.))
                        .text_size(px(12.))
                        .border_1()
                        .border_color(ACCENT_RING)
                        .bg(SURFACE)
                        .child(Input::new(&self.view_editor.name).aria_label("View name").appearance(false).p_0())
                        .on_mouse_down_out(cx.listener(move |this, _: &MouseDownEvent, _, cx| this.finish_view_rename(i, cx)));
                }
                let on = view_on == Some(i);
                let actions = {
                    ui::icon_button_sized(("board-view-actions", i), "more", 16., TEXT_3).on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        let open = matches!(this.menu, Some(Menu::ViewActions { index, .. }) if index == i);
                        cx.emit(if open { BoardEvent::CloseMenus } else { BoardEvent::OpenMenu(Menu::ViewActions { index: i, at: event.position() }) });
                    }))
                }
                .when(!on, |d| d.w(px(0.)).opacity(0.).group_hover("board-view-tab", |style| style.w(px(16.)).opacity(1.)));
                tab_chip(("board-view", i), on)
                    .group("board-view-tab")
                    .child(div().max_w(px(160.)).truncate().child(name.clone()))
                    .children(
                        self.view_editor
                            .counts
                            .get(i)
                            .map(|count| div().font_weight(FontWeight::NORMAL).text_size(px(12.)).text_color(TEXT_3).child(count.to_string())),
                    )
                    .children((on && self.side.can_save_view).then(|| div().size(px(6.)).rounded_full().bg(TEXT_2)))
                    .child(actions)
                    .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                        cx.emit(if event.click_count() > 1 {
                            BoardEvent::OpenViewEditor { edit: ViewEdit::Rename(i), at: event.position() }
                        } else {
                            BoardEvent::ApplyView(i)
                        });
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                            cx.emit(BoardEvent::OpenMenu(Menu::ViewActions { index: i, at: event.position }));
                        }),
                    )
            })
            .collect();
        let row = div().id("board-tab-row").flex_1().min_w_0().overflow_x_scroll().flex().items_center().gap(px(4.)).children(tabs).children(views);
        div().h(px(36.)).flex_none().px(px(16.)).flex().items_center().gap(px(8.)).child(row).children(self.needs_pill(cx))
    }

    /// How many tickets wait on you; pressing it shows only those.
    fn needs_pill(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let asking = self.asking;
        let on = needs_only(&self.filters.status);
        (asking > 0 || on).then(|| {
            div()
                .id("board-needs-pill")
                .h(px(24.))
                .pl(px(9.))
                .pr(px(12.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(7.))
                .rounded(px(12.))
                .cursor_pointer()
                .bg(TEXT)
                .text_color(ON_TEXT)
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .shadow(vec![ui::shadow(rgba(0x0000002e), 4., 12.)])
                .when(on, |d| d.border_2().border_color(ACCENT_RING))
                .child(icon("status-needs", 12., ON_TEXT))
                .child(i18n::tf(if asking == 1 { "{} needs you" } else { "{} need you" }, &[&asking.to_string()]))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    toggle_needs(&mut this.filters.status);
                    if needs_only(&this.filters.status) {
                        this.tab = Tab::All;
                    }
                    cx.emit(BoardEvent::Changed);
                    cx.notify();
                }))
        })
    }
}
