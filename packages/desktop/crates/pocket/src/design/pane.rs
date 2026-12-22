//! Designs open as tabs beside the chat: the desktop's side of them, which owns the connection to pocketd and the composers.

use super::editor::{Editor, EditorEvent};
use super::thumbs::{self, Key};
use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use agents::design::{Design as Record, Pending};
use gpui_kit::*;
use workspace::tree::{Axis, Divider, Edge, Node, PaneId, Tree};
use workspace::{Place, Tab, Workspace};

pub(crate) type Slot = (String, String);

const PICK_OUTDATED: &str = "The element wasn't added: the design changed first. Pick it again.";

/// The host a design belongs to, as its tab and cache keys name it.
pub(super) fn host_of(record: &Record) -> String {
    if record.origin_host_id.is_empty() { "local".into() } else { record.origin_host_id.clone() }
}

fn design_slots(tabs: impl Iterator<Item = Tab>) -> Vec<Slot> {
    tabs.filter_map(|t| if let Tab::Design { host_id, design_id } = t { Some((host_id, design_id)) } else { None }).collect()
}

fn shown_designs(w: &Workspace) -> Vec<Slot> {
    design_slots(w.shown().into_iter().map(|(_, t)| t.clone()))
}

/// The design the chat works on: the focused one, else the one it `was` while that still shows, else the first shown.
pub(super) fn front_design(w: &Workspace, was: Option<&Slot>) -> Option<Slot> {
    let shown = shown_designs(w);
    let focused = design_slots(w.tree.focused().active().cloned().into_iter()).pop();
    focused.as_ref().into_iter().chain(was).find(|s| shown.contains(s)).cloned().or_else(|| shown.first().cloned())
}

/// Of the panes `(slot, has unsaved work)`, those no tab holds: `(gone, kept)`, a pane with work being kept.
fn unheld(panes: impl Iterator<Item = (Slot, bool)>, held: &[Slot]) -> (Vec<Slot>, Vec<Slot>) {
    let (mut gone, mut kept) = (Vec::new(), Vec::new());
    for (slot, work) in panes.filter(|(slot, _)| !held.contains(slot)) {
        if work { kept.push(slot) } else { gone.push(slot) }
    }
    (gone, kept)
}

/// The pane that fills the window when the chat button is pressed: the chat, if the design does now, else the design.
fn chat_toggle(zoomed: Option<PaneId>, design: PaneId, chat: PaneId) -> PaneId {
    if zoomed == Some(design) { chat } else { design }
}

const CHAT_SHARE: f32 = 0.36;
const DESIGN_MIN_W: f32 = 410.;

/// Panes the user already arranged keep theirs.
fn seat_beside_chat(tree: &mut Tree<Tab>, len: f32) {
    if !matches!(&tree.root, Node::Split { children, .. } if matches!(children[..], [Node::Pane(_), Node::Pane(_)])) {
        return;
    }
    let min_w = |p: &workspace::tree::Pane<Tab>| {
        let design = p.tabs.iter().any(|t| matches!(t, Tab::Design { .. }));
        if design { DESIGN_MIN_W } else { crate::panels::min_w(&Default::default(), p.id, true) }
    };
    tree.resize(&Divider { path: Vec::new(), i: 0 }, len * CHAT_SHARE, len, min_w);
}

/// Which pane fills a worktree's panels, and the one that does only because the panels are narrow.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Alone {
    zoomed: Option<PaneId>,
    forced: Option<PaneId>,
}

impl Alone {
    /// The user's own zoom stands at any width. When narrow, a pane that takes the focus takes the room too, and
    /// restoring the pane that has it leads back to `design`.
    fn fit(self, narrow: bool, focused: PaneId, design: PaneId) -> Self {
        match (narrow, self.zoomed, self.forced) {
            (true, None, Some(was)) if was != focused => Self { zoomed: Some(focused), forced: Some(focused) },
            (true, None, _) => Self { zoomed: Some(design), forced: Some(design) },
            (true, Some(_), _) => self,
            (false, zoomed, forced) => Self { zoomed: zoomed.filter(|_| zoomed != forced), forced: None },
        }
    }
}

/// Whether panels `width` wide can't hold a chat with its composer whole beside a design with its header whole; 0 is not laid out yet.
fn is_narrow(width: f32) -> bool {
    width > 0. && width < chat_min_w() + DESIGN_MIN_W
}

fn chat_min_w() -> f32 {
    crate::panels::min_w(&Default::default(), 0, true)
}

