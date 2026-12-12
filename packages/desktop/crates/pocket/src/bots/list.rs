//! The Bots sidebar: the main bot pinned on top, the bots in no folder, then each folder with its bots, a two-line row
//! per bot. A folder folds, renames and deletes from its header; a bot moves by dragging it onto a folder or by its
//! menu's Move to.

pub(crate) mod logic;

use crate::desktop::Desktop;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use logic::Said;
use theme::*;
use ui::{Look, Mood};

#[derive(Clone, PartialEq)]
pub(crate) struct Row {
    pub id: String,
    pub name: String,
    pub look: Look,
    pub said: Said,
    pub paused: bool,
    /// Its chat changed since the owner last looked, or it needs them.
    pub bold: bool,
    /// Its chat changed since the owner last looked.
    pub unread: bool,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Folder {
    pub id: String,
    pub name: String,
    pub folded: bool,
    pub rows: Vec<Row>,
}

/// The plain data `Desktop` hands the list each frame.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Frame {
    pub main: Option<Row>,
    pub loose: Vec<Row>,
    pub folders: Vec<Folder>,
    pub selected: Option<String>,
    pub listed: bool,
}

pub(crate) enum BotListEvent {
    Select(String),
    /// New bot, landing in the folder given.
    New(Option<String>),
    Fold(String),
    Rename {
        folder: String,
        name: String,
    },
    DeleteFolder(String),
    /// Moves the bot into the folder, or out of every folder for `None`.
    Move {
        bot: String,
        to: Option<String>,
    },
    NewFolder(String),
    EditLook(String),
    MakeMain(String),
    Pause(String, bool),
    Delete(String),
}

#[derive(Clone, PartialEq)]
enum Menu {
    Bot { id: String, at: Point<Pixels> },
    Folder { id: String, at: Point<Pixels> },
}

/// A bot being dragged onto a folder.
#[derive(Clone)]
struct DragBot {
    id: String,
    name: String,
    look: Look,
}

impl Render for DragBot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        ui::pop(div())
            .px(px(10.))
            .py(px(6.))
            .rounded(px(10.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(ui::mascot(self.look, 22., Mood::Idle))
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(self.name.clone()))
    }
}

