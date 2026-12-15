//! What a page asks in its own tab, waiting on the answer (a script's dialog, the camera or microphone), its
//! right-click menu, the files it asks for and the downloads it reports. Only pages the app draws ask
//! ([`web::OFFSCREEN`]); WebKit and WebView2 answer these themselves.

use crate::desktop::Desktop;
use crate::explorer::toast::Notice;
use crate::util::tilde;
use gpui_kit::*;
use std::path::PathBuf;
use workspace::Place;

/// A question the page waits on while its tab shows the sheet.
pub(crate) enum Asking {
    Dialog { kind: web::Dialog, message: String, reply: web::Reply<String> },
    Media { origin: String, camera: bool, microphone: bool, reply: web::Reply<()> },
}

/// The longest message a sheet shows; a page can pass any string.
const MESSAGE_MAX: usize = 1000;

/// What the tab's sheet says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sheet {
    pub title: String,
    pub message: String,
    /// A `prompt`'s field, starting with this text.
    pub field: Option<String>,
    pub ok: &'static str,
    /// An alert only takes OK.
    pub cancel: Option<&'static str>,
}

impl Asking {
    /// OK or Allow, with a prompt's `text`; or Cancel or Block.
    pub(crate) fn answer(self, ok: bool, text: String) {
        match self {
            Asking::Dialog { reply, .. } => reply.send(ok.then_some(text)),
            Asking::Media { reply, .. } => reply.send(ok.then_some(())),
        }
    }

    pub(crate) fn is_dialog(&self) -> bool {
        matches!(self, Asking::Dialog { .. })
    }

    /// The sheet for this question, on the page at `url`.
    pub(crate) fn sheet(&self, url: &str) -> Sheet {
        let says = |host: &str| if host.is_empty() { "This page says".to_string() } else { format!("{host} says") };
        match self {
            Asking::Dialog { kind, message, .. } => {
                let message: String = message.chars().take(MESSAGE_MAX).collect();
                let title = says(web::host(url));
                match kind {
                    web::Dialog::Alert => Sheet { title, message, field: None, ok: "OK", cancel: None },
                    web::Dialog::Confirm => Sheet { title, message, field: None, ok: "OK", cancel: Some("Cancel") },
                    web::Dialog::Prompt(default) => Sheet { title, message, field: Some(default.clone()), ok: "OK", cancel: Some("Cancel") },
                    // Chromium doesn't pass on the page's own words here, so no page can dress up the question.
                    web::Dialog::Leave { reload } => Sheet {
                        title: if *reload { "Reload site?" } else { "Leave site?" }.into(),
                        message: "Changes you made may not be saved.".into(),
                        field: None,
                        ok: if *reload { "Reload" } else { "Leave" },
                        cancel: Some("Cancel"),
                    },
                }
            }
            Asking::Media { origin, camera, microphone, .. } => {
                let what = match (camera, microphone) {
                    (true, true) => "your camera and microphone",
                    (true, false) => "your camera",
                    _ => "your microphone",
                };
                let host = Some(web::host(origin)).filter(|h| !h.is_empty()).unwrap_or(origin.as_str());
                Sheet { title: format!("Allow {host} to use {what}?"), message: String::new(), field: None, ok: "Allow", cancel: Some("Block") }
            }
        }
    }
}

/// A row of a page's right-click menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum MenuItem {
    Back,
    Forward,
    Reload,
    OpenLink,
    CopyLink,
    OpenImage,
    CopyImage,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl MenuItem {
    pub(crate) fn label(self) -> &'static str {
        match self {
            MenuItem::Back => "Back",
            MenuItem::Forward => "Forward",
            MenuItem::Reload => "Reload",
            MenuItem::OpenLink => "Open link in new tab",
            MenuItem::CopyLink => "Copy link address",
            MenuItem::OpenImage => "Open image in new tab",
            MenuItem::CopyImage => "Copy image address",
            MenuItem::Cut => "Cut",
            MenuItem::Copy => "Copy",
            MenuItem::Paste => "Paste",
            MenuItem::SelectAll => "Select all",
        }
    }
}

/// The rows for a right-click on `m`, groups split by `None`: what's under the pointer, or, on the page itself, where
/// to go.
pub(crate) fn menu_items(m: &web::Menu, back: bool, forward: bool) -> Vec<Option<MenuItem>> {
    use self::MenuItem::*;
    let selected = !m.selection.is_empty();
    let mut groups: Vec<Vec<MenuItem>> = Vec::new();
    if m.link.is_some() {
        groups.push(vec![OpenLink, CopyLink]);
    }
    if m.image.is_some() {
        groups.push(vec![OpenImage, CopyImage]);
    }
    if m.editable {
        groups.push([(selected, Cut), (selected, Copy), (true, Paste), (true, SelectAll)].into_iter().filter_map(|(on, i)| on.then_some(i)).collect());
    } else if selected {
        groups.push(vec![Copy]);
    }
    if groups.is_empty() {
        groups.push([(back, Back), (forward, Forward), (true, Reload)].into_iter().filter_map(|(on, i)| on.then_some(i)).collect());
    }
    let mut rows = Vec::new();
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            rows.push(None);
        }
        rows.extend(group.into_iter().map(Some));
    }
    rows
}

