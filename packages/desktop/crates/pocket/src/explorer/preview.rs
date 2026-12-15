mod code;
mod markdown;
mod video;

use crate::desktop::Desktop;
use crate::desktop::chrome::empty;
use crate::explorer::mermaid::Diagrams;
use crate::fs::fs_for;
use crate::git_ui::diff::detail::is_preview;
use crate::syntax::language_for;
use crate::util::basename;
use code::{Mark, code_pane, gutter};
use git::Line;
use gpui_kit::component::input::{EditorState, InputEvent, Position, TabSize};
use gpui_kit::component::text::TextViewState;
use gpui_kit::*;
use markdown::markdown_pane;
use std::collections::HashMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use store::prefs::files::{Autosave, Files};
use theme::*;
use ui::Segment;
use video::Videos;
use workspace::tree::PaneId;
use workspace::{Doc, Tab};

const MAX_BYTES: u64 = 50 * 1024 * 1024;
/// Each keystroke copies the whole text out of the editor to keep the draft, ~0.8ms a megabyte, so past this a file only previews.
const MAX_EDIT_BYTES: usize = 4 * 1024 * 1024;

/// A file's size and last change. Git refreshes load every shown file, so one whose stamp holds isn't read again.
pub type Stamp = (u64, SystemTime);

#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    /// Shared, so handing a large file to the editors copies nothing on the UI thread.
    Text(SharedString),
    /// An image on a host carries its bytes, since `img` can't open its path; one here loads from its path.
    Image(Option<Arc<Image>>),
    /// Played by a web page streaming from its path, so it has no size limit.
    Video,
    Binary(u64),
    TooLarge(u64),
    Unreadable,
}

/// Text unless the first 8 KB hold a NUL byte or the bytes aren't UTF-8.
fn decode(bytes: Vec<u8>) -> Preview {
    let len = bytes.len() as u64;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return Preview::Binary(len);
    }
    String::from_utf8(bytes).map_or(Preview::Binary(len), |text| Preview::Text(text.into()))
}

/// What the name and size of a `len`-byte file at `path` decide it shows as; `None` when its bytes must be read.
/// A host sends at most `MAX_READ` bytes in one reply, and its videos have no path a page here can open.
fn classify(path: &str, len: u64, remote: bool) -> Option<Preview> {
    if is_video(path) && !remote {
        return Some(Preview::Video);
    }
    if len > if remote { MAX_BYTES.min(git::MAX_READ as u64) } else { MAX_BYTES } {
        return Some(Preview::TooLarge(len));
    }
    image_format(path).map(|_| Preview::Image(None))
}

/// Off: an HTML file shows its source, as a page drawn in the preview slows the whole window.
const PAGES: bool = false;

/// HTML on this machine; a page opens its file by path.
fn draws_as_page(path: &str) -> bool {
    hosts::split(path).0.is_none() && language_for(path) == "html"
}

fn is_video(path: &str) -> bool {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "mp4" | "m4v" | "mov" | "webm")
}

pub(crate) fn image_format(path: &str) -> Option<ImageFormat> {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    Some(match ext.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "bmp" => ImageFormat::Bmp,
        "ico" => ImageFormat::Ico,
        "svg" => ImageFormat::Svg,
        _ => return None,
    })
}

/// What Explore can show for the file at `path`.
pub fn preview(path: &str) -> Preview {
    let remote = hosts::split(path).0.is_some();
    let mut shown = None;
    match fs_for(path).read(Path::new(path), |len| {
        shown = classify(path, len, remote);
        shown.is_none() || remote && shown == Some(Preview::Image(None))
    }) {
        Ok(Some(bytes)) => match image_format(path).filter(|_| shown.is_some()) {
            Some(format) => Preview::Image(Some(Arc::new(Image::from_bytes(format, bytes)))),
            None => decode(bytes),
        },
        Ok(None) => shown.unwrap_or(Preview::Unreadable),
        Err(_) => Preview::Unreadable,
    }
}

/// What a file shows as, `None` while it still has the stamp `known`, and its diff against HEAD when git reports it changed.
pub fn load(path: &str, changed: bool, known: Option<Stamp>) -> (String, Option<Preview>, Option<Stamp>, Vec<Line>) {
    let stamp = fs_for(path).stamp(Path::new(path));
    let preview = (stamp.is_none() || stamp != known).then(|| preview(path));
    let dir = Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // Git reads at most `MAX_READ` of the file, so a larger one would diff as if emptied.
    let fits = stamp.is_none_or(|(len, _)| len <= git::MAX_READ as u64);
    let diff = if changed && fits { git::file_diff(&hosts::runner_for(&dir), &dir, path) } else { Vec::new() };
    (path.to_string(), preview, stamp, diff)
}

/// `path` relative to `root`, or whole when it lies outside.
pub fn relative(path: &str, root: &str) -> String {
    path.strip_prefix(root).map(|r| r.trim_start_matches('/').to_string()).unwrap_or_else(|| path.to_string())
}

pub fn size(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1024 * 1024 => format!("{:.1} KB", b as f32 / 1024.),
        b => format!("{:.1} MB", b as f32 / (1024. * 1024.)),
    }
}

fn frame() -> Div {
    div().flex_1().min_h_0().border_t(px(0.5)).border_color(SEPARATOR)
}

/// Soft wrap, line numbers and tab width, as the Files settings ask of the code editor.
type Look = (bool, bool, usize);

fn look(files: &Files) -> Look {
    (files.soft_wrap, files.line_numbers, files.tab_width as usize)
}

/// The editors a file previews in.
pub struct Views {
    pub(crate) code: Entity<EditorState>,
    pub(crate) md: Entity<TextViewState>,
    pub(crate) diagrams: Entity<Diagrams>,
    look: Look,
    _edits: Subscription,
    _blur: Subscription,
}

impl Views {
    fn new(pane: PaneId, look @ (wrap, numbers, tab): Look, window: &mut Window, cx: &mut Context<Previews>) -> Self {
        let code = cx
            .new(|cx| EditorState::new(window, cx).line_number(numbers).searchable(true).soft_wrap(wrap).tab_size(TabSize { tab_size: tab, hard_tabs: false }));
        let md = cx.new(|cx| TextViewState::markdown("", cx).shared_code_block_highlighter(markdown::code_highlighter()));
        let diagrams = cx.new(|_| Diagrams::new(&md));
        md.update(cx, |md, cx| md.set_markdown_extensions(Arc::new(markdown::extensions(&diagrams)), cx));
        let _edits = cx.subscribe(&code, move |this, code, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                let text = code.read(cx).value();
                this.edited(pane, text, cx);
            }
        });
        let focus = code.focus_handle(cx);
        let _blur = cx.on_blur(&focus, window, move |_, _, cx| cx.emit(PreviewEvent::Blurred(pane)));
        Self { code, md, diagrams, look, _edits, _blur }
    }
}

