//! The collapsed sidebar as a drawer: resting the pointer on the window's left edge floats the rail and the sidebar in
//! over the page, traffic lights and all, and they leave again once the pointer does.

use crate::desktop::Desktop;
use crate::desktop::chrome::{HAS_LIGHTS, LIGHTS_AT, RAIL, Screen, lights_hidden};
use crate::region;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::{Duration, Instant};
use theme::*;

/// How long the pointer rests on the edge before the drawer comes out, so passing over it does nothing.
const DWELL: Duration = Duration::from_millis(300);
/// How long the drawer stays after the pointer leaves, so a slip past its edge doesn't shut it.
const LINGER: Duration = Duration::from_millis(280);
const EDGE: f32 = 8.;
const INSET: f32 = 6.;
const SLIDE: Duration = Duration::from_millis(220);
/// The window's traffic lights as AppKit draws them on macOS 26 for an app built with its SDK, in points: each button's
/// side, and from one to the next.
const LIGHT: f32 = 14.;
const LIGHT_PITCH: f32 = 23.;

#[derive(Clone, Copy)]
pub(crate) enum Spot {
    Edge,
    Drawer,
}

#[derive(Default)]
pub(crate) struct Drawer {
    pub(crate) open: bool,
    edge: bool,
    over: bool,
    /// Bumped by each move on or off the edge or the drawer; a wait settles only if none came after it.
    turn: u64,
    /// How many times it has come out, keying its slide so each opening plays it.
    opened: u64,
    wait: Option<Task<()>>,
    /// A wait is pending, so nothing else need settle it.
    waiting: bool,
    /// When it last came out or went back in; the window's own lights show in it once it has slid all the way out.
    moved_at: Option<Instant>,
    /// The traffic lights as last set on the window.
    lights: Option<Lights>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Lights {
    hidden: bool,
    in_drawer: bool,
}

impl Drawer {
    /// Notes the pointer on or off `spot`, returning the turn the wait it starts settles.
    fn point(&mut self, spot: Spot, on: bool) -> u64 {
        match spot {
            Spot::Edge => self.edge = on,
            Spot::Drawer => self.over = on,
        }
        self.turn += 1;
        self.waiting = true;
        self.turn
    }

    /// Whether it is out with nothing holding it and no wait pending, as once a menu it opened shuts with the pointer
    /// already gone: nothing moves, so only another wait puts it away.
    fn unheld(&self, menu: bool) -> bool {
        self.open && !self.waiting && !self.wanted(menu)
    }

    /// Starts another wait on the current turn, returning it.
    fn recheck(&mut self) -> u64 {
        self.waiting = true;
        self.turn
    }

    /// Whether the drawer should be out: the pointer on the edge, or on the open drawer or a menu it opened.
    fn wanted(&self, menu: bool) -> bool {
        self.edge || (self.open && (self.over || menu))
    }

    /// Opens or shuts the drawer `now` as the pointer wants, if nothing moved since `turn`; returns whether it changed.
    fn settle(&mut self, turn: u64, menu: bool, now: Instant) -> bool {
        if turn != self.turn {
            return false;
        }
        self.waiting = false;
        if self.open == self.wanted(menu) {
            return false;
        }
        self.open = !self.open;
        self.opened += self.open as u64;
        self.moved_at = Some(now);
        true
    }

    /// Whether it is out and done sliding, `now`.
    fn slid_out(&self, now: Instant) -> bool {
        self.open && self.moved_at.is_some_and(|t| now.duration_since(t) >= SLIDE)
    }

    /// Whether it is still sliding back in, `now`.
    fn leaving(&self, now: Instant) -> bool {
        !self.open && self.moved_at.is_some_and(|t| now.duration_since(t) < SLIDE)
    }

    /// Where the window's own traffic lights go `now`, with the lead column `lead` of the way out: AppKit keeps them over
    /// everything, so they hide while anything slides under them and `drawn_lights` stand in. Settings keeps them, and a
    /// window without lights (`has_lights` false) has none to hide.
    fn lights(&self, has_lights: bool, settings: bool, lead: f32, now: Instant) -> Lights {
        let still = if self.open { self.slid_out(now) } else { lead >= 1. };
        Lights { hidden: has_lights && !settings && !still, in_drawer: self.open }
    }

