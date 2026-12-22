use super::Layout;
use super::description;
use super::logic::{Body, Field, Surface, body, draft_text, tab_for_new};
use super::parts::{TITLE_PLACEHOLDER, kbd, slot_meter};
use super::values::{Picks, Values, aim_filter, default_folder, needs_aim};
use super::{Board, BoardEvent};
use crate::desktop::Desktop;
use agents::tickets::TicketDraft;
use gpui_kit::component::input::{Input, InputEditsEvent, InputEvent, InputState, TextareaState};
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::Variant;

const HERO_WIDTH: f32 = 680.;
const SHEET_WIDTH: f32 = 720.;

#[derive(Clone, Copy)]
pub(crate) enum Submit {
    Add,
    Review,
    Start,
}

pub struct Composer {
    pub(super) title: Entity<InputState>,
    pub(super) description: Entity<TextareaState>,
    pub(super) picks: Picks,
    pub(super) open: bool,
    more: bool,
    restored: bool,
    missing_title: bool,
}

impl Composer {
    pub fn new(window: &mut Window, cx: &mut Context<Board>) -> (Self, Vec<Subscription>) {
        let title = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::t(TITLE_PLACEHOLDER)));
        let description = cx.new(|cx| description::input(window, cx, 3, 9));
        let subs = vec![
            cx.subscribe(&title, |this, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.composer.missing_title = false;
                }
                cx.notify();
            }),
            cx.subscribe(&description, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe_in(&description, window, |_, input, edits: &InputEditsEvent, window, cx| {
                crate::composer::rich::rich_typed(input, edits, window, cx);
            }),
        ];
        (Self { title, description, picks: Picks::new(Values::new_in(String::new())), open: false, more: false, restored: false, missing_title: false }, subs)
    }

    fn typed(&self, cx: &App) -> bool {
        !self.title.read(cx).value().is_empty() || !self.description.read(cx).value().is_empty()
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Board>) {
        self.title.update(cx, |s, cx| s.set_value("", window, cx));
        self.description.update(cx, |s, cx| s.set_value("", window, cx));
        self.restored = false;
        self.missing_title = false;
    }
}

impl Board {
    pub(super) fn aim(&mut self, projects: &[String], current: Option<&str>) -> Option<String> {
        let filter = aim_filter(self.filters.project.only().map(String::as_str), projects);
        if !needs_aim(&self.composer.picks.values.folder, filter, projects) {
            return None;
        }
        let folder = default_folder(filter, current, projects.first().map(String::as_str));
        if folder == self.composer.picks.values.folder {
            return None;
        }
        self.composer.picks.values.set_folder(folder.clone());
        Some(folder)
    }

    pub(crate) fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.composer.open {
            self.composer.restored = self.composer.typed(cx);
        }
        self.composer.open = !self.composer_is_inline();
        self.composer.title.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub(super) fn composer_is_inline(&self) -> bool {
        self.received && body(self.layout == Layout::List, self.tickets.tickets.len(), self.rows.len(), self.hidden) == Body::Hero
    }

    pub(crate) fn sheet_open(&self) -> bool {
        self.composer.open && !self.composer_is_inline() && self.page.is_none()
    }

    pub(crate) fn hide_composer(&mut self) {
        self.composer.open = false;
    }

    pub(crate) fn close_composer(&mut self, cx: &mut Context<Self>) {
        self.composer.open = false;
        self.close_menu();
        cx.emit(BoardEvent::FocusRoot);
        cx.notify();
    }

