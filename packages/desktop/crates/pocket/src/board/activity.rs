use super::logic::{COLS, Col, column};
use super::parts::bar_button;
use super::parts::status_glyph;
use super::{Board, BoardEvent};
use crate::chat::composer::attachments::attach_button;
use crate::chat::composer::drop_zone;
use crate::composer::file_card::{attachment_strip, file_card, image_card, remove_button, sent_image};
use crate::composer::{copied_files, is_image, pasted_image};
use crate::desktop::Desktop;
use crate::desktop::chrome::Screen;
use crate::lightbox::{Gallery, Lightbox, Loaded, Picture, sizes_of};
use crate::util::{ago_long, now_ms};
use agents::Outbox;
use agents::tickets::{Comment, CommentFileUpload, MAX_COMMENT, Status, Ticket, TicketEvent};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use theme::*;

#[derive(Clone, Copy, PartialEq, Default)]
enum Filter {
    #[default]
    All,
    Comments,
    Agents,
}

#[derive(Default, PartialEq)]
struct Draft {
    body: String,
    files: Vec<DraftFile>,
}

#[derive(Clone, PartialEq)]
pub(crate) enum DraftFile {
    Path(PathBuf),
    Image(Arc<Image>),
}

impl DraftFile {
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Path(path) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Self::Image(image) => format!("Pasted image.{}", image.format.extension()),
        }
    }

    pub(crate) fn preview(&self) -> Option<ImageSource> {
        match self {
            Self::Path(path) if is_image(path) => Some(path.clone().into()),
            Self::Image(image) => Some(image.clone().into()),
            _ => None,
        }
    }
}

struct Pending {
    request: String,
    ticket: String,
    draft: Draft,
}

pub(super) struct Activity {
    pub(super) input: Entity<TextareaState>,
    filter: Filter,
    ticket: Option<String>,
    comments: Vec<Comment>,
    events: Vec<TicketEvent>,
    /// The runs of one actor's updates shown in full, by their first event.
    open_runs: HashSet<i64>,
    files: Vec<DraftFile>,
    drafts: HashMap<String, Draft>,
    reading_files: bool,
    pending: Option<Pending>,
    retry: Option<Pending>,
    offered: bool,
    files_offered: bool,
    legacy_download_offered: bool,
    comment_files: PathBuf,
    pub(super) lightbox: Option<Lightbox>,
    /// Each previewed image's size in pixels, `None` when it can't be read.
    sizes: HashMap<PathBuf, Option<(f32, f32)>>,
    /// Where each comment image was last drawn, by its group and place in it.
    thumbs: Rc<RefCell<Thumbs>>,
}

type Thumbs = HashMap<(SharedString, usize), Bounds<Pixels>>;

impl Activity {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Board>) -> Self {
        Self {
            input: cx.new(|cx| TextareaState::new(window, cx).placeholder(i18n::t("Leave a comment")).auto_grow(2, 8)),
            filter: Filter::default(),
            ticket: None,
            comments: Vec::new(),
            events: Vec::new(),
            open_runs: HashSet::new(),
            files: Vec::new(),
            drafts: HashMap::new(),
            reading_files: false,
            pending: None,
            retry: None,
            offered: false,
            files_offered: false,
            legacy_download_offered: false,
            comment_files: PathBuf::new(),
            lightbox: None,
            sizes: HashMap::new(),
            thumbs: Rc::default(),
        }
    }

    fn select(&mut self, ticket: Option<String>, window: &mut Window, cx: &mut Context<Board>) {
        if self.ticket == ticket {
            return;
        }
        if let Some(previous) = self.ticket.take() {
            let body = self.input.read(cx).value().to_string();
            let files = std::mem::take(&mut self.files);
            if !body.trim().is_empty() || !files.is_empty() {
                self.drafts.insert(previous, Draft { body, files });
            }
        }
        let draft = ticket.as_ref().and_then(|id| self.drafts.remove(id)).unwrap_or_default();
        self.files = draft.files;
        self.input.update(cx, |s, cx| s.set_value(draft.body, window, cx));
        self.ticket = ticket;
        self.comments.clear();
        self.events.clear();
    }

    fn ready(&self, cx: &App) -> bool {
        let value = self.input.read(cx).value();
        let text = value.trim();
        self.offered
            && self.pending.is_none()
            && !self.reading_files
            && (self.files.is_empty() || self.files_offered)
            && (!text.is_empty() || !self.files.is_empty())
            && text.len() <= MAX_COMMENT
    }
}