/// A split the panels are too narrow to show: the share the user gave its first pane, and the one shown for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    wanted: f32,
    shown: f32,
}

/// The share the first of two panes shows of `width`, for each to keep its least of `mins`, and what is held back for a
/// wider window. A `share` that isn't the one shown is the user's new choice.
fn seat(share: f32, held: Option<Held>, width: f32, mins: (f32, f32)) -> (f32, Option<Held>) {
    let wanted = held.filter(|h| (h.shown - share).abs() < 1e-4).map_or(share, |h| h.wanted);
    if width < mins.0 + mins.1 {
        return (share, held);
    }
    let shown = wanted.clamp(mins.0 / width, 1. - mins.1 / width);
    (shown, (shown != wanted).then_some(Held { wanted, shown }))
}

/// The first pane's share and both panes' least widths, when `chat` and `design` alone split the panels side by side.
fn beside(tree: &Tree<Tab>, chat: PaneId, design: PaneId) -> Option<(f32, (f32, f32))> {
    let Node::Split { axis: Axis::Row, sizes, children } = &tree.root else { return None };
    match &children[..] {
        [Node::Pane(a), Node::Pane(b)] if (a.id, b.id) == (chat, design) => Some((sizes[0], (chat_min_w(), DESIGN_MIN_W))),
        [Node::Pane(a), Node::Pane(b)] if (a.id, b.id) == (design, chat) => Some((sizes[0], (DESIGN_MIN_W, chat_min_w()))),
        _ => None,
    }
}

impl Desktop {
    /// Opens design `id` beside the chat: at once if it is already read, else once pocketd sends its document.
    pub(crate) fn open_design_tab(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.browsers.design.read(cx).editor_of(id);
        if let Some(slot) = held {
            return self.show_design_tab(&slot, window, cx);
        }
        match self.agents.design.get(id) {
            Some(ask) => {
                self.browsers.design.update(cx, |d, _| d.opening = Some(id.to_string()));
                self.outbox.local.design(&ask);
            }
            None => self.browsers.design.update(cx, |d, cx| d.said("Offline. The design can't be opened.", cx)),
        }
    }

    /// The design's document came: for a pane waiting on it, a read of one held, or a picture of it.
    pub(super) fn design_document(&mut self, request: &str, record: Record, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        let slot = (host_of(&record), record.id.clone());
        let design = self.browsers.design.clone();
        let held = design.read(cx).editors.get(&slot).cloned();
        let opening = design.read(cx).opening.as_deref() == Some(record.id.as_str());
        if let Some(editor) = &held {
            editor.update(cx, |e, cx| e.document(request, record.content_rev, bytes.clone(), cx));
        }
        if opening {
            design.update(cx, |d, _| d.opening = None);
            match held {
                Some(_) => self.show_design_tab(&slot, window, cx),
                None => self.adopt_design(&slot, &record, bytes.clone(), window, cx),
            }
        }
        let key = Key::new(&slot.0, &slot.1, record.content_rev);
        if design.update(cx, |d, _| d.thumbs.arrived(&key)) {
            self.picture(key, bytes, window, cx);
        }
    }

    fn adopt_design(&mut self, slot: &Slot, record: &Record, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        let project = record.project_id.as_ref().and_then(|p| self.design_names().get(p).cloned());
        let editor = cx.new(|cx| Editor::new(slot.0.clone(), record, bytes, project, window, cx));
        let key = slot.clone();
        let events = cx.subscribe_in(&editor, window, move |this, _, ev: &EditorEvent, window, cx| this.on_editor_event(&key, ev, window, cx));
        let key = slot.clone();
        let redrawn = cx.observe(&cx.entity(), move |this, _, cx| this.fit_design(&key, cx));
        let sub = Subscription::join(events, redrawn);
        self.browsers.design.update(cx, |d, _| {
            d.editors.insert(slot.clone(), editor);
            d.editor_subs.insert(slot.clone(), sub);
        });
        self.show_design_tab(slot, window, cx);
    }

