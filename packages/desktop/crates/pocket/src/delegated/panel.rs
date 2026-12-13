use super::session::{self, Face, FaceInputs};
use super::shown;
use crate::chat::sub_agent::{self, Mark};
use crate::chat::user_bubble::text_lines;
use crate::chat::workflow;
use crate::desktop::{Desktop, ReduceTransparency};
use crate::glide::Glide;
use crate::util::now_ms;
use agents::Summary;
use agents::delegations::{Counts, Delegation, Headline, Phase};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use theme::*;
use ui::nested_scroll::{Wheeled, inner_wheel, outer_wheel};

/// Keep the outcome in view for a moment once the last task settles.
const COLLAPSE_AFTER: Duration = Duration::from_millis(3500);
const FULL_W: f32 = 360.;
const PANEL_TOP: f32 = 8.;
const SIDE: f32 = 12.;
const HEAD_H: f32 = 36.;
const ROW_H: f32 = 48.;
const SECTION_H: f32 = 24.;
const FOLD_H: f32 = 34.;
const FOLD_ABOVE: usize = 6;
const QUESTION_SIZE: f32 = 12.5;
const QUESTION_LINE: f32 = 17.;
const QUESTION_LINES: usize = 2;
const ASK_H: f32 = ROW_H + QUESTION_TOP_GAP + QUESTION_LINE * QUESTION_LINES as f32;
const PINNED_MAX: f32 = ASK_H * 2.;
const QUESTION_TOP_GAP: f32 = 6.;
/// The popover less the list and row padding, the provider icon and its gap.
const QUESTION_W: f32 = FULL_W - 16. - 16. - 26.;
const INITIAL_CHAT_HEIGHT: f32 = 600.;
const PANEL_GLIDE_RESPONSE: f32 = 0.38;
const GLASS_OPACITY: f32 = 0.86;
const GROUP_DIVIDER_H: f32 = 7.;
const SEARCH_H: f32 = 36.;