impl Gallery for Board {
    fn lightbox(&mut self) -> &mut Option<Lightbox> {
        &mut self.form.activity.lightbox
    }

    fn image(&self, picture: &Picture, _: &App) -> Loaded {
        let path = PathBuf::from(&picture.url);
        match self.form.activity.sizes.get(&path) {
            Some(Some(size)) => Loaded::Ready(path, *size),
            Some(None) => Loaded::Failed,
            None => Loaded::Waiting,
        }
    }

    fn thumb(&self, group: &SharedString, at: usize) -> Option<Bounds<Pixels>> {
        self.form.activity.thumbs.borrow().get(&(group.clone(), at)).copied()
    }

    fn links(&self) -> bool {
        false
    }

    fn open_link(&mut self, _: String, _: &mut Window, _: &mut Context<Self>) {}
}

impl Board {
    pub(crate) fn previewing_image(&self) -> bool {
        self.form.activity.lightbox.is_some()
    }

    fn open_comment_image(&mut self, group: SharedString, pictures: Vec<Picture>, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let unread: Vec<PathBuf> = pictures.iter().map(|p| PathBuf::from(&p.url)).filter(|path| !self.form.activity.sizes.contains_key(path)).collect();
        self.open_lightbox(group, pictures, at, window, cx);
        if unread.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let sizes = cx.background_spawn(async move { sizes_of(unread) }).await;
            this.update(cx, |board, cx| {
                board.form.activity.sizes.extend(sizes);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_comment_files(&mut self, ticket: &str, files: impl IntoIterator<Item = DraftFile>, cx: &mut Context<Self>) {
        let activity = &mut self.form.activity;
        let target =
            if activity.ticket.as_deref() == Some(ticket) { &mut activity.files } else { &mut activity.drafts.entry(ticket.into()).or_default().files };
        for file in files {
            if !target.contains(&file) {
                target.push(file);
            }
        }
        cx.notify();
    }

    pub(super) fn detail_activity(&self, ticket: &Ticket, cx: &mut Context<Self>) -> Div {
        let activity = &self.form.activity;
        let filter = activity.filter;
        let now = now_ms();
        let mut rows = Vec::new();
        if filter != Filter::Comments {
            if filter == Filter::All && ticket.created_at > 0 {
                rows.push((ticket.created_at, activity_line("plus", i18n::t("Ticket created"), ticket.created_at, now)));
            }
            let detail = self.side.detail.as_ref();
            if let Some((detail, at)) = detail.and_then(|d| Some((d, d.run.as_ref()?.started))).filter(|(_, at)| *at > 0) {
                let label = i18n::tf("{} started on {}", &[&self.agent_name(&ticket.provider), &detail.machine]);
                rows.push((at, activity_line("play", label, at, now)));
            }
            if let Some((number, at)) = detail.and_then(|d| d.pr).filter(|(_, at)| *at > 0) {
                rows.push((at, activity_line("pull-request", i18n::tf("Opened PR #{}", &[&number.to_string()]), at, now)));
            }
            if ticket.changed_at > ticket.created_at && !self.side.pick_offered {
                let (label, agent) = match column(ticket) {
                    Col::Queued => (i18n::t("Queued"), false),
                    Col::NeedsYou => (i18n::t("Needs you"), true),
                    Col::Done | Col::InReview => (i18n::t("Done"), true),
                    Col::Merged => (i18n::t("Merged"), false),
                    Col::Closed => (i18n::t("Closed"), false),
                    _ => (i18n::t("Ticket updated"), false),
                };
                if filter == Filter::All || agent {
                    rows.push((ticket.changed_at, activity_line("clock", label, ticket.changed_at, now)));
                }
            }
        }
        if filter != Filter::Agents {
            rows.extend(activity.comments.iter().map(|comment| (comment.created_at, comment_card(comment, &ticket.id, now, activity, cx))));
        }
        if filter == Filter::All {
            let comments: Vec<i64> = activity.comments.iter().map(|c| c.created_at).collect();
            for run in runs(&activity.events, &comments) {
                let events = &activity.events[run];
                let last = events.last().expect("a run holds an event").created_at;
                rows.push((last, self.event_run(events, now, cx)));
            }
        }
        rows.sort_by_key(|(at, _)| *at);

        let composer = (activity.offered && filter != Filter::Agents).then(|| self.comment_composer(cx));
        let filters = [(Filter::All, "All"), (Filter::Comments, "Comments"), (Filter::Agents, "Agents & bots")];
        let filters = filters.into_iter().enumerate().map(|(index, (tab, label))| {
            div()
                .id(("activity-filter", index))
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(filter == tab, |d| d.bg(FILL_2).text_color(TEXT))
                .hover(|d| d.bg(FILL_2))
                .child(i18n::t(label))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.form.activity.filter = tab;
                    cx.notify();
                }))
        });
        let empty = rows.is_empty().then_some(i18n::t(match filter {
            Filter::Comments if !activity.offered => "Comments require an updated pocketd.",
            Filter::Comments => "No comments yet.",
            Filter::Agents => "No agent activity yet.",
            Filter::All => "No activity yet.",
        }));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .text_size(px(13.))
            .line_height(px(19.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .text_color(TEXT_2)
                    .child(div().font_weight(FontWeight::MEDIUM).child(i18n::t("Activity")))
                    .child(div().flex().flex_wrap().items_center().gap(px(2.)).text_size(px(12.)).line_height(px(16.)).children(filters)),
            )
            .children(rows.into_iter().map(|(_, row)| row))
            .children(empty.map(|text| div().py(px(5.)).text_color(TEXT_3).child(text)))
            .children(composer)
    }

    fn comment_composer(&self, cx: &mut Context<Self>) -> Div {
        let activity = &self.form.activity;
        let button = bar_button("board-comment-submit", ui::Variant::Primary, None, i18n::t("Comment")).child(ui::button_kbd("⌘↵"));
        let button = if activity.ready(cx) {
            button.on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::Comment)))
        } else {
            button.opacity(0.45).cursor_default()
        };
        let too_long = activity.input.read(cx).value().trim().len() > MAX_COMMENT;
        let attach = activity.files_offered.then(|| {
            attach_button(
                "board-comment-attach",
                "plus",
                cx.listener(|_, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(BoardEvent::AttachCommentFiles);
                }),
            )
        });
        let input = Textarea::new(&activity.input).appearance(false).text_size(px(13.)).line_height(px(19.)).on_paste({
            let board = cx.weak_entity();
            move |item, _, cx| {
                let files = if let Some(paths) = copied_files(item) {
                    paths.paths().iter().cloned().map(DraftFile::Path).collect()
                } else if let Some(path) = item.text().and_then(|text| {
                    let path = Path::new(text.trim());
                    (path.is_absolute() && path.is_file()).then(|| path.to_path_buf())
                }) {
                    vec![DraftFile::Path(path)]
                } else if let Some(image) = pasted_image(item) {
                    vec![DraftFile::Image(Arc::new(image))]
                } else {
                    return false;
                };
                board
                    .update(cx, |board, cx| {
                        let activity = &board.form.activity;
                        let Some(ticket) = activity.ticket.clone().filter(|_| activity.files_offered) else { return false };
                        board.add_comment_files(&ticket, files, cx);
                        true
                    })
                    .unwrap_or(false)
            }
        });
        let files = activity.files.iter().enumerate().map(|(i, file)| {
            let remove = remove_button(
                ("board-comment-remove-file", i),
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.form.activity.files.remove(i);
                    cx.notify();
                }),
            );
            if let Some(preview) = file.preview() {
                return image_card(preview).child(remove);
            }
            let DraftFile::Path(path) = file else { unreachable!() };
            div().relative().flex_none().child(file_card(("board-comment-file-card", i), path)).child(remove)
        });
        let drop = activity.files_offered.then(|| {
            drop_zone(cx.listener(|board, paths: &ExternalPaths, window, cx| {
                let Some(ticket) = board.form.activity.ticket.clone() else { return };
                let files = paths.paths().iter().filter(|path| path.is_file()).cloned().map(DraftFile::Path);
                board.add_comment_files(&ticket, files, cx);
                board.form.activity.input.update(cx, |input, cx| input.focus(window, cx));
            }))
        });
        div()
            .mt(px(4.))
            .relative()
            .rounded(px(10.))
            .border_1()
            .border_color(HAIRLINE)
            .bg(FILL_1)
            .children((!activity.files.is_empty()).then(|| attachment_strip().children(files)))
            .child(div().px(px(10.)).pt(px(10.)).child(input))
            .child(
                div()
                    .mt(px(7.))
                    .px(px(10.))
                    .pb(px(10.))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .children(too_long.then(|| div().text_color(FAILED).child(i18n::t("Comment is too long"))))
                    .children(attach)
                    .child(button),
            )
            .children(drop)
    }
}

