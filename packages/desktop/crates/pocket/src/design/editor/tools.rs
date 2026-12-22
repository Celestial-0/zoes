use super::Editor;
use super::header::tip;
use crate::design::edit::{self, Action};
use agents::design::editing::Phase;
use gpui_kit::component::input::{Escape, Input};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use web::design::{Device, Mode, Tool};

/// The gap under the floating bars.
const LIFT: f32 = 18.;
const RADIUS: f32 = 13.;
const PAD: f32 = 5.;
const GAP: f32 = 2.;
const BUTTON_H: f32 = 32.;

/// The pill's sizes in a pane of some width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pill {
    button: f32,
    percent: f32,
    /// The space each side of a separator.
    rule: f32,
    /// Whether − and + show; the percentage's menu zooms without them.
    steps: bool,
}

impl Pill {
    fn new(width: f32) -> Self {
        match width {
            w if w > 410. => Self { button: 32., percent: 45., rule: 5., steps: true },
            w if w > 340. => Self { button: 27., percent: 45., rule: 5., steps: true },
            w if w > 290. => Self { button: 25., percent: 38., rule: 1., steps: true },
            _ => Self { button: 25., percent: 38., rule: 1., steps: false },
        }
    }

    #[cfg(test)]
    fn width(self) -> f32 {
        let buttons = if self.steps { 8. } else { 6. };
        let parts = buttons + 3.;
        buttons * self.button + self.percent + 2. * (1. + 2. * self.rule) + (parts - 1.) * GAP + 2. * PAD + 2.
    }
}

/// What the zoom menu offers: a percentage, or the fit when none, and its shortcut.
const ZOOMS: [(Option<u16>, &str, Option<&str>); 5] =
    [(None, "Fit", Some("⌘0")), (Some(50), "50%", None), (Some(100), "100%", Some("⇧0")), (Some(150), "150%", None), (Some(200), "200%", None)];

/// Whether the menu checks the entry for `entry`: the fit while it holds, else the percentage shown.
fn chosen(entry: Option<u16>, fit: bool, percent: Option<u16>) -> bool {
    match entry {
        None => fit,
        Some(_) => !fit && entry == percent,
    }
}

