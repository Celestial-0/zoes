use super::Changes;
use crate::chat::selectable::selectable;
use crate::desktop::chrome::card_fill;
use crate::git_ui::diff::{At, changed, read_diff};
use crate::syntax::Spans;
use git::{FileStat, Kind, Line};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use theme::*;

/// How long a card's lines stand before it's read again as it draws, as git's own refresh re-reads an open diff.
const STALE: Duration = Duration::from_secs(2);

/// How long a card's chevron takes to turn when its fold is clicked.
const TURN: Duration = Duration::from_millis(150);

/// How far a card's chevron has turned from pointing down to pointing right, `since` its fold was clicked.
fn turned(shut: bool, since: Option<Duration>) -> f32 {
    let t = since.map_or(1., |s| ui::ease::cubic_bezier(0., 0., 0.58, 1.)((s.as_secs_f32() / TURN.as_secs_f32()).min(1.)));
    if shut { t } else { 1. - t }
}

/// A row of the narrow Changes feed: the totals, then each file's card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Item {
    Summary,
    Head(usize),
    Line(usize, usize),
    /// A card whose lines are still being read.
    Pending(usize),
    Foot(usize),
}

impl Item {
    fn card(self) -> Option<usize> {
        match self {
            Item::Head(i) | Item::Line(i, _) | Item::Pending(i) | Item::Foot(i) => Some(i),
            Item::Summary => None,
        }
    }
}

/// One file's lines, read for its counts then, at `at`.
struct Card {
    stat: (usize, usize),
    lines: Vec<Line>,
    hl: Vec<Spans>,
    at: Instant,
    /// `Feed::paint` when its read began.
    paint: u64,
}

/// Every changed file's diff stacked in one scroll, each read once it scrolls into view.
pub(super) struct Feed {
    shut: HashSet<String>,
    cards: HashMap<String, Card>,
    reading: HashSet<String>,
    /// The worktree and comparison the cards were read for.
    of: Option<(String, At)>,
    files: Vec<FileStat>,
    items: Vec<Item>,
    list: ListState,
    stale: bool,
    /// The card whose fold was clicked last and when, so its chevron turns; `turns` counts the clicks to key each turn.
    turning: Option<(String, Instant)>,
    turns: usize,
    /// Counts the changes of colours, which leave what cards hold painted in the old ones.
    paint: u64,
}

impl Default for Feed {
    fn default() -> Self {
        Self {
            shut: HashSet::new(),
            cards: HashMap::new(),
            reading: HashSet::new(),
            of: None,
            files: Vec::new(),
            items: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(800.)),
            stale: false,
            turning: None,
            turns: 0,
            paint: 0,
        }
    }
}

/// The rows for `files`: a shut card shows only its head, and an open one its lines once `read` has them.
fn items(files: &[FileStat], shut: &HashSet<String>, read: impl Fn(&str) -> Option<usize>) -> Vec<Item> {
    let mut out = vec![Item::Summary];
    for (i, f) in files.iter().enumerate() {
        out.push(Item::Head(i));
        if shut.contains(&f.path) {
            continue;
        }
        match read(&f.path) {
            Some(n) => out.extend((0..n).map(|j| Item::Line(i, j))),
            None => out.push(Item::Pending(i)),
        }
        out.push(Item::Foot(i));
    }
    out
}

/// The open card whose head the row at the top has scrolled past, so its head stays pinned over the list.
fn sticky(items: &[Item], top: usize) -> Option<usize> {
    match items.get(top)? {
        Item::Line(i, _) | Item::Pending(i) | Item::Foot(i) => Some(*i),
        Item::Head(_) | Item::Summary => None,
    }
}

impl Feed {
    fn toggle(&mut self, path: &str) {
        if !self.shut.remove(path) {
            self.shut.insert(path.to_string());
        }
        (self.turning, self.turns, self.stale) = (Some((path.to_string(), Instant::now())), self.turns + 1, true);
    }

    /// Shuts every card, or opens them all when all are shut.
    fn fold_all(&mut self) {
        if self.all_shut() {
            self.shut.clear();
        } else {
            self.shut = self.files.iter().map(|f| f.path.clone()).collect();
        }
        (self.turning, self.stale) = (None, true);
    }

    fn all_shut(&self) -> bool {
        self.files.iter().all(|f| self.shut.contains(&f.path))
    }

