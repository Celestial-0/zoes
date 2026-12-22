mod activity;
pub(crate) use activity::DraftFile;
mod bulk_bar;
mod card;
mod card_menu;
mod column;
mod command;
mod composer;
mod description;
mod display_menu;
mod filter_bar;
mod filter_notice;
mod form;
mod form_chips;
mod groups;
mod hidden_columns;
mod label_menu;
mod launch;
mod loading;
pub(crate) mod logic;
mod page;
pub(crate) mod parts;
mod preview;
mod row;
mod selection;
mod side;
mod tabs;
mod ticket_page;
mod toast;
mod top_bar;
mod values;
mod views;

use crate::bots::origin::Filer;
use crate::desktop::Desktop;
use crate::desktop::chrome::{Confirm, Overlay, Screen, popup_closing};
use crate::git_ui::pull_requests::glyph as pr_glyph;
use crate::util::drawn_cards;
use agents::tickets::{Board as Snapshot, State, Ticket, TicketDraft};
use agents::{Decision, Outbox};
pub(crate) use card_menu::PropChange;
pub(crate) use command::Command as BoardCommand;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use logic::{
    Action, COLS, Col, Columns, Drag, Escape, Field, FilterCat, Filters, Key, Opens, Order, Props, Row, Slot, Surface, Tab, arrange, board_cols, board_key,
    busy, closed_note, column, drawn_rows, escape, hidden_by, opens, page_ids, rows, tab_count, ticket_key,
};
use selection::{Selection, walk};
use side::{BotChoice, Extra, Pr, Project, Side};
use std::collections::HashSet;
use std::sync::Arc;
use toast::Toast;
use ui::Face;

const OVERDRAW: f32 = 400.;
/// Lower bounds on a card's and a list row's height, so the drawn range errs wide.
const MIN_CARD_HEIGHT: f32 = 40.;
const MIN_ROW_HEIGHT: f32 = 32.;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) enum Layout {
    #[default]
    Board,
    List,
}

/// The popups the Board opens, one at a time.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Menu {
    Card { id: String, at: Point<Pixels>, sub: Option<Field> },
    Status { id: String, at: Point<Pixels> },
    AskBot { id: String, at: Point<Pixels> },
    Display,
    Filter,
    FilterIn(FilterCat),
    FilterVerb(FilterCat),
    Pick(Surface, Field),
    Bulk { action: Action, at: Point<Pixels> },
    Column { col: Col, at: Point<Pixels> },
    Group { key: groups::GroupKey, at: Point<Pixels> },
    ViewActions { index: usize, at: Point<Pixels> },
    ViewEditor { edit: views::ViewEdit, at: Point<Pixels> },
}

impl Menu {
    fn picks_labels(&self) -> bool {
        match self {
            Menu::Card { sub, .. } => *sub == Some(Field::Labels),
            Menu::Bulk { action, .. } => logic::action_field(*action) == Some(Field::Labels),
            Menu::Pick(_, field) => *field == Field::Labels,
            _ => false,
        }
    }
}

pub(crate) enum Message {
    Start(String),
    Reopen(String),
    Move { id: String, to: State, before: Option<String> },
    Limit(usize),
    Label(String),
}

impl Message {
    fn send_to(&self, out: &Outbox) {
        match self {
            Message::Start(id) => out.board_start(id),
            Message::Reopen(id) => out.board_reopen(id),
            Message::Move { id, to, before } => out.board_move(id, *to, before.as_deref()),
            Message::Limit(limit) => out.board_limit(*limit),
            Message::Label(name) => out.board_label(name),
        }
    }
}

pub(crate) enum BoardEvent {
    Changed,
    /// A ticket was drawn before `Desktop` gathered its extras.
    WantsExtras,
    OpenMenu(Menu),
    ToggleMenu(Menu),
    CloseMenus,
    OpenFilter(Option<FilterCat>),
    Pick {
        id: String,
        col: Col,
    },
    FocusRoot,
    Send(Message),
    Layout(Layout),
    Peek(String),
    Open(String),
    Action {
        action: Action,
        id: String,
    },
    AskBot {
        ticket: String,
        bot: String,
    },
    Close(Vec<String>),
    Undo(toast::Undo),
    SetProps {
        ids: Vec<String>,
        change: PropChange,
    },
    Answer {
        request: String,
        decision: Decision,
    },
    Create(composer::Submit),
    Review(Vec<String>),
    LaunchModels(String),
    DetachReviewTicket(usize),
    FinishReview(bool),
    LoadBranches {
        surface: Surface,
        folder: String,
    },
    MovePageBack,
    SavePage,
    Comment,
    AttachCommentFiles,
    DownloadCommentFile {
        ticket: String,
        file: i64,
    },
    PreviewCommentAttachment(std::path::PathBuf),
    SaveCommentAttachment(std::path::PathBuf),
    Detail(preview::DetailEvent),
    OpenViewEditor {
        edit: views::ViewEdit,
        at: Point<Pixels>,
    },
    SaveView {
        edit: views::ViewEdit,
        update: bool,
    },
    Filtered,
    ApplyView(usize),
    RemoveView(usize),
}

