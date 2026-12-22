use super::description;
use super::logic::{Action, Col, Field, Surface, column, opens, priority_name};
use super::parts::{priority_glyph, status_glyph};
use super::preview::DetailEvent;
use super::{Board, BoardEvent, Menu};
use crate::bots::origin::filed_line;
use crate::util::{ago_long, now_ms};
use agents::tickets::Ticket;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;
use theme::*;
use ui::Variant;

enum Property {
    Status,
    Field(Field),
}

fn detail_date(at: i64) -> Option<String> {
    (at > 0).then(|| chrono::DateTime::from_timestamp_millis(at)).flatten().map(|date| date.with_timezone(&chrono::Local).format("%-d %b, %H:%M").to_string())
}

fn property_row(name: &'static str, value: impl IntoElement) -> Div {
    div()
        .min_h(px(28.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().w(px(76.)).flex_none().pl(px(6.)).text_size(px(12.)).text_color(TEXT_3).child(i18n::t(name)))
        .child(value)
}

fn property_value() -> Div {
    div()
        .min_h(px(24.))
        .flex_1()
        .min_w_0()
        .px(px(6.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(7.))
        .rounded(px(8.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(TEXT_BODY)
}

impl Board {
    pub(super) fn ticket_page_bar(&self, cx: &mut Context<Self>) -> (Div, Div) {
        self.page_ticket().and_then(|id| self.ticket(id)).map_or_else(|| (div(), div()), |ticket| self.detail_bar(ticket, cx))
    }

    pub(super) fn detail_nav(&self, ticket: &Ticket, cx: &mut Context<Self>) -> Div {
        let key = self.extra(ticket).key.clone();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(status_glyph(super::logic::shown(ticket), ticket.status))
            .children(key.map(|key| div().font_family(MONO).text_size(px(11.5)).text_color(TEXT_3).child(key)))
            .child(self.detail_steps(cx))
    }

    pub(super) fn detail_steps(&self, cx: &mut Context<Self>) -> Div {
        let navigator = |id, glyph, delta, cx: &mut Context<Self>| {
            ui::icon_button_sized(id, glyph, 24., TEXT_3)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Detail(DetailEvent::Step(delta)))))
        };
        div().flex().flex_none().items_center().gap(px(1.)).child(navigator("detail-prev", "chevron-up", -1, cx)).child(navigator(
            "detail-next",
            "chevron-down",
            1,
            cx,
        ))
    }

    pub(super) fn detail_close(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::icon_button_sized("detail-close", "x", 22., TEXT_3)
            .flex_none()
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Detail(DetailEvent::Close))))
    }

    pub(super) fn detail_tools(&self, ticket: &Ticket, peek: bool, cx: &mut Context<Self>) -> Div {
        let id = ticket.id.clone();
        let open = matches!(&self.menu, Some(Menu::Card { id: current, .. }) if current == &id);
        let menu = ui::popover_trigger(
            ui::icon_button_sized("detail-more", "more", 28., TEXT_3),
            open,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| this.open_card_menu(&id, event.position, None, cx)),
        );
        let id = ticket.id.clone();
        let expand = peek.then(|| {
            ui::icon_button_sized("detail-expand", "external", 28., TEXT_3)
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Open(id.clone()))))
        });
        div().flex().flex_none().items_center().gap(px(4.)).child(menu).children(expand).children((!peek).then(|| self.detail_close(cx)))
    }

    pub(super) fn detail_bar(&self, ticket: &Ticket, cx: &mut Context<Self>) -> (Div, Div) {
        let board = ui::button("detail-board", Variant::Ghost, None, i18n::t("Board"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Detail(DetailEvent::Close))));
        let crumb = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(board)
            .child(icon("chevron-right", 11., TEXT_4))
            .child(self.detail_nav(ticket, cx));
        let right = div().flex().items_center().gap(px(8.)).children(self.detail_actions(ticket, cx)).child(self.detail_tools(ticket, false, cx));
        (crumb, right)
    }

    fn detail_action(&self, ticket: &Ticket, button: Stateful<Div>, action: Action, cx: &mut Context<Self>) -> Stateful<Div> {
        let ticket_id = ticket.id.clone();
        button.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(BoardEvent::Action { action, id: ticket_id.clone() });
        }))
    }

    pub(super) fn detail_actions(&self, ticket: &Ticket, cx: &mut Context<Self>) -> Option<Div> {
        let extra = self.extra(ticket);
        let col = column(ticket);
        let primary = match col {
            Col::Queued => {
                let start = ui::button("detail-start-now", Variant::Primary, Some("play"), i18n::t("Start now"));
                let id = ticket.id.clone();
                Some(if self.busy < self.tickets.limit {
                    start.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Detail(DetailEvent::StartQueued(id.clone())))))
                } else {
                    start.opacity(0.45).cursor_default()
                })
            }
            Col::Working if opens(ticket, extra.reach).is_some() => {
                let label = i18n::t(if extra.reach.session { "Open session" } else { "Open worktree" });
                Some(self.detail_action(ticket, ui::button("detail-open-session", Variant::Primary, Some("external"), label), Action::Open, cx))
            }
            Col::Done if opens(ticket, extra.reach).is_some() => Some(self.detail_action(
                ticket,
                ui::button("detail-create-pr", Variant::Primary, Some("pull-request"), i18n::t("Create PR")),
                Action::CreatePr,
                cx,
            )),
            Col::InReview => extra.pr.as_ref().map(|pr| {
                let id = ticket.id.clone();
                ui::button("detail-open-pr", Variant::Primary, Some("external"), i18n::tf("Open PR #{}", &[&pr.number.to_string()]))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Detail(DetailEvent::OpenPr(id.clone())))))
            }),
            Col::Closed => {
                Some(self.detail_action(ticket, ui::button("detail-restore", Variant::Primary, Some("redo"), i18n::t("Restore")), Action::Restore, cx))
            }
            _ => None,
        };
        let secondary =
            match col {
                Col::Done if self.detail_files().is_some() => {
                    let id = ticket.id.clone();
                    Some(ui::button("detail-open-diff", Variant::Secondary, Some("diff-multiple"), i18n::t("Open diff")).on_click(
                        cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Detail(DetailEvent::OpenDiff { id: id.clone(), path: None }))),
                    ))
                }
                Col::Working if extra.reach.session => {
                    Some(self.detail_action(ticket, ui::button("detail-stop", Variant::Secondary, Some("stop"), i18n::t("Stop agent")), Action::Stop, cx))
                }
                Col::Queued => Some(
                    ui::button("detail-back-todo", Variant::Secondary, None, i18n::t("Move back to To do"))
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::MovePageBack))),
                ),
                _ => None,
            };
        (primary.is_some() || secondary.is_some()).then(|| div().flex().items_center().flex_wrap().gap(px(8.)).children(secondary).children(primary))
    }

    fn clickable_property(&self, t: &Ticket, property: Property, value: Div, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = t.id.clone();
        let anchor = std::rc::Rc::new(std::cell::Cell::new(Point::default()));
        let element = match property {
            Property::Status => "detail-status",
            Property::Field(Field::Priority) => "detail-priority",
            _ => "detail-labels",
        };
        let marker = matches!(property, Property::Status).then(|| {
            let anchor = anchor.clone();
            canvas(move |bounds, _, _| anchor.set(bounds.bottom_left()), |_, _, _, _| {}).absolute().inset_0()
        });
        value.id(element).relative().children(marker).cursor_pointer().on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| match property {
            Property::Status => cx.emit(BoardEvent::OpenMenu(Menu::Status { id: id.clone(), at: anchor.get() + point(px(0.), px(4.)) })),
            Property::Field(field) => this.open_card_menu(&id, ev.position(), Some(field), cx),
        }))
    }

    pub(super) fn detail_properties(&self, ticket: &Ticket, cx: &mut Context<Self>) -> Div {
        let col = column(ticket);
        let extra = self.extra(ticket);
        let detail = self.side.detail.as_ref();
        let key = ticket.id.clone();
        let editing = self.page_ticket() == Some(&ticket.id) && col.lifts();
        let shown = super::logic::shown(ticket);
        let status = property_value().child(status_glyph(shown, ticket.status)).child(i18n::t(shown.name()));
        let filed_by = extra
            .filer
            .as_ref()
            .map(|filer| property_row("Filed by", property_value().child(ui::bot_face(filer.face, 16., ui::Light::Off, filer.deleted)).child(filer.label())));
        let priority = property_value().child(priority_glyph(ticket.priority)).child(priority_name(ticket.priority));
        let labels = property_value()
            .children(ticket.labels.is_empty().then(|| div().text_color(TEXT_3).child(i18n::t("Add label"))))
            .children(ticket.labels.iter().map(|label| self.label_tag(label)));
        let branch = extra
            .branch
            .as_ref()
            .filter(|branch| !branch.is_empty())
            .map(|branch| {
                property_value().child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(branch.clone())).child(
                    ui::icon_button_sized("detail-copy-branch", "copy", 24., TEXT_3).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(BoardEvent::Action { action: Action::CopyBranch, id: key.clone() });
                    })),
                )
            })
            .unwrap_or_else(|| property_value().text_color(TEXT_3).child(i18n::t("Created when it starts")));
        let live_agent = property_value().child(theme::provider_icon(&ticket.provider, 13., TEXT_2)).child(self.agent_name(&ticket.provider));
        let live_project = property_value().child(icon("folder", 13., TEXT_3)).child(self.repo_name(&ticket.folder));
        let live_base =
            property_value().child(icon("branch", 12., TEXT_3)).child(div().font_family(MONO).text_size(px(12.)).child(if ticket.base.is_empty() {
                i18n::t("Default branch").into()
            } else {
                ticket.base.clone()
            }));
        let field = |this: &Board, which, cx: &mut Context<Self>| this.field_chip(Surface::Page, which, cx);
        let priority = if editing {
            field(self, Field::Priority, cx).into_any_element()
        } else {
            self.clickable_property(ticket, Property::Field(Field::Priority), priority, cx).into_any_element()
        };
        let labels = if editing {
            field(self, Field::Labels, cx).into_any_element()
        } else {
            self.clickable_property(ticket, Property::Field(Field::Labels), labels, cx).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .child(property_row("Status", self.clickable_property(ticket, Property::Status, status, cx)))
            .children(filed_by)
            .child(property_row("Priority", priority))
            .child(property_row("Labels", labels))
            .child(property_row("Agent", if editing { field(self, Field::Agent, cx) } else { live_agent }))
            .child(property_row("Project", if editing { field(self, Field::Project, cx) } else { live_project }))
            .child(property_row("Base", if editing { field(self, Field::Base, cx) } else { live_base }))
            .child(property_row("Branch", branch))
            .children(
                detail
                    .filter(|_| extra.branch.is_some())
                    .map(|d| property_row("Machine", property_value().font_family(MONO).text_size(px(12.)).child(d.machine.clone()))),
            )
            .children(detail.and_then(|d| d.run.as_ref()).and_then(|run| {
                let model = run.model.as_ref()?;
                let options = [run.effort.as_deref(), run.access.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                Some(property_row(
                    "Model",
                    property_value()
                        .child(theme::provider_icon(&ticket.provider, 13., TEXT_2))
                        .child(agents::model_name(model))
                        .children((!options.is_empty()).then(|| div().text_color(TEXT_3).child(format!("· {options}")))),
                ))
            }))
            .children((ticket.changed_at > 0).then(|| property_row("Updated", property_value().child(ago_long(ticket.changed_at, now_ms())))))
            .children(detail_date(ticket.created_at).map(|date| property_row("Created", property_value().child(date))))
    }

    pub(super) fn detail_title(&self, ticket: &Ticket, peek: bool, cx: &mut Context<Self>) -> Div {
        let (size, line_height) = if peek { (14., 20.) } else { (16., 22.) };
        if self.page_ticket() == Some(&ticket.id) && column(ticket).lifts() {
            let form = &self.form;
            let title = Input::new(&form.title).appearance(false).p_0().h(px(line_height)).text_size(px(size)).font_weight(FontWeight::SEMIBOLD);
            let description = if form.describing {
                description::editor(&form.prompt, cx).into_any_element()
            } else {
                self.description_preview(&ticket.id, cx).into_any_element()
            };
            return div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(self.filed_header(ticket))
                .child(title)
                .children(
                    form.title_error.then(|| div().text_size(px(12.)).text_color(FAILED).child(i18n::t("A ticket needs a title — kept the previous one."))),
                )
                .child(description);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(self.filed_header(ticket))
            .child(div().text_size(px(size)).line_height(px(line_height)).font_weight(FontWeight::SEMIBOLD).child(ticket.title.clone()))
            .child(if ticket.prompt.is_empty() || ticket.prompt == ticket.title {
                div()
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(TEXT_3)
                    .child(i18n::t("No description. The agent got the title alone."))
                    .into_any_element()
            } else {
                description::read(&ticket.id, &ticket.prompt).into_any_element()
            })
            .children(
                (!ticket.agent_id.is_empty())
                    .then(|| div().text_size(px(12.)).text_color(TEXT_3).child(i18n::tf("Sent to {} when it started.", &[&self.agent_name(&ticket.provider)]))),
            )
    }

    /// "Filed by CI Watch · run Dec 1 9:00", above the title of a ticket a bot filed.
    fn filed_header(&self, ticket: &Ticket) -> Option<Div> {
        let filer = self.extra(ticket).filer.as_ref()?;
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child(ui::bot_face(filer.face, 16., ui::Light::Off, filer.deleted))
                .child(div().min_w_0().truncate().child(filed_line(ticket, filer))),
        )
    }

    /// The description as it reads; a double-click opens its editor.
    fn description_preview(&self, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let text = self.form.prompt.read(cx).value().to_string();
        let shown = if text.trim().is_empty() {
            div()
                .min_h(px(38.))
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(TEXT_3)
                .child(i18n::t("Double-click to add a description"))
                .into_any_element()
        } else {
            description::read(id, &text).into_any_element()
        };
        div().id("board-description-preview").child(shown).capture_any_mouse_down(
            // Capture, since the Markdown's text selection takes the press first.
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left && event.click_count == 2 {
                    // Keeps the root from taking focus back from the editor on this same press.
                    window.prevent_default();
                    this.edit_description(window, cx);
                }
            }),
        )
    }

    pub(super) fn edit_description(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form.describing = true;
        self.form.prompt.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub(super) fn detail_changes(&self, ticket: &Ticket, cx: &mut Context<Self>) -> Option<Div> {
        let (files, _) = self.detail_files()?;
        let open = self.form.changes_open.unwrap_or(column(ticket) == Col::InReview);
        let (added, removed) = self.detail_totals();
        let header = div()
            .id("detail-changes")
            .h(px(36.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .child(icon(if open { "chevron-down" } else { "diff-multiple" }, 13., TEXT_2))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(i18n::t("Changes")))
            .child(ui::meta_diff(added, removed, 11.5))
            .child(div().text_color(TEXT_3).child(i18n::tf(if files.len() == 1 { "{} file" } else { "{} files" }, &[&files.len().to_string()])))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.form.changes_open = Some(!open);
                cx.notify();
            }));
        let rows = open.then(|| {
            let id = ticket.id.clone();
            let list = uniform_list(
                "board-detail-files",
                files.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let Some((files, _)) = this.detail_files() else { return Vec::new() };
                    range
                        .filter_map(|index| files.get(index).map(|file| (index, file)))
                        .map(|(index, file)| {
                            let id = id.clone();
                            let path = file.path.clone();
                            div()
                                .id(("detail-change-file", index))
                                .w_full()
                                .h(px(32.))
                                .px(px(12.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .border_t_1()
                                .border_color(HAIRLINE)
                                .cursor_pointer()
                                .hover(|s| s.bg(FILL_1))
                                .child(div().min_w_0().flex_1().font_family(MONO).text_size(px(11.5)).truncate().child(file.path.clone()))
                                .child(ui::meta_diff(file.added, file.removed, 11.5))
                                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.emit(BoardEvent::Detail(DetailEvent::OpenDiff { id: id.clone(), path: Some(path.clone()) }));
                                }))
                                .into_any_element()
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.form.files_scroll)
            .size_full()
            .on_scroll(ui::nested_scroll::inner_wheel(&self.form.files_scroll, &self.form.files_wheel, &self.form.detail_wheel));
            div().relative().h(px(files.len().min(8) as f32 * 32.)).child(list).vertical_scrollbar(&self.form.files_scroll)
        });
        Some(div().rounded(px(12.)).border(px(1.)).border_color(HAIRLINE).text_size(px(12.)).line_height(px(16.)).child(header).children(rows))
    }

    pub(super) fn detail_page(&self, ticket: &Ticket, cx: &mut Context<Self>) -> Div {
        let main = div()
            .w_full()
            .max_w(px(760.))
            .mx_auto()
            .px(px(32.))
            .pt(px(32.))
            .pb(px(64.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(self.detail_title(ticket, false, cx))
            .children(self.detail_attention(ticket, cx))
            .children(self.detail_changes(ticket, cx))
            .child(self.detail_activity(ticket, cx));
        let aside = div()
            .id("detail-page-properties")
            .w(px(300.))
            .flex_none()
            .min_h_0()
            .px(px(12.))
            .py(px(16.))
            .bg(FILL_1)
            .border_l_1()
            .border_color(HAIRLINE)
            .overflow_y_scroll()
            .child(self.detail_properties(ticket, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(
                div()
                    .id("detail-page-main")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.form.detail_scroll)
                    .on_scroll(ui::nested_scroll::outer_wheel(&self.form.detail_scroll, &self.form.detail_wheel))
                    .child(main),
            )
            .child(aside)
    }

    pub(super) fn ticket_page(&self, cx: &mut Context<Self>) -> Div {
        self.page_ticket().and_then(|id| self.ticket(id)).map_or_else(div, |ticket| self.detail_page(ticket, cx))
    }
}
