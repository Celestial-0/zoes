use super::card::{MORE_H, edge};
use super::library::{NARROW, Scope, Tile};
use super::menus::{Side, hung};
use super::{Design, DesignEvent, DragDesigns, Menu};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

const TILE_H: f32 = 62.;
const TILE_GAP: f32 = 10.;
/// Between a tile's folder and its name; the ellipsis takes it back so the counts keep the room.
const GLYPH_GAP: f32 = 9.;
/// Two rows of tiles; a long list of folders scrolls inside this rather than pushing the designs away.
const MAX_STRIP_H: f32 = 2. * TILE_H + TILE_GAP;
/// How far a tile's drop highlight reaches past it, kept clear of the strip's clip.
const DROP_RING: f32 = 2.;

/// The folders' own colours, given out by id.
const TINTS: [u32; 4] = [0x53b79c, 0x4fa5e5, 0xe69b53, 0x9685f7];
const UNFILED_TINT: u32 = 0x727279;

/// The colour of the folder `id`, the same whatever other folders there are; Unfiled, which has no id, is grey.
fn tint(id: Option<&str>) -> u32 {
    let hash = |id: &str| id.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    id.map_or(UNFILED_TINT, |id| TINTS[hash(id) as usize % TINTS.len()])
}

/// A filled folder `width` px wide in the colour of the folder `id`, or Unfiled's grey.
pub(super) fn folder_glyph(id: Option<&str>, width: f32) -> Div {
    let u = width / 27.;
    let fill = rgb(tint(id));
    let lit = |alpha: f32| hsla(0., 0., 1., alpha);
    let body = div().absolute().top(px(4. * u)).left_0().w_full().h(px(19. * u)).rounded(px(4. * u)).bg(fill);
    let tab = div().absolute().top_0().left_0().w(relative(0.46)).h(px(7. * u)).rounded_t(px(3. * u)).bg(fill);
    let front = div()
        .absolute()
        .top(px(7. * u))
        .left_0()
        .w_full()
        .h(px(16. * u))
        .rounded(px(3.5 * u))
        .bg(linear_gradient(180., linear_color_stop(lit(0.26), 0.), linear_color_stop(lit(0.03), 1.)))
        .shadow(vec![BoxShadow { inset: true, ..ui::shadow(lit(0.33), 1., 0.) }]);
    let fold = div().absolute().top(px(6. * u)).left_0().w_full().h(px(1.)).bg(hsla(0., 0., 0., 0.15));
    div().relative().flex_none().w(px(width)).h(px(23. * u)).child(tab).child(body).child(fold).child(front)
}

/// The narrowest tile whose counts have room for both designs and projects.
const BOTH_COUNTS: f32 = 190.;

fn design_count(tile: &Tile) -> String {
    if tile.designs == 1 { "1 design".to_string() } else { format!("{} designs", tile.designs) }
}

fn count_line(tile: &Tile) -> String {
    let designs = design_count(tile);
    match tile.projects {
        0 => designs,
        1 => format!("{designs} · 1 project"),
        n => format!("{designs} · {n} projects"),
    }
}

impl Design {
    pub(super) fn folder_strip(&self, cx: &mut Context<Self>) -> Div {
        let open = self.folders_open;
        let head = div()
            .h(px(28.))
            .mb(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .id("design-folders-fold")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(TEXT)
                    .child(icon(if open { "chevron-down" } else { "chevron-right" }, 13., TEXT_2))
                    .child("Folders")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.folders_open = !this.folders_open;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .children(self.notice.clone().map(|n| div().min_w_0().truncate().text_size(px(12.)).text_color(TEXT_3).child(n)));
        let g = self.dims();
        let tiles: Vec<_> = self.view.tiles.iter().enumerate().map(|(i, t)| self.folder_tile(i, t, g.cell, cx)).collect();
        div().flex_none().px(px(g.inset)).pt(px(18.)).child(head).when(open, |d| {
            d.child(
                div()
                    .id("design-folder-tiles")
                    .m(px(-DROP_RING))
                    .p(px(DROP_RING))
                    .max_h(px(MAX_STRIP_H + 2. * DROP_RING))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(g.gap))
                    .gap_y(px(TILE_GAP))
                    .children(tiles),
            )
        })
    }

    fn folder_tile(&self, i: usize, tile: &Tile, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let scope = tile.folder.clone().map_or(Scope::Unfiled, Scope::Folder);
        let active = self.filters.scope == scope;
        let drop_here = tile.folder.clone();
        let narrow = self.width <= NARROW;
        let (pad, gap, glyph, small) = if narrow { (8., 7., 24., 10.5) } else { (10., GLYPH_GAP, 27., 11.5) };
        let more = tile.folder.clone().filter(|_| tile.manageable).map(|id| {
            let menu = Menu::Folder(id);
            let open = self.menu.as_ref() == Some(&menu);
            let button = ui::glyph_frame(("design-folder-more", i), 23., MORE_H, 7.)
                .when(open, |d| d.bg(FILL_3))
                .child(icon("more", 14., TEXT_2))
                .tooltip(|window, cx| Tooltip::new("Folder actions").build(window, cx));
            div()
                .relative()
                .flex_none()
                .ml(px(-gap))
                .child(self.menu_trigger(button, menu, cx))
                .children(open.then(|| hung(Side::Below, MORE_H, self.folder_menu(tile.folder.as_deref().unwrap_or_default(), cx))))
        });
        let line = count_line(tile);
        let tip = format!("{} · {line}", tile.name);
        let line = if width < BOTH_COUNTS { design_count(tile) } else { line };
        let action = Hsla::from(INDIGO);
        div()
            .id(("design-folder", i))
            .w(px(width))
            .h(px(TILE_H))
            .pl(px(pad))
            .pr(px(5.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(gap))
            .rounded(px(10.))
            .cursor_pointer()
            .border_1()
            .border_color(if active { action } else { edge().into() })
            .bg(if active { action.opacity(0.13) } else { FILL_1.into() })
            .when(!active, |d| d.hover(|s| s.bg(FILL_2)))
            .child(folder_glyph(tile.folder.as_deref(), glyph))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().truncate().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(tile.name.clone()))
                    .child(div().truncate().text_size(px(small)).line_height(px(16.)).text_color(TEXT_3).child(line)),
            )
            .children(more)
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_scope(scope.clone(), cx)))
            .drag_over::<DragDesigns>(move |s, _, _, _| s.border_color(action).shadow(vec![ui::ring(action.opacity(0.27), DROP_RING)]))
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

#[cfg(test)]
mod tests {
    use super::{TINTS, UNFILED_TINT, tint};
    use std::collections::HashSet;

    #[test]
    fn a_folder_takes_its_colour_from_its_id_every_colour_is_given_out_and_unfiled_is_grey() {
        let id = |n: usize| format!("0194b3a0-0000-7000-8000-{n:012x}");
        assert_eq!(tint(Some(&id(1))), 0x4fa5e5);
        let given: HashSet<u32> = (0..40).map(|n| tint(Some(&id(n)))).collect();
        assert_eq!(given, HashSet::from(TINTS));
        assert_eq!(tint(None), UNFILED_TINT);
    }
}
