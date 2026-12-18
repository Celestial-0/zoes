//! CEF's callbacks for a page: its pictures, title, address, loads, cursor, the windows and links it opens, the
//! messages its script posts, and what it asks the app (dialogs, files, downloads, its right-click menu, the camera
//! and microphone). All run on the main thread, inside [`super::pump`]; so do the replies, from the app's loop.

use super::super::{control::origin, opens_here};
use super::Shared;
use super::engine::{COPIED, IPC};
use std::time::Duration;

/// How long after the user's last press or key a frame's copy still counts as theirs.
const COPY_WINDOW: Duration = Duration::from_secs(2);
use crate::{Cursor, Event, Reply};
use cef::*;
use std::os::raw::c_int;
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(target_os = "linux")]
use super::dmabuf::import;

/// GPUI draws with Metal on macOS, so pages there never share frames ([`super::engine::gpu`] is `None`).
#[cfg(target_os = "macos")]
unsafe fn import(_: &AcceleratedPaintInfo, _: &wgpu::Device, _: &wgpu::Queue) -> Result<wgpu::Texture, String> {
    Err("frames come as pixels on macOS".into())
}

#[cfg(target_os = "linux")]
type NativeCursor = std::os::raw::c_ulong;
#[cfg(target_os = "macos")]
type NativeCursor = *mut u8;

pub(super) fn client(shared: Rc<Shared>) -> Client {
    Handlers::new(
        Paint::new(shared.clone()),
        Display::new(shared.clone()),
        Loads::new(shared.clone()),
        Opens::new(shared.clone()),
        Links::new(shared.clone()),
        shared,
    )
}

fn text(s: Option<&CefString>) -> String {
    s.map(|s| s.to_string()).unwrap_or_default()
}

fn url_of(browser: Option<&mut Browser>) -> String {
    browser.and_then(|b| b.main_frame()).map(|f| CefString::from(&f.url()).to_string()).unwrap_or_default()
}

wrap_client! {
    struct Handlers {
        paint: RenderHandler,
        display: DisplayHandler,
        loads: LoadHandler,
        opens: LifeSpanHandler,
        links: RequestHandler,
        // For the handlers of what a page asks, made when CEF asks for them: rarely, unlike those above.
        shared: Rc<Shared>,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.paint.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.display.clone())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(self.loads.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.opens.clone())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.links.clone())
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(Dialogs::new(self.shared.clone()))
        }

        fn dialog_handler(&self) -> Option<DialogHandler> {
            Some(FileDialogs::new(self.shared.clone()))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(Downloads::new(self.shared.clone()))
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(Menus::new(self.shared.clone()))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(Permissions::new(self.shared.clone()))
        }
    }
}

wrap_render_handler! {
    struct Paint {
        shared: Rc<Shared>,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let (w, h) = self.shared.size.get();
                (rect.x, rect.y, rect.width, rect.height) = (0, 0, w.round() as _, h.round() as _);
            }
        }

        fn screen_info(&self, _browser: Option<&mut Browser>, screen_info: Option<&mut ScreenInfo>) -> c_int {
            let Some(info) = screen_info else { return 0 };
            info.device_scale_factor = self.shared.scale.get();
            1
        }

        fn on_popup_show(&self, browser: Option<&mut Browser>, show: c_int) {
            if show != 0 {
                // The page's picture is kept only while a popup is open; ask for it again to draw the popup over.
                if let Some(host) = browser.and_then(|b| b.host()) {
                    host.invalidate(PaintElementType::VIEW);
                }
                return;
            }
            self.shared.popup_at.set(None);
            self.shared.popup.take();
            if self.shared.popup_texture.take().is_some() {
                (self.shared.sink)(Event::Painted);
            }
            if let Some(view) = self.shared.view.take() {
                self.shared.show(view);
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            self.shared.popup_at.set(rect.map(|r| (r.x, r.y)));
        }

        fn on_accelerated_paint(&self, _browser: Option<&mut Browser>, type_: PaintElementType, _dirty_rects: Option<&[Rect]>, info: Option<&AcceleratedPaintInfo>) {
            let shared = &self.shared;
            let (Some(info), Some((device, queue))) = (info, shared.gpu.borrow().clone()) else { return };
            // SAFETY: called inside CEF's callback for this frame, which keeps the DMA-BUF valid until it returns; the
            // device is the app's, and the import waits for its copy to finish.
            match unsafe { import(info, &device, &queue) } {
                Ok(texture) => shared.show_texture(type_ == PaintElementType::POPUP, super::Texture { texture, device }),
                Err(e) => {
                    eprintln!("chromium: a frame didn't reach the app's GPU ({e}); pages draw through memory from now on");
                    super::engine::NO_TEXTURES.set(true);
                    shared.failed.set(true);
                    (shared.sink)(Event::Painted);
                }
            }
        }

        fn on_paint(
            &self,
            browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: c_int,
            height: c_int,
        ) {
            if buffer.is_null() || width <= 0 || height <= 0 {
                return;
            }
            let len = width as usize * height as usize * 4;
            // SAFETY: CEF keeps `buffer`, width × height BGRA pixels, valid for this call.
            let bgra = unsafe { std::slice::from_raw_parts(buffer, len) }.to_vec();
            let frame = crate::Frame { width: width as u32, height: height as u32, bgra };
            let shared = &self.shared;
            if type_ == PaintElementType::POPUP {
                *shared.popup.borrow_mut() = Some(frame);
                if shared.view.borrow().is_some() {
                    shared.show_with_popup();
                } else if let Some(host) = browser.and_then(|b| b.host()) {
                    host.invalidate(PaintElementType::VIEW);
                }
            } else if shared.popup_at.get().is_some() {
                *shared.view.borrow_mut() = Some(frame);
                shared.show_with_popup();
            } else {
                shared.view.take();
                shared.show(frame);
            }
        }
    }
}