    fn show_design_tab(&mut self, slot: &Slot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else {
            return self.browsers.design.update(cx, |d, cx| d.said("Open a project first: a design opens beside its chat.", cx));
        };
        if self.screen != Screen::Sessions {
            self.go_to_screen(Screen::Sessions, window, cx);
        }
        let (host, id) = slot.clone();
        let across = self.panels.read(cx).bounds.w;
        let opened = self.workspace(&tree, cx, |w| {
            let at = w.term_pane();
            let alone = w.tree.panes().len() == 1;
            w.open_design(&host, &id, Place::Split(at, Edge::Right));
            if alone && w.tree.panes().len() == 2 {
                seat_beside_chat(&mut w.tree, across);
            }
            let (pane, _) = w.design_tab(&host, &id)?;
            w.tree.focus(pane);
            Some(pane)
        });
        self.fit_design(slot, cx);
        if opened.is_some() {
            if let Some(agent) = self.design_chat(cx) {
                self.design_bind_beside(slot, &agent, cx);
            }
            let focus = self.browsers.design.read(cx).editors.get(slot).map(|e| e.read(cx).focus.clone());
            if let Some(focus) = focus {
                window.focus(&focus, cx);
            }
            self.save_soon(cx);
        }
        cx.notify();
    }

    pub(crate) fn focus_design(&mut self, host: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.browsers.design.read(cx).editors.get(&(host.to_string(), id.to_string())).cloned();
        match editor.map(|e| e.read(cx).focus.clone()) {
            Some(focus) => window.focus(&focus, cx),
            None => window.focus(&self.root, cx),
        }
    }

    pub(crate) fn design_label(&self, host: &str, id: &str, cx: &App) -> String {
        let design = self.browsers.design.read(cx);
        design.editors.get(&(host.to_string(), id.to_string())).map_or_else(|| "Design".to_string(), |e| e.read(cx).title.clone())
    }

    pub(crate) fn design_pane(&mut self, host: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let slot = (host.to_string(), id.to_string());
        let Some(editor) = self.browsers.design.read(cx).editors.get(&slot).cloned() else {
            return div().flex_1().flex().items_center().justify_center().text_color(theme::TEXT_3).child("This design isn't open. Open it from Designs.");
        };
        let covered = self.covers_pages(cx) || !self.toasts.read(cx).covering().is_empty();
        let capturing = self.capturing;
        let pick_wait = self.pick_wait(id, cx);
        editor.update(cx, |e, cx| {
            (e.covered, e.capturing, e.pick_wait) = (covered, capturing, pick_wait);
            e.ensure_shot(window, cx);
        });
        div().flex_1().min_h_0().min_w_0().flex().flex_col().child(editor)
    }

    pub(crate) fn design_strip(&mut self, host: &str, id: &str, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.browsers.design.read(cx).editors.get(&(host.to_string(), id.to_string())).cloned()?;
        let narrow = is_narrow(self.panels.read(cx).bounds.w);
        Some(editor.update(cx, |e, cx| e.controls(narrow, cx)).into_any_element())
    }

    fn on_editor_event(&mut self, slot: &Slot, ev: &EditorEvent, window: &mut Window, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        match ev {
            EditorEvent::Save(save) => {
                let editor = design.read(cx).editors.get(slot).cloned();
                match self.agents.design.save(&slot.1, save.expected_rev, save.document.to_vec()) {
                    Some(ask) => self.outbox.local.design(&ask),
                    None => {
                        if let Some(editor) = editor {
                            editor.update(cx, |e, cx| e.disconnected(cx));
                        }
                    }
                }
            }
            EditorEvent::Read => {
                if let Some(ask) = self.agents.design.get(&slot.1) {
                    self.outbox.local.design(&ask);
                    if let Some(editor) = design.read(cx).editors.get(slot).cloned() {
                        editor.update(cx, |e, _| e.read_sent(ask.request));
                    }
                }
            }
            EditorEvent::Pick(element) => self.pick_design_into_chat(slot, element.clone(), cx),
            EditorEvent::Saved(rev) => {
                design.update(cx, |d, cx| {
                    d.thumbs.forget(&slot.0, &slot.1);
                    cx.notify();
                });
                self.retire_chips(slot, *rev, cx);
            }
            EditorEvent::Library => self.resume_design(window, cx),
            EditorEvent::Project => {
                let project = self.agents.design.design(&slot.1).and_then(|d| d.project_id.clone());
                self.open_design(project.map(|p| vec![p]), window, cx);
            }
            EditorEvent::Chat => self.toggle_design_chat(slot, cx),
        }
        cx.notify();
    }

