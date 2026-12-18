//! The inspector's Memory view: a bot's facts as New, Kept and Archived, or the history of changes to them.

pub(crate) mod logic;

use super::soul::small;
use crate::util::now_ms;
use agents::bots::{Fact, FactChange, Memory, MemoryEntry};
use chrono::Local;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use logic::{Action, Lesson, Scope, actions, entry_meta, entry_title, merge_lines, scope_label, sections, tidy_undo_note, when};
use serde_json::Value;
use theme::*;
use ui::Variant;

pub(crate) enum MemoryEvent {
    Set {
        bot: String,
        fact: String,
        change: FactChange,
    },
    Undo {
        bot: String,
        entry: String,
    },
    /// Remember a suggested lesson; `edits` is Null when it is as proposed.
    Remember {
        draft: String,
        edits: Value,
    },
    Dismiss {
        draft: String,
    },
}

/// The bot shown and its memory; none until the first `bot.memory` for it came.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Frame {
    pub bot: String,
    pub name: String,
    pub memory: Option<Memory>,
    /// The Projects the bot works in.
    pub scopes: Vec<Scope>,
    /// The lessons it suggests, open.
    pub lessons: Vec<Lesson>,
}

pub(crate) struct MemoryView {
    frame: Frame,
    pub(crate) history: bool,
    archived_open: bool,
    menu: Option<String>,
    /// A fact or a lesson, by id.
    editing: Option<String>,
    /// A lesson to start editing once its page has shown it.
    want_edit: Option<String>,
    text: Entity<InputState>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<MemoryEvent> for MemoryView {}

impl MemoryView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe(&text, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.save_edit(cx);
            }
        })];
        Self { frame: Frame::default(), history: false, archived_open: false, menu: None, editing: None, want_edit: None, text, _subs: subs }
    }

    pub(crate) fn set(&mut self, frame: Frame, cx: &mut Context<Self>) {
        if self.frame.bot != frame.bot {
            (self.history, self.archived_open, self.menu, self.editing) = (false, false, None, None);
        }
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    /// Edits lesson `id` as soon as the page shows it.
    pub(crate) fn edit_lesson(&mut self, id: &str, cx: &mut Context<Self>) {
        self.want_edit = Some(id.to_string());
        cx.notify();
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub(crate) fn shut_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn change(&mut self, fact: &str, change: FactChange, cx: &mut Context<Self>) {
        (self.menu, self.editing) = (None, None);
        cx.emit(MemoryEvent::Set { bot: self.frame.bot.clone(), fact: fact.to_string(), change });
        cx.notify();
    }

    fn act(&mut self, f: &Fact, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Keep => self.change(&f.id, FactChange::Keep, cx),
            Action::Archive => self.change(&f.id, FactChange::Archive, cx),
            Action::Forget => self.change(&f.id, FactChange::Forget, cx),
            Action::Edit => self.start_edit(&f.id, f.text.clone(), window, cx),
        }
    }

    fn start_edit(&mut self, id: &str, text: String, window: &mut Window, cx: &mut Context<Self>) {
        (self.menu, self.editing) = (None, Some(id.to_string()));
        self.text.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn remember(&mut self, lesson: &Lesson, edited: Option<String>, cx: &mut Context<Self>) {
        self.editing = None;
        let edits = edited.map_or(Value::Null, |t| lesson.edits(&t));
        cx.emit(MemoryEvent::Remember { draft: lesson.id.clone(), edits });
        cx.notify();
    }

    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(fact) = self.editing.clone() else { return };
        let text = self.text.read(cx).value().trim().to_string();
        if let Some(lesson) = self.frame.lessons.iter().find(|l| l.id == fact && !text.is_empty()).cloned() {
            return self.remember(&lesson, Some(text), cx);
        }
        let same = self.frame.memory.as_ref().and_then(|m| m.facts.iter().find(|f| f.id == fact)).is_some_and(|f| f.text == text);
        if text.is_empty() || same {
            self.editing = None;
            cx.notify();
            return;
        }
        self.change(&fact, FactChange::Text(text), cx);
    }

    fn head(&self, cx: &mut Context<Self>) -> Div {
        let intro = format!("{} saves facts as it works. Keep what's right, archive what isn't: it stops using archived facts.", self.frame.name);
        let toggle = small("memory-history", if self.history { Variant::Secondary } else { Variant::Ghost }, "History").on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                this.history = !this.history;
                this.menu = None;
                cx.notify();
            },
        ));
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .px(px(16.))
            .py(px(10.))
            .child(div().flex_1().min_w_0().text_size(px(12.)).line_height(px(17.)).text_color(TEXT_3).child(intro))
            .child(toggle)
    }

    fn section(&self, id: &'static str, label: &'static str, count: usize, trailing: Option<AnyElement>) -> Stateful<Div> {
        div()
            .id(id)
            .h(px(28.))
            .mt(px(8.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(TEXT_3)
            .child(label)
            .child(div().text_color(TEXT_4).child(count.to_string()))
            .child(div().flex_1())
            .children(trailing)
    }

    fn row(&self, f: &Fact, cx: &mut Context<Self>) -> AnyElement {
        if self.editing.as_deref() == Some(f.id.as_str()) {
            let save = small("memory-edit-save", Variant::Primary, "Save").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_edit(cx)));
            return div()
                .px(px(12.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(ui::field_box().flex_1().min_w_0().h(px(32.)).child(Input::new(&self.text).appearance(false).flex_1().mx(px(-10.))))
                .child(save)
                .into_any_element();
        }
        let chip = div()
            .flex_none()
            .max_w(px(170.))
            .h(px(18.))
            .px(px(7.))
            .flex()
            .items_center()
            .rounded(px(9.))
            .bg(FILL_2)
            .text_size(px(11.5))
            .text_color(TEXT_2)
            .child(div().truncate().child(f.source.label.clone()));
        let meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .child("from")
            .child(chip)
            .child(format!("· {}", when(f, now_ms(), &Local)))
            .when(!f.project.is_empty(), |d| d.child(ui::tag(scope_label(&f.project, &self.frame.scopes))));
        let lines = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_size(px(13.)).text_color(if f.state == "archived" { TEXT_2 } else { TEXT }).child(f.text.clone()))
            .child(meta);
        let row = div()
            .id(SharedString::from(format!("fact-{}", f.id)))
            .min_h(px(52.))
            .px(px(16.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .hover(|s| s.bg(FILL_1))
            .child(lines);
        let row = if f.state == "new" {
            row.children(actions(&f.state).iter().map(|&a| {
                let fact = f.clone();
                small(SharedString::from(format!("fact-{}-{:?}", f.id, a)), if a == Action::Keep { Variant::Secondary } else { Variant::Ghost }, a.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.act(&fact, a, window, cx)))
            }))
            .when(!self.frame.scopes.is_empty(), |r| r.child(self.more(f, cx)))
        } else {
            row.child(self.more(f, cx))
        };
        row.into_any_element()
    }

    /// A lesson the bot suggests: Remember, Edit or Dismiss; editing swaps its text for a field.
    fn lesson_row(&self, l: &Lesson, cx: &mut Context<Self>) -> AnyElement {
        if self.editing.as_deref() == Some(l.id.as_str()) {
            let remember = small(SharedString::from(format!("lesson-{}-save", l.id)), Variant::Primary, "Remember")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_edit(cx)));
            return div()
                .px(px(12.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(ui::field_box().flex_1().min_w_0().h(px(32.)).child(Input::new(&self.text).appearance(false).flex_1().mx(px(-10.))))
                .child(remember)
                .into_any_element();
        }
        let details = l.lines().into_iter().map(|(label, value)| {
            div()
                .flex()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child(div().flex_none().child(label))
                .child(div().flex_1().min_w_0().text_color(TEXT_2).child(value))
        });
        let lines =
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.)).text_color(TEXT).child(l.text.clone())).children(details);
        let (remember, edit, dismiss) = (l.clone(), l.clone(), l.id.clone());
        div()
            .id(SharedString::from(format!("lesson-{}", l.id)))
            .min_h(px(52.))
            .px(px(16.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .hover(|s| s.bg(FILL_1))
            .child(lines)
            .child(
                small(SharedString::from(format!("lesson-{}-remember", l.id)), Variant::Secondary, "Remember")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.remember(&remember, None, cx))),
            )
            .child(
                small(SharedString::from(format!("lesson-{}-edit", l.id)), Variant::Ghost, "Edit")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.start_edit(&edit.id, edit.text.clone(), window, cx))),
            )
            .child(small(SharedString::from(format!("lesson-{}-dismiss", l.id)), Variant::Ghost, "Dismiss").on_click(cx.listener(
                move |_, _: &ClickEvent, _, cx| {
                    cx.emit(MemoryEvent::Dismiss { draft: dismiss.clone() });
                    cx.notify();
                },
            )))
            .into_any_element()
    }

    fn more(&self, f: &Fact, cx: &mut Context<Self>) -> Div {
        let open = self.menu.as_deref() == Some(f.id.as_str());
        let id = f.id.clone();
        let trigger = ui::popover_trigger(
            div()
                .id(SharedString::from(format!("fact-more-{}", f.id)))
                .size(px(24.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .cursor_pointer()
                .when(open, |d| d.bg(FILL_3))
                .hover(|s| s.bg(FILL_3))
                .child(icon("more", 14., TEXT_2)),
            open,
            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                this.menu = Some(id.clone());
                cx.notify();
            }),
        );
        let menu = open.then(|| {
            let shown = if f.state == "new" { &[][..] } else { actions(&f.state) };
            let items = shown.iter().map(|&a| {
                let fact = f.clone();
                let id = SharedString::from(format!("fact-menu-{a:?}"));
                let item = if a == Action::Forget {
                    ui::danger_row(id, "trash", a.label())
                } else {
                    ui::menu_row(id, if a == Action::Edit { "pencil" } else { "check" }, a.label(), None)
                };
                item.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.act(&fact, a, window, cx))).into_any_element()
            });
            let scopes = (!self.frame.scopes.is_empty()).then(|| {
                let choices = std::iter::once(Scope { id: String::new(), name: "All projects".into() }).chain(self.frame.scopes.iter().cloned());
                let rows = choices.enumerate().map(|(i, s)| {
                    let (fact, project) = (f.id.clone(), s.id.clone());
                    ui::menu_pick(("fact-scope", i), div(), &s.name, f.project == s.id)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.change(&fact, FactChange::Project(project.clone()), cx)))
                        .into_any_element()
                });
                div().flex().flex_col().when(f.state != "new", |d| d.child(ui::menu_divider())).child(ui::menu_label("Applies to")).children(rows)
            });
            let list = ui::pop(div().occlude().w(px(200.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col())
                .children(items)
                .children(scopes)
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.menu = None;
                    cx.notify();
                }));
            ui::dropdown_right(28., ui::menu_in("fact-menu-in", list))
        });
        div().relative().child(trigger).children(menu)
    }

    fn facts(&self, memory: &Memory, cx: &mut Context<Self>) -> Div {
        let s = sections(&memory.facts);
        let mut list = div().flex().flex_col().pb(px(12.));
        if !self.frame.lessons.is_empty() {
            list = list
                .child(self.section("memory-lessons", "Suggested", self.frame.lessons.len(), None))
                .children(self.frame.lessons.iter().map(|l| self.lesson_row(l, cx)));
        }
        if !s.new.is_empty() {
            let ids: Vec<String> = s.new.iter().map(|f| f.id.clone()).collect();
            let keep_all = small("memory-keep-all", Variant::Ghost, "Keep all").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                for id in &ids {
                    this.change(id, FactChange::Keep, cx);
                }
            }));
            list =
                list.child(self.section("memory-new", "New", s.new.len(), Some(keep_all.into_any_element()))).children(s.new.iter().map(|f| self.row(f, cx)));
        }
        if !s.kept.is_empty() {
            list = list.child(self.section("memory-kept", "Kept", s.kept.len(), None)).children(s.kept.iter().map(|f| self.row(f, cx)));
        }
        if !s.archived.is_empty() {
            let open = self.archived_open;
            let chevron = icon(if open { "chevron-down" } else { "chevron-right" }, 12., TEXT_3).into_any_element();
            let head = self.section("memory-archived", "Archived", s.archived.len(), Some(chevron)).cursor_pointer().on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.archived_open = !this.archived_open;
                    cx.notify();
                },
            ));
            list = list.child(head).when(open, |l| l.children(s.archived.iter().map(|f| self.row(f, cx))));
        }
        list
    }

    fn history(&self, memory: &Memory, cx: &mut Context<Self>) -> Div {
        let rows = memory.history.iter().map(|e: &MemoryEntry| {
            let removal = matches!(e.change.as_str(), "archived" | "forgotten");
            let tidy = e.change == "tidied";
            let (bot, entry) = (self.frame.bot.clone(), e.id.clone());
            let head = div()
                .when(!tidy, |d| d.h(px(56.)))
                .when(tidy, |d| d.min_h(px(56.)).py(px(10.)).items_start())
                .when(!tidy, |d| d.items_center())
                .flex_none()
                .flex()
                .gap(px(10.))
                .pl(px(16.))
                .pr(px(10.))
                .when(tidy, |d| d.child(div().mt(px(3.)).flex_none().child(icon("archive", 14., TEXT_2))))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().when(!tidy, |d| d.truncate()).text_size(px(12.5)).text_color(if removal { TEXT_2 } else { TEXT }).child(entry_title(e)))
                        .child(div().truncate().text_size(px(11.5)).text_color(TEXT_3).child(entry_meta(e, &self.frame.name, &memory.facts, &Local))),
                )
                .when(e.undoable, |d| {
                    d.child(small(SharedString::from(format!("undo-{}", e.id)), Variant::Ghost, "Undo").on_click(cx.listener(
                        move |_, _: &ClickEvent, _, cx| {
                            cx.emit(MemoryEvent::Undo { bot: bot.clone(), entry: entry.clone() });
                        },
                    )))
                });
            div().flex_none().flex().flex_col().border_b(px(0.5)).border_color(HAIRLINE).child(head).when(tidy, |d| d.child(tidy_lines(e)))
        });
        div()
            .flex()
            .flex_col()
            .border_t(px(0.5))
            .border_color(HAIRLINE)
            .children(rows)
            .child(div().px(px(16.)).py(px(12.)).text_size(px(12.)).text_color(TEXT_3).child("Undo works on the latest change to each fact."))
    }
}

