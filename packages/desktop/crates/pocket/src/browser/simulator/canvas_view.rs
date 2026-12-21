//! The Simulator tab drawn natively: every running device on a canvas panned and zoomed like a board, each painted
//! from its own stream or framebuffer, with the device list floating over the left edge and the inspector over the
//! right.

mod device_list;
mod holder;
mod notes;
mod power;
mod recorder;

pub(super) use notes::number;

use super::canvas::{Canvas, Hit, PILL, Pt, label_mid, pt};
use super::device_view::{DeviceEvent, DeviceView, screen_radius};
use super::inspector::{Inspector, InspectorEvent};
use crate::glide::Glide;
use device::api;
use device::recorded::Step;
use device::wire::{Input, Phase};
use device_list::Group;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use holder::Holder;
use notes::Notes;
use power::Power;
use recorder::Recorder;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::*;

pub(crate) enum ScreenEvent {
    /// A screenshot saved for the chat.
    Shot(PathBuf),
    /// Text for the chat's composer.
    Quote(String),
    /// What to tell the chat of `notes`, kept by the pocketd at `page`: the chat that gets it is theirs from then on.
    Noted { text: String, notes: Vec<u32>, page: String },
    /// Show the page instead, with setup and the web inspector.
    Page,
    /// Something asked for didn't happen, in a sentence.
    Failed(String),
}

/// The inspector's width, and its inset from the canvas edges.
const DRAWER: f32 = 324.;
const INSET: f32 = 12.;
/// The least width left for the devices beside the inspector.
const MIN_ROOM: f32 = 480.;

/// A device on the canvas. Its sizing cells are kept here so laying it out never reads the view, which would redraw
/// the canvas at each of its frames.
struct Shown {
    view: Entity<DeviceView>,
    unit: Rc<Cell<f32>>,
    frame: Rc<Cell<bool>>,
    paused: bool,
    holder: Holder,
    _sub: Subscription,
}