#[derive(Debug, PartialEq)]
enum Act {
    Nothing,
    Open,
    OpenOverview,
    CollapseSoon,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Material {
    Glass,
    Solid,
}

/// The Metal renderer provides backdrop blur. Reduced transparency uses the solid theme surface.
pub(crate) fn material(reduce_transparency: bool, macos: bool) -> Material {
    if reduce_transparency || !macos { Material::Solid } else { Material::Glass }
}

fn shell(material: Material) -> Div {
    let shell = div().rounded(px(R_POPOVER)).shadow(vec![ui::ring(SEPARATOR, 0.5), ui::shadow(SHADOW, 18., 50.)]);
    match material {
        Material::Glass => shell.bg(Hsla::from(POPOVER).opacity(GLASS_OPACITY)).backdrop_blur(px(POPOVER_BLUR)),
        Material::Solid => shell.bg(POPOVER),
    }
}

pub(super) fn headline(c: &Counts) -> String {
    match c.headline() {
        Headline::Asking(n) => format!("{n} needs you"),
        Headline::Working(n) => format!("{n} working"),
        Headline::Settled { done, failed: 0 } => format!("{done} done"),
        Headline::Settled { done, failed } => format!("{done} done, {failed} failed"),
    }
}

pub(super) fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

struct PhaseLook {
    label: &'static str,
    colour: Token,
}

fn phase_look(p: Phase) -> PhaseLook {
    let (label, colour) = match p {
        Phase::Starting => ("Starting", TEXT_3),
        Phase::Working => ("Working", TEXT_3),
        Phase::Asking => ("Needs you", WAITING_TEXT),
        Phase::Done => ("Done", TEXT_3),
        Phase::Failed => ("Failed", FAILED_TEXT),
        Phase::Stopped => ("Stopped", TEXT_3),
    };
    PhaseLook { label, colour }
}

fn question(d: &Delegation) -> Option<&str> {
    (d.phase() == Phase::Asking).then_some(d.question.as_str())
}

fn row_height(lines: usize) -> f32 {
    if lines == 0 { ROW_H } else { ROW_H + QUESTION_TOP_GAP + QUESTION_LINE * lines.min(QUESTION_LINES) as f32 }
}

fn question_height(d: &Delegation, width: f32, window: &Window) -> f32 {
    let lines = question(d).map_or(0, |text| text_lines(text, QUESTION_SIZE, width, window).max(1));
    row_height(lines)
}

pub(super) fn glyph(id: &str, p: Phase) -> AnyElement {
    match p {
        Phase::Starting => sub_agent::glyph(id, Mark::Starting),
        Phase::Working => sub_agent::running_glyph(id, Hsla::from(WORKING).opacity(0.25), WORKING),
        Phase::Asking => icon("status-needs", 12., WAITING).into_any_element(),
        Phase::Done => sub_agent::glyph(id, Mark::Done),
        Phase::Failed => sub_agent::glyph(id, Mark::Failed),
        Phase::Stopped => icon("status-stopped", 14., TEXT_4).into_any_element(),
    }
}

struct Entry {
    delegation: Delegation,
    role: Option<String>,
}

#[derive(Default)]
struct Groups {
    asking: Vec<usize>,
    running: Vec<usize>,
    ended: Vec<usize>,
}

fn groups(entries: &[Entry]) -> Groups {
    let mut g = Groups::default();
    for (i, e) in entries.iter().enumerate() {
        match e.delegation.phase() {
            Phase::Asking => g.asking.push(i),
            p if p.settled() => g.ended.push(i),
            _ => g.running.push(i),
        }
    }
    g.running.sort_by_key(|&i| entries[i].delegation.created_at);
    g.ended.sort_by_key(|&i| std::cmp::Reverse(entries[i].delegation.settled_at));
    g
}

fn matches(entry: &Entry, query: &str) -> bool {
    let d = &entry.delegation;
    let (role, title) = row_title(d, entry.role.as_deref());
    format!("{}{title} {} {}", role.map_or(String::new(), |r| format!("{r} ")), provider_name(&d.agent), phase_look(d.phase()).label)
        .to_lowercase()
        .contains(query)
}

impl Groups {
    fn filtered(&self, entries: &[Entry], query: &str) -> Self {
        let only = |indices: &[usize]| indices.iter().copied().filter(|&i| matches(&entries[i], query)).collect();
        Self { asking: only(&self.asking), running: only(&self.running), ended: only(&self.ended) }
    }
}

fn named_questions(g: &Groups) -> bool {
    g.asking.len() > 1
}

/// Sum the complete rows that fit, shaping at most the visible prefix and one extra row.
fn whole_rows(heights: impl Iterator<Item = f32>, budget: f32) -> (f32, bool) {
    let mut height = 0.;
    for row in heights {
        if height + row > budget {
            return (height, false);
        }
        height += row;
    }
    (height, true)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    Heading(&'static str, usize),
    Question(usize),
    Divider,
    Session(usize),
    Fold { done: usize, failed: usize },
}

impl Item {
    fn height(self) -> f32 {
        match self {
            Self::Heading(..) => SECTION_H,
            Self::Question(_) => ASK_H,
            Self::Divider => GROUP_DIVIDER_H,
            Self::Session(_) => ROW_H,
            Self::Fold { .. } => FOLD_H,
        }
    }
}

fn body_items(g: &Groups, folded: Option<(usize, usize)>, ended_open: bool, questions_in_body: bool) -> Vec<Item> {
    let mut items = Vec::new();
    if questions_in_body {
        if named_questions(g) {
            items.push(Item::Heading("Needs you", g.asking.len()));
        }
        items.extend(g.asking.iter().copied().map(Item::Question));
        if !g.asking.is_empty() && !(g.running.is_empty() && g.ended.is_empty()) {
            items.push(Item::Divider);
        }
    }
    if !g.running.is_empty() && !(g.asking.is_empty() && g.ended.is_empty()) {
        items.push(Item::Heading("Working", g.running.len()));
    }
    items.extend(g.running.iter().copied().map(Item::Session));
    if let Some((done, failed)) = folded {
        items.push(Item::Fold { done, failed });
    } else if !g.ended.is_empty() && !(g.asking.is_empty() && g.running.is_empty()) {
        items.push(Item::Heading("Ended", g.ended.len()));
    }
    if folded.is_none() || ended_open {
        items.extend(g.ended.iter().copied().map(Item::Session));
    }
    items
}

fn ended_fold(c: Counts, query: &str) -> Option<(usize, usize)> {
    let done = c.done + c.stopped;
    let ended = done + c.failed;
    (c.total > FOLD_ABOVE && ended > 0 && !c.settled() && query.is_empty()).then_some((done, c.failed))
}

#[derive(Default)]
struct Tasks {
    entries: Vec<Entry>,
    counts: Counts,
    groups: Groups,
}

impl Tasks {
    fn new(entries: Vec<Entry>) -> Self {
        let counts = Counts::of(entries.iter().map(|e| &e.delegation));
        let groups = groups(&entries);
        Self { entries, counts, groups }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Session,
    Delegated,
}

#[derive(Default)]
struct Popover {
    open: bool,
    page: Page,
    last_counts: Counts,
}

impl Popover {
    fn observe(&mut self, counts: Counts) -> Act {
        let previous = std::mem::replace(&mut self.last_counts, counts);
        if counts.settled() {
            return if previous.settled() { Act::Nothing } else { Act::CollapseSoon };
        }
        if counts.asking > previous.asking {
            self.open = true;
            self.page = Page::Session;
            Act::OpenOverview
        } else if counts.total > previous.total {
            self.open = true;
            Act::Open
        } else {
            Act::Nothing
        }
    }

    fn clear(&mut self) {
        *self = Self::default();
    }

    fn set(&mut self, open: bool) {
        self.open = open;
    }

    fn scrolled(&mut self, away: bool) -> bool {
        let close = self.open && away;
        if close {
            self.set(false);
        }
        close
    }

    fn press_outside(&mut self) -> bool {
        std::mem::replace(&mut self.open, false)
    }
}

/// Capture draws only a few frames per step, so it needs the settled panel.
fn still(reduce_motion: bool, capturing: bool) -> bool {
    reduce_motion || capturing
}

enum PanelAction {
    Open(String),
    OpenWorkflow(String),
    RemoteControl(bool),
    Clear,
}

type OnPanelAction = Rc<dyn Fn(PanelAction, &mut Window, &mut App)>;

pub(crate) struct PanelView {
    popover: Popover,
    on_action: OnPanelAction,
    hovered: bool,
    spread: Glide,
    collapse: Option<Task<()>>,
    chat: Size<Pixels>,
    capturing: bool,
    face: Face,
    transcript: Weak<chat::Transcript>,
    workflow: Option<workflow::SessionMark>,
    machine_faces: HashMap<String, super::MachineFace>,
    hosts: Vec<hosts::Host>,
    links: crate::fleet::Links,
    tasks: Tasks,
    ended_open: bool,
    query: String,
    filtered: Option<Groups>,
    items: Vec<Item>,
    body_h: f32,
    body_h_without_questions: f32,
    list: ListState,
    session_scroll: ScrollHandle,
    asking_scroll: ListState,
    question_heights: RefCell<HashMap<usize, f32>>,
    questions_in_body: bool,
    folded: Option<(usize, usize)>,
    outer_wheel: Wheeled,
    asking_wheel: Wheeled,
    search: Entity<InputState>,
    _search_sub: Subscription,
    trigger: FocusHandle,
}

impl PanelView {
    fn new(window: &mut Window, on_action: OnPanelAction, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search sessions"));
        let search_sub = cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search_for(input.read(cx).value().to_string());
                cx.notify();
            }
        });
        Self {
            popover: Popover::default(),
            on_action,
            hovered: false,
            spread: Glide::from(0.).response(PANEL_GLIDE_RESPONSE),
            collapse: None,
            chat: size(px(FULL_W + 2. * SIDE), px(INITIAL_CHAT_HEIGHT)),
            capturing: false,
            face: Face::default(),
            transcript: Weak::new(),
            workflow: None,
            machine_faces: HashMap::new(),
            hosts: Vec::new(),
            links: Default::default(),
            tasks: Tasks::default(),
            ended_open: false,
            query: String::new(),
            filtered: None,
            items: Vec::new(),
            body_h: 0.,
            body_h_without_questions: 0.,
            list: ListState::new(0, ListAlignment::Top, px(80.)),
            session_scroll: ScrollHandle::new(),
            asking_scroll: ListState::new(0, ListAlignment::Top, px(0.)),
            question_heights: RefCell::default(),
            questions_in_body: false,
            folded: None,
            outer_wheel: Wheeled::default(),
            asking_wheel: Wheeled::default(),
            search,
            _search_sub: search_sub,
            trigger: cx.focus_handle(),
        }
    }

    fn set_tasks(&mut self, entries: Vec<Entry>) {
        self.tasks = Tasks::new(entries);
        self.question_heights.get_mut().clear();
        self.refresh_list(false);
    }

