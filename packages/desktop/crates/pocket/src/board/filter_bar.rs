use super::logic::{COLS, Choice, FiledBy, FilterCat, Filters, PRIORITIES, base_name, label_list, on_page, priority_name, shown};
use super::parts::{bar_button, head_button, label_color, label_dot, priority_glyph, status_glyph};
use super::{Board, BoardEvent, Menu};
use crate::models::listed_agents;
use agents::tickets::{Status, Ticket};
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::BTreeMap;
use theme::*;
use ui::{Variant, value_row};

const FIELD_H: f32 = 30.;
const FIELD_GAP: f32 = 5.;
const ROW_H: f32 = 28.;

fn cat_icon(cat: FilterCat) -> AnyElement {
    match cat {
        FilterCat::Status => icon("status-todo", 13., TEXT_3).into_any_element(),
        FilterCat::Filer => icon("people", 13., TEXT_3).into_any_element(),
        FilterCat::Agent => icon("bot", 13., TEXT_3).into_any_element(),
        FilterCat::Project => icon("folder", 13., TEXT_3).into_any_element(),
        FilterCat::Priority => priority_glyph(3).into_any_element(),
        FilterCat::Label => icon("tag", 13., TEXT_3).into_any_element(),
        FilterCat::Base => icon("branch", 13., TEXT_3).into_any_element(),
    }
}

fn filter_pop(id: &'static str) -> Stateful<Div> {
    ui::pop(div().id(id)).w(px(240.)).p(px(5.)).flex().flex_col().occlude()
}

