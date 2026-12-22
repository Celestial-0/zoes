use super::header::tip;
use super::{Editor, Selected};
use crate::design::edit::{self, Action};
use agents::design::editing::Phase;
use agents::design::patch::Refusal;
use gpui_kit::component::input::{Escape, Input};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use web::design::{Device, Mode, Tool};

const LIFT: f32 = 18.;
const RADIUS: f32 = 13.;
const PAD: f32 = 5.;
const GAP: f32 = 2.;
const BUTTON_H: f32 = 32.;
const SMALL_H: f32 = 28.;
const SIDE: f32 = 12.;
/// Between the edit bar and the pill under it.
const STACK: f32 = 8.;
/// A bar's padding and border, both sides.
const FRAME: f32 = 2. * PAD + 2.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum PillPart {
    Tool(Tool),
    Preview,
    Device(Device),
    Rule,
    ZoomOut,
    Percent,
    ZoomIn,
}

const PILL: [PillPart; 11] = [
    PillPart::Tool(Tool::Select),
    PillPart::Tool(Tool::Hand),
    PillPart::Preview,
    PillPart::Rule,
    PillPart::Device(Device::Desktop),
    PillPart::Device(Device::Tablet),
    PillPart::Device(Device::Phone),
    PillPart::Rule,
    PillPart::ZoomOut,
    PillPart::Percent,
    PillPart::ZoomIn,
];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pill {
    button: f32,
    percent: f32,
    rule_margin: f32,
    zoom_steps: bool,
}

impl Pill {
    fn new(width: f32) -> Self {
        match width {
            w if w > 410. => Self { button: 32., percent: 45., rule_margin: 5., zoom_steps: true },
            w if w > 340. => Self { button: 27., percent: 45., rule_margin: 5., zoom_steps: true },
            w if w > 290. => Self { button: 25., percent: 38., rule_margin: 1., zoom_steps: true },
            _ => Self { button: 25., percent: 38., rule_margin: 1., zoom_steps: false },
        }
    }

    fn parts(self) -> impl Iterator<Item = PillPart> {
        PILL.into_iter().filter(move |p| self.zoom_steps || !matches!(p, PillPart::ZoomOut | PillPart::ZoomIn))
    }