    fn refresh_list(&mut self, reset: bool) {
        let query = self.query.trim().to_lowercase();
        self.filtered = (!query.is_empty()).then(|| self.tasks.groups.filtered(&self.tasks.entries, &query));
        self.folded = ended_fold(self.tasks.counts, &query);
        self.sync_lists(reset);
    }

    fn visible_groups(&self) -> &Groups {
        if self.popover.page == Page::Delegated { self.filtered.as_ref().unwrap_or(&self.tasks.groups) } else { &self.tasks.groups }
    }

    fn sync_lists(&mut self, reset: bool) {
        let g = self.filtered.as_ref().unwrap_or(&self.tasks.groups);
        let n = self.visible_groups().asking.len();
        let items = body_items(g, self.folded, self.ended_open, self.questions_in_body);
        if self.items != items || reset {
            let previous = self.list.logical_scroll_top();
            self.body_h = items.iter().map(|item| item.height()).sum();
            self.body_h_without_questions =
                items.iter().filter(|item| !matches!(item, Item::Question(_) | Item::Divider | Item::Heading("Needs you", _))).map(|item| item.height()).sum();
            self.list.reset(items.len());
            if !reset && previous.item_ix < items.len() {
                self.list.scroll_to(previous);
            }
            self.items = items;
        }
        if self.asking_scroll.item_count() != n || reset {
            self.asking_scroll.reset(n);
        }
    }

