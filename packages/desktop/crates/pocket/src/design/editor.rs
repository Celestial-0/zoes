//! One open design: its pane beside the chat, the restricted page that shows it, the element the user picked, and the
//! edits, undo and redo that go to pocketd as saves.

mod canvas;
mod follow;
mod header;
mod stage;
mod tools;

use super::edit::{self, Action};
use super::{chip, source};
use agents::design::editing::{Doc, Editing, Phase, Save};
use agents::design::follow::Follow;
use agents::design::patch::Refusal;
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::input::{EditorState, InputEvent, InputState};
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use web::design::{Binding, Blocked, DesignSurface, Device, Event, Layout, Mode, Pick, Reject};

/// What the pane asks of the desktop, which owns the connection to pocketd and the chats.
pub(crate) enum EditorEvent {
    Save(Save),
    /// Read the design from pocketd again: after an unknown outcome or to take what another window saved.
    Read,
    /// A picked element for the chat's composer.
    Pick(web::Element),
    /// A revision landed: chips of older ones are void, and the library's picture of the design is stale.
    Saved(i64),
    Library,
    /// The library, showing the designs of this one's project.
    Project,
    Chat,
}

impl EventEmitter<EditorEvent> for Editor {}

/// How long the page gets to give the picture that stands in for it.
const PICTURE_WITHIN: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Reading {
    Reload,
    Reconcile,
}

pub(super) struct Selected {
    pub(super) pick: Pick,
    /// Why the source can't be patched for it, if so; the chip still goes to the agent.
    pub(super) refusal: Option<Refusal>,
    pub(super) text: Option<String>,
}

pub(crate) struct Editor {
    pub(crate) host_id: String,
    pub(crate) design_id: String,
    pub(crate) title: String,
    pub(crate) project: Option<String>,
    editing: Editing,
    pub(crate) reading: Option<Reading>,
    mode: Mode,
    device: Device,
    surface: Option<Rc<DesignSurface>>,
    /// What the surface was last given, to load again only when the document or mode changed.
    loaded: Option<(i64, Mode)>,
    canvas: canvas::Canvas,
    pub(super) selected: Option<Selected>,
    pub(super) action: Action,
    /// An action chosen in the bar, taken on the next draw, which has the window the field needs.
    pub(super) pending_action: Option<Action>,
    pub(super) value: Entity<InputState>,
    pub(super) viewing_source: bool,
    pub(super) source: Entity<EditorState>,
    source_rev: Option<i64>,
    pub(super) source_shortened: bool,
    pub(super) notice: Option<String>,
    /// Whether the design shows in this window: the pane parks the page when something covers it.
    pub(crate) covered: bool,
    /// A picture of the page in place of the native page, where windows are captured and native pages don't show.
    pub(super) shot: Option<Arc<RenderImage>>,
    pub(crate) capturing: bool,
    /// Edits and pick lookups under way off the UI thread.
    working: usize,
    /// What the picture in `shot` is of, and whether one is being taken.
    shot_of: Option<(i64, Device, Mode, Option<String>, u16)>,
    shooting: bool,
    /// The pane's width as last laid out.
    pane_width: Rc<Cell<f32>>,
    /// Whether the zoom menu is open: it hangs over the page, which gives way to a picture of itself.
    pub(super) zoom_menu: bool,
    /// The pointer is on the zoom menu's trigger, so that picture is taken ahead of the press.
    zoom_near: bool,
    pub(crate) focus: FocusHandle,
    /// The agent whose composer took the last pick.
    pub(crate) picked_into: Option<String>,
    parent: Option<web::Parent>,
    /// What the chat's agent is doing to this design, as its pointer shows.
    follow: Follow,
    follow_name: String,
    follow_provider: String,
    aim: follow::Aim,
    /// Counts the page instances loaded, so a measure of an earlier one is not drawn into this one.
    page_gen: u64,
    /// Whether the page instance now shown has said it is laid out.
    ready: bool,
    _subs: Vec<Subscription>,
}

