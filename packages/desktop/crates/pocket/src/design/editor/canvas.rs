//! Moving around the canvas: which pointer the page has, how far it is zoomed and where it is panned to. The page is
//! native and is moved by [`Editor::place`] as the stage paints, so any number of events make one move a frame.

use super::Editor;
use crate::actions::{ResetZoom, ZoomIn, ZoomOut};
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use web::design::{Device, Gesture, Layout, Mode, Placement, Shortcut, Stage, Tool, Zoom};

/// How long a button's or a key's zoom takes to get there.
const GLIDE: Duration = Duration::from_millis(150);
/// A wheel or pinch that says nothing for this long is over, and the page is laid out at the size it left.
const SETTLE: Duration = Duration::from_millis(140);

/// The part of the pane frames are fitted to, in the window's own pixels, as native views are placed.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Area {
    pub(super) origin: (f32, f32),
    pub(super) size: (f32, f32),
}

/// The way to where the stage already is, from where it showed when the zoom was asked for.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Glide {
    from: Placement,
    since: Instant,
}

#[derive(Default)]
pub(super) struct Canvas {
    tool: Tool,
    stage: Stage,
    area: Cell<Option<Area>>,
    /// Space is down.
    held: bool,
    /// Where the hand last was, in the window's own pixels.
    drag: Option<(f32, f32)>,
    glide: Option<Glide>,
    /// When a wheel or pinch last spoke, until a button or key zooms.
    pinched: Option<Instant>,
    settle: Option<Task<()>>,
    /// The page has a selection box on it.
    marked: Cell<bool>,
    pub(super) dots: Rc<ui::DotGrid>,
}

impl Canvas {
    fn size(&self) -> (f32, f32) {
        self.area.get().map_or((f32::INFINITY, f32::INFINITY), |a| a.size)
    }

    /// Takes the area as laid out; whether it changed.
    pub(super) fn measured(&self, area: Area) -> bool {
        self.area.replace(Some(area)) != Some(area)
    }

    /// Where the frame is drawn at `now`, and whether it is at rest there.
    pub(super) fn shown(&self, now: Instant) -> Option<(Layout, bool)> {
        let area = self.area.get()?;
        let rest = Layout::new(&self.stage, area.size);
        Some(match self.glide.filter(|g| now.duration_since(g.since) < GLIDE) {
            Some(g) => {
                let t = now.duration_since(g.since).as_secs_f32() / GLIDE.as_secs_f32();
                let eased = 1. - (1. - t).powi(3);
                (rest.midway(g.from.toward(&rest.placement, eased), area.size), false)
            }
            None => (rest, self.unsettled(now).is_none()),
        })
    }

    /// How long a wheel or pinch still has to say more, if one is going on.
    fn unsettled(&self, now: Instant) -> Option<Duration> {
        SETTLE.checked_sub(now.duration_since(self.pinched?)).filter(|left| !left.is_zero())
    }

    /// Whether a glide is still under way at `now`; a finished one is forgotten.
    pub(super) fn gliding(&mut self, now: Instant) -> bool {
        self.glide = self.glide.filter(|g| now.duration_since(g.since) < GLIDE);
        self.glide.is_some()
    }

    /// Changes the stage, gliding there from what shows at `now` unless `still`.
    fn go(&mut self, now: Instant, still: bool, change: impl FnOnce(&mut Stage, (f32, f32))) {
        let from = self.shown(now).map(|(layout, _)| layout.placement);
        let size = self.size();
        change(&mut self.stage, size);
        self.pinched = None;
        self.glide = from.filter(|_| !still).map(|from| Glide { from, since: now });
    }

    fn pan(&mut self, by: (f32, f32)) {
        self.glide = None;
        self.stage.pan_by(self.size(), by);
    }

    fn pinch(&mut self, now: Instant, at: (f32, f32), by: f32) {
        self.glide = None;
        self.pinched = Some(now);
        let percent = self.stage.percent(self.size()) * by;
        self.stage.zoom_about(self.size(), at, percent);
    }

