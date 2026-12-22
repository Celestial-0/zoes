use super::Sidebar;
use super::aside::{AsideFrame, Body, GroupBody, PinnedItem, ProjectFrame, ScratchRow, SidebarEvent, Tail};
use super::sections::Section;
use crate::slide::Slide;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use theme::*;

/// A list of sidebar rows put in another order by dragging one of them.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum List {
    /// A project's worktree and Local rows.
    Trees(String),
    /// The project blocks in a section.
    Projects(Section),
    /// The Chats section's folders.
    Threads,
}

impl List {
    fn gap(&self) -> f32 {
        match self {
            List::Projects(Section::Pinned | Section::Group(_)) => 2.,
            List::Trees(_) | List::Projects(Section::Other) | List::Threads => 1.,
        }
    }

    /// The keys of the rows the list shows in `f`, in order.
    fn keys(&self, f: &AsideFrame) -> Vec<String> {
        let paths = |blocks: &[ProjectFrame]| blocks.iter().map(|b| b.path.clone()).collect();
        let sections = match &f.body {
            Body::Sections(s) => Some(s),
            Body::Empty(_) => None,
        };
        let pinned = || sections.and_then(|s| s.pinned.as_ref()).into_iter().flat_map(|p| &p.items);
        let groups = || sections.into_iter().flat_map(|s| &s.groups);
        let other = || match sections.map(|s| &s.tail) {
            Some(Tail::Other { blocks, .. }) => blocks.as_slice(),
            _ => &[],
        };
        match self {
            List::Threads => f
                .scratch
                .iter()
                .flat_map(|s| &s.rows)
                .filter_map(|r| match r {
                    ScratchRow::Folder { path, .. } => Some(path.clone()),
                    ScratchRow::Loose { .. } => None,
                })
                .collect(),
            // Every item, pinned trees too, so the keys line up with the rows the list lays out.
            List::Projects(Section::Pinned) => pinned()
                .map(|i| match i {
                    PinnedItem::Project(b) => b.path.clone(),
                    PinnedItem::Tree { key, .. } => key.clone(),
                })
                .collect(),
            List::Projects(Section::Group(id)) => groups()
                .find(|g| g.id == *id)
                .map(|g| match &g.body {
                    GroupBody::Blocks(blocks) => paths(blocks),
                    GroupBody::Hidden | GroupBody::Hint => vec![],
                })
                .unwrap_or_default(),
            List::Projects(Section::Other) => paths(other()),
            List::Trees(project) => pinned()
                .filter_map(|i| match i {
                    PinnedItem::Project(b) => Some(b),
                    PinnedItem::Tree { .. } => None,
                })
                .chain(groups().flat_map(|g| match &g.body {
                    GroupBody::Blocks(blocks) => blocks.as_slice(),
                    GroupBody::Hidden | GroupBody::Hint => &[],
                }))
                .chain(other())
                .find(|b| b.path == *project)
                .map(|b| b.rows.iter().map(|r| r.key.clone()).collect())
                .unwrap_or_default(),
        }
    }
}

/// A project's block in its section.
#[derive(Clone, Copy, Default)]
pub(crate) struct Size {
    /// Its height without the pad under its open rows.
    pub(super) bare: f32,
    pub(super) pad: f32,
}

/// What a section lays out.
#[derive(Clone, Default)]
pub(crate) struct Lay {
    rows: Vec<Size>,
    /// The height of what it shows in their place while it has none.
    placeholder: f32,
}

fn lay(s: Section, f: &AsideFrame) -> Lay {
    let Body::Sections(b) = &f.body else { return Lay::default() };
    let sizes = |blocks: &[ProjectFrame]| blocks.iter().map(ProjectFrame::size).collect();
    match s {
        Section::Pinned => {
            let item = |i: &PinnedItem| match i {
                PinnedItem::Project(p) => p.size(),
                PinnedItem::Tree { row, .. } => Size { bare: if row.is_some() { ui::SIDEBAR_ROW_H } else { 0. }, pad: 0. },
            };
            Lay { rows: b.pinned.iter().flat_map(|p| &p.items).map(item).collect(), placeholder: 0. }
        }
        Section::Group(id) => match b.groups.iter().find(|g| g.id == id).map(|g| &g.body) {
            Some(GroupBody::Blocks(blocks)) => Lay { rows: sizes(blocks), placeholder: ui::SIDEBAR_ROW_H },
            Some(GroupBody::Hint) => Lay { rows: vec![], placeholder: ui::SIDEBAR_ROW_H },
            Some(GroupBody::Hidden) | None => Lay::default(),
        },
        Section::Other => match &b.tail {
            Tail::Other { blocks, .. } => Lay { rows: sizes(blocks), placeholder: 0. },
            _ => Lay::default(),
        },
    }
}

/// How far below `s`'s top each of `lay`'s rows sits, and the height they take together. The last row in a box drops its pad, so the box's own padding is all that sits under it.
fn stack(s: Section, lay: &Lay) -> (Vec<f32>, f32) {
    let gap = List::Projects(s).gap();
    let ends_box = lay.rows.iter().rposition(|r| r.bare > 0.).filter(|_| s != Section::Other);
    let mut y = 0.;
    let tops = lay
        .rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let top = y;
            y += row.bare + if Some(i) == ends_box { 0. } else { row.pad } + gap;
            top
        })
        .collect();
    (tops, if lay.rows.is_empty() { lay.placeholder } else { y - gap })
}

