use super::strip::GAP;
use std::collections::{HashMap, HashSet};
use workspace::tree::{Edge, MIN_H, PaneId, Rect, Target};

/// A strip's height: the top of every pane, where a held tab joins the pane's tabs.
pub(crate) const STRIP_H: f32 = 40.;

/// How tall pane `p`'s strip is: none while the pane is `bare`.
pub(crate) fn strip_h(p: PaneId, bare: &HashSet<PaneId>) -> f32 {
    if bare.contains(&p) { 0. } else { STRIP_H }
}

/// Each strip's tabs as laid out, as (left, width) in the window.
pub(crate) type Slots = HashMap<PaneId, Vec<(f32, f32)>>;

/// Where a held tab would go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Aim {
    /// Back over the strip it came from, which places it itself.
    Home,
    To(Target),
}

/// Where a tab of pane `from` (none for a + menu row), with how many tabs that pane holds, drops at `(x, y)` with its middle at `mid`; `bare` panes have no strip to join.
/// Over a strip it joins past the tabs whose middle it passed; near a pane's edge it splits that pane unless the pane is too small, each half `min_w` wide, else it joins the pane.
/// Over its own pane it drops only to split it while leaving a tab behind, and outside every pane nowhere.
pub(crate) fn aim(
    layout: &[(PaneId, Rect)],
    (x, y): (f32, f32),
    from: Option<(PaneId, usize)>,
    mid: f32,
    slots: &Slots,
    bare: &HashSet<PaneId>,
    min_w: impl Fn(PaneId) -> f32,
) -> Option<Aim> {
    let (from, tabs) = (from.map(|(p, _)| p), from.map_or(0, |(_, n)| n));
    let &(pane, r) = layout.iter().find(|(_, r)| r.x <= x && x < r.x + r.w && r.y <= y && y < r.y + r.h)?;
    let slots = slots.get(&pane).map_or(&[][..], Vec::as_slice);
    let strip = strip_h(pane, bare);
    if y - r.y < strip {
        let index = slots.iter().filter(|(l, w)| l + w / 2. < mid).count();
        return Some(if Some(pane) == from { Aim::Home } else { Aim::To(Target::Into { pane, index }) });
    }
    match zone(r, strip, min_w(pane), (x, y)) {
        Some(edge) if Some(pane) != from || tabs > 1 => Some(Aim::To(Target::Split { pane, edge })),
        None if Some(pane) != from => Some(Aim::To(Target::Into { pane, index: slots.len() })),
        _ => None,
    }
}

/// How much of a pane's body, from each side, splits it when a tab drops there.
const EDGE: f32 = 0.24;

/// The side of pane `r`, under a strip `strip` tall, whose outer part `(x, y)` is in, the nearer one in a corner;
/// `None` in the middle, or when the pane is too small to split that way, each half needing `min_w`.
fn zone(r: Rect, strip: f32, min_w: f32, (x, y): (f32, f32)) -> Option<Edge> {
    let (fx, fy) = ((x - r.x) / r.w, (y - r.y - strip) / (r.h - strip));
    let (wide, tall) = (r.w >= 2. * min_w, r.h >= 2. * MIN_H);
    [(Edge::Left, fx, wide), (Edge::Right, 1. - fx, wide), (Edge::Top, fy, tall), (Edge::Bottom, 1. - fy, tall)]
        .into_iter()
        .filter(|&(_, d, fits)| fits && d < EDGE)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, ..)| edge)
}

/// What a drop lights up in pane `r`, whose strip is `strip` tall: the half of its body a split takes, else all of it, inset so the pane's edges show.
pub(crate) fn highlight(r: Rect, strip: f32, edge: Option<Edge>) -> Rect {
    let body = Rect { y: r.y + strip, h: r.h - strip, ..r };
    let part = match edge {
        Some(Edge::Left) => Rect { w: body.w / 2., ..body },
        Some(Edge::Right) => Rect { x: body.x + body.w / 2., w: body.w / 2., ..body },
        Some(Edge::Top) => Rect { h: body.h / 2., ..body },
        Some(Edge::Bottom) => Rect { y: body.y + body.h / 2., h: body.h / 2., ..body },
        None => body,
    };
    Rect { x: part.x + 4., y: part.y + 4., w: part.w - 8., h: part.h - 8. }
}

