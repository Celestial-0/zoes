//! Recording a test on a device: what the user does there goes to pocketd step by step, from a bar in the dock's
//! place.

use super::*;
use ::device::Events;
use ::device::recorded::{self, Queue, Recorded, Recording, watch};
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::component::input::Input as Field;

/// What the bar is asked for besides the steps.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Asks {
    #[default]
    Nothing,
    /// The next press says what must show.
    Check,
    Name,
}

struct Sent {
    device: String,
    step: Step,
    /// When the device had it, unless pocketd is to do it.
    did: Option<Instant>,
}

pub(super) struct Recorder {
    all: Recorded,
    queue: Queue,
    asks: Asks,
    pub(super) field: Entity<InputState>,
    send: UnboundedSender<Sent>,
    _sending: Task<()>,
    _field: Subscription,
    _feed: Events,
    _heard: Task<()>,
}

/// What the bar says of a recording: the last step, or what keeps the next one.
fn says(r: &Recording, asks: Asks, waits: bool) -> (String, String) {
    let steps = match r.steps.len() {
        0 => "Recording".into(),
        1 => "1 step".into(),
        n => format!("{n} steps"),
    };
    let detail = match (asks, r.steps.last()) {
        _ if r.off => format!("{} is off", r.name),
        (Asks::Check, _) => "Click what must show".into(),
        _ if waits => "Reading the screen…".into(),
        (_, Some(last)) => last.clone(),
        (_, None) if r.ready => "Use the device".into(),
        (_, None) => "Reading the screen…".into(),
    };
    (steps, detail)
}

impl Recorder {
    pub(super) fn new(page: &str, window: &mut Window, cx: &mut Context<SimCanvas>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Name this test"));
        let _field = cx.subscribe_in(&field, window, |s: &mut SimCanvas, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                s.save_test(window, cx);
            }
        });
        let (send, mut sent) = unbounded::<Sent>();
        // One at a time, so they get there in the order they were done.
        let _sending = cx.spawn(async move |this, cx| {
            while let Some(Sent { device, step, did }) = sent.next().await {
                let Ok(page) = this.update(cx, |s, _| s.page.clone()) else { break };
                let taken = cx.background_executor().spawn(async move { recorded::step(&page, &device, &step, did.map(|at| at.elapsed())) }).await;
                let told = this.update(cx, |s, cx| {
                    s.recorder.queue.answered(did.is_some(), taken.as_ref().ok().copied());
                    if let Err(why) = taken {
                        cx.emit(ScreenEvent::Failed(format!("That wasn't recorded: {why}")));
                    }
                    cx.notify();
                });
                if told.is_err() {
                    break;
                }
            }
        });
        let (_feed, _heard) = follow(page, cx);
        Self { all: Recorded::default(), queue: Queue::default(), asks: Asks::Nothing, field, send, _sending, _field, _feed, _heard }
    }

    pub(super) fn set_page(&mut self, page: &str, cx: &mut Context<SimCanvas>) {
        (self._feed, self._heard) = follow(page, cx);
    }

    /// Whether `device` gets a touch at once. While a test is recorded there, pocketd may have to do it in its turn.
    pub(super) fn touches(&self, device: &str) -> bool {
        self.all.on(device).is_none_or(|r| self.queue.touches(r))
    }

    /// `touches` for keys and buttons.
    pub(super) fn types(&self, device: &str) -> bool {
        self.all.on(device).is_none() || self.queue.types()
    }

    /// Adds `step` to the test being recorded on `device`, if one is. `did` is when the device had it.
    pub(super) fn add(&mut self, device: &str, step: Step, did: Option<Instant>) {
        if self.all.on(device).is_some() {
            self.queue.send(did.is_some());
            let _ = self.send.unbounded_send(Sent { device: device.into(), step, did });
        }
    }

    /// Whether it waits for a press or a name, which Esc calls off.
    pub(super) fn asks(&self) -> bool {
        self.asks != Asks::Nothing
    }

    pub(super) fn escapes(&mut self) -> bool {
        std::mem::take(&mut self.asks) != Asks::Nothing
    }

    pub(super) fn busy(&self) -> bool {
        !self.all.recordings.is_empty()
    }
}

fn follow(page: &str, cx: &mut Context<SimCanvas>) -> (Events, Task<()>) {
    let (tell, mut told) = unbounded();
    let feed = watch(page, move |all| drop(tell.unbounded_send(all)));
    let heard = cx.spawn(async move |this, cx| {
        while let Some(all) = told.next().await {
            let heard = this.update(cx, |s, cx| {
                s.inspector.update(cx, |i, cx| i.set_recorded(all.clone(), cx));
                if all.recordings.is_empty() {
                    s.recorder.asks = Asks::Nothing;
                    s.recorder.queue.restart();
                }
                s.recorder.all = all;
                cx.notify();
            });
            if heard.is_err() {
                break;
            }
        }
    });
    (feed, heard)
}

impl SimCanvas {
    /// The test being recorded on the selected device, or one whose device left the canvas.
    fn recording(&self) -> Option<&Recording> {
        let all = &self.recorder.all;
        self.canvas
            .selected
            .as_ref()
            .and_then(|id| all.on(id))
            .or_else(|| all.recordings.iter().find(|r| r.by.is_none() && self.canvas.get(&r.device).is_none()))
    }

    /// Runs `job` on pocketd, and says when it couldn't, after `what`.
    fn on_test(&mut self, what: &'static str, job: impl FnOnce(&str) -> Result<(), String> + Send + 'static, cx: &mut Context<Self>) {
        let page = self.page.clone();
        cx.spawn(async move |this, cx| {
            if let Err(why) = cx.background_executor().spawn(async move { job(&page) }).await {
                let _ = this.update(cx, |_, cx| cx.emit(ScreenEvent::Failed(format!("{what}: {why}"))));
            }
        })
        .detach();
    }