/// The place among a section's `count` projects, laid at `slots`, that one lands at when its own row is centred at `head`. A section that orders itself, as a sorted one and Pinned do, takes it at its end.
fn place(slots: &[(f32, f32)], count: usize, manual: bool, head: f32) -> usize {
    if manual && slots.len() == count { slots.iter().filter(|(top, height)| top + height / 2. < head).count() } else { count }
}

/// The project a drop at place `at` among `keys` lands beside, and whether after it; none in a section with no projects.
fn beside(keys: &[String], at: usize) -> Option<(String, bool)> {
    keys.get(at).map(|k| (k.clone(), false)).or_else(|| keys.last().map(|k| (k.clone(), true)))
}

/// What a row drag carries. The held row draws itself in its list, so the drag has no preview.
#[derive(Clone)]
pub(crate) struct DragRow {
    pub(crate) list: List,
}

/// Moves `value` toward `target` by `k` of what's left, landing once within half a pixel; true while it still moves.
fn approach(value: &mut f32, target: f32, k: f32) -> bool {
    *value = if (target - *value).abs() < 0.5 { target } else { *value + (target - *value) * k };
    *value != target
}

/// How quickly a box and its rows close on where a carried project sends them: about 95% of the way in 150ms. They
/// move further than a list's rows trading places, so they take longer over it.
const CARRY: f32 = 0.05;

/// The share of the way a slide closes in the time since `last`.
fn step(last: Option<Instant>, now: Instant, reduce_motion: bool) -> f32 {
    let dt = last.map_or(0., |t| now.duration_since(t).as_secs_f32());
    if reduce_motion { 1. } else { 1. - (-dt / CARRY).exp() }
}

/// The room the sections make for a project carried off its own: the one it's over opens a gap where it would land,
/// and its own closes over the place it left. Each section grows or shrinks by as much, so its box follows.
#[derive(Default)]
struct Carry {
    /// The section it's over, and its place among that section's projects.
    over: Option<(Section, usize)>,
    /// How much taller than its rows each section draws.
    rooms: HashMap<Section, f32>,
    /// How far each of a section's rows is drawn from its slot.
    shifts: HashMap<Section, Vec<f32>>,
    last_frame: Option<Instant>,
}

impl Carry {
    /// Steps a frame for the project carried from row `from` of `home`; true while anything still moves.
    fn ease(&mut self, home: Section, from: usize, lay: impl Fn(Section) -> Lay, now: Instant, reduce_motion: bool) -> bool {
        let k = step(self.last_frame, now, reduce_motion);
        let over = self.over;
        let carried = lay(home).rows.get(from).copied().unwrap_or_default();
        let sections: HashSet<Section> = self.rooms.keys().chain(self.shifts.keys()).copied().chain([home]).chain(over.map(|o| o.0)).collect();
        let mut moving = false;
        for s in sections {
            let here = lay(s);
            let joins = over.filter(|o| o.0 == s).map(|o| o.1.min(here.rows.len()));
            let leaves = over.is_some() && s == home && from < here.rows.len();
            let mut after_drop = here.clone();
            if let Some(at) = joins {
                after_drop.rows.insert(at, carried);
            } else if leaves {
                after_drop.rows.remove(from);
            }
            let slot_after_drop = |i: usize| match joins {
                Some(at) => Some(i + usize::from(i >= at)),
                None if leaves => (i != from).then(|| i - usize::from(i > from)),
                None => Some(i),
            };
            let ((tops, height), (landed, grown)) = (stack(s, &here), stack(s, &after_drop));
            moving |= approach(self.rooms.entry(s).or_default(), grown - height, k);
            let shifts = self.shifts.entry(s).or_default();
            shifts.resize(tops.len(), 0.);
            for (i, shift) in shifts.iter_mut().enumerate() {
                let to = slot_after_drop(i).and_then(|j| landed.get(j)).map_or(0., |to| to - tops[i]);
                moving |= approach(shift, to, k);
            }
        }
        self.last_frame = moving.then_some(now);
        moving
    }

    fn room(&self, s: Section) -> f32 {
        self.rooms.get(&s).copied().unwrap_or(0.)
    }

    fn shift(&self, s: Section, ix: usize) -> f32 {
        self.shifts.get(&s).and_then(|shifts| shifts.get(ix)).copied().unwrap_or(0.)
    }
}

/// How a list's row is drawn while a row is held, or a dropped one settles.
#[derive(Debug, PartialEq)]
pub(crate) enum Drawn {
    /// This far from its slot.
    Shifted(f32),
    /// Lifted over the rest, this far from its slot.
    Lifted(f32),
    /// Lifted and carried off its list, its top here in the window whatever its slot does.
    Carried(f32),
}

/// A row held in its list and the rows sliding round it; once released, every row sliding home.
pub(crate) struct Held {
    list: List,
    slide: Slide,
    /// The list's keys as the hold began.
    keys: Vec<String>,
    /// The order a release asked for, which the list must show next.
    landing: Option<Vec<String>>,
    /// Whether its own list takes it at another place; a sorted or pinned project can only leave for another section.
    reorders: bool,
    carry: Carry,
}

impl Held {
    fn new(list: List, from: usize, grab: f32, pointer: f32, keys: Vec<String>) -> Self {
        let gap = list.gap();
        Self { list, slide: Slide::new(from, grab, pointer, gap), keys, landing: None, reorders: true, carry: Carry::default() }
    }