#[derive(Debug, PartialEq)]
pub enum Body {
    Markdown,
    Code,
    Image(Option<Arc<Image>>),
    Video,
    /// An HTML file drawn by a web page.
    Page,
    Note(String),
    Blank,
}

/// What the code and markdown views load after the shown file changed.
pub struct CodeSync {
    pub text: SharedString,
    pub language: &'static str,
    /// The views already hold this file, so its scroll position stays.
    pub same: bool,
    pub reload: bool,
}

/// The file one pane shows and what its editors hold.
pub struct FilePane<V = Views> {
    pub(crate) file: Option<String>,
    pub(crate) preview: Option<Preview>,
    pub(crate) stamp: Option<Stamp>,
    pub(crate) diff: Vec<git::Line>,
    pub(crate) stale: bool,
    pub(crate) code_file: Option<String>,
    pub(crate) code_text: SharedString,
    /// What git changed in the text the editor holds.
    pub(crate) marks: Rc<[(usize, Mark)]>,
    /// Markdown or HTML shown as its source.
    pub(crate) md_source: bool,
    /// Built on the pane's first render, since editors need the window.
    pub(crate) views: Option<V>,
}

impl<V> Default for FilePane<V> {
    fn default() -> Self {
        Self {
            file: None,
            preview: None,
            stamp: None,
            diff: Vec::new(),
            stale: false,
            code_file: None,
            code_text: SharedString::default(),
            marks: Rc::default(),
            md_source: false,
            views: None,
        }
    }
}

impl<V> FilePane<V> {
    /// Shows `path`, clearing what another file left behind until it loads.
    pub fn open(&mut self, path: String, source: bool) {
        if self.file.as_ref() != Some(&path) {
            self.file = Some(path);
            self.preview = None;
            self.stamp = None;
            self.diff.clear();
            self.stale = true;
            self.md_source = source;
        }
    }

    /// Shows `file` unless another file was opened while it loaded, keeping the text when it wasn't read again; returns whether anything changed.
    pub fn apply(&mut self, (path, preview, stamp, lines): (String, Option<Preview>, Option<Stamp>, Vec<Line>)) -> bool {
        if self.file.as_ref() != Some(&path) {
            return false;
        }
        let fresh = lines != self.diff || preview.as_ref().is_some_and(|p| self.preview.as_ref() != Some(p));
        self.stale |= fresh;
        if let Some(preview) = preview {
            (self.preview, self.stamp) = (Some(preview), stamp);
        }
        self.diff = lines;
        fresh
    }

    pub fn text(&self) -> Option<&SharedString> {
        match &self.preview {
            Some(Preview::Text(t)) => Some(t),
            _ => None,
        }
    }

    /// Whether the file is markdown text, which renders unless its source is asked for.
    pub fn markdown(&self) -> bool {
        self.text().is_some() && language_for(self.file.as_deref().unwrap_or_default()) == "markdown"
    }

    /// Whether the file is HTML a web page draws, unless its source is asked for.
    pub fn html(&self) -> bool {
        PAGES && cfg!(not(target_os = "linux")) && self.text().is_some() && draws_as_page(self.file.as_deref().unwrap_or_default())
    }

    /// Judged on the file as read, so typing past the limit doesn't lock the editor mid-edit.
    pub fn editable(&self) -> bool {
        self.text().is_none_or(|t| t.len() <= MAX_EDIT_BYTES)
    }
}

/// The file each pane shows, and the unsaved edits all panes share. The editors are `V` so the rules over the plain state test without GPUI.
pub struct PreviewState<V = Views> {
    pub(crate) panes: HashMap<PaneId, FilePane<V>>,
    /// Saves every draft once typing pauses; a new edit replaces, and so restarts, it.
    autosave: Option<Task<()>>,
    /// Unsaved text by file path. Panes showing one file share its draft, so edits live here, not in an editor.
    pub(crate) drafts: HashMap<String, SharedString>,
    /// A file's line and column to put the cursor on once its text is in the editor.
    goto: Option<(String, u32, u32)>,
}

impl<V> Default for PreviewState<V> {
    fn default() -> Self {
        Self { panes: HashMap::new(), autosave: None, drafts: HashMap::new(), goto: None }
    }
}

impl<V> PreviewState<V> {
    pub fn pane(&self, pane: PaneId) -> Option<&FilePane<V>> {
        self.panes.get(&pane)
    }

    pub fn file(&self, pane: PaneId) -> Option<&str> {
        self.pane(pane)?.file.as_deref()
    }

    pub fn open(&mut self, pane: PaneId, path: String, source: bool) {
        if self.goto.as_ref().is_some_and(|(p, ..)| *p != path) {
            self.goto = None;
        }
        self.panes.entry(pane).or_default().open(path, source);
    }

    pub fn panes_showing(&self, paths: &[PathBuf]) -> Vec<PaneId> {
        self.panes.iter().filter(|(_, f)| f.file.as_ref().is_some_and(|p| paths.iter().any(|q| q.as_os_str() == p.as_str()))).map(|(pane, _)| *pane).collect()
    }

    /// Puts the cursor on `line` and `column` of `path` where it shows, as source, since a rendered markdown has no cursor.
    pub fn go_to(&mut self, path: String, line: u32, column: u32) {
        for f in self.panes.values_mut().filter(|f| f.file.as_ref() == Some(&path)) {
            f.md_source = true;
        }
        self.goto = Some((path, line, column));
    }

    /// The line and column to go to in `pane`, once the file's text is what its editor holds.
    pub fn take_goto(&mut self, pane: PaneId) -> Option<(u32, u32)> {
        let f = self.pane(pane)?;
        let (path, ..) = self.goto.as_ref()?;
        if f.file.as_ref() != Some(path) || f.code_file.as_ref() != Some(path) {
            return None;
        }
        self.goto.take().map(|(_, line, column)| (line, column))
    }

    pub fn apply(&mut self, pane: PaneId, file: (String, Option<Preview>, Option<Stamp>, Vec<Line>)) -> bool {
        self.panes.get_mut(&pane).is_some_and(|f| f.apply(file))
    }

    pub fn body(&self, pane: PaneId) -> Body {
        let Some(f) = self.pane(pane) else { return Body::Blank };
        match &f.preview {
            Some(Preview::Text(_)) if f.markdown() && !f.md_source => Body::Markdown,
            Some(Preview::Text(_)) if f.html() && !f.md_source => Body::Page,
            Some(Preview::Text(_)) => Body::Code,
            _ if f.file.as_deref().is_some_and(|p| self.dirty(p)) => Body::Code,
            Some(Preview::Image(bytes)) => Body::Image(bytes.clone()),
            Some(Preview::Video) => Body::Video,
            Some(Preview::Binary(n)) => Body::Note(format!("Binary file · {}", size(*n as usize))),
            Some(Preview::TooLarge(n)) => Body::Note(format!("Too large to preview · {}", size(*n as usize))),
            Some(Preview::Unreadable) => Body::Note("This file can't be shown.".into()),
            None => Body::Blank,
        }
    }

