//! The apps someone put on the device, under the Apps tab: open, close or remove one, or put another on it.

use super::{Load, heading, note, row, section, soft_button};
use ::device::api::{self, App};
use ::device::apps::{Act, act, install, installed, is_app};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::{Path, PathBuf};
use std::time::Duration;
use theme::*;

const LOOK_EVERY: Duration = Duration::from_secs(3);

pub(super) struct Apps {
    page: String,
    device: api::Info,
    list: Load<Vec<App>>,
    work: Work,
    _look: Task<()>,
}

/// What is being done to the apps, one thing at a time, and how the last one went.
#[derive(Default)]
struct Work {
    /// "Installing Shop.apk…"
    doing: Option<String>,
    failed: Option<String>,
    /// The app whose removal waits for a second press.
    asks: Option<String>,
}

impl Work {
    /// Takes up one more thing; false while another is being done.
    fn start(&mut self, what: String) -> bool {
        if self.doing.is_some() {
            return false;
        }
        *self = Work { doing: Some(what), ..Default::default() };
        true
    }

    fn ended(&mut self, how: Result<(), String>) {
        *self = Work { failed: how.err(), ..Default::default() };
    }
}

fn doing(act: Act, name: &str) -> String {
    match act {
        Act::Open => format!("Opening {name}…"),
        Act::Close => format!("Closing {name}…"),
        Act::Remove => format!("Removing {name}…"),
    }
}

/// What a device takes, for someone who has only its name.
fn takes(device: &api::Info) -> &'static str {
    if device.platform == "android" { "an .apk" } else { "a .app built for the simulator" }
}

/// Why a file can't go on the device, told before it is sent there.
fn refused(device: &api::Info, path: &Path) -> Option<String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let fits = is_app(path) && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk")) == (device.platform == "android");
    (!fits).then(|| format!("{name} can't go on {}: it takes {}.", device.name, takes(device)))
}

