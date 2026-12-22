use super::logic::{Field, PRIORITIES, Surface, priority_name};
use super::parts::priority_glyph;
use super::values::Picks;
use super::{Board, BoardEvent, Menu};
use crate::models::listed_agents;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;
use theme::*;

impl Board {
    pub(super) fn picks(&self, surface: Surface) -> &Picks {
        match surface {
            Surface::Composer => &self.composer.picks,
            Surface::Page => &self.form.picks,
        }
    }

    fn picks_mut(&mut self, surface: Surface) -> &mut Picks {
        match surface {
            Surface::Composer => &mut self.composer.picks,
            Surface::Page => &mut self.form.picks,
        }
    }

    fn field_face(&self, surface: Surface, field: Field) -> (AnyElement, String) {
        let p = self.picks(surface);
        match field {
            Field::Project => (icon("folder", 12., TEXT_2).into_any_element(), self.repo_name(&p.values.folder)),
            Field::Agent => (theme::provider_icon(&p.values.provider, 13., TEXT_2).into_any_element(), self.agent_name(&p.values.provider)),
            Field::Priority => (
                priority_glyph(p.values.priority).into_any_element(),
                if p.values.priority == 0 && surface == Surface::Composer {
                    i18n::t("Priority").to_string()
                } else {
                    priority_name(p.values.priority).to_string()
                },
            ),
            Field::Labels if surface == Surface::Page => (
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.))
                    .children(p.values.labels.iter().map(|label| self.label_tag(label)))
                    .child(
                        div()
                            .size(px(22.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(SEPARATOR)
                            .child(icon("plus", 12., TEXT_2)),
                    )
                    .into_any_element(),
                String::new(),
            ),
            Field::Labels => {
                (icon("tag", 12., TEXT_2).into_any_element(), if p.values.labels.is_empty() { i18n::t("Labels").into() } else { p.values.labels.join(", ") })
            }
            Field::Base => (icon("branch", 12., TEXT_3).into_any_element(), p.values.base_label(p.branches())),
        }
    }

    fn pick_project(&mut self, surface: Surface, project: String, cx: &mut Context<Self>) {
        self.picks_mut(surface).values.set_folder(project.clone());
        cx.emit(BoardEvent::CloseMenus);
        cx.emit(BoardEvent::LoadBranches { surface, folder: project });
        self.picked(surface, cx);
    }

    fn field_rows(&self, surface: Surface, field: Field, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.picks(surface);
        let pick = move |this: &mut Self, cx: &mut Context<Self>| {
            cx.emit(BoardEvent::CloseMenus);
            this.picked(surface, cx);
        };
        match field {
            Field::Project => self
                .side
                .pickable
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, folder)| {
                    let chosen = folder == p.values.folder;
                    ui::menu_pick(("ticket-project-row", i), self.repo_tile_for(&folder, 14.), &self.repo_name(&folder), chosen)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_project(surface, folder.clone(), cx)))
                        .into_any_element()
                })
                .collect(),
            Field::Agent => listed_agents(&self.side.offered, &[&p.values.provider])
                .into_iter()
                .enumerate()
                .map(|(i, id)| {
                    let id = id.to_string();
                    self.agent_row(
                        &id,
                        ui::menu_pick(("ticket-agent-row", i), theme::provider_icon(&id, 13., TEXT_2), &self.agent_name(&id), id == p.values.provider),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.picks_mut(surface).values.provider = id.clone();
                        pick(this, cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            Field::Priority => PRIORITIES
                .into_iter()
                .enumerate()
                .map(|(i, n)| {
                    ui::menu_pick(("ticket-priority-row", i), priority_glyph(n), priority_name(n), n == p.values.priority)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.picks_mut(surface).values.priority = n;
                            pick(this, cx);
                        }))
                        .into_any_element()
                })
                .collect(),
            Field::Labels => {
                let toggle = Rc::new(move |this: &mut Self, label: String, on: bool, cx: &mut Context<Self>| {
                    this.picks_mut(surface).values.set_label(&label, on);
                    this.picked(surface, cx);
                });
                self.label_rows(&|label| p.values.labels.iter().any(|l| l == label), toggle, cx)
            }
            Field::Base => {
                let current = p.values.base_label(p.branches());
                p.branches()
                    .iter()
                    .enumerate()
                    .map(|(i, b)| {
                        let b = b.clone();
                        ui::menu_pick(("ticket-base-row", i), icon("branch", 12., TEXT_3), &b, b == current)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.picks_mut(surface).values.base = b.clone();
                                pick(this, cx);
                            }))
                            .into_any_element()
                    })
                    .collect()
            }
        }
    }

    fn picked(&mut self, surface: Surface, cx: &mut Context<Self>) {
        if surface == Surface::Page {
            self.save_page_soon(cx);
        }
        cx.notify();
    }

    /// The field and its anchored choices.
    pub(super) fn field_chip(&self, surface: Surface, field: Field, cx: &mut Context<Self>) -> Div {
        let menu = Menu::Pick(surface, field);
        let open = self.menu.as_ref() == Some(&menu);
        let (lead, value) = self.field_face(surface, field);
        let id = SharedString::from(format!("ticket-chip-{surface:?}-{field:?}"));
        let chip = match surface {
            Surface::Composer => div()
                .h(px(24.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .max_w(px(180.))
                .rounded(px(12.))
                .bg(FILL_2)
                .border_1()
                .border_color(SEPARATOR)
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(TEXT_BODY)
                .whitespace_nowrap(),
            Surface::Page => div()
                .min_h(px(24.))
                .w_full()
                .px(px(6.))
                .flex()
                .items_center()
                .gap(px(7.))
                .rounded(px(8.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(TEXT_BODY),
        };
        let chip = chip
            .id(id)
            .cursor_pointer()
            .when(surface == Surface::Composer, |d| d.hover(|s| s.bg(FILL_2).text_color(TEXT)).when(open, |d| d.bg(FILL_2).text_color(TEXT)))
            .child(lead)
            .children((!value.is_empty()).then(|| div().min_w_0().truncate().when(field == Field::Base, |d| d.font_family(MONO)).child(value)));
        let chip = ui::popover_trigger(chip, open, cx.listener(move |this, _: &MouseDownEvent, _, cx| this.toggle_board_menu(menu.clone(), cx)));
        let popup = open.then(|| {
            ui::dropdown(
                30.,
                ui::menu_in(
                    "ticket-pick-in",
                    self.popup("ticket-pick-menu", 240., cx).max_h(px(320.)).overflow_y_scroll().children(self.field_rows(surface, field, cx)),
                ),
            )
        });
        div().relative().when(surface == Surface::Page, |d| d.flex_1().min_w_0()).child(chip).children(popup)
    }
}
