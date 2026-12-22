use super::logic::{Action, Col, Field, Landing, Quick, Slot, Tone, action_field, activity, column, landing, note, quick, reorders_nothing};
use super::parts::{agent_mark, note_kind, priority_glyph, project_mark, status_glyph};
use super::{Board, BoardEvent, Menu, Message};
use crate::bots::origin::Filer;
use crate::desktop::alerts::answer_row;
use crate::util::{ago, now_ms};
use agents::tickets::{ClosedWhy, Ticket};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::{card_pill as pill, quick_button};

#[derive(Clone)]
pub(super) struct DragTicket {
    pub(super) id: String,
    pub(super) from: Col,
    title: String,
}

impl Render for DragTicket {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        ui::pop(div())
            .w(px(264.))
            .p(px(10.))
            .rounded(px(CARD_RADIUS))
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT)
            .line_clamp(2)
            .child(self.title.clone())
    }
}

fn closed_label(why: ClosedWhy) -> &'static str {
    i18n::t(match why {
        ClosedWhy::Merged => "Merged",
        ClosedWhy::Deleted => "Worktree deleted",
        ClosedWhy::Closed => "Closed",
    })
}

impl Board {
    pub(super) fn ticket_note(&self, t: &Ticket, slot: Slot) -> Option<(String, Tone)> {
        let extra = self.extra(t);
        note(t, slot, extra.activity.as_deref(), extra.asking.clone())
    }