wrap_display_handler! {
    struct Display {
        shared: Rc<Shared>,
    }

    impl DisplayHandler {
        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            (self.shared.sink)(Event::Title(title.map(|t| t.to_string()).unwrap_or_default()));
        }

        /// Fires for loads and for the page moving its own history (`pushState`, `#hash`), which wry reports as `Moved`.
        fn on_address_change(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>) {
            if frame.is_some_and(|f| f.is_main() != 0) {
                if origin(&text(url)).is_some() {
                    self.shared.control.navigation.moved();
                }
                (self.shared.sink)(Event::Moved);
            }
        }

        fn on_cursor_change(&self, _browser: Option<&mut Browser>, _cursor: NativeCursor, type_: CursorType, _custom_cursor_info: Option<&CursorInfo>) -> c_int {
            let cursor = cursor_of(type_);
            if self.shared.cursor.replace(cursor) != cursor {
                // Nothing else redraws the app for a pointer that changed over a still page.
                (self.shared.sink)(Event::Painted);
            }
            1
        }

        fn on_console_message(&self, _browser: Option<&mut Browser>, _level: LogSeverity, message: Option<&CefString>, _source: Option<&CefString>, _line: c_int) -> c_int {
            let Some(message) = message.map(|m| m.to_string()) else { return 0 };
            if let Some(text) = message.strip_prefix(COPIED) {
                // Only a copy the user just made: any script can log this, and the clipboard isn't the page's to fill.
                if self.shared.touched.get().is_some_and(|t| t.elapsed() < COPY_WINDOW) {
                    (self.shared.sink)(Event::Copied(text.to_string()));
                }
                return 1;
            }
            let Some(body) = message.strip_prefix(IPC) else {
                self.shared.control.log(_level, &message, _line);
                return 0
            };
            (self.shared.sink)(crate::pick::event(body).unwrap_or_else(|| Event::Posted(body.to_string())));
            1
        }
    }
}

fn cursor_of(t: CursorType) -> Cursor {
    if t == CursorType::HAND {
        Cursor::Hand
    } else if t == CursorType::IBEAM || t == CursorType::VERTICALTEXT {
        Cursor::Text
    } else if t == CursorType::CROSS {
        Cursor::Crosshair
    } else if t == CursorType::COLUMNRESIZE || t == CursorType::EASTWESTRESIZE || t == CursorType::EASTRESIZE || t == CursorType::WESTRESIZE {
        Cursor::ResizeColumn
    } else if t == CursorType::ROWRESIZE || t == CursorType::NORTHSOUTHRESIZE || t == CursorType::NORTHRESIZE || t == CursorType::SOUTHRESIZE {
        Cursor::ResizeRow
    } else if t == CursorType::NOTALLOWED || t == CursorType::NODROP {
        Cursor::NotAllowed
    } else if t == CursorType::GRAB {
        Cursor::Grab
    } else if t == CursorType::GRABBING {
        Cursor::Grabbing
    } else {
        Cursor::Arrow
    }
}

