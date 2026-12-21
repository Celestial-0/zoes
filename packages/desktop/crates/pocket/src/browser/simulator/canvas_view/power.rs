//! Turning the selected device off, erasing it, and making new ones from the device list.

use super::device_list::badge;
use super::{Menu, ScreenEvent, SimCanvas, menu_row};
use ::device::api;
use ::device::power::{Offer, erase, listed_with, make, offers, shut_down};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use theme::*;

#[derive(Default)]
pub(super) struct Power {
    offers: Vec<Offer>,
    /// The machines `offers` were asked of.
    asked: Vec<String>,
    /// Devices on their way off, by id, with what the list says of them meanwhile.
    going: HashMap<String, &'static str>,
    /// The offer being made, by `key`.
    making: Option<String>,
}

impl Power {
    /// Whether a device is on its way off, and so off the canvas.
    pub(super) fn leaves(&self, id: &str) -> bool {
        self.going.contains_key(id)
    }

    pub(super) fn says(&self, id: &str) -> Option<&'static str> {
        self.going.get(id).copied()
    }
}

fn key(o: &Offer) -> String {
    format!("{} {}", o.machine, o.platform)
}

/// Only a virtual device can be turned off from here, or made as new.
fn powered(d: &api::Info) -> bool {
    d.booted && matches!(d.kind.as_str(), "simulator" | "emulator")
}

/// An offer's second line: what it makes and where, or what is missing.
fn about(o: &Offer, making: bool) -> String {
    let kind = if o.platform == "ios" { "Simulator" } else { "Android Emulator" };
    match () {
        _ if making => "Making it…".into(),
        _ if !o.missing.is_empty() => format!("{}. Ask an agent to fix it", o.missing),
        _ if !o.on.is_empty() => format!("{kind} on {}", o.on),
        _ => kind.into(),
    }
}

