use super::groups::Grouping;
use super::logic::{Action, COLS, Choice, Col, Order, Tab, actions, column, ticket_key};
use super::{Board, Layout};
use crate::desktop::Desktop;
use crate::palette::{Entry, matches};
use agents::tickets::State;
use gpui_kit::*;
use theme::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Command {
    New,
    Layout(Layout),
    Status(Col),
    Agent(String),
    Project(String),
    Group(Grouping),
    Order(Order),
    Closed,
    Clear,
    IncreaseLimit,
    Help,
    Theme,
    Peek(String),
    Action(Action, String),
    StartNow(String),
}

const NAVIGATE: &[(&str, &str)] = &[
    ("Next / previous ticket", "J / K"),
    ("Open ticket beside Board", "Space"),
    ("Open full page", "↵"),
    ("Close / clear selection", "Esc"),
    ("Command palette", "⌘ K"),
    ("Search", "/"),
    ("Search", "⌘ F"),
];
const SELECTION: &[(&str, &str)] =
    &[("Select ticket", "X"), ("Extend selection", "⇧ J / ⇧ K"), ("Select a range", "⇧ Click"), ("Select all", "⌘ A"), ("Undo last change", "⌘ Z")];
const VIEW: &[(&str, &str)] = &[("Filter", "F"), ("This sheet", "?")];
const TICKETS: &[(&str, &str)] = &[
    ("New ticket", "N"),
    ("Add to To do (in title)", "↵"),
    ("Add to To do (in description)", "⌥ ↵"),
    ("Start… · opens New session", "⌘ ↵"),
    ("Start now · skips New session", "⇧ ⌘ ↵"),
    ("Title → description", "Tab"),
    ("Status", "S"),
    ("Priority", "P"),
    ("Labels", "L"),
    ("Agent", "A"),
];
const SESSION: &[(&str, &str)] = &[("Send", "↵"), ("New line", "⇧ ↵"), ("Back", "Esc")];

fn shortcut_group(title: &'static str, rows: &'static [(&'static str, &'static str)]) -> Div {
    div().flex().flex_col().child(div().py(px(8.)).text_size(px(12.)).text_color(TEXT_3).child(i18n::t(title))).children(rows.iter().map(|(caption, keys)| {
        div()
            .h(px(30.))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .border_b_1()
            .border_color(HAIRLINE)
            .child(div().min_w_0().text_size(px(13.)).text_color(TEXT_BODY).truncate().child(i18n::t(caption)))
            .child(ui::kbd(keys))
    }))
}

impl Board {
    pub(super) fn mark_search(&self, text: &str) -> StyledText {
        let words = self.filters.query.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>();
        let mark = HighlightStyle { background_color: Some(theme::SELECTION.into()), color: Some(TEXT.into()), ..Default::default() };
        let ranges = crate::palette::runs(text, &words);
        StyledText::new(text.to_string()).with_highlights(ranges.into_iter().map(|range| (range, mark)))
    }

    pub(super) fn set_shortcuts(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.shortcuts = shown;
        if !shown {
            cx.emit(super::BoardEvent::FocusRoot);
        }
        cx.notify();
    }

    pub(super) fn shortcut_sheet(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.shortcuts.then(|| {
            let close = ui::icon_button_sized("board-shortcuts-close", "x", 26., TEXT_3)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_shortcuts(false, cx)));
            let top = div()
                .h(px(48.))
                .px(px(16.))
                .flex()
                .items_center()
                .justify_between()
                .flex_none()
                .border_b_1()
                .border_color(HAIRLINE)
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(i18n::t("Keyboard shortcuts"))
                .child(close);
            let column = || div().flex_1().min_w_0().flex().flex_col();
            let main = div()
                .id("board-shortcuts-content")
                .min_h_0()
                .overflow_y_scroll()
                .px(px(16.))
                .pb(px(16.))
                .pt(px(10.))
                .flex()
                .gap(px(26.))
                .child(
                    column()
                        .child(shortcut_group("Navigate", NAVIGATE))
                        .child(div().h(px(124.)))
                        .child(shortcut_group("Selection", SELECTION))
                        .child(shortcut_group("View", VIEW)),
                )
                .child(column().child(shortcut_group("Tickets", TICKETS)).child(shortcut_group("New session", SESSION)));
            let sheet = div()
                .w_full()
                .max_w(px(640.))
                .max_h(relative(1.))
                .flex()
                .flex_col()
                .min_h_0()
                .rounded(px(R_DIALOG))
                .bg(POPOVER)
                .shadow(vec![ui::ring(SEPARATOR, 0.5), ui::shadow(rgba(0x00000070), 24., 60.)])
                .overflow_hidden()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(top)
                .child(main);
            ui::scrim("board-shortcuts")
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.set_shortcuts(false, cx)))
                .child(div().absolute().top(relative(0.12)).left_0().right_0().bottom(px(16.)).px(px(16.)).flex().justify_center().items_start().child(sheet))
        })
    }
}