    fn search_for(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.refresh_list(true);
        }
    }

    fn set_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.popover.page = page;
        self.question_heights.get_mut().clear();
        self.asking_scroll.reset(self.visible_groups().asking.len());
        if page == Page::Session {
            if self.search.read(cx).focus_handle(cx).is_focused(window) {
                self.trigger.focus(window, cx);
            }
            self.search.update(cx, |input, cx| input.set_value("", window, cx));
            self.search_for(String::new());
        }
        cx.notify();
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.popover.observe(self.tasks.counts) {
            Act::OpenOverview => {
                self.set_page(Page::Session, window, cx);
                self.session_scroll.set_offset(point(px(0.), px(0.)));
                self.collapse = None;
            }
            Act::Open => self.collapse = None,
            Act::CollapseSoon if self.popover.open => {
                self.collapse = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(COLLAPSE_AFTER).await;
                    this.update(cx, |v, cx| {
                        if !v.hovered && v.popover.page == Page::Session {
                            v.popover.set(false);
                            cx.notify();
                        }
                    })
                    .ok();
                }));
            }
            _ => {}
        }
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.popover.set(open);
        self.collapse = None;
        if !open {
            self.hovered = false;
        }
        if !open && self.search.read(cx).focus_handle(cx).is_focused(window) {
            self.trigger.focus(window, cx);
        }
        cx.notify();
    }

    fn transcript_changed(&self, transcript: Option<&Arc<chat::Transcript>>) -> bool {
        let ptr = transcript.map_or_else(|| Weak::<chat::Transcript>::new().as_ptr(), Arc::as_ptr);
        !std::ptr::eq(self.transcript.as_ptr(), ptr)
    }

    fn set_transcript(&mut self, transcript: Option<&Arc<chat::Transcript>>) {
        if let Some(t) = transcript {
            self.transcript = Arc::downgrade(t);
            self.workflow = workflow::pick_workflow(t);
        } else {
            self.transcript = Weak::new();
            self.workflow = None;
        }
    }

    fn measured(&mut self, chat: Size<Pixels>, cx: &mut Context<Self>) {
        if self.chat != chat {
            if self.chat.width != chat.width {
                self.question_heights.get_mut().clear();
            }
            self.chat = chat;
            crate::region::notify_after_draw(cx);
        }
    }

    fn question_width(&self, full: bool) -> f32 {
        let clipped = (FULL_W + 2. * SIDE - f32::from(self.chat.width)).max(0.);
        (QUESTION_W + if full { 4. } else { 0. } - clipped).max(1.)
    }

    fn measured_height(&self, i: usize, width: f32, window: &Window) -> f32 {
        let d = &self.tasks.entries[i].delegation;
        if question(d).is_none() {
            return ROW_H;
        }
        *self.question_heights.borrow_mut().entry(i).or_insert_with(|| question_height(d, width, window))
    }

    fn asking_heights<'a>(&'a self, full: bool, window: &'a Window) -> impl Iterator<Item = f32> + 'a {
        let width = self.question_width(full);
        self.visible_groups().asking.iter().map(move |&i| self.measured_height(i, width, window))
    }

    fn draw_row(&self, i: usize, window: &Window) -> Stateful<Div> {
        let entry = &self.tasks.entries[i];
        let height = self.measured_height(i, self.question_width(self.popover.page == Page::Delegated), window);
        row(entry, &self.machine_faces, super::unreachable_host(&entry.delegation, &self.hosts, &self.links), now_ms(), height, &self.on_action)
    }

    fn draw_asking(&self, full: bool, height: f32, cx: &mut Context<Self>) -> Option<Div> {
        let g = self.visible_groups();
        if g.asking.is_empty() || height <= 0. {
            return None;
        }
        let body =
            list(self.asking_scroll.clone(), cx.processor(|this, i, window, _| this.draw_row(this.visible_groups().asking[i], window).into_any_element()))
                .size_full();
        let viewport = div()
            .id("delegated-questions-scroll")
            .relative()
            .h(px(height))
            .child(body)
            .when(!full, |d| d.on_scroll(inner_wheel(&self.asking_scroll, &self.asking_wheel, &self.outer_wheel)))
            .vertical_scrollbar(&self.asking_scroll);
        Some(div().flex_none().flex().flex_col().when(named_questions(g), |d| d.child(section("Needs you", g.asking.len(), WAITING_TEXT))).child(viewport))
    }

    fn draw_full(&mut self, max_h: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let c = self.tasks.counts;
        let g = self.filtered.as_ref().unwrap_or(&self.tasks.groups);
        let head = div()
            .h(px(HEAD_H))
            .flex_none()
            .flex()
            .items_center()
            .px(px(8.))
            .gap(px(6.))
            .child(
                session::button("session-back")
                    .px(px(4.))
                    .text_color(TEXT_2)
                    .gap(px(4.))
                    .child(icon("back", 12., TEXT_3))
                    .child("Session")
                    .on_click(cx.listener(|this, _, window, cx| this.set_page(Page::Session, window, cx))),
            )
            .child(div().text_color(TEXT_4).child("/"))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(TEXT_2).child("Delegated"))
            .when(c.total > 0, |d| d.child(div().text_color(TEXT_4).child(c.total.to_string())))
            .child(div().flex_1())
            .when(c.settled(), |d| {
                let on_action = self.on_action.clone();
                d.child(session::button("delegated-clear").px(px(8.)).child("Clear").on_click(move |_, window, cx| on_action(PanelAction::Clear, window, cx)))
            })
            .child(close_button(cx));
        let search_shown = c.total > FOLD_ABOVE;
        let search = search_shown.then(|| {
            div().mx(px(14.)).mb(px(8.)).h(px(28.)).flex_none().flex().items_center().rounded_full().bg(FILL_2).child(
                Input::new(&self.search).aria_label("Search delegated sessions").small().appearance(false).cleanable(true).prefix(icon("search", 14., TEXT_3)),
            )
        });
        let available = (max_h - HEAD_H - if search_shown { SEARCH_H } else { 0. } - 10.).max(0.);
        let question_head = if named_questions(g) { SECTION_H } else { 0. };
        let has_body = !(g.running.is_empty() && g.ended.is_empty());
        let rule = !g.asking.is_empty() && has_body;
        let base_height = self.body_h_without_questions;
        let pinned_budget = (if has_body { (available / 2.).max(available - base_height) - GROUP_DIVIDER_H } else { available }) - question_head;
        let (total, pinned) = whole_rows(self.asking_heights(true, window), pinned_budget.max(0.));
        let questions_in_body = !pinned;
        if self.questions_in_body != questions_in_body {
            self.questions_in_body = questions_in_body;
            self.sync_lists(true);
        }
        let rule = rule && !questions_in_body;
        let asking_h = if questions_in_body { 0. } else { total };
        let asking = self.draw_asking(true, asking_h, cx).map(|d| d.mx(px(6.)));
        let asking_head = if asking.is_some() { question_head } else { 0. };
        let body_available = (available - asking_h - asking_head - if rule { GROUP_DIVIDER_H } else { 0. }).max(0.);
        let body_h = self.body_h.min(body_available);
        let rows = (!self.items.is_empty() && body_h > 0.).then(|| {
            let rows = list(self.list.clone(), cx.processor(|this, i, window, cx| this.draw_item(i, window, cx))).size_full();
            div().relative().mx(px(6.)).h(px(body_h)).child(rows).vertical_scrollbar(&self.list)
        });
        let g = self.visible_groups();
        let empty = if c.total == 0 {
            Some("No sessions delegated from this chat.".to_string())
        } else if g.asking.is_empty() && self.items.is_empty() {
            Some(format!("No sessions match “{}”.", self.query.trim()))
        } else {
            None
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .text_size(px(12.))
            .pb(px(6.))
            .child(head)
            .children(search)
            .children(asking)
            .when(rule, |d| d.child(div().mx(px(14.)).mb(px(6.)).h(px(1.)).bg(SEPARATOR)))
            .children(rows)
            .children(self.auto_note())
            .children(empty.map(|text| div().px(px(14.)).pb(px(8.)).text_color(TEXT_3).child(text)))
    }

    fn draw_item(&self, i: usize, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.items[i] {
            Item::Heading(name, n) => section(name, n, if name == "Needs you" { WAITING_TEXT } else { TEXT_3 }).into_any_element(),
            Item::Session(at) | Item::Question(at) => self.draw_row(at, window).into_any_element(),
            Item::Divider => div().h(px(GROUP_DIVIDER_H)).px(px(8.)).child(div().h(px(1.)).bg(SEPARATOR)).into_any_element(),
            Item::Fold { done, failed } => fold(done, failed, self.ended_open, cx).into_any_element(),
        }
    }

    fn auto_note(&self) -> Option<Div> {
        self.tasks.entries.iter().any(|e| e.delegation.placed_auto).then(|| {
            div()
                .px(px(14.))
                .py(px(8.))
                .text_size(px(11.5))
                .text_color(TEXT_3)
                .child("Placed by free memory. Each task got your uncommitted code and returns a branch.")
        })
    }

    fn draw_session(&self, max_h: f32, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.tasks.counts;
        let (asking_h, _) = whole_rows(self.asking_heights(false, window), PINNED_MAX);
        let asking = self.draw_asking(false, asking_h, cx);
        let delegated = (c.total > 0).then(|| {
            let working = c.starting + c.working;
            let ended = c.done + c.stopped + c.failed;
            let rest = match (working, ended) {
                (0, 0) => format!("{} asking", c.asking),
                (n, 0) => format!("{n} working"),
                (0, n) => format!("{n} ended"),
                (w, e) => format!("{w} working · {e} ended"),
            };
            let phase = if working > 0 {
                Phase::Working
            } else if c.failed > 0 {
                Phase::Failed
            } else {
                Phase::Done
            };
            session::section().px(px(8.)).py(px(8.)).child(section("Delegated", c.total, TEXT_2)).children(asking).child(
                session::link("delegated-show-all")
                    .child(glyph("delegated-show-all", phase))
                    .child(div().flex_1().min_w_0().truncate().child("Show delegated sessions"))
                    .child(div().flex_none().text_size(px(12.)).text_color(TEXT_3).child(rest))
                    .child(icon("chevron-right", 12., TEXT_3))
                    .on_click(cx.listener(|this, _, window, cx| this.set_page(Page::Delegated, window, cx))),
            )
        });
        let remote = self.face.remote.map(|remote| {
            let on_action = self.on_action.clone();
            session::remote_row(remote, self.face.remote_writable, move |on, window, cx| on_action(PanelAction::RemoteControl(on), window, cx))
        });
        div()
            .id("session-overview")
            .w_full()
            .max_h(px(max_h))
            .overflow_y_scroll()
            .track_scroll(&self.session_scroll)
            .on_scroll(outer_wheel(&self.session_scroll, &self.outer_wheel))
            .flex()
            .flex_col()
            .child(session::header(&self.face, close_button(cx)))
            .children(delegated)
            .children(self.auto_note())
            .children(self.face.context.map(|usage| session::context(&self.face, usage)))
            .children(remote)
            .children(self.workflow.as_ref().map(|w| {
                let id = w.id.clone();
                let on_action = self.on_action.clone();
                session::section().px(px(8.)).py(px(4.)).child(
                    session::link("session-workflow")
                        .aria_label(format!("{}. Open in the workflow panel", w.accessible()))
                        .child(session::workflow_glyph("session-workflow", w.mark))
                        .child(div().flex_none().text_color(TEXT_3).child("Workflow"))
                        .when(!w.name.is_empty(), |d| d.child(div().text_color(TEXT_4).child("·")).child(div().min_w_0().truncate().child(w.name.clone())))
                        .child(div().flex_1())
                        .child(icon("chevron-right", 12., TEXT_3))
                        .on_click(move |_, window, cx| on_action(PanelAction::OpenWorkflow(id.clone()), window, cx)),
                )
            }))
    }
}

