//! The preview of an HTML page the agent left, `html_render`'s or a file it wrote: the page live over the window, as a
//! browser tab no workspace holds draws it, or its source. "Open in tab" hands the same page to the workspace.

use crate::browser::view::Nav;
use crate::desktop::Desktop;
use crate::desktop::caption;
use crate::desktop::chrome::{CARD_RADIUS, HAS_LIGHTS, HEADER, Overlay, Screen, drag_area, past_lights};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};
use theme::*;
use ui::Segment;
use workspace::tree::{Edge, PaneId, Rect};
use workspace::{Place, Tab};

/// Past this, the source isn't read: a page this big is no page an agent wrote to be read.
const MAX_SOURCE: u64 = 4 * 1024 * 1024;
const BORDER: f32 = 1.;
/// The page's bottom corners, inside the card's border.
#[cfg(all(target_os = "macos", not(feature = "cef")))]
pub(crate) const CORNER: f32 = CARD_RADIUS - BORDER;
/// How long the card takes to grow into place, and the share of its size it grows from.
const GROW: Duration = Duration::from_millis(400);
const GROWN_FROM: f32 = 0.6;

/// The page fills the pane inside its border, or the borderless window before the pane is measured.
#[cfg(any(test, all(feature = "cef", any(target_os = "linux", target_os = "macos"))))]
fn page_size(frame: Option<Rect>, window: Size<Pixels>) -> (f32, f32) {
    let (w, h) = match frame {
        Some(r) => (r.w - 2. * BORDER, r.h - 2. * BORDER),
        None => (window.width.into(), window.height.into()),
    };
    (w.max(1.), (h - HEADER).max(1.))
}

/// What the bar has room for. A narrow card gives up the title, then back/forward/reload, then Preview/Source.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Bar {
    Buttons,
    Switch,
    Nav,
    Titled,
}

fn bar(width: f32, left: f32) -> Bar {
    // Each group's width with its spacing: open in a tab, split and close; Preview/Source; back, forward and reload.
    const BUTTONS: f32 = 100.;
    const SWITCH: f32 = 150.;
    const NAV: f32 = 90.;
    match width - left {
        room if room >= BUTTONS + SWITCH + NAV + 80. => Bar::Titled,
        room if room >= BUTTONS + SWITCH + NAV => Bar::Nav,
        room if room >= BUTTONS + SWITCH => Bar::Switch,
        _ => Bar::Buttons,
    }
}

/// The page preview: what it shows, the tab drawing its page, and the editor its source reads in.
#[derive(Default)]
pub(crate) struct PagePreview {
    pub(crate) shown: Option<Shown>,
    /// The browser tab drawing the page, which no workspace holds; none where pages don't open in the app.
    pub(crate) tab: Option<u64>,
    /// The view the page draws in, kept for the next preview.
    pub(crate) pane: Option<crate::browser::view::Slot>,
    /// Built on the first preview and kept, read-only.
    source: Option<Entity<EditorState>>,
    /// Counts the previews opened, so a read finishing late lands only in its own.
    openings: u64,
}

pub(crate) struct Shown {
    pub(crate) page: chat::Preview,
    /// Whether the source shows rather than the page.
    pub(crate) source: bool,
    /// Why the source couldn't be read, once it was tried.
    unread: Option<String>,
    /// The agent whose chat showed the page, which the preview covers.
    agent: String,
    /// Which opening this is, of `PagePreview::openings`.
    opening: u64,
    /// Whether the page is a design's document, which can be exported.
    pub(crate) design: bool,
    opened: Instant,
}

impl PagePreview {
    /// Whether the source shows, so the page can't be placed.
    pub(crate) fn source(&self) -> bool {
        self.shown.as_ref().is_some_and(|s| s.source)
    }

    /// Shows the page again once it leaves its file for `url`, as the file's source no longer describes it.
    pub(crate) fn followed(&mut self, url: &str) {
        if let Some(shown) = self.shown.as_mut().filter(|s| away(url, &s.page.path)) {
            shown.source = false;
        }
    }

    /// The card's share of its full size at `now` as it grows in; 1 when `still`.
    pub(crate) fn scale(&self, now: Instant, still: bool) -> f32 {
        let Some(shown) = self.shown.as_ref().filter(|_| !still) else { return 1. };
        let t = (now.saturating_duration_since(shown.opened).as_secs_f32() / GROW.as_secs_f32()).min(1.);
        GROWN_FROM + (1. - GROWN_FROM) * ease_out_quint()(t)
    }

