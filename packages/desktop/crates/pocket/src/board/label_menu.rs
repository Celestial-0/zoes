use super::logic::{label_hex, label_list};
use super::parts::{label_color, label_dot, tag};
use super::{Board, BoardEvent, Message};
use crate::Desktop;
use agents::tickets::{Label, MAX_LABEL};
use gpui_kit::component::input::Input;
use gpui_kit::*;
use std::rc::Rc;
use std::sync::Arc;
use theme::*;

/// Turns one label on or off on what the menu edits.
pub(super) type ToggleLabel = Rc<dyn Fn(&mut Board, String, bool, &mut Context<Board>)>;

impl Board {
    pub(super) fn label_tag(&self, name: &str) -> Div {
        tag(name, label_color(label_hex(&self.tickets, name)))
    }

    pub(crate) fn focus_menu_search(&mut self, placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.filter_search.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
    }

    /// The labels menu: its search, the labels matching it, and a row making the label typed when none has its name.
    pub(super) fn label_rows(&self, on: &dyn Fn(&str) -> bool, toggle: ToggleLabel, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let typed = self.filter_search.read(cx).value().trim().to_string();
        let query = typed.to_lowercase();
        let labels = label_list(&self.tickets);
        let mut rows = vec![
            div().px(px(10.)).py(px(4.)).child(Input::new(&self.filter_search).appearance(false).p_0()).into_any_element(),
            ui::menu_divider().mx(px(0.)).into_any_element(),
        ];
        for (i, label) in labels.iter().filter(|l| l.name.to_lowercase().contains(&query)).enumerate() {
            let chosen = on(&label.name);
            let count = self.tickets.tickets.iter().filter(|t| t.labels.contains(&label.name)).count();
            let (name, toggle) = (label.name.clone(), toggle.clone());
            let row = ui::menu_pick(("board-label", i), label_dot(label_color(&label.color)), &label.name, chosen)
                .h(px(30.))
                .text_size(px(13.))
                .child(div().min_w(px(14.)).text_right().text_size(px(12.)).text_color(TEXT_3).child(count.to_string()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    toggle(this, name.clone(), !chosen, cx);
                    cx.notify();
                }));
            rows.push(row.into_any_element());
        }
        let taken = labels.iter().any(|l| l.name.to_lowercase() == query);
        if !typed.is_empty() && !taken && typed.chars().count() <= MAX_LABEL {
            let row = ui::menu_pick("board-label-create", icon("plus", 12., TEXT_3), &i18n::tf("Create label “{}”", &[&typed]), false)
                .h(px(30.))
                .text_size(px(13.))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    cx.emit(BoardEvent::Send(Message::Label(typed.clone())));
                    toggle(this, typed.clone(), true, cx);
                    this.filter_search.update(cx, |input, cx| input.set_value("", window, cx));
                    cx.notify();
                }));
            rows.push(row.into_any_element());
        } else if rows.len() == 2 {
            rows.push(ui::menu_label("No labels").pb(px(7.)).into_any_element());
        }
        rows
    }
}

impl Desktop {
    /// Asks pocketd to keep a new label, showing it before the board comes back with it.
    pub(super) fn add_board_label(&mut self, name: &str, cx: &mut Context<Self>) {
        self.outbox.local.board_label(name);
        let board = Arc::make_mut(&mut self.agents.board);
        // An empty list means the defaults stand in for it, so the new label waits for pocketd's.
        if !board.labels.is_empty() && !board.labels.iter().any(|l| l.name == name) {
            board.labels.push(Label { name: name.to_string(), color: String::new() });
        }
        self.board_changed(cx);
    }
}
