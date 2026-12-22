mod controls;

use super::logic::{column, priority_name};
use super::parts::{flush_textarea, priority_glyph, project_mark, status_glyph};
use super::values::Values;
use super::{Board, BoardEvent};
use crate::desktop::Desktop;
use crate::modals::new_session::{DetachedBoardLaunch, LaunchTicket};
use agents::tickets::{State, Status, Ticket, TicketDraft, TicketRun};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::*;
use std::collections::HashSet;
use store::LaunchPick;
use theme::*;
use ui::Variant;

const ATTACHMENTS_SHOWN: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Model,
    Access,
    Checkout,
    Base,
    Pr,
    Attach,
}

struct Attachment {
    draft: TicketDraft,
    branch: Entity<InputState>,
    reused: bool,
    fresh: bool,
    expanded: bool,
    _change: Subscription,
}

#[derive(Default)]
struct Choices {
    pick: LaunchPick,
    plan: bool,
    local: bool,
    base: Option<String>,
    pr: String,
}

struct CheckoutChoices {
    project: String,
    local: bool,
    base: Option<String>,
    pr: String,
}

#[derive(Default)]
pub(crate) struct LaunchSide {
    enabled: bool,
    default_access: &'static str,
    agents: Vec<LaunchAgent>,
    efforts: Vec<String>,
    models: Vec<LaunchModel>,
    locatable: bool,
    machine: String,
    branches: Vec<String>,
    default_branch: String,
    taken: HashSet<String>,
}

struct LaunchAgent {
    id: &'static str,
    name: String,
    installed: bool,
    plan: bool,
    never_asks: bool,
}

struct LaunchModel {
    provider: &'static str,
    value: String,
    name: String,
}

pub(super) struct Launch {
    active: bool,
    attachments: Vec<Attachment>,
    detached: Vec<Attachment>,
    saved_checkout: Option<CheckoutChoices>,
    message: Entity<TextareaState>,
    search: Entity<InputState>,
    choices: Choices,
    side: LaunchSide,
    menu: Option<Menu>,
    show_all: bool,
    pending: Option<(String, TicketDraft)>,
    focus_after_send: Option<String>,
}

impl Launch {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Board>) -> (Self, Subscription) {
        let message = cx.new(|cx| TextareaState::new(window, cx).placeholder(i18n::t("Add a message, or send…")).auto_grow(2, 10));
        let search = cx.new(|cx| InputState::new(window, cx));
        let search_sub = cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify());
        let sub = cx.subscribe(&message, |_, _, _: &InputEvent, cx| cx.notify());
        (
            Self {
                active: false,
                attachments: Vec::new(),
                detached: Vec::new(),
                saved_checkout: None,
                message,
                search,
                choices: Choices::default(),
                side: LaunchSide::default(),
                menu: None,
                show_all: false,
                pending: None,
                focus_after_send: None,
            },
            Subscription::join(sub, search_sub),
        )
    }

    pub(super) fn open(&self) -> bool {
        self.active
    }

    pub(super) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub(super) fn close_menu(&mut self) {
        self.menu = None;
    }

    fn project(&self) -> Option<&str> {
        self.attachments.first().map(|a| a.draft.folder.as_str())
    }

    fn ticket_base(&self) -> Option<&str> {
        self.attachments.first().map(|a| a.draft.base.as_str()).filter(|base| !base.is_empty())
    }

    fn update_checkout(&mut self, previous_project: Option<String>, was_batch: bool) {
        let batch = self.attachments.len() > 1;
        let project_changed = self.project() != previous_project.as_deref();
        if !batch && (was_batch || project_changed) && self.saved_checkout.as_ref().is_some_and(|saved| self.project() == Some(saved.project.as_str())) {
            if let Some(saved) = self.saved_checkout.take() {
                self.choices.local = saved.local;
                self.choices.base = saved.base;
                self.choices.pr = saved.pr;
            }
        } else if batch && !was_batch || project_changed {
            let checkout = previous_project.map(|project| CheckoutChoices {
                project,
                local: std::mem::take(&mut self.choices.local),
                base: self.choices.base.take(),
                pr: std::mem::take(&mut self.choices.pr),
            });
            if !was_batch && self.saved_checkout.is_none() {
                self.saved_checkout = checkout;
            }
        }
    }

    fn branch_error(&self, attachment: &Attachment, cx: &App) -> Option<&'static str> {
        if self.choices.local || attachment.reused || !self.side.enabled {
            return None;
        }
        let branch = attachment.branch.read(cx).value();
        let valid = !branch.is_empty()
            && branch.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
            && !branch.starts_with(['-', '.'])
            && !branch.ends_with('.')
            && !branch.ends_with(".lock")
            && !branch.contains("..")
            && branch != "HEAD";
        if !valid {
            return Some(i18n::t("Use letters, digits, - _ or ."));
        }
        if self.project() == Some(attachment.draft.folder.as_str()) && self.side.taken.contains(branch.as_ref()) {
            return Some(i18n::t("A worktree or branch with this name already exists"));
        }
        self.attachments
            .iter()
            .any(|other| other.branch != attachment.branch && other.draft.folder == attachment.draft.folder && other.branch.read(cx).value() == branch)
            .then_some(i18n::t("Two tickets in this batch use the same branch name"))
    }

    fn ready(&self, cx: &App) -> bool {
        self.pending.is_none() && !self.attachments.is_empty() && self.attachments.iter().all(|a| self.branch_error(a, cx).is_none())
    }

    fn set_pick(&mut self, provider: &str, model: String) {
        let mut pick = self.choices.pick.switched(provider);
        if pick.model != model {
            pick.effort.clear();
            pick.options.clear();
        }
        pick.model = model;
        self.choices.pick = pick;
    }
}