impl Desktop {
    pub(crate) fn board_commands(&self, words: &[String], tickets: bool, cx: &App) -> Vec<(&'static str, Vec<Entry>)> {
        let board = self.board.read(cx);
        let layout = if board.layout == Layout::Board { Layout::List } else { Layout::Board };
        let (layout_label, layout_icon) = if layout == Layout::Board { ("Switch to Board", "blocks") } else { ("Switch to List", "list") };
        let closed = if board.show_closed { "Hide closed tickets" } else { "Show closed tickets" };
        let dark = theme::dark(cx.window_appearance());
        let named = |command: Command, english: &str, icon: &'static str| Entry::board(command, i18n::t(english), icon, "").also(english);
        let mut choices = vec![
            named(Command::New, "New ticket", "plus"),
            named(Command::Layout(layout), layout_label, layout_icon),
            named(Command::Status(Col::NeedsYou), "Filter by Needs you", "status-needs"),
            named(Command::Help, "Keyboard shortcuts", "keyboard"),
            named(Command::Closed, closed, "status-closed"),
        ];
        let mut found = Vec::new();
        if !words.is_empty() {
            choices.extend(COLS.into_iter().filter(|col| *col != Col::NeedsYou).map(|col| {
                Entry::board(Command::Status(col), i18n::tf("Filter by {}", &[i18n::t(col.name())]), "filter", "").also(format!("Filter by {}", col.name()))
            }));
            choices.extend(board.side.labels.iter().map(|(id, label)| {
                Entry::board(Command::Agent(id.clone()), i18n::tf("Filter by agent: {}", &[label]), "bot", "").also(format!("Filter by agent: {label}"))
            }));
            choices.extend(board.side.projects.iter().map(|(id, project)| {
                Entry::board(Command::Project(id.clone()), i18n::tf("Filter by project: {}", &[&project.name]), "folder", "")
                    .also(format!("Filter by project: {}", project.name))
            }));
            choices.extend(
                [
                    (Grouping::Status, "Group by status"),
                    (Grouping::Project, "Group by project"),
                    (Grouping::Agent, "Group by agent"),
                    (Grouping::Priority, "Group by priority"),
                    (Grouping::None, "Remove grouping"),
                ]
                .into_iter()
                .map(|(group, label)| named(Command::Group(group), label, "blocks")),
            );
            choices.extend(
                [
                    (Order::Activity, "Order by updated"),
                    (Order::Created, "Order by created"),
                    (Order::Priority, "Order by priority"),
                    (Order::Name, "Order by name"),
                ]
                .into_iter()
                .map(|(order, label)| named(Command::Order(order), label, "sliders")),
            );
            if board.filters.any() {
                choices.push(named(Command::Clear, "Clear filters", "x"));
            }
            if board.tickets.limit < 12 {
                choices.push(
                    Entry::board(
                        Command::IncreaseLimit,
                        i18n::t("Work on more at once"),
                        "bolt",
                        format!("{} → {}", board.tickets.limit, board.tickets.limit + 1),
                    )
                    .also("Work on more at once"),
                );
            }
            choices.push(named(Command::Theme, if dark { "Switch to light theme" } else { "Switch to dark theme" }, "appearance"));
            choices.retain(|entry| entry.matches(words));
        }
        let current = if words.is_empty() {
            board
                .tickets
                .tickets
                .iter()
                .filter(|t| column(t) == Col::NeedsYou)
                .chain(board.tickets.tickets.iter().filter(|t| column(t) == Col::Working))
                .take(5)
                .collect::<Vec<_>>()
        } else {
            board.tickets.tickets.iter().collect()
        };
        let said = |english: &str, fields: &[&str]| {
            [english, i18n::t(english)].into_iter().any(|name| {
                let lower = name.to_lowercase();
                words.iter().any(|word| lower.contains(word)) && matches(words, &[&[name][..], fields].concat())
            })
        };
        for ticket in current {
            let id = &ticket.id;
            let key = ticket_key(&self.repo_name(&ticket.folder), ticket.number).unwrap_or_default();
            if tickets && found.len() < 8 && matches(words, &[&key, &ticket.title, &ticket.base, &ticket.prompt]) {
                found.push(Entry::board(
                    Command::Peek(id.clone()),
                    &ticket.title,
                    "blocks",
                    format!("{key} · {}", i18n::t(super::logic::shown(ticket).name())),
                ));
            }
            if words.is_empty() || choices.len() >= 9 {
                continue;
            }
            let available = actions(ticket, self.ticket_reach(ticket));
            for (action, verb, icon) in [
                (Action::Start, "Start", "play"),
                (Action::StartAgain, "Start again", "reload"),
                (Action::CreatePr, "Create PR for", "pull-request"),
                (Action::Stop, "Stop agent on", "stop"),
                (Action::CopyBranch, "Copy branch of", "copy"),
                (Action::Close, "Close", "status-closed"),
                (Action::Restore, "Restore", "reload"),
            ] {
                if available.contains(&action) && said(verb, &[&key, &ticket.title, &ticket.number.to_string()]) {
                    let verb = i18n::t(verb);
                    choices.push(Entry::board(Command::Action(action, id.clone()), format!("{verb} {key}"), icon, &ticket.title));
                }
            }
            if (matches!(ticket.state, State::Todo | State::Queued) || available.contains(&Action::StartAgain))
                && said("Start now", &[&key, &ticket.title, &ticket.number.to_string()])
            {
                choices.push(Entry::board(Command::StartNow(id.clone()), i18n::tf("Start now: {}", &[&key]), "bolt", &ticket.title));
            }
            if said("Answer", &[&key, &ticket.title])
                && self.agents.pending.iter().any(|ask| ask.agent_id == ticket.agent_id && ask.tool_name == "AskUserQuestion")
            {
                choices.push(Entry::board(Command::Peek(id.clone()), i18n::tf("Answer {}", &[&key]), "reply", &ticket.title));
            }
        }
        choices.truncate(9);
        let label = i18n::t(if words.is_empty() { "Needs you" } else { "Tickets" });
        [(i18n::t("Actions"), choices), (label, found)].into_iter().filter(|(_, rows)| !rows.is_empty()).collect()
    }