    /// The section a held project came from.
    fn home(&self) -> Option<Section> {
        match self.list {
            List::Projects(s) => Some(s),
            List::Trees(_) | List::Threads => None,
        }
    }

    /// Follows the pointer at `y`, `inside` the sidebar or not, with the list scrolled to show `seen`, top to bottom; true when that changes what's drawn.
    fn point(&mut self, y: f32, inside: bool, seen: (f32, f32)) -> bool {
        // Past a project list's edge lies another section, which takes the drop itself.
        let reach = if matches!(self.list, List::Projects(_)) { 0. } else { ui::SIDEBAR_ROW_H / 2. };
        // The held row draws unclipped, so off the scrolled view it would float over the rest and land among rows out of sight.
        let unseen = y < seen.0 || y > seen.1;
        let away = !self.reorders || !inside || unseen || self.slide.span().is_some_and(|(top, bottom)| y < top - reach || y > bottom + reach);
        let changed = self.slide.pointer != y || self.slide.away != away;
        (self.slide.pointer, self.slide.away) = (y, away);
        changed
    }

    /// Lets the row go, once; the keys of the row moved and the row it takes the place of, when that moves it.
    fn release(&mut self) -> Option<(String, String)> {
        let (from, to) = self.slide.release()?;
        let mut order = self.keys.clone();
        let key = order.remove(from);
        order.insert(to, key);
        self.landing = Some(order);
        (from != to).then(|| (self.keys[from].clone(), self.keys[to].clone()))
    }

    /// Notes the section a carried project is `over` and its place there; true when that changes what's drawn.
    fn carry_over(&mut self, over: Option<(Section, usize)>) -> bool {
        let over = over.filter(|_| self.floating().is_some());
        let changed = self.carry.over != over;
        self.carry.over = over;
        changed
    }

    /// Lets a project carried over another section go there, once: its key, the section and its place in it.
    fn drop_off(&mut self) -> Option<(String, Section, usize)> {
        let (section, at) = self.carry.over.filter(|_| self.floating().is_some())?;
        Some((self.keys.get(self.slide.from)?.clone(), section, at))
    }

    /// Steps the slide a frame, with the list's rows laid at `slots` and showing `shown`, the sections laid out as `lay` says; whether any row is still on its way, or `None` once the hold is over.
    fn frame(
        &mut self,
        slots: Vec<(f32, f32)>,
        shown: &[String],
        lay: impl Fn(Section) -> Lay,
        dragging: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> Option<bool> {
        // gpui ends a drag on any mouse up, even one the sidebar never sees; a hold outliving it would keep its row lifted.
        if !self.slide.lay(slots) || !(self.slide.released || dragging) {
            return None;
        }
        // The offsets are for the order the release asked for; any other means the move didn't happen as asked.
        if self.landing.as_ref().unwrap_or(&self.keys) != shown {
            return None;
        }
        let mut moving = self.slide.ease(now, reduce_motion);
        if let Some(home) = self.home() {
            if !dragging {
                self.carry.over = None;
            }
            moving |= self.carry.ease(home, self.slide.from, lay, now, reduce_motion);
        }
        // Kept where it's drawn, so a release here slides it home from there.
        if let Some(o) = self.floating().and(self.slide.float()) {
            self.slide.offsets[self.slide.from] = o;
        }
        (moving || !self.slide.released).then_some(moving)
    }

    /// The top of a project held off its list, where the pointer holds it: another section can take it.
    fn floating(&self) -> Option<f32> {
        let off = self.home().is_some() && self.slide.away && !self.slide.released;
        off.then_some(self.slide.pointer - self.slide.grab)
    }

    /// The held row's top where it's drawn.
    fn drawn_top(&self) -> Option<f32> {
        Some(self.floating().unwrap_or(self.slide.top()? + self.slide.offsets.get(self.slide.from).copied().unwrap_or(0.)))
    }

    /// How item `ix` of `list` is drawn; `None` for a list the hold leaves alone.
    fn drawn(&self, list: &List, ix: usize) -> Option<Drawn> {
        let shift = match list {
            List::Projects(s) => self.carry.shift(*s, ix),
            List::Trees(_) | List::Threads => 0.,
        };
        if self.list != *list {
            return (shift != 0.).then_some(Drawn::Shifted(shift));
        }
        if ix == self.slide.from
            && let Some(top) = self.floating()
        {
            return Some(Drawn::Carried(top));
        }
        let offset = self.slide.offsets.get(ix).copied().unwrap_or(0.);
        // A project let go where no section takes it slides home over the rows between.
        let returning = ix == self.slide.from && self.slide.away && self.home().is_some();
        Some(if self.slide.held() == Some(ix) || returning { Drawn::Lifted(offset) } else { Drawn::Shifted(offset + shift) })
    }
}

/// A row as last drawn.
struct Was {
    key: String,
    /// Its slot's top.
    top: f32,
    /// How far from its slot it was drawn.
    shift: f32,
}

/// A section's rows as last drawn.
struct Laid {
    /// Where its first row sits, or would.
    top: f32,
    rows: Vec<Was>,
    /// The height its rows took.
    height: f32,
    /// How much taller than that it was drawn.
    room: f32,
}

/// A project let go over another section, and how the sections it leaves and joins were drawn then.
pub(crate) struct Landing {
    key: String,
    /// Its top as let go.
    top: f32,
    before: Vec<(Section, Laid)>,
}

/// Rows sliding from where they were drawn to the places a drop gave them, and each section's box to its new height.
pub(crate) struct Settle {
    /// The dropped project's section and place in it.
    arrived: Option<(Section, usize)>,
    rooms: HashMap<Section, f32>,
    shifts: HashMap<Section, Vec<f32>>,
    last_frame: Option<Instant>,
}

impl Settle {
    /// The sections now list the keys `listed` gives, laid out as it says; each row starts where `landing` had it drawn.
    fn new(landing: &Landing, listed: impl Fn(Section) -> (Vec<String>, Lay)) -> Self {
        let (mut arrived, mut rooms, mut shifts) = (None, HashMap::new(), HashMap::new());
        for (s, laid) in &landing.before {
            let (keys, lay) = listed(*s);
            let (tops, height) = stack(*s, &lay);
            let from: Vec<f32> = keys
                .iter()
                .zip(tops)
                .enumerate()
                .map(|(ix, (key, top))| {
                    let y = laid.top + top;
                    if *key == landing.key {
                        arrived = Some((*s, ix));
                        return landing.top - y;
                    }
                    laid.rows.iter().find(|r| r.key == *key).map_or(0., |r| r.top + r.shift - y)
                })
                .collect();
            rooms.insert(*s, laid.room + laid.height - height);
            shifts.insert(*s, from);
        }
        Self { arrived, rooms, shifts, last_frame: None }
    }