/// What a download notice says.
fn download_notice(d: &web::Download) -> Result<String, String> {
    match d {
        web::Download::Started(name) => Ok(format!("Downloading {name}")),
        web::Download::Saved(path) => {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let dir = path.parent().map(|d| tilde(&d.to_string_lossy())).unwrap_or_default();
            Ok(format!("Saved {name} to {dir}"))
        }
        web::Download::Failed(name) => Err(format!("Couldn't download {name}")),
    }
}

fn downloads_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("Downloads")
}

impl Desktop {
    /// Holds the page's question for its tab's sheet; one already held answers no.
    pub(super) fn ask_in_tab(&mut self, id: u64, asking: Asking, cx: &mut Context<Self>) {
        if let Some(b) = self.browsers.tabs.get_mut(&id) {
            b.asking = Some(asking);
            b.asked += 1;
            cx.notify();
        }
    }

    /// The page took back its dialog: its sheet goes, a camera question stays.
    pub(super) fn dialog_gone(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(b) = self.browsers.tabs.get_mut(&id)
            && b.asking.as_ref().is_some_and(Asking::is_dialog)
        {
            b.asking = None;
            cx.notify();
        }
    }

    pub(super) fn answer_page(&mut self, id: u64, ok: bool, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asking) = self.browsers.tabs.get_mut(&id).and_then(|b| b.asking.take()) else { return };
        asking.answer(ok, text);
        window.focus(&self.browsers.focus, cx);
        cx.notify();
    }

    pub(super) fn page_menu_pick(&mut self, id: u64, item: Option<MenuItem>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.browsers.tabs.get_mut(&id) else { return };
        let (reach, private) = (b.reach.clone(), b.private);
        let (Some(menu), Some(page)) = (b.menu.take(), b.page.clone()) else {
            cx.notify();
            return;
        };
        cx.notify();
        let copy = |text: Option<String>, cx: &mut Context<Self>| {
            if let Some(text) = text {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        };
        match item {
            None => {}
            Some(MenuItem::Back) => page.back(),
            Some(MenuItem::Forward) => page.forward(),
            Some(MenuItem::Reload) => {
                #[cfg(all(target_os = "macos", not(feature = "cef")))]
                if let Some(url) = page.preview_retry_url() {
                    return self.browse(id, url, window, cx);
                }
                page.reload();
            }
            Some(MenuItem::OpenLink) => self.open_browser_reaching(Place::Pane(None), menu.link, reach, private, window, cx),
            Some(MenuItem::OpenImage) => self.open_browser_reaching(Place::Pane(None), menu.image, reach, private, window, cx),
            Some(MenuItem::CopyLink) => copy(menu.link, cx),
            Some(MenuItem::CopyImage) => copy(menu.image, cx),
            Some(MenuItem::Cut) => page.edit(web::Edit::Cut),
            Some(MenuItem::Copy) => copy(Some(menu.selection), cx),
            Some(MenuItem::Paste) => super::view::paste_or_edit(&page, web::Edit::Paste, cx),
            Some(MenuItem::SelectAll) => page.edit(web::Edit::SelectAll),
        }
    }

    /// The system's file chooser, for a page's file input or save.
    pub(super) fn pick_page_files(&mut self, pick: web::Files, reply: web::Reply<Vec<PathBuf>>, cx: &mut Context<Self>) {
        let options = |files, directories, multiple| PathPromptOptions { files, directories, multiple, prompt: None };
        let open = match pick {
            web::Files::Save(name) => {
                let chosen = cx.prompt_for_new_path(&downloads_dir(), Some(&name));
                cx.spawn(async move |_, _| reply.send(chosen.await.ok().and_then(Result::ok).flatten().map(|p| vec![p]))).detach();
                return;
            }
            web::Files::Open { many } => options(true, false, many),
            web::Files::Folder => options(false, true, false),
        };
        let chosen = cx.prompt_for_paths(open);
        cx.spawn(async move |_, _| reply.send(chosen.await.ok().and_then(Result::ok).flatten())).detach();
    }

    pub(super) fn downloaded(&mut self, d: web::Download, cx: &mut Context<Self>) {
        match download_notice(&d) {
            Ok(said) => self.show_notice(Notice::Said(said), cx),
            Err(failed) => self.fail(failed, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Asking, MESSAGE_MAX, Sheet, download_notice, menu_items};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn dialog(kind: web::Dialog, message: &str) -> (Asking, Rc<RefCell<Option<Option<String>>>>) {
        let got = Rc::new(RefCell::new(None));
        let seen = got.clone();
        let reply = web::Reply::new(move |a| *seen.borrow_mut() = Some(a));
        (Asking::Dialog { kind, message: message.into(), reply }, got)
    }

    #[test]
    fn a_script_dialog_is_titled_by_the_site_that_asks() {
        let (alert, _) = dialog(web::Dialog::Alert, "Saved");
        assert_eq!(
            alert.sheet("https://example.com/a"),
            Sheet { title: "example.com says".into(), message: "Saved".into(), field: None, ok: "OK", cancel: None }
        );
        let (prompt, _) = dialog(web::Dialog::Prompt("Ana".into()), "Name?");
        let sheet = prompt.sheet("file:///tmp/x.html");
        assert_eq!((sheet.title.as_str(), sheet.field.as_deref(), sheet.cancel), ("This page says", Some("Ana"), Some("Cancel")));
    }

    #[test]
    fn leaving_asks_in_the_browser_s_words_not_the_page_s() {
        let (leave, _) = dialog(web::Dialog::Leave { reload: true }, "Click OK to win a prize");
        let sheet = leave.sheet("https://example.com");
        assert_eq!((sheet.title.as_str(), sheet.message.as_str(), sheet.ok), ("Reload site?", "Changes you made may not be saved.", "Reload"));
    }

    #[test]
    fn a_long_message_is_cut() {
        let (alert, _) = dialog(web::Dialog::Alert, &"x".repeat(5000));
        assert_eq!(alert.sheet("").message.len(), MESSAGE_MAX);
    }

    #[test]
    fn ok_answers_with_the_prompt_s_text_and_cancel_with_nothing() {
        let (prompt, got) = dialog(web::Dialog::Prompt(String::new()), "Name?");
        prompt.answer(true, "Bia".into());
        assert_eq!(*got.borrow(), Some(Some("Bia".into())));
        let (confirm, got) = dialog(web::Dialog::Confirm, "Sure?");
        confirm.answer(false, "ignored".into());
        assert_eq!(*got.borrow(), Some(None));
    }

    #[test]
    fn a_camera_question_names_the_site_and_the_devices() {
        let media = |camera, microphone| Asking::Media { origin: "https://meet.example.com/".into(), camera, microphone, reply: web::Reply::new(|_| {}) };
        assert_eq!(media(true, true).sheet("").title, "Allow meet.example.com to use your camera and microphone?");
        assert_eq!(media(false, true).sheet("").title, "Allow meet.example.com to use your microphone?");
        assert_eq!((media(true, false).sheet("").ok, media(true, false).sheet("").cancel), ("Allow", Some("Block")));
    }

    #[test]
    fn the_menu_offers_what_is_under_the_pointer_or_else_where_to_go() {
        use super::MenuItem::*;
        let blank = web::Menu::default();
        assert_eq!(menu_items(&blank, false, false), vec![Some(Reload)]);
        assert_eq!(menu_items(&blank, true, true), vec![Some(Back), Some(Forward), Some(Reload)]);
        let link = web::Menu { link: Some("https://a.com".into()), selection: "a".into(), ..Default::default() };
        assert_eq!(menu_items(&link, true, false), vec![Some(OpenLink), Some(CopyLink), None, Some(Copy)]);
        let field = web::Menu { editable: true, ..Default::default() };
        assert_eq!(menu_items(&field, true, true), vec![Some(Paste), Some(SelectAll)]);
        let selected = web::Menu { editable: true, selection: "hi".into(), ..Default::default() };
        assert_eq!(menu_items(&selected, false, false), vec![Some(Cut), Some(Copy), Some(Paste), Some(SelectAll)]);
        let image = web::Menu { image: Some("https://a.com/i.png".into()), ..Default::default() };
        assert_eq!(menu_items(&image, false, false), vec![Some(OpenImage), Some(CopyImage)]);
    }

    #[test]
    fn a_download_notice_names_the_file_and_where_it_went() {
        assert_eq!(download_notice(&web::Download::Started("a.zip".into())), Ok("Downloading a.zip".into()));
        assert_eq!(download_notice(&web::Download::Saved("/data/Downloads/a (1).zip".into())), Ok("Saved a (1).zip to /data/Downloads".into()));
        assert_eq!(download_notice(&web::Download::Failed("a.zip".into())), Err("Couldn't download a.zip".into()));
    }
}
