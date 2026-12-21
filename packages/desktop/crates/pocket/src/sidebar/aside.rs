use super::fold;
use super::reorder::{Arriving, DragRow, List};
use super::row_menu::{MenuEvent, MenuFrame, menu_button, menu_pop, open_on_right_click};
use super::sections::{Section, emoji_mark, lane_name, section_head};
use super::tree_card::{self, WAIT};
use super::{Kind, Sidebar, done_name, row_name, with_sub};
use crate::desktop::chrome::{Column, RowMenu, drag_area, id, seam_grip};
use crate::desktop::chrome::{HEADER, TOGGLE};
use crate::inbox::{Inbox, hung};
use crate::sidebar::rail::inbox_button;
use crate::sidebar::rail::slot;
use crate::star::Star;
use crate::updates::{Update, release_url};
use crate::util::{LOCAL_ICON, WORKTREE_ICON};
use git::github::Pr;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Instant;
use store::sections::Lane;
use theme::*;
use ui::{self, icon_button_sized};
use workspace::tree::Axis;

#[derive(PartialEq)]
pub(crate) struct ProjectFrame {
    pub(crate) ix: usize,
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) mark: ui::Mark,
    pub(crate) git: bool,
    pub(crate) open: bool,
    pub(crate) setting_up: bool,
    pub(crate) selected: bool,
    /// While folded, its trees' most urgent state and how many are in it.
    pub(crate) rolled: Option<(ui::State, usize)>,
    pub(crate) offline: bool,
    pub(crate) lit: bool,
    pub(crate) flashed: bool,
    pub(crate) section: Section,
    pub(crate) manual: bool,
    pub(crate) rows: Vec<TreeFrame>,
}

#[derive(PartialEq)]
pub(crate) struct MachineMark {
    pub(crate) glyph: &'static str,
    pub(crate) tint: Option<u32>,
    pub(crate) name: String,
    pub(crate) offline: bool,
}

#[derive(Debug, PartialEq)]
enum Lead {
    Status,
    Machine,
    Pr,
    Glyph,
}

fn lead(status: bool, machine: bool, pr: bool) -> Lead {
    if status {
        Lead::Status
    } else if machine {
        Lead::Machine
    } else if pr {
        Lead::Pr
    } else {
        Lead::Glyph
    }
}

#[derive(PartialEq)]
pub(crate) enum RowMark {
    Failed,
    Setting,
    Status,
}

#[derive(PartialEq)]
pub(crate) struct CardFrame {
    pub(crate) pr: Option<Pr>,
    pub(crate) when: Option<String>,
    /// The ticket that runs in the tree, with the bot that filed it.
    pub(crate) ticket: Option<String>,
}

#[derive(PartialEq)]
pub(crate) struct TreeFrame {
    pub(crate) project: String,
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) tip: String,
    pub(crate) kind: Kind,
    pub(crate) ix: usize,
    pub(crate) sub: Option<String>,
    pub(crate) machine: Option<MachineMark>,
    pub(crate) selected: bool,
    pub(crate) state: Option<ui::State>,
    pub(crate) mark: RowMark,
    pub(crate) pr: Option<(&'static str, Token)>,
    pub(crate) diff: Option<(usize, usize)>,
    /// Whether a Bot's session runs in this checkout, which marks its row.
    pub(crate) bot: bool,
    pub(crate) was: Option<(String, Instant)>,
    pub(crate) lit: bool,
    pub(crate) renames: bool,
    pub(crate) menus: bool,
    pub(crate) card: Option<CardFrame>,
}

pub(crate) enum PinnedItem {
    Project(ProjectFrame),
    Tree { key: String, row: Option<Box<TreeFrame>> },
}

impl PartialEq for PinnedItem {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project(a), Self::Project(b)) => a == b,
            (Self::Tree { key: a, row: x }, Self::Tree { key: b, row: y }) => a == b && x == y,
            _ => false,
        }
    }
}

#[derive(PartialEq)]
pub(crate) struct PinnedFrame {
    pub(crate) open: bool,
    pub(crate) items: Vec<PinnedItem>,
}

#[derive(PartialEq)]
pub(crate) enum GroupBody {
    Hidden,
    Hint,
    Blocks(Vec<ProjectFrame>),
}

#[derive(PartialEq)]
pub(crate) struct GroupFrame {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) icon: Option<String>,
    pub(crate) open: bool,
    pub(crate) body: GroupBody,
}

#[derive(PartialEq)]
pub(crate) enum Tail {
    None,
    NoMatch(String),
    Other { blocks: Vec<ProjectFrame>, headed: bool, open: bool },
}

#[derive(PartialEq)]
pub(crate) struct SectionsFrame {
    pub(crate) pinned_open: bool,
    pub(crate) pinned: Option<PinnedFrame>,
    pub(crate) groups: Vec<GroupFrame>,
    pub(crate) tail: Tail,
}

/// Session rows under a status lane's head, or under none; `rows` is empty while the lane is folded.
#[derive(PartialEq)]
pub(crate) struct Bucket {
    pub(crate) lane: Option<Lane>,
    pub(crate) open: bool,
    pub(crate) rows: Vec<TreeFrame>,
}

#[derive(PartialEq)]
pub(crate) enum Body {
    Empty(String),
    Sections(SectionsFrame),
    /// `empty` says why there are no buckets.
    Sessions {
        buckets: Vec<Bucket>,
        empty: Option<String>,
    },
}