    pub(crate) fn run_board_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.root, cx);
        match command {
            Command::Layout(layout) => {
                self.board.update(cx, |b, _| b.set_layout(layout));
                self.store.board_list = layout == Layout::List;
                self.store.save();
            }
            Command::Status(col) => self.board.update(cx, |b, _| {
                b.tab = Tab::All;
                b.show_closed |= col == Col::Closed;
                b.filters.status = Choice { values: vec![col], not: false };
            }),
            Command::Agent(agent) => self.board.update(cx, |b, _| {
                b.tab = Tab::All;
                b.filters.agent = Choice { values: vec![agent], not: false };
            }),
            Command::Project(project) => self.board.update(cx, |b, _| {
                b.tab = Tab::All;
                b.filters.project = Choice { values: vec![project], not: false };
            }),
            Command::Group(group) => self.board.update(cx, |b, cx| b.set_grouping(group, cx)),
            Command::Order(order) => self.board.update(cx, |b, _| b.order = order),
            Command::Closed => self.board.update(cx, |b, _| b.show_closed = !b.show_closed),
            Command::Clear => self.board.update(cx, |b, _| b.apply_filters(|query| super::logic::Filters { query, ..Default::default() })),
            Command::IncreaseLimit => self.outbox.local.board_limit((self.board.read(cx).tickets.limit + 1).min(12)),
            Command::New => self.board.update(cx, |b, cx| b.focus_composer(window, cx)),
            Command::Help => self.board.update(cx, |b, cx| b.set_shortcuts(true, cx)),
            Command::Theme => {
                let dark = theme::dark(window.appearance());
                let appearance = &mut self.store.appearance;
                if let Some(id) = appearance.theme.take().filter(|id| id != crate::themes::SYSTEM) {
                    if dark {
                        appearance.night = Some(id);
                    } else {
                        appearance.day = Some(id);
                    }
                }
                appearance.mode = if dark { store::Mode::Light } else { store::Mode::Dark };
                appearance.theme = Some(crate::themes::system_theme(appearance, &self.themes.custom, !dark).to_string());
                self.store.save();
                self.apply_theme(cx);
            }
            Command::Peek(id) => self.peek_ticket(id, window, cx),
            Command::Action(action, id) => self.run_action(action, &id, window, cx),
            Command::StartNow(id) => self.start_board_ticket_now(&id, window, cx),
        }
        self.board_changed(cx);
        self.aim_board_composer(cx);
        cx.notify();
    }
}