    /// The preview shown, if it is still opening `opening`.
    fn shown_for(&mut self, opening: u64) -> Option<&mut Shown> {
        self.shown.as_mut().filter(|s| s.opening == opening)
    }
}

/// `page` with its path under `cwd`, the agent's, unless absolute.
fn resolved(mut page: chat::Preview, cwd: &str) -> chat::Preview {
    page.path = crate::util::join(cwd, &page.path);
    page
}

/// Where the preview floats: inset in the panes' card, which shows dimmed around it; over the window before the card was ever
/// measured.
pub(crate) fn frame(card: Rect) -> Option<Rect> {
    (card.w > 0. && card.h > 0.).then(|| {
        let (x, y) = ((card.w * 0.06).clamp(12., 72.).min(card.w / 4.), 12f32.min(card.h / 4.));
        Rect { x: card.x + x, y: card.y + y, w: card.w - 2. * x, h: card.h - 2. * y }
    })
}

/// Whether a preview over `frame` hides the panes' top-right corner, where their caption buttons sit.
pub(crate) fn covers_corner(frame: Option<Rect>, card: Rect) -> bool {
    frame.is_none_or(|r| r.y <= card.y + 0.5 && r.x + r.w >= card.x + card.w - 0.5)
}

/// The preview's tab whose page may be placed: only while the preview shows it, and nothing but the preview covers it.
pub(crate) fn placed(tab: Option<u64>, previewing: bool, source: bool, covered: bool) -> Option<u64> {
    tab.filter(|_| previewing && !source && !covered)
}

/// Whether the page at `url` is no longer the file at `path`; an anchor or query on the file is still the file.
pub(crate) fn away(url: &str, path: &str) -> bool {
    let doc = url.split(['#', '?']).next().unwrap_or_default();
    match doc.strip_prefix("file://") {
        _ if url.is_empty() => false,
        // Only Windows takes `\\` for a separator, as `web::file_url` does; elsewhere it's part of a name.
        Some(p) => {
            segments(&percent_encoding::percent_decode_str(p).decode_utf8_lossy())
                != segments(&if cfg!(windows) { path.replace('\\', "/") } else { path.to_string() })
        }
        None => true,
    }
}

/// A path's folders and name with `.` dropped and `..` taking the one before it, as a URL resolves them.
fn segments(path: &str) -> Vec<&str> {
    let mut kept = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                kept.pop();
            }
            part => kept.push(part),
        }
    }
    kept
}

/// The file's text, or why it can't be shown. Reads the file, so call it off the UI thread.
fn read_source(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len > MAX_SOURCE {
        return Err(format!("Too large to show · {} MB", len / (1024 * 1024)));
    }
    capped(file, MAX_SOURCE)
}