wrap_load_handler! {
    struct Loads {
        shared: Rc<Shared>,
    }

    impl LoadHandler {
        /// Fires once a page commits, and never for the page before moving its own history.
        fn on_load_start(&self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _transition_type: TransitionType) {
            let Some(frame) = frame.filter(|f| f.is_main() != 0) else { return };
            // Not the blank page the tab opens on.
            let url = CefString::from(&frame.url()).to_string();
            if origin(&url).is_some() {
                self.shared.control.steer.arrive(&url);
                self.shared.control.navigation.commit();
            }
        }

        fn on_loading_state_change(&self, browser: Option<&mut Browser>, is_loading: c_int, can_go_back: c_int, can_go_forward: c_int) {
            self.shared.history.set((can_go_back != 0, can_go_forward != 0));
            let url = url_of(browser);
            (self.shared.sink)(if is_loading != 0 { Event::Started(url) } else { Event::Finished(url) });
        }

        fn on_load_error(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _error_code: Errorcode,
            _error_text: Option<&CefString>,
            _failed_url: Option<&CefString>,
        ) {
            if frame.is_some_and(|f| f.is_main() != 0) {
                self.shared.control.steer.stay();
                self.shared.control.navigation.fail();
            }
        }
    }
}

wrap_life_span_handler! {
    struct Opens {
        shared: Rc<Shared>,
    }

    impl LifeSpanHandler {
        /// A link or script asking for a window of its own: the app opens a tab instead. An agent's tab goes there
        /// itself, so the agent and the user stay on one page.
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            user_gesture: c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            let steer = &self.shared.control.steer;
            if steer.active() {
                // Without a press behind it, it's a pop-up.
                if user_gesture != 0 && steer.allows(&url) && let Some(frame) = browser.and_then(|b| b.main_frame()) {
                    steer.open(&url);
                    frame.load_url(Some(&url.as_str().into()));
                }
                return 1;
            }
            if !url.is_empty() {
                (self.shared.sink)(if opens_here(&url) { Event::Open(url) } else { Event::External(url) });
            }
            1
        }
    }
}

wrap_request_handler! {
    struct Links {
        shared: Rc<Shared>,
    }

    impl RequestHandler {
        /// A link to a scheme another app handles goes to the app to confirm, rather than Chromium launching it.
        fn on_before_browse(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, request: Option<&mut Request>, _user_gesture: c_int, _is_redirect: c_int) -> c_int {
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            if _frame.is_some_and(|f| f.is_main() != 0) {
                self.shared.control.navigation.begin();
                if !self.shared.control.steer.allows(&url) {
                    return 1;
                }
            }
            if opens_here(&url) {
                return 0;
            }
            (self.shared.sink)(Event::External(url));
            1
        }

        /// A middle or ⌘-click on a link.
        fn on_open_urlfrom_tab(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, target_url: Option<&CefString>, _target_disposition: WindowOpenDisposition, _user_gesture: c_int) -> c_int {
            let url = target_url.map(|u| u.to_string()).unwrap_or_default();
            (self.shared.sink)(if opens_here(&url) { Event::Open(url) } else { Event::External(url) });
            1
        }
    }
}

wrap_jsdialog_handler! {
    struct Dialogs {
        shared: Rc<Shared>,
    }

    impl JsdialogHandler {
        /// Without a window of its own, Chromium can't show these: it would cancel them. The app asks in the tab instead.
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress_message: Option<&mut c_int>,
        ) -> c_int {
            let Some(callback) = callback.map(|c| c.clone()) else { return 0 };
            let kind = if dialog_type == JsdialogType::ALERT {
                crate::Dialog::Alert
            } else if dialog_type == JsdialogType::CONFIRM {
                crate::Dialog::Confirm
            } else if dialog_type == JsdialogType::PROMPT {
                crate::Dialog::Prompt(text(default_prompt_text))
            } else {
                return 0;
            };
            let reply = Reply::new(move |answer: Option<String>| callback.cont(answer.is_some() as _, answer.as_deref().map(CefString::from).as_ref()));
            (self.shared.sink)(Event::Dialog { kind, message: text(message_text), reply });
            1
        }

        fn on_before_unload_dialog(&self, _browser: Option<&mut Browser>, message_text: Option<&CefString>, is_reload: c_int, callback: Option<&mut JsdialogCallback>) -> c_int {
            let Some(callback) = callback.map(|c| c.clone()) else { return 0 };
            let reply = Reply::new(move |answer: Option<String>| callback.cont(answer.is_some() as _, None));
            (self.shared.sink)(Event::Dialog { kind: crate::Dialog::Leave { reload: is_reload != 0 }, message: text(message_text), reply });
            1
        }

        fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
            (self.shared.sink)(Event::DialogGone);
        }
    }
}

