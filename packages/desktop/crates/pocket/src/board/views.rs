use super::logic::{COLS, Choice, FiledBy, FilterCat, Filters, Tab, base_name, on_page, priority_name, shown};
use super::{Board, BoardEvent, Menu};
use crate::desktop::Desktop;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use store::BoardView;
use theme::*;
use ui::Variant;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ViewEdit {
    Save(Option<usize>),
    Rename(usize),
}

pub(super) struct ViewEditor {
    pub(super) name: Entity<InputState>,
    active: Option<usize>,
    pub(super) counts: Vec<usize>,
}

impl ViewEditor {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Board>) -> (Self, Subscription) {
        let name = cx.new(|cx| InputState::new(window, cx));
        let sub = cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
            if let Some(Menu::ViewEditor { edit, .. }) = this.menu {
                match (edit, event) {
                    (ViewEdit::Rename(i), InputEvent::PressEnter { .. } | InputEvent::Blur) => this.finish_view_rename(i, cx),
                    (_, InputEvent::PressEnter { .. }) => this.submit_view(edit, false, cx),
                    _ => {}
                }
            }
            cx.notify();
        });
        (Self { name, active: None, counts: Vec::new() }, sub)
    }
}

/// `filters` kept as a view named `name`; the search is not part of it.
fn view_of(filters: &Filters, name: String) -> BoardView {
    BoardView {
        name,
        status: filters.status.values.iter().map(|c| c.name().to_string()).collect(),
        agent: filters.agent.values.clone(),
        project: filters.project.values.clone(),
        priority: filters.priority.values.clone(),
        label: filters.label.values.clone(),
        filer: filters.filer.values.iter().map(FiledBy::key).collect(),
        base: filters.base.values.clone(),
        not: FilterCat::ALL.into_iter().filter(|c| filters.is_not(*c)).map(|c| stored_field(c).to_string()).collect(),
    }
}

/// The filters a view sets, leaving `query` as typed.
fn filters_of(view: &BoardView, query: String) -> Filters {
    let not = |cat: FilterCat| view.not.iter().any(|n| n == stored_field(cat));
    Filters {
        status: Choice { values: view.status.iter().filter_map(|s| COLS.into_iter().find(|c| c.name() == s)).collect(), not: not(FilterCat::Status) },
        agent: Choice { values: view.agent.clone(), not: not(FilterCat::Agent) },
        project: Choice { values: view.project.clone(), not: not(FilterCat::Project) },
        priority: Choice { values: view.priority.clone(), not: not(FilterCat::Priority) },
        label: Choice { values: view.label.clone(), not: not(FilterCat::Label) },
        filer: Choice { values: view.filer.iter().filter_map(|k| FiledBy::from_key(k)).collect(), not: not(FilterCat::Filer) },
        base: Choice { values: view.base.clone(), not: not(FilterCat::Base) },
        query,
    }
}

fn stored_field(cat: FilterCat) -> &'static str {
    if cat == FilterCat::Label { "Labels" } else { cat.name() }
}

/// What a view calls this field: the value when there is one, else the field.
fn name_part<T>(choice: &Choice<T>, cat: FilterCat, name: impl Fn(&T) -> String) -> Option<String> {
    let named = match choice.values.as_slice() {
        [] => return None,
        [v] => name(v),
        _ => cat.name().to_string(),
    };
    Some(if choice.not { format!("Not {named}") } else { named })
}

fn same_filters(view: &BoardView, filters: &Filters) -> bool {
    *filters == filters_of(view, filters.query.clone())
}

/// Whether the page is showing `view` right now.
pub(super) fn view_is_on(view: &BoardView, filters: &Filters, tab: Tab) -> bool {
    tab == Tab::All && same_filters(view, filters)
}

/// Whether Save view has anything to add.
pub(super) fn can_save_view(views: &[BoardView], filters: &Filters) -> bool {
    filters.any() && !views.iter().any(|v| same_filters(v, filters))
}

