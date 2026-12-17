//! Files in the bot chat: what the owner attaches to the next message (picked, pasted or dropped), sending them with
//! it, and the grid that shows a message's images, read back from pocketd and opened in the lightbox.

use crate::board::DraftFile;
use crate::bots::colors::*;
use crate::composer::{copied_files, is_image, pasted_image, save_private};
use crate::desktop::Desktop;
use crate::lightbox::{Gallery, Lightbox, Loaded, Picture, size_of};
use agents::{ItemFile, Outbox};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use theme::icon;

/// The most one file may hold, as pocketd's `MaxOwnerFile`.
const MAX_BYTES: usize = 20 << 20;

/// A file's bytes, read no further than one byte past the cap so a huge one is never held whole.
fn read_capped(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The chat's images: those read back so far by file id, where each was last drawn, and the preview open over them.
#[derive(Default)]
pub(crate) struct Images {
    pub(crate) loaded: HashMap<String, Loaded>,
    pub(crate) drawn: crate::chat::images::Drawn,
    pub(crate) lightbox: Option<Lightbox>,
}

/// An image's box in the grid before its bytes arrive: as wide as the grid allows and as tall as its own shape says,
/// 16:10 when pocketd couldn't tell.
pub(crate) fn cell(f: &ItemFile, alone: bool) -> (f32, f32) {
    let w = if alone { 400. } else { 217. };
    let ratio = if f.width > 0 && f.height > 0 { f.height as f32 / f.width as f32 } else { 10. / 16. };
    (w, (w * if alone { ratio } else { 10. / 16. }).clamp(80., 400.))
}

/// File ids are each bot's own, so an image is known by both.
fn image_key(bot: &str, file_id: &str) -> String {
    format!("{bot}-{file_id}")
}

/// Where an image read back is kept to show: under Zoes' own home, by its file id with only safe characters.
fn cached(home: &Path, file_id: &str, name: &str) -> PathBuf {
    let id: String = file_id.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
    let ext = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("png");
    home.join("bot-images").join(format!("{id}.{ext}"))
}

impl Gallery for Desktop {
    fn lightbox(&mut self) -> &mut Option<Lightbox> {
        &mut self.bot_screens.chat.images.lightbox
    }

    fn image(&self, picture: &Picture, _: &App) -> Loaded {
        self.bot_screens.chat.images.loaded.get(&picture.url).cloned().unwrap_or(Loaded::Waiting)
    }

    fn thumb(&self, group: &SharedString, at: usize) -> Option<Bounds<Pixels>> {
        self.bot_screens.chat.images.drawn.borrow().get(&(group.clone(), at)).copied()
    }

    fn links(&self) -> bool {
        false
    }

    fn open_link(&mut self, _: String, _: &mut Window, _: &mut Context<Self>) {}
}

pub(super) fn pasted_files(item: &ClipboardItem) -> Option<Vec<DraftFile>> {
    let files: Vec<DraftFile> = if let Some(paths) = copied_files(item) {
        paths.paths().iter().cloned().map(DraftFile::Path).collect()
    } else if let Some(path) = item.text().map(|t| PathBuf::from(t.trim())).filter(|p| p.is_absolute() && p.is_file()) {
        vec![DraftFile::Path(path)]
    } else {
        vec![DraftFile::Image(std::sync::Arc::new(pasted_image(item)?))]
    };
    Some(files)
}
pub(super) fn read_files(files: Vec<DraftFile>) -> Result<Vec<(String, Vec<u8>)>, String> {
    let read = files
        .into_iter()
        .map(|f| match &f {
            DraftFile::Path(path) => read_capped(path).map(|bytes| (f.name(), bytes)),
            DraftFile::Image(image) => Ok((f.name(), image.bytes.clone())),
        })
        .collect::<std::io::Result<Vec<(String, Vec<u8>)>>>();
    match read {
        Ok(f) if f.iter().all(|(_, b)| b.len() <= MAX_BYTES) => Ok(f),
        Ok(_) => Err("Files over 20 MB can't be attached.".to_string()),
        Err(e) => Err(format!("Couldn't read the file: {e}")),
    }
}
impl Desktop {
    pub(super) fn put_chat_files(&self, bot: &str, files: Vec<(String, Vec<u8>)>) -> Vec<String> {
        files
            .iter()
            .map(|(name, bytes)| {
                let id = Outbox::bot_file_id();
                self.outbox.local.bot_attachment_put(bot, &id, name, bytes);
                id
            })
            .collect()
    }

    /// Bot `bot`'s image `file_id`'s state, asking pocketd for its bytes the first time it is drawn.
    pub(crate) fn bot_image(&mut self, bot: &str, file_id: &str) -> Loaded {
        let loaded = &mut self.bot_screens.chat.images.loaded;
        if let Some(l) = loaded.get(&image_key(bot, file_id)) {
            return l.clone();
        }
        loaded.insert(image_key(bot, file_id), Loaded::Waiting);
        self.outbox.local.bot_attachment(bot, file_id);
        Loaded::Waiting
    }

    /// A file pocketd sent back: kept to show when the chat asked for it as an image, else saved to Downloads.
    pub(crate) fn on_bot_attachment(&mut self, bot: &str, file_id: &str, name: String, data: Vec<u8>, cx: &mut Context<Self>) {
        let key = image_key(bot, file_id);
        if !matches!(self.bot_screens.chat.images.loaded.get(&key), Some(Loaded::Waiting)) {
            return self.save_bot_file(name, data, cx);
        }
        let path = cached(self.store.home(), &key, &name);
        let task = cx.background_spawn(async move { save_private(&data, &path).ok().and_then(|()| size_of(&path).map(|size| (path, size))) });
        cx.spawn(async move |this, cx| {
            let kept = task.await;
            this.update(cx, |this, cx| {
                let loaded = kept.map_or(Loaded::Failed, |(path, size)| Loaded::Ready(path, size));
                this.bot_screens.chat.images.loaded.insert(key, loaded);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A message's files: its images in a grid that opens the lightbox, then a chip for each other file.
    pub(super) fn bot_files(&mut self, bot: &str, id: &str, files: &[ItemFile], mine: bool, cx: &mut Context<Self>) -> Div {
        let images: Vec<&ItemFile> = files.iter().filter(|f| f.kind == "image").collect();
        let group = SharedString::from(format!("bot-images-{id}"));
        let pictures: Vec<Picture> = images.iter().map(|f| Picture { alt: f.name.clone(), url: image_key(bot, &f.file_id) }).collect();
        let alone = images.len() == 1;
        let drawn = self.bot_screens.chat.images.drawn.clone();
        let cells: Vec<Stateful<Div>> = images
            .iter()
            .enumerate()
            .map(|(at, f)| {
                let (w, h) = cell(f, alone);
                let shown = match self.bot_image(bot, &f.file_id) {
                    Loaded::Ready(path, _) => Some(img(path).size_full().object_fit(ObjectFit::Cover).into_any_element()),
                    Loaded::Failed => Some(div().size_full().flex().items_center().justify_center().child(icon("image", 18., TEXT_4)).into_any_element()),
                    Loaded::Waiting => None,
                };
                let (drawn, key) = (drawn.clone(), (group.clone(), at));
                let probe = canvas(move |b, _, _| _ = drawn.borrow_mut().insert(key.clone(), b), |_, _, _, _| {}).absolute().inset_0();
                let (g, p) = (group.clone(), pictures.clone());
                div()
                    .id(SharedString::from(format!("{id}-img-{at}")))
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(FILL_2)
                    .shadow(vec![ui::ring(HAIRLINE, 0.5)])
                    .cursor_pointer()
                    .children(shown)
                    .child(probe)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_lightbox(g.clone(), p.clone(), at, window, cx)))
            })
            .collect();
        let grid = (!cells.is_empty()).then(|| div().flex().flex_wrap().gap(px(6.)).max_w(px(440.)).when(mine, |d| d.justify_end()).children(cells));
        let others = files.iter().enumerate().filter(|(_, f)| f.kind != "image").map(|(i, f)| {
            let (b, file) = (bot.to_string(), f.file_id.clone());
            div()
                .id(SharedString::from(format!("{id}-file-{i}")))
                .max_w(px(300.))
                .h(px(40.))
                .pl(px(8.))
                .pr(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(12.))
                .bg(CARD)
                .shadow(vec![ui::ring(SEPARATOR_STRONG, 0.5)])
                .cursor_pointer()
                .hover(|s| s.bg(FILL_2))
                .child(icon("file", 15., TEXT_3))
                .child(div().min_w_0().truncate().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(f.name.clone()))
                .when(!file.is_empty(), |d| d.on_click(cx.listener(move |this, _: &ClickEvent, _, _| _ = this.outbox.local.bot_attachment(&b, &file))))
        });
        div().flex().flex_col().gap(px(8.)).when(mine, |d| d.items_end()).children(grid).children(others.collect::<Vec<_>>())
    }

    pub(super) fn bot_attach(&mut self, files: impl IntoIterator<Item = DraftFile>, cx: &mut Context<Self>) {
        let chat = &mut self.bot_screens.chat;
        for f in files {
            if !chat.attached.contains(&f) {
                chat.attached.push(f);
            }
        }
        cx.notify();
    }

    pub(super) fn bot_pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bot_screens.chat.menu = None;
        let bot = self.bot_screens.chat.showing.clone();
        self.pick_path(false, window, cx, move |this, paths, _, cx| {
            let files = paths.into_iter().map(DraftFile::Path);
            let chat = &mut this.bot_screens.chat;
            if chat.showing == bot {
                this.bot_attach(files, cx);
            } else {
                chat.drafts.entry(bot.clone()).or_default().files.extend(files);
            }
        });
    }

    /// For the composer's `on_paste`: copied files, a path or an image attach instead of pasting as text.
    pub(super) fn bot_pasted(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        let Some(files) = pasted_files(item) else { return false };
        self.bot_attach(files, cx);
        true
    }

    /// Reads the attached files off the UI thread, puts each to pocketd, then sends the message naming them.
    pub(super) fn bot_send_files(
        &mut self,
        agent: String,
        text: String,
        pending: String,
        reply: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = std::mem::take(&mut self.bot_screens.chat.attached);
        let Some(bot) = self.shown_bot() else { return };
        let kept = files.clone();
        let from = bot.id.clone();
        let read = cx.background_spawn(async move { read_files(files) });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| {
                let files = match read {
                    Ok(f) => f,
                    Err(why) => return this.unsend(&from, &pending, kept, why, window, cx),
                };
                let ids = this.put_chat_files(&bot.id, files);
                let queue = this.agents.holds_queue(&agent);
                this.outbox.prompt_bot(&agent, &text, queue, reply.as_ref().map(|(a, i)| (a.as_str(), i.as_str())), &ids);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A message whose files couldn't be read: its row goes, and its text and files come back to an empty composer.
    fn unsend(&mut self, bot: &str, pending: &str, files: Vec<DraftFile>, why: String, window: &mut Window, cx: &mut Context<Self>) {
        let chat = &mut self.bot_screens.chat;
        let draft = chat.drafts.get_mut(bot);
        let sent = match draft {
            Some(ref d) => &d.sent,
            None => &chat.sent,
        };
        let Some(i) = sent.iter().position(|e| e.id == pending) else { return self.fail(why, cx) };
        if let Some(draft) = draft {
            if let agents::bots::thread::Kind::Owner { text, .. } = draft.sent.remove(i).kind
                && draft.text.is_empty()
                && draft.files.is_empty()
            {
                draft.text = text;
                draft.files = files;
            }
            return self.fail(why, cx);
        }
        let agents::bots::thread::Kind::Owner { text, .. } = chat.sent.remove(i).kind else { unreachable!() };
        if chat.attached.is_empty() {
            chat.attached = files;
        }
        if chat.input.read(cx).value().is_empty() {
            chat.input.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        self.fail(why, cx);
    }

    /// The attached files over the composer, each with ✕.
    pub(super) fn bot_attached(&self, cx: &mut Context<Self>) -> Option<Div> {
        self.file_tray(&self.bot_screens.chat.attached, None, cx)
    }
    pub(super) fn file_tray(&self, files: &[DraftFile], task: Option<&str>, cx: &mut Context<Self>) -> Option<Div> {
        if files.is_empty() {
            return None;
        }
        let cards = files.iter().enumerate().map(|(i, f)| {
            let task = task.map(str::to_owned);
            let remove = crate::composer::file_card::remove_button(
                ("bot-attached-remove", i),
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(task) = &task {
                        this.remove_thread_file(task, i)
                    } else {
                        this.bot_screens.chat.attached.remove(i);
                    }
                    cx.notify();
                }),
            );
            match (f.preview(), f) {
                (Some(preview), _) => crate::composer::file_card::image_card(preview).child(remove).into_any_element(),
                (None, DraftFile::Path(path)) => {
                    div().relative().flex_none().child(crate::composer::file_card::file_card(("bot-attached-file", i), path)).child(remove).into_any_element()
                }
                (None, DraftFile::Image(_)) => div().into_any_element(),
            }
        });
        Some(div().px(px(8.)).pb(px(6.)).pt(px(4.)).flex().flex_wrap().gap(px(8.)).children(cards.collect::<Vec<_>>()))
    }
}

/// Whether a file a bot sent is an image the chat shows in its grid.
pub(super) fn shows_as_image(name: &str) -> bool {
    is_image(Path::new(name))
}

#[cfg(test)]
mod tests {
    use super::{cached, cell};
    use agents::ItemFile;

    fn image(width: u32, height: u32) -> ItemFile {
        ItemFile { file_id: "f1".into(), name: "a.png".into(), kind: "image".into(), width, height }
    }

    #[test]
    fn an_image_keeps_its_shape_alone_and_a_grid_cell_is_16_by_10_before_its_bytes_arrive() {
        assert_eq!(cell(&image(800, 400), true), (400., 200.));
        assert_eq!(cell(&image(0, 0), true), (400., 250.), "a size pocketd couldn't tell reads 16:10");
        assert_eq!(cell(&image(100, 1000), true), (400., 400.), "a tall one stops at 400");
        assert_eq!(cell(&image(800, 400), false).1, 217. * 10. / 16.);
    }

    #[test]
    fn a_kept_image_is_named_by_its_file_id_with_nothing_that_climbs_out() {
        let p = cached(std::path::Path::new("/home"), "../f1/..", "x.jpg");
        assert_eq!(p.parent().unwrap(), std::path::Path::new("/home/bot-images"));
        assert_eq!(p.file_name().unwrap(), "f1.jpg");
    }
}