/// What a tidy-up did, listed under its row: the lines it merged and the ones it moved to the archive.
fn tidy_lines(e: &MemoryEntry) -> Div {
    let heading = |label: &'static str, n: usize| {
        div()
            .mt(px(2.))
            .flex()
            .items_baseline()
            .gap(px(6.))
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT_2)
            .child(label)
            .child(div().font_weight(FontWeight::NORMAL).text_color(TEXT_3).child(n.to_string()))
    };
    let line = |text: String, color: Token| div().truncate().text_size(px(12.)).line_height(px(16.)).text_color(color).child(text);
    let list = |lines: Vec<Div>| div().flex().flex_col().gap(px(4.)).children(lines);
    let mut body = div().flex().flex_col().gap(px(6.)).pl(px(38.)).pr(px(16.)).pt(px(2.)).pb(px(14.));
    if !e.merged.is_empty() {
        let lines = e
            .merged
            .iter()
            .map(|m| {
                let (from, into) = merge_lines(m);
                div().flex().flex_col().min_w_0().child(line(from, TEXT)).child(line(into, TEXT_2))
            })
            .collect();
        body = body.child(heading("Merged", e.merged.len())).child(list(lines));
    }
    if !e.archived.is_empty() {
        let lines = e.archived.iter().map(|t| line(t.clone(), TEXT)).collect();
        body = body.child(heading("Moved to archive", e.archived.len())).child(list(lines));
    }
    body.child(div().text_size(px(12.)).text_color(TEXT_3).child(tidy_undo_note(e)))
}

