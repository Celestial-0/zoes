use super::images::Opener;
use super::transcript::View;
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use theme::*;

/// A page's height before it reports its own.
pub(crate) const START_H: f32 = 320.;
pub(crate) const MIN_H: f32 = 80.;
/// Past this a page is cut off; the card opens it whole.
pub(crate) const MAX_H: f32 = 720.;
/// Off until pages survive gpui-fast's scroll layers: a composited frame paints no row, so the sweep drops the page and
/// the next paint opens it again, flashing white.
const INLINE: bool = false;

enum Slot<P> {
    /// No page: never drawn, or dropped once its row left the screen.
    Closed,
    Opening,
    Open(P),
    Failed(String),
}

struct Item<P> {
    slot: Slot<P>,
    /// Kept when the page is dropped, so its row doesn't jump when it comes back.
    height: Option<f32>,
}

impl<P> Default for Item<P> {
    fn default() -> Self {
        Self { slot: Slot::Closed, height: None }
    }
}

/// A chat's `html_render` pages drawn in its rows, by call id. A page is a native view over the window, so whatever
/// stops drawing its row hides or drops it. `P` is the page, so the rules test without a window.
pub(crate) struct Pages<P = Rc<web::Embed>> {
    items: HashMap<String, Item<P>>,
    /// The rows that placed their page in the chat's last draw.
    drawn: HashSet<String>,
    /// A menu, sheet or preview covers the chat; a page would draw over it.
    pub(crate) covered: bool,
    /// The terminal whose pane last drew this chat.
    pub(crate) region: Option<String>,
    /// How far up from the chat's bottom its own controls float, which a page stays above.
    pub(crate) bottom: f32,
}

impl<P> Default for Pages<P> {
    fn default() -> Self {
        Self { items: HashMap::new(), drawn: HashSet::new(), covered: false, region: None, bottom: 0. }
    }
}