fn can_review(t: &Ticket) -> bool {
    t.state == State::Todo || (t.state == State::Live && (t.status == Status::Stopped || t.status == Status::Failed && t.agent_id.is_empty()))
}

fn branch_name(draft: &TicketDraft, key: Option<&str>) -> String {
    let suffix: String = draft
        .title
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(5)
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(48)
        .collect();
    let name = format!("{}{}", key.map_or_else(String::new, |key| format!("{}-", key.to_ascii_lowercase())), suffix);
    if name.is_empty() { "ticket".to_string() } else { name }
}

fn make_attachment(draft: TicketDraft, ticket: Option<&Ticket>, project_name: &str, window: &mut Window, cx: &mut Context<Board>) -> Attachment {
    let key = ticket.and_then(|t| super::logic::ticket_key(project_name, t.number));
    let name = branch_name(&draft, key.as_deref());
    let branch = cx.new(|cx| {
        let mut input = InputState::new(window, cx);
        input.set_value(name, window, cx);
        input
    });
    let change = cx.subscribe(&branch, |_, _, _: &InputEvent, cx| cx.notify());
    Attachment { fresh: draft.id.is_none(), draft, branch, _change: change, reused: ticket.is_some_and(|t| !t.worktree.is_empty()), expanded: false }
}

impl Board {
    pub(super) fn reset_board_overlays(&mut self) {
        self.hide_composer();
        self.preview = None;
        self.launch.active = false;
        self.launch.attachments.clear();
        self.launch.detached.clear();
        self.launch.saved_checkout = None;
        self.launch.focus_after_send = None;
        self.launch.close_menu();
    }

    pub(super) fn set_launch_side(&mut self, side: LaunchSide) {
        self.launch.side = side;
    }

