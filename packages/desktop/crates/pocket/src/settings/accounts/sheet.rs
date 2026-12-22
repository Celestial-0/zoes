use super::super::side::SignInSide;
use super::super::{AccountsAct, Section, Settings, SettingsEvent, field_box};
use super::enter_visible;
use crate::accounts;
use gpui_kit::component::input::Input;
use gpui_kit::*;
use i18n::{t, tf};
use theme::*;
use ui::Variant;

/// The sheet's title, as the design words it.
fn title(provider: &str, machine: &str, account: &str) -> String {
    let name = provider_name(provider);
    if account.is_empty() { tf("Add a {} account on {}", &[name, machine]) } else { tf("Sign in again to {} on {}", &[name, machine]) }
}

impl Settings {
    /// Whether the sign-in sheet shows over this page.
    pub(crate) fn signing_in(&self) -> bool {
        self.section == Section::Accounts && self.side.accounts.machines.iter().any(|m| !m.signins.is_empty())
    }

    /// Cancels the sign-in the sheet shows; false when none shows.
    pub(crate) fn cancel_sign_in(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((host, provider)) =
            self.side.accounts.machines.iter().filter(|_| self.signing_in()).find_map(|m| m.signins.first().map(|s| (m.host.clone(), s.provider.clone())))
        else {
            return false;
        };
        cx.emit(SettingsEvent::Accounts(AccountsAct::Cancel { host, provider }));
        true
    }