impl Board {
    pub(super) fn toggle_board_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        cx.emit(BoardEvent::ToggleMenu(menu));
    }

    pub(super) fn open_filter(&mut self, cat: Option<FilterCat>, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = Some(Menu::Filter);
        self.focus_filter_search(window, cx);
        if let Some(cat) = cat {
            self.menu = Some(Menu::FilterIn(cat));
        }
    }

    fn focus_filter_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_search.update(cx, |s, cx| {
            s.set_placeholder(i18n::t("Add filter…"), window, cx);
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn bar_toggle(&self, toggle: Stateful<Div>, menu: Menu, open: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::popover_trigger(
            toggle,
            open,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                if menu == Menu::Filter {
                    this.filter_in_row = false;
                    cx.emit(BoardEvent::OpenFilter(None));
                } else {
                    this.toggle_board_menu(menu.clone(), cx);
                }
            }),
        )
    }

    /// `row`, adding `value` to its filter or taking it away when clicked. The menu stays open for the next one.
    fn toggles_filter<T: PartialEq + Clone + 'static>(
        &self,
        row: Stateful<Div>,
        value: T,
        field: fn(&mut Filters) -> &mut Choice<T>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            field(&mut this.filters).toggle(value.clone());
            cx.emit(BoardEvent::Filtered);
            cx.notify();
        }))
    }

    /// The values `cat` offers, each with the name a search matches.
    fn filter_values(&self, cat: FilterCat, cx: &mut Context<Self>) -> Vec<(String, Stateful<Div>)> {
        let tickets = &self.tickets.tickets;
        let filters = &self.filters;
        let mut remaining = filters.clone();
        remaining.clear(cat);
        let keep = remaining.keeper();
        let visible = |t: &Ticket| on_page(shown(t), self.tab, self.show_closed || cat == FilterCat::Status) && keep(t);
        let count = |has: &dyn Fn(&Ticket) -> bool| tickets.iter().filter(|t| visible(t) && has(t)).count();
        match cat {
            FilterCat::Status => COLS
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let row = value_row(
                        ("board-filter-status", i),
                        filters.status.values.contains(c),
                        status_glyph(*c, Status::None),
                        i18n::t(c.name()),
                        count(&|t| shown(t) == *c),
                    );
                    (i18n::t(c.name()).to_string(), self.toggles_filter(row, *c, |f| &mut f.status, cx))
                })
                .collect(),
            FilterCat::Filer => {
                let you = (FiledBy::You, i18n::t("You").to_string(), icon("people", 13., TEXT_2).into_any_element());
                let any = (FiledBy::AnyBot, i18n::t("Any bot").to_string(), icon("bot", 13., TEXT_2).into_any_element());
                let bots = self
                    .side
                    .bots
                    .iter()
                    .map(|b| (FiledBy::Bot(b.id.clone()), b.name.clone(), ui::bot_face(b.face, 16., ui::Light::Off, false).into_any_element()));
                [you, any]
                    .into_iter()
                    .chain(bots)
                    .enumerate()
                    .map(|(i, (by, name, lead))| {
                        let row = value_row(("board-filter-filer", i), filters.filer.values.contains(&by), lead, &name, count(&|t| by.filed(t)));
                        (name, self.toggles_filter(row, by, |f| &mut f.filer, cx))
                    })
                    .collect()
            }
            FilterCat::Agent => listed_agents(
                &self.side.offered,
                &tickets.iter().map(|t| t.provider.as_str()).chain(filters.agent.values.iter().map(String::as_str)).collect::<Vec<_>>(),
            )
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let name = self.agent_name(p);
                let row = value_row(
                    ("board-filter-agent", i),
                    filters.agent.values.iter().any(|a| a == p),
                    theme::provider_icon(p, 13., TEXT_2),
                    &name,
                    count(&|t| t.provider == *p),
                );
                (name, self.toggles_filter(row, p.to_string(), |f| &mut f.agent, cx))
            })
            .collect(),
            FilterCat::Project => self
                .side
                .pickable
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, p)| {
                    let name = self.repo_name(&p);
                    let row = value_row(
                        ("board-filter-project", i),
                        filters.project.values.contains(&p),
                        self.repo_tile_for(&p, 14.),
                        &name,
                        count(&|t| t.folder == p),
                    );
                    (name, self.toggles_filter(row, p, |f| &mut f.project, cx))
                })
                .collect(),
            FilterCat::Priority => PRIORITIES
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let row = value_row(
                        ("board-filter-priority", i),
                        filters.priority.values.contains(p),
                        priority_glyph(*p),
                        priority_name(*p),
                        count(&|t| t.priority == *p),
                    );
                    (priority_name(*p).to_string(), self.toggles_filter(row, *p, |f| &mut f.priority, cx))
                })
                .collect(),
            FilterCat::Label => label_list(&self.tickets)
                .into_iter()
                .enumerate()
                .map(|(i, l)| {
                    let row = value_row(
                        ("board-filter-label", i),
                        filters.label.values.contains(&l.name),
                        label_dot(label_color(&l.color)),
                        &l.name,
                        count(&|t| t.labels.contains(&l.name)),
                    );
                    (l.name.clone(), self.toggles_filter(row, l.name, |f| &mut f.label, cx))
                })
                .collect(),
            FilterCat::Base => {
                let mut branches = BTreeMap::<&str, usize>::new();
                for ticket in tickets {
                    *branches.entry(&ticket.base).or_default() += usize::from(visible(ticket));
                }
                for base in &filters.base.values {
                    branches.entry(base).or_default();
                }
                branches
                    .into_iter()
                    .enumerate()
                    .map(|(i, (base, count))| {
                        let label = base_name(base);
                        let row = value_row(
                            ("board-filter-base", i),
                            filters.base.values.iter().any(|value| value == base),
                            icon("branch", 13., TEXT_2),
                            label,
                            count,
                        );
                        (label.to_string(), self.toggles_filter(row, base.to_string(), |f| &mut f.base, cx))
                    })
                    .collect()
            }
        }
    }

    fn filter_menu(&self, cx: &mut Context<Self>) -> Div {
        ui::dropdown_right(30., self.filter_panes(false, cx))
    }

    /// The filter menu as it opens under the filter row, from its left edge.
    fn row_filter_menu(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .top(px(28.))
            .left_0()
            .child(deferred(anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(self.filter_panes(true, cx))).with_priority(1))
    }

    fn filter_panes(&self, left: bool, cx: &mut Context<Self>) -> AnyElement {
        let query = self.filter_search.read(cx).value().trim().to_lowercase();
        let field = div()
            .h(px(FIELD_H))
            .pl(px(7.))
            .pr(px(6.))
            .mb(px(FIELD_GAP))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(SEPARATOR)
            .text_size(px(12.5))
            .child(div().flex_1().min_w_0().child(Input::new(&self.filter_search).appearance(false).p_0()))
            .child(ui::kbd("F"));
        let rows: Vec<Stateful<Div>> = if query.is_empty() {
            self.filter_cats(cx)
        } else {
            let words = query.split_whitespace().collect::<Vec<_>>();
            FilterCat::ALL
                .into_iter()
                .flat_map(|cat| {
                    self.filter_values(cat, cx)
                        .into_iter()
                        .filter_map(|(name, row)| {
                            let words_in = format!("{} {name}", i18n::t(cat.name())).to_lowercase();
                            words.iter().all(|word| words_in.contains(*word)).then_some(row)
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let none = rows.is_empty().then(|| div().px(px(8.)).py(px(6.)).text_size(px(12.)).text_color(TEXT_3).child(i18n::t("No matching filters")));
        let main = filter_pop("board-filter-menu").max_h(px(380.)).overflow_y_scroll().child(field).children(rows).children(none);
        let side = match self.menu {
            Some(Menu::FilterIn(cat)) if query.is_empty() => {
                let at = FilterCat::ALL.iter().position(|c| *c == cat).unwrap_or_default();
                Some(div().mt(px(FIELD_H + FIELD_GAP + at as f32 * ROW_H)).child(
                    filter_pop("board-filter-values").max_h(px(340.)).overflow_y_scroll().children(self.filter_values(cat, cx).into_iter().map(|(_, row)| row)),
                ))
            }
            _ => None,
        };
        // The panes share one outside: a click on the other is not a click away. The empty corner their box spans
        // beside the shorter pane is outside too; the panes occlude it, so only that corner reaches `on_mouse_down`.
        let close = |_: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
            cx.emit(BoardEvent::CloseMenus);
            cx.notify();
        };
        let panes = div().flex().items_start().gap(px(4.));
        let panes = if left { panes.child(main).children(side) } else { panes.children(side).child(main) };
        let panes = panes.on_mouse_down_out(cx.listener(close)).on_mouse_down(MouseButton::Left, cx.listener(close));
        ui::menu_in("board-filter-in", panes).into_any_element()
    }

    fn filter_cats(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let open = if let Some(Menu::FilterIn(cat)) = self.menu { Some(cat) } else { None };
        FilterCat::ALL
            .into_iter()
            .enumerate()
            .map(|(i, cat)| {
                ui::menu_pick(("board-filter-cat", i), cat_icon(cat), i18n::t(cat.name()), false)
                    .h(px(ROW_H))
                    .text_size(px(12.5))
                    .when(open == Some(cat), |d| d.bg(FILL_2))
                    .child(icon("chevron-right", 11., TEXT_4))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered && this.menu != Some(Menu::FilterIn(cat)) {
                            this.menu = Some(Menu::FilterIn(cat));
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.menu = Some(Menu::FilterIn(cat));
                        cx.notify();
                    }))
            })
            .collect()
    }

    pub(super) fn board_tools(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let open = matches!(self.menu, Some(Menu::Filter | Menu::FilterIn(_)));
        let menu = (open && !self.filter_in_row).then(|| self.filter_menu(cx));
        let filter = div()
            .relative()
            .child(self.bar_toggle(head_button("board-add-filter", "filter", "Filter", Some("F"), open, compact), Menu::Filter, open, cx))
            .children(menu);
        let open = self.menu == Some(Menu::Display);
        let menu = open.then(|| self.display_menu(cx));
        let display = div()
            .relative()
            .child(self.bar_toggle(head_button("board-display", "sliders", "Display", None, open, compact), Menu::Display, open, cx))
            .children(menu);
        div().flex().items_center().gap(px(2.)).child(filter).child(display)
    }

    /// What a "Filed by" value looks like in a token: its mark and name.
    fn filer_token(&self, by: &FiledBy) -> (AnyElement, String) {
        match by {
            FiledBy::You => (icon("people", 12., TEXT_3).into_any_element(), i18n::t("You").into()),
            FiledBy::AnyBot => (icon("bot", 12., TEXT_3).into_any_element(), i18n::t("Any bot").into()),
            FiledBy::Bot(id) => match self.side.bots.iter().find(|b| b.id == *id) {
                Some(b) => (ui::bot_face(b.face, 14., ui::Light::Off, false).into_any_element(), b.name.clone()),
                None => (ui::bot_face(ui::Face::default(), 14., ui::Light::Off, true).into_any_element(), i18n::t("Deleted bot").into()),
            },
        }
    }

    /// A field's token's value: up to two names, or the count.
    pub(super) fn filter_token_value(&self, cat: FilterCat) -> Div {
        let f = &self.filters;
        let body = div().flex().items_center().gap(px(5.));
        let count = f.count(cat);
        if count > 2 {
            let plural = match cat {
                FilterCat::Status => "{} statuses",
                FilterCat::Filer => "{} filers",
                FilterCat::Agent => "{} agents",
                FilterCat::Project => "{} projects",
                FilterCat::Priority => "{} priorities",
                FilterCat::Label => "{} labels",
                FilterCat::Base => "{} branches",
            };
            return body.child(i18n::tf(plural, &[&count.to_string()]));
        }
        let values: Vec<(AnyElement, String)> = match cat {
            FilterCat::Status => f.status.values.iter().map(|c| (status_glyph(*c, Status::None).into_any_element(), i18n::t(c.name()).to_string())).collect(),
            FilterCat::Filer => f.filer.values.iter().map(|by| self.filer_token(by)).collect(),
            FilterCat::Agent => f.agent.values.iter().map(|a| (theme::provider_icon(a, 13., TEXT_2).into_any_element(), self.agent_name(a))).collect(),
            FilterCat::Project => f.project.values.iter().map(|p| (icon("folder", 12., TEXT_3).into_any_element(), self.repo_name(p))).collect(),
            FilterCat::Priority => f.priority.values.iter().map(|p| (priority_glyph(*p).into_any_element(), priority_name(*p).to_string())).collect(),
            FilterCat::Label => f.label.values.iter().map(|l| (icon("tag", 12., TEXT_3).into_any_element(), l.clone())).collect(),
            FilterCat::Base => f.base.values.iter().map(|b| (icon("branch", 12., TEXT_3).into_any_element(), base_name(b).to_string())).collect(),
        };
        let (icons, names): (Vec<_>, Vec<_>) = values.into_iter().unzip();
        body.child(div().flex().items_center().gap(px(2.)).children(icons)).child(names.join(", "))
    }

    fn filter_token(&self, cat: FilterCat, i: usize, cx: &mut Context<Self>) -> Div {
        let f = &self.filters;
        let cell = |id: &'static str| {
            div()
                .id((id, i))
                .h_full()
                .px(px(6.))
                .flex()
                .items_center()
                .border_l_1()
                .border_color(HAIRLINE)
                .cursor_pointer()
                .text_color(TEXT_3)
                .hover(|s| s.bg(FILL_2).text_color(TEXT))
        };
        let verb = match (f.is_not(cat), f.count(cat) > 1, cat == FilterCat::Label) {
            (true, true, true) => i18n::t("include none of"),
            (true, false, true) => i18n::t("does not include"),
            (false, true, true) => i18n::t("include any of"),
            (false, false, true) => i18n::t("includes"),
            (true, true, false) => i18n::t("is none of"),
            (true, false, false) => i18n::t("is not"),
            (false, true, false) => i18n::t("is any of"),
            (false, false, false) => i18n::t("is"),
        };
        let verb_open = self.menu == Some(Menu::FilterVerb(cat));
        let flip = div()
            .relative()
            .h_full()
            .child(ui::popover_trigger(
                cell("board-token-verb").child(verb),
                verb_open,
                cx.listener(move |_, _: &MouseDownEvent, _, cx| cx.emit(BoardEvent::ToggleMenu(Menu::FilterVerb(cat)))),
            ))
            .children(verb_open.then(|| self.verb_menu(cat, cx)));
        let value_open = self.filter_in_row && self.filter_at == Some(cat) && matches!(self.menu, Some(Menu::Filter | Menu::FilterIn(_)));
        let value = div()
            .relative()
            .h_full()
            .child(ui::popover_trigger(
                cell("board-token-value").text_color(TEXT).font_weight(FontWeight::MEDIUM).child(self.filter_token_value(cat)),
                self.menu == Some(Menu::FilterIn(cat)),
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    (this.filter_in_row, this.filter_at) = (true, Some(cat));
                    cx.emit(BoardEvent::OpenFilter(Some(cat)));
                }),
            ))
            .children(value_open.then(|| self.row_filter_menu(cx)));
        let remove = cell("board-token-x")
            .rounded_r(px(13.))
            .tooltip(|window, cx| Tooltip::new(i18n::t("Remove filter")).build(window, cx))
            .child(icon("x", 11., TEXT_3))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.filters.clear(cat);
                cx.emit(BoardEvent::Changed);
                cx.notify();
            }));
        div()
            .h(px(26.))
            .pl(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(13.))
            .bg(FILL_2)
            .border_1()
            .border_color(SEPARATOR)
            .text_size(px(12.5))
            .text_color(TEXT_2)
            .whitespace_nowrap()
            .child(div().pr(px(6.)).flex().items_center().gap(px(6.)).child(cat_icon(cat)).child(i18n::t(cat.name())))
            .child(flip)
            .child(value)
            .child(remove)
    }

    /// The filters in force, on their own row only while there are any.
    pub(super) fn active_filters(&self, cx: &mut Context<Self>) -> Option<Div> {
        let f = &self.filters;
        let tokens: Vec<Div> =
            FilterCat::ALL.into_iter().enumerate().filter(|(_, cat)| f.count(*cat) > 0).map(|(i, cat)| self.filter_token(cat, i, cx)).collect();
        (!tokens.is_empty()).then(|| {
            let open = matches!(self.menu, Some(Menu::Filter | Menu::FilterIn(_)));
            let add_open = open && self.filter_in_row && self.filter_at.is_none();
            let add = div()
                .relative()
                .child(ui::popover_trigger(
                    ui::icon_button_sized("board-token-add", "plus", 22., TEXT_3),
                    add_open,
                    cx.listener(|this, _: &MouseDownEvent, _, cx| {
                        (this.filter_in_row, this.filter_at) = (true, None);
                        cx.emit(BoardEvent::OpenFilter(None));
                    }),
                ))
                .children(add_open.then(|| self.row_filter_menu(cx)));
            let clear = bar_button("board-filters-clear", Variant::Ghost, None, i18n::t("Clear"))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.clear_filters(window, cx)));
            let save = self.side.can_save_view.then(|| {
                bar_button("board-view-save", Variant::Secondary, None, self.view_save_caption()).on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    cx.emit(BoardEvent::OpenViewEditor { edit: super::views::ViewEdit::Save(this.active_view()), at: event.position() });
                }))
            });
            div()
                .flex_none()
                .px(px(16.))
                .pb(px(10.))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .children(tokens)
                .child(add)
                .child(div().flex_1())
                .child(clear)
                .children(save)
        })
    }

    /// Whether the token keeps or hides what it names.
    fn verb_menu(&self, cat: FilterCat, cx: &mut Context<Self>) -> Div {
        let label = cat == FilterCat::Label;
        let many = self.filters.count(cat) > 1;
        let not = self.filters.is_not(cat);
        let names = match (label, many) {
            (true, true) => ["include any of", "include none of"],
            (true, false) => ["includes", "does not include"],
            (false, true) => ["is any of", "is none of"],
            (false, false) => ["is", "is not"],
        };
        let rows = names.into_iter().enumerate().map(|(i, name)| {
            let pick = i == 1;
            ui::menu_pick(("board-token-verb-pick", i), div(), i18n::t(name), pick == not).h(px(28.)).text_size(px(12.5)).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.filters.set_not(cat, pick);
                    this.menu = None;
                    cx.emit(BoardEvent::Changed);
                    cx.notify();
                },
            ))
        });
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.menu = None;
            cx.notify();
        });
        div().absolute().top(px(28.)).left_0().child(
            deferred(anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(ui::menu_in(
                "board-token-verb-in",
                ui::pop(div().id("board-token-verb-menu")).w(px(170.)).p(px(5.)).flex().flex_col().occlude().children(rows).on_mouse_down_out(close),
            )))
            .with_priority(1),
        )
    }

    pub(super) fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filters = Filters::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        cx.emit(BoardEvent::Changed);
        cx.notify();
    }
}