    /// Starts a test on the selected device, with `app` opened anew.
    pub(super) fn record(&mut self, app: Option<api::App>, cx: &mut Context<Self>) {
        let Some(id) = self.canvas.selected.clone() else { return };
        self.stop_notes(cx);
        self.on_test("Couldn't start the test", move |page| recorded::record(page, &id, app.as_ref()), cx);
    }

    /// Takes a press that says what must show.
    pub(super) fn pick_check(&mut self, id: &str, x: f32, y: f32, cx: &mut Context<Self>) -> bool {
        let picks = self.recorder.asks == Asks::Check && self.recorder.all.on(id).is_some();
        if picks {
            self.recorder.asks = Asks::Nothing;
            self.recorder.add(id, Step::See { x, y }, None);
            cx.notify();
        }
        picks
    }

    fn ask_test(&mut self, asks: Asks, window: &mut Window, cx: &mut Context<Self>) {
        self.recorder.asks = asks;
        if asks == Asks::Name {
            self.recorder.field.update(cx, |f, cx| {
                f.set_value("", window, cx);
                f.focus(window, cx);
            });
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn save_test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.recording().map(|r| r.device.clone()).filter(|_| self.recorder.asks == Asks::Name) else { return };
        let name = self.recorder.field.read(cx).value().to_string();
        self.ask_test(Asks::Nothing, window, cx);
        self.on_test("Couldn't save the test", move |page| recorded::save(page, &id, &name), cx);
    }

    /// The bar a test is recorded from, in the dock's place.
    pub(super) fn recorder_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let r = self.recording()?;
        let asks = self.recorder.asks;
        let (steps, detail) = says(r, asks, self.recorder.queue.holds());
        let (some, device) = (!r.steps.is_empty(), r.device.clone());
        let bar = capsule().pl(px(14.)).gap(px(8.)).text_size(px(12.5)).text_color(TEXT).child(div().size(px(8.)).flex_none().rounded(px(4.)).bg(DANGER));
        let cancel =
            ui::quick_button("test-cancel", None, "Cancel").on_click(cx.listener(|s, _: &ClickEvent, window, cx| s.ask_test(Asks::Nothing, window, cx)));
        if asks == Asks::Name {
            let esc = cx.listener(|s, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    s.ask_test(Asks::Nothing, window, cx);
                }
            });
            let field = div()
                .w(px(220.))
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(14.))
                .bg(FILL_1)
                .child(Field::new(&self.recorder.field).appearance(false).p_0().text_size(px(12.5)));
            return Some(
                bar.capture_key_down(esc).child(field).child(cancel).child(
                    ui::button("test-save", ui::Variant::Primary, None, "Save")
                        .h(px(28.))
                        .on_click(cx.listener(|s, _: &ClickEvent, window, cx| s.save_test(window, cx))),
                ),
            );
        }
        let bar = bar
            .child(div().flex_none().child(steps))
            .child(div().w(px(150.)).min_w_0().truncate().text_color(if r.off { FAILED_TEXT } else { TEXT_3 }).child(detail));
        if asks == Asks::Check {
            return Some(bar.child(cancel));
        }
        let (last, gone) = (device.clone(), device);
        Some(
            bar.when(some, |d| {
                d.child(
                    ui::icon_button_sized("test-undo", "undo", 24., TEXT_2)
                        .tooltip(|window, cx| Tooltip::new("Remove the last step").build(window, cx))
                        .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                            let id = last.clone();
                            s.on_test("Couldn't remove the step", move |page| recorded::undo(page, &id), cx);
                        })),
                )
            })
            .when(!r.off, |d| {
                d.child(
                    ui::quick_button("test-check", Some("eye"), "Check")
                        .tooltip(|window, cx| Tooltip::new("Have the test look for something on the screen").build(window, cx))
                        .on_click(cx.listener(|s, _: &ClickEvent, window, cx| s.ask_test(Asks::Check, window, cx))),
                )
            })
            .child(ui::quick_button("test-discard", None, "Discard").on_click(cx.listener(move |s, _: &ClickEvent, _, cx| {
                let id = gone.clone();
                s.on_test("Couldn't discard the test", move |page| recorded::discard(page, &id), cx);
            })))
            .when(some, |d| {
                d.child(
                    ui::button("test-name", ui::Variant::Primary, None, "Save")
                        .h(px(28.))
                        .on_click(cx.listener(|s, _: &ClickEvent, window, cx| s.ask_test(Asks::Name, window, cx))),
                )
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Asks, Recording, says};

    #[test]
    fn the_bar_tells_the_last_step_or_what_the_next_waits_for() {
        let mut r = Recording { name: "Pixel".into(), ..Default::default() };
        let told = |r: &Recording, asks, waits| {
            let (steps, detail) = says(r, asks, waits);
            format!("{steps} · {detail}")
        };
        assert_eq!(told(&r, Asks::Nothing, false), "Recording · Reading the screen…");
        r.ready = true;
        assert_eq!(told(&r, Asks::Nothing, false), "Recording · Use the device");
        r.steps = vec!["Tap “Name”".into(), "Type “ana”".into()];
        assert_eq!(told(&r, Asks::Nothing, false), "2 steps · Type “ana”");
        assert_eq!(told(&r, Asks::Nothing, true), "2 steps · Reading the screen…");
        assert_eq!(told(&r, Asks::Check, false), "2 steps · Click what must show");
        r.off = true;
        assert_eq!(told(&r, Asks::Check, false), "2 steps · Pixel is off");
    }
}