/// Runs of one actor's updates in a row: a comment or another actor between two updates splits them.
fn runs(events: &[TicketEvent], comments: &[i64]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (i, event) in events.iter().enumerate() {
        let joins = i > 0 && {
            let before = &events[i - 1];
            before.actor == event.actor && !comments.iter().any(|at| (before.created_at..event.created_at).contains(at))
        };
        match runs.last_mut() {
            Some(run) if joins => run.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }
    runs
}

fn event_line(event: &TicketEvent, now: i64) -> Div {
    let moved = COLS.into_iter().find(|c| c.key() == event.value);
    let (lead, text) = match (event.kind.as_str(), moved) {
        ("renamed", _) => (icon("pencil", 13., TEXT_3).into_any_element(), i18n::tf("{} renamed the ticket to {}", &[&event.actor, &event.value])),
        ("described", _) => (icon("pencil", 13., TEXT_3).into_any_element(), i18n::tf("{} edited the description", &[&event.actor])),
        (_, Some(col)) => (status_glyph(col, Status::None).into_any_element(), i18n::tf("{} moved the ticket to {}", &[&event.actor, i18n::t(col.name())])),
        _ => (icon("clock", 13., TEXT_3).into_any_element(), i18n::tf("{} updated the ticket", &[&event.actor])),
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(3.))
        .py(px(4.))
        .text_color(TEXT_2)
        .child(div().w(px(13.)).flex().justify_center().child(lead))
        .child(div().min_w_0().child(text))
        .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(format!("· {}", ago_long(event.created_at, now))))
}