/// What a row draws for its page.
#[derive(Debug, PartialEq)]
pub(crate) enum Shows<'a, P> {
    /// Wants a page opened; the row draws an empty frame meanwhile.
    Open,
    Waiting,
    Page(&'a P),
    Failed(&'a str),
}

impl<P> Pages<P> {
    /// Marks `id`'s row drawn, and says what it shows. A closed page is to be opened, once.
    pub(crate) fn draw(&mut self, id: &str) -> Shows<'_, P> {
        self.drawn.insert(id.to_string());
        let item = self.items.entry(id.to_string()).or_default();
        if matches!(item.slot, Slot::Closed) {
            item.slot = Slot::Opening;
            return Shows::Open;
        }
        match &item.slot {
            Slot::Open(p) => Shows::Page(p),
            Slot::Failed(e) => Shows::Failed(e.as_str()),
            _ => Shows::Waiting,
        }
    }

    /// Whether `id` still waits for the page being opened for it.
    pub(crate) fn opening(&self, id: &str) -> bool {
        self.items.get(id).is_some_and(|i| matches!(i.slot, Slot::Opening))
    }

    /// Takes the page opened for `id`, unless its row stopped waiting for it.
    pub(crate) fn opened(&mut self, id: &str, page: Result<P, String>) {
        if let Some(item) = self.items.get_mut(id).filter(|i| matches!(i.slot, Slot::Opening)) {
            item.slot = match page {
                Ok(p) => Slot::Open(p),
                Err(e) => Slot::Failed(e),
            };
        }
    }

    pub(crate) fn failed(&self, id: &str) -> bool {
        self.items.get(id).is_some_and(|i| matches!(i.slot, Slot::Failed(_)))
    }

    pub(crate) fn height(&self, id: &str) -> f32 {
        self.items.get(id).and_then(|i| i.height).unwrap_or(START_H)
    }

    /// Takes the height `id`'s page reports, kept within bounds; true if its row changes height.
    pub(crate) fn resize(&mut self, id: &str, reported: f32) -> bool {
        let h = reported.clamp(MIN_H, MAX_H).round();
        let Some(item) = self.items.get_mut(id) else { return false };
        item.height.replace(h) != Some(h)
    }

    /// Starts a draw of the chat: rows mark their pages again.
    pub(crate) fn begin(&mut self) {
        self.drawn.clear();
    }

    /// Ends a draw of the chat: pages whose rows weren't drawn are dropped, and a page that failed may try again once its row is back.
    pub(crate) fn sweep(&mut self) {
        for (id, item) in &mut self.items {
            if !self.drawn.contains(id) && !matches!(item.slot, Slot::Closed) {
                item.slot = Slot::Closed;
            }
        }
    }

    /// Drops every page, as when the chat is no longer drawn.
    pub(crate) fn close_all(&mut self) {
        for item in self.items.values_mut() {
            item.slot = Slot::Closed;
        }
        self.drawn.clear();
    }

    pub(crate) fn pages(&self) -> impl Iterator<Item = (&str, &P)> {
        self.items.iter().filter_map(|(id, i)| match &i.slot {
            Slot::Open(p) => Some((id.as_str(), p)),
            _ => None,
        })
    }

    pub(crate) fn page(&self, id: &str) -> Option<&P> {
        match &self.items.get(id)?.slot {
            Slot::Open(p) => Some(p),
            _ => None,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pages().next().is_none()
    }
}

/// As the page rounds its own corners in `web::Embed`.
const RADIUS: f32 = 10.;

/// A chat's pages and where their pages send the heights they report.
#[derive(Clone)]
pub(crate) struct Embeds {
    pub(crate) pages: Rc<RefCell<Pages>>,
    pub(crate) heights: UnboundedSender<(String, f32)>,
}

fn rect(b: Bounds<Pixels>) -> web::Rect {
    web::Rect { x: b.origin.x.into(), y: b.origin.y.into(), width: b.size.width.into(), height: b.size.height.into() }
}

/// An `html_render` page drawn in its row, or none where pages don't embed or this one couldn't open, and the row
/// shows a card instead. The page takes no input: a click on it opens it whole.
pub(super) fn embed(id: &str, title: &str, path: &str, opener: &Opener) -> Option<Div> {
    let embeds = opener.embeds.clone();
    if !INLINE || !web::EMBEDS || embeds.pages.borrow().failed(id) {
        return None;
    }
    let height = embeds.pages.borrow().height(id);
    let (id, path) = (id.to_string(), path.to_string());
    let view = opener.view();
    let place = {
        let (id, path) = (id.clone(), path.clone());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                if matches!(embeds.pages.borrow_mut().draw(&id), Shows::Open) {
                    return open(id.clone(), path.clone(), embeds.clone(), view.clone(), window, cx);
                }
                let pages = embeds.pages.borrow();
                let Some(page) = pages.page(&id) else { return };
                if pages.covered {
                    return page.hide();
                }
                let mut clip = window.content_mask().bounds;
                clip.size.height = (clip.size.height - px(pages.bottom)).max(px(0.));
                page.show(rect(window.unzoomed(bounds)), rect(window.unzoomed(clip)), window.zoom());
            },
        )
        .size_full()
    };
    let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
    let open_whole = {
        let (opener, page) = (opener.clone(), chat::Preview { title: title.to_string(), path: path.clone() });
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| opener.preview_page(page.clone(), cx)
    };
    let head = div()
        .id(SharedString::from(format!("page-head-{id}")))
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(28.))
        .cursor_pointer()
        .text_color(TEXT_3)
        .hover(|s| s.text_color(TEXT_2))
        .child(icon("globe", 13., TEXT_3))
        .child(div().min_w_0().text_size(px(13.)).text_color(TEXT_BODY).truncate().child(title.to_string()))
        .child(div().min_w_0().font_family(code_font()).text_size(px(11.5)).truncate().child(name))
        .child(icon("external", 12., TEXT_3))
        .on_click(open_whole.clone());
    // White under the page, as a browser draws a page that sets no background.
    let frame = div()
        .id(SharedString::from(format!("page-{id}")))
        .w_full()
        .h(px(height))
        .rounded(px(RADIUS))
        .bg(gpui_kit::white())
        .cursor_pointer()
        .child(place)
        .on_click(open_whole);
    Some(div().my(px(4.)).flex().flex_col().gap(px(2.)).child(head).child(frame))
}

