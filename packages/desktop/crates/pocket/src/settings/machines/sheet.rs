//! The sheets over the Machines page: adding a machine over SSH, and changing how one is reached.

use super::{form_error, input};
use crate::settings::side::{AddFormSide, EditSide};
use crate::settings::{HostsAct, Settings, SettingsEvent};
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use i18n::{t, tf};
use theme::*;

/// How far below the page's top a sheet hangs, as the share of the window's height.
pub(crate) const SHEET_DROP: f32 = 0.06;

/// "Blank fields use what ~/.ssh/config says for devbox; …", under an alias's fields.
fn alias_note(name: &str) -> String {
    tf("Blank fields use what ~/.ssh/config says for {}; its key and jump host stay as they are.", &[name])
}

const KEYS_NOTE: &str = "Signs in with your SSH keys and ~/.ssh/config.";

fn field(label: &'static str, state: &Entity<InputState>, mono: bool, focused: bool) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(t(label)))
        .child(input(state, mono, focused))
}

/// Two fields side by side: the first takes the room, the second is the port's 96px.
fn with_port(first: Div, port: Div) -> Div {
    div().flex().gap(px(12.)).child(first).child(port.flex_none().w(px(96.)))
}

fn pair(a: Div, b: Div) -> Div {
    div().flex().gap(px(12.)).child(a).child(b)
}

fn note(text: String) -> Div {
    div().text_size(px(12.)).text_color(TEXT_2).child(text)
}

/// What a sheet holds: its title, its fields, and a footer of fine print and buttons.
pub(super) struct Sheet {
    pub id: &'static str,
    pub title: String,
    pub body: Vec<AnyElement>,
    pub fine: String,
    pub buttons: Vec<Stateful<Div>>,
}

/// A sheet hung `top` px down over the page right of `left`, on the window's scrim: its title and close button, its fields, and its footer under a hairline.
pub(super) fn sheet(
    Sheet { id, title, body, fine, buttons }: Sheet,
    close: impl Fn(&mut Settings, &mut Context<Settings>) + Clone + 'static,
    (top, left): (f32, f32),
    cx: &mut Context<Settings>,
) -> Div {
    let shut = close.clone();
    let close_button = div()
        .id(SharedString::from(format!("{id}-close")))
        .size(px(32.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(16.))
        .cursor_pointer()
        .hover(|d| d.bg(FILL_3))
        .child(icon("machine-close", 14., TEXT_2))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| shut(this, cx)));
    let head = div()
        .px(px(16.))
        .pt(px(16.))
        .pb(px(4.))
        .flex()
        .items_start()
        .justify_between()
        .gap(px(12.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title))
        .child(close_button);
    let foot = div()
        .mt(px(16.))
        .px(px(16.))
        .py(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .border_t_1()
        .border_color(HAIRLINE)
        .child(div().flex_1().text_size(px(12.)).text_color(TEXT_2).child(fine))
        .child(div().flex().gap(px(8.)).children(buttons.into_iter().map(ui::large)));
    let card = ui::sheet(div())
        .w(px(560.))
        .line_height(relative(1.45))
        .rounded(px(R_DIALOG))
        .occlude()
        .flex()
        .flex_col()
        .child(head)
        .child(div().pt(px(12.)).px(px(16.)).flex().flex_col().gap(px(16.)).children(body))
        .child(foot);
    let scrim = ui::scrim(SharedString::from(format!("{id}-scrim")))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| close(this, cx)));
    div().absolute().inset_0().child(scrim).child(div().absolute().top(px(top)).left(px(left)).right_0().px(px(16.)).flex().justify_center().child(card))
}

