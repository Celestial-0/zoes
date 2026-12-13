use super::branch_of;
use super::groups::{self, Entry, Group, Row};
use crate::desktop::Desktop;
use crate::desktop::chrome::RowMenu;
use crate::sidebar::row_menu::{MenuEvent, menu_button};
use crate::status::Status;
use crate::util::now_ms;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;
use theme::*;

const FOLD: Duration = Duration::from_millis(150);

impl Desktop {
    /// The current project's worktrees, as (path, branch).
    pub(crate) fn project_trees(&self) -> Vec<(String, String)> {
        let Some(p) = self.project.as_deref() else { return Vec::new() };
        let trees = self.listed_trees(p).or_else(|| self.worktrees.get(p).cloned()).unwrap_or_default();
        trees.into_iter().map(|t| (t.path, t.branch)).collect()
    }

    /// Every session of the current project, across its worktrees.
    fn side_rows(&self, cx: &App) -> Vec<Row> {
        let Some(project) = self.project.as_deref() else { return Vec::new() };
        let trees = self.project_trees();
        let (selected, now) = (self.session(), now_ms());
        self.cards(project, cx)
            .into_iter()
            .map(|c| {
                let repo = self.repos.get(&c.cwd);
                let (added, removed) = repo.map(|r| r.totals).unwrap_or_default();
                let branch = branch_of(&c.cwd, &trees).map(str::to_string).or_else(|| repo.map(|r| r.branch.clone())).unwrap_or_default();
                Row {
                    selected: selected == Some(c.id.as_str()),
                    agent: self.agent_name(&c.provider),
                    status: c.status,
                    pinned: c.pinned,
                    added,
                    removed,
                    branch,
                    when: groups::when(c.at, now),
                    provider: c.provider,
                    title: c.title,
                    id: c.id,
                }
            })
            .collect()
    }