    /// Shuts it at once, with no slide back in.
    pub(crate) fn shut(&mut self) {
        (self.open, self.edge, self.over, self.wait, self.waiting, self.moved_at) = (false, false, false, None, false, None);
    }
}

impl Desktop {
    fn drawer_shown(&self, cx: &App) -> bool {
        lights_hidden(self.layout, self.screen) && self.sidebar.read(cx).lead.at() == 0.
    }

    /// A menu opened from the drawer, which holds it out while the pointer is on the menu.
    fn drawer_menu(&self, cx: &App) -> bool {
        self.row_menu.is_some() || self.sidebar.read(cx).menu_open(cx)
    }

    fn point_drawer(&mut self, spot: Spot, on: bool, cx: &mut Context<Self>) {
        let turn = self.sidebar.update(cx, |s, _| s.drawer.point(spot, on));
        self.wait_drawer(turn, cx);
    }

    fn wait_drawer(&mut self, turn: u64, cx: &mut Context<Self>) {
        let open = self.sidebar.read(cx).drawer.open;
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(if open { LINGER } else { DWELL }).await;
            this.update(cx, |d, cx| {
                let menu = d.drawer_menu(cx);
                if d.sidebar.update(cx, |s, _| s.drawer.settle(turn, menu, Instant::now())) {
                    cx.notify();
                }
            })
            .ok();
        });
        self.sidebar.update(cx, |s, _| s.drawer.wait = Some(wait));
    }

    /// Shuts a drawer that can no longer show, as when Settings opens from it, and puts away one nothing holds.
    pub(crate) fn sync_drawer(&mut self, cx: &mut Context<Self>) {
        if self.sidebar.read(cx).drawer.open && !self.drawer_shown(cx) {
            self.sidebar.update(cx, |s, _| s.drawer.shut());
        }
        let menu = self.drawer_menu(cx);
        if self.sidebar.read(cx).drawer.unheld(menu) {
            let turn = self.sidebar.update(cx, |s, _| s.drawer.recheck());
            self.wait_drawer(turn, cx);
        }
    }

    /// Sets the traffic lights; in the drawer they sit as far in from its corner as they do from the window's.
    #[cfg_attr(not(target_os = "macos"), expect(unused_variables, reason = "only macOS has traffic lights"))]
    pub(crate) fn sync_lights(&mut self, window: &mut Window, cx: &mut App) {
        let sidebar = self.sidebar.read(cx);
        let lights = sidebar.drawer.lights(HAS_LIGHTS, self.screen == Screen::Settings, sidebar.lead.at(), Instant::now());
        if sidebar.drawer.lights != Some(lights) {
            self.sidebar.update(cx, |s, _| s.drawer.lights = Some(lights));
            #[cfg(target_os = "macos")]
            {
                let at = (LIGHTS_AT + if lights.in_drawer { INSET } else { 0. }) * self.store.appearance.zoom_factor();
                window.set_traffic_lights_hidden(lights.hidden);
                window.set_traffic_light_position(point(px(at), px(at)));
            }
        }
    }

    /// The left edge that brings the drawer out, and the drawer while it's out or sliding back in.
    pub(crate) fn drawer(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.drawer_shown(cx) {
            return None;
        }
        let edge = div()
            .id("drawer-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(EDGE))
            .on_hover(cx.listener(|this, on: &bool, _, cx| this.point_drawer(Spot::Edge, *on, cx)));
        let drawer = &self.sidebar.read(cx).drawer;
        let (open, opened, hidden) = (drawer.open, drawer.opened, drawer.lights.is_some_and(|l| l.hidden));
        let panel = (open || drawer.leaving(Instant::now())).then(|| {
            self.sync_rail(cx);
            self.sync_aside(cx);
            let wide = self.aside_width();
            let width = RAIL + wide;
            div()
                .id("drawer")
                .occlude()
                .absolute()
                .top(px(INSET))
                .bottom(px(INSET))
                .w(px(width))
                .flex()
                .rounded(px(12.))
                .overflow_hidden()
                .bg(crate::desktop::chrome::card_fill())
                .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5), ui::shadow(rgba(0x00000014), 2., 8.), ui::shadow(rgba(0x0000002e), 12., 40.)])
                // Typing in its filter would otherwise read as the pointer leaving.
                .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
                .on_hover(cx.listener(|this, on: &bool, _, cx| this.point_drawer(Spot::Drawer, *on, cx)))
                .child(div().flex_none().h_full().child(region::cached(&self.sidebar.read(cx).rail, region::column(RAIL))))
                .child(div().flex_none().h_full().child(region::cached(&self.sidebar, region::column(wide))))
                .when(hidden, |d| d.child(drawn_lights(self.store.appearance.zoom_factor(), window)))
                .with_animation(
                    (if open { "drawer-in" } else { "drawer-out" }, opened as usize),
                    Animation::new(SLIDE).with_easing(ease_out_quint()),
                    move |d, t| d.left(px(INSET - (width + INSET) * if open { 1. - t } else { t })),
                )
        });
        Some(div().absolute().inset_0().child(edge).children(panel))
    }
}

