pub(crate) mod ask;
#[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
mod control;
mod halo;
mod pick;
mod simulator;
pub(crate) mod surface;
mod swap;
pub(crate) mod view;

use crate::actions::NewBrowser;
use crate::desktop::Desktop;
use crate::desktop::chrome::{Confirm, Overlay, Screen};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::*;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
pub(crate) use surface::Surface;
use workspace::tree::PaneId;
use workspace::{Place, Tab};

pub(crate) const CONTEXT: &str = "Browser";

#[derive(Default)]
pub(crate) struct Browser {
    #[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
    driver: Option<control::Driver>,
    /// Built on the first load, so an empty tab costs no WebKit process.
    pub(crate) page: Option<Rc<Surface>>,
    pub(crate) url: String,
    pub(crate) title: String,
    pub(crate) loading: bool,
    /// What the page showed when a tab was picked up; drawn in its place while the page is parked for the drag.
    pub(crate) shot: Option<Arc<RenderImage>>,
    swap: swap::Swap,
    /// Whether a click on the page picks the element under it for a chat.
    pub(crate) picking: bool,
    /// The agent whose chat took this page's last pick; its elements of this page show as badges while picking.
    pub(crate) picked_into: Option<String>,
    /// Whether this is the Simulator's tab, showing pocketd's page without the address bar.
    pub(crate) sim: bool,
    /// Whether the Simulator's tab shows the page, with its inspector and setup, rather than the native screen.
    pub(crate) inspect: bool,
    /// What the page waits on the user for, shown over it in the tab.
    pub(crate) asking: Option<ask::Asking>,
    /// Counts the questions, so the sheet knows a new one.
    pub(crate) asked: u64,
    /// The right-click menu open over the page.
    pub(crate) menu: Option<web::Menu>,
    /// The host whose `localhost` the page is; none for this machine's. Fixed for the tab's life.
    pub(crate) reach: Option<web::Reach>,
    /// Whether the page preview holds the tab, read as each event is sent: one sent before the tab moves to the
    /// workspace keeps the preview's rules.
    pub(crate) previewing: Rc<Cell<bool>>,
    // Read at emission time, before a queued popup can race Stop.
    controlled: Rc<Cell<bool>>,
    /// Whether the page keeps a profile of its own, as a page an agent wrote does; fixed once the page is built.
    pub(crate) private: bool,
}

impl Browser {
    /// Whether an agent's glow lights the page.
    fn glowing(&self) -> bool {
        #[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
        return self.page.as_ref().is_some_and(|p| p.glowing());
        #[cfg(not(any(feature = "cef", target_os = "windows", target_os = "macos")))]
        false
    }

    fn driven(&self) -> bool {
        #[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
        return self.driver.is_some();
        #[cfg(not(any(feature = "cef", target_os = "windows", target_os = "macos")))]
        false
    }

    /// What the pill over a page an agent drives posted: Take over, Hand back or Stop. Any page could post one, so
    /// Hand back counts only after the user's own press, and the other two only take the page from the agent.
    fn steered(&mut self, body: &str) -> bool {
        #[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
        if let Some(page) = self.page.as_ref().filter(|_| self.driver.is_some()) {
            match body {
                "zoes:take" => page.take_over(),
                "zoes:handback" => {
                    page.hand_back();
                }
                "zoes:stop" => self.stop_driver(),
                _ => return false,
            }
            return true;
        }
        let _ = body;
        false
    }

    /// The user typed `url` in the address bar. The agent goes along to any page it could open itself.
    fn user_goes(&mut self, _url: &str) {
        #[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
        if self.driver.as_ref().is_some_and(|d| !d.follows(_url)) {
            self.stop_driver();
        }
    }

    #[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
    fn stop_driver(&mut self) {
        self.controlled.set(false);
        self.driver = None;
    }

    pub(crate) fn label(&self) -> &str {
        if self.sim {
            return "Simulator";
        }
        [self.title.as_str(), web::host(&self.url)].into_iter().find(|t| !t.is_empty()).unwrap_or("New tab")
    }
}