    pub(super) fn launch_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if key.key == "escape" {
            if self.launch.menu_open() {
                self.launch.close_menu();
                self.launch.message.update(cx, |s, cx| s.focus(window, cx));
                cx.notify();
            } else {
                cx.emit(BoardEvent::FinishReview(false));
            }
            return true;
        }
        if key.key == "enter" && self.launch.menu == Some(Menu::Pr) {
            self.pick_launch_pr(window, cx);
            return true;
        }
        if key.key != "enter"
            || key.modifiers.shift
            || self.launch.menu_open()
            || !(key.modifiers.secondary(cx) || self.launch.message.focus_handle(cx).is_focused(window))
        {
            return false;
        }
        if self.launch.ready(cx) {
            cx.emit(BoardEvent::FinishReview(true));
        }
        true
    }

    fn detach_launch_ticket(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.launch.project().map(str::to_owned);
        let was_batch = self.launch.attachments.len() > 1;
        self.launch.detached.push(self.launch.attachments.remove(index));
        self.launch.update_checkout(project, was_batch);
        self.launch.message.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn attach_launch_ticket(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.launch.project().map(str::to_owned);
        let was_batch = self.launch.attachments.len() > 1;
        if let Some(at) = self.launch.detached.iter().position(|a| a.draft.id.as_deref() == Some(id)) {
            self.launch.attachments.push(self.launch.detached.remove(at));
        } else if let Some(t) = self.ticket(id).filter(|t| can_review(t)).cloned() {
            let draft = Values::of(&t).draft(&t.title, &t.prompt);
            self.launch.attachments.push(make_attachment(draft, Some(&t), &self.repo_name(&t.folder), window, cx));
        }
        self.launch.update_checkout(project, was_batch);
        self.finish_launch_picker(window, cx);
    }

    fn launch_attachment(&self, index: usize, item: &Attachment, cx: &mut Context<Self>) -> Div {
        let draft = &item.draft;
        let ticket = draft.id.as_deref().and_then(|id| self.ticket(id));
        let key = ticket.and_then(|t| self.extra(t).key.clone());
        let branch_error = self.launch.branch_error(item, cx);
        let branch = if self.launch.choices.local {
            div().text_color(TEXT_3).child(i18n::t("Local · shares the project's checkout"))
        } else if item.reused {
            div().text_color(TEXT_3).child(i18n::t("Existing worktree"))
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .min_w_0()
                .w(px(320.))
                .font_family(MONO)
                .child(icon("branch", 11., TEXT_3))
                .child(Input::new(&item.branch).appearance(false).aria_label("Worktree branch").p_0().h(px(24.)).text_size(px(11.5)))
        };
        let details = ui::icon_button_sized(("board-launch-expand", index), if item.expanded { "chevron-up" } else { "chevron-down" }, 22., TEXT_2).on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                let a = &mut this.launch.attachments[index];
                a.expanded = !a.expanded;
                cx.notify();
            }),
        );
        let detach = draft.id.as_ref().map(|_| {
            ui::icon_button_sized(("board-launch-detach", index), "x", 22., TEXT_3)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::DetachReviewTicket(index))))
        });
        let title = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(11.5))
            .text_color(TEXT_2)
            .font_family(MONO)
            .children(key)
            .child(branch)
            .child(div().flex_1())
            .child(details)
            .children(detach);
        let meta = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(11.5))
            .text_color(TEXT_2)
            .children(ticket.filter(|t| t.state != State::Todo).map(|t| {
                let col = column(t);
                div().flex().items_center().gap(px(4.)).child(status_glyph(col, t.status)).child(match t.status {
                    Status::Failed => i18n::t("Failed"),
                    Status::Stopped => i18n::t("Stopped"),
                    _ => i18n::t(col.name()),
                })
            }))
            .child(project_mark(self.repo_name(&draft.folder)))
            .children(
                (draft.priority > 0)
                    .then(|| div().flex().items_center().gap(px(4.)).child(priority_glyph(draft.priority)).child(priority_name(draft.priority))),
            )
            .children(draft.labels.iter().map(|label| self.label_tag(label)));
        let prompt = item.expanded.then(|| {
            let note = self.launch.message.read(cx).value();
            let description = draft.prompt.strip_prefix(&draft.title).filter(|s| s.is_empty() || s.starts_with('\n')).unwrap_or(&draft.prompt).trim();
            div()
                .pt(px(8.))
                .border_t_1()
                .border_color(HAIRLINE)
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_size(px(11.5)).text_color(TEXT_3).child(i18n::t("Sent to the agent")))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(draft.title.clone()))
                .child(if description.is_empty() {
                    div().text_color(TEXT_3).child(i18n::t("No description. The agent gets the title alone."))
                } else {
                    div().text_color(TEXT_BODY).child(description.to_string())
                })
                .children((!note.trim().is_empty()).then(|| div().pl(px(8.)).border_l_1().border_color(SEPARATOR).child(note.to_string())))
        });
        div()
            .p(px(10.))
            .rounded(px(14.))
            .bg(FILL_2)
            .border(px(0.5))
            .border_color(if branch_error.is_some() { FAILED } else { SEPARATOR })
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(title)
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(draft.title.clone()))
            .child(meta)
            .children(branch_error.map(|error| div().text_color(FAILED_TEXT).text_size(px(12.)).child(error)))
            .children(prompt)
    }

    pub(super) fn launch_page(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let launch = &self.launch;
        if !launch.open() {
            return None;
        }
        let count = launch.attachments.len();
        let heading = match launch.attachments.as_slice() {
            [item] => item
                .draft
                .id
                .as_deref()
                .and_then(|id| self.ticket(id))
                .and_then(|t| self.extra(t).key.as_ref())
                .map_or_else(|| i18n::t("New session").to_string(), |key| i18n::tf("Start {}", &[key])),
            _ => i18n::tf("Start {} tickets", &[&count.to_string()]),
        };
        let shown = if launch.show_all { count } else { count.min(ATTACHMENTS_SHOWN) };
        let more = (count > ATTACHMENTS_SHOWN).then(|| {
            let label = if launch.show_all { i18n::t("Show fewer").to_string() } else { i18n::tf("+{} more", &[&(count - ATTACHMENTS_SHOWN).to_string()]) };
            ui::button("board-launch-more", Variant::Secondary, None, label).h(px(24.)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.launch.show_all = !this.launch.show_all;
                cx.notify();
            }))
        });
        let message = flush_textarea(div().mx(px(2.)).my(px(0.)))
            .child(Textarea::new(&launch.message).appearance(false).aria_label("Message to the agent").text_size(px(13.)).line_height(px(19.)));
        let room = self.tickets.limit.saturating_sub(self.busy);
        let queue = if count <= room {
            None
        } else if count == 1 {
            Some(i18n::tf("{} of {} working, so it will wait in Queued", &[&self.busy.to_string(), &self.tickets.limit.to_string()]))
        } else if room == 0 {
            Some(i18n::tf("{} of {} working, so all {} will wait in Queued", &[&self.busy.to_string(), &self.tickets.limit.to_string(), &count.to_string()]))
        } else {
            Some(i18n::tf(
                "{} start now, {} will wait in Queued · {} of {} working",
                &[&room.to_string(), &(count - room).to_string(), &self.busy.to_string(), &self.tickets.limit.to_string()],
            ))
        };
        let detached = launch.detached.last().and_then(|a| {
            let id = a.draft.id.as_deref()?;
            let key = self.ticket(id).and_then(|t| self.extra(t).key.clone())?;
            let id = id.to_string();
            Some(
                div().flex().items_center().gap(px(4.)).child(i18n::tf("{} detached ·", &[&key])).child(
                    ui::button("board-launch-reattach", Variant::Ghost, None, i18n::t("Attach again"))
                        .h(px(21.))
                        .p_0()
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.attach_launch_ticket(&id, window, cx))),
                ),
            )
        });
        let body = div()
            .w_full()
            .max_w(px(640.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().mb(px(12.)).text_center().text_size(px(18.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(heading))
            .child(
                div()
                    .p(px(8.))
                    .rounded(px(22.))
                    .bg(POPOVER)
                    .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.), ui::shadow(rgba(0x0000002e), 10., 28.)])
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .children(launch.attachments.iter().take(shown).enumerate().map(|(i, a)| self.launch_attachment(i, a, cx)))
                    .children(more)
                    .child(message)
                    .child(self.launch_toolbar(cx)),
            )
            .child(self.launch_properties(cx))
            .child(
                div()
                    .min_h(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(TEXT_2)
                    .children(queue)
                    .children(detached)
                    .children(launch.pending.is_some().then_some(i18n::t("Adding the ticket to To do…")))
                    .children((!launch.side.enabled).then_some(i18n::t("Update pocketd to choose how Board tickets run."))),
            );
        Some(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .bg(WINDOW_SOLID)
                .child(launch_dots())
                .child(
                    div()
                        .id("board-start-review")
                        .size_full()
                        .overflow_y_scroll()
                        .p(px(16.))
                        .child(div().min_h(relative(1.)).flex().items_center().justify_center().pt(px(16.)).pb(px(136.)).child(body)),
                )
                .into_any_element(),
        )
    }
}