    /// Steps a frame; true while anything still moves.
    fn ease(&mut self, now: Instant, reduce_motion: bool) -> bool {
        let k = step(self.last_frame, now, reduce_motion);
        let mut moving = false;
        for v in self.rooms.values_mut().chain(self.shifts.values_mut().flatten()) {
            moving |= approach(v, 0., k);
        }
        self.last_frame = moving.then_some(now);
        moving
    }

    fn drawn(&self, list: &List, ix: usize) -> Option<Drawn> {
        let List::Projects(s) = list else { return None };
        let shift = self.shifts.get(s)?.get(ix).copied()?;
        Some(if self.arrived == Some((*s, ix)) { Drawn::Lifted(shift) } else { Drawn::Shifted(shift) })
    }
}

/// The sidebar's lists' layouts, and a row held in one.
#[derive(Default)]
pub(crate) struct Reorder {
    lists: RefCell<HashMap<List, ScrollHandle>>,
    /// Each section's box, which takes a project carried over it.
    areas: RefCell<HashMap<Section, ScrollHandle>>,
    held: Option<Held>,
    landing: Option<Landing>,
    settle: Option<Settle>,
    /// The scrolled areas the lists show in: the projects' and the Chats section's.
    pub(super) projects: ScrollHandle,
    pub(super) threads: ScrollHandle,
}

impl Sidebar {
    /// Records where `list`'s rows, `el`'s children, lie, so a row held in it knows which it passes.
    pub(super) fn tracks(&self, list: List, el: Stateful<Div>) -> Stateful<Div> {
        el.track_scroll(self.reorder.lists.borrow_mut().entry(list).or_default())
    }

    /// Records where `section`'s box, `el`, lies, so a project carried over it lands there.
    pub(super) fn takes(&self, section: Section, el: Stateful<Div>) -> Stateful<Div> {
        el.track_scroll(self.reorder.areas.borrow_mut().entry(section).or_default())
    }

    /// Makes `el` drag item `ix` of `list`; the list slides round it only when it `slides`, otherwise it can only be carried to another section.
    pub(super) fn holds(&self, el: Stateful<Div>, list: List, ix: usize, slides: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let this = cx.weak_entity();
        el.on_drag(DragRow { list: list.clone() }, move |_, grab, window, cx| {
            if slides || matches!(list, List::Projects(_)) {
                let pointer = f32::from(window.mouse_position().y);
                this.update(cx, |this, cx| {
                    let keys = this.frame.as_ref().map(|f| list.keys(f)).unwrap_or_default();
                    let held = Held { reorders: slides, ..Held::new(list.clone(), ix, grab.y.into(), pointer, keys) };
                    (this.reorder.held, this.reorder.landing, this.reorder.settle) = (Some(held), None, None);
                    cx.notify();
                })
                .ok();
            }
            cx.new(|_| EmptyView)
        })
    }

    fn drawn(&self, list: &List, ix: usize) -> Option<Drawn> {
        let r = &self.reorder;
        r.held.as_ref().and_then(|h| h.drawn(list, ix)).or_else(|| r.settle.as_ref().and_then(|s| s.drawn(list, ix)))
    }

    /// `el`, item `ix` of `list`, drawn where a held row's slide has it; the held row draws over the rest.
    pub(super) fn placed(&self, el: AnyElement, list: &List, ix: usize) -> AnyElement {
        // It passes over other rows, which the sidebar's see-through fill would show under it.
        let lifted = |d: Div| d.rounded(px(8.)).bg(POPOVER).shadow(ui::row_shadow());
        // The slot keeps the row's place, so the list can measure where rows sit while they slide.
        match self.drawn(list, ix) {
            None => el,
            Some(Drawn::Shifted(o)) => div().child(div().relative().top(px(o)).child(el)).into_any_element(),
            Some(Drawn::Lifted(o)) => div().child(deferred(lifted(div().relative().top(px(o))).child(el))).into_any_element(),
            Some(Drawn::Carried(top)) => {
                let Some(slot) = self.reorder.lists.borrow().get(list).and_then(|l| l.bounds_for_item(ix)) else { return el };
                // Placed in the window, not off its slot: the sections above it resize as it's carried, and its slot moves with them.
                let row = anchored().position(point(slot.left(), px(top))).snap_to_window().child(lifted(div().w(slot.size.width)).child(el));
                div().h(slot.size.height).child(deferred(row)).into_any_element()
            }
        }
    }