pub struct Board {
    placeholder_locale: i18n::Locale,
    layout: Layout,
    tab: Tab,
    order: Order,
    pub(crate) show_closed: bool,
    pub(crate) filters: Filters,
    columns: Columns,
    hidden: usize,
    /// How many tickets each of `Tab::ALL` holds.
    counts: [usize; Tab::ALL.len()],
    busy: usize,
    asking: usize,
    /// The columns drawn, and those listed as hidden.
    shown: Vec<Col>,
    away: Vec<Col>,
    /// Columns folded away by hand.
    tucked: [bool; COLS.len()],
    collapsed: [bool; COLS.len()],
    /// Empty columns opened by hand; the others fold until a ticket lands in them.
    unfolded: [bool; COLS.len()],
    /// The list's sections showing only their heads.
    folded: [bool; COLS.len()],
    props: Props,
    pub(crate) searching: bool,
    /// The tickets the open ticket page steps through; `None` shows the Board.
    page: Option<Vec<String>>,
    preview: Option<preview::Preview>,
    launch: launch::Launch,
    lists: Vec<ListState>,
    rows: Vec<Row>,
    groups: groups::Groups,
    view_editor: views::ViewEditor,
    received: bool,
    shortcuts: bool,
    pub(crate) rows_list: ListState,
    columns_scroll: ScrollHandle,
    selection: Selection,
    menu: Option<Menu>,
    search: Entity<InputState>,
    filter_search: Entity<InputState>,
    /// Where the filter menu opens: under the top bar's Filter, or under the filter row's token or `+`.
    filter_at: Option<FilterCat>,
    filter_in_row: bool,
    form: form::Form,
    composer: composer::Composer,
    toast: Vec<Toast>,
    pending_undo: std::collections::HashMap<String, toast::PendingUndo>,
    toasts: u64,
    /// Read only while a drag lasts.
    drag: Option<Drag>,
    tickets: Arc<Snapshot>,
    side: Side,
    _subs: Vec<Subscription>,
}

impl EventEmitter<BoardEvent> for Board {}

