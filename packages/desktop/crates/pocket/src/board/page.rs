use super::Board;
use super::Layout;
use super::logic::{Body, body};
use crate::desktop::chrome::Overlay;
use crate::desktop::{Desktop, caption};
use crate::lightbox::Gallery as _;
use gpui_kit::base::{h_resizable, resizable_panel};
use gpui_kit::*;
use theme::*;

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if crate::util::language_changed(&mut self.placeholder_locale) {
            for (input, english) in [(&self.search, "Search tickets"), (&self.filter_search, "Add filter…")] {
                input.update(cx, |s, cx| s.set_placeholder(i18n::t(english), window, cx));
            }
        }
        let page = div().relative().flex_1().min_w_0().min_h_0().flex().flex_col().children(self.lightbox_view(window, cx));
        if let Some(launch) = self.launch_page(cx) {
            return page.child(launch);
        }
        if self.page.is_some() {
            return page.child(self.ticket_page(cx)).children(self.board_toast(cx)).children(self.card_menu(cx));
        }
        if self.preview.as_ref().is_some_and(|p| p.full) {
            return page.children(self.ticket_preview(cx)).children(self.board_toast(cx)).children(self.card_menu(cx));
        }
        let shown = body(self.layout == Layout::List, self.tickets.tickets.len(), self.rows.len(), self.hidden);
        let main = if !self.received {
            self.loading_board()
        } else {
            match shown {
                Body::Hero => self.board_hero(window, cx).into_any_element(),
                Body::Empty if self.filters.any() || !self.filters.query.is_empty() => self.filtered_out(cx).into_any_element(),
                Body::Empty => div()
                    .pt(px(56.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .child(div().size(px(40.)).rounded(px(20.)).bg(FILL_2).flex().items_center().justify_center().child(icon("blocks", 16., TEXT_2)))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(i18n::t("Nothing here")))
                    .child(div().text_size(px(13.)).text_color(TEXT_3).child(i18n::t(if self.tab == super::logic::Tab::Todo {
                        "To do is clear. Press N to add a ticket."
                    } else {
                        "No tickets in this tab."
                    })))
                    .into_any_element(),
                Body::Columns if self.groups.active() => self.board_group_columns(cx).into_any_element(),
                Body::Columns => {
                    let columns: Vec<_> = self.shown.clone().into_iter().map(|col| self.board_column(col, cx)).collect();
                    div()
                        .id("board-columns")
                        .flex_1()
                        .min_h_0()
                        .overflow_x_scroll()
                        .track_scroll(&self.columns_scroll)
                        .px(px(16.))
                        .pt(px(2.))
                        .pb(px(16.))
                        .flex()
                        .gap(px(10.))
                        .children(columns)
                        .children(self.hidden_columns(cx))
                        .into_any_element()
                }
                Body::List => self.board_list(cx).into_any_element(),
                Body::Filtered => self.filtered_out(cx).into_any_element(),
            }
        };
        let area = div().relative().flex_1().min_h_0().flex().flex_col().child(main).children(self.board_toast(cx)).children(self.bulk_bar(cx));
        page.child(self.board_tabs(cx))
            .children(self.active_filters(cx))
            .child(area)
            .children(self.card_menu(cx))
            .children(self.view_menu(cx))
            .children(self.group_menu(cx))
            .children(self.column_menu(cx))
    }
}

impl Board {
    pub(crate) fn bar(&self, cx: &mut Context<Self>) -> (Div, Div) {
        if let Some(preview) = self.preview.as_ref().filter(|p| p.full) {
            return self.preview_bar(preview, cx);
        }
        if self.page.is_some() { self.ticket_page_bar(cx) } else { self.board_bar(self.preview.is_some(), cx) }
    }
}

impl Desktop {
    pub(crate) fn board_page(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let side = self.board_side(cx);
        let launch_side = self.board_launch_side(cx);
        let (header, sheet, ticket, shortcuts) = self.board.update(cx, |b, cx| {
            b.set(side);
            b.set_launch_side(launch_side);
            let launch = b.launch.open();
            let header = (!launch).then(|| b.bar(cx));
            let ticket = (!launch && b.preview.as_ref().is_some_and(|p| !p.full)).then(|| b.ticket_preview(cx)).flatten();
            (header, b.board_composer_sheet(window, cx), ticket, b.shortcut_sheet(cx))
        });
        let bar = header.map(|(crumb, right)| self.detail_bar(crumb, right, cx).h(px(48.)).border_color(HAIRLINE));
        let board = div().flex_1().min_w_0().min_h_0().flex().flex_col().children(bar).child(self.board.clone());
        let content = if let Some(ticket) = ticket {
            h_resizable("board-ticket-split")
                .child(resizable_panel().size_range(px(280.)..Pixels::MAX).child(board))
                .child(
                    resizable_panel()
                        // About a third of the window, so the Board keeps most of it.
                        .size((window.viewport_size().width * 0.3).max(px(380.)))
                        .size_range(px(265.)..Pixels::MAX)
                        .child(div().size_full().relative().child(ticket).with_animation(
                            "board-ticket-in",
                            Animation::new(std::time::Duration::from_millis(220)).with_easing(ui::ease::css_ease()),
                            |d, t| d.left(px(32. * (1. - t))).opacity(t),
                        )),
                )
                .into_any_element()
        } else {
            board.into_any_element()
        };
        let palette = (self.overlay == Some(Overlay::Palette)).then(|| {
            div()
                .absolute()
                .inset_0()
                .child(ui::scrim("board-command-scrim").on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx))))
                .child(self.palette_view(cx))
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(CANVAS)
            .child(div().flex_1().min_h_0().min_w_0().flex().child(content))
            .children(sheet)
            .children(shortcuts)
            .children(palette)
            .children(caption::corner())
    }
}
