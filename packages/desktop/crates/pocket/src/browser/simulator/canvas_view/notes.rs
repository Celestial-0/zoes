//! Notes pinned on a device's screen for the chat's agent: the screen freezes, each press pins a numbered note on what
//! is there, and all of them go to the chat together.

use super::*;
use ::device::Events;
use ::device::notes::{Note, Pin, Still, Target, freeze, pin, under, watch};
use futures::StreamExt;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::input::Input as Field;

/// What marks a pin on any app's colours, as on the screenshot the agent gets (`device::notes`).
const MARK: u32 = 0xe51c4b;
const CARD: f32 = 280.;
/// How tall the card gets, to tell whether it fits below a pin.
const CARD_TALL: f32 = 112.;

/// The notes on their way, and which one is being written.
#[derive(Debug, Default, PartialEq)]
struct Draft {
    pins: Vec<(Target, String)>,
    open: Option<usize>,
}

impl Draft {
    /// A press on `on`: opens the note there, or a new one.
    fn press(&mut self, on: Target) {
        self.close();
        let at = self.pins.iter().position(|(t, _)| *t == on).unwrap_or(self.pins.len());
        if at == self.pins.len() {
            self.pins.push((on, String::new()));
        }
        self.open = Some(at);
    }

    /// Ends the writing. A note left empty is none.
    fn close(&mut self) {
        self.open = None;
        self.pins.retain(|(_, text)| !text.trim().is_empty());
    }

    fn write(&mut self, text: String) {
        if let Some((_, was)) = self.open.and_then(|i| self.pins.get_mut(i)) {
            *was = text;
        }
    }

    fn drop_open(&mut self) {
        if let Some(i) = self.open.take() {
            self.pins.remove(i);
        }
    }

    /// The notes to send, numbered from `first`.
    fn numbered(&self, first: u32) -> Vec<Pin> {
        let written = self.pins.iter().filter(|(_, text)| !text.trim().is_empty());
        (first..).zip(written).map(|(n, (on, text))| Pin { n, text: text.trim().to_string(), on: on.clone() }).collect()
    }
}

/// What asking to pin notes on a device does.
#[derive(Debug, PartialEq)]
enum Asked {
    Start,
    /// Its screen is frozen already: what is written there stays.
    GoOn,
    /// Another device holds notes that aren't sent yet, which starting here would lose.
    Refuse,
}

/// `pinning` is the device whose screen is frozen, and whether a note is written on it.
fn asked(pinning: Option<(&str, bool)>, device: &str) -> Asked {
    match pinning {
        Some((on, _)) if on == device => Asked::GoOn,
        Some((_, true)) => Asked::Refuse,
        _ => Asked::Start,
    }
}

/// Where a card goes for a pin whose box is at `at`, `size` on a stage `area` big: under it, or over it without room.
fn card_at(at: Pt, size: Pt, area: Pt) -> Pt {
    let below = at.y + size.y + 10.;
    let y = if below + CARD_TALL <= area.y - 8. { below } else { at.y - CARD_TALL - 28. };
    pt(at.x.min(area.x - CARD - 8.).max(8.), y.max(8.))
}

/// A device whose screen is frozen to be pinned on.
struct Pinning {
    device: api::Info,
    /// None until the device's screen has been read.
    still: Option<(Arc<Still>, Arc<RenderImage>)>,
    draft: Draft,
    /// What the pointer is over.
    aim: Option<Target>,
    sending: bool,
}

pub(super) struct Notes {
    /// Every note kept, of every device.
    list: Vec<Note>,
    /// The highest number a note ever had, as pocketd counts it. The next note comes after it.
    last: u32,
    pinning: Option<Pinning>,
    field: Entity<InputState>,
    _field: Subscription,
    _feed: Events,
    _heard: Task<()>,
}

fn drawable(still: &Still) -> Arc<RenderImage> {
    let mut bgra = still.picture.clone();
    for p in bgra.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]))
}

impl Notes {
    pub(super) fn new(page: &str, window: &mut Window, cx: &mut Context<SimCanvas>) -> Self {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("What's wrong here?"));
        let _field = cx.subscribe_in(&field, window, |s: &mut SimCanvas, field, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let text = field.read(cx).value().to_string();
                if let Some(p) = &mut s.notes.pinning {
                    p.draft.write(text);
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => s.close_note(window, cx),
            _ => {}
        });
        let (_feed, _heard) = follow(page, cx);
        Self { list: Vec::new(), last: 0, pinning: None, field, _field, _feed, _heard }
    }

    pub(super) fn set_page(&mut self, page: &str, cx: &mut Context<SimCanvas>) {
        (self._feed, self._heard) = follow(page, cx);
    }

    /// Whether `id`'s screen is frozen, so a press there pins a note.
    pub(super) fn freezes(&self, id: &str) -> bool {
        self.pinning.as_ref().is_some_and(|p| p.device.id == id)
    }

    /// Whether leaving now would lose something written.
    pub(super) fn written(&self) -> bool {
        self.pinning.as_ref().is_some_and(|p| !p.draft.pins.is_empty())
    }

    pub(super) fn pinning(&self) -> bool {
        self.pinning.is_some()
    }
}