impl Board {
    fn event_run(&self, events: &[TicketEvent], now: i64, cx: &mut Context<Self>) -> Div {
        let [event] = events else {
            let first = events[0].id;
            let open = self.form.activity.open_runs.contains(&first);
            let last = events.last().expect("a run holds an event");
            let head = div()
                .id(("activity-run", first as usize))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(3.))
                .py(px(4.))
                .text_color(TEXT_2)
                .cursor_pointer()
                .hover(|d| d.text_color(TEXT))
                .child(div().w(px(13.)).flex().justify_center().child(icon(if open { "chevron-up" } else { "chevron-down" }, 12., TEXT_3)))
                .child(div().min_w_0().child(i18n::tf("{} made {} updates", &[&last.actor, &events.len().to_string()])))
                .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(format!("· {}", ago_long(last.created_at, now))))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let runs = &mut this.form.activity.open_runs;
                    if !runs.remove(&first) {
                        runs.insert(first);
                    }
                    cx.notify();
                }));
            return div().flex().flex_col().child(head).children(open.then(|| events.iter().map(|e| event_line(e, now))).into_iter().flatten());
        };
        event_line(event, now)
    }
}

fn activity_line(glyph: &str, text: impl Into<SharedString>, at: i64, now: i64) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(3.))
        .py(px(4.))
        .text_color(TEXT_2)
        .child(icon(glyph, 13., TEXT_3))
        .child(div().min_w_0().child(text.into()))
        .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(ago_long(at, now)))
}

