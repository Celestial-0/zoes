//! One device on the Simulator's canvas: its frame and its screen as it draws. A new picture redraws only this view.

use super::canvas::{BEZEL, SCREEN};
use super::picture::Painter;
use device::wire::{Input, Stats, stream_url};
use device::{BITRATE, Feed, Picture, REMOTE_BITRATE, SimDisplay, api};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use theme::*;

pub(crate) enum DeviceEvent {
    /// The screen's width over its height, once known and each time it turns.
    Aspect(f32),
}

pub(crate) struct DeviceView {
    pub info: api::Info,
    page: String,
    feed: Option<Feed>,
    /// A simulator on this Mac, read from its framebuffer rather than the stream, which then carries only input.
    display: Option<Arc<SimDisplay>>,
    painter: Painter,
    aspect: Option<f32>,
    /// View points per canvas point, set by the canvas each time it lays this device out.
    pub unit: Rc<Cell<f32>>,
    pub frame: Rc<Cell<bool>>,
    /// Kept off while the device is out of view.
    paused: bool,
    _wake: Task<()>,
    wake: UnboundedSender<()>,
}

impl EventEmitter<DeviceEvent> for DeviceView {}

impl DeviceView {
    pub(crate) fn new(page: String, info: api::Info, cx: &mut Context<Self>) -> Self {
        let (wake, mut woken) = unbounded::<()>();
        let _wake = cx.spawn(async move |this, cx| {
            while woken.next().await.is_some() {
                while woken.try_recv().is_ok() {}
                if this.update(cx, |v, cx| v.woken(cx)).is_err() {
                    break;
                }
            }
        });
        let mut view = Self {
            info,
            page,
            feed: None,
            display: None,
            painter: Painter::default(),
            aspect: None,
            unit: Rc::new(Cell::new(1.)),
            frame: Rc::new(Cell::new(true)),
            paused: false,
            _wake,
            wake,
        };
        view.connect(cx);
        view
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let (wake, info, page) = (self.wake.clone(), self.info.clone(), self.page.clone());
        cx.spawn(async move |this, cx| {
            // CoreSimulator loads on first use, so off the UI thread.
            let display = if info.platform == "ios" && info.machine.is_empty() {
                let (id, wake) = (info.id.clone(), wake.clone());
                cx.background_executor().spawn(async move { SimDisplay::open(&id, move || drop(wake.unbounded_send(()))) }).await.map(Arc::new)
            } else {
                None
            };
            this.update(cx, |v, cx| {
                let video = display.is_none();
                let bitrate = if info.machine.is_empty() { BITRATE } else { REMOTE_BITRATE };
                v.feed = Some(Feed::open(stream_url(&page, &info.id, bitrate), video, move || drop(wake.unbounded_send(()))));
                v.display = display;
                if video && v.paused {
                    v.set_paused(true);
                }
                cx.notify();
            })
        })
        .detach();
    }

    fn woken(&mut self, cx: &mut Context<Self>) {
        if let Some((w, h)) = self.picture().map(|p| p.size()) {
            let aspect = w as f32 / h.max(1) as f32;
            if self.aspect.is_none_or(|a| (a - aspect).abs() > 0.001) {
                self.aspect = Some(aspect);
                cx.emit(DeviceEvent::Aspect(aspect));
            }
        }
        cx.notify();
    }

    pub(crate) fn picture(&self) -> Option<Picture> {
        match &self.display {
            Some(display) => display.picture(),
            None => self.feed.as_ref().and_then(Feed::picture),
        }
    }

    pub(crate) fn send(&self, input: Input) {
        if let Some(feed) = &self.feed {
            feed.send(input);
        }
    }

    pub(crate) fn stats(&self) -> Option<Stats> {
        self.feed.as_ref().filter(|_| self.display.is_none()).and_then(Feed::stats)
    }

    /// Whether the screen comes from this Mac's framebuffer rather than a stream.
    pub(crate) fn local(&self) -> bool {
        self.display.is_some()
    }

    pub(crate) fn resolution(&self) -> Option<(u32, u32)> {
        self.picture().map(|p| p.size())
    }

    /// Stops the video while the device can't be seen. A simulator read from its framebuffer costs nothing, so it is
    /// left as is.
    pub(crate) fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(feed) = self.feed.as_ref().filter(|_| self.display.is_none()) {
            feed.set_paused(paused);
        }
    }

    fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.feed = None;
        self.display = None;
        self.connect(cx);
        cx.notify();
    }

    /// Why the screen shows nothing new, when it doesn't.
    fn trouble(&self) -> Option<String> {
        let error = self.feed.as_ref().and_then(Feed::error)?;
        Some(if error.contains("refused") || error.contains("closed") { "Connection lost".into() } else { error })
    }
}

/// A screen's corner radius at `unit` view points per canvas point, in proportion to a phone's.
pub(crate) fn screen_radius(android: bool, unit: f32) -> f32 {
    SCREEN * unit * if android { 0.05 } else { 0.07 }
}

const GLASS_BLACK: u32 = 0x050505;

impl Render for DeviceView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (u, framed) = (self.unit.get(), self.frame.get());
        let android = self.info.platform == "android";
        let picture = self.picture();
        let trouble = self.trouble();
        let bezel = if framed { BEZEL * u } else { 0. };
        let screen_r = screen_radius(android, u);
        let outer_r = screen_r + bezel;
        let booting = picture.is_none() && trouble.is_none();
        let screen = div()
            .absolute()
            .inset(px(bezel))
            .rounded(px(screen_r))
            .overflow_hidden()
            .bg(rgb(GLASS_BLACK))
            .when_some(picture.as_ref(), |d, p| d.child(self.painter.element(p, px(screen_r))))
            .when(booting, |d| {
                d.flex().items_center().justify_center().child(div().text_size(px(15. * u.max(0.5))).text_color(rgba(0xffffffb3)).child("Booting…"))
            })
            .when_some(trouble, |d, why| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .p(px(16.))
                        .bg(rgba(0x08090bec))
                        .text_color(WHITE)
                        .text_size(px((19. * u).clamp(11., 19.)))
                        .child(why)
                        .child(
                            div()
                                .id("reconnect")
                                .px(px(14.))
                                .h(px(30.))
                                .flex()
                                .items_center()
                                .rounded(px(15.))
                                .bg(rgba(0xffffff21))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .child("Reconnect")
                                .on_click(cx.listener(|v, _: &ClickEvent, _, cx| v.reconnect(cx))),
                        ),
                )
            });
        let keys = |left: bool, top: f32, h: f32| {
            div()
                .absolute()
                .when(left, |d| d.left(px(-4. * u)))
                .when(!left, |d| d.right(px(-4. * u)))
                .top(px(top * u))
                .w(px(5. * u))
                .h(px(h * u))
                .rounded(px(3. * u))
                .bg(rgb(0x4a4a4c))
        };
        div()
            .size_full()
            .relative()
            .when(framed, |d| {
                let d = d
                    .rounded(px(outer_r))
                    .bg(rgb(0x2c2b2d))
                    .shadow(vec![ui::shadow(rgba(0x00000055), 24. * u, 56. * u), ui::ring(rgba(0xffffff40), 1.)])
                    .child(div().absolute().inset(px(5. * u)).rounded(px(outer_r - 5. * u)).bg(rgb(GLASS_BLACK)));
                if android {
                    d.child(keys(false, 222., 60.)).child(keys(false, 311., 60.))
                } else {
                    d.child(keys(true, 144., 30.)).child(keys(true, 222., 60.)).child(keys(true, 300., 60.)).child(keys(false, 260., 90.))
                }
            })
            .child(screen)
    }
}
