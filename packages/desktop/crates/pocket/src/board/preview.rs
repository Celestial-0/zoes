use super::logic::{Col, column};
use super::parts::{kbd, status_glyph};
use super::side::{Detail, Run};
use super::{Board, BoardEvent};
use crate::desktop::{Desktop, caption};
use crate::util::{ago_long, now_ms};
use agents::tickets::{State, Status, Ticket};
use gpui_kit::component::input::Textarea;
use gpui_kit::*;
use theme::*;
use ui::Variant;

pub(crate) enum DetailEvent {
    Close,
    Step(isize),
    OpenDiff { id: String, path: Option<String> },
    OpenPr(String),
    ViewSession(String),
    StartQueued(String),
    Answer { request: String, text: String },
}

pub(super) struct Preview {
    pub(super) id: String,
    pub(super) full: bool,
}

pub(super) struct DetailComparison {
    against: String,
    files: Vec<git::FileStat>,
    totals: (usize, usize),
}

impl Board {
    pub(super) fn detail_ticket_id(&self) -> Option<&str> {
        if self.page.is_some() { self.form.picks.values.id.as_deref() } else { self.preview.as_ref().map(|preview| preview.id.as_str()) }
    }

    pub(super) fn detail_neighbor(&self, delta: isize) -> Option<String> {
        let id = self.detail_ticket_id()?;
        let slots = self.walk_slots();
        let at = slots.iter().position(|slot| self.tickets.tickets.get(slot.index).is_some_and(|ticket| ticket.id == id))?;
        let slot = slots.get(at.checked_add_signed(delta)?)?;
        self.tickets.tickets.get(slot.index).map(|ticket| ticket.id.clone())
    }

    pub(super) fn detail_files(&self) -> Option<(&[git::FileStat], Option<&str>)> {
        if let Some(repo) = self.side.detail.as_ref()?.repo.as_ref().filter(|repo| !repo.files.is_empty()) {
            return Some((&repo.files, None));
        }
        self.form
            .comparison
            .as_ref()
            .filter(|comparison| !comparison.files.is_empty())
            .map(|comparison| (comparison.files.as_slice(), Some(comparison.against.as_str())))
    }

    pub(super) fn detail_totals(&self) -> (usize, usize) {
        self.side
            .detail
            .as_ref()
            .filter(|detail| detail.repo.as_ref().is_some_and(|repo| !repo.files.is_empty()))
            .map_or_else(|| self.form.comparison.as_ref().map_or((0, 0), |comparison| comparison.totals), |detail| detail.totals)
    }

    pub(super) fn preview_bar(&self, preview: &Preview, cx: &mut Context<Self>) -> (Div, Div) {
        self.ticket(&preview.id).map_or_else(|| (div(), div()), |ticket| self.detail_bar(ticket, cx))
    }