fn follow(page: &str, cx: &mut Context<SimCanvas>) -> (Events, Task<()>) {
    let (tell, mut told) = unbounded();
    let feed = watch(page, move |notes| drop(tell.unbounded_send(notes)));
    let heard = cx.spawn(async move |this, cx| {
        while let Some(kept) = told.next().await {
            let heard = this.update(cx, |s, cx| {
                s.inspector.update(cx, |i, cx| i.set_notes(kept.notes.clone(), cx));
                (s.notes.list, s.notes.last) = (kept.notes, kept.last);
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
    /// Whether Esc is for what is being done on a device: its notes, or the test being recorded there.
    pub(crate) fn takes_escape(&self, window: &Window, cx: &App) -> bool {
        let keys = |field: &Entity<InputState>| self.focus.is_focused(window) || field.focus_handle(cx).is_focused(window);
        self.notes.pinning() && keys(&self.notes.field) || self.recorder.asks() && keys(&self.recorder.field)
    }

    /// Freezes the selected device's screen to pin notes on. Notes written and not sent are never lost to it.
    pub(super) fn start_notes(&mut self, cx: &mut Context<Self>) {
        let Some(device) = self.canvas.selected.as_ref().and_then(|id| self.list.iter().find(|d| d.id == *id)).cloned() else { return };
        let pinning = self.notes.pinning.as_ref().map(|p| (p.device.id.as_str(), !p.draft.pins.is_empty()));
        match asked(pinning, &device.id) {
            Asked::Start => {}
            Asked::GoOn => return,
            Asked::Refuse => {
                let on = self.notes.pinning.as_ref().map(|p| p.device.name.clone()).unwrap_or_default();
                return cx.emit(ScreenEvent::Failed(format!("Send or cancel the notes on {on} first.")));
            }
        }
        self.stop_notes(cx);
        let (page, id) = (self.page.clone(), device.id.clone());
        self.notes.pinning = Some(Pinning { device, still: None, draft: Draft::default(), aim: None, sending: false });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let of = id.clone();
            let read = cx
                .background_executor()
                .spawn(async move {
                    let still = freeze(&page, &of)?;
                    let drawn = drawable(&still);
                    Ok::<_, String>((Arc::new(still), drawn))
                })
                .await;
            this.update(cx, |s, cx| {
                let Some(p) = s.notes.pinning.as_mut().filter(|p| p.device.id == id && p.still.is_none()) else { return };
                match read {
                    Ok(still) => p.still = Some(still),
                    Err(e) => {
                        s.notes.pinning = None;
                        cx.emit(ScreenEvent::Failed(format!("Couldn't read the screen: {e}")));
                    }
                }
                cx.notify();
            })
        })
        .detach();
    }

    pub(super) fn stop_notes(&mut self, cx: &mut Context<Self>) {
        if let Some((_, drawn)) = self.notes.pinning.take().and_then(|p| p.still) {
            cx.drop_image(drawn, None);
        }
        cx.notify();
    }

    fn target_at(&self, at: Pt) -> Option<Target> {
        let p = self.notes.pinning.as_ref()?;
        let (still, _) = p.still.as_ref()?;
        let (x, y) = self.canvas.touch_at(&p.device.id, at)?;
        let aspect = still.picture.width() as f32 / still.picture.height().max(1) as f32;
        ((0. ..=1.).contains(&x) && (0. ..=1.).contains(&y)).then(|| under(&still.els, x, y, aspect))
    }

    pub(super) fn press_note(&mut self, at: Pt, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.target_at(at);
        let Some(p) = self.notes.pinning.as_mut().filter(|p| !p.sending) else { return };
        let Some(on) = on else { return };
        p.draft.press(on);
        p.aim = None;
        let text = p.draft.open.map(|i| p.draft.pins[i].1.clone()).unwrap_or_default();
        self.notes.field.update(cx, |f, cx| {
            f.set_value(text, window, cx);
            f.focus(window, cx);
        });
        cx.notify();
    }

    pub(super) fn aim_note(&mut self, at: Pt, cx: &mut Context<Self>) {
        let aim = self.target_at(at);
        if let Some(p) = self.notes.pinning.as_mut().filter(|p| p.draft.open.is_none() && p.aim != aim) {
            p.aim = aim;
            cx.notify();
        }
    }

    fn close_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.notes.pinning {
            p.draft.close();
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn drop_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.notes.pinning {
            p.draft.drop_open();
        }
        self.close_note(window, cx);
    }

    fn send_notes(&mut self, cx: &mut Context<Self>) {
        let first = self.notes.last + 1;
        let Some(p) = self.notes.pinning.as_mut().filter(|p| !p.sending) else { return };
        let (pins, Some((still, _))) = (p.draft.numbered(first), p.still.clone()) else { return };
        if pins.is_empty() {
            return;
        }
        p.draft.close();
        p.sending = true;
        cx.notify();
        let (page, device) = (self.page.clone(), p.device.clone());
        let notes: Vec<u32> = pins.iter().map(|p| p.n).collect();
        cx.spawn(async move |this, cx| {
            let sent = cx.background_executor().spawn(async move { pin(&page, &device, &still.picture, &pins) }).await;
            this.update(cx, |s, cx| match sent {
                Ok(text) => {
                    s.stop_notes(cx);
                    cx.emit(ScreenEvent::Noted { text, notes, page: s.page.clone() });
                }
                Err(e) => {
                    if let Some(p) = &mut s.notes.pinning {
                        p.sending = false;
                    }
                    cx.emit(ScreenEvent::Failed(format!("Couldn't send the notes: {e}")));
                    cx.notify();
                }
            })
        })
        .detach();
    }

    /// A part of the frozen screen on the stage: its corner and size.
    fn on_stage(&self, id: &str, t: &Target) -> Option<(Pt, Pt)> {
        let (at, size) = self.canvas.get(id)?.screen(self.canvas.frame);
        let (at, z) = (self.canvas.to_view(at), self.canvas.zoom);
        Some((pt(at.x + t.frame.x * size.x * z, at.y + t.frame.y * size.y * z), pt(t.frame.w * size.x * z, t.frame.h * size.y * z)))
    }

    /// The frozen screen over the device's own, with its pins.
    pub(super) fn still(&self) -> Vec<AnyElement> {
        let Some(p) = &self.notes.pinning else { return Vec::new() };
        let Some(d) = self.canvas.get(&p.device.id) else { return Vec::new() };
        let all = Target { frame: api::Rect { x: 0., y: 0., w: 1., h: 1. }, ..Default::default() };
        let Some((at, size)) = self.on_stage(&p.device.id, &all) else { return Vec::new() };
        let r = screen_radius(p.device.platform == "android", self.canvas.zoom * d.scale);
        let place = |at: Pt, size: Pt| div().absolute().left(px(at.x)).top(px(at.y)).w(px(size.x)).h(px(size.y));
        let mut out = vec![match &p.still {
            Some((_, drawn)) => place(at, size).child(img(drawn.clone()).size_full().rounded(px(r))).into_any_element(),
            None => place(at, size)
                .rounded(px(r))
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(WHITE)
                .child("Freezing the screen…")
                .into_any_element(),
        }];
        if let Some((at, size)) = p.aim.as_ref().and_then(|t| self.on_stage(&p.device.id, t)) {
            out.push(place(at, size).rounded(px(4.)).border(px(1.5)).border_color(rgb(MARK)).bg(rgba(MARK << 8 | 0x1f)).into_any_element());
        }
        for ((on, _), n) in p.draft.pins.iter().zip(self.notes.last + 1..) {
            let Some((at, size)) = self.on_stage(&p.device.id, on) else { continue };
            out.push(place(at, size).rounded(px(4.)).border(px(2.)).border_color(rgb(MARK)).into_any_element());
            // Beside the box and not in it, whose border would run over the number.
            out.push(number(n).absolute().left(px(at.x - 9.)).top(px(at.y - 9.)).into_any_element());
        }
        out
    }

    /// The card a note is written in. It sits outside the stage, which takes every key for the device.
    pub(super) fn note_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.notes.pinning.as_ref()?;
        let (on, _) = p.draft.pins.get(p.draft.open?)?;
        let (at, size) = self.on_stage(&p.device.id, on)?;
        let at = card_at(at, size, self.area());
        let esc = cx.listener(|s, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" {
                cx.stop_propagation();
                s.close_note(window, cx);
            }
        });
        Some(
            ui::pop(div())
                .absolute()
                .left(px(at.x))
                .top(px(at.y))
                .w(px(CARD))
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .occlude()
                .capture_key_down(esc)
                .child(div().px(px(2.)).truncate().text_size(px(11.5)).text_color(TEXT_3).child(on.name().to_string()))
                .child(
                    div()
                        .h(px(32.))
                        .px(px(9.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .bg(FILL_1)
                        .text_color(TEXT)
                        .child(Field::new(&self.notes.field).appearance(false).p_0().text_size(px(13.))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            ui::icon_button_sized("note-drop", "trash", 24., TEXT_3)
                                .tooltip(|window, cx| Tooltip::new("Remove").build(window, cx))
                                .on_click(cx.listener(|s, _: &ClickEvent, window, cx| s.drop_note(window, cx))),
                        )
                        .child(div().flex_1())
                        .child(ui::quick_button("note-done", None, "Done").on_click(cx.listener(|s, _: &ClickEvent, window, cx| s.close_note(window, cx)))),
                )
                .into_any_element(),
        )
    }

    /// The dock's place while notes are being pinned.
    pub(super) fn notes_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.notes.pinning.as_ref()?;
        let count = p.draft.numbered(1).len();
        let (says, send) = match (p.sending, count) {
            (true, _) => ("Sending…", None),
            (_, 0) => ("Click what's wrong on the screen", None),
            (_, 1) => ("1 note", Some("Send to chat")),
            (_, _) => ("", Some("Send to chat")),
        };
        let says = if says.is_empty() { format!("{count} notes") } else { says.to_string() };
        Some(
            capsule()
                .pl(px(14.))
                .gap(px(8.))
                .text_size(px(12.5))
                .text_color(TEXT)
                .child(says)
                .child(ui::quick_button("notes-cancel", None, "Cancel").on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.stop_notes(cx))))
                .children(send.map(|label| {
                    ui::button("notes-send", ui::Variant::Primary, None, label).h(px(28.)).on_click(cx.listener(|s, _: &ClickEvent, _, cx| s.send_notes(cx)))
                })),
        )
    }
}