impl Desktop {
    pub(super) fn open_view_editor(&mut self, edit: ViewEdit, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let name = match edit {
            ViewEdit::Rename(i) => {
                let Some(view) = self.store.board_views.get(i) else { return };
                view.name.clone()
            }
            ViewEdit::Save(_) => self.suggested_view_name(cx),
        };
        self.close_menus(cx);
        self.board.update(cx, |b, cx| {
            b.show(Menu::ViewEditor { edit, at }, cx);
            b.view_editor.name.update(cx, |input, cx| {
                input.set_value(name, window, cx);
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        });
        cx.notify();
    }

    fn suggested_view_name(&self, cx: &App) -> String {
        let f = &self.board.read(cx).filters;
        let parts = [
            name_part(&f.status, FilterCat::Status, |c| c.name().to_string()),
            name_part(&f.agent, FilterCat::Agent, |a| self.agent_name(a)),
            name_part(&f.project, FilterCat::Project, |p| self.repo_name(p)),
            name_part(&f.priority, FilterCat::Priority, |p| priority_name(*p).to_string()),
            name_part(&f.label, FilterCat::Label, Clone::clone),
            name_part(&f.filer, FilterCat::Filer, |by| match by {
                FiledBy::You => "You".to_string(),
                FiledBy::AnyBot => "Any bot".to_string(),
                FiledBy::Bot(id) => self.agents.bots.bot(id).map_or_else(|| "Deleted bot".to_string(), |b| b.name.clone()),
            }),
            name_part(&f.base, FilterCat::Base, |b| base_name(b).to_string()),
        ];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        if parts.is_empty() { "My view".into() } else { parts.join(" · ").chars().take(40).collect() }
    }

    pub(super) fn save_board_view(&mut self, edit: ViewEdit, update: bool, cx: &mut Context<Self>) {
        let board = self.board.read(cx);
        let name = board.view_editor.name.read(cx).value().trim().to_string();
        if name.is_empty() && !update {
            return;
        }
        let selected = match edit {
            ViewEdit::Rename(index) => {
                let Some(view) = self.store.board_views.get_mut(index) else { return };
                view.name = name;
                board.active_view()
            }
            ViewEdit::Save(Some(index)) if update => {
                let Some(view) = self.store.board_views.get_mut(index) else { return };
                *view = view_of(&board.filters, view.name.clone());
                Some(index)
            }
            ViewEdit::Save(_) => {
                if !board.filters.any() {
                    return;
                }
                self.store.board_views.push(view_of(&board.filters, name));
                Some(self.store.board_views.len() - 1)
            }
        };
        self.store.save();
        self.close_menus(cx);
        self.board.update(cx, |b, cx| {
            b.view_editor.active = selected;
            if selected.is_some() {
                b.tab = Tab::All;
            }
            cx.emit(BoardEvent::FocusRoot);
        });
        self.board_changed(cx);
        cx.notify();
    }

    pub(super) fn apply_board_view(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(view) = self.store.board_views.get(index).cloned() else { return };
        self.board.update(cx, |b, _| {
            b.view_editor.active = Some(index);
            b.apply_filters(|query| filters_of(&view, query));
        });
        self.board_changed(cx);
        self.aim_board_composer(cx);
        cx.notify();
    }

    pub(super) fn remove_board_view(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.store.board_views.len() {
            return;
        }
        let view = self.store.board_views.remove(index);
        self.store.save();
        self.close_menus(cx);
        self.board.update(cx, |b, cx| {
            match b.view_editor.active {
                Some(active) if active == index => {
                    b.clear_active_view();
                    b.apply_filters(|query| Filters { query, ..Default::default() });
                }
                Some(active) if active > index => b.view_editor.active = Some(active - 1),
                _ => {}
            }
            b.toast(i18n::tf("Deleted view “{}”", &[&view.name]), Vec::new(), cx);
        });
        self.board_changed(cx);
        self.aim_board_composer(cx);
        cx.notify();
    }

    pub(super) fn refresh_view_counts(&mut self, cx: &mut App) {
        let board = self.board.read(cx);
        let counts = self
            .store
            .board_views
            .iter()
            .map(|view| {
                let filters = filters_of(view, String::new());
                let keep = filters.keeper();
                board.tickets.tickets.iter().filter(|ticket| on_page(shown(ticket), Tab::All, board.show_closed) && keep(ticket)).count()
            })
            .collect();
        self.board.update(cx, |b, _| b.view_editor.counts = counts);
    }
}

impl Board {
    pub(super) fn active_view(&self) -> Option<usize> {
        self.view_editor.active
    }

    pub(super) fn clear_active_view(&mut self) {
        self.view_editor.active = None;
    }

    pub(super) fn view_save_caption(&self) -> &'static str {
        i18n::t(if self.active_view().is_some() { "Save changes" } else { "Save view" })
    }

    pub(super) fn finish_view_rename(&self, index: usize, cx: &mut Context<Self>) {
        if self.view_editor.name.read(cx).value().trim().is_empty() {
            cx.emit(BoardEvent::CloseMenus);
        } else {
            self.submit_view(ViewEdit::Rename(index), false, cx);
        }
    }

    fn submit_view(&self, edit: ViewEdit, update: bool, cx: &mut Context<Self>) {
        if update || !self.view_editor.name.read(cx).value().trim().is_empty() {
            cx.emit(BoardEvent::SaveView { edit, update });
        }
    }

    pub(super) fn view_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (at, menu) = match self.menu.as_ref()? {
            Menu::ViewActions { index, at } => {
                let index = *index;
                let anchor = *at;
                let name = self.side.views.get(index)?;
                let rename = ui::menu_row("board-view-rename", "pencil", "Rename", None).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(BoardEvent::OpenViewEditor { edit: ViewEdit::Rename(index), at: anchor });
                }));
                let delete = ui::danger_row("board-view-remove", "trash", "Delete view")
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::RemoveView(index))));
                let heading = div().px(px(8.)).py(px(6.)).text_size(px(12.)).text_color(TEXT_3).child(name.clone());
                (anchor, self.popup("board-view-actions", 200., cx).child(heading).child(rename).child(delete))
            }
            Menu::ViewEditor { edit, at } => {
                let edit = *edit;
                let (title, label) = match edit {
                    ViewEdit::Rename(_) => return None,
                    ViewEdit::Save(None) => ("Save as view", "Save view"),
                    ViewEdit::Save(Some(_)) => ("Save changes", "Save as new"),
                };
                let (title, label) = (i18n::t(title), i18n::t(label));
                let update = match edit {
                    ViewEdit::Save(Some(i)) => self.side.views.get(i).map(|name| {
                        ui::button("board-view-update", Variant::Secondary, None, i18n::tf("Update “{}”", &[name]))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.submit_view(edit, true, cx)))
                    }),
                    _ => None,
                };
                let ready = !self.view_editor.name.read(cx).value().trim().is_empty();
                let save = ui::button("board-view-submit", Variant::Primary, None, label)
                    .when(ready, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.submit_view(edit, false, cx))))
                    .when(!ready, |d| d.opacity(0.5).cursor_default());
                let name = div()
                    .px(px(8.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(ACCENT_RING)
                    .bg(FILL_2)
                    .child(Input::new(&self.view_editor.name).appearance(false).p_0());
                let popup = self
                    .popup("board-view-editor", 282., cx)
                    .p(px(12.))
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(name)
                    .child(div().text_size(px(11.5)).text_color(TEXT_3).child(i18n::t("Appears next to All tickets, Active and To do.")))
                    .child(div().flex().flex_wrap().justify_end().gap(px(6.)).children(update).child(save));
                (*at, popup)
            }
            _ => return None,
        };
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(ui::menu_in("board-view-menu-in", menu))).with_priority(2))
    }
}

