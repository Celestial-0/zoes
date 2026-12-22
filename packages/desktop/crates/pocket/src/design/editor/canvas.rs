//! Moving around the canvas: which pointer the page has, how far it is zoomed and where it is panned to. The page is
//! native and is moved by [`Editor::place`] as the stage paints, so any number of events make one move a frame.

use super::Editor;
use crate::actions::{ResetZoom, ZoomIn, ZoomOut};
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use web::design::{Device, Gesture, Layout, Mode, Placement, Shortcut, Stage, Tool, Zoom};

const GLIDE: Duration = Duration::from_millis(150);
const SETTLE: Duration = Duration::from_millis(140);

/// In the window's own pixels.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Area {
    pub(super) origin: (f32, f32),
    pub(super) size: (f32, f32),
}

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
    space_down: bool,
    /// In the window's own pixels.
    drag: Option<(f32, f32)>,
    glide: Option<Glide>,
    pinched: Option<Instant>,
    settle: Option<Task<()>>,
    has_box: Cell<bool>,
    clear_of: (f32, Option<web::design::Bounds>),
    pub(super) dots: Rc<ui::DotGrid>,
}

impl Canvas {
    fn size(&self) -> (f32, f32) {
        self.area.get().map_or((f32::INFINITY, f32::INFINITY), |a| a.size)
    }

    pub(super) fn pane_width(&self) -> f32 {
        self.size().0
    }

    pub(super) fn measured(&self, area: Area) -> bool {
        self.area.replace(Some(area)) != Some(area)
    }

    pub(super) fn rest(&self) -> Option<Layout> {
        self.area.get().map(|area| Layout::new(&self.stage, area.size))
    }

    pub(super) fn shown(&self, now: Instant) -> Option<(Layout, bool)> {
        let (area, rest) = (self.area.get()?, self.rest()?);
        Some(match self.glide.filter(|g| now.duration_since(g.since) < GLIDE) {
            Some(g) => {
                let t = now.duration_since(g.since).as_secs_f32() / GLIDE.as_secs_f32();
                let eased = 1. - (1. - t).powi(3);
                (rest.midway(g.from.toward(&rest.placement, eased), area.size), false)
            }
            None => (rest, self.unsettled(now).is_none()),
        })
    }

    fn unsettled(&self, now: Instant) -> Option<Duration> {
        SETTLE.checked_sub(now.duration_since(self.pinched?)).filter(|left| !left.is_zero())
    }

    pub(super) fn gliding(&mut self, now: Instant) -> bool {
        self.glide = self.glide.filter(|g| now.duration_since(g.since) < GLIDE);
        self.glide.is_some()
    }

    fn go(&mut self, now: Instant, still: bool, change: impl FnOnce(&mut Stage, (f32, f32))) {
        let from = self.shown(now).map(|(layout, _)| layout.placement);
        let size = self.size();
        change(&mut self.stage, size);
        self.pinched = None;
        let to = self.rest().map(|layout| layout.placement);
        self.glide = from.filter(|_| !still && from != to).map(|from| Glide { from, since: now });
    }

    pub(super) fn keep_clear(&mut self, now: Instant, still: bool, covered: f32, picked: Option<web::design::Bounds>) -> bool {
        if self.area.get().is_none() || self.clear_of == (covered, picked) {
            return false;
        }
        self.clear_of = (covered, picked);
        self.go(now, still, |stage, area| stage.cover(area, covered, picked));
        true
    }

    fn pan(&mut self, by: (f32, f32)) {
        if by == (0., 0.) {
            return;
        }
        self.glide = None;
        self.stage.pan_by(self.size(), by);
    }

    fn pinch(&mut self, now: Instant, at: (f32, f32), by: f32) {
        self.glide = None;
        self.pinched = Some(now);
        let percent = self.stage.percent(self.size()) * by;
        self.stage.zoom_about(self.size(), at, percent);
    }

    pub(super) fn grips(&self, mode: Mode) -> bool {
        mode == Mode::Select && (self.space_down || self.tool == Tool::Hand)
    }