/// Opens `id`'s page off the draw: building one runs the platform's message loop, which polls the app's queued tasks.
fn open(id: String, path: String, embeds: Embeds, view: WeakEntity<View>, window: &Window, cx: &mut App) {
    let parent = web::Parent::of(window);
    cx.spawn(async move |cx| {
        let file = path.clone();
        let here = cx.background_executor().spawn(async move { Path::new(&file).is_file() }).await;
        if !embeds.pages.borrow().opening(&id) {
            return;
        }
        let page = match (here, parent) {
            (false, _) => Err("its file is gone".to_string()),
            (true, None) => Err("the window has no handle".to_string()),
            (true, Some(parent)) => {
                let (heights, key) = (embeds.heights.clone(), id.clone());
                web::Embed::new(&web::file_url(&path), &parent, move |h| _ = heights.unbounded_send((key.clone(), h))).map(Rc::new)
            }
        };
        embeds.pages.borrow_mut().opened(&id, page);
        _ = view.update(cx, |_, cx| cx.notify());
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{MAX_H, MIN_H, Pages, START_H, Shows};

    #[test]
    fn a_row_opens_its_page_once_and_shows_it_when_ready() {
        let mut pages = Pages::<u32>::default();
        assert_eq!(pages.draw("a"), Shows::Open);
        assert_eq!(pages.draw("a"), Shows::Waiting);
        assert!(pages.opening("a"));
        pages.opened("a", Ok(1));
        assert_eq!(pages.draw("a"), Shows::Page(&1));
        pages.opened("a", Ok(2));
        assert_eq!(pages.draw("a"), Shows::Page(&1), "a second page for the row is dropped");
    }

    #[test]
    fn a_page_whose_row_left_the_screen_is_dropped_and_its_height_kept() {
        let mut pages = Pages::<u32>::default();
        pages.draw("a");
        pages.opened("a", Ok(1));
        assert!(pages.resize("a", 500.));
        pages.begin();
        pages.draw("b");
        pages.sweep();
        assert_eq!(pages.page("a"), None);
        assert_eq!(pages.height("a"), 500.);
        pages.begin();
        assert_eq!(pages.draw("a"), Shows::Open, "back on screen, it opens again");
    }

    #[test]
    fn a_page_that_opens_after_its_row_left_is_dropped() {
        let mut pages = Pages::<u32>::default();
        pages.draw("a");
        pages.begin();
        pages.sweep();
        assert!(!pages.opening("a"));
        pages.opened("a", Ok(1));
        assert!(pages.is_empty());
    }

    #[test]
    fn a_page_that_failed_shows_why_until_its_row_comes_back() {
        let mut pages = Pages::<u32>::default();
        pages.draw("a");
        pages.opened("a", Err("gone".into()));
        assert_eq!(pages.draw("a"), Shows::Failed("gone"));
        assert!(pages.failed("a"));
    }

    #[test]
    fn a_reported_height_is_kept_within_bounds_and_only_a_change_counts() {
        let mut pages = Pages::<u32>::default();
        assert_eq!(pages.height("a"), START_H);
        assert!(!pages.resize("a", 400.), "no row drew it");
        pages.draw("a");
        assert!(pages.resize("a", 20_000.));
        assert_eq!(pages.height("a"), MAX_H);
        assert!(!pages.resize("a", 30_000.));
        assert!(pages.resize("a", 3.));
        assert_eq!(pages.height("a"), MIN_H);
    }

    #[test]
    fn a_chat_no_longer_drawn_drops_every_page() {
        let mut pages = Pages::<u32>::default();
        pages.draw("a");
        pages.opened("a", Ok(1));
        pages.close_all();
        assert!(pages.is_empty());
    }
}