#[cfg(test)]
mod tests {
    use super::{can_save_view, filters_of, name_part, view_is_on, view_of};
    use crate::board::logic::{Choice, Col, FiledBy, FilterCat, Filters, Tab};

    fn working() -> Filters {
        let one = |v: &str| Choice { values: vec![v.to_string()], not: false };
        Filters {
            status: Choice { values: vec![Col::Working, Col::Done], not: true },
            agent: one("claude"),
            project: one("/app"),
            priority: Choice { values: vec![1, 2], not: false },
            label: one("Bug"),
            filer: Choice { values: vec![FiledBy::You, FiledBy::Bot("bot_ci".into())], not: true },
            base: Choice { values: vec!["release".into()], not: true },
            query: String::new(),
        }
    }

    #[test]
    fn a_saved_view_gives_back_the_filters_it_kept() {
        assert_eq!(filters_of(&view_of(&working(), "Mine".into()), String::new()), working());
    }

    #[test]
    fn a_view_is_named_for_a_single_value_or_else_its_field() {
        let name = |c: &Choice<u8>| name_part(c, FilterCat::Priority, u8::to_string);
        assert_eq!(name(&Choice::default()), None);
        assert_eq!(name(&Choice { values: vec![1], not: false }), Some("1".to_string()));
        assert_eq!(name(&Choice { values: vec![1, 2], not: false }), Some("Priority".to_string()));
        assert_eq!(name(&Choice { values: vec![1], not: true }), Some("Not 1".to_string()));
    }

    #[test]
    fn a_view_leaves_the_search_as_typed() {
        assert_eq!(filters_of(&view_of(&working(), "Mine".into()), "login".into()).query, "login");
    }

    #[test]
    fn a_view_is_on_only_on_all_tickets_with_its_filters() {
        let view = view_of(&working(), "Mine".into());
        assert!(view_is_on(&view, &working(), Tab::All));
        assert!(view_is_on(&view, &Filters { query: "login".into(), ..working() }, Tab::All));
        assert!(!view_is_on(&view, &working(), Tab::Active));
        assert!(!view_is_on(&view, &Filters::default(), Tab::All));
    }

    #[test]
    fn a_view_stays_on_when_its_values_are_picked_in_another_order() {
        let view = view_of(&working(), "Mine".into());
        let mut reordered = working();
        reordered.priority.values.reverse();
        assert!(view_is_on(&view, &reordered, Tab::All));
        assert!(!can_save_view(std::slice::from_ref(&view), &reordered));
    }

    #[test]
    fn only_filters_not_yet_saved_can_be_saved() {
        assert!(!can_save_view(&[], &Filters::default()));
        assert!(can_save_view(&[], &working()));
        assert!(!can_save_view(&[view_of(&working(), "Mine".into())], &working()));
    }
}