enum Drag {
    Pan {
        from: Pt,
        pan: Pt,
    },
    Move {
        id: String,
        from: Pt,
        at: Pt,
    },
    Resize {
        id: String,
        from: Pt,
        scale: f32,
        tall: f32,
    },
    /// A finger down since `at`. `live` is the device getting it as it moves.
    Touch {
        id: String,
        live: bool,
        from: (f32, f32),
        at: Instant,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Menu {
    More,
    /// More's place, asking before the selected device is erased.
    Erase,
}

pub(crate) struct SimCanvas {
    page: String,
    list: Vec<api::Info>,
    /// What keeps a device from showing, such as a tool not installed.
    problems: Vec<String>,
    /// The linked machines, whose devices are in `list` too.
    machines: Vec<api::Machine>,
    note: Option<String>,
    canvas: Canvas,
    aspects: HashMap<String, f32>,
    shown: HashMap<String, Shown>,
    /// Whether the tab is out of sight, which stops every stream.
    hidden: bool,
    /// How many device lists were asked for, and the newest one kept: a slow answer never replaces a newer.
    asked: u64,
    listed: u64,
    /// Devices asked for while off, by id, which boot as their stream opens.
    starting: HashMap<String, api::Info>,
    /// Devices of linked machines put on the canvas. Unlike this machine's, one that runs isn't there until asked for.
    picked: HashSet<String>,
    /// Android devices turned to landscape.
    turned: HashSet<String>,
    stage: Rc<Cell<Option<Bounds<Pixels>>>>,
    drag: Option<Drag>,
    /// Re-fits as devices come and go and the panel resizes, until the user pans or zooms.
    fitted: bool,
    compact: bool,
    menu: Option<Menu>,
    inspector: Entity<Inspector>,
    drawer: bool,
    slide: Glide,
    focus: FocusHandle,
    /// The dot grid's tile, with the colour and scale it was made for.
    dots: Option<(Rgba, f32, Arc<RenderImage>)>,
    devices_open: bool,
    devices_slide: Glide,
    filter: Entity<InputState>,
    power: Power,
    notes: Notes,
    recorder: Recorder,
    /// Groups of the device list showing all their devices.
    expanded: HashSet<Group>,
    _filter: Subscription,
    _inspector: Subscription,
    _poll: Task<()>,
}

impl EventEmitter<ScreenEvent> for SimCanvas {}

impl SimCanvas {
    pub(crate) fn new(page: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        let _filter = cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify());
        let inspector = cx.new(|cx| Inspector::new(page.clone(), cx));
        let _inspector = cx.subscribe(&inspector, |this, _, ev: &InspectorEvent, cx| match ev {
            InspectorEvent::Close => this.set_drawer(false, cx),
            InspectorEvent::Pick(id) => this.select(Some(id.clone()), cx),
            InspectorEvent::Shot => this.shoot(cx),
            InspectorEvent::Quote(text) => cx.emit(ScreenEvent::Quote(text.clone())),
            InspectorEvent::Noted(text, n) => cx.emit(ScreenEvent::Noted { text: text.clone(), notes: vec![*n], page: this.page.clone() }),
            InspectorEvent::Pin => this.start_notes(cx),
            InspectorEvent::Record(app) => this.record(app.clone(), cx),
            InspectorEvent::Failed(why) => cx.emit(ScreenEvent::Failed(why.clone())),
        });
        let notes = Notes::new(&page, window, cx);
        let recorder = Recorder::new(&page, window, cx);
        // Devices booted or connected later show up by themselves.
        let _poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                if this.update(cx, |s, cx| s.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        let mut canvas = Self {
            page,
            list: Vec::new(),
            problems: Vec::new(),
            machines: Vec::new(),
            note: Some("Looking for devices…".into()),
            canvas: Canvas::default(),
            aspects: HashMap::new(),
            shown: HashMap::new(),
            hidden: false,
            asked: 0,
            listed: 0,
            starting: HashMap::new(),
            picked: HashSet::new(),
            turned: HashSet::new(),
            stage: Rc::default(),
            drag: None,
            fitted: true,
            compact: false,
            menu: None,
            inspector,
            drawer: false,
            slide: Glide::from(0.).response(0.4),
            focus: cx.focus_handle(),
            dots: None,
            devices_open: true,
            devices_slide: Glide::from(0.).response(0.4),
            filter,
            power: Power::default(),
            notes,
            recorder,
            expanded: HashSet::new(),
            _filter,
            _inspector,
            _poll,
        };
        canvas.refresh(cx);
        canvas.look_for_offers(false, cx);
        canvas
    }

    pub(crate) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// pocketd's page moves when it restarts; the streams follow.
    pub(crate) fn set_page(&mut self, page: String, cx: &mut Context<Self>) {
        if page != self.page {
            self.page = page.clone();
            self.shown.clear();
            self.notes.set_page(&self.page, cx);
            self.recorder.set_page(&self.page, cx);
            self.inspector.update(cx, |i, _| i.set_page(page));
            self.sync(cx);
            self.refresh(cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let (page, asked) = (self.page.clone(), self.asked);
        cx.spawn(async move |this, cx| {
            let from = page.clone();
            let found = cx.background_executor().spawn(async move { api::devices(&from) }).await;
            this.update(cx, |s, cx| {
                if s.page != page || asked <= s.listed {
                    return;
                }
                s.show(found, asked, cx);
            })
        })
        .detach();
    }

    /// Takes a list read outside `refresh`, newer than any asked for before.
    fn heard(&mut self, found: Result<api::Devices, String>, cx: &mut Context<Self>) {
        self.asked += 1;
        self.show(found, self.asked, cx);
    }

    fn show(&mut self, found: Result<api::Devices, String>, asked: u64, cx: &mut Context<Self>) {
        self.listed = asked;
        match found {
            Ok(api::Devices { devices, problems, machines }) => {
                let changed = devices != self.list || problems != self.problems || machines != self.machines;
                (self.list, self.problems, self.machines, self.note) = (devices, problems, machines, None);
                if changed {
                    self.sync(cx);
                    self.look_for_offers(false, cx);
                }
            }
            Err(e) => self.note = Some(format!("Couldn't list devices: {e}")),
        }
        cx.notify();
    }

    fn running(&self) -> Vec<&api::Info> {
        let on = |d: &&api::Info| !self.power.leaves(&d.id) && (on_canvas(d, &self.picked) || self.starting.contains_key(&d.id));
        self.list.iter().filter(on).collect()
    }

    /// Puts the running devices on the canvas, opening a view for each new one and dropping the gone.
    fn sync(&mut self, cx: &mut Context<Self>) {
        for (from, to) in booted_as(&self.starting, &self.list) {
            self.canvas.rename(&from, &to);
            if self.picked.remove(&from) {
                self.picked.insert(to);
            }
        }
        let list = &self.list;
        self.starting.retain(|id, _| list.iter().any(|d| d.id == *id && !d.booted));
        let on: Vec<(String, f32)> = self.running().iter().map(|d| (d.id.clone(), self.aspects.get(&d.id).copied().unwrap_or(aspect(d)))).collect();
        self.canvas.sync(&on);
        let canvas = &self.canvas;
        self.shown.retain(|id, _| canvas.get(id).is_some());
        if self.notes.pinning() && !canvas.devices.iter().any(|d| self.notes.freezes(&d.id)) {
            self.stop_notes(cx);
        }
        let new: Vec<api::Info> = self.running().into_iter().filter(|d| self.canvas.get(&d.id).is_some() && !self.shown.contains_key(&d.id)).cloned().collect();
        for info in new {
            let (key, id) = (info.id.clone(), info.id.clone());
            let view = cx.new(|cx| DeviceView::new(self.page.clone(), info, cx));
            let _sub = cx.subscribe(&view, move |this, _, ev: &DeviceEvent, cx| {
                let DeviceEvent::Aspect(a) = ev;
                this.aspects.insert(id.clone(), *a);
                this.sync(cx);
            });
            let (unit, frame) = (view.read(cx).unit.clone(), view.read(cx).frame.clone());
            frame.set(self.canvas.frame);
            let holder = Self::follow_holder(&self.page, &key, cx);
            self.shown.insert(key, Shown { view, unit, frame, paused: false, holder, _sub });
        }
        if self.canvas.selected.is_none() {
            self.canvas.selected = self.canvas.devices.first().map(|d| d.id.clone());
        }
        self.refit();
        self.settle(cx);
        self.tell_inspector(cx);
        cx.notify();
    }

    fn area(&self) -> Pt {
        self.stage.get().map_or(pt(0., 0.), |b| pt(f32::from(b.size.width), f32::from(b.size.height)))
    }

    /// How much of the stage's right edge the inspector keeps the devices clear of. Where that would leave them too
    /// little room, it floats over them instead.
    fn covered(&self) -> f32 {
        let side = DRAWER + 2. * INSET;
        if self.drawer && self.area().x - side >= MIN_ROOM { side } else { 0. }
    }

    /// `covered` for the device list along the left edge, which gives way to the inspector.
    fn covered_left(&self) -> f32 {
        let side = device_list::WIDTH + 2. * INSET;
        if self.devices_open && self.area().x - self.covered() - side >= MIN_ROOM { side } else { 0. }
    }

    fn refit(&mut self) {
        let area = self.area();
        if self.fitted && area.x > 0. {
            self.canvas.fit(area, self.covered_left(), self.covered());
        }
    }

    pub(crate) fn set_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        if self.hidden != hidden {
            self.hidden = hidden;
            self.settle(cx);
        }
    }

    /// Pauses the streams of devices out of view and resumes the rest.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let area = self.area();
        for (id, shown) in &mut self.shown {
            let paused = self.hidden || (area.x > 0. && !self.canvas.visible(id, area));
            if paused != shown.paused {
                shown.paused = paused;
                shown.view.update(cx, |v, _| v.set_paused(paused));
            }
        }
    }

    fn resized(&mut self, cx: &mut Context<Self>) {
        self.refit();
        self.settle(cx);
        cx.notify();
    }

    fn tell_inspector(&mut self, cx: &mut Context<Self>) {
        let selected = self.canvas.selected.as_ref().and_then(|id| Some((self.list.iter().find(|d| d.id == *id)?.clone(), self.shown.get(id)?.view.clone())));
        let devices = self.canvas.devices.iter().filter_map(|p| self.list.iter().find(|d| d.id == p.id)).map(|d| (d.id.clone(), d.label())).collect();
        self.inspector.update(cx, |i, cx| i.show(selected, devices, cx));
    }

    fn select(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if self.canvas.selected != id {
            self.canvas.selected = id;
            self.tell_inspector(cx);
            cx.notify();
        }
    }

    fn set_drawer(&mut self, open: bool, cx: &mut Context<Self>) {
        self.drawer = open && self.canvas.selected.is_some();
        self.refit();
        self.settle(cx);
        cx.notify();
    }

    /// Has the selected device do `inputs`, which a test being recorded there takes as `step`.
    fn does(&mut self, step: Step, inputs: impl IntoIterator<Item = Input>, cx: &App) {
        let Some(id) = self.canvas.selected.clone() else { return };
        let live = self.recorder.types(&id);
        if live {
            inputs.into_iter().for_each(|input| self.send_to(&id, input, cx));
        }
        self.recorder.add(&id, step, live.then(Instant::now));
    }

    fn send_to(&self, id: &str, input: Input, cx: &App) {
        if let Some(s) = self.shown.get(id) {
            s.view.read(cx).send(input);
        }
    }

    fn rotate(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.canvas.selected.clone() else { return };
        let turned = !self.turned.remove(&id);
        if turned {
            self.turned.insert(id);
        }
        let way = if turned { "landscape_left" } else { "portrait" };
        self.does(Step::Rotate(way), [Input::Rotate(way)], cx);
    }

    fn shoot(&mut self, cx: &mut Context<Self>) {
        let page = self.page.clone();
        let Some(id) = self.canvas.selected.clone() else { return };
        cx.spawn(async move |this, cx| {
            let shot = cx.background_executor().spawn(async move { api::screenshot(&page, &id) }).await;
            this.update(cx, |_, cx| cx.emit(shot.map_or_else(|e| ScreenEvent::Failed(format!("Couldn't take a screenshot: {e}")), ScreenEvent::Shot)))
        })
        .detach();
    }

    /// Puts an app dropped on a device there, with the inspector saying how it goes.
    fn install(&mut self, id: String, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let Some(path) = paths.paths().first().cloned() else { return };
        self.select(Some(id), cx);
        self.set_drawer(true, cx);
        self.inspector.update(cx, |i, cx| i.install(path, cx));
    }

    /// A device from the list: selected when on the canvas, else put there, booting it when it's off.
    fn pick(&mut self, id: String, cx: &mut Context<Self>) {
        if self.power.leaves(&id) {
            return;
        }
        if self.canvas.get(&id).is_some() {
            self.select(Some(id), cx);
        } else {
            self.add(id, cx);
        }
    }

    fn set_devices(&mut self, open: bool, cx: &mut Context<Self>) {
        self.devices_open = open;
        if open {
            self.look_for_offers(true, cx);
        }
        self.resized(cx);
    }

    fn add(&mut self, id: String, cx: &mut Context<Self>) {
        self.menu = None;
        self.canvas.add(&id);
        if let Some(d) = self.list.iter().find(|d| d.id == id) {
            if !d.booted {
                self.starting.insert(id.clone(), d.clone());
            }
            if !d.machine.is_empty() {
                self.picked.insert(id.clone());
            }
        }
        self.canvas.selected = Some(id);
        self.fitted = true;
        self.sync(cx);
    }

    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.canvas.remove(id);
        self.picked.remove(id);
        self.sync(cx);
    }

    /// Zooms by `factor` about the middle of what shows, clear of the inspector.
    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let area = self.area();
        let (left, right) = (self.covered_left(), self.covered());
        self.canvas.zoom_about(pt(left + (area.x - left - right) / 2., area.y / 2.), factor);
        self.fitted = false;
        self.settle(cx);
        cx.notify();
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.fitted = true;
        self.resized(cx);
    }

