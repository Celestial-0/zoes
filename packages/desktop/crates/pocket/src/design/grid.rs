use super::card::CAPTION_H;
use super::library::{Empty, Grid, Scope, grid};
use super::{Design, DesignEvent, Menu};
use crate::board::parts::bar_button;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;
use std::ops::Range;
use theme::*;

/// Room under the last row for the floating bulk bar.
const BAR_ROOM: f32 = 72.;
const ROW_GAP: f32 = 18.;

/// A button an empty library offers: its label, and what it does to the page.
type Offer = (&'static str, fn(&mut Design, &mut Window, &mut Context<Design>));

impl Design {
    pub(super) fn dims(&self) -> Grid {
        grid(self.width)
    }

    pub(super) fn inset(&self) -> f32 {
        self.dims().inset
    }

    /// What the designs below are: all of them, or a folder, how many, how they are ordered and the Select toggle.
    pub(super) fn results_header(&self, cx: &mut Context<Self>) -> Div {
        let total = self.view.cards.len();
        let folder = match &self.filters.scope {
            Scope::All => None,
            Scope::Unfiled => Some(agents::design::UNFILED.to_string()),
            Scope::Folder(id) => self.folder_name(id).map(str::to_string),
        };
        let count = if total == 1 { "1 design".to_string() } else { format!("{total} designs") };
        let all = div()
            .id("design-all")
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(if folder.is_some() { FontWeight::NORMAL } else { FontWeight::SEMIBOLD })
            .text_color(if folder.is_some() { TEXT_3 } else { TEXT })
            .hover(|s| s.text_color(TEXT))
            .child("All designs")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.filters.scope = Scope::All;
                this.rebuild();
                cx.notify();
            }));
        let sort_open = self.menu == Some(Menu::Sort);
        let sort = ui::popover_trigger(
            bar_button("design-sort", ui::Variant::Ghost, Some("arrow-down-wide-narrow"), self.sort_label()),
            sort_open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.menu = Some(Menu::Sort);
                cx.notify();
            }),
        );
        let select = bar_button(
            "design-select",
            if self.selecting { ui::Variant::Secondary } else { ui::Variant::Ghost },
            None,
            if self.selecting { "Done" } else { "Select" },
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.selecting = !this.selecting;
            if !this.selecting {
                this.picks.clear();
            }
            cx.notify();
        }));
        div()
            .flex_none()
            .h(px(36.))
            .px(px(self.inset()))
            .mt(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(all)
            .children(folder.map(|name| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_w_0()
                    .child(icon("chevron-right", 12., TEXT_4))
                    .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(name))
            }))
            .child(div().flex_none().text_size(px(12.)).text_color(TEXT_3).child(count))
            .child(div().flex_1())
            .child(div().relative().child(sort).children(sort_open.then(|| self.sort_menu(cx))))
            .child(select)
    }

    fn sort_label(&self) -> &'static str {
        match self.filters.sort {
            super::library::Sort::Recent => "Recent",
            super::library::Sort::Name => "Name",
            super::library::Sort::Project => "Project",
        }
    }

    /// The cards, a row of them to each line of a virtualized list so a library of thousands draws what is on screen.
    pub(super) fn design_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let g = self.dims();
        let rows = self.view.cards.len().div_ceil(g.columns);
        let row_h = g.preview_height + 8. + CAPTION_H + ROW_GAP;
        let list = uniform_list(
            "design-grid",
            rows,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                this.want_pictures(&range, g.columns, cx);
                range.map(|r| this.grid_row(r, &g, row_h, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full()
        .pt(px(8.))
        .pb(px(BAR_ROOM));
        div().id("design-cards").relative().flex_1().min_h_0().child(list).vertical_scrollbar(&self.scroll).into_any_element()
    }

    /// Notes which designs the rows on screen hold, so their pictures are made; the desktop is told only when that changed.
    fn want_pictures(&mut self, rows: &Range<usize>, columns: usize, cx: &mut Context<Self>) {
        let wanted: Vec<super::thumbs::Key> = self
            .view
            .cards
            .iter()
            .skip(rows.start * columns)
            .take(rows.len() * columns)
            .filter_map(|c| self.record(&c.id))
            .map(|r| super::thumbs::Key::new(&super::pane::host_of(r), &r.id, r.content_rev))
            .collect();
        if wanted != self.wanted {
            self.wanted = wanted;
            cx.emit(DesignEvent::Pictures);
        }
    }

    fn grid_row(&self, row: usize, g: &Grid, row_h: f32, cx: &mut Context<Self>) -> Div {
        let start = row * g.columns;
        let cards: Vec<_> = self.view.cards.iter().skip(start).take(g.columns).map(|c| self.design_card(c, g, cx)).collect();
        div().w_full().h(px(row_h)).px(px(g.inset)).flex().items_start().gap(px(g.gap)).children(cards)
    }

    /// The text and offer of a library that shows nothing.
    pub(super) fn nothing_to_show(&self, empty: Empty, cx: &mut Context<Self>) -> Div {
        let (title, line, action): (&str, &str, Option<Offer>) = match empty {
            Empty::Library => ("No designs yet", "Save a page from a chat to start your library.", None),
            Empty::Folder => {
                ("This folder is empty", "Drag designs here, or move them from a card.", Some(("Show all designs", |d, _, cx| d.pick_scope(Scope::All, cx))))
            }
            Empty::Query => {
                ("Nothing matches your search", "Try another word, or a project or folder name.", Some(("Clear search", |d, w, cx| d.clear_search(w, cx))))
            }
            Empty::Projects => ("No designs in these projects", "Here, or in this folder.", Some(("Clear project filter", |d, _, cx| d.clear_projects(cx)))),
            Empty::None => return div(),
        };
        let button = action.map(|(label, run)| {
            bar_button("design-empty-action", ui::Variant::Secondary, None, label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| run(this, window, cx)))
        });
        div()
            .flex_1()
            .pt(px(48.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .child(div().size(px(40.)).rounded(px(20.)).bg(FILL_2).flex().items_center().justify_center().child(icon("pencil", 16., TEXT_2)))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
            .child(div().text_size(px(13.)).text_color(TEXT_3).child(line.to_string()))
            .children(button.map(|b| div().mt(px(6.)).child(b)))
    }
}