/// The text `r` holds, read no further than `max` bytes, as the file may grow after its size was checked.
fn capped(r: impl Read, max: u64) -> Result<String, String> {
    let mut bytes = Vec::new();
    r.take(max + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > max {
        return Err(format!("Too large to show · over {} MB", max / (1024 * 1024)));
    }
    String::from_utf8(bytes).map_err(|_| "Not text".to_string())
}

impl Desktop {
    /// Opens the preview of `page`, at the page itself where pages open in the app, else at its source.
    pub(crate) fn preview_page(&mut self, page: chat::Preview, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.browsers.preview.shown.is_some() {
            self.close_overlay(window, cx);
        }
        // A stale tab from the last preview, should its drop not have run yet.
        if let Some(id) = self.browsers.preview.tab.take() {
            self.browsers.tabs.remove(&id);
        }
        let page = resolved(page, self.agents.get(agent).map_or("", |a| a.cwd.as_str()));
        let path = page.path.clone();
        self.browsers.preview.openings += 1;
        let opening = self.browsers.preview.openings;
        self.browsers.preview.shown =
            Some(Shown { page, source: !web::IN_APP, unread: None, agent: agent.to_string(), opening, design: false, opened: Instant::now() });
        self.open(Overlay::Preview, window, cx);
        if self.overlay != Some(Overlay::Preview) {
            self.browsers.preview.shown = None;
            return;
        }
        if web::IN_APP {
            self.preview_pane(window, cx);
            let id = self.browsers.open();
            self.browsers.preview.tab = Some(id);
            if let Some(b) = self.browsers.tabs.get_mut(&id) {
                b.previewing.set(true);
                b.private = true;
            }
            self.browse(id, web::file_url(&path), window, cx);
        }
        let editor = self
            .browsers
            .preview
            .source
            .get_or_insert_with(|| cx.new(|cx| EditorState::new(window, cx).line_number(true).searchable(true).soft_wrap(true)))
            .clone();
        editor.update(cx, |s, cx| {
            s.set_highlighter("html", cx);
            s.set_value("", window, cx);
        });
        cx.spawn_in(window, async move |this, cx| {
            let read = cx.background_spawn(async move { read_source(Path::new(&path)) }).await;
            this.update_in(cx, |d, window, cx| {
                let Some(shown) = d.browsers.preview.shown_for(opening) else { return };
                match read {
                    Ok(text) => editor.update(cx, |s, cx| s.set_value(text, window, cx)),
                    Err(why) => shown.unread = Some(why),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Opens the preview of a design's document, written to `path` for it, with Export in its bar.
    pub(crate) fn preview_design(&mut self, title: String, path: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.preview_page(chat::Preview { title, path: path.to_string_lossy().into_owned() }, "", window, cx);
        if let Some(shown) = self.browsers.preview.shown.as_mut() {
            shown.design = true;
        }
    }

    /// Hands the preview's page to the workspace as a browser tab at `place`, or, where pages don't open in the app, its file
    /// to the system browser.
    fn preview_in_tab(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.browsers.preview.shown.take() else { return };
        let tab = self.browsers.preview.tab.take();
        self.close_overlay(window, cx);
        if let Some(b) = tab.and_then(|id| self.browsers.tabs.get(&id)) {
            b.previewing.set(false);
        }
        let (Some(id), Some(tree)) = (tab.filter(|id| self.browsers.tabs.contains_key(id)), self.place(cx)) else {
            return cx.open_url(&web::file_url(&shown.page.path));
        };
        self.workspace(&tree, cx, |w| w.open_web(id, place));
        self.screen = Screen::Sessions;
        self.new_form.update(cx, |f, cx| f.set_shown(false, cx));
        window.focus(&self.browsers.focus, cx);
        self.save_soon(cx);
        cx.notify();
    }

    /// The preview over the window: its title and switch over the page or its source.
    pub(crate) fn page_preview_view(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(shown) = self.browsers.preview.shown.as_ref() else { return div() };
        let frame = self.preview_frame(cx);
        let caption = (covers_corner(frame, self.panels.read(cx).bounds) && !self.side_panel.holds_caption()).then(|| caption::over(false)).flatten();
        let left_pad = past_lights(HAS_LIGHTS, self.store.appearance.zoom_factor(), frame.map_or(0., |r| r.x), 10.);
        let bar = bar(frame.map_or(0., |r| r.w), left_pad);
        let (title, path, source, shown_design) = (shown.page.title.clone(), shown.page.path.clone(), shown.source, shown.design);
        let unread = shown.unread.clone();
        // Once the page has gone elsewhere, the bar says where, and the file's source no longer describes it.
        let gone =
            self.browsers.preview.tab.and_then(|id| self.browsers.tabs.get(&id)).filter(|b| away(&b.url, &path)).map(|b| (b.title.clone(), b.url.clone()));
        let left = gone.is_some();
        let (title, note) = match gone {
            Some((live, url)) if !live.trim().is_empty() => (live, Some(url)),
            Some((_, url)) => (url, None),
            None => {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                let note = (name != title).then_some(name);
                (title, note)
            }
        };
        let switch = (web::IN_APP && !left && bar >= Bar::Switch).then(|| {
            ui::control(ui::segmented(
                vec![
                    Segment { icon: None, value: false, label: "Preview".into(), badge: None },
                    Segment { icon: None, value: true, label: "Source".into(), badge: None },
                ],
                source,
                true,
                false,
                |this: &mut Self, source, cx| {
                    if let Some(shown) = this.browsers.preview.shown.as_mut() {
                        shown.source = source;
                    }
                    cx.notify();
                },
                cx,
            ))
        });
        let page = self.browsers.preview.tab.and_then(|id| self.browsers.tabs.get(&id)).and_then(|b| b.page.as_ref());
        let (back, forward) = page.filter(|_| !source).map_or((false, false), |p| (p.can_go_back(), p.can_go_forward()));
        let nav = |id: &'static str, name: &str, nav: Nav, on: bool| {
            ui::icon_button_sized(id, name, 28., if on { TEXT_2 } else { TEXT_5 })
                .when(on, |b| b.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.preview_nav(nav, window, cx))))
        };
        let navs = (web::IN_APP && bar >= Bar::Nav).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .child(nav("page-preview-back", "back", Nav::Back, back))
                .child(nav("page-preview-forward", "forward", Nav::Forward, forward))
                .child(nav("page-preview-reload", "reload", Nav::Reload, !source))
        });
        let tip = |text: &'static str| move |window: &mut Window, cx: &mut App| Tooltip::new(text).build(window, cx);
        let in_tab = ui::icon_button("page-preview-tab", if web::IN_APP { "expand" } else { "external" })
            .tooltip(tip(if web::IN_APP { "Open in a tab" } else { "Open in browser" }))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.preview_in_tab(Place::Pane(None), window, cx)));
        let split = web::IN_APP.then(|| {
            ui::icon_button("page-preview-split", "sidebar-right").tooltip(tip("Open in a split")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                let pane = this.preview_chat_pane(cx).unwrap_or_else(|| this.focused_pane(cx));
                this.preview_in_tab(Place::Split(pane, Edge::Right), window, cx)
            }))
        });
        let export = shown_design.then(|| {
            crate::board::parts::bar_button("page-preview-export", ui::Variant::Ghost, None, "Export")
                .tooltip(tip("Save the design's HTML"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export_previewed_design(cx)))
        });
        let close = ui::icon_button("page-preview-close", "x")
            .tooltip(tip("Close"))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.close_overlay(window, cx)));
        let name = div().flex_1().min_w_0().flex().items_center().gap(px(8.)).pl(px(6.)).overflow_hidden().when(bar == Bar::Titled, |d| {
            d.child(div().min_w_0().flex_shrink_0().max_w(relative(0.7)).text_size(px(13.)).text_color(TEXT_BODY).truncate().child(title))
                .when_some(note, |d, note| d.child(div().min_w_0().font_family(code_font()).text_size(px(11.5)).text_color(TEXT_3).truncate().child(note)))
        });
        let head = drag_area(div())
            .h(px(HEADER))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(left_pad))
            .pr(px(8.))
            .border_b(px(0.5))
            .border_color(SEPARATOR)
            .children(navs)
            .child(name)
            .children(switch.map(|s| s.flex_none()))
            .child(div().flex().flex_none().items_center().gap(px(2.)).children(export).child(in_tab).children(split).child(close))
            .children(caption.map(|c| c.self_stretch().mr(px(-8.))));
        let page = (!source).then(|| self.browsers.preview.tab.and_then(|id| self.preview_pane_view(id, cx))).flatten();
        let body = match (page, &self.browsers.preview.source, unread) {
            (Some(page), _, _) => div().size_full().flex().flex_col().bg(gpui_kit::white()).child(page),
            (None, _, Some(why)) => div().size_full().flex().items_center().justify_center().text_color(TEXT_3).child(why),
            (None, Some(editor), None) => div()
                .size_full()
                .child(Editor::new(editor).appearance(false).readonly(true).size_full().font_family(code_font()).text_size(px(13.)).line_height(px(22.))),
            (None, None, None) => div().size_full(),
        };
        let layer =
            div().absolute().flex().flex_col().overflow_hidden().bg(WINDOW_SOLID).occlude().child(head).child(div().flex_1().min_h_0().relative().child(body));
        // The frame is in the window, and this is drawn in what the caption strip leaves of it.
        let above = caption::height(caption::strip_shown(), self.store.appearance.zoom_factor());
        let Some(r) = frame else { return layer.inset_0() };
        let card =
            layer.rounded(px(CARD_RADIUS)).border(px(BORDER)).border_color(SEPARATOR).shadow(vec![ui::shadow(SHADOW, 18., 50.), ui::shadow(SHADOW, 2., 6.)]);
        // GPUI can't scale a div, so the card grows by its bounds, about its centre.
        let sized = move |d: Div, s: f32| {
            let (w, h) = (r.w * s, r.h * s);
            d.left(px(r.x + (r.w - w) / 2.)).top(px(r.y - above + (r.h - h) / 2.)).w(px(w)).h(px(h))
        };
        sized(card, self.browsers.preview.scale(Instant::now(), cx.reduce_motion() || self.capturing))
    }

    #[cfg(all(feature = "cef", any(target_os = "linux", target_os = "macos")))]
    pub(crate) fn preview_size(&self, window: &Window, cx: &App) -> (f32, f32) {
        page_size(self.preview_frame(cx), window.viewport_size())
    }

    /// The window rect the preview floats in.
    fn preview_frame(&self, cx: &App) -> Option<Rect> {
        self.browsers.preview.shown.as_ref()?;
        frame(self.panels.read(cx).bounds)
    }

    /// The pane holding the chat that showed the page, which a split opens beside.
    fn preview_chat_pane(&self, cx: &App) -> Option<PaneId> {
        let terminal = &self.agents.get(&self.browsers.preview.shown.as_ref()?.agent)?.terminal_id;
        let w = self.workspaces.read(cx).get(&self.place(cx)?)?;
        // A delegated session's chat shows in the tab of the chat that delegated it, so match what each pane shows.
        w.shown().into_iter().find(|(_, tab)| matches!(tab, Tab::Term(id) if self.delegated_term(id) == *terminal)).map(|(pane, _)| pane)
    }
}