/// What the footer says, on its left and its right.
#[derive(Debug, PartialEq, Eq)]
struct Footer {
    left: Left,
    right: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum Left {
    /// The edit isn't saved: said over everything else.
    Trouble(String),
    /// What the user has picked: it comes before what the agent does.
    Editing(String),
    Agent(String),
    Quiet(String),
}

/// What the footer has to say, each if there is any.
#[derive(Default)]
struct News {
    trouble: Option<String>,
    editing: Option<String>,
    agent: Option<String>,
    notice: Option<String>,
}

fn footer(news: News, rest: String, hint: Option<&str>, width: f32) -> Footer {
    let News { trouble, editing, agent, notice } = news;
    if let Some(trouble) = trouble {
        return Footer { left: Left::Trouble(trouble), right: None };
    }
    if let Some(editing) = editing {
        return Footer { left: Left::Editing(editing), right: notice };
    }
    let hint = |from: f32| hint.filter(|_| width >= from).map(str::to_string);
    match (agent, notice) {
        (Some(agent), Some(notice)) => Footer { left: Left::Agent(agent), right: Some(notice) },
        (Some(agent), None) => Footer { left: Left::Agent(agent), right: hint(510.) },
        (None, Some(notice)) => Footer { left: Left::Quiet(notice), right: None },
        (None, None) => Footer { left: Left::Quiet(rest), right: hint(340.) },
    }
}

/// What the pane shows, for what its footer says when nothing else is up.
enum Shows {
    /// The source, in a build that can't draw the page.
    OnlySource,
    Source {
        shortened: bool,
    },
    Preview,
    Page {
        rev: i64,
        /// Whether a click picks an element.
        picks: bool,
    },
}

/// The footer's own line in a pane `width` wide, and a hint.
fn quiet(shows: Shows, width: f32) -> (String, Option<&'static str>) {
    match shows {
        Shows::OnlySource => ("This build can't draw designs, so you see the source. Export gives you the file.".into(), Some("Read only")),
        Shows::Source { shortened: true } => ("Source".into(), Some("Read only · long data URIs are shortened")),
        Shows::Source { shortened: false } => ("Source".into(), Some("Read only")),
        Shows::Preview => ("Preview".into(), (width > 510.).then_some("Follow links in the page")),
        Shows::Page { rev, picks } => (format!("Revision {rev}"), picks.then_some("Click an element to add it to chat")),
    }
}

fn trouble(phase: &Phase) -> Option<String> {
    match phase {
        Phase::Failed(why) => Some(format!("Couldn't save: {why}")),
        Phase::Conflict => Some("Changed somewhere else. Your edit is kept.".into()),
        Phase::Disconnected => Some("Offline. Your edit is kept.".into()),
        Phase::Saved | Phase::Saving => None,
    }
}

/// A bar floating over the stage.
fn floating(bar: Div) -> Div {
    bar.p(px(PAD)).rounded(px(RADIUS)).bg(POPOVER).border_1().border_color(SEPARATOR_STRONG).shadow(vec![ui::shadow(rgba(0x00000033), 4., 12.)])
}

/// Where a floating bar sits: centred over the stage's bottom edge.
fn berth() -> Div {
    div().flex_none().px(px(12.)).pb(px(LIFT)).flex().justify_center()
}

fn rule(space: f32) -> Div {
    div().w(px(1.)).h(px(15.)).mx(px(space)).flex_none().bg(SEPARATOR_STRONG)
}

/// The fill of the tool, device or action in use: the fill tokens all but vanish on a light bar.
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
    pub(super) fn tools(&self, cx: &mut Context<Self>) -> Div {
        if self.viewing_source || !self.surface_ready() {
            return div().flex_none();
        }
        // In the pill's place and at its height, so the frame stays where the user picked.
        if let Some(bar) = self.edit_bar_view(cx) {
            return bar;
        }
        let pill = Pill::new(self.width());
        let (mode, tool) = (self.mode(), self.tool());
        let tools =
            [("design-select", "pointer", "Select", "V", Tool::Select), ("design-hand", "hand", "Hand", "H", Tool::Hand)].map(|(id, glyph, name, key, t)| {
                pick(id, glyph, pill.button, mode == Mode::Select && tool == t, keyed(name, key))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_tool(t, cx)))
            });
        let preview = pick("design-preview", "play", pill.button, mode == Mode::Preview, keyed("Preview", "P"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_mode(Mode::Preview, cx)));
        let devices = [
            ("design-desktop", "monitor", "Desktop", Device::Desktop),
            ("design-tablet", "tablet", "Tablet", Device::Tablet),
            ("design-phone", "smartphone", "Phone", Device::Phone),
        ]
        .map(|(id, glyph, name, device)| {
            pick(id, glyph, pill.button, self.device() == device, format!("{name}  {} px", device.viewport().width))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_device(device, cx)))
        });
        let step = |id: &'static str, glyph: &'static str, name: &str, keys: &str, up: bool| {
            pill.steps.then(|| {
                pick(id, glyph, pill.button, false, keyed(name, keys)).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.zoom(Some(up), cx)))
            })
        };
        let (minus, plus) = (step("design-zoom-out", "minus", "Zoom out", "⌘-", false), step("design-zoom-in", "plus", "Zoom in", "⌘=", true));
        let bar = floating(div())
            .flex()
            .items_center()
            .gap(px(GAP))
            .children(tools)
            .child(preview)
            .child(rule(pill.rule))
            .children(devices)
            .child(rule(pill.rule))
            .children(minus)
            .child(self.zoom_control(pill.percent, cx))
            .children(plus);
        berth().child(bar)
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
        let rows = ZOOMS.into_iter().enumerate().map(|(i, (to, label, keys))| {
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
        let (rest, hint) = quiet(shows, self.width());
        let news = News {
            trouble: trouble(self.phase()),
            editing: self.selected.as_ref().filter(|_| !self.viewing_source).map(|s| format!("Editing {}", edit::kind(&s.pick.tag).to_lowercase())),
            agent: self.follow_line(),
            notice: self.notice.clone(),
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
            Left::Trouble(text) => row
                .bg(FAILED_BG)
                .text_color(FAILED_TEXT)
                .child(icon("warning", 14., FAILED_TEXT))
                .child(line("design-trouble", text))
                .child(div().flex_1())
                .child(self.rescue(cx)),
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

    /// The ways out of a save that didn't land.
    fn rescue(&self, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, label: &'static str, says: &'static str| {
            ui::control(div().id(id))
                .px(px(8.))
                .h(px(22.))
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(FILL_3))
                .active(|s| s.bg(FILL_4))
                .font_weight(FontWeight::MEDIUM)
                .text_color(TEXT)
                .whitespace_nowrap()
                .tooltip(tip(says))
                .child(label)
        };
        let retry = matches!(self.phase(), Phase::Failed(_) | Phase::Disconnected) && self.reading.is_none() && self.draft().is_some();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .when(retry, |d| {
                d.child(button("design-retry", "Retry", "Save your edit again").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retry(cx))))
            })
            .child(button("design-reload", "Reload", "Drop your edit and load the saved design").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.discard_draft(cx);
                this.reload(cx);
            })))
            .child(
                button("design-export-draft", "Export draft", "Write your unsaved version to a file")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export(true, cx))),
            )
    }

    fn edit_bar_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let selected = self.selected.as_ref()?;
        let (width, kind) = (self.width(), edit::kind(&selected.pick.tag));
        let chip = ui::control(div().id("design-pick-dismiss"))
            .h(px(BUTTON_H - 4.))
            .ml(px(2.))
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
            .whitespace_nowrap()
            .when(width > 440., |d| d.child(kind))
            .child(icon("x", 11., COMMAND))
            .tooltip(tip(format!("Drop <{}> {}  Esc", selected.pick.tag, selected.pick.label)))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.leave_pick(window, cx)));
        let bar = floating(div())
            .w_full()
            .max_w(px(560.))
            .flex()
            .items_center()
            .gap(px(GAP))
            .on_action(cx.listener(|this, _: &Escape, window, cx| this.leave_pick(window, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(chip)
            .child(rule(4.));
        let refused = selected.refusal.as_ref().filter(|_| selected.text.is_none() && (selected.pick.font_px <= 0. || !self.can_edit()));
        Some(berth().child(match refused {
            Some(why) => {
                let says = format!("{} It is in the chat for the agent to change.", why.reason());
                let line = div().id("design-refused").flex_1().min_w_0().h(px(BUTTON_H)).flex().items_center().text_size(px(12.)).text_color(TEXT_2);
                bar.child(line.child(div().truncate().child(says.clone())).tooltip(tip(says)))
            }
            None => bar.children(self.edit_fields(selected.text.as_deref(), selected.pick.font_px, width, cx)),
        }))
    }

    /// Drops the selection and hands the keys back to the pane, as the field that held them goes with the bar.
    fn leave_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_pick(cx);
        window.focus(&self.focus, cx);
    }

    fn edit_fields(&self, text: Option<&str>, font_px: f32, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let actions = Action::ALL.into_iter().filter(|(a, _)| *a != Action::Text || text.is_some()).enumerate().map(|(i, (action, label))| {
            let on = action == self.action;
            let short = match action {
                Action::Larger if width <= 560. => "A+",
                Action::Smaller if width <= 560. => "A−",
                _ => label,
            };
            ui::control(div().id(("design-action", i)))
                .h(px(BUTTON_H))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { TEXT } else { TEXT_2 })
                .when(on, |d| d.bg(chosen_fill()))
                .when(!on, |d| d.hover(|s| s.bg(FILL_2)))
                .when(short != label, |d| d.tooltip(tip(label)))
                .child(short)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    // `choose` sets the field, which needs the pane drawn with it.
                    this.pending_action = Some(action);
                    cx.notify();
                }))
                .into_any_element()
        });
        let mut fields: Vec<AnyElement> = actions.collect();
        let typed = self.value.read(cx).value().to_string();
        let ready = self.can_edit() && self.working == 0 && edit::changes(self.action, &typed, text);
        let swatch = (self.action == Action::Color).then(|| {
            let ring = div().size(px(14.)).flex_none().rounded(px(4.)).border_1().border_color(SEPARATOR_STRONG);
            match edit::hex(&typed) {
                Some(color) => ring.bg(rgba(color)),
                None => ring,
            }
        });
        let value = match edit::step(self.action, font_px) {
            Some(step) => div().px(px(6.)).text_color(TEXT_2).child(div().truncate().child(step)),
            None => div().px(px(9.)).rounded(px(8.)).bg(FILL_2).children(swatch).child(Input::new(&self.value).appearance(false).p_0().text_size(px(12.5))),
        };
        let saving = self.working > 0 || matches!(self.phase(), Phase::Saving);
        let apply = ui::control(div().id("design-apply"))
            .h(px(BUTTON_H - 4.))
            .mr(px(2.))
            .px(px(12.))
            .flex()
            .flex_none()
            .items_center()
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
            .child(if saving { "Saving…" } else { "Apply" });
        let value = value.flex_1().min_w_0().h(px(BUTTON_H - 4.)).mx(px(4.)).flex().items_center().gap(px(7.)).text_size(px(12.5));
        fields.extend([value.into_any_element(), apply.into_any_element()]);
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::{Footer, Left, News, Pill, Shows, ZOOMS, chosen, footer, quiet};

    #[test]
    fn the_pill_fits_every_pane_a_split_can_make() {
        for width in workspace::tree::MIN_W as u32..=1400 {
            let pill = Pill::new(width as f32);
            assert!(pill.width() <= width as f32, "{width}: {pill:?} is {}", pill.width());
        }
    }

    #[test]
    fn the_zoom_menu_checks_the_fit_or_the_percentage_never_both() {
        let checked = |fit, percent| ZOOMS.iter().filter(|(to, ..)| chosen(*to, fit, percent)).map(|(_, l, _)| *l).collect::<Vec<_>>();
        assert_eq!(checked(true, Some(100)), ["Fit"]);
        assert_eq!(checked(false, Some(100)), ["100%"]);
        assert!(checked(false, Some(63)).is_empty());
    }

    #[test]
    fn the_footer_names_what_the_pane_shows_and_hints_at_what_it_takes() {
        assert_eq!(quiet(Shows::Preview, 700.), ("Preview".into(), Some("Follow links in the page")));
        assert_eq!(quiet(Shows::Preview, 500.).1, None);
        assert_eq!(quiet(Shows::Page { rev: 3, picks: true }, 500.), ("Revision 3".into(), Some("Click an element to add it to chat")));
        assert_eq!(quiet(Shows::Page { rev: 3, picks: false }, 700.).1, None);
    }

    #[test]
    fn the_source_says_its_data_uris_are_shortened_only_when_they_are() {
        assert_eq!(quiet(Shows::Source { shortened: true }, 700.).1, Some("Read only · long data URIs are shortened"));
        assert_eq!(quiet(Shows::Source { shortened: false }, 700.).1, Some("Read only"));
        assert!(quiet(Shows::OnlySource, 700.).0.contains("can't draw designs"));
    }

    fn says(news: News, width: f32) -> Footer {
        footer(news, "Revision 1".into(), Some("Click"), width)
    }

    fn some(s: &str) -> Option<String> {
        Some(s.into())
    }

    #[test]
    fn an_unsaved_edit_is_said_over_everything_and_a_pick_over_the_agent() {
        let all = || News { trouble: some("Offline"), editing: some("Editing headline"), agent: some("Codex"), notice: some("Exported") };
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
    fn the_hint_gives_way_to_the_agent_before_it_gives_way_to_a_narrow_pane() {
        let agent = || News { agent: some("Codex"), ..News::default() };
        assert_eq!((says(agent(), 465.).right, says(agent(), 900.).right), (None, some("Click")));
        assert_eq!((says(News::default(), 465.).right, says(News::default(), 300.).right), (some("Click"), None));
    }
}