/// The window's traffic lights drawn where they sit, so whatever slides over the sidebar covers them.
pub(crate) fn drawn_lights(zoom: f32, window: &Window) -> Div {
    let colours = if window.is_window_active() {
        [(0xff5f57ff, 0xe2463fff), (0xfebc2eff, 0xe1a116ff), (0x28c840ff, 0x12ac28ff)]
    } else if is_dark() {
        [(0x2f2f2fff, 0x2f2f2fff); 3]
    } else {
        [(0xddddddff, 0xd1d1d1ff); 3]
    };
    // AppKit zooms where they sit but keeps the buttons their own size.
    let lights = colours.into_iter().zip(light_spots(window.traffic_light_frames())).map(|((fill, ring), spot)| {
        let at = |v: f32| px(v / zoom);
        div().absolute().left(at(spot.left)).top(at(spot.top)).size(at(spot.side)).rounded_full().bg(rgba(fill)).border(px(0.5)).border_color(rgba(ring))
    });
    div().absolute().top(px(LIGHTS_AT)).left(px(LIGHTS_AT)).children(lights)
}

/// A traffic light, in points from the first button's corner.
#[derive(Debug, PartialEq)]
struct LightSpot {
    left: f32,
    top: f32,
    side: f32,
}

/// An app built before the macOS 26 SDK gets AppKit's classic buttons: 14×16, each round a 12pt light.
fn light_spots(frames: Option<[Bounds<Pixels>; 3]>) -> [LightSpot; 3] {
    let Some(frames) = frames else {
        return [0., 1., 2.].map(|i| LightSpot { left: LIGHT_PITCH * i, top: 0., side: LIGHT });
    };
    let first = frames[0].origin;
    frames.map(|f| {
        let (w, h) = (f32::from(f.size.width), f32::from(f.size.height));
        let side = if h > w { w - 2. } else { w };
        LightSpot { left: f32::from(f.origin.x - first.x) + (w - side) / 2., top: f32::from(f.origin.y - first.y) + (h - side) / 2., side }
    })
}

#[cfg(test)]
mod tests {
    use super::{Drawer, LightSpot, Lights, SLIDE, Spot, light_spots};
    use gpui_kit::{Bounds, point, px, size};
    use std::time::Instant;

    fn spots(lights: [(f32, f32, f32); 3]) -> [LightSpot; 3] {
        lights.map(|(left, top, side)| LightSpot { left, top, side })
    }

    fn buttons(x: [f32; 3], w: f32, h: f32) -> Option<[Bounds<gpui_kit::Pixels>; 3]> {
        Some(x.map(|x| Bounds::new(point(px(x), px(20.)), size(px(w), px(h)))))
    }

    #[test]
    fn stand_in_lights_match_the_classic_buttons_of_an_app_built_before_the_macos_26_sdk() {
        assert_eq!(light_spots(buttons([20., 40., 60.], 14., 16.)), spots([(1., 2., 12.), (21., 2., 12.), (41., 2., 12.)]));
    }

