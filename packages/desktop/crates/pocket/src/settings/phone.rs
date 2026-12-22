use super::catalog::{Look, Setting};
use super::cloud::{dotted, icon_tile, tiled_row};
use super::host::{port_text, tailnet_line};
use super::{Section, Settings, SettingsEvent, action, field_box, footnote, row};
use crate::desktop::chrome::Confirm;
use crate::util::now_ms;
use agents::cloud::phone_line;
use daemon::Device;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use i18n::{t, tf};
use theme::*;

pub(super) const ROWS: &[Setting] = &[
    Setting::custom("phones", "Phones", "Phones", |d, _, cx| d.devices_rows(cx)),
    Setting::custom("pair-phone", "Phones", "Add a phone", |d, s, cx| d.pair_row(s, cx)).hint("Pair it with a QR code"),
    Setting::choice(
        "reachable-from",
        "Network",
        "Reachable from",
        &[channel::this_machine!(), "Tailnet"],
        Look::Segmented,
        |s| s.phone.tailnet as usize,
        |s, i| s.phone.tailnet = i == 1,
    )
    .hint("Tailnet lets the phone connect from anywhere over Tailscale")
    .effect(|d, cx| d.set_reach("listen", if d.store.phone.tailnet { "auto" } else { "loopback" }.into(), cx)),
    Setting::custom("tailscale", "Network", "Tailscale", |d, s, cx| d.tailscale_row(s, cx)).under(|s| s.phone.tailnet),
    Setting::custom("phone-port", "Network", "Port", |d, s, _| d.port_row(s))
        .note(|_| Some(format!("Change it only if another app already uses {}", channel::phone_port())))
        .advanced()
        .resets(|s| if s.phone.port == 0 { channel::phone_port() } else { s.phone.port }.to_string(), |s, defaults| s.phone.port = defaults.phone.port)
        .effect(|d, cx| d.set_reach("port", port_text(d.store.phone.port), cx)),
];

/// Whether a QR-paired phone counts as connected, and its line: "Last seen 2d · iOS 17.6 · this Mac only".
fn device_line(d: &Device, now: i64) -> (bool, String) {
    let (connected, seen) = phone_line(d.last_seen_at, now);
    let platform = (!d.platform.is_empty()).then_some(d.platform.as_str());
    let only = tf("{} only", &[t(channel::this_machine!(lower))]);
    (connected, [seen.as_str()].into_iter().chain(platform).chain([only.as_str()]).collect::<Vec<_>>().join(" \u{b7} "))
}

impl Settings {
    pub(super) fn phone_page(&mut self, cx: &mut Context<Self>) -> Div {
        let phones = self.setting_group(Section::Phone, "Phones", cx);
        let foot = footnote(tf(
            "A phone signed in to Zoes Cloud reaches each machine the way you chose for it in Machines.\nA QR-paired phone reaches {} only.",
            &[t(channel::this_machine!(lower))],
        ));
        let network = self.setting_group(Section::Phone, "Network", cx);
        div().flex().flex_col().gap(px(22.)).children(phones).child(foot).children(network)
    }

