use super::catalog::{self, Setting};
use super::{Section, Settings, SettingsEvent, card, footnote, row};
use crate::desktop::Desktop;
use crate::desktop::chrome::Confirm;
use crate::util::now_ms;
use agents::cloud::{self, Account, Reply, Stage, Verb};
use gpui_kit::*;
use i18n::{t, tf};
use std::time::Duration;
use theme::*;

fn offers_sign_in(a: &Account) -> bool {
    !a.signed_in() && !matches!(a.stage(), Stage::Pending(_))
}

fn signed_out(a: &Account) -> bool {
    !a.signed_in()
}

pub(super) const ROWS: &[Setting] = &[
    Setting::custom("cloud-find", "Account", "Your machines find each other", |_, s, _| explainer("flow", s))
        .hint("Sign in once on each machine and phone. No addresses to copy.")
        .shown_while(offers_sign_in),
    Setting::custom("cloud-private", "Account", "Your code stays on your machines", |_, s, _| explainer("shield-check", s))
        .hint("The cloud keeps your account and machine list. Never projects, sessions or code.")
        .shown_while(offers_sign_in),
    Setting::custom("cloud-sign-in", "Account", "Sign in to Zoes Cloud", |d, s, cx| d.sign_in_row(s, cx))
        .hint("Opens your browser \u{b7} GitHub, Google or Apple \u{b7} New here? Signing in creates your account.")
        .shown_while(signed_out),
    Setting::custom("cloud-account", "Account", "Signed in", |d, _, cx| d.holder_row(cx)).shown_while(Account::signed_in),
    Setting::custom("cloud-counts", "Account", "Machines and phones on this account", |d, s, _| d.counts_row(s))
        .hint("Manage them in Machines and Phone & Remote")
        .shown_while(Account::signed_in),
    Setting::custom("cloud-delete", "Delete", "Delete account", |d, s, cx| d.delete_row(s, cx))
        .hint("Signs out every machine and phone")
        .shown_while(Account::signed_in),
];

/// A row led by its icon's tile: the title, a line under it, and its controls.
pub(super) fn tiled_row(tile: impl IntoElement, title: impl IntoElement, line: impl IntoElement, controls: impl IntoIterator<Item = AnyElement>) -> Div {
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(1.))
        .child(div().truncate().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(title))
        .child(div().text_size(px(12.)).line_height(px(16.)).text_color(TEXT_3).child(line));
    div()
        .px(px(14.))
        .py(px(10.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(tile)
        .child(text)
        .child(div().flex().flex_none().items_center().gap(px(8.)).children(controls))
}

pub(super) fn icon_tile(name: &str) -> Div {
    div().size(px(28.)).flex().flex_none().items_center().justify_center().rounded(px(7.)).bg(FILL_2).child(icon(name, 14., TEXT_2))
}

/// A status dot before its words.
pub(super) fn dotted(color: Token, text: impl Into<SharedString>) -> Div {
    div().flex().items_center().gap(px(6.)).child(ui::dot(6., color)).child(text.into())
}

fn explainer(glyph: &str, setting: &'static Setting) -> Div {
    tiled_row(icon_tile(glyph), t(setting.label), setting.hint.unwrap_or_default(), [])
}

fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(px(12.)).line_height(px(16.)).text_color(TEXT_3).child(text.into())
}

fn error_line(text: &str) -> Div {
    div().px(px(14.)).pb(px(10.)).text_size(px(12.)).line_height(px(16.)).text_color(FAILED_TEXT).child(text.to_string())
}

fn small(id: &'static str, label: &'static str) -> Stateful<Div> {
    ui::button(id, ui::Variant::Secondary, None, label).h(px(28.))
}

impl Settings {
    pub(super) fn cloud_page(&mut self, cx: &mut Context<Self>) -> Div {
        let account = self.setting_group(Section::Cloud, "Account", cx);
        let delete = self.cloud.signed_in().then(|| card(vec![self.setting_row(catalog::find("cloud-delete").expect("a row"), cx)]).mt(px(8.)));
        let foot = match self.cloud.stage() {
            Stage::SignedIn { .. } => Some(t("Zoes Cloud keeps your account and your list of machines and phones. Never projects, sessions or code.")),
            Stage::Pending(_) => None,
            _ => Some(t("Zoes works without an account. QR pairing, SSH machines and your phone keep working as they do today.")),
        };
        div().flex().flex_col().gap(px(22.)).children(account).children(delete).children(foot.map(footnote))
    }

