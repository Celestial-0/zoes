use super::logic::{Action, Col, Field, PRIORITIES, action_field, change_reaches, column, menu_items, priority_name, status_actions};
use super::parts::{priority_glyph, status_glyph};
use super::side::BotChoice;
use super::values::Values;
use super::{Board, BoardEvent, Menu};
use crate::desktop::Desktop;
use crate::models::listed_agents;
use agents::tickets::{Status, Ticket};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use theme::*;

const STATUS_CHOICES: [Col; 8] = [Col::NeedsYou, Col::InReview, Col::Working, Col::Queued, Col::Todo, Col::Closed, Col::Done, Col::Merged];

/// What picking `choice` does: closing still closes; with pocketd taking picks, any other status only moves the card.
enum StatusPick {
    Act(Action),
    Show,
}

fn status_pick(current: Col, choice: Col, pick_offered: bool) -> Option<StatusPick> {
    match choice {
        Col::Closed => status_choice(current, choice).map(StatusPick::Act),
        _ if pick_offered && current != Col::Closed && current != Col::Merged => Some(StatusPick::Show),
        _ => status_choice(current, choice).map(StatusPick::Act),
    }
}

fn status_choice(current: Col, choice: Col) -> Option<Action> {
    // Picking a status only moves the ticket; starting or queueing an agent stays on Start.
    let action = match choice {
        Col::Todo => Action::MoveBack,
        Col::Closed => return change_reaches(current, Action::Close).then_some(Action::Close),
        _ => return None,
    };
    status_actions(current).contains(&action).then_some(action)
}

fn action_row(a: Action) -> Option<(&'static str, &'static str, bool)> {
    Some(match a {
        Action::Start => ("play", "Start", false),
        Action::StartAgain => ("reload", "Start again", false),
        Action::Edit => ("pencil", "Edit", false),
        Action::MoveBack => ("back", "Move back to To do", false),
        Action::Open => ("external", "Open", false),
        Action::CopyBranch => ("copy", "Copy branch name", false),
        Action::Restore => ("redo", "Restore", false),
        Action::Close => ("run-cancelled", "Close ticket", false),
        Action::Stop => ("stop", "Stop agent", false),
        Action::Queue => ("status-queued", "Move to Queued", false),
        Action::Priority => ("priority-medium", "Priority", false),
        Action::Labels => ("filter", "Labels", false),
        Action::Agent => ("bot", "Agent", false),
        Action::AskBot => ("bot", "Ask a bot", false),
        Action::Project => ("folder", "Project", false),
        Action::Select => ("check", "Select", false),
        Action::Deselect => ("x", "Deselect", false),
        Action::CreatePr => ("pull-request", "Create PR", false),
        Action::Delete => ("trash", "Delete", true),
        Action::DeleteWorktree => ("trash", "Delete worktree…", true),
        Action::Separator | Action::SetStatus => return None,
    })
}

pub(crate) enum PropChange {
    Priority(u8),
    Label { label: String, on: bool },
    Agent(String),
    Project(String),
}

impl PropChange {
    fn apply(&self, v: &mut Values) {
        match self {
            PropChange::Priority(p) => v.priority = *p,
            PropChange::Label { label, on } => v.set_label(label, *on),
            PropChange::Agent(provider) => v.provider = provider.clone(),
            PropChange::Project(folder) => v.set_folder(folder.clone()),
        }
    }
}

impl Desktop {
    /// Saves a change to each ticket, a started one taking only its priority and labels.
    pub(super) fn set_tickets_props(&mut self, ids: &[String], change: &PropChange, cx: &mut App) {
        for id in ids {
            let Some(t) = self.agents.board.get(id) else { continue };
            let mut v = Values::of(t);
            change.apply(&mut v);
            let draft = v.draft(&t.title, &t.prompt);
            self.edit_board_ticket(t, draft, cx);
            // The menu can stay open, so the next toggle must build on this one before the daemon echoes it.
            let Some(t) = Arc::make_mut(&mut self.agents.board).tickets.iter_mut().find(|t| t.id == *id) else { continue };
            (t.priority, t.labels, t.provider, t.folder, t.base) = (v.priority, v.labels, v.provider, v.folder, v.base);
        }
        self.board_changed(cx);
    }
}