    /// Lays the rows out for `files` read for `of`, remeasuring only the rows that changed.
    fn lay_out(&mut self, files: &[FileStat], of: (String, At)) {
        if self.of.as_ref() != Some(&of) {
            (self.cards, self.reading, self.shut, self.of, self.stale) = (HashMap::new(), HashSet::new(), HashSet::new(), Some(of), true);
        }
        if !self.stale && self.files == files {
            return;
        }
        if self.files != files {
            self.files = files.to_vec();
            let paths: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
            self.cards.retain(|p, _| paths.contains(p.as_str()));
            self.shut.retain(|p| paths.contains(p.as_str()));
        }
        let cards = &self.cards;
        let items = items(&self.files, &self.shut, |p| cards.get(p).map(|c| c.lines.len()));
        let (range, count) = changed(&self.items, &items);
        self.list.splice(range, count);
        (self.items, self.stale) = (items, false);
    }

    /// Whether file `i` needs reading at `now`: never read, read before its counts or the colours changed, or read over `STALE` ago.
    fn needs_read(&self, i: usize, now: Instant) -> Option<&FileStat> {
        let f = self.files.get(i)?;
        let fresh = self.cards.get(&f.path).is_some_and(|c| c.stat == (f.added, f.removed) && c.paint == self.paint && now.duration_since(c.at) < STALE);
        (!fresh && !self.reading.contains(&f.path) && !self.shut.contains(&f.path)).then_some(f)
    }

    /// The lines of `path`'s card still in today's colours, which a read of the same lines needn't colour again.
    fn shown(&self, path: &str) -> Vec<Line> {
        self.cards.get(path).filter(|c| c.paint == self.paint).map(|c| c.lines.clone()).unwrap_or_default()
    }

    /// Keeps `card` if it was read for what the feed still shows; returns whether its lines changed.
    fn land(&mut self, of: &(String, At), path: String, mut card: Card) -> bool {
        if self.of.as_ref() != Some(of) {
            return false;
        }
        self.reading.remove(&path);
        // `read_diff` leaves out the colours of lines it was shown.
        if card.hl.is_empty() && !card.lines.is_empty() {
            let Some(old) = self.cards.get_mut(&path).filter(|c| c.lines == card.lines) else { return false };
            card.hl = std::mem::take(&mut old.hl);
        }
        let changed = self.cards.get(&path).is_none_or(|c| c.lines != card.lines || c.stat != card.stat || c.paint != card.paint);
        self.cards.insert(path, card);
        self.stale |= changed;
        changed
    }
}

impl Changes {
    pub(crate) fn scroll_feed_to(&mut self, item_ix: usize, cx: &mut Context<Self>) {
        self.feed.list.scroll_to(ListOffset { item_ix: item_ix.min(self.feed.items.len().saturating_sub(1)), offset_in_item: px(0.) });
        cx.notify();
    }

    pub(crate) fn recolor(&mut self, cx: &mut Context<Self>) {
        self.feed.paint += 1;
        cx.notify();
    }

    /// Every file in `files` as a card of its diff, in one scroll.
    pub(super) fn feed(&mut self, files: &[FileStat], at: At, cx: &mut Context<Self>) -> Div {
        self.feed.lay_out(files, (self.inputs.cwd.clone().unwrap_or_default(), at));
        let pinned = sticky(&self.feed.items, self.feed.list.logical_scroll_top().item_ix).map(|i| self.card_head(i, true, cx));
        let list = list(self.feed.list.clone(), cx.processor(|this, ix, _, cx| this.feed_item(ix, cx))).size_full().pb(px(12.));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(list)
            .children(pinned.map(|head| div().absolute().top_0().left(px(8.)).right(px(8.)).bg(card_fill()).child(head)))
            .vertical_scrollbar(&self.feed.list)
    }