    fn sign_in_row(&mut self, setting: &'static Setting, cx: &mut Context<Self>) -> Div {
        let account = &self.cloud;
        let waiting = account.waiting();
        let error = account.error().map(error_line);
        let busy = |label: &'static str| note(label).into_any_element();
        let (hint, control): (Option<String>, AnyElement) = match account.stage() {
            _ if self.side.link_down => (None, busy(t("Checking\u{2026}"))),
            _ if !self.side.cloud_offered => (Some(agents::OUTDATED.into()), div().into_any_element()),
            Stage::Unknown => (None, busy(t("Checking\u{2026}"))),
            Stage::SignedOut if waiting == Some(Verb::Login) => (None, busy(t("Opening your browser\u{2026}"))),
            Stage::Pending(p) => return self.code_card(p.clone(), waiting, error, cx),
            _ => (
                setting.hint.map(str::to_string),
                ui::button("cloud-sign-in", ui::Variant::Primary, None, t("Sign in"))
                    .h(px(28.))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Cloud(Verb::Login))))
                    .into_any_element(),
            ),
        };
        div().flex().flex_col().child(row(t(setting.label), hint.as_deref(), control)).children(error)
    }

    /// "Confirm this code in your browser", its letters, the countdown, and the device being signed in.
    fn code_card(&mut self, p: cloud::Pending, waiting: Option<Verb>, error: Option<Div>, cx: &mut Context<Self>) -> Div {
        self.tick_cloud(p.expires_at, cx);
        let code = p.user_code.clone();
        let copy = ui::icon_button_sized("cloud-copy-code", "copy", 26., TEXT_3)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(code.clone()))));
        let waiting_line = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .child(spinner("cloud-waiting", 12., TEXT_3))
            .child(tf("Waiting for you · expires in {}", &[&p.left(now_ms())]));
        let top = div()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(20.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .text_center()
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(t("Confirm this code in your browser")))
            .child(
                div()
                    .max_w(px(440.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(TEXT_2)
                    .child(tf("Your browser opened {}. Check it shows the same code, then sign in this device.", &[p.page()])),
            )
            .child(div().mt(px(12.)).mb(px(8.)).flex().items_center().gap(px(12.)).child(ui::code_boxes(&p.user_code)).child(copy))
            .child(waiting_line);
        let link = p.link().to_string();
        let again = small("cloud-open-again", t("Open browser again"))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::OpenUrl(link.clone()))));
        let cancel = if waiting == Some(Verb::Cancel) {
            note(t("Cancelling\u{2026}")).into_any_element()
        } else {
            small("cloud-cancel", t("Cancel")).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Cloud(Verb::Cancel)))).into_any_element()
        };
        let device = self.cloud.device_name().to_string();
        let foot =
            row(device, Some(t("The device being signed in")), div().flex().gap(px(8.)).child(again).child(cancel)).border_t(px(0.5)).border_color(SEPARATOR);
        div().flex().flex_col().child(top).child(foot).children(error)
    }

    /// Redraws the countdown each second while this code waits.
    fn tick_cloud(&mut self, expires_at: i64, cx: &mut Context<Self>) {
        if self.cloud_tick.as_ref().is_some_and(|(at, _)| *at == expires_at) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let waiting = this.update(cx, |s, cx| {
                    cx.notify();
                    matches!(s.cloud.stage(), Stage::Pending(p) if p.expires_at == expires_at)
                });
                if !matches!(waiting, Ok(true)) {
                    break;
                }
            }
        });
        self.cloud_tick = Some((expires_at, task));
    }

    fn holder_row(&mut self, cx: &mut Context<Self>) -> Div {
        let (login, line) = match self.cloud.holder() {
            Some(h) => {
                (h.login.clone(), tf("Signed in \u{b7} {} \u{b7} {}", &[&cloud::provider_name(&h.provider), &cloud::since(h.since, now_ms(), &chrono::Local)]))
            }
            None => (String::new(), t("Signed in").into()),
        };
        let avatar = div()
            .size(px(28.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(FILL_2)
            .text_size(px(10.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT_2)
            .child(cloud::initials(&login));
        let control = if self.cloud.waiting() == Some(Verb::Logout) {
            note(t("Signing out\u{2026}")).into_any_element()
        } else {
            small("cloud-sign-out", t("Sign out"))
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Cloud(Verb::Logout))))
                .into_any_element()
        };
        let title = if login.is_empty() { self.cloud.device_name().to_string() } else { format!("@{login}") };
        div().flex().flex_col().child(tiled_row(avatar, title, dotted(SUCCESS, line), [control])).children(self.cloud.error().map(error_line))
    }

    fn counts_row(&mut self, setting: &'static Setting) -> Div {
        let phones = self.cloud.devices().and_then(Result::ok).map(|d| d.iter().filter(|d| d.is_phone()).count());
        let machines = self.cloud.fleet().and_then(Result::ok).map(|f| f.machines.len());
        let (title, line) = match (machines, phones) {
            (Some(m), Some(p)) => (cloud::counts(m, p), setting.hint.unwrap_or_default()),
            _ => (t(setting.label).to_string(), t("Loading\u{2026}")),
        };
        tiled_row(icon_tile("server"), title, line, [])
    }

    fn delete_row(&mut self, setting: &'static Setting, cx: &mut Context<Self>) -> Div {
        if self.cloud.waiting() == Some(Verb::DeleteAccount) {
            return row(t(setting.label), Some("Deleting\u{2026}"), div());
        }
        let login = self.cloud.holder().map(|h| h.login.clone()).unwrap_or_default();
        let title = div().text_color(FAILED_TEXT).child(t(setting.label));
        div().child(
            row(title, setting.hint, icon("chevron-right", 14., TEXT_3))
                .id("cloud-delete")
                .cursor_pointer()
                .hover(|d| d.bg(FILL_1))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Ask(Confirm::DeleteCloudAccount(login.clone()))))),
        )
    }
}

