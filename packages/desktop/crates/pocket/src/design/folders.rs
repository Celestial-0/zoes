use super::library::{self, Scope, Tile};
use super::{Design, DesignEvent, DragDesigns, Menu};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

const TILE_H: f32 = 60.;
/// Two rows of tiles; a long list of folders scrolls inside this rather than pushing the designs away.
const MAX_STRIP_H: f32 = 2. * TILE_H + 10.;

fn count_line(tile: &Tile) -> String {
    let designs = if tile.designs == 1 { "1 design".to_string() } else { format!("{} designs", tile.designs) };
    match tile.projects {
        0 => designs,
        1 => format!("{designs} · 1 project"),
        n => format!("{designs} · {n} projects"),
    }
}

impl Design {
    /// The Folders row: a fold, what the last action said, and one tile per folder with Unfiled last.
    pub(super) fn folder_strip(&self, cx: &mut Context<Self>) -> Div {
        let open = self.folders_open;
        let head = div()
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .id("design-folders-fold")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(TEXT_2)
                    .hover(|s| s.text_color(TEXT))
                    .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., TEXT_3))
                    .child("Folders")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.folders_open = !this.folders_open;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .children(self.notice.clone().map(|n| div().min_w_0().truncate().text_size(px(12.)).text_color(TEXT_3).child(n)));
        let g = library::grid(self.width);
        let tiles: Vec<_> = self.view.tiles.iter().enumerate().map(|(i, t)| self.folder_tile(i, t, g.cell, cx)).collect();
        div().flex_none().px(px(g.inset)).pt(px(8.)).child(head).when(open, |d| {
            d.child(
                div()
                    .id("design-folder-tiles")
                    .max_h(px(MAX_STRIP_H))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(g.gap))
                    .gap_y(px(10.))
                    .pb(px(2.))
                    .children(tiles),
            )
        })
    }

    fn folder_tile(&self, i: usize, tile: &Tile, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let scope = tile.folder.clone().map_or(Scope::Unfiled, Scope::Folder);
        let active = self.filters.scope == scope;
        let target = tile.folder.clone();
        let (pick, drop_here) = (scope.clone(), target);
        let more = tile.folder.clone().filter(|_| tile.manageable).map(|id| {
            ui::icon_button_sized(("design-folder-more", i), "more", 22., TEXT_3)
                .tooltip(|window, cx| Tooltip::new("Folder actions").build(window, cx))
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.menu = Some(Menu::Folder { id: id.clone(), at: e.position() });
                    cx.notify();
                }))
        });
        let name = tile.name.clone();
        div()
            .id(("design-folder", i))
            .w(px(width))
            .h(px(TILE_H))
            .px(px(10.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .rounded(px(10.))
            .cursor_pointer()
            .border_1()
            .border_color(if active { ACCENT_RING } else { SEPARATOR })
            .bg(if active { ACCENT_TINT } else { FILL_1 })
            .hover(|s| s.bg(FILL_2))
            .child(div().size(px(30.)).flex().flex_none().items_center().justify_center().rounded(px(8.)).bg(FILL_3).child(icon(
                if tile.manageable { "folder" } else { "archive" },
                16.,
                if tile.manageable { ACCENT } else { TEXT_3 },
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(name.clone()))
                    .child(div().truncate().text_size(px(11.)).text_color(TEXT_3).child(count_line(tile))),
            )
            .children(more)
            .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_scope(pick.clone(), cx)))
            .drag_over::<DragDesigns>(move |s, _, _, _| s.border_color(ACCENT_RING).bg(FILL_3))
            .on_drop(cx.listener(move |this, d: &DragDesigns, _, cx| {
                if !this.moves_anything(&d.ids, drop_here.as_deref()) {
                    return cx.notify();
                }
                cx.emit(DesignEvent::Move { designs: d.ids.clone(), folder: drop_here.clone() });
                cx.notify();
            }))
    }

    /// Whether moving `ids` to `folder` would change a design, as a drop onto the folder they are in does not.
    pub(super) fn moves_anything(&self, ids: &[String], folder: Option<&str>) -> bool {
        let moving: Vec<&agents::design::Design> = ids.iter().filter_map(|id| self.record(id)).collect();
        !moving.is_empty() && !super::library::moving_is_noop(&moving, folder)
    }
}