wrap_dialog_handler! {
    struct FileDialogs {
        shared: Rc<Shared>,
    }

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            mode: FileDialogMode,
            _title: Option<&CefString>,
            default_file_path: Option<&CefString>,
            _accept_filters: Option<&mut CefStringList>,
            _accept_extensions: Option<&mut CefStringList>,
            _accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> c_int {
            let Some(callback) = callback.map(|c| c.clone()) else { return 0 };
            let pick = if mode == FileDialogMode::OPEN_MULTIPLE {
                crate::Files::Open { many: true }
            } else if mode == FileDialogMode::OPEN_FOLDER {
                crate::Files::Folder
            } else if mode == FileDialogMode::SAVE {
                crate::Files::Save(crate::download_name(&text(default_file_path)))
            } else {
                crate::Files::Open { many: false }
            };
            let reply = Reply::new(move |paths: Option<Vec<PathBuf>>| match paths {
                Some(paths) if !paths.is_empty() => {
                    let mut list = CefStringList::new();
                    for path in &paths {
                        list.append(&path.to_string_lossy());
                    }
                    callback.cont(Some(&mut list));
                }
                _ => callback.cancel(),
            });
            (self.shared.sink)(Event::Files { pick, reply });
            1
        }
    }
}

/// Where downloads go: the user's Downloads folder.
fn downloads_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_DOWNLOAD_DIR").filter(|d| !d.is_empty()) {
        return dir.into();
    }
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Downloads")
}

wrap_download_handler! {
    struct Downloads {
        shared: Rc<Shared>,
    }

    impl DownloadHandler {
        /// Chromium would ask where to save in a window it doesn't have, and drop the file: each goes straight to
        /// Downloads, numbered beside one of the same name, and the app says when it lands.
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _request_method: Option<&CefString>) -> c_int {
            self.shared.downloads.get().into()
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> c_int {
            let (Some(item), Some(callback)) = (download_item, callback) else { return 0 };
            let dir = downloads_dir();
            let _ = std::fs::create_dir_all(&dir);
            let name = crate::download_name(&text(suggested_name));
            let path = {
                let saving = self.shared.saving.borrow();
                crate::free_path(&dir, &name, |p| p.exists() || saving.values().any(|s| s == p))
            };
            self.shared.saving.borrow_mut().insert(item.id(), path.clone());
            callback.cont(Some(&path.to_string_lossy().as_ref().into()), 0);
            (self.shared.sink)(Event::Download(crate::Download::Started(name)));
            1
        }

        fn on_download_updated(&self, _browser: Option<&mut Browser>, download_item: Option<&mut DownloadItem>, _callback: Option<&mut DownloadItemCallback>) {
            let Some(item) = download_item else { return };
            let (done, failed) = (item.is_complete() != 0, item.is_canceled() != 0 || item.is_interrupted() != 0);
            if !done && !failed {
                return;
            }
            // Each ends once: later updates of an ended download say nothing new.
            let Some(path) = self.shared.saving.borrow_mut().remove(&item.id()) else { return };
            let ended = if done {
                crate::Download::Saved(path)
            } else {
                crate::Download::Failed(path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            };
            (self.shared.sink)(Event::Download(ended));
        }
    }
}

fn non_empty(s: CefStringUserfree) -> Option<String> {
    Some(CefString::from(&s).to_string()).filter(|s| !s.is_empty())
}

wrap_context_menu_handler! {
    struct Menus {
        shared: Rc<Shared>,
    }

    impl ContextMenuHandler {
        /// Chromium's menu needs a window of its own; the app draws its own from what the click landed on.
        fn run_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            _model: Option<&mut MenuModel>,
            callback: Option<&mut RunContextMenuCallback>,
        ) -> c_int {
            if let Some(callback) = callback {
                callback.cancel();
            }
            let Some(p) = params else { return 1 };
            let image = (p.media_type() == ContextMenuMediaType::IMAGE).then(|| non_empty(p.source_url())).flatten();
            let menu = crate::Menu {
                x: p.xcoord() as f32,
                y: p.ycoord() as f32,
                link: non_empty(p.link_url()),
                image,
                selection: non_empty(p.selection_text()).unwrap_or_default(),
                editable: p.is_editable() != 0,
            };
            (self.shared.sink)(Event::Menu(menu));
            1
        }
    }
}

wrap_permission_handler! {
    struct Permissions {
        shared: Rc<Shared>,
    }

    impl PermissionHandler {
        /// The camera and microphone, asked of the user in the tab; sharing the screen isn't offered.
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> c_int {
            let Some(callback) = callback.map(|c| c.clone()) else { return 0 };
            let (mic, cam) = (MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE.get_raw(), MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE.get_raw());
            let devices = requested_permissions & (mic | cam);
            if devices == 0 || devices != requested_permissions {
                callback.cancel();
                return 1;
            }
            let reply = Reply::new(move |allow: Option<()>| match allow {
                Some(()) => callback.cont(devices),
                None => callback.cancel(),
            });
            let origin = text(requesting_origin);
            (self.shared.sink)(Event::Media { origin, camera: devices & cam != 0, microphone: devices & mic != 0, reply });
            1
        }
    }
}