/// A note's number, as on its pin.
pub(in crate::browser::simulator) fn number(n: u32) -> Div {
    div()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(5.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(9.))
        .bg(rgb(MARK))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(WHITE)
        .child(n.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Asked, CARD, CARD_TALL, Draft, Target, asked, card_at, pt};

    fn on(label: &str) -> Target {
        Target { label: label.into(), ..Default::default() }
    }

    #[test]
    fn a_note_left_empty_is_dropped_and_the_rest_are_numbered_in_order() {
        let mut d = Draft::default();
        d.press(on("Pay"));
        d.write("Make it blue".into());
        d.press(on("Title"));
        d.press(on("Back"));
        d.write(" Too small ".into());
        let sent = d.numbered(4);
        assert_eq!(sent.iter().map(|p| (p.n, p.on.name(), p.text.as_str())).collect::<Vec<_>>(), [(4, "Pay", "Make it blue"), (5, "Back", "Too small")]);
        d.close();
        assert_eq!(d.pins.len(), 2);
    }

    #[test]
    fn pressing_a_pinned_thing_again_goes_on_with_its_note() {
        let mut d = Draft::default();
        d.press(on("Pay"));
        d.write("Make it blue".into());
        d.press(on("Back"));
        d.press(on("Pay"));
        assert_eq!((d.open, d.pins.len()), (Some(0), 1));
        d.drop_open();
        assert_eq!(d, Draft::default());
    }

    #[test]
    fn asking_to_pin_again_never_loses_a_note_that_is_written() {
        assert_eq!(asked(None, "a"), Asked::Start);
        assert_eq!(asked(Some(("a", true)), "a"), Asked::GoOn, "the same screen stays frozen with its notes");
        assert_eq!(asked(Some(("a", false)), "a"), Asked::GoOn);
        assert_eq!(asked(Some(("a", true)), "b"), Asked::Refuse, "another device's notes aren't sent yet");
        assert_eq!(asked(Some(("a", false)), "b"), Asked::Start, "nothing is written there to lose");
    }

    #[test]
    fn a_card_stays_on_the_stage_wherever_its_pin_is() {
        let area = pt(1000., 700.);
        assert_eq!(card_at(pt(100., 100.), pt(80., 40.), area), pt(100., 150.));
        let low = card_at(pt(990., 660.), pt(80., 40.), area);
        assert_eq!(low.x, 1000. - CARD - 8.);
        assert!(low.y + CARD_TALL < 660., "over the pin: {low:?}");
        assert_eq!(card_at(pt(-50., 0.), pt(10., 900.), area), pt(8., 8.));
    }
}
