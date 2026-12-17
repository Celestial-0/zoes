//! Soul & skills in the inspector: SOUL.md to read and edit, the agent it runs, how it may change code, which ticket
//! changes wake it, and its skills with the ones waiting on the owner's approval.

pub(crate) mod file_doc;
pub(crate) mod settings;

use agents::bots::{BotError, BotFile, BotInfo, BotPatch, Draft, Skill};
use file_doc::{DocStatus, FileDoc};
use gpui_kit::component::input::{Editor as CodeEditor, EditorState, InputEvent};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use settings::{ACCESSES, Change, CodeWork, Harness, OPEN_AT_ONCE, SkillRow, SkillState, TICKET_WAKES};
use theme::*;
use ui::Variant;

const SOUL: &str = "SOUL.md";

/// What the owner did, each naming its bot: an event is handled after the view may have moved on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SoulEvent {
    Read { bot: String, path: String },
    Write { bot: String, path: String, content: String, base: String },
    Patch { bot: String, patch: Box<BotPatch> },
    Approve { bot: String, name: String, sha: String },
    Reject { bot: String, name: String },
    Accept(String),
    Dismiss(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Menu {
    Harness,
    Model,
    Effort,
    Access,
    Computer,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Frame {
    pub bot: BotInfo,
    pub skills: Vec<Skill>,
    pub drafts: Vec<Draft>,
    pub board_limit: usize,
    pub harnesses: Vec<Harness>,
    /// The models and efforts of the bot's harness.
    pub models: Vec<(String, String)>,
    pub efforts: Vec<String>,
    pub computers: Vec<settings::Choice>,
}

/// Which of the bot's pages the view draws: its soul, its skills, or how it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Part {
    #[default]
    Soul,
    Skills,
    Settings,
}

pub(crate) struct SoulView {
    frame: Frame,
    pub(crate) part: Part,
    doc: Option<FileDoc>,
    draft: Option<String>,
    code: Entity<EditorState>,
    editing: bool,
    menu: Option<Menu>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SoulEvent> for SoulView {}

impl SoulView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let code = cx.new(|cx| EditorState::new(window, cx).line_number(false).soft_wrap(true));
        let focus = code.focus_handle(cx);
        let subs = vec![
            cx.subscribe(&code, |this, code, ev: &InputEvent, cx| {
                if let InputEvent::Change = ev {
                    let text = code.read(cx).value().to_string();
                    if let Some(doc) = this.doc.as_mut() {
                        doc.edit(&text);
                    }
                    cx.notify();
                }
            }),
            cx.on_blur(&focus, window, |this, _, cx| this.save(cx)),
        ];
        Self { frame: Frame::default(), part: Part::Soul, doc: None, draft: None, code, editing: false, menu: None, _subs: subs }
    }

    /// Takes the bot shown; a bot newly shown opens its SOUL.md.
    pub(crate) fn set(&mut self, frame: Frame, cx: &mut Context<Self>) {
        let other = self.frame.bot.id != frame.bot.id;
        self.draft = settings::open_draft(self.draft.take(), &frame.drafts);
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
        if other || self.doc.is_none() {
            self.open(SOUL, cx);
        }
    }

    /// Reads SOUL.md again, as the bot may have rewritten it while it was hidden. A doc with the owner's text not yet
    /// saved, or in conflict, stays as it is so that text isn't lost.
    pub(crate) fn reread(&mut self, cx: &mut Context<Self>) {
        if self.doc.as_ref().is_some_and(|d| d.status() == DocStatus::Saved) {
            self.open(SOUL, cx);
        } else {
            self.save(cx);
        }
    }

    fn bot(&self) -> String {
        self.frame.bot.id.clone()
    }

    fn open(&mut self, path: &str, cx: &mut Context<Self>) {
        self.save(cx);
        self.editing = false;
        self.draft = None;
        self.doc = Some(FileDoc::new(&self.bot(), path));
        cx.emit(SoulEvent::Read { bot: self.bot(), path: path.into() });
        cx.notify();
    }

    /// Leaving the bot or the view: the soul's edits are saved and the next showing reads it afresh.
    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        self.doc = None;
        self.draft = None;
        self.editing = false;
        self.menu = None;
    }

    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref() else { return };
        if let Some(w) = doc.save() {
            cx.emit(SoulEvent::Write { bot: doc.bot_id.clone(), path: doc.path.clone(), content: w.content, base: w.base });
        }
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub(crate) fn capture_computers(&mut self, cx: &mut Context<Self>) {
        self.menu = Some(Menu::Computer);
        cx.notify();
    }

    pub(crate) fn shut_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn owns(&self, request: &str) -> bool {
        self.doc.as_ref().is_some_and(|d| d.owns(request))
    }

    pub(crate) fn reading(&mut self, request: &str) {
        if let Some(doc) = self.doc.as_mut() {
            doc.reading(request);
        }
    }

    pub(crate) fn writing(&mut self, request: &str, content: &str, cx: &mut Context<Self>) {
        if let Some(doc) = self.doc.as_mut() {
            doc.writing(request, content);
        }
        cx.notify();
    }

    pub(crate) fn on_file(&mut self, request: &str, file: &BotFile, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.doc.as_mut().and_then(|d| d.on_file(request, file)) {
            self.code.update(cx, |c, cx| c.set_value(text, window, cx));
        }
        cx.notify();
    }

    pub(crate) fn on_error(&mut self, err: &BotError, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else { return };
        if doc.on_error(&err.request, &err.code, &err.message, &err.detail).is_some() {
            cx.emit(SoulEvent::Read { bot: doc.bot_id.clone(), path: doc.path.clone() });
        }
        cx.notify();
    }

    fn set_editing(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_ref() else { return };
        if doc.read_only() || doc.status() == DocStatus::Loading {
            return;
        }
        self.editing = on;
        if on {
            self.code.update(cx, |c, cx| c.focus(window, cx));
        } else {
            self.save(cx);
        }
        cx.notify();
    }

    fn keep_mine(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else { return };
        if let Some(w) = doc.keep_mine() {
            cx.emit(SoulEvent::Write { bot: doc.bot_id.clone(), path: doc.path.clone(), content: w.content, base: w.base });
        }
        cx.notify();
    }

    fn use_theirs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.doc.as_mut().and_then(FileDoc::use_theirs) {
            self.code.update(cx, |c, cx| c.set_value(text, window, cx));
        }
        cx.notify();
    }

    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        self.menu = None;
        if let Some(patch) = settings::patch(&self.frame.bot, change) {
            cx.emit(SoulEvent::Patch { bot: self.bot(), patch: Box::new(patch) });
        }
        cx.notify();
    }

    fn emit(ev: SoulEvent) -> impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static {
        move |_, _, _, cx| cx.emit(ev.clone())
    }
}

