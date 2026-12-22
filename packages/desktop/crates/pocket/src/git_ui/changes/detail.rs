use super::{Changes, ChangesEvent};
use crate::desktop::Desktop;
use crate::git_ui::changes::header::head_button;
use crate::git_ui::diff::At;
use crate::git_ui::diff::detail::{CHANGES_PREVIEW, Head, Mode, blank};
use git::Repo;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use workspace::Doc;

/// The tab a previewed diff opens in.
pub(crate) fn doc(path: &str, at: &At) -> Option<Doc> {
    match at {
        At::Working => Some(Doc::Diff(path.to_string())),
        At::Compare(against) => Some(Doc::CompareFile { against: against.clone(), path: path.to_string() }),
        At::Commit(_) | At::Base(_) => None,
    }
}

impl Changes {
    /// Previews `path` beside the list.
    pub(crate) fn show(&mut self, path: String, at: At, cx: &mut Context<Self>) {
        self.preview = Some((path, at));
        self.detail_menu = false;
        cx.emit(ChangesEvent::Preview);
        cx.notify();
    }

    /// Previews a changed file; a double click opens it in a tab of its own.
    pub(super) fn open_change(&mut self, path: String, pin: bool, cx: &mut Context<Self>) {
        if pin {
            cx.emit(ChangesEvent::OpenDoc(Doc::Diff(path), true));
        } else {
            self.show(path, At::Working, cx);
        }
    }

    pub(crate) fn close_preview(&mut self, cx: &mut Context<Self>) {
        self.preview = None;
        self.detail_menu = false;
        cx.emit(ChangesEvent::Preview);
        cx.notify();
    }

    /// The previewed diff under its head, or what to do while nothing is picked.
    pub(super) fn detail(&mut self, repo: &Repo, cx: &mut Context<Self>) -> Div {
        let picked = self.preview.clone().filter(|(path, at)| *at != At::Working || repo.files.iter().any(|f| f.path == *path));
        let (Some((path, at)), Some(diff)) = (picked, self.inputs.detail.clone()) else {
            return blank("branch", i18n::t("Select a change to see its diff"));
        };
        let files = match &at {
            At::Compare(against) => self.view.get(self.inputs.cwd.as_deref().unwrap_or_default(), against).and_then(|s| s.files.as_deref()),
            _ => Some(repo.files.as_slice()),
        };
        let totals = files.and_then(|f| f.iter().find(|f| f.path == path)).map(|f| (f.added, f.removed));
        let image = crate::explorer::preview::image_format(&path).is_some();
        let seg = (self.mode == Mode::Wide && !image).then(|| {
            ui::segmented_compact(
                vec![(false, i18n::t("Unified")), (true, i18n::t("Split"))],
                self.inputs.split,
                |_, v, cx| cx.emit(ChangesEvent::Split(v)),
                cx,
            )
            .into_any_element()
        });
        let more = self.detail_more(doc(&path, &at), cx);
        let head = Head { path: &path, mode: self.mode, back_to: i18n::t("Changes"), totals }.render(
            seg,
            more,
            Box::new(|this: &mut Self, _, cx| this.close_preview(cx)),
            cx,
        );
        div().flex_1().min_w_0().min_h_0().flex().flex_col().child(head).child(diff)
    }

    fn detail_more(&self, doc: Option<Doc>, cx: &mut Context<Self>) -> AnyElement {
        let open = self.detail_menu;
        let button = ui::popover_trigger(
            head_button("preview-more", "more").when(open, |d| d.bg(FILL_3)),
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.detail_menu = true;
                cx.notify();
            }),
        );
        let menu = ui::pop(div().id("preview-menu"))
            .w(px(200.))
            .p(px(6.))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.detail_menu = false;
                cx.notify();
            }))
            .children(doc.map(|doc| {
                ui::menu_row("preview-open-tab", "external", "Open in tab", None).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.detail_menu = false;
                    cx.emit(ChangesEvent::OpenDoc(doc.clone(), true));
                    cx.notify();
                }))
            }));
        div().relative().child(button).when(open, |d| d.child(ui::dropdown_right(28., ui::menu_in("preview-menu-in", menu)))).into_any_element()
    }
}

impl Desktop {
    /// The diff the Changes panel previews, kept under the panel's own preview key; none while the panel is too narrow to show it.
    pub(super) fn changes_detail(&mut self, cx: &mut Context<Self>) -> Option<gpui_kit::Entity<crate::git_ui::diff::DiffPane>> {
        let (preview, mode) = {
            let c = self.changes.read(cx);
            (c.preview.clone(), c.mode)
        };
        let (path, at) = preview.filter(|_| mode != Mode::Narrow)?;
        Some(self.panel_diff(CHANGES_PREVIEW, path, at, mode, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::doc;
    use crate::git_ui::diff::At;
    use workspace::Doc;

    #[test]
    fn a_previewed_change_opens_in_the_tab_its_comparison_has() {
        assert_eq!(doc("a.rs", &At::Working), Some(Doc::Diff("a.rs".into())));
        assert_eq!(doc("a.rs", &At::Compare("main".into())), Some(Doc::CompareFile { against: "main".into(), path: "a.rs".into() }));
        assert_eq!(doc("a.rs", &At::Commit("abc".into())), None);
    }
}