    pub(super) fn new_button(&self, compact: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let primary = self.asking == 0;
        div()
            .id("board-new")
            .h(px(32.))
            .pl(px(10.))
            .pr(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .rounded(px(16.))
            .cursor_pointer()
            .when(primary, ui::primary)
            .when(!primary, |d| d.bg(if self.sheet_open() { FILL_4 } else { FILL_3 }).hover(|s| s.bg(FILL_4)))
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if primary { ON_TEXT } else { TEXT })
            .child(icon("plus", 12., if primary { ON_TEXT } else { TEXT }))
            .child(i18n::t("New"))
            .children((!compact).then(|| if primary { super::parts::key_chip("N", rgba(0x0000001a)) } else { kbd("N") }))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.focus_composer(window, cx)))
    }

    pub(super) fn composer_draft(&self, is_repo: bool, cx: &App) -> Option<TicketDraft> {
        let c = &self.composer;
        let (title, prompt) = draft_text(&c.title.read(cx).value(), &c.description.read(cx).value());
        c.picks.values.ready(&title, &prompt, is_repo).then(|| c.picks.values.draft(&title, &prompt))
    }

    pub(super) fn composer_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let want_title = self.composer.title.focus_handle(cx).is_focused(window);
        let want_description = self.composer.description.focus_handle(cx).is_focused(window);
        if !want_title && !want_description {
            return false;
        }
        let modifiers = key.modifiers;
        if want_description && !modifiers.modified() {
            let description = self.composer.description.read(cx);
            if (key.key == "up" && description.selected_range() == (0..0)) || (key.key == "backspace" && description.value().is_empty()) {
                self.composer.title.update(cx, |s, cx| s.focus(window, cx));
                return true;
            }
        }
        if key.key == "tab" && modifiers.number_of_modifiers() == u8::from(modifiers.shift) {
            if modifiers.shift && want_description {
                self.composer.title.update(cx, |s, cx| s.focus(window, cx));
                return true;
            }
            if !modifiers.shift && want_title {
                self.composer.description.update(cx, |s, cx| s.focus(window, cx));
                return true;
            }
        }
        if key.key != "enter" {
            return false;
        }
        let submit = if modifiers.secondary(cx) && modifiers.number_of_modifiers() == 1 + u8::from(modifiers.shift) {
            if modifiers.shift { Submit::Start } else { Submit::Review }
        } else if (want_title && !modifiers.modified()) || (modifiers.alt && modifiers.number_of_modifiers() == 1) {
            Submit::Add
        } else {
            return false;
        };
        cx.emit(BoardEvent::Create(submit));
        true
    }

    pub(super) fn created(&mut self, start: bool, window: &mut Window, cx: &mut Context<Self>) {
        let c = &mut self.composer;
        c.open = c.open && c.more && !start;
        (c.picks.values.priority, c.picks.values.labels) = (0, Vec::new());
        c.clear(window, cx);
        self.tab = tab_for_new(self.tab, start);
        self.filters = Default::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        if c.open {
            c.title.update(cx, |s, cx| s.focus(window, cx));
        } else {
            cx.emit(BoardEvent::FocusRoot);
        }
    }

    pub(super) fn clear_reviewed_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.open = false;
        self.composer.picks.values.priority = 0;
        self.composer.picks.values.labels.clear();
        self.composer.clear(window, cx);
        self.tab = tab_for_new(self.tab, false);
        self.filters = Default::default();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
    }

    fn board_composer(&self, hero: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let c = &self.composer;
        let ready = self.composer_draft(self.side.composer_repo, cx).is_some();
        let description = c.description.focus_handle(cx).is_focused(window);
        let title_empty = c.title.read(cx).value().trim().is_empty();
        let board = cx.entity().downgrade();
        let title = Input::new(&c.title)
            .appearance(false)
            .aria_label("Title")
            .with_size(Size::Small)
            .px(px(4.))
            .py(px(0.))
            .text_size(px(16.))
            .line_height(px(22.))
            .font_weight(FontWeight::SEMIBOLD)
            .on_paste(move |clipboard, window, cx| {
                let Some(text) = clipboard.text() else { return false };
                if !text.contains('\n') {
                    return false;
                }
                board
                    .update(cx, |this, cx| {
                        let mut lines = text.lines().skip_while(|line| line.trim().is_empty());
                        let first = lines.next().unwrap_or_default().trim();
                        let description = lines.collect::<Vec<_>>().join("\n");
                        this.composer.title.update(cx, |s, cx| s.replace(first, window, cx));
                        this.composer.missing_title = false;
                        if !description.trim().is_empty() {
                            this.composer.description.update(cx, |s, cx| {
                                let existing = s.value();
                                let text = if existing.trim().is_empty() { description } else { format!("{description}\n\n{existing}") };
                                s.set_value(text, window, cx);
                                s.focus(window, cx);
                            });
                        }
                        cx.notify();
                    })
                    .is_ok()
            });
        let field = div()
            .px(px(14.))
            .pt(px(10.))
            .child(title)
            .children(
                (title_empty && c.missing_title)
                    .then(|| div().px(px(4.)).text_size(px(12.)).text_color(FAILED).child(i18n::t("Add a title — it’s what the agent starts from."))),
            )
            .child(description::editor(&c.description, cx).mx(px(4.)).mt(px(4.)));
        let head = if hero {
            div().px(px(17.)).pt(px(19.)).text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(i18n::t("What should an agent do?"))
        } else {
            let close =
                ui::icon_button_sized("board-composer-x", "x", 24., TEXT_3).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_composer(cx)));
            div()
                .pl(px(16.))
                .pr(px(10.))
                .pt(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(TEXT_2)
                .child(self.field_chip(Surface::Composer, Field::Project, cx))
                .child(icon("chevron-right", 11., TEXT_4))
                .child(div().font_weight(FontWeight::MEDIUM).text_color(TEXT).child(i18n::t("New ticket")))
                .children((c.restored && c.typed(cx)).then(|| {
                    div().flex().items_center().gap(px(6.)).child(ui::card_pill().child(i18n::t("Draft"))).child(
                        ui::button("board-draft-discard", Variant::Ghost, None, i18n::t("Discard")).h(px(24.)).on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| {
                                this.composer.clear(window, cx);
                                this.composer.title.update(cx, |s, cx| s.focus(window, cx));
                            },
                        )),
                    )
                }))
                .child(div().flex_1())
                .child(close)
        };
        let fields = hero.then_some(Field::Project).into_iter().chain([Field::Agent, Field::Priority, Field::Labels, Field::Base]);
        let chips = div()
            .px(px(18.))
            .pt(px(6.))
            .pb(px(14.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(6.)).children(fields.map(|f| self.field_chip(Surface::Composer, f, cx))))
            .child(slot_meter(self.busy, self.tickets.limit));
        let add = ui::button("board-add", Variant::Secondary, None, i18n::t("Add to To do"))
            .child(compose_keys(if description { "⌥ ↵" } else { "↵" }))
            .when(ready, |d| d.on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Create(Submit::Add)))))
            .when(!ready, |d| d.opacity(0.5).cursor_default());
        let foot = div()
            .pl(px(18.))
            .pr(px(12.))
            .py(px(10.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .border_t_1()
            .border_color(HAIRLINE)
            .justify_end()
            .child(add);
        div()
            .w_full()
            .flex()
            .flex_col()
            .bg(POPOVER)
            .rounded(px(R_DIALOG))
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), if hero { ui::shadow(rgba(0x00000030), 4., 12.) } else { ui::shadow(rgba(0x00000066), 24., 60.) }])
            .occlude()
            .child(head)
            .child(field)
            .child(chips)
            .child(foot)
    }

    pub(super) fn board_hero(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let hint = div()
            .mt(px(22.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .max_w(px(460.))
            .mx_auto()
            .gap(px(5.))
            .line_height(px(23.))
            .text_center()
            .text_size(px(12.))
            .text_color(TEXT_3)
            .child(i18n::t("Tickets you add land in To do. Press"))
            .child(kbd("N"))
            .child(i18n::t("from anywhere to add one,"))
            .child(compose_keys("⇧ ⌘ ↵"))
            .child(i18n::t("to start it right away."));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .px(px(16.))
            .pt(px(24.))
            .pb(px(90.))
            .child(div().w_full().max_w(px(HERO_WIDTH)).flex().flex_col().child(self.board_composer(true, window, cx)).child(hint))
    }

    /// The New ticket sheet over the board, while it's open.
    pub(super) fn board_composer_sheet(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        (self.sheet_open() && !self.launch.open()).then(|| {
            ui::scrim("board-composer-scrim").on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_composer(cx))).child(
                div().absolute().top(relative(0.12)).left_0().right_0().bottom(px(16.)).px(px(16.)).flex().items_start().justify_center().child(
                    div()
                        .id("board-composer-panel")
                        .w_full()
                        .max_w(px(SHEET_WIDTH))
                        .max_h(relative(1.))
                        .overflow_y_scroll()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.board_composer(false, window, cx)),
                ),
            )
        })
    }
}