fn empty(name: &str) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(24.))
        .text_center()
        .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("No memories yet"))
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(19.))
                .text_color(TEXT_2)
                .child(format!("{name} saves facts as it works: what you tell it in chat, and what it learns on runs and from its tickets.")),
        )
}

fn loading() -> Div {
    let bar = |w: f32, h: f32| div().h(px(h)).w(relative(w)).rounded(px(6.)).bg(FILL_3);
    div().px(px(16.)).pt(px(16.)).flex().flex_col().gap(px(14.)).child(bar(0.3, 10.)).child(bar(0.7, 11.)).child(bar(0.5, 11.)).child(bar(0.62, 11.))
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().size_full().flex().flex_col();
        let Some(memory) = self.frame.memory.clone() else { return root.child(loading()) };
        if let Some(l) = self.want_edit.as_ref().and_then(|id| self.frame.lessons.iter().find(|l| l.id == *id)).cloned() {
            self.want_edit = None;
            self.history = false;
            self.start_edit(&l.id, l.text, window, cx);
        }
        if memory.facts.is_empty() && memory.history.is_empty() && self.frame.lessons.is_empty() {
            return root.child(empty(&self.frame.name));
        }
        let body = if self.history { self.history(&memory, cx) } else { self.facts(&memory, cx) };
        root.child(self.head(cx)).child(div().id("memory-scroll").flex_1().min_h_0().overflow_y_scroll().child(body))
    }
}
