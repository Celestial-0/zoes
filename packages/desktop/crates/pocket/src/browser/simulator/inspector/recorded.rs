//! The tests recorded on devices, under the Tests tab: run one on the device shown and see how it goes.

use super::{Inspector, InspectorEvent, Load, heading, note, section, soft_button};
use ::device::recorded::{Recorded, Run, State, Test, remove, run, stop};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use theme::*;

/// The tab's own state: the test opened to its steps, and the one whose removal waits for a second press.
#[derive(Default)]
pub(super) struct Tests {
    all: Recorded,
    open: Option<String>,
    asks: Option<String>,
}

fn steps(n: usize) -> String {
    if n == 1 { "1 step".into() } else { format!("{n} steps") }
}

/// How the last run went, in a line.
fn went(r: &Run) -> String {
    let at = if r.step == 0 { String::new() } else { format!(" at step {} of {}", r.step, r.of) };
    match r.state {
        State::Running if r.step == 0 => "Starting…".into(),
        State::Running => format!("Step {} of {} · {}", r.step, r.of, r.doing),
        State::Passed => format!("Passed in {:.0} s", (r.ms as f32 / 1000.).max(1.)),
        State::Failed => format!("Failed{at}"),
        State::Stopped => format!("Stopped{at}"),
    }
}

/// A failed run, told to the chat's agent.
fn told(t: &Test, r: &Run, name: &str) -> String {
    let at = if r.step == 0 { "before its first step".into() } else { format!("at step {} of {}, {}", r.step, r.of, r.doing) };
    let mut text = format!("The test \"{}\" ({}) failed on {name} (device {}) {at}: {}\n", t.name, t.id, r.device, r.why);
    if !r.picture.as_os_str().is_empty() {
        text += &format!("The screen then: {}\n", r.picture.display());
    }
    text + "\nFind out why and fix it, then run the test again with device_test_run."
}

impl Inspector {
    pub(crate) fn set_recorded(&mut self, all: Recorded, cx: &mut Context<Self>) {
        self.tests.all = all;
        cx.notify();
    }

    /// Runs `job` off the UI thread, and says when it couldn't, after `what`.
    fn on_test(&mut self, what: &'static str, job: impl FnOnce(&str) -> Result<(), String> + Send + 'static, cx: &mut Context<Self>) {
        let page = self.page.clone();
        cx.spawn(async move |this, cx| {
            if let Err(why) = cx.background_executor().spawn(async move { job(&page) }).await {
                let _ = this.update(cx, |_, cx| cx.emit(InspectorEvent::Failed(format!("{what}: {why}"))));
            }
        })
        .detach();
    }

    fn test_row(&self, first: bool, t: &Test, device: &str, name: &str, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let base = div().py(px(9.)).flex().flex_col().gap(px(5.)).when(!first, |d| d.border_t_1().border_color(SEPARATOR));
        let id = t.id.clone();
        let key = |what: &str| SharedString::from(format!("test-{what}-{id}"));
        if self.tests.asks.as_ref() == Some(&t.id) {
            let gone = t.id.clone();
            return base
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.5))
                        .text_color(TEXT)
                        .child(div().flex_1().min_w_0().child(format!("Delete “{}”?", t.name)))
                        .child(soft_button("test-keep", "Cancel").on_click(cx.listener(|i, _: &ClickEvent, _, cx| {
                            i.tests.asks = None;
                            cx.notify();
                        })))
                        .child(soft_button("test-delete", "Delete").text_color(FAILED_TEXT).on_click(cx.listener(move |i, _: &ClickEvent, _, cx| {
                            let id = gone.clone();
                            i.tests.asks = None;
                            i.on_test("Couldn't delete the test", move |page| remove(page, &id), cx);
                        }))),
                )
                .into_any_element();
        }
        let last = self.tests.all.run(device, &t.id);
        let state = last.map(|r| r.state);
        let runs = state == Some(State::Running);
        let open = self.tests.open.as_ref() == Some(&t.id);
        let (mine, at) = (t.id.clone(), device.to_string());
        let act = if runs {
            soft_button(key("stop"), "Stop").on_click(cx.listener(move |i, _: &ClickEvent, _, cx| {
                let at = at.clone();
                i.on_test("Couldn't stop the test", move |page| stop(page, &at), cx);
            }))
        } else {
            soft_button(key("run"), "Run").when(busy, |d| d.opacity(0.5)).on_click(cx.listener(move |i, _: &ClickEvent, _, cx| {
                let (at, id) = (at.clone(), mine.clone());
                i.on_test("Couldn't run the test", move |page| run(page, &at, &id), cx);
            }))
        };
        let (shown, asked) = (t.id.clone(), t.id.clone());
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .id(key("open"))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., TEXT_3))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().text_size(px(12.5)).text_color(TEXT).child(t.name.clone()))
                            .child(div().truncate().text_size(px(11.)).text_color(TEXT_3).child(format!("{} · {}", steps(t.steps.len()), t.device))),
                    )
                    .on_click(cx.listener(move |i, _: &ClickEvent, _, cx| {
                        i.tests.open = if i.tests.open.as_ref() == Some(&shown) { None } else { Some(shown.clone()) };
                        cx.notify();
                    })),
            )
            .child(act)
            .when(!runs, |d| {
                d.child(ui::icon_button_sized(key("trash"), "trash", 24., TEXT_3).tooltip(|window, cx| Tooltip::new("Delete").build(window, cx)).on_click(
                    cx.listener(move |i, _: &ClickEvent, _, cx| {
                        i.tests.asks = Some(asked.clone());
                        cx.notify();
                    }),
                ))
            });
        let line = last.map(|r| {
            let dot = match r.state {
                State::Passed => SUCCESS,
                State::Failed => DANGER,
                State::Running => ACCENT,
                State::Stopped => TEXT_3,
            };
            div()
                .pl(px(18.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(TEXT_2)
                .child(div().size(px(6.)).flex_none().rounded(px(3.)).bg(dot))
                .child(div().min_w_0().truncate().child(went(r)))
        });
        let why = last.filter(|r| !r.why.is_empty()).map(|r| div().pl(px(30.)).text_size(px(12.)).text_color(TEXT_2).child(r.why.clone()));
        let tell = last.filter(|r| r.state == State::Failed).map(|r| {
            let text = told(t, r, name);
            div().pl(px(30.)).flex().child(
                soft_button(key("tell"), "Send to chat").on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(InspectorEvent::Quote(text.clone())))),
            )
        });
        base.child(head).children(line).children(why).children(tell).when(open, |d| d.child(listed(t, last))).into_any_element()
    }

    pub(super) fn tests_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(info) = &self.info else { return note("No device selected.") };
        let all = &self.tests.all;
        let app = match &self.app {
            Load::Ready((app, _)) if !app.home => Some(app.clone()),
            _ => None,
        };
        let starts = match &app {
            Some(app) => format!("Opens {} anew and records what you do there", app.name),
            None => "Goes to the home screen and records what you do there".into(),
        };
        let records = all.on(&info.id).is_some();
        let busy = records || all.runs_on(&info.id);
        let body = if all.tests.is_empty() {
            note("None yet. Record one by using the app, and it can be done again here or on another device, by you or by the chat's agent.")
        } else {
            section().children(all.tests.iter().enumerate().map(|(i, t)| self.test_row(i == 0, t, &info.id, &info.label(), busy, cx))).into_any_element()
        };
        div()
            .child(
                div().flex().items_center().child(heading("Recorded")).child(div().flex_1()).child(
                    soft_button("test-record", if records { "Recording…" } else { "Record" })
                        .when(busy, |d| d.opacity(0.5))
                        .tooltip(move |window, cx| Tooltip::new(starts.clone()).build(window, cx))
                        .when(!busy, |d| d.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(InspectorEvent::Record(app.clone()))))),
                ),
            )
            .child(body)
            .into_any_element()
    }
}