    #[test]
    fn stand_in_lights_match_the_macos_26_buttons() {
        assert_eq!(light_spots(buttons([20., 43., 66.], 14., 14.)), spots([(0., 0., 14.), (23., 0., 14.), (46., 0., 14.)]));
        assert_eq!(light_spots(None), spots([(0., 0., 14.), (23., 0., 14.), (46., 0., 14.)]), "without the window's buttons");
    }

    #[test]
    fn the_drawer_comes_out_only_if_the_pointer_is_still_on_the_edge_when_the_wait_ends() {
        let now = Instant::now();
        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        assert!(d.settle(turn, false, now));
        assert!(d.open);

        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        d.point(Spot::Edge, false);
        assert!(!d.settle(turn, false, now), "a wait a later move overtook settles nothing");
        assert!(!d.open);
    }

    #[test]
    fn the_open_drawer_stays_while_the_pointer_is_on_it_or_a_menu_it_opened() {
        let now = Instant::now();
        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        d.settle(turn, false, now);
        d.point(Spot::Drawer, true);
        let turn = d.point(Spot::Edge, false);
        assert!(!d.settle(turn, false, now));
        let turn = d.point(Spot::Drawer, false);
        assert!(!d.settle(turn, true, now), "a menu still open holds it");
        assert!(d.settle(turn, false, now));
        assert!(!d.open);
    }

    #[test]
    fn the_pointer_resting_in_the_drawer_alone_never_brings_it_out() {
        let now = Instant::now();
        let mut d = Drawer::default();
        let turn = d.point(Spot::Drawer, true);
        assert!(!d.settle(turn, false, now));
    }

    #[test]
    fn the_drawer_slides_back_in_when_the_pointer_leaves_but_not_when_it_is_pinned() {
        let now = Instant::now();
        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        d.settle(turn, false, now);
        let turn = d.point(Spot::Edge, false);
        d.settle(turn, false, now);
        assert!(d.leaving(now + SLIDE / 2));
        assert!(!d.leaving(now + SLIDE), "gone once the slide ends");

        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        d.settle(turn, false, now);
        d.shut();
        assert!(!d.leaving(now));
    }

    #[test]
    fn the_windows_lights_show_only_where_nothing_slides_under_them() {
        let now = Instant::now();
        let shut = Drawer::default();
        let at = |lead| shut.lights(true, false, lead, now);
        assert_eq!([at(0.), at(0.5), at(1.)].map(|l| l.hidden), [true, true, false]);
        assert!(!shut.lights(true, true, 0., now).hidden, "Settings keeps them");

        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        d.settle(turn, false, now);
        assert_eq!(d.lights(true, false, 0., now), Lights { hidden: true, in_drawer: true });
        assert_eq!(d.lights(true, false, 0., now + SLIDE), Lights { hidden: false, in_drawer: true });
    }

    #[test]
    fn a_window_without_traffic_lights_never_gets_stand_ins() {
        let now = Instant::now();
        let shut = Drawer::default();
        assert!([0., 0.5, 1.].iter().all(|&lead| !shut.lights(false, false, lead, now).hidden), "the sidebar sliding back out");

        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        d.settle(turn, false, now);
        assert!(!d.lights(false, false, 0., now).hidden, "the drawer sliding out");
    }

    #[test]
    fn a_drawer_a_closed_menu_no_longer_holds_waits_to_go_again() {
        let now = Instant::now();
        let mut d = Drawer::default();
        let turn = d.point(Spot::Edge, true);
        d.settle(turn, false, now);
        d.point(Spot::Drawer, true);
        d.point(Spot::Edge, false);
        let turn = d.point(Spot::Drawer, false);
        assert!(!d.unheld(true), "a wait is still pending");
        assert!(!d.settle(turn, true, now), "the menu holds it");
        assert!(!d.unheld(true));
        assert!(d.unheld(false), "the menu shut with the pointer gone");
        let turn = d.recheck();
        assert!(!d.unheld(false));
        assert!(d.settle(turn, false, now));
        assert!(!d.open);
    }
}