impl Settings {
    /// "Add a machine": where it is, who signs in, and a password only for when it refuses the keys.
    pub(in crate::settings) fn add_sheet(&self, form: &AddFormSide, at: (f32, f32), cx: &mut Context<Self>) -> Div {
        let key = match &form.key_file {
            Some(path) => {
                div().flex().items_center().gap(px(6.)).child(t("Signs in with")).child(div().font_family(MONO).text_color(TEXT).child(path.clone())).child(
                    div()
                        .id("machine-key-clear")
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .cursor_pointer()
                        .hover(|d| d.bg(FILL_3))
                        .child(icon("machine-close", 12., TEXT_2))
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::ClearKeyFile)))),
                )
            }
            None => div().flex().flex_wrap().items_center().gap(px(6.)).child(t(KEYS_NOTE)).child(
                div()
                    .id("machine-key-file")
                    .cursor_pointer()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ACCENT_LINK)
                    .underline()
                    .text_decoration_color(SEPARATOR_STRONG)
                    .hover(|d| d.text_decoration_color(ACCENT_LINK))
                    .child(t("Use a key file\u{2026}"))
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::PickKeyFile)))),
            ),
        };
        let key = key.min_h(px(24.)).text_size(px(12.)).text_color(TEXT_2);
        let body = vec![
            with_port(
                field("Address", &form.address, true, self.has_focus(&form.address, cx)),
                field("Port", &form.port, true, self.has_focus(&form.port, cx)),
            )
            .into_any_element(),
            pair(
                field("Username", &form.user, true, self.has_focus(&form.user, cx)),
                field("Password", &form.password, false, self.has_focus(&form.password, cx)),
            )
            .into_any_element(),
            key.into_any_element(),
        ]
        .into_iter()
        .chain(form.error.clone().map(|e| form_error("machine-add-error", e).into_any_element()))
        .collect();
        let close = |_: &mut Settings, cx: &mut Context<Settings>| cx.emit(SettingsEvent::Hosts(HostsAct::CloseAdd));
        let cancel = ui::button("machine-add-cancel", ui::Variant::Secondary, None, t("Cancel"))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)));
        let connect = ui::button("machine-add-connect", ui::Variant::Primary, None, t("Connect"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::Add))));
        let add = Sheet {
            id: "machine-add",
            title: t("Add a machine").into(),
            body,
            fine: t("Nothing is changed in your ~/.ssh").into(),
            buttons: vec![cancel, connect],
        };
        sheet(add, close, at, cx)
    }

    /// "Edit devbox": where ssh reaches it; saving reconnects.
    pub(in crate::settings) fn edit_sheet(&self, form: &EditSide, at: (f32, f32), cx: &mut Context<Self>) -> Option<Div> {
        let id = form.host.as_ref()?;
        let row = self.side.hosts.rows.iter().find(|r| &r.host.id == id)?;
        let name = row.shown.clone();
        let (alias, line) = match &row.host.target {
            agents::hosts::Target::Alias { name, .. } => (true, alias_note(name)),
            _ => (false, t(KEYS_NOTE).to_string()),
        };
        let fields = match alias {
            true => vec![
                field("Address", &form.address, true, self.has_focus(&form.address, cx)).into_any_element(),
                with_port(field("Username", &form.user, true, self.has_focus(&form.user, cx)), field("Port", &form.port, true, self.has_focus(&form.port, cx)))
                    .into_any_element(),
            ],
            false => vec![
                with_port(
                    field("Address", &form.address, true, self.has_focus(&form.address, cx)),
                    field("Port", &form.port, true, self.has_focus(&form.port, cx)),
                )
                .into_any_element(),
                field("Username", &form.user, true, self.has_focus(&form.user, cx)).into_any_element(),
            ],
        };
        let body = fields
            .into_iter()
            .chain([note(line).into_any_element()])
            .chain(form.error.clone().map(|e| form_error("machine-edit-error", e).into_any_element()))
            .collect();
        let close = |_: &mut Settings, cx: &mut Context<Settings>| cx.emit(SettingsEvent::Hosts(HostsAct::CloseEdit));
        let cancel = ui::button("machine-edit-cancel", ui::Variant::Secondary, None, t("Cancel"))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)));
        let save = ui::button("machine-edit-save", ui::Variant::Primary, None, t("Save"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(SettingsEvent::Hosts(HostsAct::SaveEdit))));
        let edit = Sheet { id: "machine-edit", title: tf("Edit {}", &[&name]), body, fine: tf("Saving reconnects {}.", &[&name]), buttons: vec![cancel, save] };
        Some(sheet(edit, close, at, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::alias_note;

    #[test]
    fn an_alias_says_its_blank_fields_come_from_the_ssh_config() {
        assert_eq!(alias_note("devbox"), "Blank fields use what ~/.ssh/config says for devbox; its key and jump host stay as they are.");
    }
}