#[cfg(test)]
mod tests {
    use super::{Bar, PagePreview, Shown, away, bar, capped, covers_corner, frame, page_size, placed, read_source, resolved};
    use gpui_kit::{px, size};
    use std::time::{Duration, Instant};
    use workspace::tree::Rect;

    #[test]
    fn a_preview_hides_the_caption_corner_only_over_the_top_right_pane() {
        let card = Rect { x: 8., y: 8., w: 1000., h: 700. };
        assert!(covers_corner(Some(card), card), "the only pane");
        assert!(covers_corner(None, card), "the whole window");
        assert!(covers_corner(Some(Rect { x: 508., w: 500., ..card }), card), "the right of a split");
        assert!(!covers_corner(Some(Rect { w: 500., ..card }), card), "the left of a split");
        assert!(!covers_corner(Some(Rect { x: 508., y: 358., w: 500., h: 350. }), card), "the bottom right");
    }

    #[test]
    fn the_first_layout_uses_the_page_body_in_logical_pixels() {
        let window = size(px(1440.), px(900.));
        let pane = Rect { x: 80., y: 60., w: 1260., h: 760. };
        assert_eq!(page_size(Some(pane), window), (1258., 716.));
        assert_eq!(page_size(Some(Rect { w: 300., ..pane }), window), (298., 716.));
        assert_eq!(page_size(None, window), (1440., 858.), "the window has no pane border");
    }