    /// What `pane`'s views must load since its file last changed, once per change.
    pub fn take_sync(&mut self, pane: PaneId) -> Option<CodeSync> {
        let f = self.panes.get_mut(&pane)?;
        if !std::mem::take(&mut f.stale) {
            return None;
        }
        let draft = f.file.as_ref().and_then(|p| self.drafts.get(p)).cloned();
        let text = draft.unwrap_or_else(|| f.text().cloned().unwrap_or_default());
        let same = f.code_file == f.file;
        let reload = !same || text != f.code_text;
        let language = language_for(f.file.as_deref().unwrap_or_default());
        f.code_file = f.file.clone();
        f.code_text = text.clone();
        f.marks = gutter(&f.diff).into();
        Some(CodeSync { text, language, same, reload })
    }

    /// Keeps `pane`'s editor text as the draft of the file it holds, dropping the draft once the text matches the file on disk, and reloads other panes holding that file. Returns the file when that flipped whether it's dirty.
    pub fn edit(&mut self, pane: PaneId, text: SharedString) -> Option<String> {
        let f = self.panes.get_mut(&pane)?;
        let file = f.code_file.clone()?;
        let clean = f.file == f.code_file && f.text() == Some(&text);
        let was_dirty = if clean { self.drafts.remove(&file).is_some() } else { self.drafts.insert(file.clone(), text.clone()).is_some() };
        f.code_text = text;
        for (_, other) in self.panes.iter_mut().filter(|(p, o)| **p != pane && o.code_file.as_ref() == Some(&file)) {
            other.stale = true;
        }
        (was_dirty == clean).then_some(file)
    }

    pub fn dirty(&self, path: &str) -> bool {
        self.drafts.contains_key(path)
    }

    pub fn draft_paths(&self) -> Vec<String> {
        self.drafts.keys().cloned().collect()
    }

    /// The file `pane`'s editor holds, when it has edits not yet saved.
    pub fn unsaved(&self, pane: PaneId) -> Option<String> {
        self.pane(pane)?.code_file.clone().filter(|f| self.dirty(f))
    }

    /// Takes `text` as what `path` now holds on disk; its draft goes unless edited since.
    pub fn saved(&mut self, path: &str, text: &SharedString) {
        if self.drafts.get(path) == Some(text) {
            self.drafts.remove(path);
        }
        for f in self.panes.values_mut().filter(|f| f.file.as_deref() == Some(path)) {
            f.preview = Some(Preview::Text(text.clone()));
        }
    }

    /// Drops `path`'s draft, so the editors show the file on disk again.
    pub fn discard(&mut self, path: &str) {
        self.drafts.remove(path);
        for f in self.panes.values_mut() {
            f.stale = true;
        }
    }

    /// Follows a rename: panes showing files at or under `from`, and their drafts, now hold them at `to`. The editors reload, so a new extension highlights.
    pub fn move_files(&mut self, from: &str, to: &str) {
        for f in self.panes.values_mut() {
            if let Some(moved) = f.file.as_deref().and_then(|p| workspace::moved(p, from, to)) {
                (f.file, f.stale) = (Some(moved), true);
            }
        }
        self.drafts = self.drafts.drain().map(|(p, text)| (workspace::moved(&p, from, to).unwrap_or(p), text)).collect();
    }

    /// Forgets the files of panes that closed; their unsaved edits stay.
    pub fn retain_panes(&mut self, panes: &[PaneId]) {
        self.panes.retain(|p, _| panes.contains(p) || is_preview(*p));
    }
}

pub(crate) enum PreviewEvent {
    Edited { flipped: Option<String>, unsaved: bool },
    Blurred(PaneId),
    Offer { pane: PaneId, at: Point<Pixels> },
}

pub(crate) struct Previews {
    pub(crate) state: PreviewState,
    look: Look,
    code_size: u32,
    views: HashMap<PaneId, Entity<FileView>>,
    videos: Videos,
}

impl EventEmitter<PreviewEvent> for Previews {}

impl Deref for Previews {
    type Target = PreviewState;

    fn deref(&self) -> &PreviewState {
        &self.state
    }
}

impl Previews {
    pub(crate) fn new() -> Self {
        Self { state: PreviewState::default(), look: look(&Files::default()), code_size: 0, views: HashMap::new(), videos: Videos::default() }
    }

    /// Parks the pages under a cover, `picture`-ing each as the cover begins. Returns the pictures to free.
    fn show_videos(&mut self, shown: &[(PaneId, String)], covered: bool, mut picture: impl FnMut(PaneId, &crate::browser::Surface)) -> Vec<Arc<RenderImage>> {
        // A pane flipped to source drops its page, which would otherwise stay drawn over the editor.
        let shown: Vec<_> = shown.iter().filter(|(pane, _)| matches!(self.body(*pane), Body::Video | Body::Page)).cloned().collect();
        let began = covered && !self.videos.parked;
        let freed = self.videos.show(&shown, covered);
        if covered {
            for (pane, page) in self.videos.paned() {
                // Before it parks: a parked page has nothing on screen to picture.
                if began {
                    picture(pane, page);
                }
                page.park();
            }
        }
        freed
    }

    pub(crate) fn style(&mut self, files: &Files, code_size: u32) {
        (self.look, self.code_size) = (look(files), code_size);
    }

    pub(crate) fn view(&mut self, pane: PaneId, cx: &mut Context<Self>) -> Entity<FileView> {
        let model = cx.weak_entity();
        self.views.entry(pane).or_insert_with(|| cx.new(|_| FileView { pane, model })).clone()
    }

    pub(crate) fn retain_panes(&mut self, panes: &[PaneId]) {
        self.state.retain_panes(panes);
        self.views.retain(|p, _| panes.contains(p) || is_preview(*p));
    }

    pub(crate) fn set_autosave(&mut self, task: Task<()>) {
        self.state.autosave = Some(task);
    }

    fn edited(&mut self, pane: PaneId, text: SharedString, cx: &mut Context<Self>) {
        let flipped = self.state.edit(pane, text);
        cx.emit(PreviewEvent::Edited { flipped, unsaved: self.state.unsaved(pane).is_some() });
    }