pub(crate) struct BotList {
    frame: Frame,
    menu: Option<Menu>,
    renaming: Option<String>,
    rename: Entity<InputState>,
    search: Entity<InputState>,
    searching: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<BotListEvent> for BotList {}

impl BotList {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rename = cx.new(|cx| InputState::new(window, cx).placeholder("Folder name"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search bots"));
        let subs = vec![
            cx.subscribe(&rename, |this, _, ev: &InputEvent, cx| match ev {
                InputEvent::PressEnter { .. } | InputEvent::Blur => this.commit_rename(cx),
                _ => {}
            }),
            cx.subscribe(&search, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        Self { frame: Frame::default(), menu: None, renaming: None, rename, search, searching: false, _subs: subs }
    }

    pub(crate) fn set(&mut self, frame: Frame, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            crate::region::notify_after_draw(cx);
        }
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu.is_some()
    }

    pub(crate) fn shut_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn rename_folder(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.start_rename(folder, window, cx);
    }

    fn start_rename(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.frame.folders.iter().find(|f| f.id == folder).map(|f| f.name.clone()).unwrap_or_default();
        self.menu = None;
        self.renaming = Some(folder.to_string());
        self.rename.update(cx, |s, cx| {
            s.set_value(name, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.renaming.take() else { return };
        let name = self.rename.read(cx).value().trim().to_string();
        let old = self.frame.folders.iter().find(|f| f.id == folder).map(|f| f.name.as_str());
        if !name.is_empty() && old != Some(name.as_str()) {
            cx.emit(BotListEvent::Rename { folder, name });
        }
        cx.notify();
    }

    fn emit(&mut self, ev: BotListEvent, cx: &mut Context<Self>) {
        self.menu = None;
        cx.emit(ev);
        cx.notify();
    }

    fn row(&self, r: &Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.frame.selected.as_deref() == Some(r.id.as_str());
        let (id, menu_id) = (r.id.clone(), r.id.clone());
        let drag = DragBot { id: r.id.clone(), name: r.name.clone(), look: r.look };
        let name_weight = if r.bold { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
        let line_color = if r.said.needs_you {
            WAITING_TEXT
        } else if r.bold {
            TEXT
        } else {
            TEXT_2
        };
        div()
            .id(SharedString::from(format!("bot-row-{}", r.id)))
            .w_full()
            .h(px(62.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .pl(px(8.))
            .pr(px(12.))
            .rounded(px(14.))
            .cursor_pointer()
            .when(selected, |d| d.bg(FILL_3))
            .when(!selected, |d| d.hover(|s| s.bg(FILL_2)))
            .child(div().when(r.paused, |d| d.opacity(0.6)).child(ui::mascot(r.look, 38., r.said.mood)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(div().text_size(px(14.)).line_height(px(19.)).font_weight(name_weight).text_color(TEXT).truncate().child(r.name.clone()))
                    .child(div().text_size(px(13.)).line_height(px(18.)).text_color(line_color).truncate().child(r.said.line.clone())),
            )
            .when(r.unread, |d| d.child(div().size(px(8.)).flex_none().rounded_full().bg(rgb(0x3b82f6))))
            .on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::Select(id.clone()), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.menu = Some(Menu::Bot { id: menu_id.clone(), at: e.position });
                    cx.notify();
                }),
            )
    }

    fn main_row(&self, r: &Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.frame.selected.as_deref() == Some(r.id.as_str());
        let (id, menu_id) = (r.id.clone(), r.id.clone());
        div()
            .id("bot-main")
            .mx(px(4.))
            .pt(px(2.))
            .pb(px(10.))
            .mb(px(6.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .rounded(px(14.))
            .cursor_pointer()
            .when(!selected, |d| d.hover(|s| s.opacity(0.85)))
            .child(ui::mascot(r.look, 64., r.said.mood))
            .child(div().text_size(px(13.)).font_weight(if r.bold { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM }).text_color(TEXT).child(r.name.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::Select(id.clone()), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.menu = Some(Menu::Bot { id: menu_id.clone(), at: e.position });
                    cx.notify();
                }),
            )
    }

    fn folder(&self, i: usize, f: &Folder, cx: &mut Context<Self>) -> Stateful<Div> {
        let (fold, drop_to, plus, more) = (f.id.clone(), f.id.clone(), f.id.clone(), f.id.clone());
        let title: AnyElement = if self.renaming.as_deref() == Some(f.id.as_str()) {
            div().flex_1().child(Input::new(&self.rename)).into_any_element()
        } else {
            div().flex_1().min_w_0().truncate().text_size(px(13.)).text_color(TEXT_3).child(f.name.clone()).into_any_element()
        };
        let group = SharedString::from(format!("bot-folder-{i}"));
        let tools = div()
            .flex()
            .items_center()
            .invisible()
            .group_hover(group.clone(), |s| s.visible())
            .child(
                ui::icon_button_sized(("bot-folder-new", i), "plus", 22., TEXT_3)
                    .tooltip(|window, cx| Tooltip::new("New bot in this folder").build(window, cx))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::New(Some(plus.clone())), cx))),
            )
            .child(ui::icon_button_sized(("bot-folder-more", i), "more", 22., TEXT_3).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let open = matches!(&this.menu, Some(Menu::Folder { id, .. }) if *id == more);
                    this.menu = (!open).then(|| Menu::Folder { id: more.clone(), at: e.position });
                    cx.notify();
                }),
            ));
        let head = div()
            .id(("bot-folder-head", i))
            .group(group)
            .h(px(32.))
            .mt(px(10.))
            .pl(px(10.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .child(title)
            .when(f.folded, |d| d.child(icon("chevron-right", 11., TEXT_4)))
            .child(tools)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::Fold(fold.clone()), cx)));
        let rows: Vec<Stateful<Div>> = if f.folded { vec![] } else { f.rows.iter().map(|r| self.row(r, cx)).collect() };
        let empty = (!f.folded && f.rows.is_empty()).then(|| div().px(px(10.)).py(px(6.)).text_size(px(12.)).text_color(TEXT_3).child("Drag a bot here"));
        div()
            .id(("bot-folder", i))
            .rounded(px(10.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(head)
            .children(rows)
            .children(empty)
            .drag_over::<DragBot>(|s, _, _, _| s.bg(FILL_2))
            .on_drop(cx.listener(move |this, d: &DragBot, _, cx| this.emit(BotListEvent::Move { bot: d.id.clone(), to: Some(drop_to.clone()) }, cx)))
    }

    fn menu(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (at, rows): (Point<Pixels>, Vec<AnyElement>) = match self.menu.as_ref()? {
            Menu::Folder { id, at } => {
                let (rename, delete) = (id.clone(), id.clone());
                let rows = vec![
                    ui::menu_row("bot-folder-rename", "pencil", "Rename", None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.start_rename(&rename, window, cx)))
                        .into_any_element(),
                    ui::menu_divider().into_any_element(),
                    ui::danger_row("bot-folder-delete", "trash", "Delete folder")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::DeleteFolder(delete.clone()), cx)))
                        .into_any_element(),
                    div().px(px(10.)).pb(px(4.)).text_size(px(11.5)).text_color(TEXT_3).child("Its bots stay.").into_any_element(),
                ];
                (*at, rows)
            }
            Menu::Bot { id, at } => {
                let f = &self.frame;
                let row = f.main.iter().chain(&f.loose).chain(f.folders.iter().flat_map(|f| &f.rows)).find(|r| r.id == *id)?;
                let current = f.folders.iter().find(|f| f.rows.iter().any(|r| r.id == *id)).map(|f| f.id.clone());
                let mut rows = vec![ui::menu_label("Move to").into_any_element()];
                for (i, folder) in f.folders.iter().enumerate() {
                    let (bot, to) = (id.clone(), folder.id.clone());
                    rows.push(
                        ui::menu_pick(("bot-move", i), icon("folder", 13., TEXT_3), &folder.name, current.as_deref() == Some(folder.id.as_str()))
                            .on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::Move { bot: bot.clone(), to: Some(to.clone()) }, cx)),
                            )
                            .into_any_element(),
                    );
                }
                let bot = id.clone();
                rows.push(
                    ui::menu_pick("bot-move-none", div(), "No folder", current.is_none())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::Move { bot: bot.clone(), to: None }, cx)))
                        .into_any_element(),
                );
                let bot = id.clone();
                rows.push(
                    ui::menu_row("bot-move-new", "folder-plus", "New folder", None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::NewFolder(bot.clone()), cx)))
                        .into_any_element(),
                );
                rows.push(ui::menu_divider().into_any_element());
                let bot = id.clone();
                rows.push(
                    ui::menu_row("bot-row-look", "sparkle", "Edit look", None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::EditLook(bot.clone()), cx)))
                        .into_any_element(),
                );
                if f.main.as_ref().is_none_or(|m| m.id != *id) {
                    let bot = id.clone();
                    rows.push(
                        ui::menu_row("bot-row-main", "pin", "Pin on top", None)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::MakeMain(bot.clone()), cx)))
                            .into_any_element(),
                    );
                }
                let (bot, paused) = (id.clone(), row.paused);
                rows.push(
                    ui::menu_row("bot-row-pause", if paused { "play" } else { "status-paused" }, if paused { "Wake" } else { "Pause" }, None)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::Pause(bot.clone(), !paused), cx)))
                        .into_any_element(),
                );
                rows.push(ui::menu_divider().into_any_element());
                let bot = id.clone();
                rows.push(
                    ui::danger_row("bot-row-delete", "trash", "Delete…")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.emit(BotListEvent::Delete(bot.clone()), cx)))
                        .into_any_element(),
                );
                (*at, rows)
            }
        };
        let list = ui::pop(div().occlude().w(px(220.)).p(px(4.)).rounded(px(R_POPOVER)).flex().flex_col()).children(rows).on_mouse_down_out(cx.listener(
            |this, _: &MouseDownEvent, _, cx| {
                this.menu = None;
                cx.notify();
            },
        ));
        Some(deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(ui::menu_in("bot-list-menu-in", list))).with_priority(2))
    }
}

