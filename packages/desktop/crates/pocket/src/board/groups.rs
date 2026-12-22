use super::logic::{COLS, Order, Row, Slot, Surface, activity, on_page, priority_name};
use super::parts::priority_glyph;
use super::{Board, BoardEvent, Layout, MIN_CARD_HEIGHT, Menu, OVERDRAW};
use crate::util::drawn_cards;
use agents::providers;
use agents::tickets::Ticket;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use theme::*;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Grouping {
    #[default]
    Status,
    Project,
    Agent,
    Priority,
    None,
}

impl Grouping {
    pub(crate) const ALL: [Self; 5] = [Self::Status, Self::Project, Self::Agent, Self::Priority, Self::None];

    pub(crate) fn name(self) -> &'static str {
        i18n::t(match self {
            Self::Status => "Status",
            Self::Project => "Project",
            Self::Agent => "Agent",
            Self::Priority => "Priority",
            Self::None => "No grouping",
        })
    }

    fn key(self, ticket: &Ticket) -> GroupKey {
        match self {
            Self::Project => GroupKey::Project(ticket.folder.clone()),
            Self::Agent => GroupKey::Agent(ticket.provider.clone()),
            Self::Priority => GroupKey::Priority(ticket.priority),
            _ => GroupKey::All,
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum GroupKey {
    Project(String),
    Agent(String),
    Priority(u8),
    All,
}

impl GroupKey {
    fn rank(&self) -> usize {
        match self {
            Self::Agent(agent) => providers::IDS.iter().position(|&provider| provider == agent).unwrap_or(providers::IDS.len()),
            Self::Priority(0) => usize::MAX,
            Self::Priority(priority) => usize::from(*priority),
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum DisplayChoice {
    Grouping,
    Ordering,
}

struct Group {
    key: GroupKey,
    slots: Vec<Slot>,
    list: ListState,
}

#[derive(Default)]
pub(super) struct Groups {
    pub(super) by: Grouping,
    pub(super) choice: Option<DisplayChoice>,
    items: Vec<Group>,
    folded: HashSet<GroupKey>,
    hidden: HashSet<GroupKey>,
}

impl Groups {
    pub(super) fn active(&self) -> bool {
        self.by != Grouping::Status
    }

    pub(super) fn close_choices(&mut self) {
        self.choice = None;
    }

    fn visible(&self) -> impl Iterator<Item = (usize, &Group)> {
        self.items.iter().enumerate().filter(|(_, g)| !self.hidden.contains(&g.key))
    }
}

fn toggle(keys: &mut HashSet<GroupKey>, key: &GroupKey) {
    if !keys.remove(key) {
        keys.insert(key.clone());
    }
}

impl Board {
    pub(super) fn set_grouping(&mut self, by: Grouping, cx: &mut Context<Self>) {
        self.groups.by = by;
        self.groups.close_choices();
        cx.emit(BoardEvent::Changed);
        cx.notify();
    }

    pub(super) fn regroup_display(&mut self) {
        if !self.groups.active() {
            return;
        }
        let tickets = &self.tickets.tickets;
        let mut grouped = HashMap::<GroupKey, Vec<Slot>>::new();
        for col in COLS.into_iter().filter(|&col| on_page(col, self.tab, self.show_closed)) {
            for (pos, &index) in self.columns[col as usize].iter().enumerate() {
                grouped.entry(self.groups.by.key(&tickets[index])).or_default().push(Slot { col, pos, index });
            }
        }
        let mut entries: Vec<_> = grouped.into_iter().collect();
        entries.sort_by_cached_key(|(key, _)| (key.rank(), self.group_name(key).to_lowercase()));
        let mut prior: HashMap<_, _> = self.groups.items.drain(..).map(|g| (g.key, g.list)).collect();
        self.groups.items = entries
            .into_iter()
            .map(|(key, mut slots)| {
                match self.order {
                    Order::Activity => slots.sort_by_key(|s| Reverse(activity(&tickets[s.index]))),
                    Order::Created => slots.sort_by_key(|s| Reverse(tickets[s.index].created_at)),
                    Order::Priority => slots.sort_by_key(|s| {
                        let t = &tickets[s.index];
                        (GroupKey::Priority(t.priority).rank(), Reverse(activity(t)))
                    }),
                    Order::Name => slots.sort_by_cached_key(|s| tickets[s.index].title.to_lowercase()),
                }
                let list = prior.remove(&key).unwrap_or_else(|| ListState::new(0, ListAlignment::Top, px(OVERDRAW)));
                let top = list.logical_scroll_top();
                list.reset(slots.len());
                list.scroll_to(top);
                Group { key, slots, list }
            })
            .collect();
        self.rows = self
            .groups
            .visible()
            .flat_map(|(i, g)| {
                let slots = if self.groups.folded.contains(&g.key) { &[][..] } else { g.slots.as_slice() };
                std::iter::once(Row::Group(i)).chain(slots.iter().copied().map(Row::Ticket))
            })
            .collect();
    }

    pub(super) fn grouped_slots(&self) -> Vec<Slot> {
        self.groups.visible().filter(|(_, g)| !self.groups.folded.contains(&g.key)).flat_map(|(_, g)| g.slots.iter().copied()).collect()
    }

    pub(super) fn reveal_grouped(&self, slot: Slot) {
        if let Some((i, g, row)) =
            self.groups.visible().enumerate().find_map(|(i, (_, group))| group.slots.iter().position(|candidate| *candidate == slot).map(|row| (i, group, row)))
        {
            g.list.scroll_to_reveal_item(row);
            self.columns_scroll.scroll_to_item(i);
        }
    }

    pub(super) fn wanted_grouped(&self) -> Vec<usize> {
        self.groups
            .visible()
            .filter(|(_, g)| !self.groups.folded.contains(&g.key))
            .flat_map(|(_, g)| {
                let bounds = g.list.viewport_bounds().size.height;
                let range = drawn_cards(g.list.logical_scroll_top().item_ix, f32::from(bounds), OVERDRAW, MIN_CARD_HEIGHT, g.slots.len());
                g.slots[range].iter().map(|s| s.index)
            })
            .collect()
    }

    fn group_name(&self, key: &GroupKey) -> String {
        match key {
            GroupKey::Project(folder) => self
                .side
                .projects
                .get(folder)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| std::path::Path::new(folder).file_name().and_then(|name| name.to_str()).unwrap_or(folder).to_string()),
            GroupKey::Agent(agent) => self.agent_name(agent),
            GroupKey::Priority(priority) => priority_name(*priority).to_string(),
            GroupKey::All => i18n::t("All tickets").into(),
        }
    }

    fn group_icon(key: &GroupKey) -> Option<AnyElement> {
        match key {
            GroupKey::Agent(agent) => Some(theme::provider_icon(agent, 13., TEXT_2).into_any_element()),
            GroupKey::Project(_) => Some(icon("folder", 13., TEXT_2).into_any_element()),
            GroupKey::Priority(priority) => Some(priority_glyph(*priority).into_any_element()),
            GroupKey::All => None,
        }
    }

    fn group_add(&self, i: usize, key: &GroupKey, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = key.clone();
        ui::icon_button_sized(("board-group-add", i), "plus", 28., TEXT_2).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            let draft = &mut this.composer.picks.values;
            match &key {
                GroupKey::Project(project) => {
                    draft.set_folder(project.clone());
                    cx.emit(BoardEvent::LoadBranches { surface: Surface::Composer, folder: project.clone() });
                }
                GroupKey::Agent(agent) => draft.provider = agent.clone(),
                GroupKey::Priority(priority) => draft.priority = *priority,
                GroupKey::All => {}
            }
            this.focus_composer(window, cx);
        }))
    }

    pub(super) fn group_header(&self, i: usize, compact: bool, cx: &mut Context<Self>) -> Div {
        let group = &self.groups.items[i];
        let key = group.key.clone();
        let open = !self.groups.folded.contains(&key);
        let fold = (self.layout == Layout::List).then(|| {
            let key = key.clone();
            ui::icon_button_sized(("board-group-fold", i), if open { "chevron-down" } else { "chevron-right" }, 18., TEXT_4).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    toggle(&mut this.groups.folded, &key);
                    cx.emit(BoardEvent::Changed);
                },
            ))
        });
        let more = (self.layout == Layout::Board).then(|| {
            let key = key.clone();
            let open = matches!(&self.menu, Some(Menu::Group { key: current, .. }) if *current == key);
            ui::popover_trigger(
                ui::icon_button_sized(("board-group-more", i), "more", 28., TEXT_2),
                open,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    cx.emit(BoardEvent::OpenMenu(Menu::Group { key: key.clone(), at: event.position }));
                }),
            )
        });
        div()
            .h(px(if compact { 36. } else { 40. }))
            .flex_none()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .when(compact, |d| d.bg(FILL_1).border_b_1().border_color(HAIRLINE))
            .children(fold)
            .children(Self::group_icon(&key))
            .child(div().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::NORMAL).child(self.group_name(&key)))
            .child(div().text_size(px(12.)).line_height(px(16.)).text_color(TEXT_3).child(group.slots.len().to_string()))
            .child(div().flex_1())
            .child(self.group_add(i, &key, cx))
            .children(more)
    }

    fn group_column(&self, i: usize, group: &Group, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = group.key.clone();
        let column = div().id(("board-group-column", i)).h_full().flex().flex_none().flex_col().rounded(px(14.)).bg(FILL_1);
        if self.groups.folded.contains(&key) {
            return column
                .w(px(40.))
                .py(px(12.))
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .children(Self::group_icon(&key))
                .child(div().text_size(px(12.)).text_color(TEXT_3).child(group.slots.len().to_string()))
                .child(div().text_size(px(11.)).text_color(TEXT_3).text_center().child(self.group_name(&key)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.groups.folded.remove(&key);
                    cx.emit(BoardEvent::Changed);
                }));
        }
        let cards = list(
            group.list.clone(),
            cx.processor(move |this, ix, _, cx| {
                this.groups.items.get(i).and_then(|g| g.slots.get(ix)).copied().map_or_else(|| div().into_any_element(), |slot| this.ticket_card(slot, cx))
            }),
        )
        .flex_1()
        .w_full();
        column.w(px(292.)).child(self.group_header(i, false, cx)).child(cards)
    }

    pub(super) fn group_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let Menu::Group { key, at } = self.menu.as_ref()? else { return None };
        let fold_key = key.clone();
        let hide_key = key.clone();
        let fold = ui::menu_row("board-group-collapse", "fold", "Collapse column", None).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.groups.folded.insert(fold_key.clone());
            cx.emit(BoardEvent::CloseMenus);
            cx.emit(BoardEvent::Changed);
        }));
        let hide = ui::menu_row("board-group-hide", "minus", "Hide column", None).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.groups.hidden.insert(hide_key.clone());
            let name = this.group_name(&hide_key);
            this.toast(i18n::tf("Hid {} · find it under Hidden columns", &[&name]), Vec::new(), cx);
            cx.emit(BoardEvent::CloseMenus);
            cx.emit(BoardEvent::Changed);
        }));
        Some(
            deferred(
                anchored()
                    .position(*at)
                    .snap_to_window_with_margin(px(8.))
                    .child(ui::menu_in("board-group-menu-in", self.popup("board-group-menu", 220., cx).child(fold).child(hide))),
            )
            .with_priority(2),
        )
    }

    pub(super) fn board_group_columns(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let columns: Vec<_> = self.groups.visible().map(|(i, g)| self.group_column(i, g, cx)).collect();
        let hidden: Vec<_> = self
            .groups
            .items
            .iter()
            .enumerate()
            .filter(|(_, g)| self.groups.hidden.contains(&g.key))
            .map(|(i, g)| {
                let key = g.key.clone();
                div()
                    .id(("board-group-restore", i))
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(TEXT_2)
                    .hover(|s| s.bg(FILL_2))
                    .children(Self::group_icon(&key))
                    .child(self.group_name(&key))
                    .child(div().flex_1())
                    .child(g.slots.len().to_string())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.groups.hidden.remove(&key);
                        cx.emit(BoardEvent::Changed);
                    }))
            })
            .collect();
        div()
            .id("board-group-columns")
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
            .children((!hidden.is_empty()).then(|| {
                div()
                    .w(px(200.))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .p(px(6.))
                    .child(div().px(px(8.)).py(px(4.)).text_size(px(12.)).text_color(TEXT_3).child(i18n::t("Hidden columns")))
                    .children(hidden)
            }))
    }
}