#[derive(PartialEq)]
pub(crate) enum ScratchRow {
    Loose { path: String, title: String, folder: String, selected: bool, state: Option<ui::State>, was: Option<(String, Instant)> },
    Folder { ix: usize, path: String, name: String, selected: bool, state: Option<ui::State>, was: Option<(String, Instant)>, renames: bool },
}

#[derive(PartialEq)]
pub(crate) struct ScratchFrame {
    pub(crate) open: bool,
    pub(crate) roll: Option<ui::State>,
    pub(crate) count: usize,
    pub(crate) rows: Vec<ScratchRow>,
}

#[derive(PartialEq)]
pub(crate) struct Tools {
    pub(crate) unseen: usize,
    pub(crate) inbox: Option<Entity<Inbox>>,
}

#[derive(PartialEq)]
pub(crate) struct AsideFrame {
    pub(crate) width: f32,
    pub(crate) seam: bool,
    /// The title bar's sidebar toggle, gone from the drawer and from windows without traffic lights.
    pub(crate) collapse: bool,
    /// The title bar's rule, gone from the drawer's top strip where the traffic lights hold it.
    pub(crate) rule: bool,
    /// The title bar's left padding: past the traffic lights and the toggle, or close to the edge where the rail holds the toggle.
    pub(crate) head_pad: f32,
    pub(crate) tools: Option<Tools>,
    /// The New session row's shortcut.
    pub(crate) new_keys: Option<String>,
    pub(crate) reduce_motion: bool,
    pub(crate) scratch: Option<ScratchFrame>,
    pub(crate) body: Body,
    pub(crate) update: Update,
    pub(crate) star: Option<Entity<Star>>,
    pub(crate) menu: Option<MenuFrame>,
    /// Bots shows its list in the aside's place: only the aside's stretch of the title bar is drawn, over the list.
    pub(crate) head_only: bool,
}

pub(crate) enum SidebarEvent {
    Bell,
    Collapse,
    SelectTree { project: String, tree: Option<String>, progress: bool },
    NewPlace(String),
    ToggleProject(String),
    OpenChanges,
    Rename(String),
    Renamed { tree: String, title: String },
    GroupRenamed { group: u32, name: String },
    DropTree { project: String, from: String, to: String },
    DropProject { path: String, onto: String, section: Section },
    DropInto { path: String, section: Section },
    NewSession,
    TogglePins,
    ToggleGroup { id: u32, clicks: usize },
    ToggleLane(Lane),
    ToggleOther,
    ToggleScratch,
    NewScratch,
    DropScratch { from: String, to: String },
    Menu(MenuEvent),
    DismissWhatsNew,
    OpenFolder,
    CloneProject,
    Drag(Column, f32),
    ResetWidth(Column),
}

impl EventEmitter<SidebarEvent> for Sidebar {}

const HEAD: &str = "aside-scratch-head";
/// Past this the section scrolls, so a long list can't squeeze Projects out.
const MAX_ROWS: f32 = 8.5;

impl Sidebar {
    pub(crate) fn set_frame(&mut self, frame: AsideFrame, cx: &mut Context<Self>) {
        if self.frame.as_ref() != Some(&frame) {
            self.frame = Some(frame);
            crate::region::notify_after_draw(cx);
        }
    }

    fn send(&mut self, ev: MenuEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(SidebarEvent::Menu(ev));
    }

    fn hover_tree(&mut self, tree: &str, over: bool, y: f32, cx: &mut Context<Self>) {
        let now = Instant::now();
        // Rows reserve their trail by `Hover::on`, so redraw even when no card shows or hides.
        cx.notify();
        if !over {
            self.hover.leave(tree, now);
            return;
        }
        if self.hover.enter(tree, now, y) {
            return;
        }
        let tree = tree.to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WAIT).await;
            this.update(cx, |s, cx| {
                if s.hover.waited(&tree, Instant::now()) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// `label`, reading `text`, scrolling through its cut-off end while `tree`'s card shows.
    fn scrolling(&self, tree: &str, text: String, label: AnyElement, reduce_motion: bool, cx: &mut Context<Self>) -> AnyElement {
        if reduce_motion || self.hover.shows(tree).is_none() {
            return label;
        }
        let (this, row) = (cx.weak_entity(), tree.to_string());
        ui::marquee(id(format!("aside-marquee:{tree}")), text.into(), self.hover.label(tree), label, move |width, overflow, cx| {
            this.update(cx, |this, cx| {
                if this.hover.measured(&row, width, overflow) {
                    cx.notify();
                }
            })
            .ok();
        })
        .into_any_element()
    }

    /// Shows `card` off `tree`'s row once the pointer rests there.
    fn with_card(row: Stateful<Div>, tree: &str, card: Option<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let key = tree.to_string();
        row.relative()
            .on_hover(cx.listener(move |this, over: &bool, window, cx| this.hover_tree(&key, *over, window.mouse_position().y.into(), cx)))
            .on_any_mouse_down(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                if this.hover.press() {
                    cx.notify();
                }
            }))
            .children(card)
    }

    fn card_for(&self, f: &TreeFrame, reduce_motion: bool) -> Option<Div> {
        self.hover.shows(&f.key).zip(f.card.as_ref()).map(|(fades, card)| {
            let slide = self.hover.slide().filter(|_| !reduce_motion);
            tree_card::hung(f.label.clone(), f.tip.clone(), card.pr.as_ref(), card.when.clone(), card.ticket.clone(), fades && !reduce_motion, slide)
        })
    }

