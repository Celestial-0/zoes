use super::card::tick;
use super::folders::folder_glyph;
use super::library::{self, Sort};
use super::{Design, DesignEvent, Dialog, Menu};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// Ten projects; a longer list scrolls inside the picker.
const FILTER_MAX_H: f32 = 10. * 28.;

/// Six folders and half of the next, which says the list scrolls; the menu still fits on one side of its button in the smallest window.
const MOVE_MAX_H: f32 = 6.5 * 32.;

/// Which side of its button a menu opens on, when there is room there.
#[derive(Clone, Copy)]
pub(super) enum Side {
    Above,
    Below,
}

/// `menu` hung clear of the right end of its `relative` parent, a button `height` px tall; it opens on the other side when `side` has no room.
pub(super) fn hung(side: Side, height: f32, menu: impl IntoElement) -> Div {
    let (corner, anchor, gap) = match side {
        Side::Above => (Anchor::TopRight, Anchor::BottomRight, -6.),
        Side::Below => (Anchor::BottomRight, Anchor::TopRight, 6.),
    };
    let button = Bounds::new(Point::default(), size(px(0.), px(height)));
    let menu = anchored()
        .position_mode(AnchoredPositionMode::Local)
        .attach(button, corner)
        .anchor(anchor)
        .offset(point(px(0.), px(gap)))
        .snap_to_window_with_margin(px(8.))
        .child(menu);
    div().absolute().top_0().right_0().child(deferred(menu).with_priority(1))
}

fn pop(id: &'static str) -> Stateful<Div> {
    ui::pop(div().id(id)).w(px(240.)).p(px(5.)).flex().flex_col().occlude()
}

fn menu_head(label: impl Into<SharedString>) -> Div {
    div().h(px(26.)).px(px(8.)).flex().flex_none().items_center().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT_3).child(label.into())
}

impl Design {
    /// Every project a design belongs to, by name: the registry's, and any a design still names.
    fn project_choices(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self.names.iter().map(|(id, name)| (id.clone(), name.clone())).collect();
        out.sort_by_cached_key(|(id, name)| (name.to_lowercase(), id.clone()));
        out
    }

    /// The project picker: checked rows that stay open for the next pick, and Clear.
    pub(super) fn filter_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = self
            .project_choices()
            .into_iter()
            .enumerate()
            .map(|(i, (id, name))| {
                let on = self.filters.projects.contains(&id);
                let count = self.counts.get(&id).copied().unwrap_or(0);
                div()
                    .id(("design-filter-project", i))
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(TEXT)
                    .hover(|s| s.bg(FILL_2))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .children((count > 0).then(|| div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(count.to_string())))
                    .child(tick(on, 13.).when(!on, |d| d.border_1().border_color(TEXT_4)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_project(&id, cx)))
            })
            .collect();
        let head = menu_head("Project").justify_between().child(
            div()
                .id("design-filter-clear")
                .cursor_pointer()
                .font_weight(FontWeight::NORMAL)
                .hover(|s| s.text_color(TEXT))
                .child("Clear")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_projects(cx))),
        );
        let body = if rows.is_empty() {
            div().h(px(30.)).px(px(8.)).flex().items_center().text_size(px(12.5)).text_color(TEXT_3).child("No projects").into_any_element()
        } else {
            div().id("design-filter-projects").max_h(px(FILTER_MAX_H)).overflow_y_scroll().flex().flex_col().children(rows).into_any_element()
        };
        pop("design-filter-menu").on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx))).child(head).child(body)
    }

    pub(super) fn sort_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = Sort::ALL
            .into_iter()
            .map(|sort| {
                ui::menu_pick(("design-sort", sort as usize), div(), sort.label(), self.filters.sort == sort).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        this.menu = None;
                        this.set_sort(sort);
                        cx.notify();
                    },
                ))
            })
            .collect();
        ui::dropdown_right(
            30.,
            pop("design-sort-menu").w(px(200.)).on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx))).children(rows),
        )
    }

    /// Where `ids` can go: each folder but the one they are all in, Unfiled when one is in a folder, and a new folder.
    pub(super) fn move_menu(&self, ids: &[String], cx: &mut Context<Self>) -> impl IntoElement {
        let moving: Vec<&agents::design::Design> = ids.iter().filter_map(|id| self.record(id)).collect();
        let targets = library::move_targets(&moving, &self.folders);
        let send = |folder: Option<String>, ids: Vec<String>| {
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.menu = None;
                cx.emit(DesignEvent::Move { designs: ids.clone(), folder: folder.clone() });
                cx.notify();
            })
        };
        let mut rows: Vec<AnyElement> = targets
            .folders
            .iter()
            .enumerate()
            .map(|(i, f)| {
                ui::menu_pick(("design-move-to", i), folder_glyph(Some(&f.id), 15.), &f.name, false)
                    .on_click(send(Some(f.id.clone()), ids.to_vec()))
                    .into_any_element()
            })
            .collect();
        if targets.unfiled {
            rows.push(
                ui::menu_pick("design-move-unfiled", folder_glyph(None, 15.), agents::design::UNFILED, false)
                    .on_click(send(None, ids.to_vec()))
                    .into_any_element(),
            );
        }
        let new = ids.to_vec();
        let create = ui::menu_row("design-move-new", "folder-plus", "New folder…", None)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_dialog(Dialog::New { designs: new.clone() }, window, cx)));
        let head = menu_head(if ids.len() == 1 { "Move to".to_string() } else { format!("Move {} designs to", ids.len()) });
        pop("design-move-menu")
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx)))
            .child(head)
            .child(div().id("design-move-folders").max_h(px(MOVE_MAX_H)).overflow_y_scroll().flex().flex_col().children(rows))
            .child(ui::menu_divider())
            .child(create)
    }

    pub(super) fn folder_menu(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let (rename, delete) = (id.to_string(), id.to_string());
        let rows = [
            ui::menu_row("design-folder-rename", "pencil", "Rename", None)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_dialog(Dialog::Rename { id: rename.clone() }, window, cx)))
                .into_any_element(),
            ui::menu_divider().into_any_element(),
            ui::danger_row("design-folder-delete", "trash", "Delete")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_dialog(Dialog::Delete { id: delete.clone() }, window, cx)))
                .into_any_element(),
        ];
        pop("design-folder-menu").w(px(180.)).on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx))).children(rows)
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// Makes `button` open `menu`, and shut it on a second press.
    pub(super) fn menu_trigger(&self, button: Stateful<Div>, menu: Menu, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.menu.as_ref() == Some(&menu);
        ui::popover_trigger(
            button,
            open,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.menu = Some(menu.clone());
                cx.notify();
            }),
        )
    }
}