    /// A new page never hears Space come up.
    pub(super) fn let_go(&mut self) {
        self.space_down = false;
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

fn wheel_zoom(dy: f32) -> f32 {
    (dy * 0.01).exp().clamp(0.25, 4.)
}

fn shortcut(key: &str, modifiers: &Modifiers, mode: Mode) -> Option<Shortcut> {
    if modifiers.modified() {
        return None;
    }
    if mode == Mode::Preview {
        return (key == "escape").then_some(Shortcut::Select);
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
        self.stand_in.outdate(self.needs_stand_in());
    }

    pub(super) fn fit_device(&mut self, device: Device) {
        self.canvas.go(Instant::now(), true, |stage, _| stage.set_device(device));
    }

    pub(super) fn sync_page(&self) {
        let Some(surface) = &self.surface else { return };
        surface.grip(self.canvas.grips(self.mode()));
        if self.selected.is_none() && self.working == 0 && self.canvas.has_box.replace(false) {
            surface.deselect();
        }
    }

    pub(super) fn page_drew_box(&self) {
        self.canvas.has_box.set(true);
    }

    pub(super) fn on_gesture(&mut self, gesture: Gesture, window: &mut Window, cx: &mut Context<Self>) {
        match gesture {
            Gesture::Zoom { at, by } => {
                if let Some(at) = self.surface.as_ref().and_then(|s| s.to_pane(at)) {
                    self.pinch(at, by, cx);
                }
            }
            Gesture::Pan { by } => self.canvas.pan(by),
            Gesture::SpaceDown(down) => self.canvas.space_down = down,
            // The page took the press, so GPUI doesn't know: its shortcuts are for the pane that was pressed.
            Gesture::Press if !self.focus.is_focused(window) => window.focus(&self.focus, cx),
            Gesture::Press => {}
            Gesture::Key(key) => self.take_shortcut(key, cx),
            Gesture::Leave if self.mode() == Mode::Preview => self.set_tool(Tool::Select, cx),
            Gesture::Leave => {}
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

    pub(super) fn canvas_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.viewing_source || !self.focus.is_focused(window) {
            return false;
        }
        if self.mode() == Mode::Select && e.keystroke.key == "space" && !e.keystroke.modifiers.modified() {
            self.canvas.space_down = true;
            cx.notify();
            return true;
        }
        let Some(key) = shortcut(&e.keystroke.key, &e.keystroke.modifiers, self.mode()) else { return false };
        // WebKit passes on a key the page had no use for, and of its Esc the page itself says whether it leaves Preview.
        if self.mode() == Mode::Preview && self.surface.as_ref().is_some_and(|s| s.holds_keys()) {
            return true;
        }
        self.take_shortcut(key, cx);
        true
    }

    pub(super) fn canvas_keys(&self, root: Div, cx: &mut Context<Self>) -> Div {
        if self.viewing_source {
            return root;
        }
        root.on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(Some(true), cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(Some(false), cx)))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| this.zoom(None, cx)))
            .on_key_up(cx.listener(|this, e: &KeyUpEvent, _, cx| {
                if e.keystroke.key == "space" && this.canvas.space_down {
                    this.canvas.space_down = false;
                    cx.notify();
                }
            }))
    }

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
    use web::design::{Mode, Shortcut, Stage, Tool};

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
    fn a_wheel_that_has_not_moved_yet_changes_nothing() {
        let (mut canvas, start) = (canvas(), Instant::now());
        canvas.pan((0., 0.));
        assert_eq!(canvas.stage, Stage::default());
        canvas.go(start, false, |stage, area| stage.zoom_to(area, 100.));
        canvas.pan((0., 0.));
        assert!(canvas.gliding(start));
    }

    #[test]
    fn a_pick_moves_the_frame_once_and_not_again_when_the_user_pans_it_back() {
        let (mut canvas, now) = (canvas(), Instant::now());
        canvas.go(now, true, |stage, area| stage.zoom_to(area, 100.));
        let picked = Some(web::design::Bounds { x: 300., y: 700., width: 100., height: 40. });
        let before = canvas.stage;
        assert!(canvas.keep_clear(now, true, 52., picked) && canvas.stage.pan.1 < before.pan.1);
        canvas.pan((0., 30.));
        let panned = canvas.stage;
        assert!(!canvas.keep_clear(now, true, 52., picked));
        assert_eq!(canvas.stage, panned);
    }

    #[test]
    fn a_pick_that_moves_nothing_leaves_the_page_at_rest() {
        let (mut canvas, now) = (canvas(), Instant::now());
        canvas.keep_clear(now, false, 52., None);
        assert!(!canvas.gliding(now));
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
        (canvas.tool, canvas.space_down) = (Tool::Select, true);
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
        assert_eq!(shortcut("escape", &none, Mode::Preview), Some(Shortcut::Select));
        assert_eq!(shortcut("escape", &command, Mode::Preview), None);
        assert_eq!(["0", "1", "x", "space", "escape"].map(|key| shortcut(key, &none, Mode::Select)), [None; 5]);
    }
}
