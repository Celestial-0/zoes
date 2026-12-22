use super::logic::ticket_key;
use super::values::Values;
use super::{Board, BoardEvent, Message};
use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use agents::Permission;
use agents::tickets::{Board as Snapshot, State, Ticket, TicketDraft};
use gpui_kit::*;
use std::time::{Duration, Instant};
use theme::*;
use ui::Variant;

const MAX_TOASTS: usize = 3;
const UNDO_PENDING_FOR: Duration = Duration::from_secs(15);

#[derive(Clone, PartialEq, Debug)]
struct Placement {
    state: State,
    before: Option<String>,
}

impl Placement {
    fn at(snapshot: &Snapshot, ticket: &Ticket) -> Self {
        let before = snapshot
            .tickets
            .iter()
            .filter(|next| next.state == ticket.state && next.order > ticket.order)
            .min_by_key(|next| next.order)
            .map(|next| next.id.clone());
        Self { state: ticket.state, before }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum UndoChange {
    Move { id: String, before: Placement, after: Placement },
    Edit { before: Box<TicketDraft>, after: Box<TicketDraft> },
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Undo {
    change: UndoChange,
    changed_at: i64,
}

fn ticket_draft(ticket: &Ticket) -> TicketDraft {
    Values::of(ticket).draft(&ticket.title, &ticket.prompt)
}

impl UndoChange {
    fn expected(&self, snapshot: &Snapshot) -> Option<i64> {
        let accepts = |t: &Ticket| matches!(t.state, State::Todo | State::Queued);
        let ticket = match self {
            Self::Move { id, after, .. } => snapshot.get(id).filter(|t| accepts(t) && Placement::at(snapshot, t) == *after)?,
            Self::Edit { after, .. } => snapshot.get(after.id.as_deref()?).filter(|t| accepts(t) && ticket_draft(t) == **after)?,
        };
        Some(ticket.changed_at)
    }
}

#[derive(Clone)]
pub(super) struct PendingUndo {
    message: Option<String>,
    undo: UndoChange,
    sent: Instant,
    confirmed: bool,
}

#[derive(Clone, PartialEq, Debug)]
enum ToastAction {
    Reopen(Vec<String>),
    Undo(Undo),
    Answer(String),
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Toast {
    seq: u64,
    message: Option<String>,
    action: Option<ToastAction>,
}

impl Board {
    pub(super) fn toast(&mut self, message: String, undo: Vec<String>, cx: &mut Context<Self>) {
        let action = (!undo.is_empty()).then_some(ToastAction::Reopen(undo));
        self.push_toast(Some(message), action, cx);
    }

    pub(super) fn needs_toast(&mut self, message: String, ticket: String, cx: &mut Context<Self>) {
        self.push_toast(Some(message), Some(ToastAction::Answer(ticket)), cx);
    }

    fn track_undo(&mut self, request: String, message: Option<String>, undo: UndoChange) {
        self.pending_undo.retain(|_, pending| pending.sent.elapsed() < UNDO_PENDING_FOR);
        self.pending_undo.insert(request, PendingUndo { message, undo, sent: Instant::now(), confirmed: false });
    }

    pub(super) fn settle_board_undo(&mut self, cx: &mut Context<Self>) {
        let snapshot = &self.tickets;
        let mut confirmed = Vec::new();
        self.pending_undo.retain(|_, pending| {
            if pending.sent.elapsed() >= UNDO_PENDING_FOR {
                return false;
            }
            if pending.confirmed
                && let Some(changed_at) = pending.undo.expected(snapshot)
            {
                confirmed.push((pending.clone(), changed_at));
                return false;
            }
            true
        });
        confirmed.sort_by_key(|(pending, _)| pending.sent);
        for (pending, changed_at) in confirmed {
            let undo = Undo { change: pending.undo, changed_at };
            self.push_toast(pending.message, Some(ToastAction::Undo(undo)), cx);
        }
    }

    fn push_toast(&mut self, message: Option<String>, action: Option<ToastAction>, cx: &mut Context<Self>) {
        let lifetime = match action {
            Some(ToastAction::Answer(_)) => Duration::from_secs(12),
            Some(ToastAction::Undo(_) | ToastAction::Reopen(_)) => Duration::from_secs(7),
            None => Duration::from_millis(4200),
        };
        self.toasts += 1;
        let seq = self.toasts;
        if let Some((index, _)) = self.toast.iter().enumerate().rev().filter(|(_, toast)| toast.message.is_some() == message.is_some()).nth(MAX_TOASTS - 1) {
            self.toast.remove(index);
        }
        self.toast.push(Toast { seq, message, action });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(lifetime).await;
            this.update(cx, |d, cx| {
                d.drop_toast(seq, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn drop_toast(&mut self, seq: u64, cx: &mut Context<Self>) -> Option<Toast> {
        let index = self.toast.iter().position(|t| t.seq == seq)?;
        let toast = self.toast.remove(index);
        cx.notify();
        Some(toast)
    }

    fn toast_action(&mut self, seq: u64, cx: &mut Context<Self>) {
        match self.drop_toast(seq, cx).and_then(|t| t.action) {
            Some(ToastAction::Reopen(tickets)) => {
                for id in tickets {
                    cx.emit(BoardEvent::Send(Message::Reopen(id)));
                }
            }
            Some(ToastAction::Undo(undo)) => cx.emit(BoardEvent::Undo(undo)),
            Some(ToastAction::Answer(ticket)) => cx.emit(BoardEvent::Peek(ticket)),
            None => {}
        }
    }

    pub(super) fn undo_latest_toast(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(seq) = self.toast.iter().rev().find(|t| matches!(t.action, Some(ToastAction::Undo(_) | ToastAction::Reopen(_)))).map(|t| t.seq) else {
            return false;
        };
        self.toast_action(seq, cx);
        true
    }

    pub(super) fn board_toast(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let cards = self
            .toast
            .iter()
            .filter_map(|toast| {
                let message = toast.message.as_ref()?;
                let seq = toast.seq as usize;
                let action = match toast.action {
                    Some(ToastAction::Undo(_) | ToastAction::Reopen(_)) => {
                        Some(ui::button(("board-undo", seq), Variant::Ghost, None, i18n::t("Undo")).h(px(24.)).px(px(6.)).child(ui::kbd("⌘ Z")))
                    }
                    Some(ToastAction::Answer(_)) => {
                        Some(ui::button(("board-answer-toast", seq), Variant::Primary, Some("reply"), i18n::t("Answer")).h(px(24.)).px(px(8.)))
                    }
                    None => None,
                };
                let act = action.map(|button| {
                    let seq = toast.seq;
                    button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toast_action(seq, cx)))
                });
                let dismiss =
                    ui::icon_button_sized(("board-toast-dismiss", seq), "x", 18., TEXT_3).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.drop_toast(seq as u64, cx);
                    }));
                let needs = matches!(toast.action, Some(ToastAction::Answer(_)));
                let card = ui::pop(div())
                    .max_w(px(460.))
                    .min_h(px(40.))
                    .pl(px(14.))
                    .pr(px(6.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(20.))
                    .text_size(px(12.5))
                    .text_color(TEXT)
                    .occlude()
                    .children(needs.then(|| icon("status-asked", 14., TEXT)))
                    .child(div().min_w_0().line_height(px(17.)).line_clamp(2).child(message.clone()))
                    .children(act)
                    .child(dismiss);
                Some(ui::menu_in(("board-toast-in", seq), card))
            })
            .collect::<Vec<_>>();
        let bottom = if self.hidden > 0 { 54. } else { 16. };
        (!cards.is_empty()).then(|| div().absolute().bottom(px(bottom)).left(px(16.)).right(px(16.)).flex().flex_col().items_end().gap(px(8.)).children(cards))
    }
}

impl Desktop {
    fn undo_caption(&self, ticket: &Ticket) -> String {
        ticket_key(&self.repo_name(&ticket.folder), ticket.number).unwrap_or_else(|| ticket.title.clone())
    }

    pub(super) fn move_board_ticket(&self, id: &str, state: State, before: Option<&str>, cx: &mut App) {
        let Some(ticket) = self.agents.board.get(id).filter(|t| matches!(t.state, State::Todo | State::Queued)) else { return };
        let old = Placement::at(&self.agents.board, ticket);
        let after = Placement { state, before: before.map(str::to_string) };
        if old == after {
            return;
        }
        let request = self.outbox.local.board_place(id, state, before, None);
        let key = self.undo_caption(ticket);
        let name = i18n::t(if state == State::Todo { "To do" } else { "Queued" });
        let undo = UndoChange::Move { id: id.to_string(), before: old, after };
        self.board.update(cx, |b, _| b.track_undo(request, Some(i18n::tf("Moved {} to {}", &[&key, name])), undo));
    }

    pub(super) fn edit_board_ticket(&self, ticket: &Ticket, draft: TicketDraft, cx: &mut App) {
        let before = ticket_draft(ticket);
        if before == draft {
            return;
        }
        if !matches!(ticket.state, State::Todo | State::Queued) {
            self.outbox.local.board_save(draft, false);
            return;
        }
        if self
            .board
            .read(cx)
            .pending_undo
            .values()
            .any(|pending| pending.sent.elapsed() < UNDO_PENDING_FOR && matches!(&pending.undo, UndoChange::Edit { after, .. } if **after == draft))
        {
            return;
        }
        let request = self.outbox.local.board_edit(draft.clone(), None);
        let undo = UndoChange::Edit { before: Box::new(before), after: Box::new(draft) };
        self.board.update(cx, |b, _| b.track_undo(request, None, undo));
    }

    pub(crate) fn board_mutation_settled(&mut self, request: &str, result: Result<(), String>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => self.board.update(cx, |b, _| {
                if let Some(pending) = b.pending_undo.get_mut(request) {
                    pending.confirmed = true;
                }
            }),
            Err(message) => {
                self.board.update(cx, |b, _| {
                    b.pending_undo.remove(request);
                });
                self.fail(message, cx);
                cx.notify();
            }
        }
    }

    pub(super) fn undo_board_change(&mut self, undo: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        let expected = undo.changed_at;
        if undo.change.expected(&self.agents.board) != Some(expected) {
            self.board.update(cx, |b, cx| b.toast(i18n::t("This ticket has changed since that action").into(), Vec::new(), cx));
            return;
        }
        match &undo.change {
            UndoChange::Move { id, before, .. } => self.outbox.local.board_place(id, before.state, before.before.as_deref(), Some(expected)),
            UndoChange::Edit { before, .. } => {
                if self.board.read(cx).page_ticket() == before.id.as_deref() {
                    self.board.update(cx, |b, cx| {
                        b.close_page();
                        b.preview = None;
                        b.form.clear_detail(window, cx);
                    });
                    window.focus(&self.root, cx);
                }
                self.outbox.local.board_edit((**before).clone(), Some(expected))
            }
        };
        cx.notify();
    }

    pub(crate) fn board_needs_toast(&self, permission: &Permission, cx: &mut Context<Self>) {
        if self.screen != Screen::Board || self.agents.pending.iter().any(|ask| ask.request_id == permission.request_id) {
            return;
        }
        let Some(ticket) = self.agents.board.tickets.iter().find(|ticket| ticket.agent_id == permission.agent_id) else { return };
        let key = ticket_key(&self.repo_name(&ticket.folder), ticket.number).unwrap_or_else(|| ticket.title.clone());
        let agent = self.agent_name(&ticket.provider);
        let message = i18n::tf("{} needs you · {} asked: {}", &[&key, &agent, &permission.ask()]);
        self.board.update(cx, |b, cx| b.needs_toast(message, ticket.id.clone(), cx));
    }
}