fn section(title: &str, note: Option<&str>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_none().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title.to_string()))
        .children(note.map(|n| div().min_w_0().truncate().text_size(px(12.)).text_color(TEXT_3).child(n.to_string())))
}

fn block() -> Div {
    div().px(px(16.)).py(px(14.)).flex().flex_col().gap(px(8.)).border_b(px(0.5)).border_color(HAIRLINE)
}

fn key_value(key: &str, value: impl IntoElement) -> Div {
    div()
        .min_h(px(30.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(div().text_size(px(12.)).text_color(TEXT_2).child(key.to_string()))
        .child(value)
}

pub(super) fn small(id: impl Into<ElementId>, v: Variant, label: &'static str) -> Stateful<Div> {
    ui::button(id, v, None, label).h(px(26.)).px(px(10.)).text_size(px(12.5))
}

fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).line_height(px(17.)).text_color(TEXT_3).child(text.into())
}

fn harness_name(id: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(13.))
        .text_color(TEXT)
        .child(theme::provider_icon(id, 13., TEXT))
        .child(theme::provider_name(id).to_string())
}

fn soul_text(text: &str) -> Div {
    div()
        .rounded(px(10.))
        .bg(SURFACE_SOLID)
        .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.)])
        .px(px(12.))
        .py(px(10.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .font_family(MONO)
        .text_size(px(12.))
        .line_height(px(18.))
        .children(text.lines().filter(|l| !l.trim().is_empty()).map(|l| {
            let heading = l.starts_with('#');
            div().text_color(if heading { TEXT } else { TEXT_BODY }).child(l.to_string())
        }))
}

impl SoulView {
    fn dropdown(&self, menu: Menu, label: impl IntoElement, rows: impl FnOnce(&mut Context<Self>) -> Vec<AnyElement>, cx: &mut Context<Self>) -> Div {
        let open = self.menu == Some(menu);
        let trigger = ui::popover_trigger(
            div()
                .id(SharedString::from(format!("soul-menu-{menu:?}")))
                .h(px(26.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .text_color(TEXT)
                .hover(|s| s.bg(FILL_2))
                .child(label)
                .child(icon("chevron-down", 11., TEXT_3)),
            open,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.menu = Some(menu);
                cx.notify();
            }),
        );
        let wrap = div().relative().child(trigger);
        if !open {
            return wrap;
        }
        let list = ui::pop(div().id("soul-menu-list").occlude().w(px(220.)).max_h(px(360.)).overflow_y_scroll().p(px(4.)).rounded(px(10.)).flex().flex_col())
            .children(rows(cx))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.shut_menu(cx)));
        wrap.child(ui::dropdown_right(30., list))
    }

    fn menu_button(&self, menu: Menu, choices: Vec<(String, String)>, chosen: &str, cx: &mut Context<Self>) -> Div {
        let label = choices.iter().find(|(v, _)| v == chosen).map_or(chosen.to_string(), |(_, l)| l.clone());
        let rows = |cx: &mut Context<Self>| {
            choices
                .into_iter()
                .enumerate()
                .map(|(i, (value, label))| {
                    let picked = value == chosen;
                    let change = match menu {
                        Menu::Harness => Change::Harness(value),
                        Menu::Model => Change::Model(value),
                        Menu::Effort => Change::Effort(value),
                        Menu::Access => Change::Access(value),
                        Menu::Computer => Change::Computer(value),
                    };
                    ui::menu_pick((SharedString::from(format!("soul-pick-{menu:?}")), i), div(), &label, picked)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(change.clone(), cx)))
                        .into_any_element()
                })
                .collect()
        };
        self.dropdown(menu, label, rows, cx)
    }

    fn harness_button(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.frame.bot.harness().to_string();
        let label = harness_name(&chosen);
        let rows = |cx: &mut Context<Self>| {
            self.frame
                .harnesses
                .iter()
                .enumerate()
                .map(|(i, h)| {
                    let id = h.id;
                    let lead = theme::provider_icon(id, 13., if h.pickable() { TEXT } else { TEXT_4 });
                    let aside = h.note().map(|n| div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(n));
                    if h.pickable() {
                        ui::menu_pick(("soul-harness", i), lead, theme::provider_name(id), id == chosen)
                            .children(aside)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(Change::Harness(id.into()), cx)))
                            .into_any_element()
                    } else {
                        div()
                            .h(px(32.))
                            .px(px(10.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(10.))
                            .text_size(px(13.5))
                            .text_color(TEXT_4)
                            .child(div().w(px(14.)).flex().flex_none().justify_center().child(lead))
                            .child(div().flex_1().min_w_0().truncate().child(theme::provider_name(id)))
                            .children(aside)
                            .into_any_element()
                    }
                })
                .collect()
        };
        self.dropdown(Menu::Harness, label, rows, cx)
    }

    fn computer_button(&self, cx: &mut Context<Self>) -> Div {
        let chosen = self.frame.bot.host.clone();
        let label = self.frame.computers.iter().find(|c| c.computer.id == chosen).map_or(chosen.clone(), |c| c.computer.name.clone());
        let rows = |cx: &mut Context<Self>| {
            self.frame
                .computers
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    let id = c.computer.id.clone();
                    let lead = icon(if id.is_empty() { "laptop" } else { "server" }, 13., TEXT_2);
                    let aside = c.state.map(|s| div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(s));
                    ui::menu_pick(("soul-computer", i), lead, &c.computer.name, id == chosen)
                        .children(aside)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(Change::Computer(id.clone()), cx)))
                        .into_any_element()
                })
                .collect()
        };
        self.dropdown(Menu::Computer, label, rows, cx)
    }

    fn workers_block(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.frame.harnesses.iter().filter(|h| h.runs_bots).enumerate().map(|(i, h)| {
            let id = h.id;
            let on = settings::may_start(&self.frame.bot, id);
            let switch =
                ui::switch(("soul-worker", i), on).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(Change::Worker(id.into(), !on), cx)));
            let name = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(harness_name(id))
                .children(h.note().map(|n| div().text_size(px(12.)).text_color(TEXT_3).child(n)));
            div().min_h(px(30.)).flex().items_center().justify_between().gap(px(10.)).child(name).child(switch)
        });
        block().child(section("Workers it may start", None)).children(rows)
    }

    fn soul_block(&self, cx: &mut Context<Self>) -> Div {
        let Some(doc) = self.doc.as_ref() else { return block() };
        let status = doc.status();
        let skill = doc.path != SOUL;
        let toggle = (!doc.read_only() && status != DocStatus::Loading).then(|| {
            let (label, on) = if self.editing { ("Done", false) } else { ("Edit", true) };
            small("soul-edit", Variant::Secondary, label).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.set_editing(on, window, cx)))
        });
        let back = skill.then(|| ui::link("soul-back", "Back to the soul").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open(SOUL, cx))));
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).text_color(TEXT_2).child(doc.path.clone()))
            .children(toggle);
        let conflict = (status == DocStatus::Conflict).then(|| {
            div()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .bg(FILL_2)
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().text_size(px(12.5)).text_color(TEXT).child(doc.conflict_line()))
                .when(doc.theirs_ready(), |d| {
                    d.child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(small("soul-keep", Variant::Secondary, "Keep mine").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.keep_mine(cx))))
                            .child(
                                small("soul-theirs", Variant::Secondary, "Use theirs")
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.use_theirs(window, cx))),
                            ),
                    )
                })
        });
        let body = if self.editing {
            div()
                .h(px(260.))
                .rounded(px(10.))
                .bg(SURFACE_SOLID)
                .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.)])
                .p(px(8.))
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                    if ev.keystroke.key == "escape" {
                        this.set_editing(false, window, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(CodeEditor::new(&self.code).bordered(false).size_full().font_family(MONO).text_size(px(12.)))
        } else if status == DocStatus::Loading {
            note("Loading…")
        } else if doc.text().trim().is_empty() {
            note("No soul yet. It's written with you in the first chat.")
        } else {
            soul_text(doc.text())
        };
        let foot = match &status {
            DocStatus::Failed(_) | DocStatus::Saving | DocStatus::Unsaved => Some(status.label()),
            _ if skill => Some("Read only. A skill changes only when you approve a new version.".into()),
            _ => Some("Changes apply from the next run.".into()),
        };
        block().children(back).child(head).children(conflict).child(body).children(foot.map(note))
    }

    fn draft_block(&self, draft: &str, cx: &mut Context<Self>) -> Div {
        let d = self.frame.drafts.iter().find(|d| d.id == draft);
        let text = |k: &str| d.and_then(|d| d.body.get(k)).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let why = d.map(|d| d.why.clone()).unwrap_or_default();
        block()
            .child(ui::link("soul-back", "Back to the soul").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.draft = None;
                cx.notify();
            })))
            .child(section(&text("name"), Some("proposed skill")))
            .when(!why.trim().is_empty(), |d| d.child(note(format!("Proposed: {why}"))))
            .child(soul_text(&text("body")))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(small("soul-draft-dismiss", Variant::Secondary, "Not now").on_click(cx.listener(Self::emit(SoulEvent::Dismiss(draft.into())))))
                    .child(small("soul-draft-accept", Variant::Primary, "Add skill").on_click(cx.listener(Self::emit(SoulEvent::Accept(draft.into()))))),
            )
    }

    fn agent_block(&self, cx: &mut Context<Self>) -> Div {
        let b = &self.frame.bot;
        let efforts: Vec<(String, String)> =
            std::iter::once("").chain(self.frame.efforts.iter().map(String::as_str)).map(|e| (e.to_string(), crate::models::effort_label(e))).collect();
        let ask_only = self.frame.harnesses.iter().any(|h| h.id == b.harness() && h.ask_only);
        let permissions = if ask_only {
            div().text_size(px(13.)).text_color(TEXT).child("Ask")
        } else {
            let accesses = ACCESSES.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect();
            self.menu_button(Menu::Access, accesses, &b.access, cx)
        };
        block()
            .child(section("Where it works", None))
            .child(key_value("Harness", self.harness_button(cx)))
            .child(note(settings::acp_hint(b.harness()).unwrap_or_else(|| {
                "Changing the harness starts its next chat there. Memory, skills and connectors come along. The chat so far stays readable.".into()
            })))
            .child(key_value("Computer", self.computer_button(cx)))
            .child(note("Where the bot and its workers run."))
            .child(key_value("Model", self.menu_button(Menu::Model, self.frame.models.clone(), &b.model, cx)))
            .when(efforts.len() > 1, |d| d.child(key_value("Effort", self.menu_button(Menu::Effort, efforts, &b.effort, cx))))
            .child(key_value("Permissions", permissions))
            .when(ask_only, |d| d.child(note(format!("{} bots run at Ask.", theme::provider_name(b.harness())))))
    }

    fn tickets_block(&self, cx: &mut Context<Self>) -> Div {
        let on = self.frame.bot.tickets;
        let switch = ui::switch("soul-tickets", on).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(Change::Tickets(!on), cx)));
        let head = block()
            .child(key_value("File Board tickets", switch))
            .child(note("Off, it starts a worker in its own worktree for code changes, and the worker opens the PR."));
        if on { div().child(head).child(self.code_work_block(cx)) } else { head }
    }

    fn code_work_block(&self, cx: &mut Context<Self>) -> Div {
        let b = &self.frame.bot;
        let work = CodeWork::of(&b.code_work);
        let picker =
            ui::segmented_control("soul-code-work", &CodeWork::ALL, work, true, cx.listener(|this, w: &CodeWork, _, cx| this.change(Change::CodeWork(*w), cx)));
        let at_most = b.open_at_once;
        let step = |id: &'static str, name: &'static str, by: i32, enabled: bool| {
            ui::icon_button_sized(id, name, 22., if enabled { TEXT_2 } else { TEXT_4 })
                .when(enabled, |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(Change::OpenAtOnce(by), cx))))
        };
        let stepper = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(step("soul-open-less", "minus", -1, at_most > *OPEN_AT_ONCE.start()))
            .child(div().text_size(px(13.)).text_color(TEXT).child(format!("At most {at_most}")))
            .child(step("soul-open-more", "plus", 1, at_most < *OPEN_AT_ONCE.end()));
        let open_at_once =
            div().flex().flex_col().items_end().child(stepper).child(div().text_size(px(12.)).text_color(TEXT_3).child("then it tells you in chat"));
        let wakes = TICKET_WAKES.iter().enumerate().map(|(i, (name, label))| {
            let on = settings::wakes(b, name);
            let name = name.to_string();
            key_value(
                label,
                ui::switch(("soul-wake", i), on).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(Change::Wake(name.clone(), !on), cx))),
            )
        });
        block()
            .child(section("Code work", Some("goes to the Board as tickets")))
            .child(div().flex().flex_col().gap(px(6.)).child(div().text_size(px(12.)).text_color(TEXT_2).child("When it needs code changed")).child(picker))
            .child(note(settings::code_work_hint(self.frame.board_limit)))
            .when(work != CodeWork::Never, |d| {
                d.child(key_value("Open at once", open_at_once))
                    .child(key_value("Questions from its tickets", div().text_size(px(13.)).text_color(TEXT).child("Go to you, in the Inbox")))
                    .child(div().pt(px(4.)).text_size(px(12.)).text_color(TEXT_2).child("A ticket it filed wakes it when"))
                    .children(wakes)
            })
    }

    fn skills_block(&self, cx: &mut Context<Self>) -> Div {
        let bot = self.bot();
        let rows = settings::skill_rows(&bot, &self.frame.skills, &self.frame.drafts);
        let count = rows.len();
        let body: Vec<AnyElement> = if rows.is_empty() {
            vec![note("No skills of its own yet.").into_any_element()]
        } else {
            rows.into_iter().enumerate().map(|(i, r)| self.skill_row(i, r, cx).into_any_element()).collect()
        };
        block()
            .border_b_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(section("Skills", None))
                    .child(div().text_size(px(12.)).text_color(TEXT_3).child(count.to_string())),
            )
            .children(body)
    }

    fn skill_row(&self, i: usize, r: SkillRow, cx: &mut Context<Self>) -> Stateful<Div> {
        let bot = self.bot();
        let hint = r.hint();
        let (chip, actions): (&str, Vec<Stateful<Div>>) = match &r.state {
            SkillState::Proposed { .. } => ("Proposed", vec![]),
            SkillState::Unapproved { sha } => (
                "Needs approval",
                vec![
                    small(("soul-skill-reject", i), Variant::Secondary, "Reject")
                        .on_click(cx.listener(Self::emit(SoulEvent::Reject { bot: bot.clone(), name: r.name.clone() }))),
                    small(("soul-skill-approve", i), Variant::Primary, "Approve").on_click(cx.listener(Self::emit(SoulEvent::Approve {
                        bot: bot.clone(),
                        name: r.name.clone(),
                        sha: sha.clone(),
                    }))),
                ],
            ),
            SkillState::Approved => ("Approved", vec![]),
        };
        let open = r.path();
        let draft = match &r.state {
            SkillState::Proposed { draft, .. } => Some(draft.clone()),
            _ => None,
        };
        div()
            .id(("soul-skill", i))
            .py(px(6.))
            .px(px(6.))
            .mx(px(-6.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().truncate().font_family(MONO).text_size(px(12.)).text_color(TEXT).child(r.name.clone()))
                    .child(ui::source_chip(None, chip)),
            )
            .child(div().truncate().text_size(px(12.)).text_color(TEXT_2).child(hint))
            .when(!actions.is_empty(), |d| d.child(div().flex().gap(px(6.)).children(actions)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(path) = open.as_deref() {
                    this.open(path, cx);
                } else if let Some(draft) = draft.clone() {
                    this.save(cx);
                    this.draft = Some(draft);
                    cx.notify();
                }
            }))
    }
}

impl Render for SoulView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = match (self.draft.clone(), self.part) {
            (Some(draft), Part::Soul | Part::Skills) => div().child(self.draft_block(&draft, cx)),
            (_, Part::Soul) => div().child(self.soul_block(cx)),
            (_, Part::Skills) => div().child(self.skills_block(cx)),
            (_, Part::Settings) => div().child(self.agent_block(cx)).child(self.workers_block(cx)).child(self.tickets_block(cx)),
        };
        div().w_full().rounded(px(14.)).bg(SURFACE).shadow(vec![ui::ring(HAIRLINE, 1.)]).overflow_hidden().child(column)
    }
}