    fn name(&self, f: &TreeFrame, rf: &AsideFrame, cx: &mut Context<Self>) -> AnyElement {
        match self.rename.as_ref().filter(|r| r.tree == f.key) {
            Some(r) => Input::new(&r.input).appearance(false).p_0().text_size(px(13.)).into_any_element(),
            None => done_name(
                self.scrolling(
                    &f.key,
                    f.label.clone(),
                    row_name(f.was.as_ref(), &f.key, f.label.clone(), f.state, f.selected, rf.reduce_motion),
                    rf.reduce_motion,
                    cx,
                ),
                f.state,
            ),
        }
    }

    /// `f`'s row; `at` its place among the rows of the project `list`, where it can be dragged to another, except while renamed so its field's text stays selectable.
    fn tree_row(&self, f: &TreeFrame, at: Option<usize>, list: &str, rf: &AsideFrame, cx: &mut Context<Self>) -> AnyElement {
        let worktree = f.kind == Kind::Worktree;
        let menu = if worktree {
            RowMenu::Tree { project: f.project.clone(), tree: f.key.clone() }
        } else {
            RowMenu::Local { project: f.project.clone(), local: f.key.clone() }
        };
        let key = f.key.as_str();
        let status = match f.mark {
            RowMark::Failed => ui::indicator(id(format!("aside-failed:{key}")), Some(ui::State::Failed)),
            RowMark::Setting => Some(dot_spinner(id(format!("aside-setup:{key}")), 11., TEXT_4).into_any_element()),
            RowMark::Status => ui::indicator(id(format!("aside-spin:{key}")), f.state),
        };
        let mark = match lead(status.is_some(), f.machine.is_some(), f.pr.is_some()) {
            Lead::Status => status,
            Lead::Machine => f.machine.as_ref().map(|m| icon(m.glyph, 13., m.tint.map_or(TEXT_3.into(), |c| Hsla::from(rgb(c)))).into_any_element()),
            Lead::Pr => f.pr.map(|(name, color)| icon(name, 13., color).into_any_element()),
            Lead::Glyph => None,
        };
        let label = with_sub(self.name(f, rf, cx), f.sub.clone(), self.renaming(key));
        let open = rf.menu.as_ref().is_some_and(|m| m.menu == menu) || self.hover.on(key);
        let button = menu_button(key, menu.clone(), rf.menu.as_ref(), f.renames, Self::send, cx);
        let bot = f.bot.then(|| icon("bot", 13., TEXT_3).into_any_element());
        let trail = if worktree {
            let diff = f.diff.map(|(added, removed)| {
                ui::meta_diff(added, removed, 11.)
                    .id(id(format!("aside-diff:{key}")))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::OpenChanges)))
                    .into_any_element()
            });
            Some(ui::row_trail(beside(bot, diff), vec![button], open))
        } else {
            (f.menus || f.bot).then(|| ui::row_trail(bot, vec![button], open))
        };
        let glyph = if worktree { WORKTREE_ICON } else { LOCAL_ICON };
        let (target, path, renames, kind) = (f.project.clone(), f.key.clone(), f.renames, f.kind);
        let row = ui::worktree_row(id(format!("aside-tree:{key}")), glyph, label, f.selected, mark)
            .children(trail)
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                // The rename input sits inside the row; its clicks must not restart or leave it.
                if this.renaming(&path) {
                    return;
                }
                if ev.click_count() > 1 && renames {
                    return cx.emit(SidebarEvent::Rename(path.clone()));
                }
                let tree = (kind != Kind::Own).then(|| path.clone());
                cx.emit(SidebarEvent::SelectTree { project: target.clone(), tree, progress: kind == Kind::Worktree });
            }))
            .when(f.sub.is_some() && at.is_none(), |row| row.pl(px(6.)))
            .when(f.lit, |row| row.bg(FILL_3))
            .when(f.machine.as_ref().is_some_and(|m| m.offline), |row| row.opacity(0.5))
            .when(f.menus, |row| row.on_mouse_down(MouseButton::Right, open_on_right_click(menu, Self::send, cx)));
        let row = match at.filter(|_| f.sub.is_none() && !self.renaming(key)) {
            Some(ix) => self.holds(row, List::Trees(list.to_string()), ix, f.key.clone(), true, cx),
            None => row,
        };
        Self::with_card(row, key, self.card_for(f, rf.reduce_motion), cx).into_any_element()
    }

    /// `p`'s block, item `at` of its section's. The last block in a box drops its rows' bottom pad, so the box's own padding is all that sits under them.
    fn project_block(&self, p: &ProjectFrame, at: usize, ends_box: bool, rf: &AsideFrame, cx: &mut Context<Self>) -> (AnyElement, f32) {
        let (i, path) = (p.ix, p.path.as_str());
        let chevron = p.git.then(|| ui::chevron(("aside-chevron", i), p.open));
        let menu = RowMenu::Project(path.to_string());
        let mut buttons = Vec::new();
        if p.git {
            let target = path.to_string();
            buttons.push(
                icon_button_sized(id(format!("aside-plus:{path}")), "plus", 22., TEXT_3)
                    .rounded(px(6.))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(SidebarEvent::NewPlace(target.clone()));
                    }))
                    .into_any_element(),
            );
        }
        buttons.push(menu_button(path, menu.clone(), rf.menu.as_ref(), false, Self::send, cx));
        let setup = p.setting_up.then(|| ui::busy(id(format!("aside-setup:{path}")), "Setting up…").into_any_element());
        let mark = setup.or_else(|| p.rolled.and_then(|(s, n)| ui::tally(id(format!("aside-roll:{path}")), s, n)));
        let trail = ui::row_trail(mark, buttons, rf.menu.as_ref().is_some_and(|m| m.menu == menu) || self.hover.on_project(path));
        let (target, pointed, git) = (path.to_string(), path.to_string(), p.git);
        let row = ui::repo_row(("aside-repo", i), chevron, &p.name, &p.mark, p.selected)
            .child(trail)
            .when(p.offline, |row| row.opacity(0.5))
            .when(p.lit, |row| row.bg(FILL_3))
            .when(p.flashed, |row| row.bg(ACCENT_BG))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                this.hover.point_project(&pointed, *over);
                cx.notify();
            }))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                if git {
                    cx.emit(SidebarEvent::ToggleProject(target.clone()));
                } else {
                    cx.emit(SidebarEvent::SelectTree { project: target.clone(), tree: None, progress: false });
                }
            }))
            .on_mouse_down(MouseButton::Right, open_on_right_click(menu, Self::send, cx));
        let (section, manual) = (p.section, p.manual);
        let row = self.holds(row, List::Projects(section), at, path.to_string(), manual && section != Section::Pinned, cx);
        let trees = List::Trees(path.to_string());
        let out: Vec<AnyElement> = p.rows.iter().enumerate().map(|(ix, r)| self.placed(self.tree_row(r, Some(ix), path, rf, cx), &trees, ix)).collect();
        let bottom = if ends_box { 0. } else { 6. };
        // The rows are fixed-height, so the open height is known without measuring: top pad, rows, gaps between them, bottom pad.
        let height = if out.is_empty() { 0. } else { 1. + fold::stacked(vec![ui::SIDEBAR_ROW_H; out.len()], 1.) + bottom };
        let rows = fold::springing(
            id(format!("aside-fold:{path}")),
            p.open,
            height,
            div()
                .child(self.tracks(trees, div().id("rows")).flex().flex_col().gap(px(1.)).when(!out.is_empty(), |d| d.pt(px(1.)).pb(px(bottom))).children(out)),
        );
        let to = path.to_string();
        // gpui gives a drop to the topmost target under the pointer, which the project following it would be, taking its own drop.
        let floats = self.floats(&List::Projects(section), at);
        let block = div().flex().flex_col().child(row).child(rows).when(!floats, |d| {
            d.on_drop(cx.listener(move |this, d: &DragRow, _, cx| {
                if moves_into(d, section) {
                    this.arrive(&d.key, section);
                    cx.emit(SidebarEvent::DropProject { path: d.key.clone(), onto: to.clone(), section });
                }
            }))
        });
        // A project just dropped here slides in from where it was let go, lifted over the rows it passes.
        let block = match self.arriving(path) {
            None => block.into_any_element(),
            Some(Arriving::Hidden) => div().invisible().child(block).into_any_element(),
            Some(Arriving::At(o)) => {
                deferred(div().relative().top(px(o)).rounded(px(8.)).bg(nav_fill()).shadow(ui::row_shadow()).child(block)).into_any_element()
            }
        };
        (self.placed(block, &List::Projects(section), at), ui::SIDEBAR_ROW_H + if p.open { height } else { 0. })
    }

    /// Takes a project from another section dropped anywhere on `el` into `to`.
    fn drops_into<E: InteractiveElement + StatefulInteractiveElement>(el: E, to: Section, cx: &mut Context<Self>) -> E {
        // Only a group's card lights up: Pinned and Other have no edge of their own, so a fill would draw a bare box.
        el.drag_over::<DragRow>(move |s, d, _, _| if matches!(to, Section::Group(_)) && moves_into(d, to) { s.bg(FILL_2) } else { s })
            .on_drag_move(cx.listener(move |this, e: &DragMoveEvent<DragRow>, _, cx| this.pass_over(to, e.bounds.contains(&e.event.position), cx)))
            .on_drop(cx.listener(move |this, d: &DragRow, _, cx| {
                if moves_into(d, to) {
                    this.arrive(&d.key, to);
                    cx.emit(SidebarEvent::DropInto { path: d.key.clone(), section: to });
                }
            }))
    }

    /// A section's rows under its head, springing to their height as it opens and shuts; the gap above them springs with them, so a shut section keeps its height.
    fn section_body(&self, id: impl Into<ElementId>, open: bool, rows: Vec<(AnyElement, f32)>, section: Section) -> impl IntoElement {
        let height = if rows.is_empty() { 0. } else { 2. + fold::stacked(rows.iter().map(|r| r.1), 2.) };
        let body = self.tracks(List::Projects(section), div().id("rows"));
        let body = body.flex().flex_col().gap(px(2.)).when(!rows.is_empty(), |d| d.pt(px(2.))).children(rows.into_iter().map(|r| r.0));
        fold::springing(id, open, height, div().child(body))
    }

    fn sections(&self, s: &SectionsFrame, rf: &AsideFrame, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if let Some(pinned) = &s.pinned {
            let open = pinned.open;
            let head = fold_head("aside-pinned", Some(icon("pin", 12., TEXT_4).into_any_element()), "Pinned", open)
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::TogglePins)));
            let rows: Vec<(AnyElement, f32)> = pinned
                .items
                .iter()
                .enumerate()
                .map(|(at, item)| match item {
                    PinnedItem::Project(b) => self.project_block(b, at, false, rf, cx),
                    PinnedItem::Tree { key, row } => {
                        let row = row.as_ref().map(|r| self.tree_row(r, None, "", rf, cx));
                        let open = row.is_some();
                        let height = if open { ui::SIDEBAR_ROW_H } else { 0. };
                        (fold::springing(id(format!("aside-pin-fold:{key}")), open, ui::SIDEBAR_ROW_H, div().children(row)).into_any_element(), height)
                    }
                })
                .collect();
            let body = self.section_body("aside-pinned-fold", open, rows, Section::Pinned);
            out.push(
                Self::drops_into(div().id("aside-pinned-box").flex().flex_col().flex_none().mb(px(4.)).child(head).child(body), Section::Pinned, cx)
                    .into_any_element(),
            );
        }
        for g in &s.groups {
            out.push(self.group_card(g, rf, cx));
        }
        let (blocks, headed, open) = match &s.tail {
            Tail::None => return out,
            Tail::NoMatch(text) => {
                out.push(
                    div()
                        .px(px(10.))
                        .py(px(12.))
                        .text_size(px(12.5))
                        .text_color(TEXT_3)
                        .child(format!("No projects or worktrees match “{text}”."))
                        .into_any_element(),
                );
                return out;
            }
            Tail::Other { blocks, headed, open } => (blocks, *headed, *open),
        };
        let rows: Vec<(AnyElement, f32)> = blocks.iter().enumerate().map(|(at, b)| self.project_block(b, at, false, rf, cx)).collect();
        let head = (headed && (!open || !rows.is_empty() || cx.has_active_drag()))
            .then(|| fold_head("aside-other-head", None, "Other", open).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::ToggleOther))));
        let height = fold::stacked(rows.iter().map(|r| r.1), 1.);
        let rows = self.tracks(List::Projects(Section::Other), div().id("rows")).flex().flex_col().gap(px(1.)).children(rows.into_iter().map(|r| r.0));
        let other =
            div().id("aside-other").flex().flex_col().gap(px(1.)).children(head).child(fold::springing("aside-other-fold", open, height, div().child(rows)));
        out.push(Self::drops_into(other, Section::Other, cx).into_any_element());
        out
    }

    /// A group of projects as a card: its head, then its projects set in under it. A shut group drops the card, leaving its head a row like the others.
    fn group_card(&self, g: &GroupFrame, rf: &AsideFrame, cx: &mut Context<Self>) -> AnyElement {
        let (gid, open) = (g.id, g.open);
        let renaming = self.organize.rename.as_ref().filter(|r| r.group == gid);
        let name = match renaming {
            Some(r) => Input::new(&r.input).appearance(false).p_0().text_size(px(13.5)).into_any_element(),
            None => g.name.clone().into_any_element(),
        };
        let menu = RowMenu::Group(gid);
        let held = rf.menu.as_ref().is_some_and(|m| m.menu == menu);
        let more = menu_button(&format!("group:{gid}"), menu.clone(), rf.menu.as_ref(), false, Self::send, cx);
        let lead = match g.icon.clone() {
            Some(e) => emoji_mark(e),
            None => div().child(icon("folder", 14., TEXT_3)),
        };
        // The card stays while the rows are still springing shut, so it doesn't vanish from under them.
        let filled = !matches!(g.body, GroupBody::Hidden);
        let head = div()
            .id(("aside-group", gid as usize))
            .group(CARD_HEAD)
            .h(px(32.))
            .pl(px(6.))
            .pr(px(5.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(7.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT)
            .when(!filled, |d| d.hover(|s| s.bg(FILL_2)))
            .child(div().w(px(20.)).flex().flex_none().justify_center().child(lead))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(div().flex_none().when(!held, |d| d.opacity(0.).group_hover(CARD_HEAD, |s| s.opacity(1.))).child(more))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                if this.organize.rename.as_ref().is_some_and(|r| r.group == gid) {
                    return;
                }
                cx.emit(SidebarEvent::ToggleGroup { id: gid, clicks: ev.click_count() });
            }))
            .on_mouse_down(MouseButton::Right, open_on_right_click(menu, Self::send, cx));
        let room = self.room(Section::Group(gid));
        let rows: Vec<(AnyElement, f32)> = match &g.body {
            GroupBody::Hidden => vec![],
            // The project held over the card takes the hint's place.
            GroupBody::Hint if room.is_some_and(|(_, over)| over) => vec![],
            GroupBody::Hint => vec![(
                div()
                    .h(px(ui::SIDEBAR_ROW_H))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .text_size(px(12.5))
                    .text_color(TEXT_4)
                    .child("Drag projects here")
                    .into_any_element(),
                ui::SIDEBAR_ROW_H,
            )],
            GroupBody::Blocks(blocks) => blocks.iter().enumerate().map(|(at, b)| self.project_block(b, at, at + 1 == blocks.len(), rf, cx)).collect(),
        };
        let body = self.section_body(("aside-group-fold", gid as usize), open, rows, Section::Group(gid));
        // A project held over the card opens room for itself inside it, so the card already holds it where it will land.
        let room = room.map(|(h, over)| fold::springing(("aside-group-room", gid as usize), over, h + 2., div().h(px(h + 2.))));
        let card = div()
            .id(("aside-group-box", gid as usize))
            .flex()
            .flex_none()
            .flex_col()
            .mb(px(8.))
            .p(px(4.))
            .rounded(px(12.))
            .when(filled, |d| d.bg(FILL_1))
            .child(head)
            .child(div().pl(px(12.)).child(body).children(room));
        Self::drops_into(card, Section::Group(gid), cx).into_any_element()
    }

    fn sessions(&self, buckets: &[Bucket], empty: Option<&str>, rf: &AsideFrame, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(text) = empty {
            return vec![div().px(px(10.)).py(px(12.)).text_size(px(12.5)).text_color(TEXT_3).child(text.to_string()).into_any_element()];
        }
        buckets
            .iter()
            .map(|b| {
                let rows = div().flex().flex_col().gap(px(1.)).children(b.rows.iter().map(|r| self.tree_row(r, None, "", rf, cx)));
                let Some(lane) = b.lane else { return rows.into_any_element() };
                let head = fold_head(("aside-lane", lane as usize), None, lane_name(lane), b.open)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::ToggleLane(lane))));
                let height = fold::stacked(vec![ui::SIDEBAR_ROW_H; b.rows.len()], 1.);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(head)
                    .child(fold::springing(("aside-lane-fold", lane as usize), b.open, height, rows))
                    .into_any_element()
            })
            .collect()
    }

    fn scratch_section(&self, s: &ScratchFrame, rf: &AsideFrame, cx: &mut Context<Self>) -> Div {
        let open = s.open;
        let roll = (!open).then(|| ui::indicator(id("aside-scratch-roll".to_string()), s.roll)).flatten();
        let chevron = div().when(open, |d| d.invisible().group_hover(HEAD, |s| s.visible())).child(icon(
            if open { "chevron-down" } else { "chevron-right" },
            11.,
            TEXT_4,
        ));
        let toggle = div()
            .id(HEAD)
            .group(HEAD)
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT_2)
            .child("Chats")
            .child(chevron)
            .children(roll)
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::ToggleScratch)));
        let new = icon_button_sized("aside-scratch-new", "plus", 22., TEXT_3)
            .rounded(px(6.))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::NewScratch)));
        let head = section_head().pl(px(6.)).child(toggle).child(new);
        let height = fold::stacked((0..s.count).map(|_| ui::SIDEBAR_ROW_H), 1.).min(ui::SIDEBAR_ROW_H * MAX_ROWS);
        let (mut folders, mut loose) = (Vec::new(), Vec::new());
        for r in &s.rows {
            match r {
                ScratchRow::Loose { path, title, folder, selected, state, was } => {
                    loose.push(self.loose_row(path, title, folder, *selected, *state, was.as_ref(), rf, cx))
                }
                ScratchRow::Folder { ix, path, name, selected, state, was, renames } => {
                    let row = self.scratch_row(*ix, path, name, *selected, *state, was.as_ref(), *renames, rf, cx);
                    folders.push(self.placed(row, &List::Threads, *ix));
                }
            }
        }
        // Folders come before loose threads, and only folders move.
        let folders = (!folders.is_empty()).then(|| self.tracks(List::Threads, div().id("folders")).flex().flex_col().gap(px(1.)).children(folders));
        let list = div()
            .id("aside-scratch-rows")
            .track_scroll(&self.reorder.threads)
            .max_h(px(height))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(folders)
            .children(loose);
        let list = div().child(list);
        div().flex().flex_col().flex_none().child(head).child(fold::springing("aside-scratch-fold", open, height, list))
    }

    #[expect(clippy::too_many_arguments, reason = "a view helper takes each part it draws")]
    fn loose_row(
        &self,
        path: &str,
        title: &str,
        folder: &str,
        selected: bool,
        state: Option<ui::State>,
        was: Option<&(String, Instant)>,
        rf: &AsideFrame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mark = ui::indicator(id(format!("aside-spin:{path}")), state);
        let label = with_sub(done_name(row_name(was, path, title.to_string(), state, selected, rf.reduce_motion), state), Some(folder.to_string()), false);
        let key = path.to_string();
        ui::worktree_row(id(format!("aside-tree:{path}")), "terminal", label, selected, mark)
            .pl(px(6.))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::SelectTree { project: key.clone(), tree: None, progress: false })))
            .into_any_element()
    }

    #[expect(clippy::too_many_arguments, reason = "a view helper takes each part it draws")]
    fn scratch_row(
        &self,
        ix: usize,
        path: &str,
        name: &str,
        selected: bool,
        state: Option<ui::State>,
        was: Option<&(String, Instant)>,
        renames: bool,
        rf: &AsideFrame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mark = ui::indicator(id(format!("aside-spin:{path}")), state);
        let label = match self.rename.as_ref().filter(|r| r.tree == path) {
            Some(r) => Input::new(&r.input).appearance(false).p_0().text_size(px(13.)).into_any_element(),
            None => done_name(row_name(was, path, name.to_string(), state, selected, rf.reduce_motion), state),
        };
        let menu = RowMenu::Scratch(path.to_string());
        let open = rf.menu.as_ref().is_some_and(|m| m.menu == menu) || self.hover.on_project(path);
        let trail = ui::row_trail(None, vec![menu_button(path, menu.clone(), rf.menu.as_ref(), false, Self::send, cx)], open);
        let key = path.to_string();
        let row = ui::worktree_row(id(format!("aside-tree:{path}")), "folder", label, selected, mark)
            .pl(px(6.))
            .child(trail)
            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                // The rename input sits inside the row; its clicks must not restart or leave it.
                if this.renaming(&key) {
                    return;
                }
                if ev.click_count() > 1 && renames {
                    return cx.emit(SidebarEvent::Rename(key.clone()));
                }
                cx.emit(SidebarEvent::SelectTree { project: key.clone(), tree: None, progress: false });
            }))
            .on_mouse_down(MouseButton::Right, open_on_right_click(menu, Self::send, cx));
        let pointed = path.to_string();
        self.holds(row, List::Threads, ix, path.to_string(), true, cx)
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                this.hover.point_project(&pointed, *over);
                cx.notify();
            }))
            .into_any_element()
    }

    fn empty_space(&self, name: &str, cx: &mut Context<Self>) -> AnyElement {
        let open = ui::button("space-empty-open", ui::Variant::Secondary, None, "Open folder\u{2026}")
            .h(px(26.))
            .text_size(px(12.5))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::OpenFolder)));
        let clone = ui::button("space-empty-clone", ui::Variant::Secondary, None, "Clone\u{2026}")
            .h(px(26.))
            .text_size(px(12.5))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::CloneProject)));
        div()
            .mx(px(8.))
            .my(px(20.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .text_center()
            .text_size(px(12.5))
            .text_color(TEXT_3)
            .child(icon("folder", 22., TEXT_4))
            .child(div().font_weight(FontWeight::MEDIUM).text_color(TEXT).child(format!("No projects on {name} yet")))
            .child("Open a folder that's already there, or clone a repository onto it.")
            .child(div().flex().gap(px(6.)).child(open).child(clone))
            .into_any_element()
    }

    fn notice(&self, frame: &AsideFrame, cx: &mut Context<Self>) -> Option<AnyElement> {
        match &frame.update {
            Update::Idle => frame.star.clone().map(|s| s.into_any_element()),
            Update::Ready { .. } => None,
            Update::WhatsNew { version } => {
                let url = release_url(version);
                let dismiss = div()
                    .id("aside-whats-new-dismiss")
                    .size(px(20.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .hover(|s| s.bg(FILL_3))
                    .child(icon("x", 12., TEXT_3))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(SidebarEvent::DismissWhatsNew);
                    }));
                Some(
                    div()
                        .id("aside-whats-new")
                        .mt(px(8.))
                        .mx(px(2.))
                        .py(px(8.))
                        .pl(px(10.))
                        .pr(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .rounded(px(12.))
                        .bg(SIDE_NOTICE)
                        .shadow(vec![ui::ring(FILL_3, 0.5)])
                        .text_size(px(12.))
                        .text_color(TEXT)
                        .cursor_pointer()
                        .child(icon("sparkle", 12., TEXT_2))
                        .child(div().flex_1().min_w_0().truncate().child(format!("What's new in {version}")))
                        .child(dismiss)
                        .on_click(move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.open_url(&url))
                        .into_any_element(),
                )
            }
        }
    }

    fn resizable(&self, d: Div, seam: bool, cx: &mut Context<Self>) -> Div {
        if !seam {
            return d;
        }
        let col = Column::Projects;
        let handle = seam_grip(("resize-column", col as usize), Axis::Row, move |_: &mut Self, cx| cx.emit(SidebarEvent::ResetWidth(col)), cx)
            .right(px(-crate::desktop::chrome::SEAM / 2.))
            .on_drag(col, |_, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| EmptyView)
            });
        // Deferred so the handle straddles the edge: `column()` clips its children.
        d.relative().child(deferred(handle)).on_drag_move(cx.listener(move |_, e: &DragMoveEvent<Column>, _, cx| {
            if *e.drag(cx) == col {
                cx.emit(SidebarEvent::Drag(col, f32::from(e.event.position.x - e.bounds.left())));
            }
        }))
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.slide_rows(window, cx);
        let root = div().size_full().flex().flex_col();
        let Some(f) = self.frame.as_ref() else { return root };
        // The sidebar's stretch of the title bar: past the traffic lights, which overhang it from the rail, the sidebar
        // toggle, the space's name, and the inbox.
        let collapse = f.collapse.then(|| {
            slot("aside-collapse", false, TOGGLE)
                .child(icon("sidebar-collapse", 17., TEXT_2))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::Collapse)))
        });
        let tools = f.tools.as_ref().map(|t| {
            let bell = inbox_button("aside-inbox", 28., t.unseen, t.inbox.is_some(), cx.listener(|_, _: &MouseDownEvent, _, cx| cx.emit(SidebarEvent::Bell)));
            div()
                .flex_none()
                .mt(px(6.))
                .h(px(34.))
                .flex()
                .items_center()
                .child(div().relative().child(bell).children(t.inbox.clone().map(|inbox| hung(32., -8., inbox))))
        });
        // The name and the tools each sit 6pt down a 40pt row of their own; lifting them centres them on the title bar.
        let head = div()
            .flex_1()
            .min_w_0()
            .mt(px(-6.))
            .flex()
            .gap(px(4.))
            .child(div().flex_1().min_w_0().mt(px(6.)).h(px(34.)).flex().items_center().child(self.machine_menu.clone()))
            .children(tools);
        let top = drag_area(div())
            .h(px(HEADER))
            .flex_none()
            .mx(px(-8.))
            .pl(px(f.head_pad))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .children(collapse)
            .child(head);
        if f.head_only {
            let strip = ui::side(div()).bg(nav_fill());
            return root.child(strip.w(px(f.width)).h(px(HEADER)).flex_none().px(px(8.)).flex().flex_col().child(top));
        }
        let sections = match &f.body {
            Body::Empty(name) => vec![self.empty_space(name, cx)],
            Body::Sections(s) => self.sections(s, f, cx),
            Body::Sessions { buckets, empty } => self.sessions(buckets, empty.as_deref(), f, cx),
        };
        let list = div().flex().flex_col().gap(px(1.)).children(sections);
        let list = div().id("aside-repos").track_scroll(&self.reorder.projects).size_full().overflow_y_scroll().flex().flex_col().child(list);
        // Rows scrolled up fade out under the Sessions head rather than being cut at it; at rest there's nothing above to fade, and the first row stays whole.
        // See-through glass has no colour of its own to fade to, so it keeps the plain edge.
        let scrolled = self.reorder.projects.offset().y < px(0.);
        let fade = (scrolled && !see_through()).then(|| {
            let fill = nav_fill();
            div().absolute().top_0().left_0().right_0().h(px(FADE)).bg(linear_gradient(
                180.,
                linear_color_stop(fill, 0.),
                linear_color_stop(fill.opacity(0.), 1.),
            ))
        });
        let body = div().relative().flex_1().min_h_0().child(list).children(fade);
        let scratch = f.scratch.as_ref().map(|s| self.scratch_section(s, f, cx));
        let keys = f.new_keys.clone().map(|k| div().text_size(px(11.)).text_color(TEXT_4).invisible().group_hover(NEW_ROW, |s| s.visible()).child(k));
        // The menu a right-click on no row opens: no row's button draws it.
        let menu = f.menu.as_ref().filter(|m| m.menu == RowMenu::Sidebar).map(|m| menu_pop(m, Self::send, cx));
        let new_session = ui::nav_row("aside-new-session", "compose", "New session", false)
            .group(NEW_ROW)
            .mt(px(2.))
            .mb(px(4.))
            .text_color(TEXT)
            .font_weight(FontWeight::MEDIUM)
            .children(keys)
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SidebarEvent::NewSession)));
        let aside = ui::side(div())
            .bg(nav_fill())
            .relative()
            .w(px(f.width))
            .flex_none()
            .h_full()
            .px(px(8.))
            .pb(px(10.))
            .flex()
            .flex_col()
            .child(top)
            .child(new_session)
            .children(scratch)
            .child(self.header.clone())
            .child(body)
            .child(self.agent_cli.clone())
            .children(self.notice(f, cx))
            .children(menu)
            .child({
                let edge = self.edge.clone();
                canvas(move |b, _, _| edge.set(Some(b.right())), |_, _, _, _| {}).absolute().inset_0()
            })
            .on_mouse_down(MouseButton::Right, open_on_right_click(RowMenu::Sidebar, Self::send, cx))
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<DragRow>, _, cx| this.move_row(e, cx)))
            .capture_any_mouse_up(cx.listener(|this, e: &MouseUpEvent, _, cx| {
                if e.button == MouseButton::Left {
                    this.release_row(cx);
                }
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.release_row(cx)));
        root.child(self.resizable(aside, f.seam, cx))
    }
}

