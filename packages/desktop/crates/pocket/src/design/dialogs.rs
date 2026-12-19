use super::{Design, Dialog};
use gpui_kit::component::input::Input;
use gpui_kit::*;
use theme::*;
use ui::Variant;

impl Design {
    /// The open dialog over a scrim that, pressed, cancels it.
    pub(super) fn dialog_view(&self, cx: &mut Context<Self>) -> Option<Div> {
        let dialog = self.dialog.clone()?;
        let cancel = ui::large(ui::button("design-dialog-cancel", Variant::Secondary, None, "Cancel")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.dialog = None;
            cx.notify();
        }));
        let go = |label: &'static str, variant| {
            ui::large(ui::button("design-dialog-go", variant, None, label)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_dialog(cx)))
        };
        let card = match &dialog {
            Dialog::New { designs } => {
                let note = (!designs.is_empty()).then(|| {
                    let n = designs.len();
                    format!("{} will move into it.", if n == 1 { "1 design".to_string() } else { format!("{n} designs") })
                });
                ui::ruled_dialog(None, "New folder", self.name_body(note), [cancel, go("Create", Variant::Primary)])
            }
            Dialog::Rename { .. } => ui::ruled_dialog(None, "Rename folder", self.name_body(None), [cancel, go("Rename", Variant::Primary)]),
            Dialog::Delete { id } => {
                let name = self.folder_name(id).unwrap_or("this folder").to_string();
                let members = self.members_of(id);
                let held = match members {
                    0 => "It holds no designs.".to_string(),
                    1 => "Its 1 design moves to Unfiled.".to_string(),
                    n => format!("Its {n} designs move to Unfiled."),
                };
                let body = [div()
                    .text_size(px(13.))
                    .text_color(TEXT_2)
                    .child(format!("{held} Designs keep their content and projects; only the folder goes."))
                    .into_any_element()];
                ui::ruled_dialog(None, &format!("Delete {name}?"), body, [cancel, go("Delete", Variant::Danger)])
            }
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(ui::scrim("design-scrim").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.dialog = None;
                    cx.notify();
                })))
                .child(card),
        )
    }

    /// The folder name field, its problem and a note under it.
    fn name_body(&self, note: Option<String>) -> Vec<AnyElement> {
        let field = div()
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(9.))
            .bg(SURFACE)
            .border_1()
            .border_color(if self.name_problem.is_some() { FAILED } else { ACCENT_RING })
            .text_size(px(13.5))
            .child(div().flex_1().min_w_0().child(Input::new(&self.name).appearance(false).p_0()));
        let problem = div().min_h(px(16.)).text_size(px(12.)).text_color(FAILED_TEXT).children(self.name_problem);
        let mut out = vec![field.into_any_element(), problem.into_any_element()];
        out.extend(note.map(|n| div().text_size(px(12.5)).text_color(TEXT_3).child(n).into_any_element()));
        out
    }
}