impl Apps {
    pub(super) fn new(page: String, device: api::Info, cx: &mut Context<Self>) -> Self {
        let (at, id) = (page.clone(), device.id.clone());
        let _look = cx.spawn(async move |this, cx| {
            loop {
                let (at, id) = (at.clone(), id.clone());
                let list = cx.background_executor().spawn(async move { installed(&at, &id) }).await;
                if this.update(cx, |a, cx| a.listed(list, cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(LOOK_EVERY).await;
            }
        });
        Self { page, device, list: Load::Waiting, work: Work::default(), _look }
    }

    fn listed(&mut self, list: Result<Vec<App>, String>, cx: &mut Context<Self>) {
        match (list, &self.list) {
            (Ok(new), Load::Ready(old)) if new == *old => return,
            (Ok(new), _) => self.list = Load::Ready(new),
            // One missed answer doesn't take the list away.
            (Err(_), Load::Ready(_)) => return,
            (Err(why), _) => self.list = Load::Failed(why),
        }
        cx.notify();
    }

    /// Does `what` off the UI thread, then reads the apps again.
    fn run(&mut self, what: String, job: impl FnOnce(&str, &str) -> Result<(), String> + Send + 'static, cx: &mut Context<Self>) {
        if !self.work.start(what) {
            return;
        }
        cx.notify();
        let (page, id) = (self.page.clone(), self.device.id.clone());
        cx.spawn(async move |this, cx| {
            let (done, list) = cx.background_executor().spawn(async move { (job(&page, &id), installed(&page, &id)) }).await;
            this.update(cx, |a, cx| {
                a.work.ended(done);
                a.listed(list, cx);
                cx.notify();
            })
        })
        .detach();
    }

    fn act(&mut self, what: Act, app: &App, cx: &mut Context<Self>) {
        let id = app.id.clone();
        self.run(doing(what, &app.name), move |page, device| act(page, device, &id, what), cx);
    }

    pub(super) fn install(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Some(why) = refused(&self.device, &path) {
            if self.work.doing.is_none() {
                self.work.ended(Err(why));
                cx.notify();
            }
            return;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.run(
            format!("Installing {name}…"),
            move |page, device| {
                let app = install(page, device, &path)?;
                act(page, device, &app, Act::Open).map_err(|why| format!("It is installed, but didn't open: {why}"))
            },
            cx,
        );
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An .app is a folder, which only a Mac shows as one file.
        let folder = self.device.platform != "android" && !cfg!(target_os = "macos");
        let picked = cx.prompt_for_paths(PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt: Some("Install".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            _ = this.update(cx, |a, cx| a.install(path, cx));
        })
        .detach();
    }

    fn app_row(&self, i: usize, app: &App, cx: &mut Context<Self>) -> AnyElement {
        if self.work.asks.as_ref() == Some(&app.id) {
            let gone = app.clone();
            return row(i == 0)
                .child(div().flex_1().min_w_0().child(format!("Remove {} and its data?", app.name)))
                .child(soft_button("app-keep", "Cancel").on_click(cx.listener(|a, _: &ClickEvent, _, cx| {
                    a.work.asks = None;
                    cx.notify();
                })))
                .child(
                    soft_button("app-remove", "Remove")
                        .text_color(FAILED_TEXT)
                        .on_click(cx.listener(move |a, _: &ClickEvent, _, cx| a.act(Act::Remove, &gone, cx))),
                )
                .into_any_element();
        }
        let runs = app.pid > 0;
        let (pressed, asked) = (app.clone(), app.id.clone());
        let (what, label) = if runs { (Act::Close, "Close") } else { (Act::Open, "Open") };
        row(i == 0)
            .child(div().size(px(6.)).flex_none().rounded(px(3.)).bg(if runs { SUCCESS } else { FILL_3 }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(app.name.clone()))
                    .child(div().truncate().text_size(px(11.)).text_color(TEXT_3).child(app.id.clone())),
            )
            .child(
                soft_button(SharedString::from(format!("app-{}", app.id)), label)
                    .on_click(cx.listener(move |a, _: &ClickEvent, _, cx| a.act(what, &pressed, cx))),
            )
            .child(
                ui::icon_button_sized(SharedString::from(format!("app-trash-{}", app.id)), "trash", 24., TEXT_3)
                    .tooltip(|window, cx| Tooltip::new("Remove").build(window, cx))
                    .on_click(cx.listener(move |a, _: &ClickEvent, _, cx| {
                        a.work.asks = Some(asked.clone());
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}

impl Render for Apps {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.list {
            Load::Waiting if self.work.doing.is_none() => note("Reading the apps…"),
            Load::Failed(why) => note(&format!("Couldn't read the apps: {why}")),
            Load::Ready(apps) if apps.is_empty() && self.work.doing.is_none() => {
                note(&format!("None yet. Drop {} on the device, or press Install.", takes(&self.device)))
            }
            Load::Ready(apps) if !apps.is_empty() => section().children(apps.iter().enumerate().map(|(i, app)| self.app_row(i, app, cx))).into_any_element(),
            _ => div().into_any_element(),
        };
        let says = match (&self.work.doing, &self.work.failed) {
            (Some(doing), _) => Some((doing.clone(), TEXT_2)),
            (None, Some(why)) => Some((why.clone(), FAILED_TEXT)),
            _ => None,
        };
        let busy = self.work.doing.is_some();
        div()
            .child(div().flex().items_center().child(heading("Installed")).child(div().flex_1()).child(
                soft_button("app-install", "Install…").when(busy, |d| d.opacity(0.5)).on_click(cx.listener(|a, _: &ClickEvent, window, cx| a.pick(window, cx))),
            ))
            .children(says.map(|(text, color)| div().px(px(4.)).pb(px(8.)).text_size(px(12.)).text_color(color).child(text)))
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::{Work, api, refused};
    use std::path::Path;

    fn device(platform: &str) -> api::Info {
        serde_json::from_value(serde_json::json!({"id": "a", "name": "Pixel 9", "platform": platform})).unwrap()
    }

    #[test]
    fn a_device_is_sent_only_the_kind_of_app_it_takes() {
        assert_eq!(refused(&device("android"), Path::new("/b/shop.apk")), None);
        assert_eq!(refused(&device("ios"), Path::new("/b/Shop.app")), None);
        assert_eq!(refused(&device("android"), Path::new("/b/Shop.app")).as_deref(), Some("Shop.app can't go on Pixel 9: it takes an .apk."));
        assert!(refused(&device("ios"), Path::new("/b/notes.txt")).is_some());
    }

    #[test]
    fn one_thing_is_done_at_a_time_and_a_new_one_clears_how_the_last_went() {
        let mut work = Work { asks: Some("shop".into()), ..Default::default() };
        assert!(work.start("Removing Shop…".into()));
        assert_eq!(work.asks, None);
        assert!(!work.start("Opening Mail…".into()));
        work.ended(Err("it is gone".into()));
        assert_eq!((work.doing.as_deref(), work.failed.as_deref()), (None, Some("it is gone")));
        assert!(work.start("Opening Mail…".into()));
        assert_eq!(work.failed, None);
    }
}