/// Where a caret marks `index` among a strip's tabs: in the gap before that tab, else after the last; `None` in an empty strip.
pub(crate) fn caret(slots: &[(f32, f32)], index: usize) -> Option<f32> {
    match slots.get(index) {
        Some(&(l, _)) => Some(l - GAP / 2.),
        None => slots.last().map(|&(l, w)| l + w + GAP / 2.),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use workspace::tree::MIN_W;

    /// Two 800x400 panes side by side, `0` holding three 100px tabs, `1` holding two.
    fn two() -> (Vec<(PaneId, Rect)>, Slots) {
        let layout = vec![(0, Rect { x: 0., y: 0., w: 800., h: 400. }), (1, Rect { x: 800., y: 0., w: 800., h: 400. })];
        let slots = HashMap::from([(0, vec![(10., 100.), (112., 100.), (214., 100.)]), (1, vec![(810., 100.), (912., 100.)])]);
        (layout, slots)
    }

    fn at(pane: PaneId, index: usize) -> Option<Aim> {
        Some(Aim::To(Target::Into { pane, index }))
    }

    fn split(pane: PaneId, edge: Edge) -> Option<Aim> {
        Some(Aim::To(Target::Split { pane, edge }))
    }

    #[test]
    fn a_pane_narrower_than_twice_its_minimum_takes_the_tab_instead_of_splitting() {
        let (layout, slots) = two();
        let need = |at: f32| move |p| if p == 1 { at } else { MIN_W };
        assert_eq!(aim(&layout, (1580., 220.), Some((0, 3)), 1580., &slots, &HashSet::new(), need(400.)), split(1, Edge::Right));
        assert_eq!(aim(&layout, (1580., 220.), Some((0, 3)), 1580., &slots, &HashSet::new(), need(401.)), at(1, 2));
    }

    #[test]
    fn a_tab_over_another_strip_lands_past_the_tabs_whose_middle_it_passed() {
        let (layout, slots) = two();
        assert_eq!(aim(&layout, (850., 20.), Some((0, 3)), 840., &slots, &HashSet::new(), |_| MIN_W), at(1, 0));
        assert_eq!(aim(&layout, (900., 20.), Some((0, 3)), 900., &slots, &HashSet::new(), |_| MIN_W), at(1, 1));
        assert_eq!(aim(&layout, (1300., 20.), Some((0, 3)), 1300., &slots, &HashSet::new(), |_| MIN_W), at(1, 2));
    }

    #[test]
    fn a_tab_over_its_own_strip_is_left_to_the_strip() {
        let (layout, slots) = two();
        assert_eq!(aim(&layout, (300., 20.), Some((0, 3)), 300., &slots, &HashSet::new(), |_| MIN_W), Some(Aim::Home));
    }

    #[test]
    fn near_a_pane_side_a_tab_splits_that_way_and_elsewhere_joins_the_pane() {
        let (layout, slots) = two();
        assert_eq!(aim(&layout, (820., 220.), Some((0, 3)), 820., &slots, &HashSet::new(), |_| MIN_W), split(1, Edge::Left));
        assert_eq!(aim(&layout, (1580., 220.), Some((0, 3)), 1580., &slots, &HashSet::new(), |_| MIN_W), split(1, Edge::Right));
        assert_eq!(aim(&layout, (1100., 50.), Some((0, 3)), 1100., &slots, &HashSet::new(), |_| MIN_W), split(1, Edge::Top));
        assert_eq!(aim(&layout, (1100., 390.), Some((0, 3)), 1100., &slots, &HashSet::new(), |_| MIN_W), split(1, Edge::Bottom));
        assert_eq!(aim(&layout, (1100., 220.), Some((0, 3)), 1100., &slots, &HashSet::new(), |_| MIN_W), at(1, 2));
    }

    #[test]
    fn a_pane_too_small_to_split_takes_the_tab_instead() {
        let layout = vec![(0, Rect { x: 0., y: 0., w: 400., h: 180. })];
        assert_eq!(aim(&layout, (10., 110.), Some((1, 1)), 10., &HashMap::new(), &HashSet::new(), |_| MIN_W), at(0, 0));
        assert_eq!(aim(&layout, (200., 175.), Some((1, 1)), 200., &HashMap::new(), &HashSet::new(), |_| MIN_W), at(0, 0));
    }

    #[test]
    fn in_a_corner_the_nearer_edge_wins_among_those_the_pane_can_split() {
        let (layout, slots) = two();
        assert_eq!(aim(&layout, (810., 380.), None, 810., &slots, &HashSet::new(), |_| MIN_W), split(1, Edge::Left));
        assert_eq!(aim(&layout, (900., 398.), None, 900., &slots, &HashSet::new(), |_| MIN_W), split(1, Edge::Bottom));
        let narrow = vec![(0, Rect { x: 0., y: 0., w: 400., h: 400. })];
        assert_eq!(aim(&narrow, (10., 380.), None, 10., &HashMap::new(), &HashSet::new(), |_| MIN_W), split(0, Edge::Bottom));
    }

    #[test]
    fn over_its_own_pane_a_tab_drops_only_to_split_it_and_only_if_it_leaves_a_tab() {
        let (layout, slots) = two();
        assert_eq!(aim(&layout, (300., 220.), Some((0, 3)), 300., &slots, &HashSet::new(), |_| MIN_W), None);
        assert_eq!(aim(&layout, (780., 220.), Some((0, 3)), 780., &slots, &HashSet::new(), |_| MIN_W), split(0, Edge::Right));
        assert_eq!(aim(&layout, (780., 220.), Some((0, 1)), 780., &slots, &HashSet::new(), |_| MIN_W), None);
    }

    #[test]
    fn a_menu_row_joins_or_splits_any_pane() {
        let (layout, slots) = two();
        assert_eq!(aim(&layout, (150., 20.), None, 150., &slots, &HashSet::new(), |_| MIN_W), at(0, 1));
        assert_eq!(aim(&layout, (300., 220.), None, 300., &slots, &HashSet::new(), |_| MIN_W), at(0, 3));
        assert_eq!(aim(&layout, (20., 220.), None, 20., &slots, &HashSet::new(), |_| MIN_W), split(0, Edge::Left));
    }

    #[test]
    fn a_bare_pane_has_no_strip_so_its_top_is_body() {
        let (layout, slots) = two();
        let bare = HashSet::from([1]);
        assert_eq!(aim(&layout, (820., 20.), Some((0, 3)), 820., &slots, &bare, |_| MIN_W), split(1, Edge::Left));
        assert_eq!(aim(&layout, (1100., 20.), Some((0, 3)), 1100., &slots, &bare, |_| MIN_W), split(1, Edge::Top));
    }

    #[test]
    fn a_tab_outside_every_pane_drops_nowhere() {
        let (layout, slots) = two();
        assert_eq!(aim(&layout, (1700., 220.), Some((0, 3)), 1700., &slots, &HashSet::new(), |_| MIN_W), None);
    }

    #[test]
    fn the_highlight_fills_the_half_a_split_takes_or_the_whole_body() {
        let r = Rect { x: 600., y: 0., w: 600., h: 442. };
        assert_eq!(highlight(r, 36., Some(Edge::Right)), Rect { x: 904., y: 40., w: 292., h: 398. });
        assert_eq!(highlight(r, 36., Some(Edge::Bottom)), Rect { x: 604., y: 243., w: 592., h: 195. });
        assert_eq!(highlight(r, 36., None), Rect { x: 604., y: 40., w: 592., h: 398. });
        assert_eq!(highlight(r, 0., None), Rect { x: 604., y: 4., w: 592., h: 434. });
    }

    #[test]
    fn the_caret_sits_in_the_gap_before_its_tab_or_after_the_last() {
        let slots = [(10., 100.), (112., 100.)];
        assert_eq!((caret(&slots, 0), caret(&slots, 1), caret(&slots, 2), caret(&[], 0)), (Some(9.), Some(111.), Some(213.), None));
    }
}