    fn arrange(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.canvas.arrange();
        self.fit(cx);
    }

    fn toggle_frames(&mut self, cx: &mut Context<Self>) {
        self.canvas.frame = !self.canvas.frame;
        for s in self.shown.values() {
            s.frame.set(self.canvas.frame);
            s.view.update(cx, |_, cx| cx.notify());
        }
        if !self.canvas.moved {
            self.canvas.arrange();
        }
        self.resized(cx);
    }

    /// A pointer position as a point on the stage.
    fn local(&self, at: Point<Pixels>) -> Pt {
        let origin = self.stage.get().map_or(point(px(0.), px(0.)), |b| b.origin);
        pt(f32::from(at.x - origin.x), f32::from(at.y - origin.y))
    }

    fn down(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.menu = None;
        let v = self.local(at);
        self.drag = match self.canvas.hit(v) {
            Some((id, Hit::Screen(..))) if self.notes.freezes(&id) => {
                self.select(Some(id), cx);
                // Or the stage takes the keys back from the note's field.
                window.prevent_default();
                return self.press_note(v, window, cx);
            }
            Some((id, Hit::Screen(x, y))) => {
                self.select(Some(id.clone()), cx);
                if self.pick_check(&id, x, y, cx) {
                    return;
                }
                let live = self.recorder.touches(&id);
                if live {
                    self.send_to(&id, Input::Touch { phase: Phase::Down, x, y }, cx);
                }
                Some(Drag::Touch { id, live, from: (x, y), at: Instant::now() })
            }
            Some((id, Hit::Frame)) => {
                self.select(Some(id.clone()), cx);
                self.canvas.get(&id).map(|d| Drag::Move { from: v, at: d.at, id })
            }
            Some((id, Hit::Handle)) => self.canvas.get(&id).map(|d| Drag::Resize { from: v, scale: d.scale, tall: self.canvas.size_in_view(d).y, id }),
            None => Some(Drag::Pan { from: v, pan: self.canvas.pan }),
        };
        cx.notify();
    }