    /// The picked element goes to the chat a quote would go to, bound to the host, design and revision.
    fn pick_design_into_chat(&mut self, slot: &Slot, element: web::Element, cx: &mut Context<Self>) {
        if self.agents.observe_only() {
            return;
        }
        let choices = self.chat_choices(cx);
        let target = self.chat_target(&choices, cx);
        let editor = self.browsers.design.read(cx).editors.get(slot).cloned();
        let Some(agent) = target.filter(|t| self.agents.get(t).is_some()) else {
            if let Some(editor) = editor {
                editor.update(cx, |e, cx| {
                    e.notice = Some("No chat here to send the element to. You can still edit it.".into());
                    cx.notify();
                });
            }
            return;
        };
        self.design_bind_beside(slot, &agent, cx);
        let now = if self.takes_no_binds() { Some(element) } else { self.browsers.design.update(cx, |d, _| d.agent.binds.pick(&agent, &slot.1, element)) };
        self.give_picks(&agent, now.into_iter().collect(), cx);
    }

    /// A revision landed: chips picked in older ones of this design name a document that is gone, whether or not its pane is open.
    fn retire_chips(&mut self, slot: &Slot, rev: i64, cx: &mut Context<Self>) {
        let latest = |host: &str, design: &str| (host == slot.0 && design == slot.1).then_some(rev);
        let dropped = self.browsers.design.update(cx, |d, _| d.agent.binds.retire(latest));
        self.chats.composer.update(cx, |c, cx| c.edit_drafts(cx, |d| super::chip::retire(&mut d.elements, latest)));
        self.picks_dropped(&dropped, PICK_OUTDATED, cx);
    }

    fn toggle_design_focus(&mut self, slot: &Slot, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else { return };
        let (host, id) = slot.clone();
        self.workspace(&tree, cx, |w| {
            if let Some((pane, _)) = w.design_tab(&host, &id) {
                w.tree.focus(pane);
                w.tree.toggle_zoom();
            }
        });
    }

    fn toggle_design_chat(&mut self, slot: &Slot, cx: &mut Context<Self>) {
        let Some(tree) = self.place(cx) else { return };
        let (host, id) = slot.clone();
        let shown = self.workspace(&tree, cx, |w| {
            let (design, _) = w.design_tab(&host, &id)?;
            let chat = w.term_pane();
            if chat == design {
                return None;
            }
            let shown = chat_toggle(w.tree.zoomed, design, chat);
            (w.tree.zoomed, w.tree.focused) = (Some(shown), shown);
            Some(shown)
        });
        if let (Some(shown), Some(editor)) = (shown, self.browsers.design.read(cx).editors.get(slot).cloned()) {
            editor.update(cx, |e, _| e.forced.insert(tree, shown));
        }
    }

    /// The panels were laid out at another width than `was`.
    pub(crate) fn fit_designs(&mut self, was: f32, cx: &mut Context<Self>) {
        let slots: Vec<_> = self.browsers.design.read(cx).editors.keys().cloned().collect();
        for slot in slots {
            self.fit_design(&slot, cx);
        }
        if is_narrow(was) != is_narrow(self.panels.read(cx).bounds.w) {
            cx.notify();
        }
    }

    /// Shows the design or the chat alone while the panels are narrow, and both again once they aren't, neither under its
    /// least width.
    fn fit_design(&mut self, slot: &Slot, cx: &mut Context<Self>) {
        let Some(tree) = self.session_tree(cx) else { return };
        let Some(editor) = self.browsers.design.read(cx).editors.get(slot).cloned() else { return };
        let (workspaces, width) = (self.workspaces.clone(), self.panels.read(cx).bounds.w);
        let (now, focused, design, pair) = {
            let Some(w) = workspaces.read(cx).get(&tree) else { return };
            let Some((design, i)) = w.design_tab(&slot.0, &slot.1) else { return };
            if w.tree.panes().len() < 2 || w.tree.pane(design).is_none_or(|p| p.active != i) {
                return;
            }
            let forced = editor.read(cx).forced.get(&tree).copied();
            (Alone { zoomed: w.tree.zoomed, forced }, w.tree.focused, design, beside(&w.tree, w.term_pane(), design))
        };
        let next = now.fit(is_narrow(width), focused, design);
        let held = editor.read(cx).held.get(&tree).copied();
        let seated = pair.map(|(share, mins)| (share, seat(share, held, width, mins)));
        let moved = seated.filter(|(share, (shown, _))| shown != share).map(|(_, (shown, _))| shown);
        if next == now && moved.is_none() && seated.is_none_or(|(_, (_, h))| h == held) {
            return;
        }
        workspaces.update(cx, |all, _| {
            let Some(w) = all.get_mut(&tree) else { return };
            if next != now {
                w.tree.zoomed = next.zoomed;
                w.tree.focused = next.zoomed.unwrap_or(focused);
            }
            if let (Some(shown), Node::Split { sizes, .. }) = (moved, &mut w.tree.root) {
                *sizes = vec![shown, 1. - shown];
            }
        });
        editor.update(cx, |e, _| {
            match seated.and_then(|(_, (_, held))| held) {
                Some(held) => _ = e.held.insert(tree.clone(), held),
                None => _ = e.held.remove(&tree),
            }
            match next.forced {
                Some(pane) => _ = e.forced.insert(tree, pane),
                None => _ = e.forced.remove(&tree),
            }
        });
        cx.notify();
    }

