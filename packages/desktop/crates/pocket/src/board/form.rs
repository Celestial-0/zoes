use super::activity::Activity;
use super::description;
use super::logic::{Surface, column, draft_text, stepped};
use super::parts::TITLE_PLACEHOLDER;
use super::preview::DetailComparison;
use super::values::{Picks, Values, page_save};
use super::{Board, BoardEvent};
use crate::desktop::Desktop;
use crate::modals::new_session::default_first;
use agents::tickets::{State, Ticket, TicketDraft};
use gpui_kit::component::input::{InputEditsEvent, InputEvent, InputState, TextareaState};
use gpui_kit::*;
use std::time::Duration;

const SAVE_AFTER: Duration = Duration::from_millis(400);

/// The ticket page's fields; the ticket it edits is `picks.values.id`.
pub struct Form {
    pub(super) title: Entity<InputState>,
    pub(super) prompt: Entity<TextareaState>,
    pub(super) reply: Entity<TextareaState>,
    pub(super) activity: Activity,
    pub(super) picks: Picks,
    pub(super) changes_open: Option<bool>,
    pub(super) detail_scroll: ScrollHandle,
    pub(super) files_scroll: UniformListScrollHandle,
    pub(super) detail_wheel: ui::nested_scroll::Wheeled,
    pub(super) files_wheel: ui::nested_scroll::Wheeled,
    pub(super) title_error: bool,
    /// Whether the description shows its editor rather than how it reads.
    pub(super) describing: bool,
    pub(super) comparison: Option<DetailComparison>,
    /// Each project's branches as last read, so a page opens with them instead of waiting on git.
    branches: std::collections::HashMap<String, Vec<String>>,
    saving: Option<Task<()>>,
}

impl Form {
    pub fn new(window: &mut Window, cx: &mut Context<Board>) -> (Self, Vec<Subscription>) {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::t(TITLE_PLACEHOLDER)));
        let prompt = cx.new(|cx| description::input(window, cx, 2, 18));
        let reply = cx.new(|cx| TextareaState::new(window, cx).placeholder(i18n::t("Answer the agent…")).auto_grow(2, 8));
        let activity = Activity::new(window, cx);
        let subs = vec![
            cx.subscribe(&title, |this, _, ev: &InputEvent, cx| this.ticket_page_typed(ev, cx)),
            cx.subscribe(&prompt, |this, _, ev: &InputEvent, cx| this.ticket_page_typed(ev, cx)),
            cx.subscribe_in(&prompt, window, |_, input, edits: &InputEditsEvent, window, cx| {
                crate::composer::rich::rich_typed(input, edits, window, cx);
            }),
            cx.subscribe(&reply, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&activity.input, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.on_blur(&title.focus_handle(cx), window, |this, window, cx| this.detail_form_blur(window, cx)),
            cx.on_blur(&prompt.focus_handle(cx), window, |this, window, cx| {
                this.form.describing = false;
                this.detail_form_blur(window, cx);
                cx.notify();
            }),
        ];
        (
            Self {
                title,
                prompt,
                reply,
                activity,
                picks: Picks::new(Values::new_in(String::new())),
                changes_open: None,
                detail_scroll: ScrollHandle::new(),
                files_scroll: UniformListScrollHandle::new(),
                detail_wheel: Default::default(),
                files_wheel: Default::default(),
                title_error: false,
                describing: false,
                comparison: None,
                branches: Default::default(),
                saving: None,
            },
            subs,
        )
    }

    pub(super) fn load(&mut self, ticket: &Ticket, window: &mut Window, cx: &mut Context<Board>) {
        self.picks = Picks::new(Values::of(ticket));
        if let Some(branches) = self.branches.get(&ticket.folder) {
            self.picks.set_branches(ticket.folder.clone(), branches.clone());
        }
        self.restore_text(ticket, window, cx);
        self.clear_detail(window, cx);
    }

    pub(super) fn restore_text(&mut self, ticket: &Ticket, window: &mut Window, cx: &mut Context<Board>) {
        self.title.update(cx, |s, cx| s.set_value(ticket.title.clone(), window, cx));
        let description = if ticket.prompt == ticket.title { "" } else { &ticket.prompt };
        self.prompt.update(cx, |s, cx| s.set_value(description, window, cx));
        self.title_error = false;
    }

    pub(super) fn clear_detail(&mut self, window: &mut Window, cx: &mut Context<Board>) {
        self.saving = None;
        self.changes_open = None;
        self.detail_scroll.set_offset(Point::default());
        self.files_scroll = UniformListScrollHandle::new();
        self.detail_wheel.set(None);
        self.files_wheel.set(None);
        self.title_error = false;
        self.describing = false;
        self.comparison = None;
        self.reply.update(cx, |s, cx| s.set_value("", window, cx));
    }

    fn texts(&self, cx: &App) -> (String, String) {
        (self.title.read(cx).value().to_string(), self.prompt.read(cx).value().to_string())
    }

    fn draft(&self, cx: &App) -> TicketDraft {
        let (title, prompt) = self.texts(cx);
        let (title, prompt) = draft_text(&title, &prompt);
        self.picks.values.draft(&title, &prompt)
    }
}

impl Board {
    pub(super) fn set_branches(&mut self, surface: Surface, folder: String, branches: Vec<String>) {
        match surface {
            Surface::Composer => self.composer.picks.set_branches(folder, branches),
            Surface::Page => {
                self.form.branches.insert(folder.clone(), branches.clone());
                self.form.picks.set_branches(folder, branches);
            }
        }
    }