    fn moved(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let v = self.local(at);
        match &self.drag {
            Some(Drag::Pan { from, pan }) => {
                self.canvas.pan = pt(pan.x + v.x - from.x, pan.y + v.y - from.y);
                self.fitted = false;
                self.settle(cx);
            }
            Some(Drag::Move { id, from, at }) => {
                let z = self.canvas.zoom;
                let to = pt(at.x + (v.x - from.x) / z, at.y + (v.y - from.y) / z);
                self.canvas.move_to(&id.clone(), to);
            }
            Some(Drag::Resize { id, from, scale, tall }) => {
                let to = scale * (tall + v.y - from.y) / tall.max(1.);
                self.canvas.resize(&id.clone(), to);
            }
            Some(Drag::Touch { id, live, .. }) => {
                if let (true, Some((x, y))) = (live, self.canvas.touch_at(id, v)) {
                    self.send_to(id, Input::Touch { phase: Phase::Move, x: x.clamp(0., 1.), y: y.clamp(0., 1.) }, cx);
                }
                return;
            }
            None => return self.aim_note(v, cx),
        }
        cx.notify();
    }

    fn up(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(Drag::Touch { id, live, from, at: since }) = self.drag.take()
            && let Some((x, y)) = self.canvas.touch_at(&id, self.local(at))
        {
            let (x, y) = (x.clamp(0., 1.), y.clamp(0., 1.));
            if live {
                self.send_to(&id, Input::Touch { phase: Phase::Up, x, y }, cx);
            }
            self.recorder.add(&id, Step::finger(from, (x, y), since.elapsed()), live.then_some(since));
        }
        self.settle(cx);
    }

    fn wheel(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let d = ev.delta.pixel_delta(px(20.));
        let (dx, dy) = (f32::from(d.x), f32::from(d.y));
        if ev.modifiers.platform || ev.modifiers.control {
            self.canvas.zoom_about(self.local(ev.position), (dy * 0.01).exp());
        } else {
            self.canvas.pan = pt(self.canvas.pan.x + dx, self.canvas.pan.y + dy);
        }
        self.fitted = false;
        self.settle(cx);
        cx.notify();
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = ev.keystroke.modifiers;
        if ev.keystroke.key == "f" && m.secondary(cx) && m.number_of_modifiers() == 1 {
            self.filter.update(cx, |f, cx| f.focus(window, cx));
            return self.set_devices(true, cx);
        }
        if ev.keystroke.key == "escape" {
            if self.menu.take().is_some() {
            } else if self.notes.pinning() {
                if !self.notes.written() {
                    self.stop_notes(cx);
                }
            } else if self.recorder.escapes() {
            } else if self.drawer {
                self.set_drawer(false, cx);
            } else if self.devices_open {
                return self.set_devices(false, cx);
            }
            return cx.notify();
        }
        if self.notes.pinning() {
            return;
        }
        let Some((step, inputs)) = pressed(&ev.keystroke.key, ev.keystroke.key_char.as_deref(), m) else { return };
        self.does(step, inputs, cx);
    }

    fn dot_tile(&mut self, window: &Window) -> Arc<RenderImage> {
        let (color, scale) = (Rgba::from(Hsla::from(FILL_3)), window.scale_factor());
        match &self.dots {
            Some((c, s, tile)) if *c == color && *s == scale => tile.clone(),
            _ => self.dots.insert((color, scale, dot_tile(color, scale))).2.clone(),
        }
    }

    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        cx.notify();
    }
}

/// Whether `d` belongs on the canvas: a device of this machine's as long as it runs, a linked machine's once picked.
fn on_canvas(d: &api::Info, picked: &HashSet<String>) -> bool {
    d.booted && (d.machine.is_empty() || picked.contains(&d.id))
}

/// A screen's width over its height before its first picture says.
fn aspect(d: &api::Info) -> f32 {
    if d.platform == "android" { 9. / 20. } else { 9. / 19.5 }
}

fn tool(id: impl Into<ElementId>, glyph: &'static str, tip: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(28.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .when(on, |d| d.bg(FILL_2))
        .hover(|s| s.bg(FILL_2))
        .active(|s| s.bg(FILL_3))
        .child(icon(glyph, 16., if on { TEXT } else { TEXT_2 }))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
}

fn round_tool(id: impl Into<ElementId>, glyph: &'static str, tip: &'static str) -> Stateful<Div> {
    tool(id, glyph, tip, false).size(px(32.)).rounded(px(16.))
}

fn separator() -> Div {
    div().w(px(1.)).h(px(16.)).mx(px(4.)).bg(SEPARATOR)
}

/// A capsule of buttons floating over the canvas.
fn capsule() -> Div {
    ui::pop(div())
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(5.))
        .rounded(px(30.))
        .shadow(vec![ui::shadow(rgba(0x00000033), 4., 18.), ui::ring(SEPARATOR, 1.)])
        .occlude()
}

