use super::library::{self, Sort};
use super::{Design, DesignEvent, Dialog, Menu};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

fn pop(id: &'static str) -> Stateful<Div> {
    ui::pop(div().id(id)).w(px(240.)).p(px(5.)).flex().flex_col().occlude()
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
                    .h(px(30.))
                    .px(px(8.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(9.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(TEXT)
                    .hover(|s| s.bg(FILL_2))
                    .child(ui::checkbox(on))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_4).child(count.to_string()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_project(&id, cx)))
            })
            .collect();
        let head = div().h(px(26.)).px(px(8.)).flex().items_center().justify_between().text_size(px(11.5)).text_color(TEXT_3).child("Projects").when(
            !self.filters.projects.is_empty(),
            |d| {
                d.child(
                    div()
                        .id("design-filter-clear")
                        .cursor_pointer()
                        .text_color(TEXT_2)
                        .hover(|s| s.text_color(TEXT))
                        .child("Clear")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_projects(cx))),
                )
            },
        );
        let body = if rows.is_empty() {
            div().h(px(30.)).px(px(8.)).flex().items_center().text_size(px(12.5)).text_color(TEXT_3).child("No projects").into_any_element()
        } else {
            div().flex().flex_col().children(rows).into_any_element()
        };
        pop("design-filter-menu").on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx))).child(head).child(body)
    }

    pub(super) fn sort_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = [(Sort::Recent, "Recent activity"), (Sort::Name, "Name"), (Sort::Project, "Project")]
            .into_iter()
            .map(|(sort, label)| {
                ui::menu_pick(("design-sort", sort as usize), div(), label, self.filters.sort == sort).on_click(cx.listener(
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
    fn move_menu(&self, ids: &[String], at: Point<Pixels>, cx: &mut Context<Self>) -> impl IntoElement {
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
            .map(|(i, f)| ui::menu_row(("design-move-to", i), "folder", &f.name, None).on_click(send(Some(f.id.clone()), ids.to_vec())).into_any_element())
            .collect();
        if targets.unfiled {
            rows.push(ui::menu_row("design-move-unfiled", "archive", agents::design::UNFILED, None).on_click(send(None, ids.to_vec())).into_any_element());
        }
        let new = ids.to_vec();
        rows.push(
            ui::menu_row("design-move-new", "folder-plus", "New folder…", None)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_dialog(Dialog::New { designs: new.clone() }, window, cx)))
                .into_any_element(),
        );
        let head = div().h(px(26.)).px(px(8.)).flex().items_center().text_size(px(11.5)).text_color(TEXT_3).child(if ids.len() == 1 {
            "Move to".to_string()
        } else {
            format!("Move {} designs to", ids.len())
        });
        floating(at, pop("design-move-menu").on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx))).child(head).children(rows))
    }

    fn folder_menu(&self, id: &str, at: Point<Pixels>, cx: &mut Context<Self>) -> impl IntoElement {
        let (rename, delete) = (id.to_string(), id.to_string());
        let rows = [
            ui::menu_row("design-folder-rename", "pencil", "Rename", None)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_dialog(Dialog::Rename { id: rename.clone() }, window, cx)))
                .into_any_element(),
            div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(SEPARATOR).into_any_element(),
            ui::danger_row("design-folder-delete", "trash", "Delete")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_dialog(Dialog::Delete { id: delete.clone() }, window, cx)))
                .into_any_element(),
        ];
        floating(at, pop("design-folder-menu").w(px(180.)).on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_menu(cx))).children(rows))
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// The menu opened at a point: the filter and sort menus hang from their triggers instead.
    pub(super) fn floating_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.menu.clone()? {
            Menu::Move { ids, at } => Some(self.move_menu(&ids, at, cx).into_any_element()),
            Menu::Folder { id, at } => Some(self.folder_menu(&id, at, cx).into_any_element()),
            Menu::Filter | Menu::Sort => None,
        }
    }
}

/// `menu` over the page with its corner at `at`, kept inside the window.
fn floating(at: Point<Pixels>, menu: impl IntoElement) -> AnyElement {
    deferred(anchored().position(at).anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(2).into_any_element()
}