impl Editor {
    pub(crate) fn new(
        host_id: String,
        record: &agents::design::Design,
        bytes: Vec<u8>,
        project: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let value = cx.new(|cx| InputState::new(window, cx));
        let source = cx.new(|cx| EditorState::new(window, cx).line_number(true).searchable(true).soft_wrap(true));
        source.update(cx, |s, cx| s.set_highlighter("html", cx));
        let subs = vec![cx.subscribe_in(&value, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.apply(window, cx),
            InputEvent::Change => cx.notify(),
            InputEvent::Focus | InputEvent::Blur => {}
        })];
        let (tx, mut rx) = unbounded::<Event>();
        let parent = web::Parent::of(&*window);
        let surface = parent.as_ref().and_then(|p| DesignSurface::new(p, move |event| _ = tx.unbounded_send(event)).ok()).map(Rc::new);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = rx.next().await {
                if this.update_in(cx, |e, window, cx| e.on_surface(event, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            host_id,
            design_id: record.id.clone(),
            title: record.title.clone(),
            project,
            editing: Editing::new(record.content_rev, Arc::new(bytes)),
            reading: None,
            mode: Mode::Select,
            device: Device::Desktop,
            surface,
            loaded: None,
            canvas: canvas::Canvas::default(),
            selected: None,
            action: Action::Text,
            pending_action: None,
            value,
            viewing_source: !web::design::SUPPORTED,
            source,
            source_rev: None,
            source_shortened: false,
            notice: None,
            covered: false,
            shot: None,
            capturing: false,
            working: 0,
            shot_of: None,
            shooting: false,
            pane_width: Rc::default(),
            zoom_menu: false,
            zoom_near: false,
            focus: cx.focus_handle(),
            picked_into: None,
            parent,
            follow: Follow::default(),
            follow_name: String::new(),
            follow_provider: String::new(),
            aim: follow::Aim::None,
            page_gen: 0,
            ready: false,
            _subs: subs,
        }
    }

    /// Whether closing the pane would lose something: a save in flight, a draft, or a read under way.
    pub(crate) fn has_work(&self) -> bool {
        self.editing.busy() || self.editing.draft().is_some() || self.reading.is_some()
    }

    pub(crate) fn link(&mut self, online: bool, cx: &mut Context<Self>) {
        if !online {
            self.editing.disconnected();
            self.follow.clear();
            self.follow_sync(cx);
        } else {
            self.editing.reconnected();
            if self.reading.is_some() {
                cx.emit(EditorEvent::Read);
            }
        }
        cx.notify();
    }

    pub(crate) fn rev(&self) -> i64 {
        self.editing.rev()
    }

    /// What a review of this design is taken from: the saved revision's bytes and the page they are shown as.
    pub(crate) fn review_source(&self) -> Option<(Binding, Arc<Vec<u8>>, web::Parent)> {
        Some((self.binding(), self.editing.doc().clone(), self.parent?))
    }

    pub(crate) fn phase(&self) -> &Phase {
        self.editing.phase()
    }

    pub(crate) fn draft(&self) -> Option<&Doc> {
        self.editing.draft()
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.editing.can_undo()
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.editing.can_redo()
    }

    pub(crate) fn can_edit(&self) -> bool {
        self.editing.can_edit()
    }

    pub(super) fn surface_ready(&self) -> bool {
        self.surface.is_some() && web::design::SUPPORTED
    }

    pub(super) fn mode(&self) -> Mode {
        self.mode
    }

    pub(super) fn device(&self) -> Device {
        self.device
    }

    fn binding(&self) -> Binding {
        Binding { host_id: self.host_id.clone(), design_id: self.design_id.clone(), content_rev: self.editing.rev().max(0) as u64 }
    }

    /// Gives the page the document and mode it is to show, in a new page instance, when either changed.
    pub(super) fn show_page(&mut self, cx: &mut Context<Self>) {
        let Some(surface) = self.surface.clone().filter(|_| web::design::SUPPORTED && !self.viewing_source && !self.capturing) else { return };
        if self.loaded == Some((self.editing.rev(), self.mode)) {
            return;
        }
        self.loaded = Some((self.editing.rev(), self.mode));
        self.selected = None;
        self.follow_page_loaded();
        surface.load(self.binding(), self.editing.doc(), self.mode);
        self.follow_sync(cx);
    }

    pub(super) fn park(&self) {
        if let Some(surface) = &self.surface {
            surface.park();
        }
    }

    fn place(&self, area: &canvas::Area, layout: &Layout, settled: bool) {
        self.sync_page();
        let hidden = self.covered || self.viewing_source || self.capturing || self.gives_way();
        if let (Some(surface), false) = (&self.surface, hidden) {
            let rect = web::Rect { x: area.origin.0, y: area.origin.1, width: area.size.0, height: area.size.1 };
            surface.place(rect, layout, settled);
        } else {
            self.park();
        }
    }

    fn on_surface(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Ready(_) => self.follow_page_ready(cx),
            Event::PickEnded if self.selected.is_some() => self.dismiss_pick(cx),
            Event::PickEnded => self.set_mode(Mode::Preview, cx),
            Event::Picked(pick) => {
                self.page_marked();
                // The edit bar's field takes the keys next.
                self.release_keys();
                self.select(pick, cx);
            }
            Event::Canvas(gesture) => self.on_gesture(gesture, window, cx),
            Event::Rejected(reject) => {
                self.page_marked();
                self.notice = Some(rejected(reject).into());
            }
            Event::Blocked(blocked) => self.notice = Some(blocked_notice(&blocked)),
            Event::Failed => {
                self.notice = Some("The design couldn't be shown. Its source and Export still work.".into());
                self.viewing_source = true;
                self.park();
            }
        }
        cx.notify();
    }