const FADE: f32 = 16.;
const FOLD_HEAD: &str = "fold-head";
const NEW_ROW: &str = "new-session-row";
const CARD_HEAD: &str = "card-head";

/// The quiet head over a status lane, Pinned or Other; its chevron shows while it's hovered or shut.
fn fold_head(id: impl Into<ElementId>, lead: Option<AnyElement>, name: &str, open: bool) -> Stateful<Div> {
    let chevron = div().when(open, |d| d.invisible().group_hover(FOLD_HEAD, |s| s.visible())).child(icon(
        if open { "chevron-down" } else { "chevron-right" },
        11.,
        TEXT_4,
    ));
    div()
        .id(id)
        .group(FOLD_HEAD)
        .h(px(26.))
        .pt(px(4.))
        .px(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(TEXT_4)
        .hover(|s| s.text_color(TEXT_2))
        .children(lead)
        .child(name.to_string())
        .child(chevron)
}

/// `d` carries a project from another section than `to`.
fn moves_into(d: &DragRow, to: Section) -> bool {
    matches!(d.list, List::Projects(from) if from != to)
}

/// Two trail marks as one: `first`, then `second` after it, or whichever of them there is.
fn beside(first: Option<AnyElement>, second: Option<AnyElement>) -> Option<AnyElement> {
    match (first, second) {
        (Some(a), Some(b)) => Some(div().flex().items_center().gap(px(6.)).child(a).child(b).into_any_element()),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::{Lead, lead};

    #[test]
    fn a_status_takes_the_leading_slot_on_any_machine_else_an_other_machines_icon_else_the_pr_or_branch() {
        assert_eq!(lead(true, true, true), Lead::Status);
        assert_eq!(lead(true, false, false), Lead::Status);
        assert_eq!(lead(false, true, true), Lead::Machine);
        assert_eq!(lead(false, false, true), Lead::Pr);
        assert_eq!(lead(false, false, false), Lead::Glyph);
    }
}