    /// A card's note: a needs-you note leads with its kind and mark, the rest is a quiet line.
    fn note_line(&self, t: &Ticket, slot: Slot) -> Option<Div> {
        let (text, tone) = self.ticket_note(t, slot)?;
        let line = div().text_size(px(12.)).line_height(px(16.)).line_clamp(2);
        Some(match note_kind(tone) {
            Some((mark, kind, ink)) => {
                let lead = HighlightStyle { color: Some(ink.into()), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
                let said = StyledText::new(format!("{kind}  {text}")).with_highlights([(0..kind.len(), lead)]);
                let mark = div().h(px(16.)).flex().flex_none().items_center().child(icon(mark, 12., if tone == Tone::Failed { FAILED } else { TEXT }));
                div().flex().items_start().gap(px(5.)).child(mark).child(line.flex_1().min_w_0().text_color(TEXT).child(said))
            }
            None => line.text_color(TEXT_3).child(text),
        })
    }

    pub(super) fn act(&mut self, action: Action, id: &str, cx: &mut Context<Self>) {
        if let (Action::AskBot, Some(Menu::Card { at, .. })) = (action, self.menu.as_ref()) {
            self.menu = Some(Menu::AskBot { id: id.to_string(), at: *at });
            cx.notify();
            return;
        }
        if let (Some(field), Some(Menu::Card { sub, .. })) = (action_field(action), self.menu.as_mut()) {
            *sub = Some(field);
            cx.notify();
            return;
        }
        cx.emit(BoardEvent::Action { action, id: id.to_string() });
    }

    pub(super) fn drop_ticket(&mut self, id: &str, from: Col, to: Col, before: Option<&str>, cx: &mut Context<Self>) {
        if reorders_nothing(from, to, self.order) {
            return;
        }
        match landing(id, from, to, before) {
            Some(Landing::Start) if to == Col::Working => cx.emit(BoardEvent::Review(vec![id.to_string()])),
            Some(Landing::Start) => cx.emit(BoardEvent::Send(Message::Start(id.to_string()))),
            Some(Landing::Move { column, before }) => cx.emit(BoardEvent::Send(Message::Move { id: id.to_string(), to: column, before })),
            None => {}
        }
        cx.notify();
    }

    pub(super) fn ticket_labels(&self, t: &Ticket) -> Vec<Div> {
        t.labels.iter().filter(|_| self.props.labels).map(|l| self.label_tag(l)).collect()
    }

    pub(super) fn open_card_menu(&mut self, id: &str, at: Point<Pixels>, sub: Option<Field>, cx: &mut Context<Self>) {
        cx.emit(BoardEvent::OpenMenu(Menu::Card { id: id.to_string(), at, sub }));
    }

    /// `row`, running `action` on ticket `id` without opening the ticket.
    fn quick_click(&self, row: Stateful<Div>, action: Action, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = id.to_string();
        row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.act(action, &id, cx);
        }))
    }

    /// What the ticket offers at a glance, its buttons side by side.
    pub(super) fn ticket_quick(&self, t: &Ticket, col: Col, cx: &mut Context<Self>) -> Option<Div> {
        let id = &t.id;
        let button = |name: &str| SharedString::from(format!("ticket-{name}-{id}"));
        let extra = self.extra(t);
        if col == Col::NeedsYou && extra.question {
            let ticket = id.clone();
            let answer = ink_button(button("answer"), "reply", i18n::t("Answer")).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(BoardEvent::Peek(ticket.clone()));
            }));
            return Some(div().flex().items_center().child(answer));
        }
        let found = quick(t, col, extra.answer.is_some(), extra.reach, extra.pr.is_some())?;
        let request = extra.answer.as_deref().unwrap_or_default();
        let buttons = match found {
            Quick::Start => vec![self.quick_click(quick_button(button("start"), Some("play"), i18n::t("Start…")), Action::Start, id, cx)],
            Quick::StartAgain => vec![self.quick_click(ink_button(button("again"), "reload", i18n::t("Start again")), Action::StartAgain, id, cx)],
            Quick::CreatePr => vec![self.quick_click(quick_button(button("pr"), Some("pull-request"), i18n::t("Create PR")), Action::CreatePr, id, cx)],
            Quick::Answer => answer_row("ticket", id)
                .into_iter()
                .map(|(row, decision)| {
                    let request = request.to_string();
                    row.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(BoardEvent::Answer { request: request.clone(), decision });
                    }))
                })
                .collect(),
        };
        Some(div().flex().flex_none().items_center().gap(px(4.)).mt(px(1.)).children(buttons))
    }

    /// The pills for what the ticket has: its PR, its diff, how it closed.
    pub(super) fn ticket_pills(&self, t: &Ticket, slot: Slot) -> Vec<Div> {
        let extra = self.extra(t);
        let pr = extra.pr.as_ref().map(|pr| {
            let (name, color) = pr.glyph;
            pill().child(icon(name, 12., color)).child(format!("#{}", pr.number)).when(pr.green, |d| d.child(ui::seal(12.)))
        });
        let closed = (slot.col == Col::Closed).then(|| pill().child(closed_label(t.closed_why)));
        [pr, closed].into_iter().flatten().collect()
    }

    pub(super) fn ticket_status(&self, t: &Ticket, slot: Slot, cx: &mut Context<Self>) -> AnyElement {
        let id = t.id.clone();
        div()
            .id(SharedString::from(format!("ticket-status-{id}")))
            .size(px(20.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_3))
            .child(status_glyph(slot.col, t.status))
            .on_click(cx.listener(move |_, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(BoardEvent::OpenMenu(Menu::Status { id: id.clone(), at: e.position() }));
            }))
            .into_any_element()
    }

    pub(super) fn ticket_priority(&self, t: &Ticket, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = t.id.clone();
        div()
            .id(SharedString::from(format!("ticket-priority-{id}")))
            .size(px(20.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .when(!column(t).finished(), |d| d.cursor_pointer().hover(|s| s.bg(FILL_3)))
            .child(priority_glyph(t.priority))
            .when(!column(t).finished(), |d| {
                d.on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_card_menu(&id, e.position(), Some(Field::Priority), cx);
                }))
            })
    }

    fn ticket_body(&self, t: &Ticket, slot: Slot, cx: &mut Context<Self>) -> Div {
        let props = self.props;
        let meta_ink = if is_dark() { TEXT_2 } else { TEXT_3 };
        let title = div()
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if slot.col.finished() { meta_ink } else { TEXT })
            .line_clamp(2)
            .child(self.mark_search(&t.title));
        let agent = props.agent.then(|| agent_mark(&t.provider, self.agent_name(&t.provider)).text_color(meta_ink));
        let key = self.extra(t).key.clone().filter(|_| props.id).map(|k| div().flex_none().font_family(MONO).text_size(px(11.5)).text_color(meta_ink).child(k));
        let filer = self.extra(t).filer.as_ref().map(|f| filer_mark(f, meta_ink));
        let at_cursor = self.selection.cursor.as_ref() == Some(&t.id);
        let menu_id = t.id.clone();
        let open = matches!(&self.menu, Some(Menu::Card { id, .. }) if id == &t.id);
        let more = ui::icon_button_sized(SharedString::from(format!("ticket-more-{}", t.id)), "more", 18., TEXT_3)
            .when(!at_cursor, |button| button.opacity(0.).group_hover("board-ticket-card", |s| s.opacity(1.)))
            .on_click(|_, _, cx| cx.stop_propagation());
        let more = ui::popover_trigger(
            more,
            open,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.open_card_menu(&menu_id, event.position, None, cx);
            }),
        );
        let top = div()
            .h(px(18.))
            .flex()
            .items_center()
            .gap(px(6.))
            .children(key)
            .children(filer)
            .children(self.groups.active().then(|| status_glyph(slot.col, t.status)))
            .child(div().flex_1())
            .children(agent)
            .child(more);
        // A To do card starts from its menu or ⌘↵; only cards that wait on you carry a button.
        let quick = (slot.col != Col::Todo).then(|| self.ticket_quick(t, slot.col, cx)).flatten();
        let labels = self.ticket_labels(t);
        let project = props.project.then(|| project_mark(self.repo_name(&t.folder)));
        let tail = match self.extra(t).diff {
            Some((added, removed)) => Some(div().flex_none().font_family(MONO).child(ui::meta_diff(added, removed, 11.5)).into_any_element()),
            None => props.updated.then(|| div().flex_none().text_size(px(11.5)).text_color(meta_ink).child(ago(activity(t), now_ms())).into_any_element()),
        };
        let pills = self.ticket_pills(t, slot);
        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .min_h(px(20.))
            .children(props.priority.then(|| self.ticket_priority(t, cx)))
            .children(labels)
            .children(project)
            .children(self.displayed_branch(t))
            .children(pills)
            .child(div().flex_1())
            .children(tail);
        div().flex().flex_col().gap(px(5.)).child(top).child(title).children(self.note_line(t, slot)).children(quick).child(meta)
    }

    pub(super) fn ticket_shell(&self, row: Stateful<Div>, t: &Ticket, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, menu_id, hover_id) = (t.id.clone(), t.id.clone(), t.id.clone());
        let cursor_at = self.selection.cursor_at.clone();
        let marks_cursor = self.selection.cursor.as_ref() == Some(&t.id);
        let mark = marks_cursor.then(|| canvas(move |b, _, _| cursor_at.set(b.bottom_left()), |_, _, _, _| {}).absolute().inset_0());
        let row = row.relative().children(mark).on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            if *hovered && this.selection.cursor.as_ref() != Some(&hover_id) {
                this.selection.cursor = Some(hover_id.clone());
                cx.notify();
            }
        }));
        row.cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.modifiers().shift {
                    this.pick_range(&id, cx);
                } else {
                    cx.emit(BoardEvent::Peek(id.clone()));
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.open_card_menu(&menu_id, e.position, None, cx)))
    }

    pub(super) fn ticket_card(&self, slot: Slot, cx: &mut Context<Self>) -> AnyElement {
        let Some(t) = self.shown_ticket(slot.col, slot.index) else { return div().into_any_element() };
        if !self.has_extra(t, cx) {
            return div().into_any_element();
        }
        let col = slot.col;
        let dark = is_dark();
        let (picked, at_cursor) = (self.selection.picked.contains(&t.id), self.selection.cursor.as_ref() == Some(&t.id));
        let hoverable = !picked;
        let rest = if col == Col::NeedsYou { card_shadow(SEPARATOR_STRONG, 1.) } else { card_shadow(SEPARATOR, 0.5) };
        let card = div()
            .id(SharedString::from(format!("ticket-{}", t.id)))
            .group("board-ticket-card")
            .pl(px(12.))
            .pr(px(10.))
            .py(px(7.))
            .rounded(px(CARD_RADIUS))
            .bg(if dark { POPOVER } else { SURFACE_RAISED })
            .shadow(rest)
            .when(col.finished() && !dark, |d| d.opacity(0.6))
            .when(hoverable && !at_cursor, |d| d.hover(|s| s.shadow(card_shadow(SEPARATOR_STRONG, 0.5))))
            .when(at_cursor, |d| d.shadow(vec![ui::ring(ACCENT_RING, 1.5)]))
            .when(picked && !dark, |d| d.bg(ACCENT_TINT))
            .when(picked, |d| d.shadow(vec![ui::ring(if dark { ACCENT_RING } else { TEXT_3 }, 1.5)]))
            .child(self.ticket_body(t, slot, cx));
        let card = self.ticket_shell(card, t, cx).when(col.lifts() && !self.groups.active(), |d| {
            let before = t.id.clone();
            d.on_drag(DragTicket { id: t.id.clone(), from: col, title: t.title.clone() }, |d, _, _, cx| cx.new(|_| d.clone())).on_drop(cx.listener(
                move |this, d: &DragTicket, _, cx| {
                    cx.stop_propagation();
                    this.drop_ticket(&d.id, d.from, col, Some(&before), cx);
                },
            ))
        });
        div().w_full().px(px(8.)).pb(px(6.)).child(card).into_any_element()
    }
}

const CARD_RADIUS: f32 = 12.;

/// The bot that filed a card, after its number: its face and name, cut short before the agent's logo is.
pub(super) fn filer_mark(filer: &Filer, ink: Token) -> Stateful<Div> {
    let label = filer.label();
    let tip = i18n::tf("Filed by {}", &[&label]);
    div()
        .id(SharedString::from(format!("ticket-filer-{label}")))
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(5.))
        .overflow_hidden()
        .text_size(px(12.))
        .text_color(ink)
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(ui::bot_face(filer.face, 16., ui::Light::Off, filer.deleted))
        .child(div().min_w_0().truncate().child(label))
}

fn card_shadow(edge: Token, width: f32) -> Vec<BoxShadow> {
    vec![ui::ring(edge, width), ui::shadow(SHADOW, 1., 1.)]
}

/// A card's loud action: ink on the page's own colour.
fn ink_button(id: SharedString, glyph: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(24.))
        .pl(px(7.))
        .pr(px(9.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .rounded(px(12.))
        .cursor_pointer()
        .bg(TEXT)
        .hover(|s| s.opacity(0.9))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ON_TEXT)
        .whitespace_nowrap()
        .child(icon(glyph, 11., ON_TEXT))
        .child(label)
}