impl Board {
    /// The choices for `field`, applied to every one of `ids`; a choice shows as made when all of them have it.
    fn prop_rows(&self, field: Field, ids: Vec<String>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let tickets: Vec<&Ticket> = self.tickets.tickets.iter().filter(|t| wanted.contains(t.id.as_str())).collect();
        let all = |has: &dyn Fn(&Ticket) -> bool| !tickets.is_empty() && tickets.iter().all(|t| has(t));
        let ids = Rc::new(ids);
        let change = |ids: &Rc<Vec<String>>, change: PropChange, cx: &mut Context<Self>| cx.emit(BoardEvent::SetProps { ids: ids.to_vec(), change });
        let settle = |cx: &mut Context<Self>| {
            cx.emit(BoardEvent::CloseMenus);
            cx.notify();
        };
        match field {
            Field::Priority => PRIORITIES
                .into_iter()
                .enumerate()
                .map(|(i, p)| {
                    let ids = ids.clone();
                    ui::menu_pick(("board-priority", i), priority_glyph(p), priority_name(p), all(&|t| t.priority == p))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            change(&ids, PropChange::Priority(p), cx);
                            settle(cx);
                        }))
                        .into_any_element()
                })
                .collect(),
            Field::Labels => {
                let ids = ids.clone();
                let toggle = Rc::new(move |_: &mut Self, label: String, on: bool, cx: &mut Context<Self>| change(&ids, PropChange::Label { label, on }, cx));
                self.label_rows(&|label| all(&|t| t.labels.iter().any(|l| l == label)), toggle, cx)
            }
            Field::Agent => listed_agents(&self.side.offered, tickets.first().map(|t| t.provider.as_str()).filter(|p| all(&|t| t.provider == *p)).as_slice())
                .into_iter()
                .enumerate()
                .map(|(i, provider)| {
                    let ids = ids.clone();
                    self.agent_row(
                        provider,
                        ui::menu_pick(
                            ("board-agent", i),
                            theme::provider_icon(provider, 13., TEXT_2),
                            &self.agent_name(provider),
                            all(&|t| t.provider == provider),
                        ),
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        change(&ids, PropChange::Agent(provider.to_string()), cx);
                        settle(cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            Field::Project => self
                .side
                .pickable
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, folder)| {
                    let ids = ids.clone();
                    let chosen = all(&|t| t.folder == folder);
                    let row = ui::menu_pick(("board-project", i), self.repo_tile_for(&folder, 14.), &self.repo_name(&folder), chosen);
                    row.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        change(&ids, PropChange::Project(folder.clone()), cx);
                        settle(cx);
                    }))
                    .into_any_element()
                })
                .collect(),
            Field::Base => Vec::new(),
        }
    }

    fn action_rows(&self, items: Vec<Action>, id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        items
            .into_iter()
            .enumerate()
            .map(|(i, a)| {
                let Some((name, label, danger)) = action_row(a) else { return ui::menu_divider().into_any_element() };
                let id = id.to_string();
                let row = if danger { ui::danger_row(("board-action", i), name, label) } else { ui::menu_row(("board-action", i), name, label, None) };
                let row = row.when(a == Action::AskBot, |r| r.child(icon("chevron-right", 11., TEXT_4)));
                row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.act(a, &id, cx))).into_any_element()
            })
            .collect()
    }

    /// Bots a ticket can be handed to: those not paused.
    pub(super) fn askable_bots(&self) -> impl Iterator<Item = &BotChoice> {
        self.side.bots.iter().filter(|b| !b.paused)
    }

    fn ask_rows(&self, t: &Ticket, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let what = if t.number > 0 { format!("#{}", t.number) } else { i18n::t("this ticket").to_string() };
        let note = div()
            .px(px(10.))
            .pt(px(6.))
            .pb(px(4.))
            .text_size(px(11.5))
            .line_height(px(16.))
            .text_color(TEXT_3)
            .child(i18n::tf("Hand {} to a bot. It reads the ticket, adds what it knows, then starts it.", &[&what]));
        let rows = self.askable_bots().enumerate().map(|(i, bot)| {
            let (ticket, bot_id) = (t.id.clone(), bot.id.clone());
            ui::menu_pick(("board-ask-bot", i), ui::bot_face(bot.face, 16., ui::Light::Off, false), &i18n::tf("Ask {}…", &[&bot.name]), false)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::AskBot { ticket: ticket.clone(), bot: bot_id.clone() })))
        });
        std::iter::once(note.into_any_element()).chain(rows.map(IntoElement::into_any_element)).collect()
    }

    fn status_rows(&self, t: &Ticket, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let real = column(t);
        let current = super::logic::shown(t);
        let query = self.filter_search.read(cx).value().trim().to_lowercase();
        let mut rows = vec![
            div().px(px(10.)).py(px(4.)).child(Input::new(&self.filter_search).appearance(false).p_0()).into_any_element(),
            ui::menu_divider().mx(px(0.)).into_any_element(),
        ];
        let mut section = None;
        for (i, choice) in STATUS_CHOICES.into_iter().enumerate() {
            if !choice.name().to_lowercase().contains(&query) {
                continue;
            }
            let closed = matches!(choice, Col::Closed | Col::Done | Col::Merged);
            if section != Some(closed) {
                section = Some(closed);
                rows.push(ui::menu_label(if closed { "Closed" } else { "Open" }).pt(px(8.)).into_any_element());
            }
            let selected = choice == current;
            let enabled = selected || status_pick(real, choice, self.side.pick_offered).is_some();
            let status = if selected { t.status } else { Status::None };
            let row = ui::menu_pick(("board-status-choice", i), status_glyph(choice, status), i18n::t(choice.name()), selected)
                .h(px(28.))
                .text_size(px(13.))
                .child(div().w(px(9.)).text_right().text_size(px(12.)).text_color(TEXT_3).child((i + 1).to_string()))
                .when(!enabled, |d| d.text_color(TEXT_3).cursor_default().hover(|s| s.bg(rgba(0x00000000))));
            rows.push(row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_status(i, cx))).into_any_element());
        }
        if section.is_none() {
            rows.push(ui::menu_label("No matching statuses").pb(px(7.)).into_any_element());
        }
        rows
    }

    pub(super) fn pick_status(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Menu::Status { id, .. }) = self.menu.as_ref() else { return };
        let Some(ticket) = self.ticket(id) else { return };
        let choice = STATUS_CHOICES[index];
        let real = column(ticket);
        if choice == super::logic::shown(ticket) {
            cx.emit(BoardEvent::CloseMenus);
            return;
        }
        match status_pick(real, choice, self.side.pick_offered) {
            Some(StatusPick::Act(action)) => self.act(action, &id.clone(), cx),
            Some(StatusPick::Show) => cx.emit(BoardEvent::Pick { id: id.clone(), col: choice }),
            None => {}
        }
    }

    pub(super) fn card_menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let status = matches!(self.menu, Some(Menu::Status { .. }));
        let ask = matches!(self.menu, Some(Menu::AskBot { .. }));
        let (at, rows) = match self.menu.as_ref()? {
            Menu::Card { id, at, sub } => {
                let t = self.ticket(id)?;
                let rows = match sub {
                    Some(field) => self.prop_rows(*field, vec![id.clone()], cx),
                    None => {
                        let bots = self.askable_bots().next().is_some();
                        self.action_rows(menu_items(t, self.extra(t).reach, self.selection.picked.contains(id), bots), id, cx)
                    }
                };
                (at, rows)
            }
            Menu::AskBot { id, at } => (at, self.ask_rows(self.ticket(id)?, cx)),
            Menu::Status { id, at } => (at, self.status_rows(self.ticket(id)?, cx)),
            Menu::Bulk { action: Action::SetStatus, at } => (at, self.bulk_status_rows(cx)),
            Menu::Bulk { action, at } => (at, self.prop_rows(action_field(*action)?, self.bulk_ids(*action), cx)),
            _ => return None,
        };
        (!rows.is_empty()).then(|| {
            deferred(
                anchored().position(*at).snap_to_window_with_margin(px(8.)).child(ui::menu_in(
                    "board-menu-in",
                    self.popup(
                        "board-menu",
                        if status {
                            224.
                        } else if ask {
                            260.
                        } else {
                            210.
                        },
                        cx,
                    )
                    .children(rows),
                )),
            )
            .with_priority(2)
        })
    }
}