impl Board {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::t("Search tickets")));
        let filter_search = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::t("Add filter…")));
        let (form, mut subs) = form::Form::new(window, cx);
        let (composer, composer_subs) = composer::Composer::new(window, cx);
        subs.extend(composer_subs);
        let (launch, launch_sub) = launch::Launch::new(window, cx);
        subs.push(launch_sub);
        let (view_editor, view_sub) = views::ViewEditor::new(window, cx);
        subs.push(view_sub);
        subs.push(cx.subscribe(&search, |this, s, ev: &InputEvent, cx| {
            match ev {
                InputEvent::Change => {
                    this.filters.query = s.read(cx).value().to_string();
                    cx.emit(BoardEvent::Changed);
                }
                InputEvent::Focus => this.searching = true,
                InputEvent::Blur => this.searching = false,
                _ => return,
            }
            cx.notify();
        }));
        subs.push(cx.subscribe(&filter_search, |_, _, _: &InputEvent, cx| cx.notify()));
        Self {
            placeholder_locale: i18n::current(),
            layout: Layout::default(),
            tab: Tab::default(),
            order: Order::default(),
            show_closed: false,
            filters: Filters::default(),
            columns: Default::default(),
            hidden: 0,
            counts: Default::default(),
            busy: 0,
            asking: 0,
            shown: Vec::new(),
            away: Vec::new(),
            tucked: Default::default(),
            collapsed: Default::default(),
            unfolded: Default::default(),
            folded: Default::default(),
            props: Props::default(),
            searching: false,
            page: None,
            preview: None,
            launch,
            lists: COLS.iter().map(|_| ListState::new(0, ListAlignment::Top, px(OVERDRAW))).collect(),
            rows: Vec::new(),
            groups: groups::Groups::default(),
            view_editor,
            received: false,
            shortcuts: false,
            rows_list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            columns_scroll: ScrollHandle::new(),
            selection: Selection::default(),
            menu: None,
            search,
            filter_search,
            filter_at: None,
            filter_in_row: false,
            form,
            composer,
            toast: Vec::new(),
            pending_undo: Default::default(),
            toasts: 0,
            drag: None,
            tickets: Arc::default(),
            side: Side::default(),
            _subs: subs,
        }
    }

    fn set(&mut self, mut side: Side) {
        if let Some(detail) = side.detail.as_mut()
            && let Some(repo) = &detail.repo
        {
            detail.totals = self
                .side
                .detail
                .as_ref()
                .filter(|last| last.repo.as_ref().is_some_and(|last_repo| Arc::ptr_eq(last_repo, repo)))
                .map_or_else(|| repo.totals, |last| last.totals);
        }
        self.side = side;
    }

    fn regroup(&mut self, board: Arc<Snapshot>) {
        self.tickets = board;
        let board = &self.tickets;
        self.columns = arrange(&board.tickets, &self.filters, self.order);
        self.hidden = hidden_by(&board.tickets, &self.filters, self.tab, self.show_closed);
        self.counts = Tab::ALL.map(|tab| tab_count(&board.tickets, tab, self.show_closed));
        self.busy = busy(&board.tickets);
        self.asking = board.tickets.iter().filter(|t| column(t) == Col::NeedsYou).count();
        (self.shown, self.away) = board_cols(&self.columns, self.tab, self.show_closed, &self.tucked);
        // A ticket's height follows its content, so the lists measure afresh whenever the snapshot changes.
        for (col, (list, line)) in COLS.into_iter().zip(self.lists.iter().zip(&self.columns)) {
            let top = list.logical_scroll_top();
            list.reset(line.len() + usize::from(col == Col::Queued && !line.is_empty()));
            list.scroll_to(top);
        }
        self.rows = rows(&self.columns, self.tab, self.show_closed, &self.folded, !self.filters.any() && self.filters.query.is_empty());
        self.regroup_display();
        let top = self.rows_list.logical_scroll_top();
        self.rows_list.reset(self.rows.len());
        self.rows_list.scroll_to(top);
        let slots = self.walk_slots();
        let board = &self.tickets;
        let ids = |finished: bool| -> HashSet<&str> {
            slots.iter().filter(|s| finished || !s.col.finished()).filter_map(|s| board.tickets.get(s.index)).map(|t| t.id.as_str()).collect()
        };
        self.selection.keep(&ids(true), &ids(false));
        if self.composer_is_inline() {
            self.hide_composer();
        }
        if self.preview.as_ref().is_some_and(|p| self.ticket(&p.id).is_none()) {
            self.preview = None;
        }
    }

    /// The tickets on the page in reading order.
    fn walk_slots(&self) -> Vec<Slot> {
        if self.layout == Layout::Board && self.groups.active() {
            return self.grouped_slots();
        }
        let shown: Vec<Col> = self.shown.iter().copied().filter(|col| !self.collapsed[*col as usize]).collect();
        walk(self.layout == Layout::List, &self.rows, &shown, &self.columns)
    }

    fn reveal(&self, slot: Slot) {
        if self.layout == Layout::List {
            if let Some(ix) = self.rows.iter().position(|r| *r == Row::Ticket(slot)) {
                self.rows_list.scroll_to_reveal_item(ix);
            }
        } else if self.groups.active() {
            self.reveal_grouped(slot);
        } else {
            self.lists[slot.col as usize].scroll_to_reveal_item(slot.pos);
            if let Some(ix) = self.shown.iter().position(|c| *c == slot.col) {
                self.columns_scroll.scroll_to_item(ix);
            }
        }
    }

    fn ticket(&self, id: &str) -> Option<&Ticket> {
        self.tickets.get(id)
    }

    /// The ticket a column or list row shows, if the snapshot still has it there.
    fn shown_ticket(&self, col: Col, index: usize) -> Option<&Ticket> {
        self.tickets.tickets.get(index).filter(|t| logic::shown(t) == col)
    }

    pub(super) fn popup(&self, id: &'static str, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        popup_closing(id, width, cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(BoardEvent::CloseMenus)))
    }

    pub(super) fn agent_name(&self, provider: &str) -> String {
        self.side.labels.get(provider).cloned().unwrap_or_else(|| theme::provider_name(provider).into())
    }

    pub(super) fn repo_name(&self, folder: &str) -> String {
        self.side.projects.get(folder).map(|p| p.name.clone()).unwrap_or_default()
    }

    pub(super) fn repo_tile_for(&self, folder: &str, size: f32) -> Div {
        let mark = self.side.projects.get(folder).map_or_else(|| ui::Mark::Letters(String::new()), |p| p.mark.clone());
        ui::repo_tile(&mark, size, false)
    }

    /// `row` for picking `provider`; one pocketd didn't find is dimmed and says how to install it.
    pub(super) fn agent_row(&self, provider: &str, row: Stateful<Div>) -> Stateful<Div> {
        if self.side.installed.contains(provider) {
            return row;
        }
        let why = crate::models::not_found(provider);
        row.opacity(0.4).tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(why.clone()).build(window, cx))
    }

    fn extra(&self, t: &Ticket) -> &Extra {
        self.side.extras.get(&t.id).unwrap_or(&side::NO_EXTRA)
    }

    /// Whether the ticket was asked for last frame; scrolled past what was, it asks `Desktop`, which gathers them, for another.
    fn has_extra(&self, t: &Ticket, cx: &mut Context<Self>) -> bool {
        let found = self.side.extras.contains_key(&t.id);
        if !found {
            cx.emit(BoardEvent::WantsExtras);
        }
        found
    }

    /// The tickets the frame builds: those near each list's viewport, and the ones a menu or the page names.
    fn wanted(&self) -> Vec<usize> {
        let near = |list: &ListState, min: f32, len: usize| {
            drawn_cards(list.logical_scroll_top().item_ix, f32::from(list.viewport_bounds().size.height), OVERDRAW, min, len)
        };
        let drawn: Vec<usize> = if self.layout == Layout::List {
            drawn_rows(&self.rows, near(&self.rows_list, MIN_ROW_HEIGHT, self.rows.len()))
        } else if self.groups.active() {
            self.wanted_grouped()
        } else {
            self.shown
                .iter()
                .filter(|&&col| !self.collapsed[col as usize])
                .flat_map(|&col| {
                    let line = &self.columns[col as usize];
                    line[near(&self.lists[col as usize], MIN_CARD_HEIGHT, line.len())].iter().copied()
                })
                .collect()
        };
        let menu = match &self.menu {
            Some(Menu::Card { id, .. } | Menu::Status { id, .. } | Menu::AskBot { id, .. }) => Some(id.as_str()),
            _ => None,
        };
        let page = self.page.as_ref().and(self.form.picks.values.id.as_deref());
        let preview = self.preview.as_ref().map(|p| p.id.as_str());
        let named = menu.into_iter().chain(page).chain(preview).filter_map(|id| self.tickets.tickets.iter().position(|t| t.id == id));
        let mut wanted: Vec<usize> = drawn.into_iter().chain(named).collect();
        wanted.sort_unstable();
        wanted.dedup();
        wanted
    }

    fn named(&self, wanted: &[usize]) -> HashSet<String> {
        let tickets = wanted.iter().filter_map(|&i| self.tickets.tickets.get(i)).map(|t| t.folder.clone());
        tickets
            .chain(self.filters.project.values.iter().cloned())
            .chain([self.composer.picks.values.folder.clone(), self.form.picks.values.folder.clone()])
            .collect()
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some() || self.launch.menu_open()
    }

    pub(crate) fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    pub(crate) fn close_menu(&mut self) {
        self.menu = None;
        self.groups.close_choices();
        self.launch.close_menu();
    }

    pub(crate) fn toggle_menu(&mut self, menu: Menu, was: Option<Menu>) {
        self.menu = (was.as_ref() != Some(&menu)).then_some(menu);
    }

    pub(crate) fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
    }

    pub(crate) fn apply_filters(&mut self, filters: impl FnOnce(String) -> Filters) {
        self.filters = filters(std::mem::take(&mut self.filters.query));
        self.tab = Tab::All;
    }

    pub(crate) fn has_page(&self) -> bool {
        self.page.is_some()
    }

    pub(crate) fn close_page(&mut self) {
        self.page = None;
    }

    pub(crate) fn cursor(&self) -> Option<String> {
        self.selection.cursor.clone()
    }

    pub(crate) fn toggle_picked(&mut self, id: &str) {
        self.selection.toggle(id);
    }

    pub(crate) fn composer_folder(&self) -> &str {
        &self.composer.picks.values.folder
    }

    pub(crate) fn page_folder(&self) -> &str {
        &self.form.picks.values.folder
    }

    pub(crate) fn page_ticket_id(&self) -> Option<String> {
        self.form.picks.values.id.clone()
    }

    pub(crate) fn page_ticket_moved_back(&mut self) {
        self.form.picks.values.state = Some(State::Todo);
    }

    pub(crate) fn escape(&self, window: &Window, cx: &App) -> Escape {
        let fields = [
            self.composer.title.focus_handle(cx),
            self.composer.description.focus_handle(cx),
            self.form.title.focus_handle(cx),
            self.form.prompt.focus_handle(cx),
            self.search.focus_handle(cx),
        ];
        let typing = fields.iter().any(|field| field.is_focused(window));
        let sheet = self.sheet_open() && !self.search.focus_handle(cx).is_focused(window);
        escape(self.page.is_some(), sheet, self.searching, typing, !self.selection.picked.is_empty())
    }

    fn keys_free(&self, root_focused: bool, window: &Window, cx: &App) -> bool {
        // A field keeps the keyboard's focus after what held it closes: the filter menu's search, a ticket page that went away.
        let stranded =
            self.detail_ticket_id().is_none() && (self.form.title.focus_handle(cx).is_focused(window) || self.form.prompt.focus_handle(cx).is_focused(window));
        stranded || root_focused || self.filter_search.focus_handle(cx).is_focused(window)
    }

    pub(crate) fn show(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = Some(menu);
        cx.notify();
    }

    fn clear_picks(&mut self, cx: &mut Context<Self>) {
        self.selection.picked.clear();
        cx.notify();
    }

    fn open_page(&mut self, t: &Ticket, window: &mut Window, cx: &mut Context<Self>) -> String {
        self.preview = None;
        self.page = Some(page_ids(&self.tickets.tickets, &self.columns));
        self.form.load(t, window, cx);
        t.folder.clone()
    }

    /// Keeps the open page's steps current. When its ticket started or went away, there is no page left to show: the page closes, and the edits it never saved come back to send.
    fn keep_page(&mut self) -> Option<Option<TicketDraft>> {
        self.page.as_ref()?;
        let v = &self.form.picks.values;
        let t = v.id.as_deref().and_then(|id| self.tickets.get(id));
        if t.is_some_and(|t| column(t).lifts()) {
            self.page = Some(page_ids(&self.tickets.tickets, &self.columns));
            return None;
        }
        let draft = t.and_then(|t| values::late_save(v, t));
        self.preview = t.map(|ticket| preview::Preview { id: ticket.id.clone(), full: true });
        self.page = None;
        Some(draft)
    }
}