    fn set_md_source(&mut self, pane: PaneId, source: bool, cx: &mut Context<Self>) {
        let Some(f) = self.state.panes.get_mut(&pane) else { return };
        f.md_source = source;
        if let Some(views) = &f.views {
            views.md.update(cx, |md, cx| md.set_text(&f.code_text, cx));
        }
        cx.notify();
    }

    fn sync(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let look @ (wrap, numbers, tab) = self.look;
        if self.state.panes.get(&pane).is_some_and(|f| f.views.is_none()) {
            let views = Views::new(pane, look, window, cx);
            self.state.panes.entry(pane).or_default().views = Some(views);
        }
        if let Some(FilePane { views: Some(views), .. }) = self.state.panes.get_mut(&pane)
            && views.look != look
        {
            views.look = look;
            views.code.update(cx, |s, cx| {
                s.set_soft_wrap(wrap, window, cx);
                s.set_line_number(numbers, window, cx);
                s.set_tab_size(TabSize { tab_size: tab, hard_tabs: false }, cx);
            });
        }
        let Some(CodeSync { text, language, same, reload }) = self.state.take_sync(pane) else { return self.go_to_line(pane, window, cx) };
        let Some(FilePane { views: Some(views), code_text, .. }) = self.state.pane(pane) else { return };
        views.code.update(cx, |s, cx| {
            if !same {
                s.set_highlighter(language, cx);
            }
            if reload {
                let scroll = s.scroll_offset();
                s.set_value(text, window, cx);
                if same {
                    s.set_scroll_offset(scroll, cx);
                }
            }
        });
        if reload {
            views.md.update(cx, |md, cx| {
                md.set_text(if language == "markdown" { code_text.as_str() } else { "" }, cx);
                if !same {
                    md.list_state().scroll_to(ListOffset::default());
                }
            });
        }
        // The cursor scrolls into view only once the editor has laid out its new text, a frame from now.
        if self.state.goto.is_some() {
            window.request_animation_frame();
        }
    }

    fn go_to_line(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some((line, column)) = self.state.take_goto(pane) else { return };
        let Some(FilePane { views: Some(views), .. }) = self.state.pane(pane) else { return };
        views.code.update(cx, |s, cx| s.set_cursor_position(Position::new(line, column), window, cx));
    }
}

pub(crate) struct FileView {
    pane: PaneId,
    model: WeakEntity<Previews>,
}

impl FileView {
    fn offer(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let pane = self.pane;
        if let Some(model) = self.model.upgrade() {
            model.update(cx, |_, cx| cx.emit(PreviewEvent::Offer { pane, at }));
        }
    }

    fn offers_chat(body: Div, cx: &Context<Self>) -> Div {
        body.capture_any_mouse_up(cx.listener(|_, ev: &MouseUpEvent, window, cx| {
            if ev.button != MouseButton::Left {
                return;
            }
            let at = ev.position;
            // The view settles its selection in its own mouse-up, which runs after this capture.
            cx.defer_in(window, move |this, _, cx| this.offer(at, cx));
        }))
    }