fn skeleton() -> Div {
    let bar = |w: f32, h: f32| div().h(px(h)).w(relative(w)).rounded(px(6.)).bg(FILL_3);
    div()
        .h(px(58.))
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .child(div().size(px(38.)).rounded(px(14.)).bg(FILL_3))
        .child(div().flex_1().flex().flex_col().gap(px(8.)).child(bar(0.64, 11.)).child(bar(0.44, 9.)))
}

impl Render for BotList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let round = |id: &'static str, glyph: &str| {
            div()
                .id(id)
                .size(px(32.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(FILL_2)
                .hover(|s| s.bg(FILL_4))
                .cursor_pointer()
                .child(icon(glyph, 16., TEXT_2))
        };
        let search = round("bot-list-search", "search").tooltip(|window, cx| Tooltip::new("Search").build(window, cx)).on_click(cx.listener(
            |this, _: &ClickEvent, window, cx| {
                this.searching = !this.searching;
                this.search.update(cx, |s, cx| {
                    s.set_value("", window, cx);
                    if this.searching {
                        s.focus(window, cx);
                    }
                });
                cx.notify();
            },
        ));
        let new = round("bot-list-new", "plus")
            .tooltip(|window, cx| Tooltip::new("New bot").build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.emit(BotListEvent::New(None), cx)));
        let head = div().h(px(44.)).flex().flex_none().items_center().justify_end().gap(px(8.)).pr(px(6.)).child(search).child(new);
        let field = self.searching.then(|| div().px(px(6.)).pb(px(8.)).child(Input::new(&self.search)));
        let mut f = self.frame.clone();
        let q = self.search.read(cx).value().trim().to_lowercase();
        if self.searching && !q.is_empty() {
            let hit = |r: &Row| r.name.to_lowercase().contains(&q);
            f.main = f.main.filter(|r| hit(r));
            f.loose.retain(|r| hit(r));
            for folder in &mut f.folders {
                folder.rows.retain(|r| hit(r));
            }
            f.folders.retain(|folder| !folder.rows.is_empty());
        }
        let body = if !f.listed {
            div().flex().flex_col().children((0..3).map(|_| skeleton()))
        } else if f.main.is_none() {
            div()
                .px(px(10.))
                .py(px(4.))
                .text_size(px(12.5))
                .line_height(px(18.))
                .text_color(TEXT_2)
                .child("No bots yet. A bot does a job for you and remembers how you like it done.")
        } else {
            let loose: Vec<Stateful<Div>> = f.loose.iter().map(|r| self.row(r, cx)).collect();
            let folders: Vec<Stateful<Div>> = f.folders.iter().enumerate().map(|(i, folder)| self.folder(i, folder, cx)).collect();
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(f.main.as_ref().map(|m| self.main_row(m, cx)))
                .child(
                    div()
                        .id("bot-loose")
                        .mt(px(6.))
                        .min_h(px(8.))
                        .rounded(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(loose)
                        .drag_over::<DragBot>(|s, _, _, _| s.bg(FILL_2))
                        .on_drop(cx.listener(|this, d: &DragBot, _, cx| this.emit(BotListEvent::Move { bot: d.id.clone(), to: None }, cx))),
                )
                .children(folders)
        };
        let menu = self.menu(cx);
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(nav_fill())
            .pt(px(6.))
            .child(div().px(px(6.)).child(head))
            .children(field)
            .child(div().id("bot-list-scroll").flex_1().min_h_0().overflow_y_scroll().pl(px(6.)).pr(px(8.)).pb(px(10.)).child(body))
            .child(div().absolute().top_0().bottom_0().right_0().w(px(0.5)).bg(SEPARATOR))
            .children(menu)
    }
}