fn menu_row(id: impl Into<ElementId>, glyph: &'static str, label: String, detail: Option<String>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(30.))
        .px(px(9.))
        .flex()
        .items_center()
        .gap(px(9.))
        .rounded(px(7.))
        .cursor_pointer()
        .text_size(px(12.5))
        .text_color(TEXT)
        .hover(|s| s.bg(FILL_2))
        .child(icon(glyph, 15., TEXT_2))
        .child(div().flex_1().child(label))
        .when_some(detail, |d, t| d.child(div().text_size(px(11.5)).text_color(TEXT_3).child(t)))
}

impl SimCanvas {
    fn top_bar(&self, cx: &mut Context<Self>) -> Div {
        let count = self.canvas.devices.len();
        let has = self.canvas.selected.is_some();
        let more_open = self.menu.is_some();
        let asks = if self.menu == Some(Menu::Erase) { self.erase_question(cx) } else { None };
        let more = more_open.then(|| {
            // On the menu and not its button, where a press on a row would shut it before the click.
            let shut = cx.listener(|s, _: &MouseDownEvent, _, cx| {
                s.menu = None;
                cx.notify();
            });
            let pop = ui::pop(div().occlude().w(px(260.)).p(px(5.)).flex().flex_col()).on_mouse_down_out(shut);
            if let Some(asks) = asks {
                return ui::dropdown_right(32., pop.child(asks));
            }
            ui::dropdown_right(
                32.,
                pop.child(
                    menu_row("more-arrange", "layout-grid", "Arrange devices".into(), None).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.arrange(cx))),
                )
                .child(menu_row("more-page", "globe", "Open web inspector".into(), None).on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                    s.menu = None;
                    cx.emit(ScreenEvent::Page);
                })))
                .children(self.power_rows(cx)),
            )
        });
        div()
            .h(px(40.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(10.))
            .border_b_1()
            .border_color(SEPARATOR)
            .child(
                tool("sim-devices", "sidebar", "Devices", self.devices_open)
                    .on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.set_devices(!s.devices_open, cx))),
            )
            .child(div().ml(px(4.)).mr(px(6.)).text_size(px(12.)).text_color(TEXT_2).child(match count {
                0 => "No device".into(),
                1 => "1 device".into(),
                n => format!("{n} devices"),
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(tool("sim-arrange", "split-right", "Arrange devices", false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.arrange(cx))))
                    .child(separator())
                    .child(tool("sim-zoom-out", "zoom-out", "Zoom out", false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.zoom_by(0.8, cx))))
                    .child(tool("sim-fit", "fit", "Fit devices", false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.fit(cx))))
                    .child(
                        div()
                            .id("sim-actual")
                            .h(px(28.))
                            .min_w(px(46.))
                            .px(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(TEXT_2)
                            .hover(|s| s.bg(FILL_2))
                            .child(format!("{:.0}%", self.canvas.zoom * 100.))
                            .tooltip(|window, cx| Tooltip::new("Actual size · 100%").build(window, cx))
                            .on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                                let z = s.canvas.zoom;
                                s.zoom_by(1. / z, cx);
                            })),
                    )
                    .child(tool("sim-zoom-in", "zoom-in", "Zoom in", false).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.zoom_by(1.25, cx))))
                    .child(separator())
                    .child(
                        tool("sim-frames", "phone", "Device frames", self.canvas.frame).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.toggle_frames(cx))),
                    ),
            )
            .child(div().flex_1())
            .child(
                tool("sim-compact", if self.compact { "expand" } else { "shrink" }, if self.compact { "Expand controls" } else { "Collapse controls" }, false)
                    .on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                        s.compact = !s.compact;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .relative()
                    .child(ui::popover_trigger(tool("sim-more", "more", "More", more_open), more_open, {
                        let this = cx.entity().downgrade();
                        move |_, _, cx| _ = this.update(cx, |s, cx| s.toggle_menu(Menu::More, cx))
                    }))
                    .children(more),
            )
            .child(
                div()
                    .id("sim-inspector")
                    .h(px(28.))
                    .px(px(9.))
                    .ml(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(7.))
                    .text_size(px(12.))
                    .when(self.drawer, |d| d.bg(FILL_2))
                    .when(has, |d| d.cursor_pointer().hover(|s| s.bg(FILL_2)))
                    .text_color(if has { TEXT } else { TEXT_3 })
                    .child(icon("sidebar-right", 15., if has { TEXT_2 } else { TEXT_3 }))
                    .child("Inspector")
                    .on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.set_drawer(!s.drawer, cx))),
            )
    }

    fn dock(&self, cx: &mut Context<Self>) -> Div {
        let android = self.canvas.selected.as_ref().and_then(|id| self.list.iter().find(|d| d.id == *id)).is_some_and(|d| d.platform == "android");
        let dock = div().absolute().left(px(self.covered_left())).right(px(self.covered())).bottom(px(16.)).flex().justify_center().gap(px(8.));
        if let Some(bar) = self.notes_bar(cx) {
            return dock.child(bar);
        }
        let home = round_tool("sim-home", "layout-grid", "Home")
            .on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.does(Step::Press("home"), [Input::Press("home")], cx)));
        let turn =
            android.then(|| capsule().child(round_tool("sim-rotate", "reload", "Rotate").on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.rotate(cx)))));
        if let Some(bar) = self.recorder_bar(cx) {
            return dock.child(bar).child(capsule().child(home)).children(turn);
        }
        dock.child(
            capsule()
                .child(round_tool("sim-add", "plus", "Add device").on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.set_devices(!s.devices_open, cx))))
                .child(round_tool("sim-layout", "split-right", "Arrange devices").on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.arrange(cx)))),
        )
        .child(
            capsule()
                .child(home)
                .child(round_tool("sim-shot", "image", "Screenshot").on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.shoot(cx))))
                .child(round_tool("sim-note", "pin", "Pin notes for the agent").on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.start_notes(cx)))),
        )
        .children(turn)
    }

    /// The name, selection ring, close button and resize handle around each device.
    fn marks(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let z = self.canvas.zoom;
        let mut out = Vec::new();
        for d in &self.canvas.devices {
            let Some(info) = self.list.iter().find(|i| i.id == d.id) else { continue };
            let (at, size) = (self.canvas.to_view(d.at), self.canvas.size_in_view(d));
            let selected = self.canvas.selected.as_deref() == Some(&d.id);
            let unit = z * d.scale;
            let bezel = if self.canvas.frame { super::canvas::BEZEL * unit } else { 0. };
            let r = screen_radius(info.platform == "android", unit) + bezel;
            let pill_mid = at.y - label_mid(z);
            out.push(
                div()
                    .absolute()
                    .left(px(at.x))
                    .w(px(size.x))
                    .top(px(pill_mid - PILL / 2.))
                    .h(px(PILL))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .h_full()
                            .pl(px(11.))
                            .pr(px(if selected { 3. } else { 11. }))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .rounded(px(13.))
                            .when(selected, |d| d.bg(PRIMARY))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if selected { ON_PRIMARY } else { TEXT_2 })
                            .whitespace_nowrap()
                            .child(info.label())
                            .when(selected, |pill| {
                                let id = d.id.clone();
                                pill.child(
                                    div()
                                        .id(SharedString::from(format!("close-{id}")))
                                        .size(px(20.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(10.))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(rgba(0x0000001f)))
                                        .child(icon("x", 11., ON_PRIMARY))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |s, _: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                s.remove(&id, cx);
                                            }),
                                        ),
                                )
                            }),
                    )
                    .into_any_element(),
            );
            if !selected {
                continue;
            }
            let pad = 8.;
            out.push(
                div()
                    .absolute()
                    .left(px(at.x - pad))
                    .top(px(at.y - pad))
                    .w(px(size.x + 2. * pad))
                    .h(px(size.y + 2. * pad))
                    .rounded(px(r + pad))
                    .border(px(2.5))
                    .border_color(ACCENT)
                    .into_any_element(),
            );
            out.push(
                div()
                    .absolute()
                    .left(px(at.x + size.x - 7.))
                    .top(px(at.y + size.y - 7.))
                    .size(px(14.))
                    .rounded(px(7.))
                    .bg(ACCENT)
                    .shadow(vec![ui::ring(rgba(0x00000040), 1.)])
                    .cursor(CursorStyle::ResizeUpLeftDownRight)
                    .into_any_element(),
            );
        }
        out
    }

    fn empty(&self, cx: &mut Context<Self>) -> Div {
        let note = self.note.clone().unwrap_or_else(|| "No simulator or Android device is on.".into());
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .gap(px(10.))
            .items_center()
            .justify_center()
            .text_size(px(13.))
            .text_color(TEXT_2)
            .child(note)
            .children(self.problems.iter().map(|p| div().max_w(px(360.)).text_center().text_color(TEXT_3).child(p.clone())))
            .when(!self.devices_open, |d| {
                d.child(
                    div()
                        .id("sim-choose")
                        .h(px(28.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .rounded(px(14.))
                        .bg(FILL_2)
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .hover(|s| s.bg(FILL_3))
                        .child("Choose a device")
                        .on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.set_devices(true, cx))),
                )
            })
    }
}