fn launch_dots() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let (width, height) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
            if width == 0. || height == 0. {
                return;
            }
            for y in (0..height as usize).step_by(18) {
                for x in (0..width as usize).step_by(18) {
                    let (x, y) = (x as f32, y as f32);
                    let distance = ((x / width - 0.5) / 0.63).hypot((y / height - 0.42) / 0.58);
                    let alpha = ((distance - 0.28) / 0.64).clamp(0., 1.);
                    if alpha > 0. {
                        let at = bounds.origin + point(px(x), px(y));
                        window.paint_quad(fill(Bounds::new(at, size(px(1.5), px(1.5))), Hsla::from(TEXT_5).opacity(alpha * 0.65)).corner_radii(px(0.75)));
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Desktop {
    pub(super) fn board_launch_side(&self, cx: &App) -> LaunchSide {
        let launch = &self.board.read(cx).launch;
        if !launch.open() {
            return LaunchSide::default();
        }
        let project = launch.project();
        let provider = &launch.choices.pick.provider;
        let mut side = LaunchSide {
            enabled: self.agents.board_run_offered(),
            default_access: self.store.agents.access(),
            efforts: self.launch_efforts(provider, &launch.choices.pick.model),
            locatable: launch.attachments.len() <= 1 && !launch.attachments.iter().any(|a| a.reused),
            machine: project.and_then(|path| hosts::split(path).0).map_or_else(|| channel::this_machine!().to_string(), |host| self.host_name(host)),
            branches: launch.side.branches.clone(),
            default_branch: launch.side.default_branch.clone(),
            taken: launch.side.taken.clone(),
            ..Default::default()
        };
        for provider in crate::models::listed_agents(&self.offered_in(project), &[provider]) {
            let info = self.agents.provider_info(provider);
            let installed = self.installed(provider);
            side.agents.push(LaunchAgent { id: provider, name: self.agent_name(provider), installed, plan: info.plan, never_asks: info.never_asks() });
            side.models.extend(crate::models::model_options(self.offered_models(provider), "").map(|(value, name, _)| LaunchModel {
                provider,
                value: value.to_string(),
                name: name.to_string(),
            }));
        }
        side
    }

    pub(super) fn review_existing_tickets(&mut self, ids: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let drafts = ids.iter().filter_map(|id| self.ticket(id)).filter(|t| can_review(t)).map(|t| Values::of(t).draft(&t.title, &t.prompt)).collect();
        self.review_tickets(drafts, window, cx);
    }

    pub(super) fn review_ticket(&mut self, draft: TicketDraft, window: &mut Window, cx: &mut Context<Self>) {
        if draft.id.is_none() {
            if self.board.read(cx).launch.pending.is_some() {
                return;
            }
            let request = self.outbox.local.board_prepare(draft.clone());
            self.board.update(cx, |b, _| b.launch.pending = Some((request, draft.clone())));
        }
        self.review_tickets(vec![draft], window, cx);
    }

    pub(crate) fn board_prepared(&mut self, request: &str, result: Result<String, String>, window: &mut Window, cx: &mut Context<Self>) {
        let applied = self.board.update(cx, |b, cx| {
            if !b.launch.pending.as_ref().is_some_and(|(id, _)| id == request) {
                return false;
            }
            let (_, draft) = b.launch.pending.take().expect("matching pending ticket");
            match &result {
                Ok(id) => {
                    if let Some(item) = b.launch.attachments.first_mut().filter(|a| a.draft.id.is_none()) {
                        item.draft.id = Some(id.clone());
                    }
                    let id = id.clone();
                    self.new_form.update(cx, |f, _| {
                        if let Some(t) = f.tickets.iter_mut().find(|t| t.draft.id.is_none() && t.draft == draft) {
                            t.draft.id = Some(id);
                        }
                    });
                    if b.composer_draft(true, cx).as_ref() == Some(&draft) {
                        b.clear_reviewed_composer(window, cx);
                    }
                }
                Err(_) if b.launch.attachments.first().is_some_and(|a| a.draft.id.is_none()) => {
                    b.launch.active = false;
                    b.launch.attachments.clear();
                }
                Err(_) => {}
            }
            cx.notify();
            true
        });
        if applied {
            if let Err(message) = result {
                self.fail(message, cx);
            }
            cx.notify();
        }
    }

    fn review_tickets(&mut self, drafts: Vec<TicketDraft>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = drafts.first() else { return };
        let folder = first.folder.clone();
        let provider = first.provider.clone();
        let base = first.base.clone();
        let mut pick = self.last_pick(Some(&folder)).switched(&provider);
        let config = self.store.agents.provider(&provider);
        if pick.model.is_empty() {
            pick.model = config.model;
        }
        if pick.effort.is_empty() {
            pick.effort = config.effort;
        }
        let plan = self.store.agents.plan && self.agents.provider_info(&provider).plan;
        let pairs = drafts
            .into_iter()
            .map(|draft| {
                let ticket = draft.id.as_deref().and_then(|id| self.ticket(id)).cloned();
                (draft, ticket)
            })
            .collect::<Vec<_>>();
        let tickets = pairs
            .into_iter()
            .map(|(draft, t)| {
                let project = self.repo_name(&draft.folder);
                let key = t.as_ref().and_then(|t| super::logic::ticket_key(&project, t.number));
                LaunchTicket { branch: branch_name(&draft, key.as_deref()), fresh: draft.id.is_none(), key, project, draft }
            })
            .collect::<Vec<_>>();
        self.board.update(cx, |b, _| b.hide_composer());
        self.new_session(None, true, window, cx);
        if self.new_form.read(cx).draft_repo() != Some(folder.as_str()) {
            self.pick_repo(folder.clone(), window, cx);
        }
        self.new_form.update(cx, |f, cx| {
            f.composer.update(cx, |c, _| c.draft.choose(Some(folder), pick));
            f.set_detached_plan(plan);
            if !base.is_empty() {
                f.want_base(base);
            }
            f.tickets = tickets;
            cx.notify();
        });
        self.load_models_of(&provider, cx);
    }

    /// Starts the New session page's tickets with what the page picked.
    pub(crate) fn start_form_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = self.new_form_pick(cx);
        let (items, message, checkout) = self.new_form.update(cx, |f, cx| {
            let items = std::mem::take(&mut f.tickets).into_iter().map(|t| (t.draft, t.branch, t.fresh)).collect::<Vec<_>>();
            (items, f.prompt.read(cx).value().trim().to_string(), f.ticket_checkout())
        });
        let plan = checkout.plan.unwrap_or(self.store.agents.plan) && self.agents.provider_info(&pick.provider).plan;
        let choices = Choices { pick, plan, local: checkout.local, base: checkout.base, pr: checkout.pr };
        self.clear_new_form(window, cx);
        self.leave_new_session(window, cx);
        self.open_board(window, cx);
        self.run_tickets(items, message, choices, true, window, cx);
    }

    pub(super) fn detach_review_ticket(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let launch = &self.board.read(cx).launch;
        let Some(item) = launch.attachments.get(index).filter(|item| item.draft.id.is_some()) else { return };
        if launch.attachments.len() > 1 {
            self.board.update(cx, |b, cx| b.detach_launch_ticket(index, window, cx));
            return;
        }
        if !self.can_open_detached_session(cx) {
            self.fail(i18n::t("Finish or clear your other New session draft before moving this draft there."), cx);
            return;
        }
        let project = item.draft.folder.clone();
        let base = launch.ticket_base().map(str::to_owned);
        let (message, choices) = self.board.update(cx, |b, cx| {
            let launch = &mut b.launch;
            let message = launch.message.read(cx).value().to_string();
            launch.active = false;
            launch.attachments.clear();
            launch.detached.clear();
            launch.saved_checkout = None;
            launch.close_menu();
            cx.notify();
            (message, std::mem::take(&mut launch.choices))
        });
        self.open_detached_board_session(
            message,
            DetachedBoardLaunch { project, pick: choices.pick, plan: choices.plan, local: choices.local, base: choices.base.or(base), pr: choices.pr },
            window,
            cx,
        );
    }

    pub(super) fn finish_review(&mut self, send: bool, window: &mut Window, cx: &mut Context<Self>) {
        let launched = self.board.update(cx, |b, cx| {
            let launch = &mut b.launch;
            if !launch.open() || send && !launch.ready(cx) {
                return None;
            }
            launch.active = false;
            let message = launch.message.read(cx).value().trim().to_string();
            let items =
                std::mem::take(&mut launch.attachments).into_iter().map(|a| (a.draft, a.branch.read(cx).value().to_string(), a.fresh)).collect::<Vec<_>>();
            let choices = std::mem::take(&mut launch.choices);
            launch.close_menu();
            launch.detached.clear();
            launch.saved_checkout = None;
            Some((items, message, choices))
        });
        let Some((items, message, choices)) = launched else { return };
        self.run_tickets(items, message, choices, send, window, cx);
    }

    fn run_tickets(
        &mut self,
        items: Vec<(TicketDraft, String, bool)>,
        message: String,
        choices: Choices,
        send: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let enabled = self.agents.board_run_offered();
        let single = items.len() == 1;
        let access = if self.agents.provider_info(&choices.pick.provider).never_asks() {
            "full".to_string()
        } else if choices.pick.access.is_empty() {
            self.store.agents.access().to_string()
        } else {
            choices.pick.access.clone()
        };
        let mut open = None;
        for (mut draft, name, fresh) in items {
            let available = fresh || draft.id.as_deref().is_some_and(|id| self.ticket(id).is_some_and(can_review));
            if send && available && single {
                open = draft.id.clone();
            }
            if send && available && enabled {
                draft.provider = choices.pick.provider.clone();
                if let Some(base) = &choices.base {
                    draft.base = base.clone();
                }
                let run = TicketRun {
                    model: choices.pick.model.clone(),
                    effort: choices.pick.effort.clone(),
                    access: access.clone(),
                    plan: choices.plan,
                    options: choices.pick.options.clone(),
                    name: if choices.local { String::new() } else { name },
                    pr: choices.pr.clone(),
                    local: choices.local,
                    message: message.clone(),
                };
                self.outbox.local.board_run(draft, run);
            } else if send && available {
                let restarting = draft.id.as_deref().and_then(|id| self.ticket(id)).filter(|t| t.state == State::Live).map(|t| t.id.clone());
                if let Some(id) = restarting {
                    self.outbox.local.board_start(&id);
                } else {
                    self.outbox.local.board_save(draft, true);
                }
            }
        }
        self.board.update(cx, |b, cx| {
            if send {
                b.close_page();
                if open.is_some() || b.preview.as_ref().is_some_and(|p| p.full) {
                    b.preview = None;
                }
                b.selection.picked.clear();
            }
            cx.notify();
        });
        window.focus(&self.root, cx);
        self.board_changed(cx);
        if let Some(id) = open {
            if self.ticket(&id).is_some() {
                self.open_preview(id, true, window, cx);
            } else {
                self.board.update(cx, |b, _| b.launch.focus_after_send = Some(id));
            }
        }
        cx.notify();
    }

    pub(crate) fn board_sent_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.board.read(cx).launch.focus_after_send.clone().filter(|id| self.ticket(id).is_some()) else { return };
        self.board.update(cx, |b, _| b.launch.focus_after_send = None);
        if self.screen == crate::desktop::chrome::Screen::Board {
            self.open_preview(id, true, window, cx);
        }
    }
}
