use super::{AgentCli, Row, dotted};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

fn key(what: &str, id: &str) -> ElementId {
    SharedString::from(format!("agent-cli-{what}-{id}")).into()
}

const SPIN: std::time::Duration = std::time::Duration::from_millis(1600);

fn tile(provider: &str) -> Div {
    div().size(px(22.)).flex().flex_none().items_center().justify_center().rounded(px(6.)).bg(FILL_2).child(provider_icon(provider, 13., TEXT))
}

fn spinner(provider: &str) -> AnyElement {
    icon("spinner", 13., TEXT_3)
        .with_animation(key("spin", provider), Animation::new(SPIN).repeat_synced().with_max_fps(20.), |s, t| {
            s.with_transformation(Transformation::rotate(percentage(t)))
        })
        .into_any_element()
}

fn close(id: &'static str, on: impl Fn(&mut AgentCli, &mut Context<AgentCli>) + 'static, cx: &mut Context<AgentCli>) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(20.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .hover(|s| s.bg(FILL_3))
        .child(icon("x", 12., TEXT_3))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            on(this, cx);
            cx.notify();
        }))
}

fn small(id: impl Into<ElementId>, v: ui::Variant, label: &'static str) -> Stateful<Div> {
    ui::button(id, v, None, label).h(px(24.)).px(px(10.)).rounded(px(12.)).text_size(px(12.))
}

fn card(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .mt(px(8.))
        .mx(px(2.))
        .py(px(10.))
        .pl(px(12.))
        .pr(px(10.))
        .flex()
        .flex_col()
        .rounded(px(12.))
        .bg(SIDE_NOTICE)
        .shadow(vec![ui::ring(FILL_3, 0.5)])
}