impl Desktop {
    pub(crate) fn board_projects(&self, cx: &App) -> Vec<String> {
        self.store.without_scratch(self.projects(cx))
    }

    pub(crate) fn show_ticket_on_board(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_board(window, cx);
        self.open_ticket_detail(id, window, cx);
    }

    pub(crate) fn open_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.agents.board_offered() {
            return;
        }
        self.close_menus(cx);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        self.screen = Screen::Board;
        self.board.update(cx, |b, _| b.reset_board_overlays());
        let layout = if self.store.board_list { Layout::List } else { Layout::Board };
        self.board.update(cx, |b, _| b.set_layout(layout));
        self.aim_board_composer(cx);
        if self.board.read(cx).has_page() {
            self.leave_ticket_page(window, cx);
        }
        self.show_board_activity(window, cx);
        self.board_changed(cx);
        window.focus(&self.root, cx);
        self.board.update(cx, |b, cx| {
            if b.received && b.tickets.tickets.is_empty() {
                b.focus_composer(window, cx);
            }
        });
        cx.notify();
    }

    /// Off the screen nothing reads the columns; opening it regroups.
    pub(crate) fn board_changed(&mut self, cx: &mut App) {
        if self.screen == Screen::Board {
            let tickets = Arc::clone(&self.agents.board);
            self.board.update(cx, |b, _| b.regroup(tickets));
            self.refresh_view_counts(cx);
            self.drop_stale_ticket_page(cx);
        }
    }

    pub(crate) fn board_received(&mut self, cx: &mut App) {
        self.board.update(cx, |b, _| b.received = true);
        self.board_changed(cx);
        if self.screen == Screen::Board {
            self.board.update(cx, |b, cx| b.settle_board_undo(cx));
        }
    }

    fn drop_stale_ticket_page(&mut self, cx: &mut App) {
        let Some(late) = self.board.update(cx, |b, _| b.keep_page()) else { return };
        if let Some(draft) = late {
            self.outbox.local.board_save(draft, false);
        }
        self.close_menus(cx);
    }

    pub(crate) fn leave_unoffered_board(&mut self) {
        if self.screen == Screen::Board && !self.agents.board_offered() {
            self.screen = Screen::Sessions;
        }
    }

    pub(crate) fn escape_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.read(cx).shortcuts {
            return self.board.update(cx, |b, cx| b.set_shortcuts(false, cx));
        }
        if self.board.read(cx).launch.open() {
            return self.finish_review(false, window, cx);
        }
        if self.board.read(cx).preview.is_some() && !self.board.read(cx).sheet_open() {
            return self.leave_ticket_page(window, cx);
        }
        match self.board.read(cx).escape(window, cx) {
            Escape::LeavePage => self.leave_ticket_page(window, cx),
            Escape::CloseSearch => self.board.update(cx, |b, cx| b.set_search(false, window, cx)),
            Escape::LeaveField => {
                window.focus(&self.root, cx);
                cx.notify();
            }
            Escape::ClearPicks => self.board.update(cx, |b, cx| b.clear_picks(cx)),
            Escape::CloseComposer => self.board.update(cx, |b, cx| b.close_composer(cx)),
            Escape::LeaveBoard => self.leave_board(window, cx),
        }
    }

    pub(crate) fn leave_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.read(cx).detail_ticket_id().is_some() {
            self.leave_ticket_page(window, cx);
        }
        self.board.update(cx, |b, _| b.reset_board_overlays());
        self.screen = Screen::Sessions;
        cx.notify();
    }

    /// The Board's keys, unless a field has the keyboard.
    pub(crate) fn board_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.board.read(cx).menu, Some(Menu::Status { .. }))
            && self.board.read(cx).filter_search.read(cx).value().is_empty()
            && !key.modifiers.modified()
            && let Ok(index @ 1..=8) = key.key.parse::<usize>()
        {
            self.board.update(cx, |b, cx| b.pick_status(index - 1, cx));
            return true;
        }
        if self.detail_key(key, window, cx) {
            return true;
        }
        let command = key.modifiers == Modifiers::command();
        let b = self.board.read(cx);
        let free = b.keys_free(self.root.is_focused(window), window, cx) && !b.sheet_open();
        if b.shortcuts {
            if key.key == "?" || (key.key == "/" && key.modifiers.shift) {
                self.board.update(cx, |b, cx| b.set_shortcuts(false, cx));
                return true;
            }
            return false;
        }
        if self.screen != Screen::Board || self.overlay.is_some() || b.menu_open() || b.launch.open() || !free {
            return false;
        }
        if key.key == "?" || (key.key == "/" && key.modifiers.shift && key.modifiers.number_of_modifiers() == 1) {
            self.board.update(cx, |b, cx| b.set_shortcuts(true, cx));
            return true;
        }
        if command && key.key == "z" {
            return self.board.update(cx, |b, cx| b.undo_latest_toast(cx));
        }
        if b.preview.as_ref().is_some_and(|p| p.full) {
            return false;
        }
        if key.modifiers.shift && key.modifiers.number_of_modifiers() == 1 && matches!(key.key.as_str(), "j" | "k") {
            let delta = if key.key == "j" { 1 } else { -1 };
            self.board.update(cx, |b, cx| b.extend_selection(delta, cx));
            return true;
        }
        if !command && key.modifiers.modified() {
            return false;
        }
        let on_page = b.has_page();
        match board_key(&key.key, command, on_page) {
            Some(Key::Compose) => self.board.update(cx, |b, cx| b.focus_composer(window, cx)),
            Some(Key::Search) => self.board.update(cx, |b, cx| b.set_search(true, window, cx)),
            Some(Key::Filter) => {
                self.board.update(cx, |b, _| b.filter_in_row = false);
                self.open_filter_menu(None, window, cx)
            }
            Some(Key::Next) => self.step_board(1, window, cx),
            Some(Key::Previous) => self.step_board(-1, window, cx),
            Some(Key::Open) => {
                if let Some(id) = self.board.read(cx).cursor() {
                    self.open_ticket_detail(&id, window, cx);
                }
            }
            Some(Key::Peek) => {
                if let Some(id) = self.board.read(cx).cursor() {
                    self.peek_ticket(id, window, cx);
                }
            }
            Some(Key::Pick) => self.board.update(cx, |b, cx| b.pick_cursor(cx)),
            Some(Key::PickAll) => self.board.update(cx, |b, cx| b.pick_all(cx)),
            Some(Key::Menu(action)) => self.board.update(cx, |b, cx| b.cursor_menu(action, cx)),
            None => return false,
        }
        true
    }

    fn open_filter_menu(&mut self, cat: Option<FilterCat>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.board.update(cx, |b, cx| b.open_filter(cat, window, cx));
    }

    fn step_board(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.read(cx).has_page() {
            if let Some(next) = self.board.read(cx).stepped_page(delta) {
                self.edit_ticket(&next, window, cx);
            }
            return;
        }
        self.board.update(cx, |b, cx| b.step(delta, cx));
    }

    pub(crate) fn ticket(&self, id: &str) -> Option<&Ticket> {
        self.agents.board.get(id)
    }

    /// The ticket's Worktree as git lists it; `None` once it is gone.
    fn board_tree(&self, t: &Ticket) -> Option<&git::Worktree> {
        self.worktrees.get(&t.folder)?.iter().find(|w| !t.worktree.is_empty() && w.path == t.worktree)
    }

    fn ticket_reach(&self, t: &Ticket) -> logic::Reach {
        logic::Reach { session: self.agents.get(&t.agent_id).is_some(), tree: self.board_tree(t).is_some() }
    }

    fn open_ticket(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.ticket(id).cloned() else { return };
        match opens(&t, self.ticket_reach(&t)) {
            Some(Opens::Edit) => self.edit_ticket(id, window, cx),
            Some(Opens::Session) => self.focus_agent(&t.agent_id, window, cx),
            Some(Opens::Worktree) => self.select_tree(t.folder, Some(t.worktree), cx),
            None => {}
        }
    }

    fn close_tickets(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let name = ids
            .first()
            .and_then(|id| self.ticket(id))
            .map(|ticket| ticket_key(&self.repo_name(&ticket.folder), ticket.number).unwrap_or_else(|| ticket.title.clone()))
            .unwrap_or_default();
        let message = closed_note(&name, ids.len());
        for id in &ids {
            self.outbox.local.board_close(id);
        }
        self.board.update(cx, |b, cx| b.toast(message, ids, cx));
    }

    fn run_action(&mut self, action: Action, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        let Some(t) = self.ticket(id).cloned() else { return };
        match action {
            Action::Start | Action::StartAgain => self.review_existing_tickets(&[id.to_string()], window, cx),
            Action::Edit => self.edit_ticket(id, window, cx),
            Action::Delete => self.ask_delete_ticket(id.to_string(), window, cx),
            Action::MoveBack => self.move_board_ticket(id, State::Todo, None, cx),
            Action::Open => self.open_ticket(id, window, cx),
            Action::CopyBranch => {
                if let Some(branch) = self.board_tree(&t).map(|w| w.branch.clone()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(branch.clone()));
                    self.board.update(cx, |b, cx| b.toast(i18n::tf("Copied {}", &[&branch]), Vec::new(), cx));
                }
            }
            Action::Close => self.close_tickets(vec![id.to_string()], cx),
            Action::Restore => self.outbox.local.board_reopen(id),
            Action::DeleteWorktree => self.ask_delete_worktree(t.folder, t.worktree, cx),
            Action::Stop => {
                if let Some(terminal) = self.agents.get(&t.agent_id).map(|a| a.terminal_id.clone()) {
                    self.close_pane(&terminal, cx);
                }
            }
            Action::Queue => self.move_board_ticket(id, State::Queued, None, cx),
            Action::CreatePr => {
                self.open_ticket(id, window, cx);
                self.open_pr_composer(window, cx);
            }
            Action::Select | Action::Deselect => self.board.update(cx, |b, _| b.toggle_picked(id)),
            Action::Priority | Action::Labels | Action::Agent | Action::Project | Action::AskBot | Action::SetStatus | Action::Separator => {}
        }
        cx.notify();
    }

    /// Hands the ticket to the bot; a refusal comes back as an error toast.
    fn ask_bot(&mut self, ticket: &str, bot: &str, cx: &mut Context<Self>) {
        self.close_menus(cx);
        let (Some(t), Some(b)) = (self.ticket(ticket), self.agents.bots.bot(bot)) else { return };
        let message = logic::handed_note(t.number, &b.name);
        self.outbox.local.bot_ticket_hand(bot, ticket);
        self.board.update(cx, |b, cx| b.toast(message, Vec::new(), cx));
    }

    fn ask_delete_ticket(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.hold_confirm(Confirm::DeleteTicket(id), cx);
        self.open(Overlay::Confirm, window, cx);
    }

    pub(crate) fn delete_ticket(&mut self, id: &str) {
        self.outbox.local.board_delete(id);
    }

    pub(crate) fn delete_ticket_title(&self, id: &str) -> String {
        self.ticket(id).map_or_else(|| i18n::t("this ticket").to_string(), |t| t.title.clone())
    }

    pub(crate) fn on_board_event(&mut self, _: &Entity<Board>, ev: &BoardEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            BoardEvent::Changed => self.board_changed(cx),
            BoardEvent::WantsExtras => {}
            BoardEvent::Filtered => {
                self.board_changed(cx);
                self.aim_board_composer(cx);
            }
            BoardEvent::OpenMenu(menu) => {
                self.close_menus(cx);
                self.board.update(cx, |b, cx| {
                    if matches!(menu, Menu::Status { .. }) {
                        b.focus_menu_search(i18n::t("Change status…"), window, cx);
                    } else if menu.picks_labels() {
                        b.focus_menu_search(i18n::t("Change labels…"), window, cx);
                    }
                    b.show(menu.clone(), cx);
                });
            }
            BoardEvent::ToggleMenu(menu) => {
                let was = self.board.read(cx).menu().cloned();
                self.close_menus(cx);
                self.board.update(cx, |b, cx| {
                    b.toggle_menu(menu.clone(), was);
                    if b.menu().is_some_and(Menu::picks_labels) {
                        b.focus_menu_search(i18n::t("Change labels…"), window, cx);
                    }
                });
            }
            BoardEvent::Send(Message::Label(name)) => self.add_board_label(name, cx),
            BoardEvent::CloseMenus => _ = self.close_menus(cx),
            BoardEvent::OpenFilter(cat) => self.open_filter_menu(*cat, window, cx),
            BoardEvent::FocusRoot => window.focus(&self.root, cx),
            BoardEvent::Send(Message::Move { id, to, before }) => self.move_board_ticket(id, *to, before.as_deref(), cx),
            BoardEvent::Send(message) => message.send_to(&self.outbox.local),
            BoardEvent::Layout(layout) => {
                self.store.board_list = *layout == Layout::List;
                self.store.save();
                self.board_changed(cx);
            }
            BoardEvent::Peek(id) => self.peek_ticket(id.clone(), window, cx),
            BoardEvent::Open(id) => self.open_ticket_detail(id, window, cx),
            BoardEvent::Action { action, id } => self.run_action(*action, id, window, cx),
            BoardEvent::AskBot { ticket, bot } => self.ask_bot(ticket, bot, cx),
            BoardEvent::Pick { id, col } => {
                self.outbox.local.board_pick(id, col.key());
                self.close_menus(cx);
            }
            BoardEvent::Close(ids) => self.close_tickets(ids.clone(), cx),
            BoardEvent::Undo(undo) => self.undo_board_change(undo, window, cx),
            BoardEvent::SetProps { ids, change } => self.set_tickets_props(ids, change, cx),
            BoardEvent::Answer { request, decision } => self.answer_pending(request, *decision, cx),
            BoardEvent::Create(submit) => self.create_ticket(*submit, window, cx),
            BoardEvent::Review(ids) => self.review_existing_tickets(ids, window, cx),
            BoardEvent::LaunchModels(provider) => self.load_models_of(provider, cx),
            BoardEvent::DetachReviewTicket(index) => self.detach_review_ticket(*index, window, cx),
            BoardEvent::FinishReview(send) => self.finish_review(*send, window, cx),
            BoardEvent::LoadBranches { surface, folder } => self.load_ticket_branches(*surface, folder.clone(), cx),
            BoardEvent::MovePageBack => self.move_page_ticket_back(cx),
            BoardEvent::SavePage => self.save_ticket_page(cx),
            BoardEvent::Comment => self.post_board_comment(cx),
            BoardEvent::AttachCommentFiles => self.pick_board_comment_files(window, cx),
            BoardEvent::DownloadCommentFile { ticket, file } => self.outbox.local.board_comment_file(ticket, *file),
            BoardEvent::PreviewCommentAttachment(path) => self.preview_board_comment_attachment(path.clone(), cx),
            BoardEvent::SaveCommentAttachment(path) => self.save_board_comment_attachment(path.clone(), cx),
            BoardEvent::Detail(event) => self.on_detail_event(event, window, cx),
            BoardEvent::OpenViewEditor { edit, at } => self.open_view_editor(*edit, *at, window, cx),
            BoardEvent::SaveView { edit, update } => self.save_board_view(*edit, *update, cx),
            BoardEvent::ApplyView(i) => self.apply_board_view(*i, cx),
            BoardEvent::RemoveView(i) => self.remove_board_view(*i, cx),
        }
        cx.notify();
    }

    pub(crate) fn board_side(&self, cx: &App) -> Side {
        let b = self.board.read(cx);
        let wanted = b.wanted();
        let folders = b.named(&wanted);
        let extras = wanted
            .iter()
            .filter_map(|&i| b.tickets.tickets.get(i))
            .map(|t| {
                let ask = self.agents.pending.iter().find(|p| p.agent_id == t.agent_id);
                let extra = Extra {
                    reach: self.ticket_reach(t),
                    key: ticket_key(&self.repo_name(&t.folder), t.number),
                    activity: self.agents.get(&t.agent_id).map(|a| a.activity.clone()),
                    asking: ask.map(|p| p.ask()),
                    answer: self.card_ask(&t.agent_id).map(|p| p.request_id.clone()),
                    question: ask.is_some_and(|p| p.tool_name == "AskUserQuestion" && !self.agents.observe_only()),
                    pr: self.prs.get(&t.worktree).map(|pr| Pr {
                        glyph: pr_glyph(pr),
                        number: pr.number,
                        green: pr.checks.failed == 0 && pr.checks.pending == 0 && pr.checks.passed > 0,
                    }),
                    diff: self.repos.get(&t.worktree).filter(|r| !r.files.is_empty()).map(|r| r.totals),
                    filer: Filer::of(t, &self.agents.bots.bots),
                    branch: self.board_tree(t).map(|tree| tree.branch.clone()),
                };
                (t.id.clone(), extra)
            })
            .collect();
        let pickable = self.board_projects(cx);
        let projects = folders
            .into_iter()
            .chain(pickable.iter().cloned())
            .map(|folder| {
                let name = self.repo_name(&folder);
                let mark = self.project_mark(&folder, crate::util::initials(&name));
                (folder, Project { name, mark })
            })
            .collect();
        let views = &self.store.board_views;
        let bots = if self.agents.bots_v2_offered() { self.agents.bots.bots.as_slice() } else { &[] };
        Side {
            extras,
            pickable,
            projects,
            labels: self.store.agents.providers.keys().filter_map(|p| Some((p.clone(), self.store.agents.label(p)?))).collect(),
            installed: agents::providers::IDS.into_iter().filter(|p| self.installed(p)).collect(),
            offered: self.offered(),
            bots: bots.iter().map(|b| BotChoice { id: b.id.clone(), name: b.name.clone(), face: Face::decode(&b.avatar), paused: b.paused }).collect(),
            views: views.iter().map(|v| v.name.clone()).collect(),
            view_on: b.active_view().or_else(|| views.iter().position(|v| views::view_is_on(v, &b.filters, b.tab))),
            can_save_view: views::can_save_view(views, &b.filters),
            composer_repo: self.folder_is_repo(&b.composer.picks.values.folder),
            pick_offered: self.agents.board_pick_offered(),
            detail: self.board_detail(b.detail_ticket_id()),
        }
    }

    pub(crate) fn board_start_hook(cx: &mut Context<Self>) -> Subscription {
        let desktop = cx.entity().downgrade();
        cx.intercept_keystrokes(move |ev, window, cx| {
            if desktop.update(cx, |d, cx| d.board_input_key(&ev.keystroke, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        })
    }

    fn board_input_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let b = self.board.read(cx);
        if self.screen != Screen::Board || self.overlay.is_some() || b.menu.is_some() {
            return false;
        }
        let command_enter = key.key == "enter" && key.modifiers.secondary(cx) && key.modifiers.number_of_modifiers() == 1 + u8::from(key.modifiers.shift);
        if b.launch.open() {
            return self.board.update(cx, |b, cx| b.launch_key(key, window, cx));
        }
        if self.detail_key(key, window, cx) {
            return true;
        }
        let b = self.board.read(cx);
        if b.page.is_some() {
            if command_enter {
                self.start_from_page(key.modifiers.shift, window, cx);
            }
            return command_enter;
        }
        let composer_visible = b.sheet_open() || b.composer_is_inline();
        if composer_visible && self.board.update(cx, |b, cx| b.composer_key(key, window, cx)) {
            return true;
        }
        let b = self.board.read(cx);
        if !command_enter || b.sheet_open() || !b.keys_free(self.root.is_focused(window), window, cx) {
            return false;
        }
        let mut ids = b.bulk_ids(Action::Start);
        if ids.is_empty() {
            ids.extend(b.preview.as_ref().map(|p| p.id.clone()).or_else(|| b.cursor()));
        }
        if ids.is_empty() {
            return false;
        }
        if key.modifiers.shift {
            for id in ids {
                self.start_board_ticket_now(&id, window, cx);
            }
        } else {
            self.review_existing_tickets(&ids, window, cx);
        }
        true
    }

    fn start_board_ticket_now(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ticket) = self.ticket(id) else { return };
        if ticket.state == State::Queued {
            self.on_detail_event(&preview::DetailEvent::StartQueued(id.to_string()), window, cx);
        } else if ticket.state == State::Todo || logic::actions(ticket, self.ticket_reach(ticket)).contains(&Action::StartAgain) {
            self.outbox.local.board_start(id);
        }
    }
}
