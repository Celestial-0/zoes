use super::{Design, Dialog};
use gpui_kit::component::input::Input;
use gpui_kit::*;
use theme::*;
use ui::Variant;

fn sheet(title: &str, body: Vec<AnyElement>, buttons: [Stateful<Div>; 2]) -> Div {
    div().absolute().inset_0().flex().items_center().justify_center().child(
        ui::sheet(div().w(px(360.)).max_w(relative(0.94)).p(px(18.)).flex().flex_col())
            .rounded(px(11.))
            .occlude()
            .child(div().mb(px(14.)).text_size(px(15.)).line_height(px(21.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title.to_string()))
            .children(body)
            .child(div().mt(px(18.)).flex().justify_end().gap(px(8.)).children(buttons)),
    )
}

fn small(b: Stateful<Div>) -> Stateful<Div> {
    b.h(px(26.)).px(px(10.)).rounded(px(8.)).text_size(px(12.))
}

impl Design {
    /// The open dialog over a scrim on the whole window that, pressed, cancels it.
    pub(super) fn dialog_view(&self, window: Size<Pixels>, cx: &mut Context<Self>) -> Option<Deferred> {
        let dialog = self.dialog.clone()?;
        let cancel = small(ui::button("design-dialog-cancel", Variant::Secondary, None, "Cancel")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.dialog = None;
            cx.notify();
        }));
        let go = |label: &'static str, variant| {
            small(ui::button("design-dialog-go", variant, None, label)).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.submit_dialog(cx)))
        };
        let card = match &dialog {
            Dialog::New { designs } => {
                let note = match designs.len() {
                    0 => None,
                    1 => Some("1 design will move into it. It stays in its original project.".to_string()),
                    n => Some(format!("{n} designs will move into it. Each stays in its original project.")),
                };
                sheet("New folder", self.name_body(note, cx), [cancel, go("Create", Variant::Primary)])
            }
            Dialog::Rename { .. } => sheet("Rename folder", self.name_body(None, cx), [cancel, go("Rename", Variant::Primary)]),
            Dialog::Delete { id } => {
                let name = self.folder_name(id).unwrap_or("this folder").to_string();
                let members = self.members_of(id);
                let shown = self.view.tiles.iter().find(|t| t.folder.as_deref() == Some(id.as_str())).map_or(0, |t| t.designs);
                let held = held_line(members, members.saturating_sub(shown));
                let body = vec![
                    div()
                        .text_size(px(13.))
                        .text_color(TEXT_2)
                        .child(format!("{held} Designs keep their content and projects; only the folder goes."))
                        .into_any_element(),
                ];
                sheet(&format!("Delete {name}?"), body, [cancel, go("Delete", Variant::Danger)])
            }
        };
        let over = div()
            .relative()
            .w(window.width)
            .h(window.height)
            .child(ui::scrim("design-scrim").on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.dialog = None;
                cx.notify();
            })))
            .child(card);
        Some(deferred(anchored().position(Point::default()).child(over)).with_priority(2))
    }

    /// The name field over what is wrong with the name, or else `note`.
    fn name_body(&self, note: Option<String>, cx: &App) -> Vec<AnyElement> {
        let ring = if self.name_problem.is_some() { FAILED.into() } else { Hsla::from(INDIGO).opacity(0.47) };
        let field = div()
            .h(px(36.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(SURFACE_SOLID)
            .border_1()
            .border_color(SEPARATOR_STRONG)
            .shadow(vec![ui::ring(ring, 2.)])
            .text_size(px(13.))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    // The input's own placeholder is as bright as body text on this sheet, and reads as a name already typed.
                    .children(
                        self.name.read(cx).value().is_empty().then(|| div().absolute().inset_0().flex().items_center().text_color(TEXT_4).child("Folder name")),
                    )
                    .child(Input::new(&self.name).appearance(false).p_0()),
            );
        let note = note.unwrap_or_else(|| "Designs from different projects can share a folder. Each stays in its original project.".to_string());
        let (line, ink) = self.name_problem.map_or((note, TEXT_3), |p| (p.to_string(), FAILED_TEXT));
        let under = div().mt(px(10.)).min_h(px(34.)).text_size(px(12.)).line_height(px(17.)).text_color(ink).child(line);
        vec![field.into_any_element(), under.into_any_element()]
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
