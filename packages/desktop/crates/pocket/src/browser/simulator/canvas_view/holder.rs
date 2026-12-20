//! Which agent has each device on the canvas, under the device, and the button that takes it over or gives it back.

use super::*;
use ::device::hold::{Hold, HoldFeed, take};
use futures::StreamExt;
use futures::channel::mpsc::unbounded;

const GAP: f32 = 14.;
const HEIGHT: f32 = 28.;
/// How wide the line can get, wider than a phone zoomed out.
const ROOM: f32 = 420.;

/// What the line under a device says, and its button.
#[derive(Debug, PartialEq)]
struct Said {
    who: String,
    doing: String,
    button: &'static str,
}

fn said(hold: &Hold) -> Option<Said> {
    let agent = hold.agent.as_ref()?;
    Some(if hold.taken {
        Said { who: "You have this device".into(), doing: String::new(), button: "Give back" }
    } else {
        Said { who: format!("“{}” is using it", agent.chat()), doing: hold.doing.clone(), button: "Take over" }
    })
}

/// A device's `Hold` as last heard, followed while this is kept.
pub(super) struct Holder {
    hold: Hold,
    _feed: HoldFeed,
    _heard: Task<()>,
}

impl SimCanvas {
    pub(super) fn follow_holder(page: &str, id: &str, cx: &mut Context<Self>) -> Holder {
        let (tell, mut told) = unbounded();
        let _feed = HoldFeed::open(page.to_string(), id.to_string(), move |h| drop(tell.unbounded_send(h)));
        let id = id.to_string();
        let _heard = cx.spawn(async move |this, cx| {
            while let Some(hold) = told.next().await {
                let heard = this.update(cx, |s, cx| {
                    if let Some(shown) = s.shown.get_mut(&id) {
                        shown.holder.hold = hold;
                        cx.notify();
                    }
                });
                if heard.is_err() {
                    break;
                }
            }
        });
        Holder { hold: Hold::default(), _feed, _heard }
    }

    fn hand(&mut self, id: String, taken: bool, cx: &mut Context<Self>) {
        let page = self.page.clone();
        cx.spawn(async move |this, cx| {
            if let Err(e) = cx.background_executor().spawn(async move { take(&page, &id, taken) }).await {
                let _ = this
                    .update(cx, |_, cx| cx.emit(ScreenEvent::Failed(format!("Couldn't {} the device: {e}", if taken { "take over" } else { "give back" }))));
            }
        })
        .detach();
    }

    pub(super) fn holders(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for d in &self.canvas.devices {
            let Some(hold) = self.shown.get(&d.id).map(|s| &s.holder.hold) else { continue };
            let Some(Said { who, doing, button }) = said(hold) else { continue };
            let (at, size) = (self.canvas.to_view(d.at), self.canvas.size_in_view(d));
            let (id, taken) = (d.id.clone(), hold.taken);
            out.push(
                div()
                    .absolute()
                    .left(px(at.x + size.x / 2. - ROOM / 2.))
                    .top(px(at.y + size.y + GAP))
                    .w(px(ROOM))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .h(px(HEIGHT))
                            .max_w_full()
                            .pl(px(10.))
                            .pr(px(4.))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .rounded(px(HEIGHT / 2.))
                            .bg(POPOVER_GLASS)
                            .backdrop_blur(px(20.))
                            .shadow(vec![ui::shadow(rgba(0x00000033), 4., 18.), ui::ring(SEPARATOR, 1.)])
                            .occlude()
                            .text_size(px(12.))
                            .text_color(TEXT)
                            .child(div().size(px(7.)).flex_none().rounded(px(4.)).bg(if taken { TEXT_3 } else { ACCENT }))
                            .child(div().min_w_0().truncate().child(who))
                            .when(!doing.is_empty(), |d| d.child(div().min_w_0().truncate().text_color(TEXT_3).child(doing)))
                            .child(
                                ui::quick_button(SharedString::from(format!("hand-{id}")), None, button)
                                    .rounded(px(10.))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.hand(id.clone(), !taken, cx))),
                            ),
                    )
                    .into_any_element(),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{Said, said};
    use ::device::hold::{Agent, Hold};

    #[test]
    fn a_device_says_who_has_it_and_offers_to_change_that() {
        let mut hold = Hold::default();
        assert_eq!(said(&hold), None);
        hold = Hold { agent: Some(Agent { id: "a".into(), title: "Fix login".into() }), taken: false, doing: "Swiping".into() };
        assert_eq!(said(&hold), Some(Said { who: "“Fix login” is using it".into(), doing: "Swiping".into(), button: "Take over" }));
        hold.taken = true;
        assert_eq!(said(&hold), Some(Said { who: "You have this device".into(), doing: String::new(), button: "Give back" }));
    }
}