    pub(super) fn page_draft(&self, ticket: Option<&Ticket>, cx: &App) -> Option<TicketDraft> {
        if self.detail_ticket_id() != self.form.picks.values.id.as_deref() {
            return None;
        }
        let (title, prompt) = self.form.texts(cx);
        if title.trim().is_empty() {
            return None;
        }
        let t = ticket?;
        let (title, prompt) = draft_text(&title, &prompt);
        page_save(&self.form.picks.values, &title, &prompt, t)
    }

    pub(super) fn page_ticket(&self) -> Option<&str> {
        self.form.picks.values.id.as_deref().filter(|id| self.detail_ticket_id() == Some(*id))
    }

    pub(crate) fn stepped_page(&self, delta: isize) -> Option<String> {
        let (ids, at) = (self.page.as_ref()?, self.form.picks.values.id.as_deref()?);
        stepped(ids, at, delta).map(str::to_string)
    }

    pub(super) fn start_draft(&self, is_repo: bool, cx: &App) -> Option<TicketDraft> {
        let draft = self.form.draft(cx);
        let ready = self.form.picks.values.ready(&draft.title, &draft.prompt, is_repo);
        (self.form.picks.values.can_start() && ready).then_some(draft)
    }

    pub(super) fn ticket_page_typed(&mut self, ev: &InputEvent, cx: &mut Context<Self>) {
        if matches!(ev, InputEvent::Change) && !self.form.title.read(cx).value().trim().is_empty() {
            self.form.title_error = false;
        }
        cx.notify();
    }

    fn detail_form_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.title.focus_handle(cx).is_focused(window) || self.form.prompt.focus_handle(cx).is_focused(window) {
            return;
        }
        let Some(ticket) = self.page_ticket().and_then(|id| self.ticket(id)).filter(|t| column(t).lifts()) else { return };
        if self.form.title.read(cx).value().trim().is_empty() {
            let title = ticket.title.clone();
            self.form.title.update(cx, |s, cx| s.set_value(title, window, cx));
            self.form.title_error = true;
            cx.notify();
            return;
        }
        cx.emit(BoardEvent::SavePage);
        cx.notify();
    }

    /// Saves once the edits pause, so leaving the page by any way keeps them.
    pub(super) fn save_page_soon(&mut self, cx: &mut Context<Self>) {
        self.form.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            this.update(cx, |_, cx| cx.emit(BoardEvent::SavePage)).ok();
        }));
    }
}

impl Desktop {
    /// Opens the page of a ticket that has not started.
    pub(crate) fn edit_ticket(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.save_ticket_page(cx);
        let Some(t) = self.ticket(id).filter(|t| column(t).lifts()).cloned() else { return };
        let folder = self.board.update(cx, |b, cx| b.open_page(&t, window, cx));
        self.show_board_activity(window, cx);
        self.close_menus(cx);
        window.focus(&self.root, cx);
        self.load_ticket_branches(Surface::Page, folder, cx);
        cx.notify();
    }

    pub(super) fn load_ticket_branches(&mut self, surface: Surface, folder: String, cx: &mut Context<Self>) {
        if folder.is_empty() {
            return;
        }
        let (runner, dir) = (hosts::runner_for(&folder), folder.clone());
        let task = cx.background_executor().spawn(async move {
            let current = git::read(&runner, &dir, false).map(|r| r.branch).unwrap_or_default();
            let mut branches = git::dated_branches(&runner, &dir);
            default_first(&mut branches, "", &current);
            branches.into_iter().map(|(b, _)| b).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let branches = task.await;
            this.update(cx, |d, cx| {
                d.board.update(cx, |b, cx| {
                    b.set_branches(surface, folder, branches);
                    cx.notify();
                });
            })
            .ok();
        })
        .detach();
    }

    /// A folder whose worktrees aren't read yet gets the benefit of the doubt.
    pub(super) fn folder_is_repo(&self, folder: &str) -> bool {
        self.worktrees.get(folder).is_none_or(|w| !w.is_empty())
    }

    pub(super) fn save_ticket_page(&mut self, cx: &mut App) {
        let b = self.board.read(cx);
        if let Some(ticket) = b.page_ticket().and_then(|id| self.agents.board.get(id))
            && let Some(draft) = b.page_draft(Some(ticket), cx)
        {
            self.edit_board_ticket(ticket, draft, cx);
        }
    }

    pub(crate) fn leave_ticket_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_ticket_page(cx);
        self.board.update(cx, |b, cx| {
            b.close_page();
            b.preview = None;
            b.form.clear_detail(window, cx);
        });
        self.show_board_activity(window, cx);
        window.focus(&self.root, cx);
        self.board_changed(cx);
        cx.notify();
    }

    pub(super) fn start_from_page(&mut self, immediately: bool, window: &mut Window, cx: &mut Context<Self>) {
        let is_repo = self.folder_is_repo(self.board.read(cx).page_folder());
        let Some(draft) = self.board.read(cx).start_draft(is_repo, cx) else { return };
        if !immediately {
            return self.review_ticket(draft, window, cx);
        }
        self.outbox.local.board_save(draft, true);
        self.board.update(cx, |b, _| b.close_page());
        window.focus(&self.root, cx);
        self.board_changed(cx);
        cx.notify();
    }

    pub(super) fn move_page_ticket_back(&mut self, cx: &mut Context<Self>) {
        self.save_ticket_page(cx);
        if let Some(id) = self.board.read(cx).page_ticket_id() {
            self.move_board_ticket(&id, State::Todo, None, cx);
            self.board.update(cx, |b, _| b.page_ticket_moved_back());
        }
        cx.notify();
    }
}