impl SimCanvas {
    /// Asks what can be made when the machines to ask changed, or again when something was missing.
    pub(super) fn look_for_offers(&mut self, again: bool, cx: &mut Context<Self>) {
        let machines: Vec<String> = std::iter::once(String::new()).chain(self.machines.iter().filter(|m| m.error.is_empty()).map(|m| m.id.clone())).collect();
        if machines == self.power.asked && !(again && self.power.offers.iter().any(|o| !o.missing.is_empty())) {
            return;
        }
        self.power.asked = machines;
        let (page, machines) = (self.page.clone(), self.machines.clone());
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { offers(&page, &machines) }).await;
            this.update(cx, |s, cx| {
                s.power.offers = found;
                cx.notify();
            })
        })
        .detach();
    }

    fn selected_powered(&self) -> Option<api::Info> {
        let id = self.canvas.selected.as_ref()?;
        self.list.iter().find(|d| d.id == *id && powered(d)).cloned()
    }

    fn shut_down(&mut self, device: api::Info, cx: &mut Context<Self>) {
        self.leave(device, "Turning off…", "turn off", |page, d| shut_down(page, d).map(|()| None), cx);
    }

    fn erase(&mut self, device: api::Info, cx: &mut Context<Self>) {
        self.leave(device, "Erasing…", "erase", |page, d| erase(page, d).map(Some), cx);
    }

    /// Takes the device off the canvas while `job` has it, and back on under the id `job` gives.
    fn leave(
        &mut self,
        device: api::Info,
        says: &'static str,
        verb: &'static str,
        job: impl FnOnce(&str, &api::Info) -> Result<Option<String>, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.power.going.insert(device.id.clone(), says);
        self.sync(cx);
        let (page, id, name) = (self.page.clone(), device.id.clone(), device.label());
        cx.spawn(async move |this, cx| {
            let (done, found) = cx
                .background_executor()
                .spawn(async move {
                    let done = job(&page, &device);
                    let found = match &done {
                        Ok(Some(back)) => listed_with(&page, back),
                        _ => api::devices(&page),
                    };
                    (done, found)
                })
                .await;
            this.update(cx, |s, cx| {
                s.power.going.remove(&id);
                s.heard(found, cx);
                s.sync(cx);
                match done {
                    Ok(Some(back)) => s.add(back, cx),
                    Ok(None) => {}
                    Err(e) => cx.emit(ScreenEvent::Failed(format!("Couldn't {verb} {name}: {e}"))),
                }
            })
        })
        .detach();
    }

    fn make(&mut self, offer: Offer, cx: &mut Context<Self>) {
        if !offer.missing.is_empty() {
            return cx.emit(ScreenEvent::Quote(offer.fix));
        }
        if self.power.making.is_some() {
            return;
        }
        self.power.making = Some(key(&offer));
        cx.notify();
        let (page, name) = (self.page.clone(), offer.name.clone());
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    let id = make(&page, &offer)?;
                    Ok::<_, String>((listed_with(&page, &id), id))
                })
                .await;
            this.update(cx, |s, cx| {
                s.power.making = None;
                match made {
                    Ok((found, id)) => {
                        s.heard(found, cx);
                        s.add(id, cx);
                    }
                    Err(e) => cx.emit(ScreenEvent::Failed(format!("Couldn't make {name}: {e}"))),
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// The More menu's rows for the selected device.
    pub(super) fn power_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(device) = self.selected_powered() else { return Vec::new() };
        let name = Some(device.name.clone());
        vec![
            div().h(px(1.)).mx(px(9.)).my(px(5.)).bg(SEPARATOR).into_any_element(),
            menu_row("more-off", "power", "Shut down".into(), name)
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.shut_down(device.clone(), cx)))
                .into_any_element(),
            menu_row("more-erase", "trash", "Erase…".into(), None)
                .on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                    s.menu = Some(Menu::Erase);
                    cx.notify();
                }))
                .into_any_element(),
        ]
    }

    /// What the More menu turns into before anything is deleted.
    pub(super) fn erase_question(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let device = self.selected_powered()?;
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .h(px(26.))
                .px(px(11.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .bg(FILL_2)
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|s| s.bg(FILL_3))
                .child(label)
        };
        Some(
            div()
                .p(px(9.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(TEXT)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Erase {}?", device.label())))
                .child(div().text_color(TEXT_2).child("Its apps, accounts and settings are deleted, and it starts as new."))
                .child(
                    div()
                        .pt(px(4.))
                        .flex()
                        .justify_end()
                        .gap(px(6.))
                        .child(button("erase-no", "Cancel").on_click(cx.listener(|s, _: &ClickEvent, _, cx| {
                            s.menu = None;
                            cx.notify();
                        })))
                        .child(
                            button("erase-yes", "Erase")
                                .text_color(FAILED_TEXT)
                                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.erase(device.clone(), cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The device list's rows for what can be made.
    pub(super) fn offer_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let row = |(i, offer): (usize, &Offer)| {
            let making = self.power.making == Some(key(offer));
            let chosen = offer.clone();
            div()
                .id(("offer", i))
                .px(px(6.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|s| s.bg(FILL_1))
                .when(self.power.making.is_some() && !making, |d| d.opacity(0.5))
                .child(badge("plus", TEXT_2, false))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(offer.name.clone()))
                        .child(div().text_size(px(11.5)).text_color(TEXT_3).child(about(offer, making))),
                )
                .child(div().text_size(px(12.)).text_color(TEXT_2).child(offer.os.trim_start_matches("iOS ").to_string()))
                .on_click(cx.listener(move |s, _: &ClickEvent, _, cx| s.make(chosen.clone(), cx)))
                .into_any_element()
        };
        self.power.offers.iter().enumerate().map(row).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Offer, about, powered};
    use ::device::api::Info;

    #[test]
    fn an_offer_says_what_it_makes_or_what_to_do_first() {
        let mut offer = Offer { platform: "ios".into(), name: "iPhone 17".into(), on: "Mac mini".into(), ..Default::default() };
        assert_eq!(about(&offer, false), "Simulator on Mac mini");
        assert_eq!(about(&offer, true), "Making it…");
        offer = Offer { platform: "android".into(), missing: "No Android system image is installed".into(), ..Default::default() };
        assert_eq!(about(&offer, false), "No Android system image is installed. Ask an agent to fix it");
    }

    #[test]
    fn only_a_virtual_device_that_runs_can_be_turned_off() {
        let info = |kind: &str, booted: bool| {
            serde_json::from_value::<Info>(serde_json::json!({"id": "a", "name": "A", "platform": "android", "kind": kind, "booted": booted})).unwrap()
        };
        assert!(powered(&info("emulator", true)) && powered(&info("simulator", true)));
        assert!(!powered(&info("physical", true)) && !powered(&info("emulator", false)));
    }
}