    /// How much taller than its rows `section` draws, while it makes room for a carried project or closes over one that left.
    pub(super) fn room(&self, section: Section) -> f32 {
        let r = &self.reorder;
        r.held.as_ref().map(|h| h.carry.room(section)).or_else(|| r.settle.as_ref().and_then(|s| s.rooms.get(&section).copied())).unwrap_or(0.)
    }

    /// Whether a project is carried over `section`.
    pub(super) fn carried_over(&self, section: Section) -> bool {
        self.reorder.held.as_ref().is_some_and(|h| h.carry.over.is_some_and(|o| o.0 == section))
    }

    /// Forgets the boxes drawn last frame, so one a section no longer has takes nothing.
    pub(super) fn clear_areas(&self) {
        self.reorder.areas.borrow_mut().clear();
    }

    pub(super) fn move_row(&mut self, e: &DragMoveEvent<DragRow>, cx: &mut Context<Self>) {
        let list = &e.drag(cx).list;
        let r = &mut self.reorder;
        let Some(held) = r.held.as_mut().filter(|h| h.list == *list) else { return };
        let (x, y) = (e.event.position.x, f32::from(e.event.position.y));
        let view = if held.list == List::Threads { &r.threads } else { &r.projects }.bounds();
        let seen = (f32::from(view.top()), f32::from(view.bottom()));
        // A drag move comes every frame, moved or not; notifying on each would redraw forever.
        let mut changed = held.point(y, e.bounds.left() <= x && x <= e.bounds.right(), seen);
        let over = held.home().filter(|_| view.contains(&e.event.position)).and_then(|home| {
            let areas = r.areas.borrow();
            let (section, _) = areas.iter().find(|(s, area)| **s != home && area.bounds().contains(&e.event.position))?;
            let (frame, lists) = (self.frame.as_ref()?, r.lists.borrow());
            let (keys, slots) = (List::Projects(*section).keys(frame), lists.get(&List::Projects(*section)).map(slots).unwrap_or_default());
            let manual = matches!(&frame.body, Body::Sections(s) if s.manual) && *section != Section::Pinned;
            // Its own row, the one held, lands where it's put; the rows it holds open hang below and say nothing of where.
            let head = held.drawn_top()? + ui::SIDEBAR_ROW_H / 2.;
            Some((*section, place(&slots, keys.len(), manual, head)))
        });
        changed |= held.carry_over(over);
        if changed {
            cx.notify();
        }
    }

    pub(super) fn release_row(&mut self, cx: &mut Context<Self>) {
        let Some(held) = self.reorder.held.as_mut() else { return };
        if let Some((path, section, at)) = held.drop_off() {
            let keys = self.frame.as_ref().map(|f| List::Projects(section).keys(f)).unwrap_or_default();
            let beside = if section == Section::Pinned { None } else { beside(&keys, at) };
            self.reorder.landing = self.landing(section);
            self.reorder.held = None;
            cx.emit(SidebarEvent::DropInto { path, section, beside });
        } else if let Some((from, to)) = held.release() {
            cx.emit(match &held.list {
                List::Trees(project) => SidebarEvent::DropTree { project: project.clone(), from, to },
                List::Projects(section) => SidebarEvent::DropProject { path: from, onto: to, section: *section },
                List::Threads => SidebarEvent::DropScratch { from, to },
            });
        }
        cx.notify();
    }

    /// How the held project, let go over `to`, and the sections it leaves and joins are drawn now.
    fn landing(&self, to: Section) -> Option<Landing> {
        let (held, f) = (self.reorder.held.as_ref()?, self.frame.as_ref()?);
        let (home, top) = (held.home()?, held.drawn_top()?);
        let key = held.keys.get(held.slide.from)?.clone();
        let before = [home, to].map(|s| (s, self.laid(s, f, |ix| held.drawn(&List::Projects(s), ix), held.carry.room(s)))).into();
        Some(Landing { key, top, before })
    }

    fn laid(&self, s: Section, f: &AsideFrame, drawn: impl Fn(usize) -> Option<Drawn>, room: f32) -> Laid {
        let list = List::Projects(s);
        let (keys, lists) = (list.keys(f), self.reorder.lists.borrow());
        let handle = lists.get(&list);
        let slots = handle.map(slots).unwrap_or_default();
        let top = slots.first().map(|s| s.0).or_else(|| handle.map(|h| f32::from(h.bounds().top()))).unwrap_or(0.);
        let height = stack(s, &lay(s, f)).1;
        // A section with no projects lays out what stands in for them, a group its hint.
        if slots.len() != keys.len() {
            return Laid { top, rows: vec![], height, room };
        }
        let shift = |ix| match drawn(ix) {
            Some(Drawn::Shifted(o) | Drawn::Lifted(o)) => o,
            Some(Drawn::Carried(_)) | None => 0.,
        };
        let rows = keys.into_iter().zip(slots).enumerate().map(|(ix, (key, (top, _)))| Was { key, top, shift: shift(ix) }).collect();
        Laid { top, rows, height, room }
    }

