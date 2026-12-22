//! The Design page: the library of designs pocketd keeps, in folders across projects.

pub(crate) mod agent;
mod bulk_bar;
mod card;
pub(crate) mod chip;
mod dialogs;
mod edit;
mod editor;
mod folders;
mod grid;
pub(crate) mod library;
mod menus;
mod open;
mod page;
mod pane;
mod saves;
mod source;
mod states;
mod thumbs;
mod toolbar;

use agents::design::{Design as Record, Folder, Load};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use library::{Filters, Picks, Scope, Sort, View};
use std::collections::HashMap;

pub(crate) use saves::{Save, Saves};

/// Something the page asks of the desktop, which holds the catalog and talks to pocketd.
pub(crate) enum DesignEvent {
    Leave,
    Open(String),
    CreateFolder {
        name: String,
        designs: Vec<String>,
    },
    RenameFolder {
        id: String,
        name: String,
    },
    DeleteFolder(String),
    Move {
        designs: Vec<String>,
        folder: Option<String>,
    },
    Refresh,
    /// The designs on screen changed: their pictures are wanted.
    Pictures,
    FocusRoot,
}

impl EventEmitter<DesignEvent> for Design {}

/// A popover or menu over the page, at most one.
#[derive(Clone, PartialEq)]
pub(super) enum Menu {
    Filter,
    Sort,
    Move(String),
    MovePicked,
    Folder(String),
}

impl Menu {
    fn hangs(&self, visible: &[&str], picks: &Picks, folders: &[Folder]) -> bool {
        match self {
            Menu::Move(id) => visible.contains(&id.as_str()),
            Menu::MovePicked => !picks.picked.is_empty(),
            Menu::Folder(id) => folders.iter().any(|f| &f.id == id),
            Menu::Filter | Menu::Sort => true,
        }
    }
}

/// A dialog over the page, at most one.
#[derive(Clone, PartialEq)]
pub(super) enum Dialog {
    /// A new folder, with `designs` moved into it in the same step.
    New {
        designs: Vec<String>,
    },
    Rename {
        id: String,
    },
    /// Deleting `id`, once the user has seen what it holds.
    Delete {
        id: String,
    },
}

#[derive(Clone)]
pub(super) struct DragDesigns {
    pub(super) ids: Vec<String>,
    pub(super) title: String,
}

impl Render for DragDesigns {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use theme::*;
        let label = if self.ids.len() == 1 { self.title.clone() } else { format!("{} designs", self.ids.len()) };
        div()
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(POPOVER)
            .shadow(vec![ui::ring(SEPARATOR_STRONG, 1.), ui::shadow(SHADOW, 4., 12.)])
            .text_size(px(12.5))
            .text_color(TEXT)
            .child(label)
    }
}

pub(crate) struct Design {
    designs: Vec<Record>,
    folders: Vec<Folder>,
    /// The catalog revision `designs` and `folders` were taken at.
    revision: u64,
    names: HashMap<String, String>,
    pub(super) filters: Filters,
    view: View,
    pub(super) picks: Picks,
    load: Load,
    stale: bool,
    offered: bool,
    online: bool,
    /// How many designs each project has, whatever the library shows.
    counts: HashMap<String, usize>,
    pub(super) search: Entity<InputState>,
    pub(super) searching: bool,
    pub(super) name: Entity<InputState>,
    pub(super) name_problem: Option<&'static str>,
    pub(super) menu: Option<Menu>,
    pub(super) dialog: Option<Dialog>,
    pub(super) folders_open: bool,
    pub(super) scroll: UniformListScrollHandle,
    /// The library's width, from the window's, as the last draw took it.
    pub(super) width: f32,
    /// What the right of the folder row says: a save, a failure, what changed.
    pub(super) notice: Option<String>,
    /// The design asked for to open, whose document has not come.
    pub(crate) opening: Option<String>,
    /// The designs open as tabs, by host and id; each holds its own draft and history, so a switch to another design leaks nothing into it.
    pub(crate) editors: HashMap<pane::Slot, Entity<editor::Editor>>,
    pub(crate) editor_subs: HashMap<pane::Slot, Subscription>,
    pub(crate) thumbs: thumbs::Thumbs,
    /// What an agent's Design tools asked of the open designs: their binds and the reviews under way.
    pub(crate) agent: agent::State,
    /// Whether the connection was up when the open designs were last told.
    pub(crate) link_seen: bool,
    /// The designs the grid drew last, as pictures of them are wanted.
    pub(crate) wanted: Vec<thumbs::Key>,
    pub(super) now_ms: i64,
    _subs: Vec<Subscription>,
}