pub struct Browsers {
    pub(crate) tabs: HashMap<u64, Browser>,
    next: u64,
    panes: HashMap<PaneId, view::Slot>,
    /// Held while the page has the keys, so GPUI's keymap still sees ⌘-keys in the "Browser" context.
    pub(crate) focus: FocusHandle,
    /// The tabs whose pages may be placed: a page draws over GPUI, so it is parked under any menu or sheet.
    pub(crate) shown: HashSet<u64>,
    events: UnboundedSender<(u64, web::Event, bool)>,
    shots: UnboundedSender<(u64, Option<Vec<u8>>)>,
    /// The Simulator's page, once pocketd has given it.
    sim_url: Option<String>,
    /// The Simulator's tabs drawn natively, by tab.
    screens: HashMap<u64, (Entity<simulator::canvas_view::SimCanvas>, FocusHandle, Subscription)>,
    /// Whether GPUI content covered the panes at the last sync, so a new cover is seen as it begins.
    covered: bool,
    /// Whether a toast parked the pages under it at the last sync, seen apart from `covered` so a cover over a toast still begins.
    toasted: bool,
    /// The page preview, whose page a tab no workspace holds draws.
    pub(crate) preview: crate::page_preview::PagePreview,
    pub(crate) design: Entity<crate::design::Design>,
}