impl Render for PanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target = if self.popover.open { 1. } else { 0. };
        if self.spread.tick(target, Instant::now(), still(cx.reduce_motion(), self.capturing)) {
            window.request_animation_frame();
        }
        let spread = self.spread.at().clamp(0., 1.);
        let this = cx.weak_entity();
        let measure = canvas(
            move |bounds, _, cx| {
                this.update(cx, |v, cx| v.measured(bounds.size, cx)).ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let popover = (self.popover.open || spread > 0.001).then(|| {
            let reduce_transparency = cx.try_global::<ReduceTransparency>().is_some_and(|r| r.0);
            let max_h = (f32::from(self.chat.height) - PANEL_TOP - 8.).max(0.);
            let content = match self.popover.page {
                Page::Session => self.draw_session(max_h, window, cx).into_any_element(),
                Page::Delegated => self.draw_full(max_h, window, cx).into_any_element(),
            };
            shell(material(reduce_transparency, cfg!(target_os = "macos")))
                .id("session-popover")
                .role(Role::Dialog)
                .aria_label("Session")
                .absolute()
                .top(px(PANEL_TOP - (1. - spread) * 5.))
                .right(px(SIDE))
                .w(px(FULL_W.min((f32::from(self.chat.width) - 2. * SIDE).max(0.))))
                .max_h(px(max_h))
                .overflow_hidden()
                .opacity(spread)
                .when(self.popover.open, |d| {
                    d.occlude().on_hover(cx.listener(|this, hovered, _, _| this.hovered = *hovered)).on_mouse_down_out(cx.listener(
                        |this, _: &MouseDownEvent, window, cx| {
                            if this.popover.press_outside() {
                                this.set_open(false, window, cx);
                            }
                        },
                    ))
                })
                .child(content)
        });
        div().absolute().inset_0().child(measure).children(popover)
    }
}

impl PanelView {
    /// The session's strip, which opens the popover; its pane's tab bar carries it.
    pub(crate) fn trigger(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let c = self.tasks.counts;
        let delegate = (c.total > 0).then(|| {
            let phase = match c.headline() {
                Headline::Asking(_) => Phase::Asking,
                Headline::Working(_) => Phase::Working,
                Headline::Settled { failed: 0, .. } => Phase::Done,
                Headline::Settled { .. } => Phase::Failed,
            };
            (headline(&c), phase, c.total)
        });
        let label = session::strip_label(&self.face, self.workflow.as_ref(), delegate.as_ref());
        let tip = label.clone();
        let strip = session::strip(&self.face, self.workflow.as_ref(), delegate, self.popover.open)
            .track_focus(&self.trigger)
            .tab_stop(true)
            .focus_visible(|s| s.border_color(ACCENT_RING))
            .aria_label(label)
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(|this, click: &ClickEvent, window, cx| {
                if !matches!(click, ClickEvent::Mouse(_)) {
                    this.set_open(!this.popover.open, window, cx);
                }
            }));
        let strip = ui::popover_trigger(strip, self.popover.open, cx.listener(|this, _, window, cx| this.set_open(true, window, cx)));
        strip.into_any_element()
    }
}

fn close_button(cx: &mut Context<PanelView>) -> Stateful<Div> {
    session::button("session-collapse")
        .w(px(24.))
        .justify_center()
        .aria_label("Collapse session panel")
        .child(icon("chevron-up", 12., TEXT_3))
        .on_click(cx.listener(|this, _, window, cx| this.set_open(false, window, cx)))
}

fn section(name: &'static str, n: usize, colour: Token) -> Div {
    div()
        .h(px(SECTION_H))
        .w_full()
        .flex_none()
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colour)
        .child(name)
        .child(div().font_weight(FontWeight::NORMAL).text_color(TEXT_4).child(n.to_string()))
}

fn fold(done: usize, failed: usize, open: bool, cx: &mut Context<PanelView>) -> Stateful<Div> {
    let phase = if failed > 0 { Phase::Failed } else { Phase::Done };
    session::link("delegated-fold")
        .h(px(FOLD_H))
        .aria_expanded(open)
        .child(glyph("delegated-fold", phase))
        .when(done > 0, |d| d.child(format!("{done} done")))
        .when(done > 0 && failed > 0, |d| d.child("·"))
        .when(failed > 0, |d| d.child(div().text_color(FAILED_TEXT).child(format!("{failed} failed"))))
        .child(div().flex_1())
        .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., TEXT_4))
        .on_click(cx.listener(|this, _, _, cx| {
            this.ended_open = !this.ended_open;
            this.refresh_list(false);
            cx.notify();
        }))
}

impl Desktop {
    fn delegated_view(&mut self, parent: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<PanelView> {
        if let Some(view) = self.delegated.panels.get(parent) {
            return view.clone();
        }
        let entries = self.delegated_entries(parent);
        let id = parent.to_string();
        let desktop = cx.weak_entity();
        let on_action: OnPanelAction = Rc::new(move |action, window, cx| {
            desktop.update(cx, |this, cx| this.on_session_panel(&id, action, window, cx)).ok();
        });
        let view = cx.new(|cx| {
            let mut view = PanelView::new(window, on_action, cx);
            view.set_tasks(entries);
            view
        });
        self.delegated.panels.insert(parent.to_string(), view.clone());
        view
    }

    fn open_delegation_from(&mut self, parent: &str, child: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(slot) = self.delegated.panels.get(parent) {
            slot.update(cx, |v, cx| v.set_open(false, window, cx));
        }
        self.delegated_open(child, window, cx);
    }

    pub(crate) fn delegated_roles_changed(&mut self, before: &[Summary], cx: &mut Context<Self>) {
        let roles = bot_roles(&self.agents.list);
        if roles == bot_roles(before) {
            return;
        }
        for slot in self.delegated.panels.values() {
            slot.update(cx, |panel, cx| {
                if update_roles(&mut panel.tasks.entries, &roles) {
                    panel.refresh_list(false);
                    cx.notify();
                }
            });
        }
    }

    fn delegated_entries(&self, parent: &str) -> Vec<Entry> {
        shown(self.agents.delegations.of(parent), &self.delegated.cleared)
            .map(|d| Entry { delegation: d.clone(), role: self.agents.get(&d.child_id).and_then(|a| a.bot.as_ref()).map(|b| b.name.clone()) })
            .collect()
    }

    fn on_session_panel(&mut self, parent: &str, ev: PanelAction, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            PanelAction::Open(agent) => self.open_delegation_from(parent, &agent, window, cx),
            PanelAction::OpenWorkflow(call) => {
                self.delegated_set_open(parent, false, window, cx);
                self.chat_open_workflow(parent, &call, window, cx);
            }
            PanelAction::RemoteControl(on) => self.chat_request_remote_control(parent, on, cx),
            PanelAction::Clear => {
                let tasks = self.agents.delegations.of(parent);
                if Counts::of(shown(tasks, &self.delegated.cleared)).settled() {
                    self.delegated.clear_settled(tasks);
                    let entries = self.delegated_entries(parent);
                    let Some(view) = self.delegated.panels.get(parent) else { return };
                    view.update(cx, |v, cx| {
                        v.popover.clear();
                        v.set_open(false, window, cx);
                        v.search.update(cx, |input, cx| input.set_value("", window, cx));
                        v.query.clear();
                        v.set_tasks(entries);
                    });
                    cx.notify();
                }
            }
        }
    }