impl Design {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search designs"));
        let name = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe(&search, |this, input, ev: &InputEvent, cx| {
                match ev {
                    InputEvent::Change => {
                        this.filters.query = input.read(cx).value().to_string();
                        this.rebuild();
                    }
                    InputEvent::Focus => this.searching = true,
                    InputEvent::Blur => this.searching = false,
                    _ => return,
                }
                cx.notify();
            }),
            cx.subscribe(&name, |this, input, ev: &InputEvent, cx| {
                match ev {
                    InputEvent::Change => {
                        let text = input.read(cx).value().to_string();
                        this.name_problem = this.problem_with(&text);
                    }
                    InputEvent::PressEnter { .. } => return this.submit_dialog(cx),
                    _ => return,
                }
                cx.notify();
            }),
        ];
        Self {
            designs: Vec::new(),
            folders: Vec::new(),
            revision: 0,
            names: HashMap::new(),
            filters: Filters::default(),
            view: View::build(&[], &[], &Filters::default(), |_| None),
            picks: Picks::default(),
            load: Load::Idle,
            stale: false,
            offered: false,
            online: false,
            counts: HashMap::new(),
            search,
            searching: false,
            name,
            name_problem: None,
            menu: None,
            dialog: None,
            folders_open: true,
            scroll: UniformListScrollHandle::new(),
            width: 0.,
            notice: None,
            opening: None,
            editors: HashMap::new(),
            editor_subs: HashMap::new(),
            thumbs: thumbs::Thumbs::default(),
            agent: agent::State::default(),
            link_seen: false,
            wanted: Vec::new(),
            now_ms: 0,
            _subs: subs,
        }
    }

    /// Takes the catalog's state, and its projection when that is new; false when nothing it shows changed.
    pub(crate) fn sync(&mut self, catalog: &agents::design::Catalog, names: &HashMap<String, String>) -> bool {
        let state = (catalog.load().clone(), catalog.stale(), catalog.offered(), catalog.online());
        let mut changed = state != (self.load.clone(), self.stale, self.offered, self.online);
        (self.load, self.stale, self.offered, self.online) = state;
        if self.revision != catalog.revision() {
            self.designs = catalog.designs().to_vec();
            self.folders = catalog.folders().to_vec();
            self.revision = catalog.revision();
            self.counts = library::project_counts(&self.designs);
            changed = true;
        }
        if &self.names != names {
            self.names.clone_from(names);
            changed = true;
        }
        if changed {
            self.rebuild();
            self.settle_after_feed();
        }
        changed
    }

    fn rebuild(&mut self) {
        let names = &self.names;
        self.view = View::build(&self.designs, &self.folders, &self.filters, |id| names.get(id).cloned());
        let visible = self.view.visible_ids();
        self.picks.keep(&visible);
        self.menu = self.menu.take().filter(|m| m.hangs(&visible, &self.picks, &self.folders));
    }

    /// Forgets what the new catalog no longer holds: a folder in scope, a dialog on a folder that went.
    fn settle_after_feed(&mut self) {
        if let Scope::Folder(id) = &self.filters.scope
            && !self.folders.iter().any(|f| &f.id == id)
        {
            self.filters.scope = Scope::All;
            self.rebuild();
        }
        let gone = |id: &str| !self.folders.iter().any(|f| f.id == id);
        if let Some(Dialog::Rename { id } | Dialog::Delete { id }) = &self.dialog
            && gone(id)
        {
            self.dialog = None;
        }
    }

    pub(crate) fn count_in(&self, projects: &[String]) -> usize {
        projects.iter().filter_map(|p| self.counts.get(p)).sum()
    }

    /// Whether the library shows exactly `projects`, and nothing narrower.
    pub(crate) fn scoped_to(&self, projects: &[String]) -> bool {
        !projects.is_empty()
            && self.filters.scope == Scope::All
            && self.filters.query.is_empty()
            && self.filters.projects.len() == projects.len()
            && projects.iter().all(|p| self.filters.projects.contains(p))
    }

    /// Whether the library shows less than everything: a project, a folder or a query.
    pub(crate) fn narrowed(&self) -> bool {
        !self.filters.projects.is_empty() || self.filters.scope != Scope::All || !self.filters.query.is_empty()
    }

    /// Shows the designs of `projects` only, or all of them, from the top.
    pub(crate) fn scope_to(&mut self, projects: Option<Vec<String>>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_all();
        self.filters.projects = projects.unwrap_or_default().into_iter().collect();
        self.filters.scope = Scope::All;
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.filters.query.clear();
        self.picks.clear();
        self.rebuild();
        cx.notify();
    }

    pub(crate) fn close_all(&mut self) {
        self.menu = None;
        self.dialog = None;
    }

    pub(crate) fn is_modal_open(&self) -> bool {
        self.dialog.is_some()
    }

    /// Esc: what is topmost goes first: a dialog or menu, then the selection, the query, the folder. False when only the page is left.
    pub(crate) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog.take().is_some() || self.menu.take().is_some() {
            cx.emit(DesignEvent::FocusRoot);
        } else if self.picks.active() {
            self.picks.clear();
        } else if !self.filters.query.is_empty() {
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            cx.emit(DesignEvent::FocusRoot);
        } else if self.filters.scope != Scope::All {
            self.filters.scope = Scope::All;
            self.rebuild();
        } else {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn set_sort(&mut self, sort: Sort) {
        self.filters.sort = sort;
        self.rebuild();
    }

    /// Picks the folder tile `scope`, or leaves it when it is the one in force.
    pub(super) fn pick_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.filters.scope = if self.filters.scope == scope { Scope::All } else { scope };
        self.rebuild();
        cx.notify();
    }

    pub(super) fn toggle_project(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.filters.projects.remove(id) {
            self.filters.projects.insert(id.to_string());
        }
        self.rebuild();
        cx.notify();
    }

    pub(super) fn clear_projects(&mut self, cx: &mut Context<Self>) {
        self.filters.projects.clear();
        self.rebuild();
        cx.notify();
    }

    pub(super) fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            s.focus(window, cx);
        });
    }

    pub(super) fn open_filter(&mut self, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(Menu::Filter) { None } else { Some(Menu::Filter) };
        cx.notify();
    }

    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.search.update(cx, |s, cx| s.focus(window, cx));
    }

    pub(super) fn folder_name(&self, id: &str) -> Option<&str> {
        self.folders.iter().find(|f| f.id == id).map(|f| f.name.as_str())
    }

    /// What is wrong with calling a folder `text`, as pocketd would say.
    pub(super) fn problem_with(&self, text: &str) -> Option<&'static str> {
        let renaming = match &self.dialog {
            Some(Dialog::Rename { id }) => Some(id.as_str()),
            _ => None,
        };
        library::name_problem(text, &self.folders, renaming)
    }

    pub(super) fn open_dialog(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        let text = match &dialog {
            Dialog::Rename { id } => self.folder_name(id).unwrap_or_default().to_string(),
            _ => String::new(),
        };
        self.menu = None;
        self.dialog = Some(dialog);
        self.name_problem = None;
        self.name.update(cx, |n, cx| {
            n.set_value(text, window, cx);
            n.focus(window, cx);
        });
        cx.notify();
    }

    /// Takes the dialog's name field as the answer, if it holds a name pocketd would take.
    pub(super) fn submit_dialog(&mut self, cx: &mut Context<Self>) {
        let text = self.name.read(cx).value().trim().to_string();
        let problem = self.problem_with(&text);
        match self.dialog.clone() {
            Some(Dialog::New { .. } | Dialog::Rename { .. }) if problem.is_some() => {
                self.name_problem = problem;
                return cx.notify();
            }
            Some(Dialog::New { designs }) => cx.emit(DesignEvent::CreateFolder { name: text, designs }),
            Some(Dialog::Rename { id }) => cx.emit(DesignEvent::RenameFolder { id, name: text }),
            Some(Dialog::Delete { id }) => cx.emit(DesignEvent::DeleteFolder(id)),
            None => return,
        }
        self.dialog = None;
        cx.emit(DesignEvent::FocusRoot);
        cx.notify();
    }

    pub(crate) fn said(&mut self, notice: impl Into<String>, cx: &mut Context<Self>) {
        self.notice = Some(notice.into());
        cx.notify();
    }

    /// A move or deletion came back: the selection is spent.
    pub(crate) fn moved(&mut self, cx: &mut Context<Self>) {
        self.picks.clear();
        cx.notify();
    }

    /// The members of `id`, hidden or not.
    pub(super) fn members_of(&self, id: &str) -> usize {
        library::delete_facts(&self.designs, id)
    }

    /// The tab slot of the open design `id`.
    pub(crate) fn editor_of(&self, id: &str) -> Option<pane::Slot> {
        self.slot_of(id).filter(|s| self.editors.contains_key(s))
    }

    /// Where design `id` lives, host and id, whether open or not.
    pub(crate) fn slot_of(&self, id: &str) -> Option<pane::Slot> {
        self.editors.keys().find(|(_, d)| d == id).cloned().or_else(|| self.record(id).map(|r| (pane::host_of(r), r.id.clone())))
    }

    pub(super) fn record(&self, id: &str) -> Option<&Record> {
        self.designs.iter().find(|d| d.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::Menu;
    use super::library::Picks;
    use agents::design::Folder;

    #[test]
    fn a_menu_goes_when_its_card_its_picks_or_its_folder_goes() {
        let folders = [Folder { id: "f".into(), name: "Summer".into(), created_at: 0 }];
        let (none, mut picks) = (Picks::default(), Picks::default());
        picks.toggle("a");
        assert!(Menu::Move("a".into()).hangs(&["a"], &none, &folders));
        assert!(!Menu::Move("a".into()).hangs(&["b"], &picks, &folders));
        assert!(Menu::MovePicked.hangs(&["a"], &picks, &folders));
        assert!(!Menu::MovePicked.hangs(&["a"], &none, &folders));
        assert!(Menu::Folder("f".into()).hangs(&[], &none, &folders));
        assert!(!Menu::Folder("f".into()).hangs(&["f"], &picks, &[]));
    }

    #[test]
    fn the_filter_and_sort_menus_stay_whatever_the_library_shows() {
        for menu in [Menu::Filter, Menu::Sort] {
            assert!(menu.hangs(&[], &Picks::default(), &[]));
        }
    }
}