fn stored(activity: &Activity, storage_key: &str) -> Option<PathBuf> {
    let key = Path::new(storage_key);
    (!storage_key.is_empty() && key.components().all(|part| matches!(part, Component::Normal(_)))).then(|| activity.comment_files.join(key))
}

fn comment_card(comment: &Comment, ticket: &str, now: i64, activity: &Activity, cx: &mut Context<Board>) -> Div {
    let initial = comment.author.chars().next().map_or_else(|| "?".into(), |ch| ch.to_uppercase().to_string());
    let pictures: Vec<Picture> = comment
        .files
        .iter()
        .filter_map(|file| stored(activity, &file.storage_key).filter(|path| is_image(path)).map(|path| (file, path)))
        .map(|(file, path)| Picture { alt: file.name.clone(), url: path.to_string_lossy().into_owned() })
        .collect();
    let group = SharedString::from(format!("board-comment-{}", comment.files.first().map_or(0, |f| f.id)));
    let mut shown = 0;
    let files =
        comment.files.iter().map(|file| {
            if let Some(path) = stored(activity, &file.storage_key) {
                let id = ("board-comment-file", file.id as usize);
                let card =
                    if is_image(&path) {
                        let at = shown;
                        shown += 1;
                        let (thumbs, key) = (activity.thumbs.clone(), (group.clone(), at));
                        let probe = canvas(move |bounds, _, _| _ = thumbs.borrow_mut().insert(key.clone(), bounds), |_, _, _, _| {}).absolute().inset_0();
                        let (group, pictures) = (group.clone(), pictures.clone());
                        sent_image(path.clone(), 320.).id(id).relative().max_w_full().child(probe).on_click(
                            cx.listener(move |this, _: &ClickEvent, window, cx| this.open_comment_image(group.clone(), pictures.clone(), at, window, cx)),
                        )
                    } else {
                        let path = path.clone();
                        file_card(id, &path).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::PreviewCommentAttachment(path.clone()))))
                    };
                let save = path.clone();
                let tooltip = i18n::tf("{} · Click to preview · Right-click to save", &[&file.name]);
                return card.cursor_pointer().tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx)).on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(BoardEvent::SaveCommentAttachment(save.clone()));
                    }),
                );
            }
            let label = div().min_w_0().truncate().child(file.name.clone());
            let button = bar_button(("board-comment-file", file.id as usize), ui::Variant::Secondary, Some("file"), label).min_w_0().max_w_full();
            if activity.legacy_download_offered {
                let ticket = ticket.to_owned();
                let file = file.id;
                button
                    .tooltip(|window, cx| Tooltip::new(i18n::t("Save attachment")).build(window, cx))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(BoardEvent::DownloadCommentFile { ticket: ticket.clone(), file })))
            } else {
                button.cursor_default()
            }
        });
    div()
        .rounded(px(10.))
        .border_1()
        .border_color(HAIRLINE)
        .bg(FILL_1)
        .p(px(11.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().size(px(20.)).flex_none().rounded(px(5.)).bg(FILL_3).flex().items_center().justify_center().text_size(px(11.)).child(initial))
                .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(comment.author.clone()))
                .child(div().flex_none().text_size(px(11.5)).text_color(TEXT_3).child(ago_long(comment.created_at, now))),
        )
        .children((!comment.body.is_empty()).then(|| div().mt(px(8.)).min_w_0().line_height(px(19.)).text_color(TEXT_BODY).child(comment.body.clone())))
        .children((!comment.files.is_empty()).then(|| div().mt(px(8.)).flex().flex_wrap().gap(px(5.)).children(files)))
}