    /// The pane's web page, playing its video or drawing its HTML, parked under menus and sheets.
    fn page(model: &Entity<Previews>, pane: PaneId, path: &str, failed: &str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (wants, parked, shot) = model.update(cx, |m, _| (m.videos.wants(pane, path), m.videos.parked, m.videos.shot(pane).cloned()));
        if wants {
            let (weak, path, parent) = (model.downgrade(), path.to_string(), web::Parent::of(&*window));
            // Opening a page runs the platform's message loop, which polls the app's queued tasks, so it must not happen while render holds the app.
            cx.spawn(async move |this, cx| {
                if !weak.read_with(cx, |m, _| m.videos.opening(pane, &path)).unwrap_or(false) {
                    return;
                }
                // A page the app draws needs a redraw for each new frame.
                let (painted, mut frames) = futures::channel::mpsc::unbounded::<()>();
                let sink = move |ev| {
                    if matches!(ev, web::Event::Painted) {
                        let _ = painted.unbounded_send(());
                    }
                };
                let page = match parent {
                    Some(parent) => web::Page::new(&web::file_url(&path), &parent, None, false, sink)
                        .map(|p| Rc::new(crate::browser::Surface::new(p)))
                        .map_err(|e| e.to_string()),
                    None => Err("the window has no handle".into()),
                };
                if web::OFFSCREEN {
                    let this = this.clone();
                    cx.spawn(async move |cx| {
                        while futures::StreamExt::next(&mut frames).await.is_some() {
                            while frames.try_recv().is_ok() {}
                            if this.update(cx, |_, cx| cx.notify()).is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                }
                _ = weak.update(cx, |m, cx| {
                    m.videos.opened(pane, &path, page);
                    cx.notify();
                });
            })
            .detach();
        }
        let page = match model.read(cx).videos.page(pane, path) {
            None => return frame().bg(crate::panels::pane_fill()).into_any_element(),
            Some(Err(e)) => return empty(format!("{failed}: {e}")).into_any_element(),
            Some(Ok(page)) => Rc::downgrade(page),
        };
        if web::OFFSCREEN {
            let place = crate::browser::surface::canvas(page, None, |_, _, _| {});
            return frame().relative().bg(crate::panels::pane_fill()).child(place).into_any_element();
        }
        let place = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let bounds = window.unzoomed(bounds);
                let rect =
                    web::Rect { x: bounds.origin.x.into(), y: bounds.origin.y.into(), width: bounds.size.width.into(), height: bounds.size.height.into() };
                if let Some(page) = page.upgrade().filter(|_| !parked) {
                    page.place(rect);
                }
            },
        )
        .absolute()
        .size_full();
        frame().relative().bg(crate::panels::pane_fill()).child(place).children(shot.map(|shot| img(shot).absolute().inset_0().size_full())).into_any_element()
    }
}

impl Render for FileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = self.pane;
        let Some(model) = self.model.upgrade() else { return div() };
        model.update(cx, |m, cx| m.sync(pane, window, cx));
        let m = model.read(cx);
        let Some(path) = m.file(pane).map(str::to_string) else { return div() };
        let Some(file @ FilePane { views: Some(views), marks, .. }) = m.pane(pane) else { return div() };
        let (code, md, diagrams, marks) = (views.code.clone(), views.md.clone(), views.diagrams.clone(), marks.clone());
        let (renders, md_source, body, code_size, editable) = (file.markdown() || file.html(), file.md_source, m.body(pane), m.code_size, file.editable());
        let page = matches!(body, Body::Page);
        let switch = renders.then(|| {
            div().absolute().top(px(8.)).right(px(16.)).child(div().id("md-mode").child(ui::segmented(
                vec![
                    Segment { icon: None, value: false, label: "Preview".into(), badge: None },
                    Segment { icon: None, value: true, label: "Source".into(), badge: None },
                ],
                md_source,
                true,
                false,
                move |this: &mut Self, v, cx| {
                    if let Some(model) = this.model.upgrade() {
                        model.update(cx, |m, cx| m.set_md_source(pane, v, cx));
                    }
                    cx.notify();
                },
                cx,
            )))
        });
        let body = match body {
            Body::Markdown => Self::offers_chat(markdown_pane(&md, &diagrams, &path), cx).into_any_element(),
            Body::Code => Self::offers_chat(code_pane(&code, marks, code_size as f32, !editable), cx).into_any_element(),
            Body::Image(bytes) => frame()
                .p(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .bg(crate::panels::pane_fill())
                .child(
                    img(bytes.map_or_else(|| ImageSource::from(PathBuf::from(&path)), ImageSource::from))
                        .max_w_full()
                        .max_h_full()
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element(),
            Body::Video => Self::page(&model, pane, &path, "This video can't play", window, cx),
            Body::Page => Self::page(&model, pane, &path, "This page can't show", window, cx),
            Body::Note(note) => empty(note).into_any_element(),
            Body::Blank => div().flex_1().into_any_element(),
        };
        let root = div().relative().flex_1().min_h_0().flex().flex_col();
        match page {
            // A web page draws over GPUI, so its switch sits in a bar above it rather than over it.
            true => root.child(div().flex_none().h(px(44.)).relative().bg(crate::panels::pane_fill()).children(switch)).child(body),
            false => root.child(body).children(switch),
        }
    }
}

impl Desktop {
    pub(crate) fn on_preview_event(&mut self, _: Entity<Previews>, ev: &PreviewEvent, cx: &mut Context<Self>) {
        match ev {
            PreviewEvent::Edited { flipped, unsaved } => {
                if let Some(file) = flipped {
                    self.pin_doc(&Doc::File(file.clone()), cx);
                    cx.notify();
                }
                if self.store.files.autosave == Autosave::AfterDelay && *unsaved {
                    let task = cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        this.update(cx, |d, cx| {
                            for file in d.preview.read(cx).draft_paths() {
                                d.save_file(file, false, cx);
                            }
                        })
                        .ok();
                    });
                    self.preview.update(cx, |p, _| p.set_autosave(task));
                }
                if self.chat.update(cx, |c, _| c.drop_pill()) {
                    cx.notify();
                }
            }
            PreviewEvent::Blurred(pane) => {
                if let (Autosave::OnBlur, Some(file)) = (self.store.files.autosave, self.preview.read(cx).unsaved(*pane)) {
                    self.save_file(file, false, cx);
                }
            }
            PreviewEvent::Offer { pane, at } => self.offer_chat(*pane, *at, cx),
        }
    }

    pub fn save(&mut self, _: &crate::actions::Save, _: &mut Window, cx: &mut Context<Self>) {
        let Some(Doc::File(path)) = self.active_doc(cx) else { return };
        self.pin_doc(&Doc::File(path.clone()), cx);
        self.save_file(path, false, cx);
        cx.notify();
    }

    /// Writes `path`'s draft off the UI thread, then closes its tab if `close`. A failed write keeps both.
    pub(crate) fn save_file(&mut self, path: String, close: bool, cx: &mut Context<Self>) {
        let Some(text) = self.preview.read(cx).drafts.get(&path).cloned() else {
            if close {
                self.close_doc(&Doc::File(path), cx);
            }
            return;
        };
        let (dest, bytes) = (path.clone(), text.clone());
        let task = cx.background_executor().spawn(async move { fs_for(&dest).write(Path::new(&dest), bytes.as_bytes()) });
        cx.spawn(async move |this, cx| {
            let res = task.await;
            this.update(cx, |d, cx| {
                match res {
                    Ok(()) => {
                        d.preview.update(cx, |p, _| p.state.saved(&path, &text));
                        if close {
                            d.close_doc(&Doc::File(path), cx);
                        }
                        d.refresh_git(cx);
                    }
                    Err(e) => d.fail(format!("Couldn't save {}: {e}", basename(&path)), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn load_file(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let Some(path) = self.preview.read(cx).file(pane).map(str::to_string) else { return };
        let changed = self.file_status(&path, cx).is_some();
        let task = cx.background_executor().spawn(async move { load(&path, changed, None) });
        cx.spawn(async move |this, cx| {
            let file = task.await;
            this.update(cx, |d, cx| {
                if d.preview.update(cx, |p, _| p.state.apply(pane, file)) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Parks video pages under overlays, and drops those no longer shown.
    pub(crate) fn sync_videos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let covered = self.covers_pages(cx);
        let shown: Vec<(PaneId, String)> = match self.session_tree(cx).and_then(|t| self.workspaces.read(cx).get(&t)) {
            Some(w) if !self.preview.read(cx).videos.is_empty() => w
                .shown()
                .into_iter()
                .filter_map(|(pane, tab)| match tab {
                    Tab::Doc(Doc::File(path)) => Some((pane, path.clone())),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut asked = Vec::new();
        let freed = self.preview.update(cx, |p, _| {
            p.show_videos(&shown, covered, |pane, page| {
                let (tx, rx) = futures::channel::oneshot::channel();
                page.snapshot(move |tiff| _ = tx.send(tiff));
                asked.push((pane, rx));
            })
        });
        for old in freed {
            window.drop_image(old).ok();
        }
        for (pane, rx) in asked {
            cx.spawn_in(window, async move |this, cx| {
                let Ok(Some(tiff)) = rx.await else { return };
                let Some(image) = cx.background_spawn(async move { crate::browser::shot(&tiff) }).await else { return };
                _ = this.update_in(cx, |d, window, cx| {
                    if let Some(old) = d.preview.update(cx, |p, _| p.videos.pictured(pane, image)) {
                        window.drop_image(old).ok();
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub fn file_view(&mut self, pane: PaneId, cx: &mut Context<Self>) -> Div {
        let (files, code_size) = (&self.store.files, self.store.appearance.code_size());
        let view = self.preview.update(cx, |p, cx| {
            p.style(files, code_size);
            p.view(pane, cx)
        });
        div().flex_1().min_h_0().flex().flex_col().child(view)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Body, FilePane, MAX_BYTES, MAX_EDIT_BYTES, Mark, PAGES, Preview, PreviewState, classify, decode, draws_as_page, load, preview, relative, size,
    };
    use crate::desktop::MAIN;
    use git::{Kind, Line};
    use workspace::tree::PaneId;

    #[test]
    fn names_sizes() {
        assert_eq!(size(612), "612 B");
        assert_eq!(size(2048), "2.0 KB");
    }

    #[test]
    fn paths_show_relative_to_the_root_unless_outside_it() {
        assert_eq!(relative("/r/src/a.rs", "/r"), "src/a.rs");
        assert_eq!(relative("/elsewhere/a.rs", "/r"), "/elsewhere/a.rs");
    }

    #[test]
    fn tells_text_from_binary() {
        assert_eq!(decode(b"fn main() {}\n".to_vec()), Preview::Text("fn main() {}\n".into()));
        assert_eq!(decode(b"PK\x03\x04\0\0".to_vec()), Preview::Binary(6));
        assert_eq!(decode(vec![0xff, 0xfe, b'a']), Preview::Binary(3));
    }

    #[test]
    fn text_past_4mb_previews_without_editing_and_typing_past_it_keeps_the_editor() {
        let pane =
            |read: usize, typed: usize| FilePane::<()> { preview: Some(text(&"a".repeat(read))), code_text: "a".repeat(typed).into(), ..Default::default() };
        assert!(pane(MAX_EDIT_BYTES, 0).editable());
        assert!(!pane(MAX_EDIT_BYTES + 1, 0).editable());
        assert!(pane(MAX_EDIT_BYTES, MAX_EDIT_BYTES + 1).editable());
    }

    #[test]
    fn files_up_to_50mb_preview_and_a_host_sends_at_most_what_one_reply_holds() {
        const MB: u64 = 1024 * 1024;
        assert_eq!(classify("a/notes.txt", 50 * MB, false), None);
        assert_eq!(classify("a/notes.txt", 50 * MB + 1, false), Some(Preview::TooLarge(50 * MB + 1)));
        assert_eq!(classify("a/logo.png", 50 * MB, false), Some(Preview::Image(None)));
        assert_eq!(classify("a/notes.txt", 16 * MB, true), None);
        assert_eq!(classify("a/notes.txt", 16 * MB + 1, true), Some(Preview::TooLarge(16 * MB + 1)));
    }

    #[test]
    fn a_video_here_plays_at_any_size_and_one_on_a_host_does_not() {
        assert_eq!(classify("a/clip.MP4", 4 << 30, false), Some(Preview::Video));
        assert_eq!(classify("a/clip.webm", 0, false), Some(Preview::Video));
        assert_eq!(classify("a/clip.mov", 1024, true), None);
        assert_eq!(classify("a/clip.mov", 4 << 30, true), Some(Preview::TooLarge(4 << 30)));
        assert_eq!(classify("a/clip.mkv", 1024, false), None);
    }

    #[test]
    fn previews_files_by_kind_and_size() {
        let dir = std::env::temp_dir().join(format!("pocket-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p.to_string_lossy().into_owned()
        };
        assert_eq!(preview(&file("a.rs", b"x\n")), Preview::Text("x\n".into()));
        assert_eq!(preview(&file("logo.PNG", b"\x89PNG\0")), Preview::Image(None));
        assert_eq!(preview(&file("big.txt", &vec![b'a'; 600 * 1024])), Preview::Text("a".repeat(600 * 1024).into()));
        let huge = file("huge.txt", b"");
        std::fs::File::options().write(true).open(&huge).unwrap().set_len(MAX_BYTES + 1).unwrap();
        assert_eq!(preview(&huge), Preview::TooLarge(MAX_BYTES + 1));
        assert_eq!(preview(&file("clip.mp4", b"\0\0\0\x18ftyp")), Preview::Video);
        assert_eq!(preview(&dir.join("missing.rs").to_string_lossy()), Preview::Unreadable);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_refresh_reads_a_file_again_only_once_its_stamp_changes() {
        let dir = std::env::temp_dir().join(format!("pocket-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.rs").to_string_lossy().into_owned();
        std::fs::write(&path, "a\n").unwrap();
        let (_, first, stamp, _) = load(&path, false, None);
        assert_eq!((first, stamp.is_some()), (Some(text("a\n")), true));
        assert_eq!(load(&path, false, stamp).1, None);
        std::fs::write(&path, "ab\n").unwrap();
        assert_eq!(load(&path, false, stamp).1, Some(text("ab\n")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_changed_file_too_big_for_git_to_read_shows_no_diff_rather_than_all_deleted() {
        let dir = std::env::temp_dir().join(format!("pocket-bigdiff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| assert!(std::process::Command::new("git").args(args).current_dir(&dir).output().unwrap().status.success());
        git(&["init", "-q"]);
        std::fs::write(dir.join("a.log"), "a\n").unwrap();
        git(&["add", "."]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "a"]);
        let path = dir.join("a.log").to_string_lossy().into_owned();
        std::fs::write(&path, "a\n".repeat(git::MAX_READ / 2 + 1)).unwrap();
        assert_eq!(load(&path, true, None).3, Vec::new());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const OTHER: PaneId = 1;

    fn opened(path: &str) -> PreviewState<()> {
        let mut state = PreviewState::default();
        state.open(MAIN, path.into(), false);
        state
    }

    fn main(state: &mut PreviewState<()>) -> &mut FilePane<()> {
        state.panes.get_mut(&MAIN).unwrap()
    }

    fn text(t: &str) -> Preview {
        Preview::Text(t.into())
    }

    #[test]
    fn a_load_for_a_file_no_longer_shown_is_dropped() {
        let mut state = opened("/r/b.rs");
        assert!(!state.apply(MAIN, ("/r/a.rs".into(), Some(text("a")), None, Vec::new())));
        let f = main(&mut state);
        assert_eq!((f.file.as_deref(), f.preview.clone()), (Some("/r/b.rs"), None));
    }

    #[test]
    fn a_load_that_did_not_read_the_file_again_keeps_its_text_and_stamp() {
        let mut state = opened("/r/a.rs");
        let stamp = Some((2, std::time::SystemTime::UNIX_EPOCH));
        state.apply(MAIN, ("/r/a.rs".into(), Some(text("a\n")), stamp, Vec::new()));
        main(&mut state).stale = false;
        assert!(!state.apply(MAIN, ("/r/a.rs".into(), None, None, Vec::new())));
        let f = main(&mut state);
        assert_eq!((f.preview.clone(), f.stamp, f.stale), (Some(text("a\n")), stamp, false));
    }

    #[test]
    fn a_load_for_the_shown_file_changes_it_only_when_its_content_differs() {
        let mut state = opened("/r/a.rs");
        main(&mut state).stale = false;
        assert!(state.apply(MAIN, ("/r/a.rs".into(), Some(text("a")), None, Vec::new())));
        let f = main(&mut state);
        assert_eq!((f.preview.clone(), f.stale), (Some(text("a")), true));
        f.stale = false;
        assert!(!state.apply(MAIN, ("/r/a.rs".into(), Some(text("a")), None, Vec::new())));
        assert!(!main(&mut state).stale);
    }

    #[test]
    fn opening_another_file_clears_the_last_one_but_reopening_keeps_it() {
        let mut state = opened("/r/a.md");
        state.apply(MAIN, ("/r/a.md".into(), Some(text("# a")), None, Vec::new()));
        let f = main(&mut state);
        (f.md_source, f.stale) = (true, false);
        f.open("/r/a.md".into(), false);
        assert_eq!((f.preview.clone(), f.md_source, f.stale), (Some(text("# a")), true, false));
        f.open("/r/b.md".into(), false);
        assert_eq!((f.file.as_deref(), f.preview.clone(), f.md_source, f.stale), (Some("/r/b.md"), None, false, true));
    }

    #[test]
    fn markdown_opens_as_source_when_the_settings_ask() {
        let mut f = FilePane::<()>::default();
        f.open("/r/a.md".into(), true);
        assert!(f.md_source);
    }

    fn body_of(path: &str, preview: Preview) -> Body {
        let mut state = opened(path);
        state.apply(MAIN, (path.into(), Some(preview), None, Vec::new()));
        state.body(MAIN)
    }

    #[test]
    fn markdown_text_renders_unless_its_source_is_asked_for() {
        let mut state = opened("/r/README.md");
        state.apply(MAIN, ("/r/README.md".into(), Some(text("# hi")), None, Vec::new()));
        assert_eq!((main(&mut state).markdown(), state.body(MAIN)), (true, Body::Markdown));
        main(&mut state).md_source = true;
        assert_eq!(state.body(MAIN), Body::Code);
        assert_eq!(body_of("/r/a.rs", text("fn a() {}")), Body::Code);
        assert_eq!(body_of("/r/x.md", Preview::Binary(4)), Body::Note("Binary file · 4 B".into()));
    }

    #[test]
    fn html_here_draws_as_a_page_unless_its_source_is_asked_for_and_a_hosts_shows_its_source() {
        let mut state = opened("/r/site/index.HTML");
        state.apply(MAIN, ("/r/site/index.HTML".into(), Some(text("<h1>hi</h1>")), None, Vec::new()));
        let page = if cfg!(target_os = "linux") || !PAGES { Body::Code } else { Body::Page };
        assert_eq!(state.body(MAIN), page, "Linux has no web pages yet, and they're off elsewhere");
        main(&mut state).md_source = true;
        assert_eq!(state.body(MAIN), Body::Code);
        assert_eq!(body_of(&hosts::place("box", "/r/index.html"), text("<p>")), Body::Code);
        assert_eq!(body_of("/r/page.html", Preview::Binary(4)), Body::Note("Binary file · 4 B".into()));
        assert!(draws_as_page("/r/a.htm"));
        assert!(!draws_as_page(&hosts::place("box", "/r/index.html")), "a host's file has no path a page here opens");
        assert!(!draws_as_page("/r/a.md"));
    }

    #[test]
    fn files_without_text_show_the_image_or_say_why_not_and_nothing_while_loading() {
        assert_eq!(body_of("/r/logo.png", Preview::Image(None)), Body::Image(None));
        assert_eq!(body_of("/r/clip.mp4", Preview::Video), Body::Video);
        assert_eq!(body_of("/r/big.log", Preview::TooLarge(3 * 1024 * 1024)), Body::Note("Too large to preview · 3.0 MB".into()));
        assert_eq!(body_of("/r/gone.rs", Preview::Unreadable), Body::Note("This file can't be shown.".into()));
        assert_eq!(opened("/r/a.rs").body(MAIN), Body::Blank);
    }

    #[test]
    fn a_newly_shown_file_syncs_once_with_its_grammar_and_from_the_top() {
        let mut state = opened("/r/a.rs");
        state.apply(MAIN, ("/r/a.rs".into(), Some(text("fn a() {}")), None, Vec::new()));
        let sync = state.take_sync(MAIN).unwrap();
        assert_eq!((sync.text.as_ref(), sync.language, sync.same, sync.reload), ("fn a() {}", "rust", false, true));
        assert!(state.take_sync(MAIN).is_none());
    }

    #[test]
    fn a_refreshed_file_keeps_its_place_and_reloads_only_when_its_text_changed() {
        let mut state = opened("/r/a.rs");
        state.apply(MAIN, ("/r/a.rs".into(), Some(text("a\nb\n")), None, Vec::new()));
        state.take_sync(MAIN);
        let added = vec![Line { kind: Kind::Add, old: None, new: Some(2), text: "b".into() }];
        state.apply(MAIN, ("/r/a.rs".into(), Some(text("a\nb\n")), None, added.clone()));
        let sync = state.take_sync(MAIN).unwrap();
        assert_eq!((sync.same, sync.reload), (true, false));
        assert_eq!(*main(&mut state).marks, [(2, Mark::Added)]);
        state.apply(MAIN, ("/r/a.rs".into(), Some(text("a\nc\n")), None, added));
        let sync = state.take_sync(MAIN).unwrap();
        assert_eq!((sync.text.as_ref(), sync.same, sync.reload), ("a\nc\n", true, true));
    }

    fn show(state: &mut PreviewState<()>, pane: PaneId, path: &str, disk: &str) {
        state.open(pane, path.into(), false);
        state.apply(pane, (path.into(), Some(text(disk)), None, Vec::new()));
        state.take_sync(pane);
    }

    fn shown(path: &str, disk: &str) -> PreviewState<()> {
        let mut state = PreviewState::default();
        show(&mut state, MAIN, path, disk);
        state
    }

    #[test]
    fn an_edit_turns_the_file_dirty_once_and_undoing_it_turns_it_clean() {
        let mut state = shown("/r/a.rs", "a\n");
        assert_eq!(state.edit(MAIN, "ab\n".into()), Some("/r/a.rs".into()));
        assert_eq!(state.edit(MAIN, "abc\n".into()), None);
        assert!(state.dirty("/r/a.rs"));
        assert_eq!(state.edit(MAIN, "a\n".into()), Some("/r/a.rs".into()));
        assert!(!state.dirty("/r/a.rs"));
    }

    #[test]
    fn unsaved_edits_outlive_refreshes_and_switching_files() {
        let mut state = shown("/r/a.rs", "a\n");
        state.edit(MAIN, "ab\n".into());
        state.apply(MAIN, ("/r/a.rs".into(), Some(text("changed on disk\n")), None, Vec::new()));
        let sync = state.take_sync(MAIN).unwrap();
        assert_eq!((sync.text.as_ref(), sync.reload), ("ab\n", false));
        state.open(MAIN, "/r/b.rs".into(), false);
        state.apply(MAIN, ("/r/b.rs".into(), Some(text("b\n")), None, Vec::new()));
        assert_eq!(state.take_sync(MAIN).unwrap().text.as_ref(), "b\n");
        state.open(MAIN, "/r/a.rs".into(), false);
        let sync = state.take_sync(MAIN).unwrap();
        assert_eq!((sync.text.as_ref(), sync.reload), ("ab\n", true));
        assert!(state.dirty("/r/a.rs") && !state.dirty("/r/b.rs"));
    }

    #[test]
    fn an_unsaved_edit_stays_shown_when_its_file_turns_unreadable() {
        let mut state = shown("/r/a.rs", "a\n");
        state.edit(MAIN, "ab\n".into());
        state.apply(MAIN, ("/r/a.rs".into(), Some(Preview::Unreadable), None, Vec::new()));
        assert_eq!(state.body(MAIN), Body::Code);
        assert_eq!(state.take_sync(MAIN).unwrap().text.as_ref(), "ab\n");
    }

    #[test]
    fn a_save_cleans_the_file_unless_it_was_edited_while_writing() {
        let mut state = shown("/r/a.rs", "a\n");
        state.edit(MAIN, "ab\n".into());
        state.saved("/r/a.rs", &"ab\n".into());
        assert!(!state.dirty("/r/a.rs"));
        state.edit(MAIN, "abc\n".into());
        state.edit(MAIN, "abcd\n".into());
        state.saved("/r/a.rs", &"abc\n".into());
        assert!(state.dirty("/r/a.rs"));
        assert_eq!(state.edit(MAIN, "abc\n".into()), Some("/r/a.rs".into()));
    }

    #[test]
    fn autosave_finds_a_pane_unsaved_only_while_its_file_differs_from_disk() {
        let mut state = shown("/r/a.rs", "a\n");
        assert_eq!(state.unsaved(MAIN), None);
        state.edit(MAIN, "ab\n".into());
        assert_eq!(state.unsaved(MAIN).as_deref(), Some("/r/a.rs"));
        state.edit(MAIN, "a\n".into());
        assert_eq!(state.unsaved(MAIN), None);
    }

    #[test]
    fn discarding_shows_the_file_on_disk_again() {
        let mut state = shown("/r/a.rs", "a\n");
        state.edit(MAIN, "ab\n".into());
        state.discard("/r/a.rs");
        let sync = state.take_sync(MAIN).unwrap();
        assert_eq!((sync.text.as_ref(), sync.reload), ("a\n", true));
        assert!(!state.dirty("/r/a.rs"));
    }

    #[test]
    fn two_panes_show_two_files_but_share_one_draft_per_file() {
        let mut state = shown("/r/a.rs", "a\n");
        show(&mut state, OTHER, "/r/b.rs", "b\n");
        state.edit(MAIN, "ab\n".into());
        assert_eq!((state.file(MAIN), state.file(OTHER)), (Some("/r/a.rs"), Some("/r/b.rs")));
        state.open(OTHER, "/r/a.rs".into(), false);
        state.apply(OTHER, ("/r/a.rs".into(), Some(text("a\n")), None, Vec::new()));
        assert_eq!(state.take_sync(OTHER).unwrap().text.as_ref(), "ab\n");
    }

    #[test]
    fn a_load_lands_only_in_the_pane_showing_its_file() {
        let mut state = opened("/r/a.rs");
        state.open(OTHER, "/r/b.rs".into(), false);
        assert!(!state.apply(OTHER, ("/r/a.rs".into(), Some(text("a")), None, Vec::new())));
        assert!(state.apply(MAIN, ("/r/a.rs".into(), Some(text("a")), None, Vec::new())));
        assert_eq!(state.pane(OTHER).unwrap().preview, None);
    }

    #[test]
    fn an_edit_in_one_pane_reloads_another_holding_that_file() {
        let mut state = shown("/r/a.rs", "a\n");
        show(&mut state, OTHER, "/r/a.rs", "a\n");
        state.edit(MAIN, "ab\n".into());
        assert!(state.take_sync(MAIN).is_none());
        let sync = state.take_sync(OTHER).unwrap();
        assert_eq!((sync.text.as_ref(), sync.same, sync.reload), ("ab\n", true, true));
    }

    #[test]
    fn a_closed_panes_file_goes_but_its_unsaved_edit_stays() {
        let mut state = shown("/r/a.rs", "a\n");
        show(&mut state, OTHER, "/r/b.rs", "b\n");
        state.edit(OTHER, "bc\n".into());
        state.retain_panes(&[MAIN]);
        assert_eq!(state.file(OTHER), None);
        assert!(state.dirty("/r/b.rs"));
    }

    #[test]
    fn a_rename_carries_the_pane_and_its_unsaved_edit_to_the_new_path() {
        let mut state = shown("/r/src/a.txt", "a\n");
        state.edit(MAIN, "ab\n".into());
        state.take_sync(MAIN);
        state.move_files("/r/src", "/r/lib");
        assert_eq!(state.file(MAIN), Some("/r/lib/a.txt"));
        assert!(state.dirty("/r/lib/a.txt") && !state.dirty("/r/src/a.txt"));
        let sync = state.take_sync(MAIN).unwrap();
        assert_eq!((sync.text.as_ref(), sync.same), ("ab\n", false));
    }

    #[test]
    fn a_line_to_go_to_waits_until_the_editor_holds_the_files_text() {
        let mut state = opened("/r/a.rs");
        state.go_to("/r/a.rs".into(), 4, 2);
        assert_eq!(state.take_goto(MAIN), None);
        state.apply(MAIN, ("/r/a.rs".into(), Some(text("a\n")), None, Vec::new()));
        assert_eq!(state.take_goto(MAIN), None);
        state.take_sync(MAIN);
        assert_eq!(state.take_goto(MAIN), Some((4, 2)));
        assert_eq!(state.take_goto(MAIN), None);
    }

    #[test]
    fn a_replaced_file_reloads_in_the_panes_showing_it() {
        let state = opened("/r/a.rs");
        assert_eq!(state.panes_showing(&["/r/a.rs".into()]), [MAIN]);
        assert!(state.panes_showing(&["/r/b.rs".into()]).is_empty());
    }

    #[test]
    fn opening_another_file_drops_the_line_to_go_to() {
        let mut state = opened("/r/a.rs");
        state.go_to("/r/a.rs".into(), 4, 2);
        state.open(MAIN, "/r/b.rs".into(), false);
        state.apply(MAIN, ("/r/b.rs".into(), Some(text("b\n")), None, Vec::new()));
        state.take_sync(MAIN);
        assert_eq!(state.goto, None);
    }

    #[test]
    fn going_to_a_line_in_markdown_shows_its_source() {
        let mut state = opened("/r/README.md");
        state.apply(MAIN, ("/r/README.md".into(), Some(text("# a")), None, Vec::new()));
        state.go_to("/r/README.md".into(), 0, 0);
        assert_eq!(state.body(MAIN), Body::Code);
    }
}
