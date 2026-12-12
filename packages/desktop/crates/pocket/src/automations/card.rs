use super::glyph::{glyph, label, tone};
use super::logic::{never_run_text, next_run_text, session_text, stamp, strip, when_label};
use super::parts::{card, small};
use super::{Automations, AutomationsEvent, Menu};
use crate::util::tilde;
use agents::automations::{Automation, RunStatus, Schedule};
use chrono::Local;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;
use ui::Variant;

fn strip_color(status: RunStatus) -> Token {
    match status {
        RunStatus::Succeeded => SUCCESS,
        RunStatus::Failed => FAILED,
        RunStatus::Waiting => WAITING,
        RunStatus::Running | RunStatus::Pending => ACCENT,
        RunStatus::Cancelled => TEXT_5,
        RunStatus::Skipped | RunStatus::Held | RunStatus::Unknown => TEXT_6,
    }
}

/// The webhook's address in the font for addresses, with a button that copies it.
fn webhook_url(i: usize, url: &str, cx: &mut Context<Automations>) -> Div {
    let copied = url.to_string();
    div().min_w_0().flex().items_center().gap(px(6.)).child(div().min_w_0().truncate().font_family(MONO).text_size(px(12.)).child(url.to_string())).child(
        div()
            .id(("automation-webhook-copy", i))
            .size(px(20.))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .cursor_pointer()
            .hover(|d| d.bg(FILL_3))
            .child(icon("copy", 12., TEXT_3))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            })),
    )
}

impl Automations {
    /// Automation `i` as a card.
    pub(super) fn card(&self, i: usize, auto: &Automation, now: i64, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = auto.id.clone();
        let dim = |d: Div| d.when(!auto.enabled, |d| d.opacity(0.5));
        let enabled = auto.enabled;
        let toggle = div().id(("automation-toggle", i)).flex_none().cursor_pointer().child(ui::toggle("switch", enabled)).on_click(cx.listener({
            let id = id.clone();
            move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.toggle_automation(&id, !enabled, cx);
            }
        }));
        let top = div()
            .flex()
            .items_center()
            .gap(px(11.))
            .child(dim(div().flex_none().child(self.repo_tile_for(&auto.folder, 36.))))
            .child(
                dim(div().flex_1().min_w_0()).child(div().truncate().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(auto.name.clone())).child(
                    div()
                        .mt(px(2.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(TEXT_3)
                        .child(provider_icon(&auto.provider, 12., TEXT_2))
                        .child(div().truncate().child(format!("{} · {}", self.agent_name(&auto.provider), self.repo_name(&auto.folder)))),
                ),
            )
            .child(toggle);

        let mut rows = vec![("Trigger", when_label(&auto.schedule).into_any_element()), ("Next", next_run_text(auto, now, &Local).into_any_element())];
        if !auto.webhook_url.is_empty() {
            rows.push(("Webhook", webhook_url(i, &auto.webhook_url, cx).into_any_element()));
        }
        if !auto.bound.is_empty() {
            rows.push(("Posts into", session_text(self.side.titles.get(&auto.bound).map(String::as_str)).to_string().into_any_element()));
        }
        rows.push(("Folder", tilde(&auto.folder).into_any_element()));
        if auto.schedule != Schedule::Webhook {
            rows.push(("If missed", "Skipped if over 12 hours late".into_any_element()));
        }
        let facts = dim(div().flex().flex_col().gap(px(5.)).text_size(px(12.5))).children(rows.into_iter().map(|(key, value)| {
            div()
                .flex()
                .items_center()
                .child(div().w(px(74.)).flex_none().text_color(TEXT_3).child(key))
                .child(div().flex_1().min_w_0().truncate().text_color(TEXT_2).child(value))
        }));

        let (head, note) = match self.data.last_run(&auto.id) {
            Some(r) => {
                let bars = strip(self.data.runs_of(&auto.id)).into_iter().map(|s| div().w(px(5.)).h(px(12.)).rounded(px(1.5)).bg(strip_color(s)));
                let note = [&r.summary, &r.why].into_iter().find(|t| !t.is_empty()).cloned();
                let head = div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(12.))
                    .text_color(TEXT_3)
                    .child(glyph(r.status, 13., ("card-glyph", i)))
                    .child(div().text_color(tone(r.status)).child(label(r.status)))
                    .child(format!("· {}", stamp(r.started_at, now, &Local)))
                    .child(div().ml_auto().flex().gap(px(2.)).children(bars));
                (head, note)
            }
            None => {
                let head = div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(12.))
                    .text_color(TEXT_3)
                    .child(icon("clock", 13., TEXT_3))
                    .child(never_run_text(auto, now, &Local));
                (head, Some(auto.prompt.clone()))
            }
        };
        let last = dim(div().py(px(9.)).px(px(10.)).flex().flex_col().gap(px(3.)).rounded(px(9.)).bg(FILL_2))
            .child(head)
            .children(note.map(|n| div().line_clamp(2).text_size(px(12.5)).line_height(px(18.)).text_color(TEXT_2).child(n)));

        let (run_id, edit_id) = (id.clone(), id.clone());
        let foot = div()
            .mt_auto()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(small(("automation-run", i), Variant::Primary, Some("play"), "Run now").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.run_automation(&run_id, cx);
            })))
            .child(small(("automation-edit", i), Variant::Secondary, Some("pencil"), "Edit").on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.edit(Some(&edit_id), window, cx);
            })))
            .child(div().ml_auto().child(self.more_menu(i, &id, cx)));

        card()
            .id(("automation-card", i))
            .pt(px(14.))
            .px(px(14.))
            .pb(px(12.))
            .rounded(px(13.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(top)
            .child(facts)
            .child(last)
            .child(foot)
    }

    fn more_menu(&self, i: usize, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.menu == Some(Menu::More(i));
        let button = self.menu_toggle(ui::icon_button(("automation-more", i), "more"), Menu::More(i), open, cx);
        let (target, turned) = (id.to_string(), id.to_string());
        let wrap = div().id(("automation-more-wrap", i)).relative().on_click(|_, _, cx| cx.stop_propagation());
        wrap.child(button).when(open, |d| {
            // Only Claude runs bots.
            let turnable = self.bots && self.data.items.get(i).is_some_and(|a| a.provider == "claude");
            let turn = turnable.then(|| {
                ui::menu_row("automation-turn-into-bot", "bot", "Turn into a bot\u{2026}", None).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.emit(AutomationsEvent::TurnIntoBot(turned.clone()));
                }))
            });
            let menu = ui::menu_in(
                "automation-more-in",
                self.popup("automation-more-menu", 180., cx).children(turn).when(turnable, |d| d.child(ui::menu_divider())).child(
                    ui::danger_row("automation-delete", "trash", "Delete").on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.emit(AutomationsEvent::AskDelete(target.clone()));
                    })),
                ),
            );
            d.child(ui::dropdown_right(32., menu))
        })
    }
}