impl Desktop {
    pub(super) fn show_board_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offered = self.agents.board_comments_offered();
        let files_offered = self.agents.board_comment_storage_offered();
        let legacy_download_offered = self.agents.board_comment_files_offered();
        let comment_files = self.store.home().join("attachments").join("board");
        let ticket = self.board.read(cx).detail_ticket_id().map(str::to_owned);
        let changed = self.board.update(cx, |board, cx| {
            let activity = &mut board.form.activity;
            let changed = activity.ticket != ticket;
            activity.offered = offered;
            activity.files_offered = files_offered;
            activity.legacy_download_offered = legacy_download_offered;
            activity.comment_files = comment_files;
            activity.select(ticket.clone(), window, cx);
            cx.notify();
            changed
        });
        if changed && offered {
            self.outbox.local.board_comments(ticket.as_deref());
        }
    }

    pub(crate) fn reconnect_board_activity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.screen == Screen::Board {
            self.show_board_activity(window, cx);
            if self.agents.board_comments_offered()
                && let Some(id) = self.board.read(cx).detail_ticket_id()
            {
                self.outbox.local.board_comments(Some(id));
            }
        }
    }

    pub(crate) fn receive_board_comments(&mut self, ticket: &str, comments: Vec<Comment>, events: Vec<TicketEvent>, cx: &mut Context<Self>) {
        self.board.update(cx, |board, cx| {
            let activity = &mut board.form.activity;
            if activity.ticket.as_deref() == Some(ticket) {
                activity.comments = comments;
                activity.events = events;
                cx.notify();
            }
        });
    }

    pub(super) fn pick_board_comment_files(&self, window: &mut Window, cx: &mut Context<Self>) {
        let activity = &self.board.read(cx).form.activity;
        let Some(ticket) = activity.ticket.clone().filter(|_| activity.files_offered) else { return };
        self.pick_path(false, window, cx, move |this, paths, _, cx| {
            this.board.update(cx, |board, cx| {
                board.add_comment_files(&ticket, paths.into_iter().map(DraftFile::Path), cx);
            });
        });
    }

    pub(crate) fn save_board_comment_file(&self, name: String, data: String, cx: &mut Context<Self>) {
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
            self.fail(i18n::t("Invalid attachment name"), cx);
            return;
        }
        self.save_comment_attachment(&name, move |to| STANDARD.decode(data).ok().is_some_and(|bytes| fs::write(to, bytes).is_ok()), cx);
    }

    pub(super) fn save_board_comment_attachment(&self, path: PathBuf, cx: &mut Context<Self>) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.save_comment_attachment(
            &name,
            move |to| {
                let same = fs::canonicalize(&path).ok().is_some_and(|from| fs::canonicalize(&to).ok().as_ref() == Some(&from));
                same || fs::copy(path, to).is_ok()
            },
            cx,
        );
    }

    pub(super) fn preview_board_comment_attachment(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        cx.spawn(async move |this, cx| {
            let shown = cx
                .background_spawn(async move {
                    std::process::Command::new("/usr/bin/qlmanage")
                        .arg("-p")
                        .arg(path)
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status()
                        .is_ok_and(|status| status.success())
                })
                .await;
            if !shown {
                this.update(cx, |this, cx| this.fail(i18n::t("No preview available for this attachment"), cx)).ok();
            }
        })
        .detach();
        #[cfg(not(target_os = "macos"))]
        self.open_file(path.to_string_lossy().into_owned(), false, cx);
    }

    fn save_comment_attachment(&self, name: &str, copy: impl FnOnce(PathBuf) -> bool + Send + 'static, cx: &mut Context<Self>) {
        let directory = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
        let rx = cx.prompt_for_new_path(&directory, Some(name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let saved = cx.background_spawn(async move { copy(path) }).await;
            if !saved {
                this.update(cx, |this, cx| this.fail(i18n::t("Could not save attachment"), cx)).ok();
            }
        })
        .detach();
    }

    pub(super) fn post_board_comment(&mut self, cx: &mut Context<Self>) {
        let board = self.board.read(cx);
        let activity = &board.form.activity;
        let Some(ticket) = board.detail_ticket_id().filter(|_| activity.ready(cx)).map(str::to_owned) else { return };
        let draft = Draft { body: activity.input.read(cx).value().trim().to_string(), files: activity.files.clone() };
        let request =
            activity.retry.as_ref().filter(|p| p.ticket == ticket && p.draft == draft).map_or_else(Outbox::board_comment_request, |p| p.request.clone());
        if draft.files.is_empty() {
            return self.send_board_comment(request, ticket, draft, Vec::new(), cx);
        }
        let directory = activity.comment_files.clone();
        self.board.update(cx, |board, cx| {
            board.form.activity.reading_files = true;
            cx.notify();
        });
        cx.spawn(async move |this, cx| {
            let (request, draft, files) = cx
                .background_spawn(async move {
                    let files = stage_comment_files(&directory, &request, &draft.files);
                    (request, draft, files)
                })
                .await;
            this.update(cx, |this, cx| {
                this.board.update(cx, |board, cx| {
                    board.form.activity.reading_files = false;
                    cx.notify();
                });
                match files {
                    Ok(files) => this.send_board_comment(request, ticket, draft, files, cx),
                    Err(message) => this.fail(message, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn send_board_comment(&self, request: String, ticket: String, draft: Draft, files: Vec<CommentFileUpload>, cx: &mut Context<Self>) {
        self.outbox.local.board_comment(&request, &ticket, &draft.body, files);
        self.board.update(cx, |board, cx| {
            board.form.activity.pending = Some(Pending { request, ticket, draft });
            board.form.activity.retry = None;
            cx.notify();
        });
    }

    pub(crate) fn settle_board_comment(&mut self, request: &str, result: &Result<(), String>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let settled = self.board.update(cx, |board, cx| {
            let activity = &mut board.form.activity;
            let Some(pending) = activity.pending.take_if(|pending| pending.request == request) else { return false };
            if result.is_ok() {
                let Draft { body, files } = pending.draft;
                if activity.ticket.as_ref() == Some(&pending.ticket) {
                    if activity.input.read(cx).value().trim() == body {
                        activity.input.update(cx, |s, cx| s.set_value("", window, cx));
                    }
                    activity.files.retain(|path| !files.contains(path));
                } else if let Some(draft) = activity.drafts.get_mut(&pending.ticket) {
                    if draft.body.trim() == body {
                        draft.body.clear();
                    }
                    draft.files.retain(|path| !files.contains(path));
                }
            } else {
                activity.retry = Some(pending);
            }
            cx.notify();
            true
        });
        if settled && let Err(message) = result {
            self.fail(message.clone(), cx);
        }
        settled
    }
}

fn stage_comment_files(directory: &Path, request: &str, files: &[DraftFile]) -> Result<Vec<CommentFileUpload>, String> {
    let uploads: Vec<_> = files.iter().map(|file| CommentFileUpload { name: file.name(), stored: true }).collect();
    let batch = directory.join(request);
    if batch.is_dir() {
        return Ok(uploads);
    }
    let partial = directory.join(format!("{request}.part"));
    let mut dirs = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dirs, 0o700);
    fs::create_dir_all(directory).and_then(|_| dirs.create(&partial)).map_err(|e| format!("Could not prepare attachments: {e}"))?;
    let result = (|| {
        for (index, (file, upload)) in files.iter().zip(&uploads).enumerate() {
            let name = &upload.name;
            if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
                return Err(format!("Invalid attachment name {name}"));
            }
            let folder = partial.join(index.to_string());
            dirs.create(&folder).and_then(|_| copy_comment_attachment(file, &folder.join(name))).map_err(|e| format!("Could not attach {name}: {e}"))?;
        }
        fs::rename(&partial, batch).map_err(|e| format!("Could not store attachments: {e}"))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(partial);
    }
    result.map(|()| uploads)
}

fn copy_comment_attachment(file: &DraftFile, path: &Path) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut output = options.open(path)?;
    match file {
        DraftFile::Path(path) => {
            if !path.metadata()?.is_file() {
                return Err(io::Error::other("Choose a regular file"));
            }
            io::copy(&mut fs::File::open(path)?, &mut output)?;
        }
        DraftFile::Image(image) => output.write_all(&image.bytes)?,
    }
    output.sync_all()
}