    #[test]
    fn the_title_yields_to_the_preview_controls_in_narrow_frames() {
        assert_eq!(bar(1200., 10.), Bar::Titled);
        assert_eq!(bar(440., 10.), Bar::Titled);
        assert_eq!(bar(440., 91.), Bar::Nav, "leave the traffic lights clear");
        assert_eq!(bar(340., 10.), Bar::Switch);
        assert_eq!(bar(204., 10.), Bar::Buttons, "both sidebars open at the smallest window");
    }

    #[test]
    fn the_preview_floats_inset_in_the_card_else_covers_the_window() {
        let card = Rect { x: 260., y: 8., w: 1000., h: 884. };
        assert_eq!(frame(card), Some(Rect { x: 320., y: 20., w: 880., h: 860. }));
        assert_eq!(frame(Rect { x: 0., y: 0., w: 2000., h: 900. }).map(|r| (r.x, r.w)), Some((72., 1856.)), "the inset stops growing");
        assert_eq!(frame(Rect { x: 0., y: 0., w: 40., h: 40. }), Some(Rect { x: 10., y: 10., w: 20., h: 20. }), "a tiny card keeps half");
        assert_eq!(frame(Rect::default()), None, "the card not yet measured");
    }

    #[test]
    fn the_page_is_placed_only_while_the_preview_shows_it_uncovered() {
        assert_eq!(placed(Some(3), true, false, false), Some(3));
        assert_eq!(placed(Some(3), false, false, false), None, "the preview closed");
        assert_eq!(placed(Some(3), true, true, false), None, "its source shows");
        assert_eq!(placed(Some(3), true, false, true), None, "a menu covers it");
        assert_eq!(placed(None, true, false, false), None);
    }