/// A test's steps, ticked as far as the last run got.
fn listed(t: &Test, last: Option<&Run>) -> Div {
    div().pl(px(18.)).pt(px(2.)).flex().flex_col().gap(px(4.)).text_size(px(12.)).children(t.steps.iter().enumerate().map(|(i, said)| {
        let (mark, color) = last.map_or((None, TEXT_2), |r| stands(r, i + 1));
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().w(px(14.)).flex_none().flex().justify_center().map(|d| match mark {
                Some(glyph) => d.child(icon(glyph, 12., color)),
                None => d.text_size(px(11.)).text_color(TEXT_3).child((i + 1).to_string()),
            }))
            .child(div().min_w_0().truncate().text_color(if mark == Some("x") { TEXT } else { TEXT_2 }).child(said.clone()))
    }))
}

/// Step `n`'s mark after, or during, a run.
fn stands(r: &Run, n: usize) -> (Option<&'static str>, Token) {
    if n < r.step || r.state == State::Passed {
        (Some("check"), SUCCESS)
    } else if n == r.step && r.state == State::Failed {
        (Some("x"), FAILED_TEXT)
    } else {
        (None, TEXT_2)
    }
}

#[cfg(test)]
mod tests {
    use super::{Run, State, Test, stands, told, went};

    fn run(state: State, step: usize) -> Run {
        Run { device: "emulator-5554".into(), state, step, of: 4, doing: "Tap “Pay”".into(), ms: 12_400, ..Default::default() }
    }

    #[test]
    fn a_run_says_where_it_is_or_how_it_ended() {
        assert_eq!(went(&run(State::Running, 0)), "Starting…");
        assert_eq!(went(&run(State::Running, 2)), "Step 2 of 4 · Tap “Pay”");
        assert_eq!(went(&run(State::Passed, 4)), "Passed in 12 s");
        assert_eq!(went(&run(State::Failed, 2)), "Failed at step 2 of 4");
        assert_eq!(went(&run(State::Stopped, 0)), "Stopped");
    }

    #[test]
    fn steps_are_ticked_up_to_the_one_that_failed() {
        let marks = |r: &Run| (1..=4).map(|n| stands(r, n).0.unwrap_or("-")).collect::<Vec<_>>();
        assert_eq!(marks(&run(State::Failed, 3)), ["check", "check", "x", "-"]);
        assert_eq!(marks(&run(State::Running, 2)), ["check", "-", "-", "-"]);
        assert_eq!(marks(&run(State::Passed, 4)), ["check"; 4]);
    }

    #[test]
    fn the_chat_is_told_what_failed_where_and_how_to_try_again() {
        let t = Test { id: "t1".into(), name: "Paying".into(), ..Default::default() };
        let r = Run { why: "“Pay” isn't on the screen".into(), picture: "/shots/p.jpg".into(), ..run(State::Failed, 2) };
        let said = told(&t, &r, "Pixel");
        assert!(
            said.starts_with("The test \"Paying\" (t1) failed on Pixel (device emulator-5554) at step 2 of 4, Tap “Pay”: “Pay” isn't on the screen\n"),
            "{said}"
        );
        assert!(said.contains("The screen then: /shots/p.jpg") && said.ends_with("device_test_run."));
    }
}