impl Render for SimCanvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.drawer && self.canvas.selected.is_some();
        if self.slide.tick(if open { 1. } else { 0. }, Instant::now(), cx.reduce_motion()) {
            window.request_animation_frame();
        }
        let t = self.slide.at();
        for d in &self.canvas.devices {
            if let Some(s) = self.shown.get(&d.id) {
                s.unit.set(self.canvas.zoom * d.scale);
            }
        }
        let devices: Vec<AnyElement> = self
            .canvas
            .devices
            .iter()
            .filter_map(|d| {
                let s = self.shown.get(&d.id)?;
                let (at, size) = (self.canvas.to_view(d.at), self.canvas.size_in_view(d));
                let id = d.id.clone();
                let app = cx.listener(move |s, paths: &ExternalPaths, _, cx| s.install(id.clone(), paths, cx));
                Some(
                    div()
                        .absolute()
                        .left(px(at.x))
                        .top(px(at.y))
                        .w(px(size.x))
                        .h(px(size.y))
                        .child(s.view.clone())
                        .drag_over::<ExternalPaths>(|s, _, _, _| s.opacity(0.6))
                        .on_drop(app)
                        .into_any_element(),
                )
            })
            .collect();
        let stage = self.stage.clone();
        let this = cx.entity().downgrade();
        let pan = self.canvas.pan;
        let tile = self.dot_tile(window);
        let watch = canvas(
            move |b, window, cx| {
                if stage.get().map(|s| s.size) != Some(b.size) {
                    stage.set(Some(b));
                    let this = this.clone();
                    window.defer(cx, move |_, cx| _ = this.update(cx, |s, cx| s.resized(cx)));
                } else {
                    stage.set(Some(b));
                }
            },
            move |b, _, window, _| paint_dots(b, pan, &tile, window),
        )
        .absolute()
        .inset_0();
        let field = div()
            .id("sim-stage")
            .absolute()
            .inset_0()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, ev: &KeyDownEvent, window, cx| {
                s.key(ev, window, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|s, ev: &MouseDownEvent, window, cx| s.down(ev.position, window, cx)))
            .on_mouse_move(cx.listener(|s, ev: &MouseMoveEvent, _, cx| s.moved(ev.position, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, ev: &MouseUpEvent, _, cx| s.up(ev.position, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|s, ev: &MouseUpEvent, _, cx| s.up(ev.position, cx)))
            .on_scroll(cx.listener(|s, ev: &ScrollEvent, _, cx| s.wheel(ev, cx)))
            .on_pinch(cx.listener(|s, ev: &PinchEvent, _, cx| {
                s.canvas.zoom_about(s.local(ev.position), 1. + ev.delta);
                s.fitted = false;
                s.settle(cx);
                cx.notify();
            }))
            .children(devices)
            .children(self.still())
            .children(self.marks(cx))
            .children(self.holders(cx));
        let drawer = (t > 0.01).then(|| {
            ui::sheet(div())
                .absolute()
                .top(px(INSET))
                .bottom(px(INSET))
                .right(px(INSET - (1. - t) * (DRAWER + 2. * INSET)))
                .w(px(DRAWER))
                .rounded(px(R_DIALOG))
                .opacity(t.clamp(0., 1.))
                .overflow_hidden()
                .occlude()
                .child(self.inspector.clone())
        });
        if self.devices_slide.tick(if self.devices_open { 1. } else { 0. }, Instant::now(), cx.reduce_motion()) {
            window.request_animation_frame();
        }
        let shown = self.devices_slide.at();
        let devices_drawer = if shown > 0.01 { Some(self.device_drawer(shown, cx)) } else { None };
        let empty = self.canvas.devices.is_empty();
        let card = self.note_card(cx);
        div().size_full().flex().flex_col().bg(PAGE).child(self.top_bar(cx)).child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(watch)
                .child(field)
                .when(empty, |d| d.child(self.empty(cx)))
                .children(card)
                .when(!empty && (!self.compact || self.notes.pinning() || self.recorder.busy()), |d| d.child(self.dock(cx)))
                .children(drawer)
                .children(devices_drawer),
        )
    }
}