    pub(crate) fn delegated_changed(&mut self, parent: &str, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.delegated_view(parent, window, cx);
        let entries = self.delegated_entries(parent);
        view.update(cx, |v, cx| {
            v.set_tasks(entries);
            v.changed(window, cx);
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn session_panel_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.screen != crate::desktop::chrome::Screen::Sessions || self.overlay.is_some() || self.new_form.read(cx).shown() {
            return false;
        }
        let Some(slot) = self.session().filter(|id| self.delegated_parent(id).is_none()).and_then(|id| self.delegated.panels.get(id)) else {
            return false;
        };
        if !slot.read(cx).popover.open {
            return false;
        }
        slot.update(cx, |v, cx| v.set_open(false, window, cx));
        true
    }

    pub(crate) fn delegated_scrolled(&mut self, parent: &str, away: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(slot) = self.delegated.panels.get(parent) {
            slot.update(cx, |v, cx| {
                if v.popover.scrolled(away) {
                    v.set_open(false, window, cx);
                }
            });
        }
    }

    pub(crate) fn delegated_set_open(&mut self, parent: &str, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.delegated_view(parent, window, cx);
        view.update(cx, |v, cx| v.set_open(open, window, cx));
    }

    pub(crate) fn capture_delegated_list(&mut self, parent: &str, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.delegated_view(parent, window, cx);
        view.update(cx, |v, cx| {
            v.set_open(true, window, cx);
            v.set_page(Page::Delegated, window, cx);
            v.search.update(cx, |input, cx| input.set_value(query.to_string(), window, cx));
            v.search_for(query.to_string());
        });
    }

    pub(crate) fn delegated_panel(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Entity<PanelView>> {
        if !session_chrome(&self.agents.list, agent) || self.agents.get(agent).is_none() {
            return None;
        }
        let view = self.delegated_view(agent, window, cx);
        let summary = self.agents.get(agent)?;
        let branch = self.worktree_of(&summary.cwd).map(|tree| tree.branch.as_str()).filter(|b| !b.is_empty());
        let name = self.store.agents.label_ref(&summary.provider).unwrap_or_else(|| provider_name(&summary.provider));
        let remote = self.delegated.remote(&self.agents, summary);
        let face = FaceInputs::new(summary, name, branch, remote, !self.agents.observe_only());
        let transcript = self.chats.views.get(agent).map(|v| &v.read(cx).session().transcript);
        let machine_faces = self.task_machine_faces();
        let hosts = &self.fleet.hosts;
        let capturing = self.capturing;
        let panel = view.read(cx);
        let face_changed = !panel.face.matches(&face);
        let transcript_changed = panel.transcript_changed(transcript);
        let hosts_changed = panel.hosts != hosts.list;
        let links_changed = panel.links.0 != hosts.links.0;
        if face_changed || transcript_changed || hosts_changed || links_changed || panel.capturing != capturing || panel.machine_faces != machine_faces {
            let transcript = transcript.cloned();
            view.update(cx, |v, _| {
                if face_changed {
                    v.face = face.into();
                }
                if transcript_changed {
                    v.set_transcript(transcript.as_ref());
                }
                if hosts_changed {
                    v.hosts.clone_from(&hosts.list);
                }
                if links_changed {
                    v.links.clone_from(&hosts.links);
                }
                v.capturing = capturing;
                v.machine_faces = machine_faces;
            });
        }
        if let Some(chat) = self.chats.views.get(agent) {
            chat.read(cx).popover_open.set(view.read(cx).popover.open);
        }
        Some(view)
    }
}

fn session_chrome(list: &[Summary], agent: &str) -> bool {
    super::child_view::parent_of(list, agent).is_none()
}

fn bot_roles(list: &[Summary]) -> HashMap<&str, &str> {
    list.iter().filter_map(|a| a.bot.as_ref().map(|role| (a.id.as_str(), role.name.as_str()))).collect()
}

fn update_roles(entries: &mut [Entry], roles: &HashMap<&str, &str>) -> bool {
    let mut changed = false;
    for entry in entries {
        let role = roles.get(entry.delegation.child_id.as_str()).copied();
        if entry.role.as_deref() != role {
            entry.role = role.map(str::to_string);
            changed = true;
        }
    }
    changed
}

/// A row's title in two parts: the Bot's role, which never shrinks, then the task's own title, which truncates.
/// A role with no task title stands alone; "Session" for neither.
fn row_title(d: &Delegation, role: Option<&str>) -> (Option<String>, String) {
    match (role, d.title.as_str()) {
        (Some(bot), "") => (None, bot.to_string()),
        (Some(bot), title) => (Some(format!("{bot} \u{b7}")), title.to_string()),
        (None, "") => (None, "Session".to_string()),
        (None, title) => (None, title.to_string()),
    }
}

fn row(entry: &Entry, faces: &HashMap<String, super::MachineFace>, down: Option<String>, now: i64, height: f32, on_action: &OnPanelAction) -> Stateful<Div> {
    let d = &entry.delegation;
    let phase = d.phase();
    let look = phase_look(phase);
    let colour = if down.is_some() { WAITING_TEXT } else { look.colour };
    let status = down.map_or_else(|| look.label.to_string(), |host| super::unreachable_label(&host));
    let (role, title) = row_title(d, entry.role.as_deref());
    let elapsed = clock(d.elapsed_ms(now));
    let accessible = format!(
        "{}{title}, {}, {status}, {elapsed}.{}",
        role.as_deref().map_or(String::new(), |r| format!("{r} ")),
        provider_name(&d.agent),
        if d.child_id.is_empty() { "" } else { " Open session" }
    );
    let open = d.child_id.clone();
    let opens = !d.child_id.is_empty();
    let end = div()
        .size(px(24.))
        .flex_none()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(div().when(opens, |d| d.group_hover("delegated-row", |s| s.invisible())).child(glyph(&d.task_id, phase)))
        .when(opens, |d| {
            d.child(div().absolute().inset_0().flex().items_center().justify_center().invisible().group_hover("delegated-row", |s| s.visible()).child(icon(
                "chevron-right",
                12.,
                TEXT_3,
            )))
        });
    let top = div()
        .flex()
        .items_start()
        .gap(px(10.))
        .child(div().w(px(16.)).flex_none().pt(px(2.)).child(provider_icon(&d.agent, 14., TEXT)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(18.))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(TEXT)
                        .children(role.map(|role| div().flex_none().child(role)))
                        .child(div().min_w_0().truncate().child(title)),
                )
                .child(
                    div()
                        .h(px(16.))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px(12.))
                        .text_color(TEXT_3)
                        .child(div().min_w_0().truncate().text_color(colour).child(status))
                        .child("\u{b7}")
                        .child(div().font_family(code_font()).child(elapsed))
                        .when(!d.environment_id.is_empty() && d.environment_id != "auto", |row| {
                            row.child("·").child(super::machine_icon(faces, &d.environment_id)).child(d.machine_name.clone())
                        }),
                ),
        )
        .child(end);
    let asks = question(d).map(|text| {
        div()
            .ml(px(26.))
            .mt(px(QUESTION_TOP_GAP))
            .text_size(px(QUESTION_SIZE))
            .line_height(px(QUESTION_LINE))
            .text_color(TEXT_2)
            .line_clamp(QUESTION_LINES)
            .child(text.to_owned())
    });
    let row = div()
        .id(SharedString::from(format!("delegated-{}", d.task_id)))
        .aria_label(accessible)
        .w_full()
        .h(px(height))
        .overflow_hidden()
        .group("delegated-row")
        .px(px(8.))
        .py(px(7.))
        .flex()
        .flex_col()
        .rounded(px(9.))
        .child(top)
        .children(asks);
    if opens {
        let on_action = on_action.clone();
        row.role(Role::Button)
            .cursor_pointer()
            .hover(|s| s.bg(FILL_2))
            .active(|s| s.bg(FILL_3))
            .on_click(move |_, window, cx| on_action(PanelAction::Open(open.clone()), window, cx))
    } else {
        row
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Act, Entry, Groups, Item, Material, Page, Popover, QUESTION_LINE, QUESTION_TOP_GAP, ROW_H, body_items, clock, ended_fold, groups, headline, matches,
        material, named_questions, question, row_height, row_title, session_chrome, still, update_roles, whole_rows,
    };
    use agents::Summary;
    use agents::delegations::{Counts, Delegation};
    use std::collections::HashMap;

    fn counts(starting: usize, working: usize, asking: usize, done: usize, failed: usize) -> Counts {
        Counts { total: starting + working + asking + done + failed, starting, working, asking, done, failed, stopped: 0 }
    }

    #[test]
    fn the_panel_opens_for_a_new_delegation_or_a_new_question() {
        let mut w = Popover::default();
        assert_eq!(w.observe(counts(1, 0, 0, 0, 0)), Act::Open);
        assert_eq!(w.observe(counts(0, 1, 0, 0, 0)), Act::Nothing);
        assert_eq!(w.observe(counts(0, 2, 0, 0, 0)), Act::Open);
        assert_eq!(w.observe(counts(0, 1, 1, 0, 0)), Act::OpenOverview);
        assert_eq!(w.observe(counts(0, 2, 0, 0, 0)), Act::Nothing, "an answered question is no news");
    }

    #[test]
    fn the_capsule_says_what_needs_the_user_first_then_what_works_then_how_it_ended() {
        assert_eq!(headline(&counts(0, 1, 1, 1, 0)), "1 needs you");
        assert_eq!(headline(&counts(1, 1, 0, 1, 0)), "2 working");
        assert_eq!(headline(&counts(0, 0, 0, 2, 0)), "2 done");
        assert_eq!(headline(&counts(0, 0, 0, 2, 1)), "2 done, 1 failed");
    }

    #[test]
    fn elapsed_time_reads_as_a_clock() {
        assert_eq!([clock(-5), clock(7_000), clock(125_000), clock(3_723_000)], ["0:00", "0:07", "2:05", "1:02:03"]);
    }

    #[test]
    fn a_hired_bots_row_leads_with_its_role_kept_apart_from_the_title_that_truncates() {
        let task = |title: &str| Delegation { title: title.into(), ..Default::default() };
        let parts = |role: Option<&str>, title: &str| (role.map(str::to_string), title.to_string());
        assert_eq!(row_title(&task("Build login"), Some("Dev")), parts(Some("Dev \u{b7}"), "Build login"));
        assert_eq!(row_title(&task(""), Some("QA")), parts(None, "QA"));
        assert_eq!(row_title(&task("Build login"), None), parts(None, "Build login"));
        assert_eq!(row_title(&task(""), None), parts(None, "Session"));
    }

    fn entry(id: &str, status: &str, question: &str, created_at: i64, settled_at: i64) -> Entry {
        let delegation = Delegation { task_id: id.into(), status: status.into(), question: question.into(), created_at, settled_at, ..Default::default() };
        Entry { delegation, role: None }
    }

    #[test]
    fn questions_pin_on_top_running_sessions_go_oldest_first_and_ended_ones_latest_first() {
        let entries = [
            entry("late", "working", "", 30, 0),
            entry("done-early", "completed", "", 1, 10),
            entry("asks", "working", "Vitest or Jest?", 20, 0),
            entry("early", "starting", "", 10, 0),
            entry("failed-late", "failed", "", 2, 40),
            entry("stopped", "cancelled", "", 3, 20),
        ];
        let g = groups(&entries);
        assert_eq!(g.asking, [2]);
        assert_eq!(g.running, [3, 0]);
        assert_eq!(g.ended, [4, 5, 1]);
    }

    #[test]
    fn search_matches_title_provider_and_phase_and_unfolds_matching_ended_sessions() {
        let mut e = entry("a", "failed", "", 0, 1);
        e.delegation.title = "Check bundle size".into();
        e.delegation.agent = "claude".into();
        assert!(matches(&e, "bundle size claude code failed"));
        assert!(!matches(&e, "working"));
        assert_eq!(ended_fold(counts(0, 1, 0, 5, 1), ""), Some((5, 1)));
        assert_eq!(ended_fold(counts(0, 1, 0, 5, 1), "failed"), None);
        assert_eq!(ended_fold(counts(0, 1, 0, 5, 0), ""), None);
        assert_eq!(ended_fold(counts(0, 0, 0, 6, 1), ""), None);
    }

    #[test]
    fn an_open_panel_stays_open_at_the_end_and_shuts_when_scrolled_away() {
        let mut panel = Popover::default();
        panel.set(true);
        assert!(!panel.scrolled(false));
        assert!(panel.open);
        assert!(panel.scrolled(true));
        assert!(!panel.open);
        assert!(!panel.scrolled(true));
    }

    #[test]
    fn an_outside_press_closes_an_open_panel_immediately() {
        let mut panel = Popover::default();
        panel.set(true);
        assert!(panel.press_outside());
        assert!(!panel.open);
        assert!(!panel.press_outside());
    }

    #[test]
    fn a_new_question_reopens_the_panel_on_the_session_overview() {
        let mut panel = Popover::default();
        panel.observe(counts(0, 1, 0, 0, 0));
        panel.page = Page::Delegated;
        panel.set(false);
        assert_eq!(panel.observe(counts(0, 0, 1, 0, 0)), Act::OpenOverview);
        assert!(panel.open);
        assert_eq!(panel.page, Page::Session);
    }

    #[test]
    fn clearing_a_settled_list_closes_the_panel_and_resets_the_overview() {
        let mut panel = Popover { open: true, page: Page::Delegated, ..Popover::default() };
        panel.observe(counts(0, 0, 0, 1, 0));
        panel.clear();
        assert!(!panel.open);
        panel.set(true);
        assert_eq!(panel.page, Page::Session);
        assert_eq!(panel.observe(counts(0, 1, 0, 0, 0)), Act::Open);
    }

    #[test]
    fn glass_gives_way_to_a_solid_panel_where_blur_is_not_drawn_or_transparency_is_reduced() {
        assert_eq!(
            [material(false, true), material(true, true), material(false, false), material(true, false)],
            [Material::Glass, Material::Solid, Material::Solid, Material::Solid]
        );
        assert!(still(false, true));
        assert!(still(true, false));
        assert!(!still(false, false));
    }

    #[test]
    fn only_a_session_waiting_on_an_answer_shows_its_question() {
        let completed = entry("done", "completed", "Which runner?", 0, 1);
        let asking = entry("asks", "working", "Which runner?", 0, 0);
        assert_eq!(question(&completed.delegation), None);
        assert_eq!(question(&asking.delegation), Some("Which runner?"));
        assert_eq!(row_height(0), ROW_H);
        assert_eq!(row_height(1), ROW_H + QUESTION_TOP_GAP + QUESTION_LINE);
        assert_eq!(row_height(2), ROW_H + QUESTION_TOP_GAP + 2. * QUESTION_LINE);
        assert_eq!(row_height(8), row_height(2));
    }

    #[test]
    fn the_pinned_budget_accepts_whole_questions_or_scrolls_them_with_the_divider() {
        let short = row_height(1);
        let long = row_height(2);
        assert_eq!(whole_rows([long, short, long].into_iter(), long + short + 2.), (long + short, false));
        assert_eq!(whole_rows([long, short, long].into_iter(), 2. * long + short), (2. * long + short, true));
        let grouped = Groups { asking: vec![2], running: vec![3], ended: vec![1] };
        assert_eq!(
            body_items(&grouped, None, false, true),
            [Item::Question(2), Item::Divider, Item::Heading("Working", 1), Item::Session(3), Item::Heading("Ended", 1), Item::Session(1)]
        );
    }

    #[test]
    fn headings_name_adjacent_groups_and_multiple_pinned_questions() {
        let only_work = Groups { running: vec![0, 1], ..Groups::default() };
        assert_eq!(body_items(&only_work, None, false, false), [Item::Session(0), Item::Session(1)]);
        let only_ended = Groups { ended: vec![0], ..Groups::default() };
        assert_eq!(body_items(&only_ended, None, false, false), [Item::Session(0)]);
        let grouped = Groups { asking: vec![2], running: vec![3], ended: vec![0, 1] };
        assert!(!named_questions(&grouped));
        assert!(named_questions(&Groups { asking: vec![2, 4], ..Groups::default() }));
        let folded = [Item::Heading("Working", 1), Item::Session(3), Item::Fold { done: 1, failed: 1 }];
        assert_eq!(body_items(&grouped, Some((1, 1)), false, false), folded);
        assert_eq!(body_items(&grouped, Some((1, 1)), true, false), [folded.as_slice(), &[Item::Session(0), Item::Session(1)]].concat());
    }

    #[test]
    fn the_session_strip_is_hidden_in_its_delegating_chats_child() {
        let parent = Summary { id: "p".into(), ..Summary::default() };
        let child = Summary { id: "c".into(), parent: "p".into(), relationship: "subagent".into(), ..Summary::default() };
        assert!(!session_chrome(&[parent.clone(), child.clone()], "c"));
        assert!(session_chrome(&[parent, child.clone()], "p"));
        assert!(session_chrome(&[child], "c"), "an orphan opens as its own chat");
    }

    #[test]
    fn a_new_bot_role_updates_the_title_and_search_without_a_task_update() {
        let mut row = entry("asks", "working", "Which runner?", 0, 0);
        row.delegation.title = "Add tests".into();
        row.delegation.child_id = "child".into();
        let mut entries = [row];
        assert!(update_roles(&mut entries, &HashMap::from([("child", "QA")])));
        assert!(matches(&entries[0], "qa"));
        assert_eq!(row_title(&entries[0].delegation, entries[0].role.as_deref()), (Some("QA \u{b7}".into()), "Add tests".into()));
        assert!(!update_roles(&mut entries, &HashMap::from([("child", "QA")])));
        assert!(update_roles(&mut entries, &HashMap::new()));
        assert!(!matches(&entries[0], "qa"));
    }

    #[test]
    fn ending_the_last_active_session_schedules_a_collapse_once() {
        let mut w = Popover::default();
        assert_eq!(w.observe(counts(0, 2, 0, 0, 0)), Act::Open);
        assert_eq!(w.observe(counts(0, 1, 0, 1, 0)), Act::Nothing);
        assert_eq!(w.observe(counts(0, 0, 0, 1, 1)), Act::CollapseSoon);
        assert_eq!(w.observe(counts(0, 0, 0, 1, 1)), Act::Nothing);
        assert_eq!(w.observe(counts(0, 1, 0, 1, 2)), Act::Open);
    }
}