impl Desktop {
    pub(crate) fn on_cloud(&mut self, reply: Reply, cx: &mut Context<Self>) {
        let then = self.settings.update(cx, |s, cx| {
            cx.notify();
            s.cloud.apply(reply)
        });
        if then.list {
            self.list_cloud(cx);
        }
        self.end_skip_once_signed_in(cx);
        self.cloud_machines_changed(cx);
        if let Some(url) = then.open {
            let url = self.sign_in_link(&url, cx);
            self.open_link(&url, cx);
        }
        self.tell_cloud_signed_out(cx);
    }

    pub(crate) fn list_cloud(&mut self, cx: &mut Context<Self>) {
        let machines = self.outbox.local.cloud(Verb::Machines);
        let devices = self.outbox.local.cloud(Verb::Devices);
        self.settings.update(cx, |s, _| {
            s.cloud.listing(machines);
            s.cloud.listing_devices(devices);
        });
    }

    pub(crate) fn cloud_connected(&mut self, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, _| s.cloud.reset());
    }

    pub(crate) fn cloud_ask(&mut self, verb: Verb, cx: &mut Context<Self>) {
        let id = self.outbox.local.cloud(verb);
        self.settings.update(cx, |s, cx| {
            s.cloud.asked(verb, id);
            cx.notify();
        });
    }

    pub(crate) fn cloud_revoke(&mut self, device: &str, cx: &mut Context<Self>) {
        if !self.settings.read(cx).cloud.can_revoke() {
            return;
        }
        let id = self.outbox.local.cloud_revoke(device);
        self.settings.update(cx, |s, cx| {
            s.cloud.revoke(id, device.to_string());
            cx.notify();
        });
    }

    /// A capture runs on the user's Mac, where opening a URL would open their browser.
    pub(crate) fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        if !self.capturing {
            cx.open_url(url);
        }
    }

    /// Another device signed this Mac out: say so once for each time it happened, over whatever is on screen.
    pub(crate) fn tell_cloud_signed_out(&mut self, cx: &mut Context<Self>) {
        if self.overlay.is_some() || self.agents.cloud_offered() {
            return;
        }
        let settings = self.settings.read(cx);
        let Some(notice) = settings.cloud.notice(self.store.cloud_notice_at).cloned() else { return };
        let device = settings.cloud.device_name().to_string();
        self.store.cloud_notice_at = Some(notice.at);
        self.save_soon(cx);
        self.ask(Confirm::CloudSignedOut { by: notice.by.unwrap_or_default(), device, at: notice.at }, cx);
        cx.notify();
    }

    /// The account's machines and devices change from wherever they are, so they're read again each time a page that
    /// shows them opens.
    pub(crate) fn refresh_cloud_on_open(&mut self, cx: &mut Context<Self>) {
        if self.settings.read(cx).cloud.signed_in() {
            self.list_cloud(cx);
        }
        self.tell_cloud_signed_out(cx);
    }
}