    fn part_width(self, part: PillPart) -> f32 {
        match part {
            PillPart::Rule => 1. + 2. * self.rule_margin,
            PillPart::Percent => self.percent,
            _ => self.button,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum EditPart {
    Dismiss,
    Rule,
    Action(Action, &'static str),
    Field,
    Apply,
}

impl EditPart {
    /// What the part takes of a row, its margins included; for the field, the least it can be typed in.
    fn width(self, kind: bool) -> f32 {
        match self {
            Self::Dismiss if kind => 104.,
            Self::Dismiss => 30.,
            Self::Rule => 9.,
            Self::Action(_, label) => match label {
                "A+" | "A−" => 32.,
                "Text" => 42.,
                "Color" => 48.,
                _ => 62.,
            },
            Self::Field => 128.,
            Self::Apply => 72.,
        }
    }
}

fn row_width(widths: impl Iterator<Item = f32>) -> f32 {
    let (n, sum) = widths.fold((0, 0.), |(n, sum), w| (n + 1, sum + w));
    sum + (n as f32 - 1.) * GAP
}

#[derive(Debug, PartialEq)]
struct EditBar {
    /// Whether the chip says what kind of element it holds.
    kind: bool,
    rows: Vec<Vec<EditPart>>,
}

impl EditBar {
    const MAX_W: f32 = 560.;

    fn new(width: f32, has_text: bool) -> Self {
        let inner = (width - 2. * SIDE).min(Self::MAX_W) - FRAME;
        let row = |short: bool| {
            let actions = Action::ALL.into_iter().filter(move |(a, _)| has_text || *a != Action::Text).map(move |(action, label)| {
                let label = match action {
                    Action::Larger if short => "A+",
                    Action::Smaller if short => "A−",
                    _ => label,
                };
                EditPart::Action(action, label)
            });
            [EditPart::Dismiss, EditPart::Rule].into_iter().chain(actions).collect::<Vec<_>>()
        };
        let value = [EditPart::Field, EditPart::Apply];
        for (kind, short) in [(true, false), (true, true), (false, true)] {
            let one = [row(short), value.to_vec()].concat();
            if row_width(one.iter().map(|p| p.width(kind))) <= inner {
                return Self { kind, rows: vec![one] };
            }
        }
        let kind = row_width(row(true).iter().map(|p| p.width(true))) <= inner;
        Self { kind, rows: vec![row(true), value.to_vec()] }
    }

    fn height(rows: usize) -> f32 {
        rows as f32 * BUTTON_H + (rows as f32 - 1.) * GAP + FRAME
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum RescuePart {
    Message,
    Retry,
    Discard,
    Export,
}

impl RescuePart {
    /// What the part takes of a row; for the message, its icon and what it needs to read `letters` long.
    fn width(self, letters: usize) -> f32 {
        match self {
            Self::Message => 22. + (letters as f32 * 6.5).min(260.),
            Self::Retry => 48.,
            Self::Discard => 92.,
            Self::Export => 88.,
        }
    }
}

/// The footer's rows for a save in trouble: one, or in a pane too narrow for it the message over its actions.
fn rescue_rows(width: f32, letters: usize, actions: &[RescuePart]) -> Vec<Vec<RescuePart>> {
    let fits = |row: &[RescuePart]| row_width(row.iter().map(|p| p.width(letters))) <= width - 2. * SIDE;
    let one = [&[RescuePart::Message], actions].concat();
    if fits(&one) {
        return vec![one];
    }
    let mut rows = vec![vec![RescuePart::Message], Vec::new()];
    for part in actions {
        let row = rows.last_mut().expect("it starts with two rows");
        row.push(*part);
        if row.len() > 1 && !fits(row) {
            row.pop();
            rows.push(vec![*part]);
        }
    }
    rows
}

struct ZoomChoice {
    /// The fit when none.
    percent: Option<u16>,
    label: &'static str,
    keys: Option<&'static str>,
}

const ZOOMS: [ZoomChoice; 5] = [
    ZoomChoice { percent: None, label: "Fit", keys: Some("⌘0") },
    ZoomChoice { percent: Some(50), label: "50%", keys: None },
    ZoomChoice { percent: Some(100), label: "100%", keys: Some("⇧0") },
    ZoomChoice { percent: Some(150), label: "150%", keys: None },
    ZoomChoice { percent: Some(200), label: "200%", keys: None },
];

fn chosen(entry: Option<u16>, fit: bool, percent: Option<u16>) -> bool {
    match entry {
        None => fit,
        Some(_) => !fit && entry == percent,
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Footer {
    left: Left,
    right: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Left {
    Trouble(String),
    Editing(String),
    Agent(String),
    Quiet(String),
}

const OFFLINE: &str = "Offline.";

#[derive(Default)]
struct News {
    trouble: Option<String>,
    editing: Option<String>,
    agent: Option<String>,
    notice: Option<String>,
    waiting: Option<&'static str>,
}

fn footer(news: News, rest: String, hint: Option<&str>, width: f32) -> Footer {
    let News { trouble, editing, agent, notice, waiting } = news;
    if let Some(mut trouble) = trouble {
        if let Some(waiting) = waiting {
            let said = trouble.starts_with(OFFLINE);
            trouble = format!("{trouble} {}", if said { waiting.trim_start_matches(OFFLINE).trim_start() } else { waiting });
        }
        return Footer { left: Left::Trouble(trouble), right: None };
    }
    let notice = waiting.map(str::to_string).or(notice);
    if let Some(editing) = editing {
        return Footer { left: Left::Editing(editing), right: notice };
    }
    let hint = hint.filter(|_| width > 510.).map(str::to_string);
    match (agent, notice) {
        (Some(agent), notice) => Footer { left: Left::Agent(agent), right: notice.or(hint) },
        (None, Some(notice)) => Footer { left: Left::Quiet(notice), right: None },
        (None, None) => Footer { left: Left::Quiet(rest), right: hint },
    }
}

enum Shows {
    /// The source, in a build that can't draw the page.
    OnlySource,
    Source {
        shortened: bool,
    },
    Preview,
    Page {
        rev: i64,
        picks: bool,
    },
}

fn quiet(shows: Shows) -> (String, Option<&'static str>) {
    match shows {
        Shows::OnlySource => ("This build can't draw designs, so you see the source. Export gives you the file.".into(), Some("Read only")),
        Shows::Source { shortened: true } => ("Source".into(), Some("Read only · long data URIs are shortened")),
        Shows::Source { shortened: false } => ("Source".into(), Some("Read only")),
        Shows::Preview => ("Preview".into(), Some("Follow links in the page")),
        Shows::Page { rev, picks } => (format!("Revision {rev}"), picks.then_some("Click an element to add it to chat")),
    }
}

fn trouble(phase: &Phase, unread: Option<&str>) -> Option<String> {
    if let Some(why) = unread {
        return Some(format!("Couldn't load the saved design: {why} Your edit is kept."));
    }
    match phase {
        Phase::Failed(why) => Some(format!("Couldn't save: {why}")),
        Phase::Conflict => Some("Changed somewhere else. Your edit is kept.".into()),
        Phase::Disconnected => Some("Offline. Your edit is kept.".into()),
        Phase::Saved | Phase::Saving => None,
    }
}

fn floating(bar: Div) -> Div {
    bar.p(px(PAD)).rounded(px(RADIUS)).bg(POPOVER).border_1().border_color(SEPARATOR_STRONG).shadow(vec![ui::shadow(rgba(0x00000033), 4., 12.)])
}

fn rule(space: f32) -> Div {
    div().w(px(1.)).h(px(15.)).mx(px(space)).flex_none().bg(SEPARATOR_STRONG)
}

/// The fill tokens all but vanish on a light bar.
fn chosen_fill() -> Hsla {
    Hsla::from(TEXT).opacity(0.12)
}

fn pick(id: &'static str, glyph: &'static str, width: f32, on: bool, says: String) -> Stateful<Div> {
    // The play glyph is drawn smaller in its box than the others.
    let size = if glyph == "play" { 19. } else { 16. };
    ui::glyph_frame(id, width, BUTTON_H, 8.)
        .relative()
        .children(on.then(|| div().absolute().inset_0().rounded(px(8.)).bg(chosen_fill())))
        .child(icon(glyph, size, if on { TEXT } else { TEXT_2 }))
        .tooltip(tip(says))
}

fn keyed(name: &str, keys: &str) -> String {
    format!("{name}  {}", ui::os_keys(keys))
}

impl Editor {
    /// How much of the stage above the tools the edit bar covers, which the native page has to stay clear of.
    pub(super) fn bar_room(&self) -> f32 {
        let Some(selected) = &self.selected else { return 0. };
        let rows = if self.refused().is_some() { 1 } else { EditBar::new(self.width(), selected.text.is_some()).rows.len() };
        EditBar::height(rows) + STACK
    }

    /// Why the picked element can't be edited here at all, if it can't.
    fn refused(&self) -> Option<&Refusal> {
        let selected = self.selected.as_ref()?;
        selected.refusal.as_ref().filter(|_| selected.text.is_none() && (selected.pick.font_px <= 0. || !self.can_edit()))
    }

    pub(super) fn tools(&self, cx: &mut Context<Self>) -> Div {
        if self.viewing_source || !self.surface_ready() {
            return div().flex_none();
        }
        let pill = Pill::new(self.width());
        let parts: Vec<_> = pill.parts().map(|part| self.pill_part(part, pill, cx)).collect();
        div()
            .flex_none()
            .relative()
            .px(px(SIDE))
            .pb(px(LIFT))
            .flex()
            .justify_center()
            .child(floating(div()).flex().items_center().gap(px(GAP)).children(parts))
            // Out of the flow: the stage above keeps its height, and the frame its place, when an element is picked.
            .children(
                self.edit_bar_view(cx)
                    .map(|bar| div().absolute().bottom_full().left_0().right_0().px(px(SIDE)).pb(px(STACK)).flex().justify_center().child(bar)),
            )
    }

    fn pill_part(&self, part: PillPart, pill: Pill, cx: &mut Context<Self>) -> AnyElement {
        let width = pill.part_width(part);
        let step = |id, glyph, name, keys, up| {
            pick(id, glyph, width, false, keyed(name, keys))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.zoom(Some(up), cx)))
                .into_any_element()
        };
        match part {
            PillPart::Tool(tool) => {
                let (id, glyph, name, key) = match tool {
                    Tool::Select => ("design-select", "pointer", "Select", "V"),
                    Tool::Hand => ("design-hand", "hand", "Hand", "H"),
                };
                pick(id, glyph, width, self.mode() == Mode::Select && self.tool() == tool, keyed(name, key))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_tool(tool, cx)))
                    .into_any_element()
            }
            PillPart::Preview => pick("design-preview", "play", width, self.mode() == Mode::Preview, keyed("Preview", "P"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_mode(Mode::Preview, cx)))
                .into_any_element(),
            PillPart::Device(device) => {
                let (id, glyph) = match device {
                    Device::Desktop => ("design-desktop", "monitor"),
                    Device::Tablet => ("design-tablet", "tablet"),
                    Device::Phone => ("design-phone", "smartphone"),
                };
                pick(id, glyph, width, self.device() == device, format!("{}  {} px", device.label(), device.viewport().width))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_device(device, cx)))
                    .into_any_element()
            }
            PillPart::Rule => rule(pill.rule_margin).into_any_element(),
            PillPart::ZoomOut => step("design-zoom-out", "minus", "Zoom out", "⌘-", false),
            PillPart::Percent => self.zoom_control(width, cx).into_any_element(),
            PillPart::ZoomIn => step("design-zoom-in", "plus", "Zoom in", "⌘=", true),
        }
    }

    fn zoom_control(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let open = self.zoom_menu;
        let trigger = ui::glyph_frame("design-zoom", width, BUTTON_H, 8.)
            .text_size(px(12.))
            .text_color(if open { TEXT } else { TEXT_2 })
            .when(open, |d| d.bg(FILL_3))
            .when(!open, |d| d.tooltip(tip("Zoom")))
            .on_hover(cx.listener(|this, near: &bool, _, cx| this.near_zoom(*near, cx)))
            .child(self.percent().map_or("Fit".to_string(), |p| format!("{p}%")));
        let trigger = ui::popover_trigger(trigger, open, cx.listener(|this, _: &MouseDownEvent, _, cx| this.open_zoom_menu(cx)));
        div().relative().flex_none().child(trigger).children(open.then(|| {
            div()
                .absolute()
                .top(px(-PAD - 6.))
                .right_0()
                .child(deferred(anchored().anchor(Anchor::BottomRight).snap_to_window_with_margin(px(8.)).child(self.zoom_menu_rows(cx))).with_priority(1))
        }))
    }

    fn zoom_menu_rows(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let (fit, percent) = (self.is_fit(), self.percent());
        let rows = ZOOMS.into_iter().enumerate().map(|(i, ZoomChoice { percent: to, label, keys })| {
            ui::menu_pick(("design-zoom-to", i), icon("check", 13., TEXT_2).when(!chosen(to, fit, percent), |c| c.opacity(0.)), label, false)
                .children(keys.map(|k| ui::kbd(&ui::os_keys(k))))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.close_zoom_menu(cx);
                    match to {
                        Some(percent) => this.zoom_to(percent, cx),
                        None => this.zoom(None, cx),
                    }
                }))
        });
        ui::pop(div().id("design-zoom-menu"))
            .occlude()
            .w(px(168.))
            .p(px(5.))
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_zoom_menu(cx)))
            .children(rows)
    }

    pub(super) fn status(&self, cx: &mut Context<Self>) -> Div {
        let shows = match (self.viewing_source, self.mode()) {
            (true, _) if !web::design::SUPPORTED => Shows::OnlySource,
            (true, _) => Shows::Source { shortened: self.source_shortened },
            (false, Mode::Preview) => Shows::Preview,
            (false, Mode::Select) => Shows::Page { rev: self.rev(), picks: self.tool() == Tool::Select },
        };
        let (rest, hint) = quiet(shows);
        let news = News {
            trouble: trouble(self.phase(), self.editing.unread()),
            editing: self.selected.as_ref().filter(|_| !self.viewing_source).map(|s| format!("Editing {}", edit::kind(&s.pick.tag).to_lowercase())),
            agent: self.follow_line(),
            notice: self.notice.clone(),
            waiting: self.pick_wait,
        };
        let says = footer(news, rest, hint, self.width());
        let line = |id: &'static str, text: String| div().id(id).min_w_0().truncate().child(text.clone()).tooltip(tip(text));
        let row = div()
            .relative()
            .h(px(34.))
            .flex_none()
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .border_t_1()
            .border_color(SEPARATOR)
            .text_size(px(12.))
            .child(self.ruler());
        let right = says.right.map(|r| line("design-hint", r).text_size(px(11.5)).text_color(TEXT_3));
        match says.left {
            Left::Trouble(text) => {
                let rows = rescue_rows(self.width(), text.chars().count(), &self.rescues());
                let stacked = rows.len() > 1;
                let rows: Vec<_> = rows
                    .into_iter()
                    .map(|parts| {
                        let parts: Vec<_> = parts.into_iter().map(|part| self.rescue(part, &text, stacked, cx)).collect();
                        div().w_full().min_h(px(22.)).flex().items_center().gap(px(GAP)).children(parts)
                    })
                    .collect();
                row.bg(FAILED_BG).text_color(FAILED_TEXT).when(stacked, |d| d.h_auto().flex_col().gap(px(2.)).py(px(6.))).children(rows)
            }
            Left::Agent(text) => {
                let (id, glyph, label) =
                    if self.follow.paused() { ("design-resume", "play", "Resume following") } else { ("design-pause", "pause", "Pause following") };
                let toggle = ui::glyph_frame(id, 22., 22., 6.)
                    .child(icon(glyph, 14., TEXT_2))
                    .tooltip(tip(label))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_follow(cx)));
                let mark = if self.follow_provider.is_empty() {
                    icon("agent", 14., TEXT_2).into_any_element()
                } else {
                    provider_icon(&self.follow_provider, 14., TEXT_2)
                };
                row.text_color(TEXT_2).child(mark).child(line("design-agent", text)).child(toggle).child(div().flex_1()).children(right)
            }
            Left::Editing(text) => row.text_color(TEXT_2).child(line("design-editing", text)).child(div().flex_1()).children(right),
            Left::Quiet(text) => row.text_color(TEXT_3).child(line("design-status", text)).child(div().flex_1()).children(right),
        }
    }

    fn rescues(&self) -> Vec<RescuePart> {
        let kept = self.draft().is_some();
        let retry = kept && !self.reads.waiting() && matches!(self.phase(), Phase::Failed(_) | Phase::Disconnected);
        let discard = self.editing.can_discard() || self.editing.discarding();
        [(retry, RescuePart::Retry), (discard, RescuePart::Discard), (kept, RescuePart::Export)].into_iter().filter(|(on, _)| *on).map(|(_, p)| p).collect()
    }

    fn rescue(&self, part: RescuePart, message: &str, stacked: bool, cx: &mut Context<Self>) -> AnyElement {
        let button = |id: &'static str, label: &'static str, says: &'static str| {
            ui::text_control(id, 22., 0.)
                .w(px(part.width(0)))
                .justify_center()
                .rounded(px(6.))
                .hover(|s| s.bg(FILL_3))
                .active(|s| s.bg(FILL_4))
                .font_weight(FontWeight::MEDIUM)
                .text_color(TEXT)
                .tooltip(tip(says))
                .child(label)
        };
        match part {
            RescuePart::Message => {
                let line = div().id("design-trouble").min_w_0().child(message.to_string()).tooltip(tip(message.to_string()));
                let line = if stacked { line.line_clamp(2) } else { line.truncate() };
                div().flex_1().min_w_0().flex().items_center().gap(px(8.)).child(icon("warning", 14., FAILED_TEXT)).child(line).into_any_element()
            }
            RescuePart::Retry => {
                button("design-retry", "Retry", "Save your edit again").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retry(cx))).into_any_element()
            }
            RescuePart::Discard if self.editing.discarding() => {
                button("design-discarding", "Discarding…", "Your edit goes once the saved design is here").opacity(0.5).into_any_element()
            }
            RescuePart::Discard if self.draft().is_none() && !self.typing(cx) => button("design-reload", "Reload", "Load the saved design")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.discard_draft(cx)))
                .into_any_element(),
            RescuePart::Discard => button("design-discard-draft", "Discard draft", "Drop your edit and load the saved design")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.discard_draft(cx)))
                .into_any_element(),
            RescuePart::Export => button("design-export-draft", "Export draft", "Write your unsaved version to a file")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export(true, cx)))
                .into_any_element(),
        }
    }

    fn edit_bar_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let selected = self.selected.as_ref()?;
        let bar = floating(div())
            .occlude()
            .max_w(px(EditBar::MAX_W))
            .flex_1()
            .min_w_0()
            .h(px(self.bar_room() - STACK))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.leave_pick(window, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let row = || div().w_full().h(px(BUTTON_H)).flex().items_center().gap(px(GAP));
        if let Some(why) = self.refused() {
            let says = format!("{} It is in the chat for the agent to change.", why.reason());
            let line = div().id("design-refused").flex_1().min_w_0().text_size(px(12.)).text_color(TEXT_2);
            let line = line.child(div().truncate().child(says.clone())).tooltip(tip(says));
            return Some(bar.child(row().child(self.edit_part(EditPart::Dismiss, false, selected, cx)).child(rule(4.)).child(line)));
        }
        let EditBar { kind, rows } = EditBar::new(self.width(), selected.text.is_some());
        let rows: Vec<_> =
            rows.into_iter().map(|parts| row().children(parts.into_iter().map(|part| self.edit_part(part, kind, selected, cx)).collect::<Vec<_>>())).collect();
        Some(bar.children(rows))
    }

    fn edit_part(&self, part: EditPart, kind: bool, selected: &Selected, cx: &mut Context<Self>) -> AnyElement {
        let width = part.width(kind);
        match part {
            EditPart::Dismiss => ui::control(div().id("design-pick-dismiss"))
                .h(px(SMALL_H))
                .ml(px(2.))
                .max_w(px(width - 2.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .rounded(px(7.))
                .cursor_pointer()
                .bg(Hsla::from(INDIGO).opacity(0.14))
                .hover(|s| s.bg(Hsla::from(INDIGO).opacity(0.24)))
                .text_size(px(12.))
                .text_color(COMMAND)
                .when(kind, |d| d.child(div().min_w_0().truncate().child(edit::kind(&selected.pick.tag))))
                .child(icon("x", 11., COMMAND))
                .tooltip(tip(format!("Drop <{}> {}  Esc", selected.pick.tag, selected.pick.label)))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.leave_pick(window, cx)))
                .into_any_element(),
            EditPart::Rule => rule(4.).into_any_element(),
            EditPart::Action(action, label) => self.edit_action(action, label, width, cx),
            EditPart::Field => self.edit_field(selected.pick.font_px, cx).into_any_element(),
            EditPart::Apply => self.apply_button(selected.text.as_deref(), width, cx),
        }
    }

    /// The field that held the keys goes with the bar.
    fn leave_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_pick(cx);
        window.focus(&self.focus, cx);
    }

    fn edit_action(&self, action: Action, label: &'static str, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let on = action == self.action;
        let (i, name) = Action::ALL.into_iter().enumerate().find(|(_, (a, _))| *a == action).map_or((0, label), |(i, (_, name))| (i, name));
        ui::control(div().id(("design-action", i)))
            .h(px(BUTTON_H))
            .w(px(width))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if on { TEXT } else { TEXT_2 })
            .when(on, |d| d.bg(chosen_fill()))
            .when(!on, |d| d.hover(|s| s.bg(FILL_2)))
            .when(name != label, |d| d.tooltip(tip(name)))
            .child(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                // `choose` sets the field, which needs the pane drawn with it.
                this.pending_action = Some(action);
                cx.notify();
            }))
            .into_any_element()
    }

    fn edit_field(&self, font_px: f32, cx: &App) -> Div {
        let swatch = (self.action == Action::Color).then(|| {
            let ring = div().size(px(14.)).flex_none().rounded(px(4.)).border_1().border_color(SEPARATOR_STRONG);
            match edit::hex(&self.value.read(cx).value()) {
                Some(color) => ring.bg(rgba(color)),
                None => ring,
            }
        });
        match edit::step(self.action, font_px) {
            Some(step) => div().px(px(6.)).text_color(TEXT_2).child(div().truncate().child(step)),
            None => div().px(px(9.)).rounded(px(8.)).bg(FILL_2).children(swatch).child(Input::new(&self.value).appearance(false).p_0().text_size(px(12.5))),
        }
        .flex_1()
        .min_w_0()
        .h(px(SMALL_H))
        .mx(px(4.))
        .flex()
        .items_center()
        .gap(px(7.))
        .text_size(px(12.5))
    }

    fn apply_button(&self, text: Option<&str>, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let ready = self.can_edit() && self.working == 0 && edit::changes(self.action, &self.value.read(cx).value(), text);
        let saving = self.working > 0 || matches!(self.phase(), Phase::Saving);
        ui::control(div().id("design-apply"))
            .h(px(SMALL_H))
            .mr(px(2.))
            .w(px(width - 2.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .bg(if ready { PRIMARY } else { FILL_2 })
            .text_color(if ready { ON_PRIMARY } else { TEXT_4 })
            .when(ready, |d| {
                d.cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .tooltip(tip(keyed("Apply", "↵")))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.apply(window, cx)))
            })
            .child(if saving { "Saving…" } else { "Apply" })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, EditBar, EditPart, FRAME, Footer, Left, News, Pill, SIDE, Shows, ZOOMS, chosen, footer, quiet, rescue_rows, row_width};

    #[test]
    fn the_pill_fits_every_pane_a_split_can_make() {
        for width in workspace::tree::MIN_W as u32..=1400 {
            let pill = Pill::new(width as f32);
            let drawn = row_width(pill.parts().map(|p| pill.part_width(p))) + FRAME;
            assert!(drawn <= width as f32, "{width}: {pill:?} is {drawn}");
        }
    }

    #[test]
    fn the_edit_bar_fits_every_pane_with_its_field_and_apply_in_it() {
        for width in workspace::tree::MIN_W as u32..=1400 {
            for has_text in [true, false] {
                let bar = EditBar::new(width as f32, has_text);
                let parts = bar.rows.concat();
                assert!(parts.contains(&EditPart::Field) && parts.contains(&EditPart::Apply));
                assert_eq!(parts.iter().filter(|p| matches!(p, EditPart::Action(..))).count(), if has_text { 4 } else { 3 });
                for row in &bar.rows {
                    let drawn = row_width(row.iter().map(|p| p.width(bar.kind))) + FRAME + 2. * SIDE;
                    assert!(drawn <= width as f32, "{width}: {row:?} is {drawn}");
                }
            }
        }
    }

    #[test]
    fn the_edit_bar_shortens_its_words_before_it_takes_a_second_row() {
        let shape = |width| {
            let bar = EditBar::new(width, true);
            (bar.rows.len(), bar.rows[0].contains(&EditPart::Action(Action::Larger, "Larger")))
        };
        assert_eq!([shape(900.), shape(500.), shape(300.)], [(1, true), (1, false), (2, false)]);
        assert_eq!(EditBar::new(300., true).rows[1], [EditPart::Field, EditPart::Apply]);
    }

    #[test]
    fn a_save_in_trouble_keeps_its_message_and_every_way_out_in_any_pane() {
        use super::RescuePart::*;
        for width in workspace::tree::MIN_W as u32..=1400 {
            for (letters, actions) in [(27, &[Retry, Export][..]), (42, &[Discard, Export]), (200, &[Retry, Discard, Export])] {
                let rows = rescue_rows(width as f32, letters, actions);
                assert_eq!(rows.concat(), [&[Message], actions].concat());
                for row in rows.iter().filter(|r| rows.len() == 1 || r[..] != [Message]) {
                    let drawn = row_width(row.iter().map(|p| p.width(letters))) + 2. * SIDE;
                    assert!(drawn <= width as f32, "{width}: {row:?} is {drawn}");
                }
            }
        }
        assert_eq!((rescue_rows(410., 27, &[Retry, Export]).len(), rescue_rows(255., 27, &[Retry, Export]).len()), (1, 2));
    }

    #[test]
    fn the_zoom_menu_checks_the_fit_or_the_percentage_never_both() {
        let checked = |fit, percent| ZOOMS.iter().filter(|z| chosen(z.percent, fit, percent)).map(|z| z.label).collect::<Vec<_>>();
        assert_eq!(checked(true, Some(100)), ["Fit"]);
        assert_eq!(checked(false, Some(100)), ["100%"]);
        assert!(checked(false, Some(63)).is_empty());
    }

    #[test]
    fn the_footer_names_what_the_pane_shows_and_hints_at_what_it_takes() {
        assert_eq!(quiet(Shows::Preview), ("Preview".into(), Some("Follow links in the page")));
        assert_eq!(quiet(Shows::Page { rev: 3, picks: true }), ("Revision 3".into(), Some("Click an element to add it to chat")));
        assert_eq!(quiet(Shows::Page { rev: 3, picks: false }).1, None);
    }

    #[test]
    fn the_source_says_its_data_uris_are_shortened_only_when_they_are() {
        assert_eq!(quiet(Shows::Source { shortened: true }).1, Some("Read only · long data URIs are shortened"));
        assert_eq!(quiet(Shows::Source { shortened: false }).1, Some("Read only"));
        assert!(quiet(Shows::OnlySource).0.contains("can't draw designs"));
    }

    fn says(news: News, width: f32) -> Footer {
        footer(news, "Revision 1".into(), Some("Click"), width)
    }

    fn some(s: &str) -> Option<String> {
        Some(s.into())
    }

    #[test]
    fn an_unsaved_edit_is_said_over_everything_and_a_pick_over_the_agent() {
        let all = || News { trouble: some("Offline"), editing: some("Editing headline"), agent: some("Codex"), notice: some("Exported"), waiting: None };
        assert_eq!(says(all(), 900.), Footer { left: Left::Trouble("Offline".into()), right: None });
        assert_eq!(says(News { trouble: None, ..all() }, 900.), Footer { left: Left::Editing("Editing headline".into()), right: some("Exported") });
    }

    #[test]
    fn a_notice_shows_beside_a_working_agent_in_the_hints_place() {
        let notice = || News { notice: some("Exported"), ..News::default() };
        assert_eq!(says(News { agent: some("Codex"), ..notice() }, 900.), Footer { left: Left::Agent("Codex".into()), right: some("Exported") });
        assert_eq!(says(notice(), 900.), Footer { left: Left::Quiet("Exported".into()), right: None });
    }

    #[test]
    fn a_pick_on_its_way_to_the_chat_is_said_whatever_else_the_footer_says() {
        let waits = |news: News| says(News { waiting: Some("Adding to chat…"), ..news }, 240.);
        assert_eq!(waits(News { editing: some("Editing headline"), notice: some("Exported"), ..News::default() }).right, some("Adding to chat…"));
        assert_eq!(waits(News { agent: some("Codex"), ..News::default() }).right, some("Adding to chat…"));
        assert_eq!(waits(News::default()).left, Left::Quiet("Adding to chat…".into()));
        assert_eq!(waits(News { trouble: some("Couldn't save."), ..News::default() }).left, Left::Trouble("Couldn't save. Adding to chat…".into()));
        let offline = News { trouble: some("Offline. Your edit is kept."), waiting: Some("Offline. Added to chat later."), ..News::default() };
        assert_eq!(says(offline, 240.).left, Left::Trouble("Offline. Your edit is kept. Added to chat later.".into()));
    }

    #[test]
    fn a_narrow_pane_drops_the_hint_and_keeps_what_the_agent_does_and_what_went_wrong() {
        let agent = || News { agent: some("Codex"), ..News::default() };
        for news in [News::default, agent] {
            assert_eq!((says(news(), 511.).right, says(news(), 510.).right), (some("Click"), None));
        }
        assert_eq!(says(agent(), 240.).left, Left::Agent("Codex".into()));
        assert_eq!(says(News { notice: some("Exported"), ..agent() }, 240.).right, some("Exported"));
        assert_eq!(says(News { trouble: some("Offline"), ..agent() }, 240.).left, Left::Trouble("Offline".into()));
    }
}
