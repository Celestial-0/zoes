use super::Changes;
use super::compare::{Choice, Segment, TurnChoice};
use crate::automations::logic::clock;
use crate::modals::new_session::picker::menu_input;
use chrono::Local;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use store::scope::{Against, Scope};
use theme::*;

const TURN_ROW_H: f32 = 40.;
/// How many turn rows show before the list scrolls; the half row says there are more.
const TURN_ROWS: f32 = 4.5;

impl Changes {
    /// Uncommitted, Turns and Branch as one switch, and under Turns the turns to pick from.
    pub(super) fn scope_bar(&self, scope: &Scope, against: Option<&str>, cx: &mut Context<Self>) -> Div {
        let picked = Segment::of(scope);
        let turns = &self.inputs.turns;
        let open = self.compare_menu && picked == Segment::Branch;

        let uncommitted =
            segment("scope-uncommitted", picked == Segment::Uncommitted).child(label("Uncommitted")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.compare_menu = false;
                this.change_scope(|s| s.compare = false, cx);
            }));
        let newest = turns.first().map(TurnChoice::against);
        let turns_segment = (newest.is_some() || picked == Segment::Turns).then(|| {
            segment("scope-turns", picked == Segment::Turns)
                .child(label("Turns"))
                .child(div().flex_none().text_color(TEXT_3).child(turns.len().to_string()))
                .when_some(newest.filter(|_| picked != Segment::Turns), |d, newest| {
                    d.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_compare(newest.clone(), cx)))
                })
        });
        let branch = if picked == Segment::Branch {
            ui::popover_trigger(
                segment("changes-scope", true)
                    .when(open, |d| d.bg(FILL_3))
                    .child(div().min_w_0().max_w(px(170.)).truncate().font_family(MONO).text_size(px(11.5)).child(against.unwrap_or("base").to_string()))
                    .child(icon("chevron-down", 11., TEXT_2)),
                open,
                cx.listener(|this, _: &MouseDownEvent, window, cx| this.toggle_compare_menu(window, cx)),
            )
        } else {
            segment("scope-branch", false).child(label("Branch")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_compare(Against::Base, cx)))
        };
        let switch = div().p(px(2.)).flex().min_w_0().gap(px(1.)).rounded(px(8.)).bg(FILL_1).child(uncommitted).children(turns_segment).child(branch);
        let bar = div().h(px(30.)).flex_none().pl(px(9.)).pr(px(14.)).flex().items_center().child(
            div()
                .relative()
                .min_w_0()
                .flex()
                .child(switch)
                .when(open, |d| d.child(ui::dropdown(30., ui::menu_in("compare-menu-in", self.branch_menu(scope, cx))))),
        );
        let list = (picked == Segment::Turns && !turns.is_empty()).then(|| self.turn_list(scope, cx));
        div().flex_none().flex().flex_col().gap(px(4.)).child(bar).children(list)
    }

    /// The worktree's ended turns, newest first, the picked one marked.
    fn turn_list(&self, scope: &Scope, cx: &mut Context<Self>) -> Stateful<Div> {
        let turns = &self.inputs.turns;
        let picked = match &scope.against {
            Against::Turn { range, .. } => Some(range.as_str()),
            _ => None,
        };
        let many_chats = turns.iter().any(|t| t.chat != turns[0].chat);
        let rows = turns.iter().enumerate().map(|(n, t)| {
            let against = t.against();
            turn_row(n, t, picked == Some(t.range.as_str()), many_chats)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_compare(against.clone(), cx)))
        });
        div()
            .id("turn-list")
            .mx(px(10.))
            .mb(px(4.))
            .p(px(3.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(1.))
            .rounded(px(8.))
            .border_1()
            .border_color(HAIRLINE)
            .max_h(px(TURN_ROW_H * TURN_ROWS + 6.))
            .overflow_y_scroll()
            .track_scroll(&self.turn_scroll)
            .children(rows)
    }

    /// The branches to compare against found by the search.
    fn branch_menu(&self, scope: &Scope, cx: &mut Context<Self>) -> Stateful<Div> {
        let rows = self.compare_choices(cx).into_iter().enumerate().map(|(n, choice)| {
            let (label, meta) = match &choice {
                Choice::Base(b) => (b.clone(), Some(i18n::t("base").to_string())),
                Choice::Branch(b) => (b.clone(), None),
            };
            let chosen = scope.compare && choice.against() == scope.against;
            ui::pick_row(("compare-ref", n), chosen, Some(icon("branch", 13., TEXT_3)), div().font_family(MONO).text_size(px(12.5)).child(label), meta)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_compare(choice.against(), cx)))
        });
        ui::pop(div().id("compare-menu"))
            .w(px(300.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.compare_menu = false;
                cx.notify();
            }))
            .child(menu_input("search", &self.search))
            .child(div().id("compare-refs").max_h(px(280.)).overflow_y_scroll().p(px(5.)).flex().flex_col().children(rows))
    }
}

fn label(text: &'static str) -> Div {
    div().min_w_0().truncate().child(i18n::t(text))
}

fn segment(id: &'static str, picked: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(22.))
        .px(px(9.))
        .flex()
        .items_center()
        .gap(px(4.))
        .min_w_0()
        .overflow_hidden()
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .text_color(if picked { TEXT } else { TEXT_2 })
        .when(picked, |d| d.bg(FILL_3))
        .when(!picked, |d| d.hover(|s| s.text_color(TEXT)))
}

/// A turn's number, its prompt (its chat's title when the prompt isn't held), and when it ran, how many files it changed and,
/// among several chats, which.
fn turn_row(n: usize, t: &TurnChoice, picked: bool, many_chats: bool) -> Stateful<Div> {
    let title = if t.prompt.is_empty() { t.chat.clone() } else { t.prompt.clone() };
    let files = match t.files {
        1 => i18n::t("1 file").to_string(),
        n => i18n::tf("{} files", &[&n.to_string()]),
    };
    let mut about = vec![clock(t.at, &Local), files];
    if many_chats && !t.prompt.is_empty() {
        about.push(t.chat.clone());
    }
    div()
        .id(("compare-turn", n))
        .h(px(TURN_ROW_H))
        .flex_none()
        .px(px(7.))
        .flex()
        .items_center()
        .gap(px(9.))
        .rounded(px(6.))
        .cursor_pointer()
        .when(picked, |d| d.bg(FILL_2))
        .when(!picked, |d| d.hover(|s| s.bg(FILL_1)))
        .child(
            div()
                .size(px(20.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .bg(if picked { FILL_3 } else { FILL_1 })
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(if picked { TEXT } else { TEXT_2 })
                .child(t.number.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().text_size(px(12.5)).text_color(TEXT).child(title))
                .child(div().truncate().text_size(px(11.)).text_color(TEXT_3).child(about.join(" · "))),
        )
        .child(ui::meta_diff(t.added, t.removed, 11.))
}