    fn pair_row(&mut self, setting: &'static Setting, cx: &mut Context<Self>) -> Div {
        let pair = self.side.can_pair.then(|| {
            ui::button("settings-pair-phone", ui::Variant::Primary, Some("qr-code"), t("Show QR code"))
                .h(px(28.))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::PairPhone)))
        });
        let hint = self.cloud.holder().map(|h| tf("Sign in on the phone with @{}, or pair it with a QR code", &[&h.login]));
        row(t(setting.label), hint.as_deref().or(setting.hint), div().children(pair))
    }

    /// The phones signed in to the account, each with its Sign out.
    fn cloud_phone_rows(&self, now: i64, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(Ok(devices)) = self.cloud.devices().filter(|_| self.cloud.signed_in()) else { return Vec::new() };
        let revoking = self.cloud.revoking();
        devices
            .iter()
            .filter(|d| d.is_phone())
            .enumerate()
            .map(|(i, d)| {
                let (connected, line) = phone_line(d.last_seen_at, now);
                let sign_out = if revoking == Some(d.id.as_str()) {
                    div().text_size(px(12.)).text_color(TEXT_3).child(t("Signing out\u{2026}")).into_any_element()
                } else {
                    let id = d.id.clone();
                    ui::button(("settings-cloud-phone-out", i), ui::Variant::Secondary, None, t("Sign out"))
                        .h(px(28.))
                        .when(revoking.is_some(), |b| b.opacity(0.45).cursor_default())
                        .when(revoking.is_none(), |b| b.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::CloudRevoke(id.clone())))))
                        .into_any_element()
                };
                tiled_row(
                    icon_tile("phone"),
                    d.name.clone(),
                    dotted(if connected { SUCCESS } else { TEXT_4 }, line),
                    [ui::tag(t("Cloud")).into_any_element(), sign_out],
                )
            })
            .collect()
    }

    /// pocketd listens on the tailnet when Tailscale runs; without it a phone can't reach this Mac.
    fn tailscale_row(&mut self, setting: &'static Setting, cx: &mut Context<Self>) -> Div {
        let value = match self.side.tailnet {
            Some(true) => {
                let listen = self.host.status.as_ref().map(|s| s.listen.as_slice()).unwrap_or_default();
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(TEXT_2)
                    .child(ui::dot(7., SUCCESS))
                    .child(tailnet_line(listen))
                    .into_any_element()
            }
            Some(false) => action("settings-get-tailscale", t("Set up Tailscale"))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.open_url(crate::sidebar::host::TAILSCALE)))
                .into_any_element(),
            None => div().text_size(px(13.)).text_color(TEXT_3).child(t("Checking\u{2026}")).into_any_element(),
        };
        row(t(setting.label), setting.hint, value)
    }

    fn port_row(&mut self, setting: &'static Setting) -> Div {
        self.host.port_field.decorate();
        let field = field_box()
            .w(px(72.))
            .when(self.host.port_field.draft.error.is_some(), |d| d.shadow(vec![ui::ring(FAILED, 1.)]))
            .child(Input::new(&self.host.port).appearance(false).p_0().font_family(MONO).text_size(px(12.)));
        row(t(setting.label), setting.hint, field)
    }

    fn devices_rows(&mut self, cx: &mut Context<Self>) -> Div {
        let now = now_ms();
        let cloud = self.cloud_phone_rows(now, cx);
        let error = self.cloud.phones_error().map(|e| div().px(px(14.)).pb(px(10.)).text_size(px(12.)).text_color(FAILED_TEXT).child(e.to_string()));
        let Some(devices) = self.host.devices.clone() else {
            let waiting = div()
                .px(px(14.))
                .py(px(18.))
                .text_size(px(12.5))
                .text_color(TEXT_3)
                .child(t("QR-paired phones show here once the background service answers."));
            return div().flex().flex_col().children(cloud).children(error).child(waiting);
        };
        if devices.is_empty() && cloud.is_empty() {
            let empty = div()
                .px(px(14.))
                .py(px(18.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(36.)).mb(px(4.)).flex().items_center().justify_center().rounded(px(9.)).bg(FILL_2).child(icon("phone", 16., TEXT_2)))
                .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(t("No phones paired yet")))
                .child(div().max_w(px(380.)).text_center().text_size(px(12.)).line_height(px(16.)).text_color(TEXT_3).child(tf(
                    "Pair the Zoes iPhone app to approve requests, read output and start sessions when you're away from the {}.",
                    &[t(channel::this_machine!(bare))],
                )));
            return div().flex().flex_col().children(error).child(empty);
        }
        let renaming = self.host.renaming.as_ref().map(|r| (r.id.clone(), r.field.clone()));
        let rows = devices.into_iter().enumerate().map(|(i, d)| {
            let editing = renaming.as_ref().filter(|(id, _)| *id == d.id).map(|(_, field)| field.clone());
            let tile = div().size(px(28.)).flex().flex_none().items_center().justify_center().rounded(px(7.)).bg(FILL_2).child(icon("phone", 14., TEXT_2));
            let text = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(match editing.clone() {
                    Some(field) => field_box()
                        .w(px(240.))
                        .child(div().flex_1().min_w_0().child(Input::new(&field).appearance(false).p_0().text_size(px(13.))))
                        .into_any_element(),
                    None => div().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(d.name.clone()).into_any_element(),
                })
                .child({
                    let (connected, line) = device_line(&d, now);
                    div().text_size(px(12.)).text_color(TEXT_3).child(dotted(if connected { SUCCESS } else { TEXT_4 }, line))
                });
            let (id, name) = (d.id.clone(), d.name.clone());
            let rename = (!d.legacy && editing.is_none()).then(|| {
                ui::icon_button_sized(("settings-rename", i), "pencil", 26., TEXT_3)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.start_phone_rename(id.clone(), &name, window, cx)))
            });
            let revoke = (!d.legacy).then(|| {
                ui::button(("settings-revoke", i), ui::Variant::Secondary, None, t("Unpair")).h(px(28.)).on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        cx.emit(SettingsEvent::Ask(Confirm::RevokeDevice { id: d.id.clone(), name: d.name.clone() }));
                    },
                ))
            });
            div().px(px(14.)).py(px(10.)).flex().items_center().gap(px(12.)).child(tile).child(text).children(rename).child(ui::tag("QR")).children(revoke)
        });
        let rows = cloud.into_iter().chain(rows).enumerate().map(|(i, r)| r.when(i > 0, |r| r.border_t(px(0.5)).border_color(SEPARATOR)));
        div().flex().flex_col().children(rows).children(error)
    }
}

#[cfg(test)]
mod tests {
    use super::device_line;
    use daemon::Device;

    #[test]
    fn a_qr_phone_says_when_it_was_last_seen_what_it_runs_and_that_it_reaches_this_mac_only() {
        let hour = 3_600_000;
        let seen = Device { last_seen_at: 1, platform: "iOS 17.6".into(), ..Device::default() };
        assert_eq!(device_line(&seen, 1 + 48 * hour), (false, concat!("Last seen 2d \u{b7} iOS 17.6 \u{b7} ", channel::this_machine!(lower), " only").into()));
        assert_eq!(
            device_line(&seen, 1 + 60_000),
            (true, concat!("Connected \u{b7} 1m \u{b7} iOS 17.6 \u{b7} ", channel::this_machine!(lower), " only").into())
        );
        assert_eq!(device_line(&Device::default(), hour), (false, concat!("Not seen yet \u{b7} ", channel::this_machine!(lower), " only").into()));
    }
}