impl Desktop {
    pub(crate) fn sync_bot_list(&self, cx: &mut Context<Self>) {
        let roster = self.agents.bots.clone();
        let now = crate::util::now_ms() / 60_000 * 60_000;
        let shown = self.shown_bot().map(|b| b.id);
        let reading = self.bot_screens.tab == super::tab::Tab::Chat;
        let arranged = logic::arrange(&roster.bots, &roster.groups, &self.store.bots);
        let mut row = |id: &str| -> Option<Row> {
            let b = roster.bot(id)?;
            let said = logic::said(b, &self.agents.list, &self.agents.pending, now);
            // The chat on screen is marked read as it shows.
            let bold = said.needs_you || (b.unread && !(reading && shown.as_deref() == Some(id)));
            let unread = b.unread && !(reading && shown.as_deref() == Some(id));
            Some(Row { id: b.id.clone(), name: b.name.clone(), look: Look::decode(&b.avatar), said, paused: b.paused, bold, unread })
        };
        let main = arranged.main.as_deref().and_then(&mut row);
        let loose = arranged.loose.iter().filter_map(|id| row(id)).collect();
        let folders = arranged
            .folders
            .iter()
            .map(|(g, ids)| Folder {
                id: g.id.clone(),
                name: g.name.clone(),
                folded: self.store.bots.folded.contains(&g.id),
                rows: ids.iter().filter_map(|id| row(id)).collect(),
            })
            .collect();
        let frame = Frame { main, loose, folders, selected: shown, listed: roster.listed };
        self.bot_screens.list.update(cx, |l, cx| l.set(frame, cx));
    }
}