    #[test]
    fn the_source_reads_as_text_unless_too_large_or_not_text() {
        let dir = std::env::temp_dir().join(format!("pocket-page-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let page = dir.join("a.html");
        std::fs::write(&page, "<h1>Hi</h1>").unwrap();
        assert_eq!(read_source(&page), Ok("<h1>Hi</h1>".into()));
        let binary = dir.join("b.html");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(read_source(&binary), Err("Not text".into()));
        assert!(read_source(&dir.join("gone.html")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn page(path: &str) -> chat::Preview {
        chat::Preview { title: "Page".into(), path: path.into() }
    }

    #[test]
    fn a_relative_page_is_under_the_agents_folder_and_an_absolute_one_stays() {
        assert_eq!(resolved(page("index.html"), "/work/site").path, "/work/site/index.html");
        assert_eq!(resolved(page("out/a.html"), "/work/site/").path, "/work/site/out/a.html");
        assert_eq!(resolved(page("/tmp/a.html"), "/work/site").path, "/tmp/a.html");
        assert_eq!(resolved(page("a.html"), "").path, "a.html", "no folder known");
    }

    #[test]
    fn the_source_stops_reading_past_its_cap_should_the_file_grow() {
        assert_eq!(capped(&b"abc"[..], 3), Ok("abc".into()));
        assert!(capped(&b"abcd"[..], 3).is_err());
        assert!(capped(std::io::repeat(b'a'), 3).is_err(), "a file still growing is never read to its end");
    }

    #[test]
    fn the_page_has_gone_elsewhere_only_once_it_leaves_its_file() {
        assert!(!away("file:///r/my%20site/a.html", "/r/my site/a.html"));
        assert!(!away("file:///r/a.html#top", "/r/a.html"), "an anchor on the page");
        assert!(!away("", "/r/a.html"), "not loaded yet");
        assert!(away("file:///r/b.html", "/r/a.html"));
        assert!(away("https://example.com/", "/r/a.html"));
        assert!(!away("file:///r/a.html", "/r/./a.html"), "the engine drops dot segments");
        assert!(!away("file:///r/a.html", "/r/x/../a.html"));
        assert!(away("file:///r/b.html", "/r/./a.html"));
        #[cfg(not(windows))]
        assert!(!away("file:///r/a%5Cb.html", "/r/a\\b.html"), "a backslash in a name on POSIX");
    }

    #[test]
    fn leaving_the_file_brings_back_the_page_from_its_source() {
        let mut preview = PagePreview {
            shown: Some(Shown { page: page("/r/a.html"), source: true, unread: None, agent: "a".into(), opening: 1, design: false, opened: Instant::now() }),
            ..Default::default()
        };
        preview.followed("file:///r/a.html#top");
        assert!(preview.source(), "still the file");
        preview.followed("https://example.com/");
        assert!(!preview.source());
    }

    #[test]
    fn the_card_grows_from_sixty_percent_to_full_size() {
        let opened = Instant::now();
        let preview = PagePreview {
            shown: Some(Shown { page: page("/r/a.html"), source: false, unread: None, agent: "a".into(), opening: 1, design: false, opened }),
            ..Default::default()
        };
        assert!((preview.scale(opened, false) - 0.6).abs() < 1e-4);
        let half = preview.scale(opened + Duration::from_millis(200), false);
        assert!(half > 0.6 && half < 1., "{half}");
        assert_eq!(preview.scale(opened + Duration::from_millis(400), false), 1.);
        assert_eq!(preview.scale(opened, true), 1., "Reduce Motion");
        assert_eq!(PagePreview::default().scale(opened, false), 1., "nothing shown");
    }

    #[test]
    fn a_read_lands_only_in_the_preview_it_was_for() {
        let mut preview = PagePreview {
            shown: Some(Shown { page: page("/r/a.html"), source: false, unread: None, agent: "a".into(), opening: 2, design: false, opened: Instant::now() }),
            ..Default::default()
        };
        assert!(preview.shown_for(1).is_none(), "the same file opened before");
        assert!(preview.shown_for(2).is_some());
    }
}
