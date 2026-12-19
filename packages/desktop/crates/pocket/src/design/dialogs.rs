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
                let shown = self.view.tiles.iter().find(|t| t.folder.as_deref() == Some(id.as_str())).map_or(0, |t| t.designs);
                let held = held_line(members, members.saturating_sub(shown));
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

/// What deleting a folder does to its members, counting those the filters hide.
fn held_line(members: usize, hidden: usize) -> String {
    let moved = match members {
        0 => return "It holds no designs.".to_string(),
        1 => "Its 1 design moves to Unfiled".to_string(),
        n => format!("Its {n} designs move to Unfiled"),
    };
    match hidden {
        0 => format!("{moved}."),
        h if h == members => format!("{moved}, all hidden by your filters."),
        h => format!("{moved}, including {h} hidden by your filters."),
    }
}

#[cfg(test)]
mod tests {
    use super::held_line;

    #[test]
    fn an_empty_folder_says_it_holds_nothing() {
        assert_eq!(held_line(0, 0), "It holds no designs.");
    }

    #[test]
    fn members_are_counted_whether_or_not_the_filters_show_them() {
        assert_eq!(held_line(1, 0), "Its 1 design moves to Unfiled.");
        assert_eq!(held_line(3, 0), "Its 3 designs move to Unfiled.");
        assert_eq!(held_line(2, 1), "Its 2 designs move to Unfiled, including 1 hidden by your filters.");
    }

    #[test]
    fn a_folder_the_filters_hide_whole_says_so() {
        assert_eq!(held_line(2, 2), "Its 2 designs move to Unfiled, all hidden by your filters.");
    }
}