fn compose_keys(keys: &str) -> Div {
    div().flex().items_center().gap(px(3.)).children(keys.split_whitespace().map(kbd))
}

impl Desktop {
    /// Points the composer at the filtered project, or another when its own was removed.
    pub(crate) fn aim_board_composer(&mut self, cx: &mut Context<Self>) {
        let projects = self.board_projects(cx);
        let current = self.project.as_deref().filter(|p| !self.store.is_scratch(p)).map(str::to_string);
        if let Some(folder) = self.board.update(cx, |b, _| b.aim(&projects, current.as_deref())) {
            self.load_ticket_branches(Surface::Composer, folder, cx);
        }
    }

    /// After a refresh a project picked by hand stays, even off the filter; only one that's gone is replaced.
    pub(crate) fn rescue_board_composer(&mut self, cx: &mut Context<Self>) {
        if !self.board_projects(cx).iter().any(|p| p == self.board.read(cx).composer_folder()) {
            self.aim_board_composer(cx);
        }
    }

    pub(super) fn create_ticket(&mut self, submit: Submit, window: &mut Window, cx: &mut Context<Self>) {
        let is_repo = self.folder_is_repo(self.board.read(cx).composer_folder());
        let Some(draft) = self.board.read(cx).composer_draft(is_repo, cx) else {
            return self.board.update(cx, |b, cx| {
                b.composer.missing_title = true;
                b.focus_composer(window, cx);
            });
        };
        if matches!(submit, Submit::Review) {
            return self.review_ticket(draft, window, cx);
        }
        let start = matches!(submit, Submit::Start);
        self.outbox.local.board_save(draft, start);
        self.board.update(cx, |b, cx| b.created(start, window, cx));
        self.board_changed(cx);
        cx.notify();
    }
}