    /// Parks the pages of designs whose tab isn't on screen: a native page draws over everything, so it is taken off the window.
    pub(crate) fn park_design_pages(&self, covered: bool, previewing: bool, cx: &App) {
        let shown = match self.session_tree(cx).and_then(|t| self.workspaces.read(cx).get(&t)) {
            _ if previewing => Vec::new(),
            Some(w) if !covered => shown_designs(w),
            _ => Vec::new(),
        };
        for (slot, editor) in &self.browsers.design.read(cx).editors {
            if !shown.contains(slot) {
                editor.read(cx).park();
            }
        }
    }

    pub(crate) fn presented_designs(&self, cx: &App) -> Vec<Slot> {
        self.session_tree(cx).and_then(|t| self.workspaces.read(cx).get(&t)).map_or_else(Vec::new, shown_designs)
    }

    /// The designs some tab holds, shown or not.
    pub(crate) fn held_designs(&self, cx: &App) -> Vec<Slot> {
        design_slots(self.workspaces.read(cx).values().flat_map(|w| w.tops()).flat_map(|t| t.panes()).flat_map(|p| p.tabs.clone()))
    }

    /// Drops the panes of designs no tab holds, once nothing is waiting in them: an unsaved draft outlives its tab.
    ///
    /// Runs every frame because tabs close from many places, and a draft's last save also frees its pane.
    pub(crate) fn prune_designs(&mut self, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        if design.read(cx).editors.is_empty() {
            return;
        }
        let held = self.held_designs(cx);
        let panes: Vec<_> = design.read(cx).editors.iter().map(|(slot, e)| (slot.clone(), e.read(cx).has_work())).collect();
        let (gone, kept) = unheld(panes.into_iter(), &held);
        for slot in kept {
            if let Some(editor) = design.read(cx).editors.get(&slot).cloned() {
                editor.update(cx, |e, cx| e.follow_clear(cx));
            }
        }
        if gone.is_empty() {
            return;
        }
        design.update(cx, |d, _| {
            for slot in &gone {
                d.editors.remove(slot);
                d.editor_subs.remove(slot);
            }
        });
    }

    /// Sends what the library shows now for a picture, a couple at a time.
    pub(crate) fn drive_thumbs(&mut self, cx: &mut Context<Self>) {
        if !self.agents.design.online() || !web::design::SUPPORTED {
            return;
        }
        let design = self.browsers.design.clone();
        let wanted = design.read(cx).wanted.clone();
        let start = design.update(cx, |d, _| d.thumbs.want(wanted));
        for key in start {
            match self.agents.design.get(&key.design) {
                Some(ask) => self.outbox.local.design(&ask),
                None => design.update(cx, |d, _| d.thumbs.cancel(&key)),
            }
        }
    }