    /// Whether a press moves the canvas: in Preview it is the page's.
    pub(super) fn grips(&self, mode: Mode) -> bool {
        mode == Mode::Select && (self.held || self.tool == Tool::Hand)
    }

    /// Drops the hand Space holds: a new page never hears that key come up.
    pub(super) fn let_go(&mut self) {
        self.held = false;
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    fn drag_to(&mut self, at: (f32, f32)) -> bool {
        let Some(last) = self.drag else { return false };
        self.drag = Some(at);
        self.pan((at.0 - last.0, at.1 - last.1));
        true
    }
}

/// How much a wheel's turn of `dy` pixels scales the page by: turning up brings it nearer.
fn wheel_zoom(dy: f32) -> f32 {
    (dy * 0.01).exp().clamp(0.25, 4.)
}

/// What a key pressed on the stage without ⌘ asks for: nothing in Preview, where it is the page's.
fn shortcut(key: &str, modifiers: &Modifiers, mode: Mode) -> Option<Shortcut> {
    if mode == Mode::Preview || modifiers.modified() {
        return None;
    }
    match key {
        "v" => Some(Shortcut::Select),
        "h" => Some(Shortcut::Hand),
        "p" => Some(Shortcut::Preview),
        // macOS names Shift+0 and Shift+1 by what they type, and leaves Shift out.
        ")" => Some(Shortcut::Actual),
        "!" => Some(Shortcut::Fit),
        _ => None,
    }
}

fn own_pixels(at: Point<Pixels>, window: &Window) -> (f32, f32) {
    (f32::from(at.x) * window.zoom(), f32::from(at.y) * window.zoom())
}

impl Editor {
    pub(super) fn tool(&self) -> Tool {
        self.canvas.tool
    }

    /// Takes up `tool`, leaving Preview for it: only the Select mode has tools.
    pub(super) fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.canvas.tool = tool;
        self.set_mode(Mode::Select, cx);
        cx.notify();
    }

    pub(super) fn percent(&self) -> Option<u16> {
        self.canvas.area.get().map(|a| self.canvas.stage.percent(a.size).round() as u16)
    }

    pub(super) fn is_fit(&self) -> bool {
        self.canvas.stage.zoom == Zoom::Fit
    }

    pub(super) fn zoom(&mut self, step: Option<bool>, cx: &mut Context<Self>) {
        self.canvas.go(Instant::now(), cx.reduce_motion(), |stage, area| match step {
            Some(up) => stage.step(area, up),
            None => stage.reset(),
        });
        self.outdate_shot();
        cx.notify();
    }

    pub(super) fn zoom_to(&mut self, percent: u16, cx: &mut Context<Self>) {
        self.canvas.go(Instant::now(), cx.reduce_motion(), |stage, area| stage.zoom_to(area, percent.into()));
        self.outdate_shot();
        cx.notify();
    }

    /// Drops the picture taken ahead of the zoom menu, whose overlays are drawn for the size the page had.
    fn outdate_shot(&mut self) {
        if !self.capturing && !self.zoom_menu {
            self.shot = None;
        }
    }

    pub(super) fn fit_device(&mut self, device: Device) {
        self.canvas.go(Instant::now(), true, |stage, _| stage.set_device(device));
    }

    /// What the page has to be told that it can't know: whose a drag is, and that nothing is picked any more.
    pub(super) fn sync_page(&self) {
        let Some(surface) = &self.surface else { return };
        surface.grip(self.canvas.grips(self.mode()));
        if self.selected.is_none() && self.working == 0 && self.canvas.marked.replace(false) {
            surface.deselect();
        }
    }

    /// The page drew its selection box, on what it reported picked or on what was refused.
    pub(super) fn page_marked(&self) {
        self.canvas.marked.set(true);
    }