/// The dot grid's spacing, and the side of the tile it is drawn from.
const DOT_STEP: f32 = 16.;
const TILE: f32 = 256.;

/// A tile of the dot grid at `scale` device pixels a point. Drawn a few times a frame, where a quad per dot would
/// cost milliseconds.
fn dot_tile(color: Rgba, scale: f32) -> Arc<RenderImage> {
    let side = (TILE * scale).round() as u32;
    let dot = (1.5 * scale).round().max(1.) as u32;
    let bgra = image::Rgba([color.b, color.g, color.r, color.a].map(|c| (c * 255.).round() as u8));
    let mut buffer = image::RgbaImage::new(side, side);
    let n = (TILE / DOT_STEP) as u32;
    for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
        let (x, y) = ((i as f32 * DOT_STEP * scale) as u32, (j as f32 * DOT_STEP * scale) as u32);
        for (dx, dy) in (0..dot).flat_map(|dx| (0..dot).map(move |dy| (dx, dy))) {
            buffer.put_pixel(x + dx, y + dy, bgra);
        }
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}

/// The dot grid over `b`, moving with the canvas as it pans.
fn paint_dots(b: Bounds<Pixels>, pan: Pt, tile: &Arc<RenderImage>, window: &mut Window) {
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let mut y = pan.y.rem_euclid(TILE) - TILE;
    while y < h {
        let mut x = pan.x.rem_euclid(TILE) - TILE;
        while x < w {
            let at = Bounds::new(point(b.origin.x + px(x.round()), b.origin.y + px(y.round())), size(px(TILE), px(TILE)));
            let _ = window.paint_image(b, at, Corners::default(), tile.clone(), 0, false);
            x += TILE;
        }
        y += TILE;
    }
}

/// GPUI's name for a key as the DOM `KeyboardEvent.code` zoes-device takes, on a US layout.
fn dom_code(key: &str) -> Option<&'static str> {
    const LETTERS: [&str; 26] = [
        "KeyA", "KeyB", "KeyC", "KeyD", "KeyE", "KeyF", "KeyG", "KeyH", "KeyI", "KeyJ", "KeyK", "KeyL", "KeyM", "KeyN", "KeyO", "KeyP", "KeyQ", "KeyR", "KeyS",
        "KeyT", "KeyU", "KeyV", "KeyW", "KeyX", "KeyY", "KeyZ",
    ];
    const DIGITS: [&str; 10] = ["Digit0", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9"];
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_lowercase() {
            return Some(LETTERS[(c as u8 - b'a') as usize]);
        }
        if c.is_ascii_digit() {
            return Some(DIGITS[(c as u8 - b'0') as usize]);
        }
    }
    Some(match key {
        "enter" => "Enter",
        "backspace" => "Backspace",
        "tab" => "Tab",
        "space" | " " => "Space",
        "delete" => "Delete",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "-" => "Minus",
        "=" => "Equal",
        "[" => "BracketLeft",
        "]" => "BracketRight",
        "\\" => "Backslash",
        ";" => "Semicolon",
        "'" => "Quote",
        "," => "Comma",
        "." => "Period",
        "/" => "Slash",
        "`" => "Backquote",
        _ => return None,
    })
}

/// The text a key with no DOM code of its own types. GPUI reports a shifted symbol as the symbol with Shift spent, so
/// its code can't be rebuilt from the key.
fn typed(key: &str, key_char: Option<&str>, chorded: bool) -> Option<String> {
    key_char.filter(|t| !chorded && dom_code(key).is_none() && !t.chars().any(char::is_control)).filter(|t| !t.is_empty()).map(str::to_string)
}

/// What a key is in a test, and what the device gets for it. A test keeps what is typed as text, which goes on any
/// device's keyboard.
fn pressed(key: &str, key_char: Option<&str>, m: Modifiers) -> Option<(Step, Vec<Input>)> {
    let chorded = m.control || m.platform;
    let Some(code) = dom_code(key) else {
        return typed(key, key_char, chorded).map(|text| (Step::Type(text.clone()), vec![Input::Text(text)]));
    };
    let mods: Vec<&str> = [(m.shift, "ShiftLeft"), (m.control, "ControlLeft"), (m.alt, "AltLeft"), (m.platform, "MetaLeft")]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, c)| c)
        .collect();
    let keys = mods.iter().map(|c| (*c, true)).chain([(code, true), (code, false)]).chain(mods.iter().rev().map(|c| (*c, false)));
    let inputs = keys.map(|(code, down)| Input::Key { code: code.to_string(), down }).collect();
    let text = match key {
        "space" | " " => Some(" ".to_string()),
        _ if key.chars().count() == 1 => key_char.map(str::to_string).or_else(|| Some(if m.shift { key.to_uppercase() } else { key.to_string() })),
        _ => None,
    };
    let step = match text.filter(|_| !chorded && !m.alt) {
        Some(text) => Step::Type(text),
        None => Step::Key(mods.into_iter().chain([code]).map(str::to_string).collect()),
    };
    Some((step, inputs))
}