impl Browsers {
    pub fn new(window: &mut Window, cx: &mut Context<Desktop>) -> Self {
        let (events, mut rx) = unbounded();
        cx.spawn_in(window, async move |this, cx| {
            while let Some((id, ev, previewed)) = rx.next().await {
                if this.update_in(cx, |d: &mut Desktop, window, cx| d.on_page(id, ev, previewed, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (shots, mut shots_rx) = unbounded::<(u64, Option<Vec<u8>>)>();
        cx.spawn_in(window, async move |this, cx| {
            while let Some((id, tiff)) = shots_rx.next().await {
                let image = cx.background_spawn(async move { tiff.and_then(|t| shot(&t)) }).await;
                let applied = this.update_in(cx, |d: &mut Desktop, window, cx| {
                    // Kept only while a tab is held or a cover is up: one landing later would cover the live page.
                    if (d.panels.read(cx).holding() || d.browsers.covered || d.browsers.toasted)
                        && let Some(b) = d.browsers.tabs.get_mut(&id)
                    {
                        b.swap.answered(image.is_some());
                        if let Some(old) = std::mem::replace(&mut b.shot, image) {
                            window.drop_image(old).ok();
                        }
                        cx.notify();
                    }
                });
                if applied.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            tabs: HashMap::new(),
            next: 0,
            panes: HashMap::new(),
            focus: cx.focus_handle(),
            shown: HashSet::new(),
            events,
            shots,
            sim_url: None,
            screens: HashMap::new(),
            covered: false,
            toasted: false,
            preview: Default::default(),
            design: cx.new(|cx| crate::design::Design::new(window, cx)),
        }
    }

    pub(crate) fn open(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        self.tabs.insert(id, Browser::default());
        id
    }

    /// Drops the tabs no workspace or preview holds any more, and parks every page but `shown`'s.
    fn show(&mut self, shown: &[u64], live: &HashSet<u64>) {
        let preview = self.preview.tab;
        self.tabs.retain(|id, _| live.contains(id) || preview == Some(*id));
        for (_, b) in self.tabs.iter().filter(|(id, _)| !shown.contains(id)) {
            if let Some(page) = &b.page {
                page.park();
            }
        }
        self.shown = shown.iter().copied().collect();
    }

    /// Steps each page's swap for its picture; returns the pages that stay up meanwhile.
    fn step_swaps(&mut self, now: Instant) -> HashSet<u64> {
        self.tabs.iter_mut().filter_map(|(id, b)| b.swap.step(now).then_some(*id)).collect()
    }

    fn page(&self, id: u64) -> Option<&Surface> {
        self.tabs.get(&id).filter(|_| self.shown.contains(&id))?.page.as_deref()
    }

    pub fn retain_panes(&mut self, panes: &[PaneId]) {
        self.panes.retain(|p, _| panes.contains(p));
    }
}

impl Desktop {
    pub(crate) fn web_tab(&mut self, pane: PaneId, cx: &App) -> Option<u64> {
        self.session_tree(cx)?;
        match self.pane_tab(pane, cx)? {
            Tab::Web(id) => Some(id),
            _ => None,
        }
    }

    fn focused_page(&mut self, cx: &App) -> Option<&Surface> {
        let id = self.web_tab(self.focused_pane(cx), cx)?;
        self.browsers.page(id)
    }

    /// Whether GPUI content covers the panes, which a native page would otherwise hide. A page the app draws itself
    /// ([`web::OFFSCREEN`]) sits under it like any other view.
    pub(crate) fn covers_pages(&self, cx: &App) -> bool {
        !web::OFFSCREEN && (self.overlay == Some(Overlay::More) || self.covers_pages_but_more(cx))
    }

    /// `covers_pages` without the "…" menu, which hides only the pages it overlaps.
    fn covers_pages_but_more(&self, cx: &App) -> bool {
        if web::OFFSCREEN {
            return false;
        }
        self.overlay.as_ref().is_some_and(|o| *o != Overlay::More) || self.covers_under_overlay(cx)
    }

    /// GPUI content other than an overlay that covers the panes, and so the page preview too.
    fn covers_under_overlay(&self, cx: &App) -> bool {
        self.host_finder.read(cx).is_open()
            || self.menu_open(cx)
            || self.sidebar.read(cx).menu_at.is_some()
            || self.chat_previewing_image(cx)
            || self.covers_moving_panes(cx)
    }

    /// Covers that move the panes or draw something else there, where a page left up for its picture would hide them.
    fn covers_moving_panes(&self, cx: &App) -> bool {
        self.panels.read(cx).parks_pages() || self.shown_create(cx).is_some() || self.settings.read(cx).sign_in.gate != crate::sign_in::Gate::Open
    }

    pub(crate) fn sync_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // However the preview went, its page goes with it.
        if self.overlay != Some(Overlay::Preview) {
            self.browsers.preview.shown = None;
            if let Some(id) = self.browsers.preview.tab.take() {
                self.browsers.tabs.remove(&id);
            }
        }
        let cover = self.covers_pages(cx);
        self.park_design_pages(cover || self.covers_pages_but_more(cx), self.overlay == Some(Overlay::Preview), cx);
        // A toast parks only the pages under it, but they too show their picture meanwhile.
        let toasted = !web::OFFSCREEN && !self.toasts.read(cx).covering().is_empty();
        let began = (cover && !self.browsers.covered) || (toasted && !self.browsers.toasted);
        self.browsers.covered = cover;
        self.browsers.toasted = toasted;
        let tabs = &self.browsers.tabs;
        self.browsers.screens.retain(|id, _| tabs.get(id).is_some_and(|b| b.sim && !b.inspect));
        if !self.browsers.screens.is_empty() {
            // Unlike a page, the canvas isn't parked by a cover; only leaving its tab stops its streams.
            let onscreen: HashSet<u64> = match self.session_tree(cx).and_then(|t| self.workspaces.read(cx).get(&t)) {
                Some(w) => w.shown().into_iter().filter_map(|(_, t)| web(t)).collect(),
                None => HashSet::new(),
            };
            for (id, (screen, _, _)) in &self.browsers.screens {
                let hidden = !onscreen.contains(id);
                screen.update(cx, |s, cx| s.set_hidden(hidden, cx));
            }
        }
        if self.browsers.tabs.is_empty() {
            return;
        }
        // Before the pages park: a parked page has nothing on screen to picture. A held tab took its pictures as it was picked up.
        if began && !self.panels.read(cx).holding() {
            self.freeze_pages(window, cx);
        }
        let covered = self.covers_pages_but_more(cx);
        let mut swapping = self.browsers.step_swaps(Instant::now());
        if !swapping.is_empty() {
            window.request_animation_frame();
        }
        if self.covers_moving_panes(cx) {
            swapping.clear();
        }
        if covered {
            swapping.iter().filter_map(|id| self.browsers.tabs.get(id)?.page.as_ref()).for_each(|page| page.lend_keys());
        }
        let previewing = self.overlay == Some(Overlay::Preview);
        // A native page can't scale with the card, so it stays parked until the card is full size.
        let growing = self.browsers.preview.scale(std::time::Instant::now(), cx.reduce_motion() || self.capturing) < 1.;
        let preview = crate::page_preview::placed(
            self.browsers.preview.tab,
            previewing,
            self.browsers.preview.source(),
            growing || (!web::OFFSCREEN && self.covers_under_overlay(cx)),
        );
        let mut shown: Vec<u64> = match self.session_tree(cx).and_then(|t| self.workspaces.read(cx).get(&t)) {
            Some(w) => w.shown().into_iter().filter_map(|(_, t)| web(t)).filter(|id| !(covered || previewing) || swapping.contains(id)).collect(),
            None => Vec::new(),
        };
        shown.extend(preview);
        let live: HashSet<u64> =
            self.workspaces.read(cx).values().flat_map(|w| w.tops()).flat_map(|t| t.panes()).flat_map(|p| &p.tabs).filter_map(web).collect();
        let ended = !self.panels.read(cx).holding() && !self.browsers.covered && !self.browsers.toasted;
        for b in self.browsers.tabs.iter_mut().filter(|(id, _)| ended || !live.contains(*id)).map(|(_, b)| b) {
            b.swap = Default::default();
            if let Some(shot) = b.shot.take() {
                window.drop_image(shot).ok();
            }
        }
        self.browsers.show(&shown, &live);
    }

    /// Takes the keys back from the focused pane's page, which a move to the pane beside it leaves placed and so first responder.
    pub(crate) fn release_page(&mut self, cx: &App) {
        if let Some(page) = self.focused_page(cx) {
            page.give_keys();
        }
    }

    /// Asks each shown page for a picture of itself, to draw while a held tab or a cover parks the pages.
    pub(crate) fn freeze_pages(&mut self, window: &mut Window, cx: &App) {
        if web::OFFSCREEN {
            return;
        }
        let Some(w) = self.session_tree(cx).and_then(|t| self.workspaces.read(cx).get(&t)) else { return };
        let shown: Vec<u64> = w.shown().into_iter().filter_map(|(_, t)| web(t)).collect();
        for id in shown {
            let Some(b) = self.browsers.tabs.get_mut(&id) else { continue };
            // Already parked, as under a toast: it has nothing new to picture, so it keeps the one it has.
            if b.swap.pending() || b.page.as_ref().is_some_and(|p| p.parked()) {
                continue;
            }
            if let Some(old) = b.shot.take() {
                window.drop_image(old).ok();
            }
            let Some(page) = &b.page else { continue };
            b.swap.ask(Instant::now());
            let shots = self.browsers.shots.clone();
            page.snapshot(move |tiff| {
                let _ = shots.unbounded_send((id, tiff));
            });
        }
    }

    /// Opens a browser tab in the worktree on screen, at `url` or with the address bar focused.
    pub(crate) fn open_browser(&mut self, url: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_browser_at(Place::Pane(None), url, window, cx);
    }

    /// `open_browser`, its tab at `place`.
    pub(crate) fn open_browser_at(&mut self, place: Place, url: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        // WebKit only forwards explicit preview navigations. Chromium proxies all
        // loopback traffic, so only the Ports action can opt it into a host.
        #[cfg(all(target_os = "macos", not(feature = "cef")))]
        let reach = self.project.as_deref().and_then(hosts::host_of).map(|host| web::Reach { host: host.into() });
        #[cfg(not(all(target_os = "macos", not(feature = "cef"))))]
        let reach = None;
        self.open_browser_reaching(place, url, reach, false, window, cx);
    }

    /// `open_browser_at`, the page's `localhost` being `reach`'s host's.
    /// `private` gives the tab's page a profile of its own, as the page that opened it had.
    pub(crate) fn open_browser_reaching(
        &mut self,
        place: Place,
        url: Option<String>,
        reach: Option<web::Reach>,
        private: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dev_url = self.project.as_ref().and_then(|p| self.store.repos.get(p)).map(|r| r.dev_url.as_str()).unwrap_or_default();
        let url = url.or_else(|| self.store.browser.home_page(dev_url).map(|u| web::resolve(&u, self.store.browser.search_url())));
        // Where pages can't open in the app, the system browser takes the link, worktree on screen or not.
        if !web::IN_APP {
            match url {
                Some(url) => cx.open_url(&url),
                None => self.fail("The in-app browser isn't available on Linux yet. Links open in your system browser.", cx),
            }
            return;
        }
        let Some(tree) = self.place(cx) else { return };
        let id = self.browsers.open();
        if let Some(b) = self.browsers.tabs.get_mut(&id) {
            b.reach = reach;
            b.private = private;
        }
        self.publish_browser(&tree, id, place, cx);
        match url {
            Some(url) => self.browse(id, url, window, cx),
            None => self.focus_address(window, cx),
        }
    }

    fn publish_browser(&mut self, tree: &str, id: u64, place: Place, cx: &mut Context<Self>) {
        self.workspace(tree, cx, |w| w.open_web(id, place));
        self.screen = Screen::Sessions;
        self.new_form.update(cx, |f, cx| f.set_shown(false, cx));
        self.save_soon(cx);
        cx.notify();
    }

    pub(crate) fn browse(&mut self, id: u64, url: String, window: &mut Window, cx: &mut Context<Self>) {
        // An error toast left up would keep the page under it parked through the retry.
        self.toasts.update(cx, |t, cx| t.clear_error(cx));
        let events = self.browsers.events.clone();
        #[cfg(all(feature = "cef", any(target_os = "linux", target_os = "macos")))]
        let preview = (self.browsers.preview.tab == Some(id)).then(|| self.preview_size(window, cx));
        let Some(b) = self.browsers.tabs.get_mut(&id) else { return };
        b.url = url.clone();
        #[cfg(all(target_os = "macos", not(feature = "cef")))]
        if b.page.as_ref().is_some_and(|page| page.replace_for(&url)) {
            b.page = None;
        }
        let create = || {
            let previewing = b.previewing.clone();
            let controlled = b.controlled.clone();
            let sink = move |ev| {
                if controlled.get() && matches!(ev, web::Event::Open(_) | web::Event::External(_)) {
                    return;
                }
                let _ = events.unbounded_send((id, ev, previewing.get()));
            };
            #[cfg(all(feature = "cef", any(target_os = "linux", target_os = "macos")))]
            if let Some(size) = preview {
                return web::Page::new_sized(&url, b.reach.as_ref(), b.private, size, window.scale_factor(), sink);
            }
            web::Page::new(&url, &*window, b.reach.as_ref(), b.private, sink)
        };
        match &b.page {
            Some(page) => {
                page.load(&url);
                page.take_keys();
            }
            None => match create() {
                Ok(page) => {
                    // Before the page runs at all: a private page saves no downloads, from its first load on.
                    page.set_downloads(!b.private);
                    b.page = Some(Rc::new(Surface::new(page)));
                }
                Err(e) => self.fail(format!("Couldn't open the page: {e}"), cx),
            },
        }
        window.focus(&self.browsers.focus, cx);
        cx.notify();
    }

    fn on_page(&mut self, id: u64, ev: web::Event, previewed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.browsers.tabs.get_mut(&id) else { return };
        match ev {
            #[cfg(all(target_os = "macos", not(feature = "cef")))]
            web::Event::FilterFailed => self.fail("WebKit couldn't isolate this host's preview.", cx),
            #[cfg(all(target_os = "macos", not(feature = "cef")))]
            web::Event::Forward { request, navigation } => {
                let Some(host) = b.reach.as_ref().map(|r| r.host.clone()) else { return };
                let (Some(&preview), Some(&key)) = (self.fleet.hosts.previews.get(&host), self.fleet.hosts.preview_keys.get(&host)) else {
                    return self.fail("Host preview unavailable. Check the connection and update Zoes on the host.", cx);
                };
                cx.spawn(async move |this, cx| {
                    let result = cx.background_spawn(async move { request.open(preview, key) }).await;
                    let Ok(Some(closed)) = this.update(cx, |d, cx| {
                        let page = d.browsers.tabs.get(&id)?.page.as_ref()?;
                        if page.navigation() != navigation
                            || d.fleet.hosts.previews.get(&host) != Some(&preview)
                            || d.fleet.hosts.preview_keys.get(&host) != Some(&key)
                        {
                            return None;
                        }
                        let forward = result.map_err(|e| d.fail(format!("Couldn't open the host preview: {e}"), cx)).ok()?;
                        let closed = forward.closed();
                        page.load_forward(forward);
                        Some(closed)
                    }) else {
                        return;
                    };

                    // Discard the document and its WebKit rules before another service can reuse the port.
                    let _ = closed.await;
                    let _ = this.update(cx, |d, cx| {
                        if let Some(b) = d.browsers.tabs.get_mut(&id)
                            && b.page.as_ref().is_some_and(|p| p.preview_expired())
                        {
                            b.page = None;
                            b.loading = false;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            web::Event::Started(url) => {
                if self.browsers.preview.tab == Some(id) {
                    self.browsers.preview.followed(&url);
                }
                (b.loading, b.url) = (true, url);
            }
            web::Event::Finished(url) => {
                (b.loading, b.url) = (false, url);
                if let Some(page) = &b.page {
                    page.reapply();
                }
            }
            web::Event::Title(title) => b.title = title,
            web::Event::Moved => {
                if let Some(url) = b.page.as_ref().and_then(|p| p.url()) {
                    b.url = url;
                }
            }
            // The preview keeps to its one page: a new window's page takes its place.
            web::Event::Open(_) | web::Event::External(_) if b.driven() => {}
            web::Event::Open(url) if previewed => {
                if let Some(page) = &b.page {
                    page.load(&url);
                }
            }
            // A host's page opening another stays on that host, never reaching this machine's `localhost`.
            web::Event::Open(url) => {
                let (reach, private) = (b.reach.clone(), b.private);
                self.open_browser_reaching(Place::Pane(None), Some(url), reach, private, window, cx);
            }
            // wry reports frame and script navigations too, so a page could launch apps unasked, or swap out a sheet the user is answering.
            web::Event::External(url) => {
                if self.overlay.is_none() {
                    self.hold_confirm(Confirm::OpenExternal(url), cx);
                    self.open(Overlay::Confirm, window, cx);
                }
            }
            // A page's own script can post a pick; only one made while picking counts.
            web::Event::Picked(element) => {
                if b.picking {
                    self.pick_into_chat(id, element, cx);
                }
            }
            web::Event::Posted(body) => {
                if !b.steered(&body) {
                    self.on_sim_post(id, &body, cx)
                }
            }
            web::Event::PickEnded => {
                b.picking = false;
                if let Some(page) = &b.page {
                    page.set_picking(false);
                }
            }
            // The view draws the newest frame.
            web::Event::Painted => {}
            web::Event::Dialog { kind, message, reply } => self.ask_in_tab(id, ask::Asking::Dialog { kind, message, reply }, cx),
            web::Event::DialogGone => self.dialog_gone(id, cx),
            web::Event::Media { origin, camera, microphone, reply } => self.ask_in_tab(id, ask::Asking::Media { origin, camera, microphone, reply }, cx),
            web::Event::Files { pick, reply } => self.pick_page_files(pick, reply, cx),
            web::Event::Menu(menu) => b.menu = Some(menu),
            web::Event::Download(d) => self.downloaded(d, cx),
            web::Event::Copied(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            // The preview closes on Esc, as any overlay does, though its page holds the keys.
            web::Event::Escape if self.browsers.preview.tab == Some(id) && self.overlay == Some(Overlay::Preview) => {
                self.close_overlay(window, cx);
                return;
            }
            web::Event::Escape => {}
            web::Event::Glowing => {}
            web::Event::Pressed => {
                #[cfg(any(feature = "cef", target_os = "windows", target_os = "macos"))]
                if let Some(page) = &b.page {
                    page.press();
                }
                let focused = self.place(cx).is_some_and(|tree| {
                    self.workspaces.update(cx, |all, _| {
                        let Some(w) = all.get_mut(&tree) else { return false };
                        match w.tree.find(|t| *t == Tab::Web(id)) {
                            Some((pane, _)) if w.tree.focused != pane => {
                                w.tree.focus(pane);
                                true
                            }
                            _ => false,
                        }
                    })
                });
                if focused {
                    self.save_soon(cx);
                }
                window.focus(&self.browsers.focus, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn new_browser(&mut self, _: &NewBrowser, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menus(cx);
        self.open_browser(None, window, cx);
    }

    fn focus_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.focused_pane(cx);
        let Some(b) = self.web_tab(pane, cx).and_then(|id| self.browsers.tabs.get(&id)) else { return };
        if let Some(page) = &b.page {
            page.give_keys();
        }
        let url = b.url.clone();
        self.browser_entity(pane, window, cx).update(cx, |p, cx| p.focus_address(url, window, cx));
    }
}

/// Runs the page engine's loop on the app's, as often as it asks: Chromium, where the app draws pages itself.
pub(crate) fn pump(cx: &mut App) {
    let (wake, mut woken) = unbounded::<()>();
    web::set_waker(move || {
        let _ = wake.unbounded_send(());
    });
    cx.spawn(async move |cx| {
        loop {
            let wait: Duration = web::pump();
            let timer = cx.background_executor().timer(wait);
            futures::future::select(std::pin::pin!(timer), woken.next()).await;
            while woken.try_recv().is_ok() {}
        }
    })
    .detach();
}

fn web(t: &Tab) -> Option<u64> {
    if let Tab::Web(id) = t { Some(*id) } else { None }
}

/// Decodes a page snapshot into the BGRA image GPUI draws.
pub(crate) fn shot(tiff: &[u8]) -> Option<Arc<RenderImage>> {
    let rgba = image::load_from_memory_with_format(tiff, image::ImageFormat::Tiff).ok()?.into_rgba8();
    let (w, h) = rgba.dimensions();
    let mut bgra = rgba.into_raw();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::ImageBuffer::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::{Browser, shot};
    use std::io::Cursor;

    #[test]
    fn a_tab_is_named_by_its_page_title_then_its_host() {
        let mut b = Browser { url: "https://example.com/docs?q=1".into(), ..Browser::default() };
        assert_eq!(b.label(), "example.com");
        b.title = "Example Docs".into();
        assert_eq!(b.label(), "Example Docs");
        assert_eq!(Browser::default().label(), "New tab");
    }

    #[test]
    fn a_page_snapshot_decodes_to_the_bgra_gpui_draws() {
        let rgba = image::RgbaImage::from_raw(2, 1, vec![10, 20, 30, 255, 40, 50, 60, 128]).unwrap();
        let mut tiff = Cursor::new(Vec::new());
        rgba.write_to(&mut tiff, image::ImageFormat::Tiff).unwrap();
        let image = shot(tiff.get_ref()).unwrap();
        assert_eq!(image.as_bytes(0), Some(&[30, 20, 10, 255, 60, 50, 40, 128][..]));
    }
}