    /// The user moved the canvas, or asked for a tool, from over the page.
    pub(super) fn on_gesture(&mut self, gesture: Gesture, window: &mut Window, cx: &mut Context<Self>) {
        match gesture {
            Gesture::Zoom { at, by } => {
                if let Some(at) = self.surface.as_ref().and_then(|s| s.to_pane(at)) {
                    self.pinch(at, by, cx);
                }
            }
            Gesture::Pan { by } => self.canvas.pan(by),
            Gesture::Hold(down) => self.canvas.held = down,
            // The page took the press, so GPUI doesn't know: its shortcuts are for the pane that was pressed.
            Gesture::Press if !self.focus.is_focused(window) => window.focus(&self.focus, cx),
            Gesture::Press => {}
            Gesture::Key(key) => self.take_shortcut(key, cx),
        }
    }

    fn take_shortcut(&mut self, key: Shortcut, cx: &mut Context<Self>) {
        match key {
            Shortcut::Select => self.set_tool(Tool::Select, cx),
            Shortcut::Hand => self.set_tool(Tool::Hand, cx),
            Shortcut::Preview => self.set_mode(Mode::Preview, cx),
            Shortcut::In => self.zoom(Some(true), cx),
            Shortcut::Out => self.zoom(Some(false), cx),
            Shortcut::Fit => self.zoom(None, cx),
            Shortcut::Actual => self.zoom_to(100, cx),
        }
        cx.notify();
    }

    fn pinch(&mut self, at: (f32, f32), by: f32, cx: &mut Context<Self>) {
        self.canvas.pinch(Instant::now(), at, by);
        self.outdate_shot();
        if self.canvas.settle.is_none() {
            self.canvas.settle = Some(cx.spawn(async move |this, cx| {
                while let Ok(Some(left)) = this.update(cx, |e, _| e.canvas.unsettled(Instant::now())) {
                    cx.background_executor().timer(left).await;
                }
                this.update(cx, |e, cx| {
                    e.canvas.settle = None;
                    cx.notify();
                })
                .ok();
            }));
        }
        cx.notify();
    }