    fn picture(&mut self, key: Key, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parent) = web::Parent::of(&*window) else { return self.browsers.design.update(cx, |d, _| d.thumbs.done(&key, None)) };
        let binding = web::design::Binding { host_id: key.host.clone(), design_id: key.design.clone(), content_rev: key.rev.max(0) as u64 };
        let request = web::design::CaptureRequest::new(web::design::Viewport { width: thumbs::VIEWPORT.0, height: thumbs::VIEWPORT.1 });
        cx.spawn_in(window, async move |this, cx| {
            let shot = web::design::capture(&parent, binding, &bytes, request).await;
            let image = match shot {
                Ok(c) => cx.background_spawn(async move { thumbs::image_of(&c.png, thumbs::WIDTH) }).await,
                Err(_) => None,
            };
            this.update(cx, |d, cx| {
                d.browsers.design.update(cx, |p, cx| {
                    p.thumbs.done(&key, image);
                    cx.notify();
                });
                d.drive_thumbs(cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn design_saved(&mut self, pending: &Pending, outcome: Result<i64, (agents::design::Code, String)>, cx: &mut Context<Self>) {
        let Pending::Save { design_id, expected_rev, .. } = pending else { return };
        let Some(editor) = self.browsers.design.read(cx).editor_of(design_id).and_then(|s| self.browsers.design.read(cx).editors.get(&s).cloned()) else {
            return;
        };
        editor.update(cx, |e, cx| match outcome {
            Ok(rev) => e.saved(rev.max(expected_rev + 1), cx),
            Err((agents::design::Code::Conflict, _)) => e.conflicted(cx),
            Err((agents::design::Code::TooLarge, _)) => e.failed("The design would be over 512 KiB.".into(), cx),
            Err((_, why)) => e.failed(why, cx),
        });
    }

    /// A save's outcome is unknown: the connection dropped, so the pane reads the design back.
    pub(super) fn design_save_lost(&mut self, pending: &Pending, cx: &mut Context<Self>) {
        let Pending::Save { design_id, .. } = pending else { return };
        if let Some(editor) = self.browsers.design.read(cx).editor_of(design_id).and_then(|s| self.browsers.design.read(cx).editors.get(&s).cloned()) {
            editor.update(cx, |e, cx| e.lost(cx));
        }
    }

    /// A design's content moved on pocketd: the pane reads it again unless it has a draft, and pictures of it are stale.
    pub(super) fn design_content_changed(&mut self, id: &str, rev: i64, cx: &mut Context<Self>) {
        let design = self.browsers.design.clone();
        if let Some(slot) = design.read(cx).editor_of(id)
            && let Some(editor) = design.read(cx).editors.get(&slot).cloned()
        {
            editor.update(cx, |e, cx| e.content_changed(rev, cx));
        }
        let slot = design.read(cx).slot_of(id);
        design.update(cx, |d, cx| {
            if let Some(slot) = &slot {
                d.thumbs.forget(&slot.0, &slot.1);
            }
            cx.notify();
        });
        if let Some(slot) = slot {
            self.retire_chips(&slot, rev, cx);
        }
    }

    /// The catalog was read again (after a reconnect): open panes behind it read the newer content.
    pub(super) fn design_catch_up(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<_> = self.browsers.design.read(cx).editors.values().cloned().collect();
        for editor in editors {
            let id = editor.read(cx).design_id.clone();
            if let Some(rev) = self.agents.design.design(&id).map(|d| d.content_rev) {
                editor.update(cx, |e, cx| e.content_changed(rev, cx));
            }
        }
        let catalog = &self.agents.design;
        let latest = |host: &str, design: &str| catalog.design(design).filter(|r| host_of(r) == host).map(|r| r.content_rev);
        let dropped = self.browsers.design.update(cx, |d, _| d.agent.binds.retire(latest));
        self.chats.composer.update(cx, |c, cx| c.edit_drafts(cx, |d| super::chip::retire(&mut d.elements, latest)));
        self.picks_dropped(&dropped, PICK_OUTDATED, cx);
    }

    /// The connection came or went: panes with something unsaved say so, and read back what an unknown save did.
    pub(crate) fn design_link(&mut self, online: bool, cx: &mut Context<Self>) {
        if !online {
            self.design_agent_down(cx);
        }
        let editors: Vec<_> = self.browsers.design.read(cx).editors.values().cloned().collect();
        for editor in editors {
            editor.update(cx, |e, cx| e.link(online, cx));
        }
    }
}

impl Desktop {
    /// Runs `f` on the open pane of design `id`, for a capture to stage a state the way a hand would.
    pub(crate) fn capture_editor(&mut self, id: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut Editor, &mut Context<Editor>)) {
        let editor = self.browsers.design.read(cx).editor_of(id).and_then(|s| self.browsers.design.read(cx).editors.get(&s).cloned());
        if let Some(editor) = editor {
            editor.update(cx, f);
        }
    }

    pub(crate) fn capture_design_focus(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(slot) = self.browsers.design.read(cx).editor_of(id) {
            self.toggle_design_focus(&slot, cx);
        }
    }

    /// Whether the designs have nothing under way: no document asked for, no save, read or picture in flight.
    pub(crate) fn design_idle(&self, cx: &App) -> bool {
        let d = self.browsers.design.read(cx);
        d.opening.is_none() && d.thumbs.idle() && d.editors.values().all(|e| !e.read(cx).busy())
    }
}

#[cfg(test)]
mod tests {
    use super::{Alone, DESIGN_MIN_W, Held, Slot, chat_toggle, design_slots, front_design, is_narrow, seat, seat_beside_chat, shown_designs, unheld};
    use workspace::Tab;
    use workspace::tree::{Edge, Tree, UNIT};

    fn slot(id: &str) -> Slot {
        ("local".into(), id.into())
    }

    fn design(id: &str) -> Tab {
        Tab::Design { host_id: "local".into(), design_id: id.into() }
    }

    #[test]
    fn a_design_behind_another_tab_or_pane_is_not_shown() {
        let mut w = workspace::Workspace::default();
        w.open_term("chat".into(), workspace::Place::Pane(None));
        let chat = w.term_pane();
        w.open_design("local", "a", workspace::Place::Split(chat, Edge::Right));
        assert_eq!(shown_designs(&w), [slot("a")]);
        w.tree.zoomed = Some(chat);
        assert_eq!(shown_designs(&w), [], "the chat fills the panels");
        w.tree.zoomed = None;
        let (pane, _) = w.design_tab("local", "a").unwrap();
        w.open_design("local", "b", workspace::Place::Pane(Some(pane)));
        assert_eq!(shown_designs(&w), [slot("b")]);
    }

    #[test]
    fn the_design_in_front_follows_the_tab_picked_and_the_one_a_closed_tab_reveals() {
        let mut w = workspace::Workspace::default();
        w.open_term("chat".into(), workspace::Place::Pane(None));
        let chat = w.term_pane();
        assert_eq!(front_design(&w, None), None);
        w.open_design("local", "a", workspace::Place::Split(chat, Edge::Right));
        let (pane, a) = w.design_tab("local", "a").unwrap();
        w.open_design("local", "b", workspace::Place::Pane(Some(pane)));
        assert_eq!(front_design(&w, Some(&slot("a"))), Some(slot("b")));
        w.tree.select(pane, a);
        assert_eq!(front_design(&w, Some(&slot("b"))), Some(slot("a")));
        let (_, b) = w.design_tab("local", "b").unwrap();
        w.tree.select(pane, b);
        w.tree.take(pane, b);
        w.tree.focus(chat);
        assert_eq!(front_design(&w, Some(&slot("b"))), Some(slot("a")));
    }

    #[test]
    fn with_two_designs_side_by_side_typing_in_the_chat_keeps_the_one_last_focused() {
        let mut w = workspace::Workspace::default();
        w.open_term("chat".into(), workspace::Place::Pane(None));
        let chat = w.term_pane();
        w.open_design("local", "a", workspace::Place::Split(chat, Edge::Right));
        let (pane, _) = w.design_tab("local", "a").unwrap();
        w.open_design("local", "b", workspace::Place::Split(pane, Edge::Right));
        w.tree.focus(chat);
        for id in ["a", "b"] {
            assert_eq!(front_design(&w, Some(&slot(id))), Some(slot(id)));
        }
    }

    fn chat_and_design() -> Tree<Tab> {
        let mut tree = Tree::default();
        let chat = tree.focused;
        tree.push(chat, Tab::Term("chat".into()));
        tree.split(chat, Edge::Right, design("a"));
        tree
    }

    const CHAT: u64 = 1;
    const DESIGN: u64 = 2;
    const OTHER: u64 = 3;

    fn alone(zoomed: Option<u64>, forced: Option<u64>) -> Alone {
        Alone { zoomed, forced }
    }

    #[test]
    fn panels_are_narrow_until_the_chat_and_the_design_both_have_their_least_width() {
        let least = crate::panels::min_w(&Default::default(), CHAT, true) + DESIGN_MIN_W;
        assert_eq!([570., least - 1., least, 1100.].map(is_narrow), [true, true, false, false]);
        assert!(!is_narrow(0.), "not laid out yet");
    }

    #[test]
    fn a_split_too_wide_for_the_panels_keeps_both_panes_whole_and_comes_back_when_they_widen() {
        let mins = (400., 410.);
        let (shown, held) = seat(0.36, None, 880., mins);
        assert_eq!((shown * 880.).round(), 400.);
        assert_eq!(seat(shown, held, 880., mins), (shown, held), "it settles");
        assert_eq!(seat(shown, held, 1400., mins), (0.36, None));
        assert_eq!(seat(shown, held, 700., mins), (shown, held), "one pane shows alone, and the choice is kept");
        assert_eq!((seat(0.9, None, 1000., mins).0 * 1000.).round(), 590., "the design keeps its least too");
    }

    #[test]
    fn a_divider_the_user_drags_replaces_the_split_held_for_them() {
        let held = Some(Held { wanted: 0.36, shown: 0.45 });
        assert_eq!(seat(0.5, held, 880., (400., 410.)), (0.5, None));
        assert_eq!(seat(0.5, None, 1400., (400., 410.)), (0.5, None));
    }

    #[test]
    fn a_window_made_narrow_shows_the_design_alone_and_the_split_again_when_there_is_room() {
        let narrow = Alone::default().fit(true, CHAT, DESIGN);
        assert_eq!(narrow, alone(Some(DESIGN), Some(DESIGN)));
        assert_eq!(narrow.fit(true, DESIGN, DESIGN), narrow, "it settles");
        assert_eq!(narrow.fit(false, DESIGN, DESIGN), Alone::default());
        let chat = alone(Some(CHAT), Some(CHAT));
        assert_eq!(chat.fit(false, CHAT, DESIGN), Alone::default(), "after Show chat too");
    }

    #[test]
    fn a_pane_the_user_expanded_stays_expanded_through_a_narrow_window() {
        let own = alone(Some(CHAT), None);
        assert_eq!(own.fit(true, CHAT, DESIGN), own);
        assert_eq!(own.fit(false, CHAT, DESIGN), own);
    }

    #[test]
    fn in_a_narrow_window_a_newly_focused_pane_takes_the_room_and_restoring_it_shows_the_design() {
        let opened = alone(None, Some(DESIGN)).fit(true, OTHER, DESIGN);
        assert_eq!(opened, alone(Some(OTHER), Some(OTHER)));
        assert_eq!(alone(None, Some(OTHER)).fit(true, OTHER, DESIGN), alone(Some(DESIGN), Some(DESIGN)));
    }

    fn widths(tree: &Tree<Tab>, len: f32) -> Vec<f32> {
        tree.layout(UNIT).iter().map(|(_, r)| (r.w * len).round()).collect()
    }

    #[test]
    fn a_design_opened_beside_the_only_chat_takes_most_of_the_width() {
        let mut tree = chat_and_design();
        seat_beside_chat(&mut tree, 1500.);
        assert_eq!(widths(&tree, 1500.), [540., 960.]);
        let mut tree = chat_and_design();
        seat_beside_chat(&mut tree, 1000.);
        assert_eq!(widths(&tree, 1000.), [400., 600.], "the chat keeps its minimum");
    }

    #[test]
    fn panes_the_user_arranged_keep_their_sizes_when_a_design_joins_them() {
        let mut tree = chat_and_design();
        let last = tree.focused;
        tree.split(last, Edge::Bottom, design("b"));
        let before = widths(&tree, 1500.);
        seat_beside_chat(&mut tree, 1500.);
        assert_eq!(widths(&tree, 1500.), before);
    }

    #[test]
    fn a_pane_a_tab_holds_is_neither_dropped_nor_cleared() {
        let (gone, kept) = unheld([(slot("a"), false), (slot("b"), true)].into_iter(), &[slot("a"), slot("b")]);
        assert!(gone.is_empty() && kept.is_empty());
    }

    #[test]
    fn a_pane_no_tab_holds_goes_unless_it_has_unsaved_work() {
        let panes = [(slot("a"), false), (slot("b"), true), (slot("c"), false), (slot("d"), false)];
        let (gone, kept) = unheld(panes.into_iter(), &[slot("d")]);
        assert_eq!(gone, [slot("a"), slot("c")]);
        assert_eq!(kept, [slot("b")]);
    }

    #[test]
    fn the_same_design_on_another_host_is_another_pane() {
        let (gone, _) = unheld([(("h2".to_string(), "a".to_string()), false)].into_iter(), &[slot("a")]);
        assert_eq!(gone.len(), 1);
    }

    #[test]
    fn the_chat_button_swaps_between_the_design_and_the_chat() {
        assert_eq!(chat_toggle(Some(2), 2, 1), 1);
        assert_eq!(chat_toggle(Some(1), 2, 1), 2);
        assert_eq!(chat_toggle(None, 2, 1), 2);
        assert_eq!(chat_toggle(Some(7), 2, 1), 2);
    }

    #[test]
    fn only_design_tabs_name_a_slot() {
        let tabs = [Tab::Design { host_id: "local".into(), design_id: "a".into() }, Tab::Design { host_id: "h".into(), design_id: "b".into() }];
        assert_eq!(design_slots(tabs.into_iter()), [slot("a"), ("h".to_string(), "b".to_string())]);
    }
}