    pub(super) fn ticket_preview(&self, cx: &mut Context<Self>) -> Option<Div> {
        let preview = self.preview.as_ref()?;
        let ticket = self.ticket(&preview.id)?;
        if preview.full {
            return Some(self.detail_page(ticket, cx));
        }
        let tab = div()
            .h(px(30.))
            .min_w_0()
            .max_w(px(250.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(FILL_3)
            .flex()
            .items_center()
            .gap(px(6.))
            .child(status_glyph(super::logic::shown(ticket), ticket.status))
            .children(self.extra(ticket).key.clone().map(|key| div().flex_none().font_family(MONO).text_size(px(11.)).text_color(TEXT_3).child(key)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).child(ticket.title.clone()))
            .child(self.detail_close(cx));
        let head = div()
            .h(px(48.))
            .flex_none()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(HAIRLINE)
            .child(tab)
            .child(caption::drag_space(div().flex_1().self_stretch()))
            .child(self.detail_steps(cx))
            .child(self.detail_tools(ticket, true, cx))
            .children(caption::in_bar().map(|c| c.self_stretch().mr(px(-10.))));
        let body = div()
            .pt(px(16.))
            .px(px(20.))
            .pb(px(32.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(self.detail_title(ticket, true, cx))
            .children(self.detail_attention(ticket, cx))
            .children(self.detail_changes(ticket, cx))
            .children(self.detail_actions(ticket, cx))
            .child(div().rounded(px(12.)).border(px(1.)).border_color(HAIRLINE).py(px(4.)).px(px(6.)).child(self.detail_properties(ticket, cx)))
            .child(self.detail_activity(ticket, cx));
        Some(
            div().flex_1().min_w_0().min_h_0().bg(CANVAS).border_l_1().border_color(SEPARATOR).flex().flex_col().child(head).child(
                div()
                    .id("board-ticket-preview-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.form.detail_scroll)
                    .on_scroll(ui::nested_scroll::outer_wheel(&self.form.detail_scroll, &self.form.detail_wheel))
                    .child(body),
            ),
        )
    }

    pub(super) fn detail_attention(&self, ticket: &Ticket, cx: &mut Context<Self>) -> Option<Div> {
        if column(ticket) != Col::NeedsYou {
            return None;
        }
        let extra = self.extra(ticket);
        let ask = self.side.detail.as_ref().and_then(|detail| detail.ask.as_ref());
        let questions = ask.map(agents::Permission::questions).unwrap_or_default();
        let agent = self.agent_name(&ticket.provider);
        let (heading, text, icon) = match ticket.status {
            Status::Failed => (i18n::t("The run failed").into(), ticket.why.clone(), "status-closed"),
            Status::Stopped => (i18n::t("The agent stopped").into(), ticket.why.clone(), "status-paused"),
            _ if !questions.is_empty() => {
                (i18n::tf("{} is asking", &[&agent]), questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join("\n\n"), "status-asked")
            }
            _ => (i18n::tf("{} needs you", &[&agent]), extra.asking.clone().unwrap_or_else(|| ticket.why.clone()), "status-asked"),
        };
        let ink = if ticket.status == Status::Failed { FAILED } else { TEXT };
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(theme::icon(icon, 13., ink))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(heading))
            .child(div().flex_1())
            .children((ticket.changed_at > 0).then(|| div().text_size(px(11.5)).text_color(TEXT_3).child(ago_long(ticket.changed_at, now_ms()))));
        let actions = if let Some(ask) = ask.filter(|_| matches!(questions.as_slice(), [question] if !question.multi_select)) {
            let request = ask.request_id.clone();
            let enabled = !self.form.reply.read(cx).value().trim().is_empty();
            let send = ui::button("detail-reply", Variant::Primary, None, i18n::t("Send")).child(kbd("⌘↵"));
            let send = if enabled {
                send.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.send_question(request.clone(), cx)))
            } else {
                send.opacity(0.45).cursor_default()
            };
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .rounded(px(10.))
                            .bg(FILL_2)
                            .border(px(0.5))
                            .border_color(SEPARATOR_STRONG)
                            .child(Textarea::new(&self.form.reply).appearance(false).text_size(px(13.)).line_height(px(19.))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .justify_between()
                            .child(div().text_size(px(12.)).text_color(TEXT_2).child(i18n::t("The agent resumes with your answer")))
                            .child(send),
                    ),
            )
        } else if let Some(quick) = self.ticket_quick(ticket, Col::NeedsYou, cx).filter(|_| questions.is_empty() && extra.answer.is_some()) {
            Some(quick)
        } else {
            let id = ticket.id.clone();
            let label = i18n::t(if questions.is_empty() { "View transcript" } else { "Answer in session" });
            let open = extra.reach.session.then(|| {
                ui::button("detail-needs-session", Variant::Secondary, Some("external"), label)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Detail(DetailEvent::ViewSession(id.clone())))))
            });
            let id = ticket.id.clone();
            let restart = matches!(ticket.status, Status::Stopped | Status::Failed) && (ticket.status == Status::Stopped || ticket.agent_id.is_empty());
            let restart = restart.then(|| {
                ui::button("detail-needs-restart", Variant::Primary, Some("reload"), i18n::t("Start again…"))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Review(vec![id.clone()]))))
            });
            (open.is_some() || restart.is_some()).then(|| div().flex().flex_wrap().justify_end().gap(px(8.)).children(open).children(restart))
        };
        Some(
            div()
                .p(px(13.))
                .rounded(px(14.))
                .bg(FILL_3)
                .border(px(1.))
                .border_color(SEPARATOR_STRONG)
                .flex()
                .flex_col()
                .gap(px(10.))
                .text_size(px(13.))
                .child(head)
                .children((!text.is_empty()).then(|| div().line_height(px(19.)).text_size(px(13.)).text_color(TEXT_BODY).child(text)))
                .children(actions),
        )
    }

    fn send_question(&self, request: String, cx: &mut Context<Self>) {
        let text = self.form.reply.read(cx).value().trim().to_string();
        if !text.is_empty() {
            cx.emit(BoardEvent::Detail(DetailEvent::Answer { request, text }));
        }
    }
}