    fn feed_item(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(&item) = self.feed.items.get(ix) else { return Empty.into_any_element() };
        if let Some(i) = item.card() {
            self.read_card(i, cx);
        }
        let side = |d: Div| d.border_l(px(1.)).border_r(px(1.)).border_color(SEPARATOR);
        let row = match item {
            Item::Summary => self.summary(cx).into_any_element(),
            Item::Head(i) => self.card_head(i, false, cx).into_any_element(),
            Item::Line(i, j) => side(div()).when(j == 0, |d| d.pt(px(4.))).child(self.line(i, j)).into_any_element(),
            Item::Pending(_) => side(div()).h(px(24.)).into_any_element(),
            Item::Foot(_) => side(div())
                .h(px(32.))
                .pl(px(6.))
                .pr(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .border_b(px(1.))
                .rounded_b(px(10.))
                .font_family(ui_font())
                .text_size(px(12.))
                .text_color(TEXT_3)
                .child(div().size(px(20.)).flex().flex_none().items_center().justify_center().child(icon("chevron-down", 13., TEXT_3)))
                .child(div().flex_1().min_w(px(12.)).h(px(1.)).bg(SEPARATOR))
                .child(div().min_w_0().truncate().child(i18n::t("More unchanged context may be available")))
                .child(div().flex_1().min_w(px(12.)).h(px(1.)).bg(SEPARATOR))
                .into_any_element(),
        };
        div().w_full().px(px(8.)).flex().flex_col().child(row).into_any_element()
    }

    fn summary(&self, cx: &mut Context<Self>) -> Div {
        let (added, removed) = git::totals(&self.feed.files);
        let tip: SharedString = i18n::t(if self.feed.all_shut() { "Expand all" } else { "Collapse all" }).to_string().into();
        let fold = ui::glyph_frame("feed-fold", 24., 24., 6.)
            .hover(|s| s.bg(FILL_2))
            .active(|s| s.bg(FILL_3))
            .child(icon("fold", 14., TEXT_2))
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.feed.fold_all();
                cx.notify();
            }));
        let files = self.feed.files.len();
        div()
            .h(px(34.))
            .pl(px(6.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .text_color(TEXT_3)
            .child(if files == 1 { i18n::t("1 file").to_string() } else { i18n::tf("{} files", &[&files.to_string()]) })
            .child(div().text_color(SUCCESS_TEXT).child(format!("+{added}")))
            .child(div().text_color(FAILED_TEXT).child(format!("−{removed}")))
            .child(div().flex_1())
            .child(fold)
    }

    /// File `i`'s head, which folds its card; `pinned` draws it held over the top of the list.
    fn card_head(&self, i: usize, pinned: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let f = &self.feed.files[i];
        let shut = self.feed.shut.contains(&f.path);
        let (dir, name) = f.path.rsplit_once('/').map_or(("", f.path.as_str()), |(d, n)| (d, n));
        let path = f.path.clone();
        let rotate = |turned: f32| Transformation::rotate(radians(-std::f32::consts::FRAC_PI_2 * turned));
        let chevron = icon("chevron-down", 13., TEXT_3);
        let chevron = match self.feed.turning.as_ref().filter(|(p, at)| *p == f.path && at.elapsed() < TURN && !cx.reduce_motion()) {
            Some(&(_, at)) => chevron
                .with_animation(("feed-chev", self.feed.turns), Animation::new(TURN), move |i, _| {
                    i.with_transformation(rotate(turned(shut, Some(at.elapsed()))))
                })
                .into_any_element(),
            None => chevron.when(shut, |i| i.with_transformation(rotate(1.))).into_any_element(),
        };
        div()
            .id(ElementId::Name(format!("feed-head:{pinned}:{}", f.path).into()))
            .when(!pinned, |d| d.mt(px(8.)).border_t(px(1.)).rounded_t(px(10.)))
            .when(!pinned && shut, |d| d.rounded_b(px(10.)))
            .h(px(40.))
            .pl(px(6.))
            .pr(px(12.))
            .flex()
            .items_center()
            .gap(px(7.))
            .bg(SURFACE)
            .border_l(px(1.))
            .border_r(px(1.))
            .border_b(px(1.))
            .border_color(SEPARATOR)
            .whitespace_nowrap()
            .cursor_pointer()
            .child(div().size(px(22.)).flex().flex_none().items_center().justify_center().child(chevron))
            .child(file_icon(name, false, false, 16.))
            .child(div().min_w_0().truncate().text_color(TEXT).font_weight(FontWeight::MEDIUM).child(name.to_string()))
            .child(div().flex_1().min_w_0().truncate().text_color(TEXT_3).when(!dir.is_empty(), |d| d.child(format!("{dir}/"))))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.))
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .when(f.added > 0, |d| d.child(div().text_color(SUCCESS_TEXT).child(format!("+{}", f.added))))
                    .when(f.removed > 0, |d| d.child(div().text_color(FAILED_TEXT).child(format!("−{}", f.removed)))),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.feed.toggle(&path);
                if pinned && let Some(at) = this.feed.items.iter().position(|it| *it == Item::Head(i)) {
                    this.feed.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
                }
                cx.notify();
            }))
    }

    /// Line `j` of file `i`: one number, the old one for a removed line, and the text wrapping under it.
    fn line(&self, i: usize, j: usize) -> Div {
        let Some(card) = self.feed.files.get(i).and_then(|f| self.feed.cards.get(&f.path)) else { return div() };
        let Some(l) = card.lines.get(j) else { return div() };
        let (bg, mark, number) = match l.kind {
            Kind::Add => (Some(DIFF_ADD_BG), Some(SUCCESS), SUCCESS_TEXT),
            Kind::Del => (Some(DIFF_DEL_BG), Some(FAILED), FAILED_TEXT),
            Kind::Context | Kind::Hunk => (None, None, TEXT_5),
        };
        let n = if l.kind == Kind::Del { l.old } else { l.new };
        let text = if l.kind == Kind::Hunk {
            div().text_size(px(11.5)).text_color(TEXT_4).child(l.text.clone())
        } else {
            let text = SharedString::from(l.text.clone());
            let styled = StyledText::new(text.clone()).with_highlights(card.hl.get(j).cloned().unwrap_or_default());
            let layout = styled.layout().clone();
            div().text_color(TEXT_BODY).child(
                selectable(SharedString::from(format!("feed-code:{}:{j}", self.feed.files[i].path)), text, layout, styled)
                    .ordered(((i as u64) << 32) | j as u64),
            )
        };
        div()
            .relative()
            .flex()
            .items_start()
            .font_family(code_font())
            .text_size(px(12.5))
            .line_height(px(20.))
            .when_some(bg, |d, bg| d.bg(bg))
            .children(mark.map(|m| div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(m)))
            .child(div().w(px(38.)).flex_none().pr(px(10.)).flex().justify_end().text_color(number).child(n.map(|n| n.to_string()).unwrap_or_default()))
            .child(text.flex_1().min_w_0().pl(px(8.)).pr(px(12.)))
    }

    /// Reads file `i`'s diff off the UI thread, once it scrolls into view.
    fn read_card(&mut self, i: usize, cx: &mut Context<Self>) {
        let (Some(f), Some(of)) = (self.feed.needs_read(i, Instant::now()), self.feed.of.clone()) else { return };
        let (path, stat, options) = (f.path.clone(), (f.added, f.removed), self.inputs.options);
        let (shown, paint) = (self.feed.shown(&path), self.feed.paint);
        self.feed.reading.insert(path.clone());
        let (cwd, at) = of.clone();
        let read = path.clone();
        let task = cx.background_executor().spawn(async move { read_diff(&cwd, read, at, HashSet::new(), options, &shown).lines() });
        cx.spawn(async move |this, cx| {
            let (lines, hl) = task.await;
            this.update(cx, |c, cx| {
                if c.feed.land(&of, path, Card { stat, lines, hl, at: Instant::now(), paint }) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{Feed, Item, TURN, items, sticky, turned};
    use crate::git_ui::diff::At;
    use crate::syntax::Spans;
    use git::{FileStat, Kind, Line};
    use std::collections::HashSet;
    use std::time::{Duration, Instant};

    fn card(at: Instant) -> super::Card {
        super::Card { stat: (1, 0), lines: Vec::new(), hl: Vec::new(), at, paint: 0 }
    }

    fn file(path: &str) -> FileStat {
        FileStat { path: path.into(), added: 1, removed: 0, staged: false, unstaged: true, status: 'M', old_path: None }
    }

    #[test]
    fn a_card_shows_its_lines_once_read_and_only_its_head_when_shut() {
        let files = [file("a.rs"), file("b.rs"), file("c.rs")];
        let shut = HashSet::from(["b.rs".to_string()]);
        let read = |p: &str| (p == "a.rs").then_some(2);
        assert_eq!(
            items(&files, &shut, read),
            [Item::Summary, Item::Head(0), Item::Line(0, 0), Item::Line(0, 1), Item::Foot(0), Item::Head(1), Item::Head(2), Item::Pending(2), Item::Foot(2)]
        );
    }

    #[test]
    fn the_head_of_the_card_scrolled_into_stays_pinned_until_the_next_head() {
        let rows = [Item::Summary, Item::Head(0), Item::Line(0, 0), Item::Foot(0), Item::Head(1)];
        assert_eq!(rows.iter().enumerate().map(|(top, _)| sticky(&rows, top)).collect::<Vec<_>>(), [None, None, Some(0), Some(0), None]);
    }

    #[test]
    fn folding_all_shuts_every_card_and_opens_them_once_all_are_shut() {
        let mut feed = Feed::default();
        feed.lay_out(&[file("a.rs"), file("b.rs")], ("/r".into(), At::Working));
        feed.toggle("a.rs");
        feed.fold_all();
        assert!(feed.all_shut());
        feed.fold_all();
        assert!(feed.shut.is_empty());
    }

    #[test]
    fn a_card_is_read_again_once_its_counts_change_and_not_while_a_read_runs() {
        let (mut feed, now) = (Feed::default(), Instant::now());
        let of = ("/r".to_string(), At::Working);
        feed.lay_out(&[file("a.rs")], of.clone());
        assert!(feed.needs_read(0, now).is_some());
        feed.reading.insert("a.rs".into());
        assert!(feed.needs_read(0, now).is_none());
        feed.land(&of, "a.rs".into(), card(now));
        assert!(feed.needs_read(0, now).is_none());
        feed.lay_out(&[FileStat { added: 3, ..file("a.rs") }], of);
        assert!(feed.needs_read(0, now).is_some());
    }

    #[test]
    fn a_card_is_read_again_once_its_lines_have_stood_a_while_and_redraws_only_if_they_changed() {
        let (mut feed, now) = (Feed::default(), Instant::now());
        let of = ("/r".to_string(), At::Working);
        feed.lay_out(&[file("a.rs")], of.clone());
        assert!(feed.land(&of, "a.rs".into(), card(now)));
        assert!(feed.needs_read(0, now + Duration::from_secs(1)).is_none());
        assert!(feed.needs_read(0, now + Duration::from_secs(3)).is_some());
        assert!(!feed.land(&of, "a.rs".into(), card(now)), "the same lines read again change nothing");
    }

    fn coloured(hl: Vec<Spans>) -> super::Card {
        let lines = vec![Line { kind: Kind::Add, old: None, new: Some(1), text: "let a;".into() }];
        super::Card { lines, hl, ..card(Instant::now()) }
    }

    #[test]
    fn a_card_read_again_with_the_same_lines_keeps_its_colours() {
        let mut feed = Feed::default();
        let of = ("/r".to_string(), At::Working);
        feed.lay_out(&[file("a.rs")], of.clone());
        let spans = vec![vec![(0..3, Default::default())]];
        feed.land(&of, "a.rs".into(), coloured(spans.clone()));
        assert_eq!(feed.shown("a.rs"), coloured(Vec::new()).lines);
        assert!(!feed.land(&of, "a.rs".into(), coloured(Vec::new())));
        assert_eq!(feed.cards["a.rs"].hl, spans);
    }

    #[test]
    fn a_change_of_colours_has_a_card_read_and_coloured_again() {
        let (mut feed, now) = (Feed::default(), Instant::now());
        let of = ("/r".to_string(), At::Working);
        feed.lay_out(&[file("a.rs")], of.clone());
        feed.land(&of, "a.rs".into(), coloured(vec![Vec::new()]));
        feed.paint += 1;
        assert!(feed.needs_read(0, now).is_some());
        assert!(feed.shown("a.rs").is_empty());
        assert!(feed.land(&of, "a.rs".into(), super::Card { paint: 1, ..coloured(vec![Vec::new()]) }));
        assert!(feed.needs_read(0, now).is_none());
    }

    #[test]
    fn switching_worktree_or_comparison_drops_what_was_read() {
        let mut feed = Feed::default();
        let of = ("/r".to_string(), At::Working);
        feed.lay_out(&[file("a.rs")], of.clone());
        feed.land(&of, "a.rs".into(), card(Instant::now()));
        feed.lay_out(&[file("a.rs")], ("/r".into(), At::Compare("main".into())));
        assert!(feed.needs_read(0, Instant::now()).is_some());
        feed.land(&of, "a.rs".into(), card(Instant::now()));
        assert!(feed.needs_read(0, Instant::now()).is_some(), "a read for the old comparison is dropped");
    }

    #[test]
    fn a_clicked_chevron_turns_over_its_duration_toward_where_its_card_now_points() {
        assert_eq!((turned(true, None), turned(false, None)), (1., 0.));
        assert_eq!((turned(true, Some(Duration::ZERO)), turned(false, Some(Duration::ZERO))), (0., 1.));
        let half = turned(true, Some(TURN / 2));
        assert!(half > 0.5 && half < 1., "eases out: past halfway at half the time");
        assert_eq!(turned(false, Some(TURN * 2)), 0.);
    }

    #[test]
    fn folding_one_card_turns_its_chevron_but_folding_all_turns_none() {
        let mut feed = Feed::default();
        feed.lay_out(&[file("a.rs"), file("b.rs")], ("/r".into(), At::Working));
        feed.toggle("a.rs");
        assert_eq!((feed.turning.as_ref().map(|(p, _)| p.as_str()), feed.turns), (Some("a.rs"), 1));
        feed.fold_all();
        assert!(feed.turning.is_none());
    }
}
