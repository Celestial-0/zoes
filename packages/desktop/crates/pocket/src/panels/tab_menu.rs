use super::frame::{NewTab, PanelRow};
use super::tab_face::{panel_icon, panel_label};
use super::{Panels, PanelsEvent};
use gpui_kit::*;
use std::time::{Duration, Instant};
use theme::*;
use workspace::{Panel, Place};

/// What a + menu row drag carries. The marks and the ghost show where it goes, so the drag has no preview.
pub(super) struct DragRow;

/// Whether a menu row named `name` matches what was typed, every word of it, in any case.
fn matches(query: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    query.split_whitespace().all(|w| name.contains(&w.to_lowercase()))
}

/// The panels the + menu lists for `query`, in order. Sessions has its place in `Panel::ALL` for its ⌥⌘ key but no row.
pub(super) fn menu_panels(query: &str) -> Vec<Panel> {
    Panel::ALL.into_iter().filter(|p| *p != Panel::Sessions && matches(query, panel_label(*p))).collect()
}

/// How long a shut + menu stays drawn, as long as `ui::menu_pop_out` runs.
const LEAVE: Duration = Duration::from_millis(180);

/// What the open + menu showed, kept to draw it on its way out.
pub(super) struct Look {
    rows: Vec<PanelRow>,
    query: String,
    pub(super) right: bool,
}

/// The + menu last drawn open: its place, what it showed, and when it shut.
pub(super) struct Fade<T>(Option<(Place, T, Option<Instant>)>);

impl<T> Default for Fade<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> Fade<T> {
    pub(super) fn open(&mut self, place: Place, look: T) {
        self.0 = Some((place, look, None));
    }

    pub(super) fn shut(&mut self, now: Instant) {
        if let Some((_, _, since)) = self.0.as_mut() {
            since.get_or_insert(now);
        }
    }

    /// What `place`'s shut menu still draws while it fades; `None` once gone.
    pub(super) fn leaving(&mut self, place: Place, now: Instant) -> Option<&T> {
        let (_, _, since) = self.0.as_mut().filter(|(at, ..)| *at == place)?;
        if now.duration_since(*since.get_or_insert(now)) >= LEAVE {
            self.0 = None;
        }
        self.0.as_ref().filter(|(at, ..)| *at == place).map(|(_, look, _)| look)
    }
}

/// A menu row's face, with nothing to press.
fn row_face(r: &PanelRow) -> Div {
    let count = (r.count > 0).then(|| div().text_size(px(11.5)).text_color(TEXT_4).child(r.count.to_string()));
    let check = r.open.then(|| div().w(px(14.)).flex().justify_center().child(icon("check", 13., TEXT)));
    div()
        .h(px(32.))
        .w_full()
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.))
        .rounded(px(7.))
        .text_size(px(13.))
        .text_color(TEXT)
        .child(icon(panel_icon(r.panel), 15., TEXT_2))
        .child(div().whitespace_nowrap().child(panel_label(r.panel)))
        .child(
            div()
                .ml_auto()
                .flex()
                .items_center()
                .gap(px(10.))
                .children(count)
                .children(r.diff.map(|(a, d)| ui::meta_diff(a, d, 11.5)))
                .children(check)
                .children(r.key.as_deref().map(ui::kbd)),
        )
}