/// The emulators started from an AVD that have since booted, which leaves the list and comes back under its adb
/// serial: each as the id it was started under and its serial.
fn booted_as(starting: &HashMap<String, api::Info>, list: &[api::Info]) -> Vec<(String, String)> {
    starting
        .iter()
        .filter(|(id, _)| !list.iter().any(|d| d.id == **id))
        .filter_map(|(id, was)| {
            let now = list.iter().find(|d| d.booted && d.kind == "emulator" && d.name == was.name && d.machine == was.machine)?;
            Some((id.clone(), now.id.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{booted_as, dom_code, on_canvas, pressed, typed};
    use device::api::Info;
    use device::recorded::Step;
    use gpui_kit::Modifiers;
    use std::collections::{HashMap, HashSet};

    fn info(id: &str, name: &str, kind: &str, booted: bool) -> Info {
        let machine = id.split_once('~').map_or("", |(m, _)| m).into();
        Info {
            id: id.into(),
            name: name.into(),
            platform: "android".into(),
            os: String::new(),
            booted,
            kind: kind.into(),
            machine,
            used_by: None,
            on: String::new(),
            steady: String::new(),
        }
    }

    fn starting(list: &[Info]) -> HashMap<String, Info> {
        list.iter().map(|d| (d.id.clone(), d.clone())).collect()
    }

    #[test]
    fn an_emulator_that_booted_is_found_under_its_serial_by_name() {
        let asked = starting(&[info("avd:Pixel_8", "Pixel 8", "emulator", false), info("avd:Tab", "Tab", "emulator", false)]);
        let list = [info("emulator-5554", "Pixel 8", "emulator", true), info("avd:Tab", "Tab", "emulator", false)];
        assert_eq!(booted_as(&asked, &list), vec![("avd:Pixel_8".to_string(), "emulator-5554".to_string())]);
    }

    #[test]
    fn a_phone_named_like_a_starting_emulator_is_not_it() {
        let asked = starting(&[info("avd:Pixel_8", "Pixel 8", "emulator", false)]);
        let list = [info("R5CT1234", "Pixel 8", "physical", true), info("emulator-5554", "Pixel 8", "emulator", true)];
        assert_eq!(booted_as(&asked, &list), vec![("avd:Pixel_8".to_string(), "emulator-5554".to_string())]);
        assert!(booted_as(&asked, &list[..1]).is_empty());
    }

    #[test]
    fn an_emulator_that_booted_is_looked_for_on_its_own_machine() {
        let asked = starting(&[info("mac~avd:Pixel_8", "Pixel 8", "emulator", false)]);
        let list = [info("emulator-5554", "Pixel 8", "emulator", true), info("mac~emulator-5554", "Pixel 8", "emulator", true)];
        assert_eq!(booted_as(&asked, &list), vec![("mac~avd:Pixel_8".to_string(), "mac~emulator-5554".to_string())]);
    }

    #[test]
    fn a_linked_machines_running_device_waits_to_be_picked() {
        let (here, there) = (info("a", "Pixel 8", "emulator", true), info("mac~b", "Pixel 8", "emulator", true));
        assert!(on_canvas(&here, &HashSet::new()));
        assert!(!on_canvas(&there, &HashSet::new()));
        assert!(on_canvas(&there, &HashSet::from(["mac~b".to_string()])));
    }

    #[test]
    fn shifted_symbols_are_typed_as_text_and_chords_are_not() {
        assert_eq!(typed("@", Some("@"), false), Some("@".to_string()));
        assert_eq!(typed("_", Some("_"), false), Some("_".to_string()));
        assert_eq!(typed("a", Some("a"), false), None, "a key with a code goes by its code");
        assert_eq!(typed("left", None, false), None);
        assert_eq!(typed("@", Some("@"), true), None, "a shortcut isn't text");
        assert_eq!(typed("escape", Some("\u{1b}"), false), None);
    }

    #[test]
    fn a_test_keeps_what_is_typed_as_text_and_other_keys_by_their_codes() {
        let step = |key, char, m| pressed(key, char, m).map(|(step, inputs)| (step, inputs.len()));
        let shift = Modifiers { shift: true, ..Default::default() };
        let control = Modifiers { control: true, ..Default::default() };
        assert_eq!(step("a", Some("A"), shift), Some((Step::Type("A".into()), 4)), "Shift goes down and up around it");
        assert_eq!(step("space", None, Modifiers::default()), Some((Step::Type(" ".into()), 2)));
        assert_eq!(step("@", Some("@"), Modifiers::default()), Some((Step::Type("@".into()), 1)));
        assert_eq!(step("enter", Some("\n"), Modifiers::default()), Some((Step::Key(vec!["Enter".into()]), 2)));
        assert_eq!(step("a", None, control), Some((Step::Key(vec!["ControlLeft".into(), "KeyA".into()]), 4)));
        assert_eq!(step("f13", None, Modifiers::default()), None);
    }

    #[test]
    fn keys_map_to_the_codes_a_browser_would_send() {
        assert_eq!(dom_code("a"), Some("KeyA"));
        assert_eq!(dom_code("7"), Some("Digit7"));
        assert_eq!(dom_code("left"), Some("ArrowLeft"));
        assert_eq!(dom_code("f13"), None);
    }
}