    /// The first sign-in running on any machine, over Settings; the next shows once it ends.
    pub(crate) fn sign_in_sheet(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (m, s) = self.side.accounts.machines.iter().find_map(|m| m.signins.first().map(|s| (m, s)))?;
        let body = self.sign_in_body(&m.host, &m.name, s, cx);
        let (host, provider) = (m.host.clone(), s.provider.clone());
        let close = ui::icon_button_sized("signin-close", "x", 24., TEXT_3).on_click(cx.listener({
            let (host, provider) = (host.clone(), provider.clone());
            move |_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Accounts(AccountsAct::Cancel { host: host.clone(), provider: provider.clone() }))
        }));
        let head = div()
            .flex()
            .items_center()
            .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title(&s.provider, &m.title, &s.account)))
            .child(close);
        let cancel = ui::large(ui::button("signin-cancel", Variant::Secondary, None, t("Cancel"))).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(SettingsEvent::Accounts(AccountsAct::Cancel { host: host.clone(), provider: provider.clone() }))
        }));
        let foot = div().px(px(16.)).py(px(12.)).flex().justify_end().border_t(px(0.5)).border_color(SEPARATOR).child(cancel);
        let sheet = ui::sheet(div().w(px(520.)).flex().flex_col())
            .rounded(px(R_DIALOG))
            .occlude()
            .child(div().px(px(20.)).pt(px(16.)).pb(px(18.)).flex().flex_col().gap(px(14.)).child(head).child(body))
            .child(foot);
        Some(
            div()
                .absolute()
                .inset_0()
                .child(ui::scrim("signin-backdrop"))
                .child(div().absolute().top(px(120.)).left_0().right_0().flex().justify_center().child(sheet)),
        )
    }

    pub(crate) fn composer_sign_in(&self, host: &accounts::Host, machine: &str, s: &SignInSide, cx: &mut Context<Self>) -> Div {
        let body = self.sign_in_body(host, machine, s, cx);
        let (host, provider) = (host.clone(), s.provider.clone());
        let cancel = move |_: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
            cx.emit(SettingsEvent::Accounts(AccountsAct::Cancel { host: host.clone(), provider: provider.clone() }));
        };
        let close = ui::icon_button_sized("composer-signin-close", "x", 24., TEXT_3).on_click(cx.listener(cancel.clone()));
        let footer = ui::large(ui::button("composer-signin-cancel", Variant::Secondary, None, t("Cancel"))).on_click(cx.listener(cancel.clone()));
        let sheet = ui::sheet(div().w(px(560.)).flex().flex_col())
            .rounded(px(R_DIALOG))
            .occlude()
            .child(
                div()
                    .px(px(20.))
                    .pt(px(16.))
                    .pb(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(14.))
                                    .child(tf("Sign in to {} on {}", &[provider_name(&s.provider), machine])),
                            )
                            .child(close),
                    )
                    .child(body),
            )
            .child(div().px(px(16.)).py(px(12.)).border_t(px(0.5)).border_color(SEPARATOR).flex().justify_end().child(footer));
        div()
            .absolute()
            .inset_0()
            .child(ui::scrim("composer-signin-scrim").on_click(cx.listener(cancel.clone())))
            .child(div().absolute().top(px(120.)).left_0().right_0().flex().justify_center().child(sheet))
    }

    /// What the sign-in waits for, the link and code it printed, a field for a code to type back, and its terminal's lines on demand.
    pub(in crate::settings) fn sign_in_body(&self, host: &accounts::Host, machine: &str, s: &SignInSide, cx: &mut Context<Self>) -> Div {
        let (host, provider) = (host.clone(), s.provider.clone());
        let (code_input, output_open, lines) = (s.code.clone(), s.output_open, s.lines.clone());
        let (link, device) = (accounts::sign_in_link(&lines), accounts::device_code(&lines));
        let id = |part: &str| SharedString::from(format!("signin-{}-{provider}-{part}", host.as_deref().unwrap_or_default()));
        let waiting = match &device {
            Some(_) => tf("Enter this code in your browser to sign in to {}\u{2026}", &[provider_name(&provider)]),
            None => tf("Finish signing in to {} in your browser\u{2026}", &[provider_name(&provider)]),
        };
        let status = div()
            .flex()
            .items_center()
            .gap(px(9.))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT)
            .child(spinner(id("spin"), 13., TEXT_3))
            .child(div().min_w_0().truncate().child(waiting))
            .child(div().flex_none().ml_auto().font_weight(FontWeight::NORMAL).text_size(px(12.)).text_color(TEXT_3).child(machine.to_string()));
        let device = device.map(|code| {
            let copy = code.clone();
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().font_family(MONO).text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(code))
                .child(
                    small(id("copy-code"), Variant::Secondary, Some("copy"), t("Copy code"))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())))),
                )
        });
        let links = link.map(|link| {
            let copy = link.clone();
            [
                small(id("open"), Variant::Secondary, Some("external"), t("Open again"))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&link))),
                small(id("copy"), Variant::Ghost, Some("link"), t("Copy link"))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())))),
            ]
        });
        // Codex signs in with a code typed into the browser, so only Claude can be handed one back.
        let paste = agents::providers::get(&provider).is_some_and(|b| b.pastes_code).then(|| {
            let enter = enter_visible(code_input.read(cx).value().as_ref()).then(|| {
                let (host, provider) = (host.clone(), provider.clone());
                div()
                    .id(id("send"))
                    .h(px(20.))
                    .px(px(7.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .rounded(px(5.))
                    .bg(TEXT)
                    .cursor_pointer()
                    .tab_index(0)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ON_TEXT)
                    .whitespace_nowrap()
                    .child(t("\u{21a9} Enter"))
                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t("Send the code (\u{21a9})")).build(window, cx))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.emit(SettingsEvent::Accounts(AccountsAct::SendCode { host: host.clone(), provider: provider.clone() }))
                    }))
            });
            let field = div().flex_1().min_w_0().child(Input::new(&code_input).appearance(false).p_0().font_family(MONO).text_size(px(12.)));
            field_box().w(px(250.)).h(px(30.)).pr(px(3.)).child(field).children(enter.map(super::super::focus_ring))
        });
        let actions = div().flex().flex_wrap().items_center().gap(px(6.)).children(links.into_iter().flatten()).children(paste);
        let (open_host, open_provider) = (host.clone(), provider.clone());
        let toggle = div()
            .id(id("output"))
            .flex()
            .items_center()
            .gap(px(5.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .cursor_pointer()
            .hover(|d| d.text_color(TEXT))
            .child(icon(if output_open { "chevron-down" } else { "chevron-right" }, 11., TEXT_4))
            .child(t("Terminal output"))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(SettingsEvent::Accounts(AccountsAct::ToggleOutput { host: open_host.clone(), provider: open_provider.clone() }))
            }));
        let output = output_open.then(|| {
            div()
                .p(px(10.))
                .rounded(px(8.))
                .bg(FILL_2)
                .font_family(MONO)
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(TEXT_BODY)
                .children(lines.into_iter().map(|l| div().min_h(px(18.)).child(l)))
        });
        div().flex().flex_col().gap(px(16.)).child(status).children(device).child(actions).child(div().flex().child(toggle)).children(output)
    }
}

/// A button of the row-action size.
fn small(id: SharedString, variant: Variant, glyph: Option<&str>, label: &'static str) -> Stateful<Div> {
    ui::button(id, variant, glyph, label).h(px(24.)).px(px(10.)).text_size(px(12.))
}

#[cfg(test)]
mod tests {
    use super::title;

    #[test]
    fn the_sheet_says_whether_it_adds_an_account_or_signs_one_in_again() {
        assert_eq!(title("claude", "This Mac", ""), "Add a Claude Code account on This Mac");
        assert_eq!(title("codex", "devbox", "work"), "Sign in again to Codex on devbox");
    }
}