impl AgentCli {
    /// "Failed" and a button that copies the command and what it printed.
    fn failed(&self, id: &'static str, cx: &mut Context<Self>) -> Div {
        let error = self.error(id).unwrap_or_default();
        let copy = ui::icon_button_sized(key("copy", id), "copy", 13., TEXT_3)
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new("Copy error").build(window, cx))
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                cx.write_to_clipboard(ClipboardItem::new_string(error.clone()));
            }));
        div().flex().items_center().gap(px(4.)).text_size(px(12.)).text_color(TEXT_3).child("Failed").child(copy)
    }

    fn state(&self, row: Row, id: &'static str, action: Stateful<Div>, done: &'static str, cx: &mut Context<Self>) -> AnyElement {
        match row {
            Row::Missing => action.into_any_element(),
            Row::Busy => spinner(id),
            Row::Ready => div().flex().items_center().gap(px(4.)).text_size(px(12.)).text_color(TEXT_2).child(done).child(ui::seal(14.)).into_any_element(),
            Row::Failed => self.failed(id, cx).into_any_element(),
        }
    }

    fn install_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let set = self.set_up();
        let (title, body) = if set {
            ("You're set", "Start a session in the composer, or install another agent.".to_string())
        } else {
            ("No coding agent yet", format!("Sessions run an agent installed on {}. Install one to start.", channel::this_machine!()))
        };
        let head = div()
            .flex()
            .items_start()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child(title))
                    .child(div().text_size(px(12.)).text_color(TEXT_2).child(body)),
            )
            .when(set, |d| d.child(close("agent-cli-set-close", |a, _| a.close_set(), cx)));
        let rows = self.offered().into_iter().map(|id| {
            let row = self.install_row(id);
            let install =
                small(key("install", id), ui::Variant::Secondary, "Install").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.install(id, cx)));
            div()
                .h(px(30.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(tile(id))
                .child(div().flex_1().min_w_0().truncate().text_size(px(12.5)).text_color(TEXT).child(provider_name(id)))
                .child(self.state(row, id, install, "", cx))
        });
        let rows: Vec<Div> = rows.collect();
        let more = div()
            .id("agent-cli-more")
            .mt(px(2.))
            .text_size(px(12.))
            .text_color(TEXT_3)
            .cursor_pointer()
            .hover(|s| s.text_color(TEXT_2))
            .child(if self.more { "Hide other agents" } else { "Other agents\u{2026}" })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.more = !this.more;
                cx.notify();
            }));
        card("agent-cli-install-card").child(head).child(div().mt(px(8.)).flex().flex_col().children(rows)).child(more).into_any_element()
    }

    fn updates_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let listed = self.listed();
        let summary = self.update_summary();
        let icons = listed
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, b)| div().when(i > 0, |d| d.ml(px(-6.))).rounded(px(7.)).border_1().border_color(SIDE_NOTICE).child(tile(b.id)));
        let open = self.open;
        let head = ui::popover_trigger(
            div()
                .id("agent-cli-updates")
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .child(div().flex().flex_none().children(icons))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Agent updates"))
                        .child(div().truncate().text_size(px(12.)).text_color(TEXT_2).child(summary)),
                )
                .child(close("agent-cli-updates-close", |a, _| a.close_updates(), cx).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())),
            open,
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.open = true;
                cx.notify();
            }),
        );
        card("agent-cli-updates-card").relative().child(head).when(open, |d| d.child(self.popover(cx))).into_any_element()
    }

    fn popover(&self, cx: &mut Context<Self>) -> Div {
        let listed = self.listed();
        let waiting = listed.iter().any(|b| self.update_row(b.id) == Row::Missing);
        let rows = listed.iter().map(|b| {
            let id = b.id;
            let update =
                small(key("update", id), ui::Variant::Secondary, "Update").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.update(id, cx)));
            div()
                .px(px(8.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(tile(id))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                .text_size(px(12.5))
                                .child(div().text_color(TEXT).child(provider_name(id)))
                                .child(div().text_color(TEXT_3).child(format!("{} \u{2192} {}", dotted(b.have), dotted(b.latest)))),
                        )
                        .child(div().truncate().font_family(MONO).text_size(px(11.)).text_color(TEXT_3).child(format!("via \u{b7} {}", b.command))),
                )
                .child(self.state(self.update_row(id), id, update, "Updated", cx))
        });
        let rows: Vec<Div> = rows.collect();
        let head = div()
            .px(px(8.))
            .pt(px(4.))
            .pb(px(6.))
            .flex()
            .items_center()
            .child(div().flex_1().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(TEXT).child("Agent updates"))
            .when(waiting, |d| {
                d.child(
                    small("agent-cli-update-all", ui::Variant::Primary, "Update all").on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.update_all(cx))),
                )
            });
        let skip = div()
            .id("agent-cli-skip")
            .flex_none()
            .cursor_pointer()
            .text_color(TEXT_2)
            .hover(|s| s.text_color(TEXT))
            .child("Skip these versions")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.skip_versions(cx)));
        let foot = div()
            .mt(px(4.))
            .px(px(8.))
            .pt(px(8.))
            .pb(px(4.))
            .border_t_1()
            .border_color(FILL_3)
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(11.5))
            .text_color(TEXT_3)
            .child(div().flex_1().min_w_0().child(format!("Each runs on {} with the command shown.", channel::this_machine!())))
            .when(waiting, |d| d.child(skip));
        let pop = ui::pop(div().id("agent-cli-popover"))
            .w(px(380.))
            .p(px(6.))
            .rounded(px(14.))
            .flex()
            .flex_col()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.open = false;
                cx.notify();
            }))
            .child(head)
            .children(rows)
            .child(foot);
        div().absolute().top(px(-8.)).left_0().child(
            deferred(anchored().anchor(Anchor::BottomLeft).snap_to_window_with_margin(px(8.)).child(ui::menu_in("agent-cli-popover-in", pop))).with_priority(1),
        )
    }
}

impl Render for AgentCli {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.shows_install() {
            return self.install_card(cx);
        }
        if self.shows_updates() {
            return self.updates_card(cx);
        }
        div().into_any_element()
    }
}