    /// Steps a held row's slide a frame, and a dropped one's settling, asking for the next while rows move.
    pub(super) fn slide_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.frame.as_ref() else { return };
        let r = &mut self.reorder;
        if let Some(landing) = r.landing.take() {
            r.settle = Some(Settle::new(&landing, |s| (List::Projects(s).keys(f), lay(s, f))));
        }
        if let Some(settle) = r.settle.as_mut() {
            if settle.ease(Instant::now(), f.reduce_motion) {
                window.request_animation_frame();
            } else {
                r.settle = None;
            }
        }
        let Some(held) = r.held.as_mut() else { return };
        let lists = r.lists.borrow();
        let own = lists.get(&held.list).map(slots).unwrap_or_default();
        match held.frame(own, &held.list.keys(f), |s| lay(s, f), cx.has_active_drag(), Instant::now(), f.reduce_motion) {
            Some(false) => {}
            Some(true) => window.request_animation_frame(),
            None => {
                r.held = None;
                window.request_animation_frame();
            }
        }
    }
}

/// Each of a list's rows' top and height in the window; none before the list is first drawn.
fn slots(list: &ScrollHandle) -> Vec<(f32, f32)> {
    (0..).map_while(|i| list.bounds_for_item(i)).map(|b| (f32::from(b.top()), f32::from(b.size.height))).collect()
}

#[cfg(test)]
mod tests {
    use super::{Drawn, Held, Laid, Landing, Lay, List, Section, Settle, Size, Was, beside, place, stack};
    use std::time::{Duration, Instant};

    const ROWS: [(f32, f32); 3] = [(0., 28.), (29., 28.), (58., 28.)];
    const ALL: (f32, f32) = (-1000., 1000.);
    /// No section lays anything out.
    const NONE: fn(Section) -> Lay = |_| Lay::default();

    /// `count` projects of one size, in a section showing `placeholder` without them.
    fn laying(count: usize, bare: f32, pad: f32, placeholder: f32) -> Lay {
        Lay { rows: vec![Size { bare, pad }; count], placeholder }
    }

    fn keys() -> Vec<String> {
        ["a", "b", "c"].map(String::from).to_vec()
    }

    /// Row `from` of three held 5px below its top, the pointer at `y`.
    fn holding(from: usize, y: f32) -> Held {
        let mut h = Held::new(List::Threads, from, 5., y, keys());
        h.frame(ROWS.to_vec(), &keys(), NONE, true, Instant::now(), true);
        h.point(y, true, ALL);
        h
    }

    #[test]
    fn a_released_row_moves_onto_the_row_whose_place_it_takes() {
        assert_eq!(holding(0, 70.).release(), Some(("a".into(), "c".into())));
        assert_eq!(holding(2, 6.).release(), Some(("c".into(), "a".into())));
        assert_eq!(holding(1, 34.).release(), None);
    }

    #[test]
    fn rows_slide_round_the_held_one_and_home_once_the_list_shows_the_new_order() {
        let mut h = holding(0, 50.);
        assert_eq!(h.slide.offsets, [45., -29., -29.]);
        h.release();
        let (moved, t) = (["b", "c", "a"].map(String::from), Instant::now());
        assert_eq!(h.frame(ROWS.to_vec(), &moved, NONE, false, t, false), Some(true));
        assert_eq!(h.slide.offsets, [0., 0., -13.]);
        assert_eq!(h.frame(ROWS.to_vec(), &moved, NONE, false, t + Duration::from_secs(1), false), None);
    }

    #[test]
    fn a_hold_ends_when_the_list_shows_another_order_than_the_release_asked_for() {
        let mut h = holding(0, 50.);
        h.release();
        assert_eq!(h.frame(ROWS.to_vec(), &keys(), NONE, false, Instant::now(), false), None);
    }

    #[test]
    fn a_hold_ends_with_the_drag_unless_released_here() {
        let mut h = holding(0, 70.);
        assert_eq!(h.frame(ROWS.to_vec(), &keys(), NONE, false, Instant::now(), false), None);
    }

    #[test]
    fn a_row_dragged_out_of_its_list_lets_the_others_slide_home_and_drops_nowhere() {
        let mut h = holding(0, 70.);
        assert!(h.point(130., true, ALL));
        h.frame(ROWS.to_vec(), &keys(), NONE, true, Instant::now(), true);
        assert_eq!(h.slide.offsets, [0.; 3]);
        assert_eq!(h.release(), None);
        let mut h = holding(0, 70.);
        h.point(70., false, ALL);
        assert_eq!(h.release(), None);
    }

    #[test]
    fn a_project_dragged_just_past_its_section_drops_nowhere_in_it() {
        let mut h = Held::new(List::Projects(Section::Other), 0, 5., 70., keys());
        h.frame(ROWS.to_vec(), &keys(), NONE, true, Instant::now(), true);
        h.point(96., true, ALL);
        assert_eq!(h.release(), None);
    }

    /// Group 1 holds two projects, group 2 none under a 32px hint, and the rest three; each is 28 tall.
    const SECTIONS: fn(Section) -> Lay = |s| match s {
        Section::Group(1) => laying(2, 28., 0., 32.),
        Section::Group(2) => laying(0, 28., 0., 32.),
        _ => laying(3, 28., 0., 0.),
    };
    const OTHER: List = List::Projects(Section::Other);