impl Desktop {
    pub(super) fn board_detail(&self, id: Option<&str>) -> Option<Detail> {
        let ticket = self.ticket(id?)?;
        let agent = self.agents.get(&ticket.agent_id);
        let pr = self.prs.get(&ticket.worktree);
        let ask = self.agents.pending.iter().find(|ask| ask.agent_id == ticket.agent_id).filter(|_| !self.agents.observe_only()).cloned();
        Some(Detail {
            repo: self.repos.get(&ticket.worktree).cloned(),
            totals: Default::default(),
            ask,
            machine: self.project_host_name(&ticket.folder).unwrap_or_else(|| channel::this_machine!().into()),
            run: agent.map(|agent| Run { started: agent.created_at, model: agent.model.clone(), effort: agent.effort.clone(), access: agent.access.clone() }),
            pr: pr.map(|pr| (pr.number, pr.opened as i64)),
        })
    }

    pub(super) fn peek_ticket(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_preview(id, false, window, cx);
    }

    pub(super) fn open_preview(&mut self, id: String, full: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ticket) = self.ticket(&id).cloned() else { return };
        self.save_ticket_page(cx);
        self.close_menus(cx);
        let editable = column(&ticket).lifts();
        let folder = editable.then(|| ticket.folder.clone());
        self.board.update(cx, |b, cx| {
            b.close_page();
            b.selection.cursor = Some(id.clone());
            if !full && let Some(slot) = b.walk_slots().into_iter().find(|slot| b.tickets.tickets.get(slot.index).is_some_and(|ticket| ticket.id == id)) {
                b.reveal(slot);
            }
            b.preview = Some(Preview { id, full });
            if editable {
                b.form.load(&ticket, window, cx);
            } else {
                b.form.clear_detail(window, cx);
            }
            cx.notify();
        });
        self.show_board_activity(window, cx);
        if let Some(folder) = folder {
            self.load_ticket_branches(super::logic::Surface::Page, folder, cx);
        }
        self.load_detail_comparison(&ticket, cx);
        window.focus(&self.root, cx);
        cx.notify();
    }

    fn load_detail_comparison(&mut self, ticket: &Ticket, cx: &mut Context<Self>) {
        if ticket.worktree.is_empty() {
            return;
        }
        let base = self.repos.get(&ticket.worktree).and_then(|repo| repo.base.clone());
        let Some(against) = base.or_else(|| (!ticket.base.is_empty()).then(|| ticket.base.clone())) else { return };
        let (id, worktree) = (ticket.id.clone(), ticket.worktree.clone());
        let compare = cx.background_executor().spawn({
            let (worktree, against) = (worktree.clone(), against.clone());
            async move { git::compare::read(&hosts::runner_for(&worktree), &worktree, &against) }
        });
        cx.spawn(async move |this, cx| {
            let Ok(Some(files)) = compare.await else { return };
            let totals = git::totals(&files);
            this.update(cx, |this, cx| {
                if this.ticket(&id).is_none_or(|ticket| ticket.worktree != worktree) {
                    return;
                }
                this.board.update(cx, |b, cx| {
                    if b.detail_ticket_id() == Some(&id) {
                        b.form.comparison = Some(DetailComparison { against, files, totals });
                        cx.notify();
                    }
                });
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn open_ticket_detail(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.ticket(id) else { return };
        if column(t).lifts() {
            return self.edit_ticket(id, window, cx);
        }
        self.open_preview(id.to_string(), true, window, cx);
    }

    fn step_detail(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let b = self.board.read(cx);
        let Some(id) = b.detail_neighbor(delta) else { return };
        if b.preview.as_ref().is_some_and(|preview| !preview.full) {
            self.peek_ticket(id, window, cx);
        } else {
            self.open_ticket_detail(&id, window, cx);
        }
    }

    pub(super) fn on_detail_event(&mut self, event: &DetailEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            DetailEvent::Close => self.leave_ticket_page(window, cx),
            DetailEvent::Step(delta) => self.step_detail(*delta, window, cx),
            DetailEvent::OpenDiff { id, path } => {
                if let Some(ticket) = self.ticket(id).filter(|ticket| self.board_tree(ticket).is_some()).cloned() {
                    let compared = self.board.read(cx).detail_files().and_then(|(files, against)| {
                        Some(workspace::Doc::CompareFile {
                            against: against?.to_string(),
                            path: path.clone().or_else(|| files.first().map(|file| file.path.clone()))?,
                        })
                    });
                    self.leave_board(window, cx);
                    self.select_tree(ticket.folder, Some(ticket.worktree), cx);
                    if let Some(doc) = compared {
                        self.open_doc(doc, false, cx);
                    } else {
                        self.open_changes(path.clone(), false, cx);
                    }
                }
            }
            DetailEvent::OpenPr(id) => {
                if let Some(pr) = self.ticket(id).and_then(|ticket| self.prs.get(&ticket.worktree)) {
                    cx.open_url(&pr.url);
                }
            }
            DetailEvent::ViewSession(id) => {
                if let Some(agent) = self.ticket(id).and_then(|ticket| self.agents.get(&ticket.agent_id)).map(|agent| agent.id.clone()) {
                    self.focus_agent(&agent, window, cx);
                }
            }
            DetailEvent::StartQueued(id) => {
                let b = self.board.read(cx);
                if b.busy < b.tickets.limit && self.ticket(id).is_some_and(|ticket| ticket.state == State::Queued) {
                    self.save_ticket_page(cx);
                    let first = self.agents.board.tickets.iter().filter(|ticket| ticket.state == State::Queued).min_by_key(|ticket| ticket.order);
                    if let Some(first) = first.filter(|ticket| &ticket.id != id) {
                        self.outbox.local.board_move(id, State::Queued, Some(&first.id));
                    }
                }
            }
            DetailEvent::Answer { request, text } => {
                let pending = self.agents.pending.iter().find(|ask| &ask.request_id == request);
                if let Some(ask) = pending.filter(|_| !self.agents.observe_only())
                    && let [q] = ask.questions().as_slice()
                    && !q.multi_select
                    && !text.trim().is_empty()
                {
                    self.outbox.answer(request, &[(q.question.clone(), text.clone())].into());
                    self.board.update(cx, |b, cx| b.form.reply.update(cx, |s, cx| s.set_value("", window, cx)));
                }
            }
        }
    }

    pub(super) fn detail_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let b = self.board.read(cx);
        if b.launch.open() || b.sheet_open() || b.shortcuts || b.menu.is_some() || self.overlay.is_some() {
            return false;
        }
        let Some(id) = b.detail_ticket_id() else { return false };
        let form = &b.form;
        let command_enter = key.key == "enter" && key.modifiers.secondary(cx) && key.modifiers.number_of_modifiers() == 1 + u8::from(key.modifiers.shift);
        let plain = !key.modifiers.modified();
        if form.activity.input.focus_handle(cx).is_focused(window) && command_enter && !key.modifiers.shift {
            self.post_board_comment(cx);
            return true;
        }
        if form.reply.focus_handle(cx).is_focused(window) && command_enter && !key.modifiers.shift {
            if let Some(request) = b.side.detail.as_ref().and_then(|d| d.ask.as_ref()).map(|ask| ask.request_id.clone()) {
                self.board.update(cx, |b, cx| b.send_question(request, cx));
            }
            return true;
        }
        let title = form.title.focus_handle(cx).is_focused(window);
        let description = form.prompt.focus_handle(cx).is_focused(window);
        if (title || description) && b.page_ticket().is_some() {
            if title && plain && matches!(key.key.as_str(), "enter" | "tab" | "down") {
                self.board.update(cx, |b, cx| b.edit_description(window, cx));
                return true;
            }
            if description && key.key == "tab" && key.modifiers.shift && key.modifiers.number_of_modifiers() == 1 {
                self.board.update(cx, |b, cx| b.form.title.update(cx, |s, cx| s.focus(window, cx)));
                return true;
            }
            if command_enter {
                window.focus(&self.root, cx);
                return true;
            }
            if plain && key.key == "escape" {
                let Some(ticket) = self.ticket(id).cloned() else { return false };
                self.board.update(cx, |b, cx| b.form.restore_text(&ticket, window, cx));
                window.focus(&self.root, cx);
                return true;
            }
            return false;
        }
        if !self.root.is_focused(window) {
            return false;
        }
        if command_enter {
            let Some(ticket) = b.ticket(id) else { return false };
            let id = id.to_string();
            match ticket.state {
                State::Todo => self.start_from_page(key.modifiers.shift, window, cx),
                State::Queued => self.on_detail_event(&DetailEvent::StartQueued(id), window, cx),
                State::Live if ticket.status == Status::Stopped || (ticket.status == Status::Failed && ticket.agent_id.is_empty()) => {
                    if key.modifiers.shift {
                        self.outbox.local.board_start(&id);
                    } else {
                        self.review_existing_tickets(&[id], window, cx);
                    }
                }
                _ => {}
            }
            return true;
        }
        if !plain {
            return false;
        }
        match key.key.as_str() {
            "j" | "down" => self.step_detail(1, window, cx),
            "k" | "up" => self.step_detail(-1, window, cx),
            "enter" if b.preview.as_ref().is_some_and(|p| !p.full) => {
                let id = id.to_string();
                self.open_ticket_detail(&id, window, cx);
            }
            _ => return false,
        }
        true
    }
}