    /// A key pressed on the stage while it has the keys; whether it was the canvas's.
    pub(super) fn canvas_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.viewing_source || !self.focus.is_focused(window) {
            return false;
        }
        if self.mode() == Mode::Select && e.keystroke.key == "space" && !e.keystroke.modifiers.modified() {
            self.canvas.held = true;
            cx.notify();
            return true;
        }
        let Some(key) = shortcut(&e.keystroke.key, &e.keystroke.modifiers, self.mode()) else { return false };
        self.take_shortcut(key, cx);
        true
    }

    /// `root` with the canvas's keys, which are the app's own zoom shortcuts while the pane is focused.
    pub(super) fn canvas_keys(&self, root: Div, cx: &mut Context<Self>) -> Div {
        if self.viewing_source {
            return root;
        }
        root.on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(Some(true), cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(Some(false), cx)))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| this.zoom(None, cx)))
            .on_key_up(cx.listener(|this, e: &KeyUpEvent, _, cx| {
                if e.keystroke.key == "space" && this.canvas.held {
                    this.canvas.held = false;
                    cx.notify();
                }
            }))
    }

    /// `margin`, the stage around the frame, with what a pointer over it does.
    pub(super) fn canvas_pointer(&self, margin: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let margin = margin
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    if this.canvas.grips(this.mode()) {
                        this.grab(e, window, cx);
                    }
                }),
            )
            .on_mouse_down(MouseButton::Middle, cx.listener(|this, e: &MouseDownEvent, window, cx| this.grab(e, window, cx)))
            .on_scroll(cx.listener(|this, e: &ScrollEvent, window, cx| {
                let by = e.delta.pixel_delta(px(20.));
                if e.modifiers.platform || e.modifiers.control {
                    this.pinch(this.in_area(e.position, window), wheel_zoom(by.y.into()), cx);
                } else {
                    this.canvas.pan(own_pixels(by, window));
                    cx.notify();
                }
                cx.stop_propagation();
            }))
            .on_pinch(cx.listener(|this, e: &PinchEvent, window, cx| {
                this.pinch(this.in_area(e.position, window), 1. + e.delta, cx);
                cx.stop_propagation();
            }));
        match (self.canvas.dragging(), self.canvas.grips(self.mode())) {
            (true, _) => margin.cursor(CursorStyle::ClosedHand),
            (_, true) => margin.cursor(CursorStyle::OpenHand),
            _ => margin,
        }
    }

    fn in_area(&self, at: Point<Pixels>, window: &Window) -> (f32, f32) {
        let (at, area) = (own_pixels(at, window), self.canvas.area.get().unwrap_or_default());
        (at.0 - area.origin.0, at.1 - area.origin.1)
    }

    fn grab(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.canvas.drag = Some(own_pixels(e.position, window));
        cx.notify();
    }

    /// Follows a drag wherever in the window it goes, until its button comes up.
    pub(super) fn follow_drag(this: &Entity<Self>, window: &mut Window) {
        let moving = this.downgrade();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                let at = own_pixels(e.position, window);
                moving.update(cx, |e, cx| e.canvas.drag_to(at).then(|| cx.notify())).ok();
            }
        });
        let dropped = this.downgrade();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                dropped
                    .update(cx, |e, cx| {
                        e.canvas.drag = None;
                        cx.notify();
                    })
                    .ok();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Area, Canvas, GLIDE, SETTLE, shortcut, wheel_zoom};
    use gpui_kit::Modifiers;
    use std::time::{Duration, Instant};
    use web::design::{Mode, Shortcut, Tool};

    const AREA: Area = Area { origin: (700., 90.), size: (725., 746.) };

    fn canvas() -> Canvas {
        let canvas = Canvas::default();
        canvas.measured(AREA);
        canvas
    }

    #[test]
    fn a_buttons_zoom_glides_from_what_shows_to_the_new_size_and_then_rests() {
        let (mut canvas, start) = (canvas(), Instant::now());
        let (fit, rested) = canvas.shown(start).unwrap();
        assert!(rested);
        canvas.go(start, false, |stage, area| stage.zoom_to(area, 100.));
        assert_eq!(canvas.shown(start).unwrap().0.placement, fit.placement);
        let (halfway, rested) = canvas.shown(start + GLIDE / 2).unwrap();
        assert!(!rested && fit.percent < halfway.percent && halfway.percent < 100, "{}", halfway.percent);
        assert!(canvas.gliding(start + GLIDE / 2) && !canvas.gliding(start + GLIDE));
        let (there, rested) = canvas.shown(start + GLIDE).unwrap();
        assert!(rested && there.percent == 100);
    }

    #[test]
    fn a_second_press_glides_on_from_where_the_first_had_got_to() {
        let (mut canvas, start) = (canvas(), Instant::now());
        canvas.go(start, false, |stage, area| stage.zoom_to(area, 100.));
        let mid = start + GLIDE / 2;
        let (seen, _) = canvas.shown(mid).unwrap();
        canvas.go(mid, false, |stage, area| stage.zoom_to(area, 200.));
        let from = canvas.shown(mid).unwrap().0.placement;
        assert!((from.scale - seen.placement.scale).abs() < 1e-3);
    }

    #[test]
    fn with_reduced_motion_a_zoom_is_there_at_once() {
        let (mut canvas, now) = (canvas(), Instant::now());
        canvas.go(now, true, |stage, area| stage.zoom_to(area, 100.));
        assert!(matches!(canvas.shown(now), Some((layout, true)) if layout.percent == 100));
    }

    #[test]
    fn a_pinch_settles_once_it_has_said_nothing_for_its_whole_window_and_a_drag_is_always_settled() {
        let (mut canvas, start) = (canvas(), Instant::now());
        let (rests, tick) = (|canvas: &Canvas, at| canvas.shown(at).unwrap().1, Duration::from_millis(1));
        canvas.pan((10., 0.));
        assert!(rests(&canvas, start));
        canvas.pinch(start, (300., 300.), 1.2);
        assert!(!rests(&canvas, start) && !rests(&canvas, start + SETTLE - tick));
        let again = start + SETTLE - tick;
        canvas.pinch(again, (300., 300.), 1.1);
        assert!(!rests(&canvas, start + SETTLE), "the first event's window ended the second's");
        assert_eq!(canvas.unsettled(start + SETTLE), Some(SETTLE - tick));
        assert!(!rests(&canvas, again + SETTLE - tick) && rests(&canvas, again + SETTLE));
    }

    #[test]
    fn a_buttons_zoom_ends_the_pinch_before_it() {
        let (mut canvas, now) = (canvas(), Instant::now());
        canvas.pinch(now, (300., 300.), 1.2);
        canvas.go(now, true, |stage, area| stage.zoom_to(area, 100.));
        assert!(canvas.unsettled(now).is_none() && canvas.shown(now).unwrap().1);
    }

    #[test]
    fn a_pan_or_a_pinch_during_a_glide_ends_it_at_the_size_it_was_going_to() {
        let (start, mid) = (Instant::now(), Instant::now() + GLIDE / 2);
        let mut panned = canvas();
        panned.go(start, false, |stage, area| stage.zoom_to(area, 100.));
        panned.pan((10., 0.));
        assert!(!panned.gliding(mid));
        assert!(matches!(panned.shown(mid), Some((layout, true)) if layout.percent == 100));
        let mut pinched = canvas();
        pinched.go(start, false, |stage, area| stage.zoom_to(area, 100.));
        pinched.pinch(mid, (300., 300.), 1.5);
        assert!(!pinched.gliding(mid) && pinched.shown(mid).unwrap().0.percent == 150);
    }

    #[test]
    fn a_drag_moves_the_frame_by_as_much_as_the_hand_and_nothing_moves_without_one() {
        let (mut canvas, now) = (canvas(), Instant::now());
        let before = canvas.shown(now).unwrap().0.placement.origin;
        assert!(!canvas.drag_to((900., 400.)));
        canvas.drag = Some((900., 400.));
        assert!(canvas.drag_to((910., 395.)) && canvas.drag_to((925., 390.)));
        let after = canvas.shown(now).unwrap().0.placement.origin;
        assert_eq!((after.0 - before.0, after.1 - before.1), (25., -10.));
    }

    #[test]
    fn the_hand_and_space_grip_in_select_mode_only() {
        let mut canvas = canvas();
        assert!(!canvas.grips(Mode::Select));
        canvas.tool = Tool::Hand;
        assert!(canvas.grips(Mode::Select) && !canvas.grips(Mode::Preview));
        (canvas.tool, canvas.held) = (Tool::Select, true);
        assert!(canvas.grips(Mode::Select) && !canvas.grips(Mode::Preview));
        canvas.let_go();
        assert!(!canvas.grips(Mode::Select));
    }

    #[test]
    fn turning_the_wheel_up_brings_the_page_nearer_and_back_undoes_it() {
        assert!(wheel_zoom(10.) > 1. && wheel_zoom(-10.) < 1.);
        assert!((wheel_zoom(10.) * wheel_zoom(-10.) - 1.).abs() < 1e-5);
        assert_eq!((wheel_zoom(1e6), wheel_zoom(-1e6)), (4., 0.25));
    }

    #[test]
    fn a_bare_key_is_the_canvass_in_select_mode_and_the_pages_in_preview() {
        let (none, command) = (Modifiers::default(), Modifiers { platform: true, ..Modifiers::default() });
        let map = [("v", Shortcut::Select), ("h", Shortcut::Hand), ("p", Shortcut::Preview), (")", Shortcut::Actual), ("!", Shortcut::Fit)];
        for (key, want) in map {
            assert_eq!(shortcut(key, &none, Mode::Select), Some(want), "{key}");
            assert_eq!(shortcut(key, &command, Mode::Select), None, "{key}");
            assert_eq!(shortcut(key, &none, Mode::Preview), None, "{key}");
        }
        assert_eq!(["0", "1", "x", "space"].map(|key| shortcut(key, &none, Mode::Select)), [None; 4]);
    }
}