fn search_face(field: impl IntoElement) -> Div {
    div()
        .h(px(32.))
        .px(px(8.))
        .mb(px(4.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .border_b(px(0.5))
        .border_color(SEPARATOR)
        .child(icon("search", 13., TEXT_3))
        .child(div().flex_1().min_w_0().child(field))
}

fn frame<E: Styled>(menu: E) -> E {
    ui::pop(menu).w(px(280.)).p(px(6.)).flex().flex_col()
}

/// A shut menu on its way out: drawn as it was, taking no pointer or keys.
pub(super) fn leaving_view(look: &Look) -> Div {
    let typed = !look.query.is_empty();
    let field = div().text_size(px(13.)).text_color(if typed { TEXT } else { TEXT_4 }).child(if typed { look.query.clone() } else { i18n::t("Search").into() });
    frame(div()).child(search_face(field)).children(look.rows.iter().map(row_face))
}

impl Panels {
    pub(super) fn query(&self, cx: &App) -> String {
        self.search.as_ref().map(|s| s.read(cx).value().to_string()).unwrap_or_default()
    }

    /// What the + menu lists now, hung leftward if `menu_right`.
    pub(super) fn menu_look(&self, rows: Option<&NewTab>, cx: &App) -> Look {
        let rows = rows.map_or(&[][..], |r| r.panels.as_slice());
        let query = self.query(cx);
        let rows = menu_panels(&query).into_iter().filter_map(|panel| rows.iter().find(|r| r.panel == panel).cloned()).collect();
        Look { rows, query, right: self.menu_right }
    }

    pub(super) fn tab_menu_view(&self, place: Place, look: &Look, cx: &mut Context<Self>) -> Stateful<Div> {
        let items: Vec<Stateful<Div>> = look
            .rows
            .iter()
            .map(|r| {
                let panel = r.panel;
                row_face(r)
                    .id(("tab-menu-panel", panel.key() as usize))
                    .cursor_pointer()
                    .hover(|s| s.bg(FILL_2))
                    .active(|s| s.bg(FILL_3))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(PanelsEvent::Panel(panel, place))))
                    .on_drag(DragRow, {
                        let this = cx.weak_entity();
                        move |_, _, _, cx| {
                            this.update(cx, |this, cx| {
                                (this.menu, this.row) = (None, Some(panel));
                                cx.emit(PanelsEvent::Freeze);
                                cx.notify();
                            })
                            .ok();
                            cx.new(|_| EmptyView)
                        }
                    })
            })
            .collect();
        let search = self.search.as_ref().map(|s| search_face(gpui_kit::component::input::Input::new(s).appearance(false).p_0().text_size(px(13.))));
        frame(div().id("tab-menu")).occlude().children(search).children(items).on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.menu = None;
            cx.notify();
        }))
    }

    /// Enter in the + menu's search: opens the first row it still lists.
    pub(super) fn pick_first(&mut self, cx: &mut Context<Self>) {
        let (Some(place), Some(panel)) = (self.menu, menu_panels(&self.query(cx)).first().copied()) else { return };
        cx.emit(PanelsEvent::Panel(panel, place));
    }
}

#[cfg(test)]
mod tests {
    use super::{Fade, LEAVE, matches, menu_panels};
    use std::time::{Duration, Instant};
    use workspace::{Panel, Place};

    #[test]
    fn a_menu_row_matches_when_each_typed_word_is_in_its_name() {
        assert!(matches("", "Files") && matches("pull req", "Pull request") && matches("FILE", "Files"));
        assert!(!matches("pull files", "Pull request"));
    }

    #[test]
    fn the_menu_lists_every_panel_but_sessions_in_order_and_filters_by_label() {
        assert_eq!(menu_panels(""), [Panel::Files, Panel::Changes, Panel::PullRequest, Panel::Browser, Panel::Terminal, Panel::Simulator, Panel::Sidechat]);
        assert_eq!(menu_panels("er"), [Panel::Browser, Panel::Terminal]);
        assert_eq!(menu_panels("sess"), []);
    }

    #[test]
    fn a_menu_not_drawn_while_it_faded_is_gone() {
        let (here, t) = (Place::Pane(Some(0)), Instant::now());
        let mut fade = Fade::default();
        fade.open(here, 7);
        fade.shut(t);
        assert_eq!(fade.leaving(here, t + LEAVE), None);
    }

    #[test]
    fn a_shut_menu_stays_drawn_where_it_was_until_its_fade_ends() {
        let (here, there) = (Place::Pane(Some(0)), Place::Pane(Some(1)));
        let t = Instant::now();
        let mut fade = Fade::default();
        assert_eq!(fade.leaving(here, t), None::<&u8>);
        fade.open(here, 7);
        assert_eq!(fade.leaving(there, t), None);
        assert_eq!(fade.leaving(here, t), Some(&7));
        assert_eq!(fade.leaving(here, t + LEAVE - Duration::from_millis(1)), Some(&7));
        assert_eq!(fade.leaving(here, t + LEAVE), None);
        assert_eq!(fade.leaving(here, t), None);
    }
}