    /// Project `from` of Other's three, carried to `y`, below its section.
    fn carrying(from: usize, y: f32) -> Held {
        let mut h = Held::new(OTHER, from, 5., 10., keys());
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), true);
        h.point(y, true, ALL);
        h
    }

    #[test]
    fn a_project_carried_off_its_section_follows_the_pointer_and_slides_home_if_let_go_there() {
        let mut h = carrying(0, 200.);
        assert_eq!(h.drawn(&OTHER, 0), Some(Drawn::Carried(195.)));
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), false);
        assert_eq!(h.drop_off(), None);
        assert_eq!(h.release(), None);
        assert_eq!(h.drawn(&OTHER, 0), Some(Drawn::Lifted(195.)));
    }

    #[test]
    fn the_section_a_project_is_carried_over_opens_a_gap_where_it_would_land_and_its_own_closes_over_its_place() {
        let mut h = carrying(0, 200.);
        assert!(h.carry_over(Some((Section::Group(1), 1))));
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), true);
        // The project is 28 tall; a group's rows sit 2 apart, the rest's 1.
        assert_eq!((h.carry.room(Section::Group(1)), h.carry.room(Section::Other)), (30., -29.));
        assert_eq!(h.drawn(&List::Projects(Section::Group(1)), 0), None);
        assert_eq!(h.drawn(&List::Projects(Section::Group(1)), 1), Some(Drawn::Shifted(30.)));
        assert_eq!([1, 2].map(|ix| h.drawn(&OTHER, ix)), [Some(Drawn::Shifted(-29.)), Some(Drawn::Shifted(-29.))]);
        assert_eq!(h.drop_off(), Some(("a".into(), Section::Group(1), 1)));
        assert!(h.carry_over(None));
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), true);
        assert_eq!((h.carry.room(Section::Group(1)), h.carry.room(Section::Other)), (0., 0.));
        assert_eq!(h.drop_off(), None);
    }

    #[test]
    fn an_empty_group_grows_only_by_what_the_project_adds_to_its_hint() {
        let mut h = carrying(0, 200.);
        h.carry_over(Some((Section::Group(2), 0)));
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), true);
        assert_eq!(h.carry.room(Section::Group(2)), -4.);
    }

    #[test]
    fn a_project_its_section_orders_itself_is_carried_from_where_it_sits_and_never_lands_there() {
        let mut h = Held::new(List::Projects(Section::Pinned), 1, 5., 34., keys());
        h.reorders = false;
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), true);
        h.point(40., true, ALL);
        assert_eq!(h.drawn(&List::Projects(Section::Pinned), 1), Some(Drawn::Carried(35.)));
        assert_eq!(h.release(), None);
    }

    #[test]
    fn a_tree_held_off_its_project_is_carried_nowhere() {
        let mut h = Held::new(List::Trees("/p".into()), 0, 5., 10., keys());
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), true);
        h.point(200., true, ALL);
        assert!(!h.carry_over(Some((Section::Group(1), 0))));
        h.frame(ROWS.to_vec(), &keys(), SECTIONS, true, Instant::now(), true);
        assert_eq!(h.drawn(&List::Trees("/p".into()), 0), Some(Drawn::Shifted(0.)));
        assert_eq!(h.drawn(&List::Projects(Section::Group(1)), 0), None);
    }

    fn laid(s: Section, top: f32, rows: &[(&str, f32, f32)], room: f32) -> Laid {
        let height = stack(s, &laying(rows.len(), 28., 0., 0.)).1;
        Laid { top, rows: rows.iter().map(|(key, top, shift)| Was { key: key.to_string(), top: *top, shift: *shift }).collect(), height, room }
    }

    /// "a" let go at `top` over group 1, drawn as `group`, with Other closed over the place it left.
    fn landing(top: f32, group: &[(&str, f32, f32)]) -> Landing {
        let other = laid(Section::Other, 400., &[("a", 400., 0.), ("b", 429., -29.), ("c", 458., -29.)], -29.);
        Landing { key: "a".into(), top, before: vec![(Section::Other, other), (Section::Group(1), laid(Section::Group(1), 270., group, 30.))] }
    }

    /// Sections listing `keys`, each row 28 tall.
    fn listed(keys: &[&str]) -> (Vec<String>, Lay) {
        (keys.iter().map(|k| k.to_string()).collect(), laying(keys.len(), 28., 0., 32.))
    }

    fn listing(group: [&'static str; 3]) -> impl Fn(Section) -> (Vec<String>, Lay) {
        move |s| if s == Section::Other { listed(&["b", "c"]) } else { listed(&group) }
    }

    #[test]
    fn a_project_dropped_into_the_gap_opened_for_it_leaves_every_row_and_box_where_it_was_drawn() {
        let s = Settle::new(&landing(300., &[("x", 270., 0.), ("y", 300., 30.)]), listing(["x", "a", "y"]));
        assert_eq!((&s.shifts[&Section::Other], &s.shifts[&Section::Group(1)]), (&vec![0.; 2], &vec![0.; 3]));
        assert_eq!((s.rooms[&Section::Other], s.rooms[&Section::Group(1)]), (0., 0.));
        assert_eq!(s.drawn(&List::Projects(Section::Group(1)), 1), Some(Drawn::Lifted(0.)));
    }

    #[test]
    fn a_project_its_new_section_sorts_elsewhere_slides_there_from_where_it_was_let_go_and_the_rows_make_way() {
        let mut s = Settle::new(&landing(335., &[("x", 270., 0.), ("y", 300., 0.)]), listing(["a", "x", "y"]));
        assert_eq!(s.shifts[&Section::Group(1)], [65., -30., -30.]);
        assert_eq!(s.rooms[&Section::Group(1)], 0.);
        assert_eq!(s.drawn(&List::Projects(Section::Group(1)), 0), Some(Drawn::Lifted(65.)));
        assert_eq!(s.drawn(&List::Projects(Section::Group(1)), 1), Some(Drawn::Shifted(-30.)));
        let t = Instant::now();
        assert!(s.ease(t, false));
        assert!(!s.ease(t + Duration::from_secs(1), false));
        assert_eq!(s.shifts[&Section::Group(1)], [0.; 3]);
    }

    #[test]
    fn a_drop_the_section_refused_slides_the_project_home_and_both_boxes_back() {
        let refused = |s| if s == Section::Other { listed(&["a", "b", "c"]) } else { listed(&["x", "y"]) };
        let s = Settle::new(&landing(300., &[("x", 270., 0.), ("y", 300., 30.)]), refused);
        assert_eq!(s.shifts[&Section::Other], [-100., -29., -29.]);
        assert_eq!(s.shifts[&Section::Group(1)], [0., 30.]);
        assert_eq!((s.rooms[&Section::Other], s.rooms[&Section::Group(1)]), (-29., 30.));
    }

    #[test]
    fn the_last_project_to_leave_a_group_gives_its_room_to_the_hint() {
        let mut h = Held::new(List::Projects(Section::Group(2)), 0, 5., 10., vec!["a".into()]);
        let lay: fn(Section) -> Lay = |s| if s == Section::Group(2) { laying(1, 28., 0., 32.) } else { SECTIONS(s) };
        h.frame(vec![(0., 28.)], &["a".to_string()], lay, true, Instant::now(), true);
        h.point(200., true, ALL);
        h.carry_over(Some((Section::Other, 0)));
        h.frame(vec![(0., 28.)], &["a".to_string()], lay, true, Instant::now(), true);
        assert_eq!(h.carry.room(Section::Group(2)), 4.);
        let before = Landing { key: "a".into(), top: 200., before: vec![(Section::Group(2), laid(Section::Group(2), 0., &[("a", 0., 0.)], 4.))] };
        assert_eq!(Settle::new(&before, |_| listed(&[])).rooms[&Section::Group(2)], 0.);
    }

    #[test]
    fn the_last_project_in_a_box_drops_the_pad_under_its_rows_and_the_box_is_sized_for_it_as_one_is_carried_in_or_out() {
        let lay: fn(Section) -> Lay = |s| match s {
            Section::Group(1) => laying(1, 65., 6., 32.),
            Section::Group(2) => laying(0, 65., 6., 32.),
            _ => laying(3, 65., 6., 0.),
        };
        assert_eq!(stack(Section::Group(1), &lay(Section::Group(1))), (vec![0.], 65.));
        assert_eq!(stack(Section::Other, &lay(Section::Other)), (vec![0., 72., 144.], 215.));
        let carried_over = |section, at| {
            let mut h = Held::new(OTHER, 2, 5., 10., keys());
            h.frame(ROWS.to_vec(), &keys(), lay, true, Instant::now(), true);
            h.point(-200., true, ALL);
            h.carry_over(Some((section, at)));
            h.frame(ROWS.to_vec(), &keys(), lay, true, Instant::now(), true);
            h
        };
        // After the group's one project it's the last: the one before it gets its pad back.
        assert_eq!(carried_over(Section::Group(1), 1).carry.room(Section::Group(1)), 6. + 2. + 65.);
        assert_eq!(carried_over(Section::Group(1), 0).carry.room(Section::Group(1)), 65. + 6. + 2.);
        assert_eq!(carried_over(Section::Group(2), 0).carry.room(Section::Group(2)), 65. - 32.);
        assert_eq!(carried_over(Section::Group(2), 0).carry.room(Section::Other), -72.);
    }

    #[test]
    fn a_carried_project_lands_before_the_first_project_its_own_row_is_above_the_middle_of() {
        assert_eq!([10., 20., 50., 100.].map(|head| place(&ROWS, 3, true, head)), [0, 1, 2, 3]);
    }

    #[test]
    fn a_section_that_orders_itself_or_shows_a_hint_takes_a_carried_project_at_its_end() {
        assert_eq!(place(&ROWS, 3, false, 10.), 3);
        assert_eq!(place(&[(0., 32.)], 0, true, 10.), 0);
    }

    #[test]
    fn a_dropped_project_goes_before_the_one_at_its_place_or_after_the_last() {
        assert_eq!(beside(&keys(), 1), Some(("b".into(), false)));
        assert_eq!(beside(&keys(), 3), Some(("c".into(), true)));
        assert_eq!(beside(&[], 0), None);
    }

    #[test]
    fn a_row_held_past_the_scrolled_view_drops_nowhere() {
        let mut h = holding(0, 70.);
        h.point(70., true, (0., 60.));
        assert_eq!(h.release(), None);
    }
}