    pub(super) fn side_sessions(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.side_panel.search.read(cx).value().to_string();
        let entries = groups::entries(self.side_rows(cx), &query, &self.side_panel.folded);
        self.side_panel.relist(entries);
        let search = div()
            .h(px(32.))
            .flex_none()
            .mb(px(4.))
            .px(px(9.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(FILL_1)
            .text_color(TEXT_3)
            .child(icon("search", 13., TEXT_3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.))
                    .text_color(TEXT)
                    .child(Input::new(&self.side_panel.search).appearance(false).p_0().text_size(px(13.))),
            );
        let rows = list(
            self.side_panel.list.clone(),
            cx.processor(|this, ix, _, cx| match this.side_panel.entries.get(ix).cloned() {
                Some(Entry::Head { group, count, folded }) => this.side_head(group, count, folded, cx),
                Some(Entry::Row(row)) => this.side_row(ix, row, cx),
                None => div().into_any_element(),
            }),
        )
        .flex_1()
        .min_h_0();
        div().flex_1().min_h_0().p(px(6.)).flex().flex_col().child(search).child(rows).into_any_element()
    }

    fn side_head(&self, group: Group, count: usize, folded: bool, cx: &mut Context<Self>) -> AnyElement {
        let turned = |t: f32| Transformation::rotate(radians(-std::f32::consts::FRAC_PI_2 * t));
        let chevron = icon("chevron-down", 11., TEXT_4);
        let chevron = if cx.reduce_motion() || self.side_panel.turned != Some(group) {
            chevron.with_transformation(turned(if folded { 1. } else { 0. })).into_any_element()
        } else {
            chevron
                .with_animation(
                    (SharedString::from(format!("side-fold-{}", group.label())), folded as usize),
                    Animation::new(FOLD).with_easing(ui::ease::cubic_bezier(0., 0., 0.58, 1.)),
                    move |c, t| c.with_transformation(turned(if folded { t } else { 1. - t })),
                )
                .into_any_element()
        };
        let head = div()
            .id(SharedString::from(format!("side-group-{}", group.label())))
            .w_full()
            .h(px(26.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(TEXT_3)
            .hover(|s| s.bg(FILL_1).text_color(TEXT_BODY))
            .child(div().size(px(11.)).flex().items_center().justify_center().child(chevron))
            .child(group.label())
            .child(div().text_color(TEXT_4).font_weight(FontWeight::MEDIUM).child(count.to_string()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.side_panel.fold(group);
                cx.notify();
            }));
        // Padding, not margin: `list` sizes an item without its margin, so a margin overlaps the next row.
        div().w_full().pt(px(6.)).pb(px(2.)).child(head).into_any_element()
    }

    fn side_row(&self, ix: usize, r: Row, cx: &mut Context<Self>) -> AnyElement {
        let menu = RowMenu::Session(r.id.clone());
        let shown = self.row_menu.as_ref().filter(|m| **m == menu).and(self.menu_frame(cx)).filter(|f| f.at.is_some());
        // Only its popover shows, at the pointer: the menu opens from a right-click, never from a button on the row.
        let pop = shown
            .map(|frame| div().absolute().size_0().overflow_hidden().child(menu_button(&r.id, menu.clone(), Some(&frame), false, Self::on_menu_event, cx)));
        let diff = (r.added > 0 || r.removed > 0).then(|| {
            div()
                .flex()
                .flex_none()
                .gap(px(4.))
                .font_family(MONO)
                .text_size(px(11.5))
                .child(div().text_color(SUCCESS_TEXT).child(format!("+{}", r.added)))
                .child(div().text_color(FAILED_TEXT).child(format!("\u{2212}{}", r.removed)))
        });
        let line1 = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .min_w_0()
            .whitespace_nowrap()
            .line_height(px(18.2))
            .child(div().size(px(15.)).flex().flex_none().items_center().justify_center().child(provider_icon(&r.provider, 15., TEXT)))
            .child(div().flex_1().min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(TEXT).child(r.title))
            .children(diff)
            .child(status(ix, r.status, cx.reduce_motion()));
        let line2 = div()
            .pl(px(23.))
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .whitespace_nowrap()
            .text_size(px(12.))
            .line_height(px(16.8))
            .text_color(TEXT_4)
            .child(icon("branch", 11., TEXT_5))
            .child(div().min_w_0().truncate().child(r.branch))
            .child("\u{b7}")
            .child(div().flex_none().child(r.when));
        let id = r.id.clone();
        div()
            .id(("side-session", ix))
            .relative()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(8.))
            .py(px(7.))
            .rounded(px(8.))
            .cursor_pointer()
            .map(|d| if r.selected { d.bg(FILL_2) } else { d.hover(|s| s.bg(FILL_1)) })
            .child(line1)
            .child(line2)
            .children(pop)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| this.on_menu_event(MenuEvent::Context(menu.clone(), e.position), window, cx)),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.focus_agent(&id, window, cx)))
            .into_any_element()
    }
}

/// A row's status: its glyph, then its word.
fn status(ix: usize, status: Status, still: bool) -> Div {
    let (glyph, word): (AnyElement, Token) = match status {
        Status::Working if still => (gradient_still(11.).into_any_element(), ACCENT),
        Status::Working => (gradient_spinner(("side-spinner", ix), 11.).into_any_element(), ACCENT),
        Status::NeedsYou => (dot_matrix(11., WAITING, MATRIX_FULL).into_any_element(), WAITING),
        Status::Failed => (dot_matrix(11., FAILED, MATRIX_CROSS).into_any_element(), FAILED_TEXT),
        Status::Done => (dot_matrix(11., SUCCESS, MATRIX_FULL).into_any_element(), SUCCESS_TEXT),
        Status::Idle => (dot_matrix(11., TEXT_3, 0).into_any_element(), TEXT_4),
    };
    div().flex().flex_none().justify_end().items_center().gap(px(5.)).text_size(px(12.)).text_color(word).child(glyph).child(status.label())
}