    /// The page reported a pick: the source is asked about it off the UI thread, then the chip goes to the composer.
    fn select(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let b = &pick.binding;
        if b.design_id != self.design_id || b.host_id != self.host_id || b.content_rev as i64 != self.editing.rev() {
            return;
        }
        let (doc, rev) = (self.editing.doc().clone(), self.editing.rev());
        self.working += 1;
        let asked = pick.clone();
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { edit::inspect(&doc, &asked) }).await;
            this.update(cx, |e, cx| e.picked(pick, rev, found, cx)).ok();
        })
        .detach();
    }

    fn picked(&mut self, pick: Pick, rev: i64, found: edit::Inspection, cx: &mut Context<Self>) {
        self.working = self.working.saturating_sub(1);
        if rev != self.editing.rev() {
            return;
        }
        self.action = if found.text.is_some() { Action::Text } else { Action::Larger };
        self.pending_action = Some(self.action);
        cx.emit(EditorEvent::Pick(chip::element(&pick, found.context)));
        self.selected = Some(Selected { pick, refusal: found.refusal, text: found.text });
        self.notice = None;
        self.follow_sync(cx);
    }

    pub(super) fn choose(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.action = action;
        let prefill = match action {
            Action::Text => self.selected.as_ref().and_then(|s| s.text.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        self.value.update(cx, |v, cx| {
            v.set_placeholder(if action == Action::Color { "#ffcc88" } else { "New text" }, window, cx);
            v.set_value(prefill, window, cx);
            if action.takes_value() {
                v.focus(window, cx);
            }
        });
        cx.notify();
    }

    pub(crate) fn dismiss_pick(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.follow_sync(cx);
    }

    /// Makes the picked edit as one save.
    pub(crate) fn apply(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(selected) = &self.selected else { return };
        if !self.editing.can_edit() || self.working > 0 {
            self.notice = Some("Wait for the save in progress to finish.".into());
            return cx.notify();
        }
        let (doc, pick, action, rev) = (self.editing.doc().clone(), selected.pick.clone(), self.action, self.editing.rev());
        let value = self.value.read(cx).value().to_string();
        self.working += 1;
        cx.spawn(async move |this, cx| {
            let made = cx.background_spawn(async move { edit::applied(&doc, &pick, action, &value) }).await;
            this.update(cx, |e, cx| e.applied(rev, made, cx)).ok();
        })
        .detach();
    }

    fn applied(&mut self, rev: i64, made: Result<Vec<u8>, String>, cx: &mut Context<Self>) {
        self.working = self.working.saturating_sub(1);
        if rev != self.editing.rev() {
            self.notice = Some("The design changed while the edit was made. Pick the element again.".into());
            return cx.notify();
        }
        match made {
            Ok(bytes) => {
                if let Some(save) = self.editing.edit(Arc::new(bytes)) {
                    self.notice = None;
                    cx.emit(EditorEvent::Save(save));
                }
            }
            Err(why) => self.notice = Some(why),
        }
        cx.notify();
    }

    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(save) = self.editing.undo() {
            cx.emit(EditorEvent::Save(save));
            cx.notify();
        }
    }

    pub(crate) fn redo(&mut self, cx: &mut Context<Self>) {
        if let Some(save) = self.editing.redo() {
            cx.emit(EditorEvent::Save(save));
            cx.notify();
        }
    }

    pub(super) fn retry(&mut self, cx: &mut Context<Self>) {
        if self.editing.reconciling() {
            self.reading = Some(Reading::Reconcile);
            cx.emit(EditorEvent::Read);
        } else if let Some(save) = self.editing.retry() {
            cx.emit(EditorEvent::Save(save));
        }
        cx.notify();
    }

    /// The read asked for failed: the pane says so, and Retry asks again for a save that may have landed.
    pub(crate) fn read_failed(&mut self, why: String, cx: &mut Context<Self>) {
        if self.reading.take().is_some() {
            self.editing.failed(why);
            cx.notify();
        }
    }

    /// pocketd took the save as revision `rev`.
    pub(crate) fn saved(&mut self, rev: i64, cx: &mut Context<Self>) {
        self.editing.saved(rev);
        self.after_commit(cx);
    }

    fn after_commit(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        (self.shot, self.zoom_menu) = (None, false);
        cx.emit(EditorEvent::Saved(self.editing.rev()));
        self.follow_sync(cx);
    }

    pub(crate) fn conflicted(&mut self, cx: &mut Context<Self>) {
        self.editing.conflicted();
        cx.notify();
    }

    pub(crate) fn failed(&mut self, why: String, cx: &mut Context<Self>) {
        self.editing.failed(why);
        cx.notify();
    }

    /// No answer came for the save: it is read back to see whether it landed.
    pub(crate) fn lost(&mut self, cx: &mut Context<Self>) {
        self.editing.lost();
        self.reading = Some(Reading::Reconcile);
        cx.emit(EditorEvent::Read);
        cx.notify();
    }

    pub(crate) fn disconnected(&mut self, cx: &mut Context<Self>) {
        self.editing.disconnected();
        cx.notify();
    }

    /// pocketd says the content is at `rev` now; reads it unless a draft is waiting.
    pub(crate) fn content_changed(&mut self, rev: i64, cx: &mut Context<Self>) {
        if self.editing.changed(rev) {
            self.reading = Some(Reading::Reload);
            cx.emit(EditorEvent::Read);
        }
        cx.notify();
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(Reading::Reload);
        cx.emit(EditorEvent::Read);
        cx.notify();
    }

    /// The design as pocketd holds it, for whichever read was asked.
    pub(crate) fn document(&mut self, rev: i64, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let doc = Arc::new(bytes);
        match self.reading.take() {
            Some(Reading::Reconcile) => {
                let before = self.editing.rev();
                self.editing.reconcile(rev, doc);
                if self.editing.rev() != before {
                    self.after_commit(cx);
                }
            }
            Some(Reading::Reload) => {
                self.editing.reloaded(rev, doc);
                self.after_commit(cx);
            }
            None => {}
        }
        cx.notify();
    }

    pub(super) fn discard_draft(&mut self, cx: &mut Context<Self>) {
        self.editing.discard_draft();
        cx.notify();
    }

    pub(crate) fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.mode = mode;
            self.canvas.let_go();
            self.selected = None;
            self.show_page(cx);
        }
    }

    pub(crate) fn set_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.device = device;
        self.shot = None;
        if let Some(surface) = &self.surface {
            surface.set_device(device);
        }
        self.fit_device(device);
        self.follow_resized(cx);
        cx.notify();
    }

    pub(crate) fn toggle_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.viewing_source = !self.viewing_source || !web::design::SUPPORTED;
        if self.viewing_source {
            self.park();
            self.sync_source(window, cx);
        }
        cx.notify();
    }

    pub(super) fn sync_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.source_rev == Some(self.editing.rev()) {
            return;
        }
        let html = String::from_utf8_lossy(self.editing.doc()).into_owned();
        let shown = source::abbreviated(&html);
        self.source_shortened = source::shortened(&html, &shown);
        self.source.update(cx, |s, cx| s.set_value(shown, window, cx));
        self.source_rev = Some(self.editing.rev());
    }

    /// Writes the document to a file the user picks: exactly the saved bytes, or the draft's when `draft`.
    pub(super) fn export(&mut self, draft: bool, cx: &mut Context<Self>) {
        let bytes = if draft { self.editing.draft() } else { Some(self.editing.doc()) }.cloned();
        let Some(bytes) = bytes else { return };
        let directory = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
        let name = super::open::export_name(&self.title);
        let rx = cx.prompt_for_new_path(&directory, Some(&name));
        let (title, rev) = (self.title.clone(), self.editing.rev());
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let to = path.clone();
            let saved = cx.background_spawn(async move { std::fs::write(to, bytes.as_slice()) }).await;
            this.update(cx, |this, cx| {
                this.notice = Some(match saved {
                    Ok(()) if draft => format!("Exported your unsaved version of {title} to {}", path.display()),
                    Ok(()) => format!("Exported {title} (revision {rev}) to {}", path.display()),
                    Err(e) => format!("Couldn't export {title}: {e}"),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes a picture of the page for a capture of the window, which the native one can't be drawn into.
    pub(crate) fn snapshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = self.parent else { return };
        let (binding, doc, viewport) = (self.binding(), self.editing.doc().clone(), self.device.viewport());
        let mut request = web::design::CaptureRequest::new(viewport);
        request.pointer = self.pointed();
        request.selected = self.selected.as_ref().map(|s| s.pick.selector.clone());
        request.scale = self.percent().map_or(1., |p| f32::from(p) / 100.);
        cx.spawn_in(window, async move |this, cx| {
            let taken = web::design::capture(&parent, binding, &doc, request).await;
            this.update(cx, |e, cx| {
                e.shooting = false;
                match taken {
                    Ok(c) => e.shot = super::thumbs::image_of(&c.png, u32::MAX),
                    Err(why) => e.notice = Some(why.to_string()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether the page's picture has a place on the stage: the native page is not there, or is about to give way.
    fn wants_shot(&self) -> bool {
        self.capturing || self.zoom_menu || self.zoom_near
    }

    /// Whether the page is off the window for the zoom menu: once its picture is there to stand in, as a page off the
    /// window gives none.
    fn gives_way(&self) -> bool {
        self.zoom_menu && !self.shooting
    }

    /// Takes the picture that stands in for the page as it shows now: scrolled, and with its selection box or pointer.
    fn picture_page(&mut self, cx: &mut Context<Self>) {
        let Some(surface) = self.surface.clone().filter(|_| !self.capturing && self.shot.is_none() && !self.shooting) else { return };
        self.shooting = true;
        let of = (self.page_gen, self.device);
        cx.spawn(async move |this, cx| {
            let taken = surface.snapshot_with_overlays(PICTURE_WITHIN).await.ok();
            let picture = cx.background_spawn(async move { taken.and_then(|c| super::thumbs::image_of(&c.png, u32::MAX)) }).await;
            this.update(cx, |e, cx| {
                e.shooting = false;
                if e.wants_shot() && of == (e.page_gen, e.device) {
                    e.shot = picture;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn near_zoom(&mut self, near: bool, cx: &mut Context<Self>) {
        self.zoom_near = near;
        if near {
            self.picture_page(cx);
        } else {
            self.drop_shot();
        }
    }

    pub(crate) fn open_zoom_menu(&mut self, cx: &mut Context<Self>) {
        self.zoom_menu = true;
        self.picture_page(cx);
        cx.notify();
    }

    pub(super) fn close_zoom_menu(&mut self, cx: &mut Context<Self>) {
        self.zoom_menu = false;
        self.drop_shot();
        cx.notify();
    }

    fn drop_shot(&mut self) {
        if !self.wants_shot() {
            self.shot = None;
        }
    }

    /// Whether a save, a read or a picture is under way, for a capture to wait on.
    pub(crate) fn busy(&self) -> bool {
        self.editing.busy() || self.reading.is_some() || self.shooting || self.working > 0
    }

    /// In a capture, where native pages don't show in the window's picture, takes the page's picture once per revision, device, mode and
    /// size: what is drawn over the page keeps its own size whatever the page's.
    pub(crate) fn ensure_shot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(percent) = self.percent() else { return };
        let marked = self.pointed().map(|p| p.selector).or_else(|| self.selected.as_ref().map(|s| s.pick.selector.clone()));
        let wanted = (self.editing.rev(), self.device, self.mode, marked, percent);
        if !self.capturing || self.viewing_source || self.shot_of.as_ref() == Some(&wanted) || self.shooting {
            return;
        }
        self.shot_of = Some(wanted);
        self.shooting = true;
        self.snapshot(window, cx);
    }

    /// Picks `selector` as the page would, for a capture: its text and size are what the source says.
    pub(crate) fn pick_for_capture(&mut self, selector: &str, tag: &str, text: &str, font_px: f32, cx: &mut Context<Self>) {
        let pick = Pick {
            binding: self.binding(),
            selector: selector.into(),
            label: text.into(),
            tag: tag.into(),
            text: text.into(),
            truncated: false,
            font_px,
            bounds: web::design::Bounds { x: 0., y: 0., width: 100., height: 40. },
        };
        self.select(pick, cx);
    }

    pub(crate) fn color_for_capture(&mut self, color: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.choose(Action::Color, window, cx);
        self.type_value(color, window, cx);
    }

    pub(crate) fn type_value(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.value.update(cx, |v, cx| v.set_value(text.to_string(), window, cx));
    }
}

fn rejected(reject: Reject) -> &'static str {
    match reject {
        Reject::NotUnique | Reject::BadSelector => "That element can't be told apart in the design, so it can't be picked.",
        _ => "The design sent something the editor doesn't accept.",
    }
}

fn blocked_notice(blocked: &Blocked) -> String {
    match blocked {
        Blocked::Navigation(to) => format!("The design tried to open {to}. A design can't open links."),
        Blocked::Window(to) => format!("The design tried to open a window for {to}. It wasn't allowed."),
        Blocked::Download => "The design tried to download a file. It wasn't allowed.".into(),
    }
}
