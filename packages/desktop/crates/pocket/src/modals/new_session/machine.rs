pub(crate) use project::start::{Blocker, blocker};

use super::side::Side;
use super::{NewForm, NewFormEvent};
use crate::settings::machines::step_line;
use agents::setup::{Phase, State, Step};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use hosts::checklist::Mark;
use project::start::Reach;
use theme::*;

pub(crate) struct Machine {
    pub id: String,
    pub glyph: &'static str,
    pub tint: Option<u32>,
    pub name: String,
    pub reach: Reach,
    pub enabled: bool,
    pub direct: bool,
}

impl Machine {
    pub fn lead(&self, size: f32) -> Svg {
        icon(self.glyph, size, self.tint.map_or(TEXT_2.into(), |c| Hsla::from(rgb(c))))
    }
}

fn button(id: &'static str, glyph: Option<&str>, label: String, primary: bool) -> Stateful<Div> {
    ui::button(id, if primary { ui::Variant::Primary } else { ui::Variant::Secondary }, glyph, label).h(px(26.)).px(px(11.)).text_size(px(12.5))
}

fn note(lead: AnyElement, text: String, failed: bool) -> Div {
    div()
        .w_full()
        .max_w(px(600.))
        .mt(px(10.))
        .min_h(px(40.))
        .px(px(13.))
        .py(px(9.))
        .rounded(px(12.))
        .bg(FILL_1)
        .flex()
        .items_center()
        .gap(px(9.))
        .text_size(px(13.))
        .text_color(TEXT_2)
        .child(lead)
        .child(div().flex_1().min_w_0().child(crate::machine_notice::line(text, failed)))
}

impl NewForm {
    pub(super) fn machine_notice(&self, side: &Side, cx: &mut Context<Self>) -> Option<Div> {
        let m = &side.machine;
        if let Some(n) = &side.offline {
            let lead = if n.connecting { spinner("form-connecting", 13., TEXT_3).into_any_element() } else { icon(m.glyph, 15., TEXT_3).into_any_element() };
            let buttons = n.actions.iter().enumerate().map(|(i, a)| {
                let a = *a;
                ui::button(("form-host-action", i), if i == 0 && n.actions.len() > 1 { ui::Variant::Ghost } else { ui::Variant::Secondary }, None, a.label())
                    .h(px(26.))
                    .px(px(10.))
                    .text_size(px(12.5))
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::HostAction(a))))
            });
            return Some(note(lead, n.text.clone(), n.failed).children(buttons).when(n.connecting, |d| d.child(div().text_color(TEXT_3).child("Connecting…"))));
        }
        if let Some(Blocker::Capability(reason)) = &side.blocker {
            return Some(note(icon("info", 15., TEXT_3).into_any_element(), reason.clone(), false));
        }
        if let Some(p) = &side.preparation {
            match &p.phase {
                Phase::Github(_) => {
                    return Some(
                        note(
                            spinner("form-github-wait", 13., TEXT_3).into_any_element(),
                            format!("Waiting for gh auth login in {}'s terminal…", m.name),
                            false,
                        )
                        .child(
                            button("form-github-cancel", None, "Cancel".into(), false)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::CancelGithub))),
                        ),
                    );
                }
                Phase::NoAccess => {
                    let repo = project::origin::https_url(&p.origin).trim_start_matches("https://github.com/").trim_end_matches(".git").to_string();
                    let title = format!("{} can't read {} on GitHub", m.name, repo);
                    let body = if m.direct {
                        format!("Sign in to GitHub on {} and try again. This machine uses its own GitHub access.", m.name)
                    } else {
                        format!(
                            "Sign in on {}, or copy the repository from this Mac over SSH. A copy works right away, but {} can't push until it signs in.",
                            m.name, m.name
                        )
                    };
                    return Some(
                        div()
                            .w_full()
                            .max_w(px(600.))
                            .mt(px(10.))
                            .p(px(16.))
                            .rounded(px(12.))
                            .bg(SURFACE)
                            .border_1()
                            .border_color(SEPARATOR)
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(ui::dot(8., WAITING))
                                    .child(title),
                            )
                            .child(div().text_size(px(13.)).text_color(TEXT_2).child(body))
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap(px(6.))
                                    .when(!m.direct, |d| {
                                        d.child(
                                            button("form-copy", Some("laptop"), "Copy from this Mac".into(), false)
                                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Setup(true)))),
                                        )
                                    })
                                    .when(!m.direct, |d| {
                                        d.child(
                                            button("form-github", Some("github"), format!("Sign in to GitHub on {}", m.name), true)
                                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Github))),
                                        )
                                    })
                                    .when(m.direct, |d| {
                                        d.child(
                                            button("form-cloud-setup-retry", None, "Try again".into(), true)
                                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Setup(false)))),
                                        )
                                    }),
                            ),
                    );
                }
                Phase::Running | Phase::Failed(_) => return Some(self.setup_card(side, cx)),
                Phase::Ready(_) if side.blocker.is_none() => {
                    let name = side.project.as_ref().map_or("Project", |p| p.name.as_str());
                    let suffix = if p.copy { " It can't push until it signs in to GitHub." } else { "" };
                    return Some(note(ui::seal(15.).into_any_element(), format!("{name} is ready on {}.{suffix}", m.name), false));
                }
                Phase::Ready(_) => {}
            }
        }
        match side.blocker {
            Some(Blocker::Elsewhere) => {
                let name = side.project.as_ref().map_or("Project", |p| p.name.as_str());
                Some(
                    note(icon("info", 15., TEXT_3).into_any_element(), format!("{name} isn't on {}. Set it up before you start.", m.name), false).child(
                        button("form-setup", None, format!("Set up on {}", m.name), true)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Setup(false)))),
                    ),
                )
            }
            Some(Blocker::Agent) if m.direct => Some(
                note(
                    provider_icon(&side.agent, 15., TEXT).into_any_element(),
                    format!("{} isn't signed in on {}. Sign in on that machine, then check again.", provider_name(&side.agent), m.name),
                    false,
                )
                .child(
                    button("form-cloud-agent-check", None, "Check again".into(), true)
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::CheckAccounts))),
                ),
            ),
            Some(Blocker::Agent) => Some(
                note(provider_icon(&side.agent, 15., TEXT).into_any_element(), format!("{} isn't signed in on {}.", provider_name(&side.agent), m.name), false)
                    .child(
                        button("form-agent-signin", None, format!("Sign in on {}", m.name), true)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::SignInAgent))),
                    ),
            ),
            _ => None,
        }
    }

    fn setup_card(&self, side: &Side, cx: &mut Context<Self>) -> Div {
        let Some(p) = &side.preparation else { return div() };
        let name = side.project.as_ref().map_or("Project", |p| p.name.as_str());
        let steps: Vec<(String, State, Option<u64>)> = if p.copy {
            [
                (format!("Bundle {name} on this Mac"), if p.upload > 0 { State::Done } else { State::Now }, None),
                (
                    format!("Send it to {} over SSH", side.machine.name),
                    if p.upload > 1 {
                        State::Done
                    } else if p.upload == 1 {
                        State::Now
                    } else {
                        State::Waiting
                    },
                    None,
                ),
                (format!("Unpack into {}", p.path), p.steps.first().map_or(State::Waiting, |s| s.1), p.steps.first().and_then(|s| s.2)),
            ]
            .into()
        } else {
            p.steps
                .iter()
                .map(|(step, state, bytes)| {
                    (
                        match step {
                            Step::Connect => format!("Connect to GitHub as {}", side.machine.name),
                            Step::Clone => format!("Clone into {}", p.path),
                            _ => format!("Check out {}", if p.branch.is_empty() { "main" } else { &p.branch }),
                        },
                        *state,
                        *bytes,
                    )
                })
                .collect()
        };
        let marks = marks(&steps.iter().map(|(_, state, _)| *state).collect::<Vec<_>>(), &p.phase);
        let rows = steps.into_iter().zip(marks).enumerate().map(|(i, ((label, _, bytes), mark))| {
            step_line(("form-setup-step", i), mark, label)
                .children(bytes.map(|n| div().ml_auto().text_size(px(12.)).text_color(TEXT_4).child(format!("{} MB", n / (1 << 20)))))
        });
        let failed = match &p.phase {
            Phase::Failed(reason) => Some(reason.clone()),
            _ => None,
        };
        div()
            .w_full()
            .max_w(px(600.))
            .mt(px(10.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(SURFACE)
            .border_1()
            .border_color(SEPARATOR)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(side.machine.glyph, 15., TEXT_3))
                    .child(format!("Setting up {name} on {}", side.machine.name)),
            )
            .child(div().flex().flex_col().children(rows))
            .when_some(failed, |d, reason| {
                d.child(div().pl(px(26.)).text_size(px(12.)).text_color(TEXT_2).child(reason)).child(
                    div().flex().justify_end().child(
                        button("form-setup-retry", None, "Try again".into(), false)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Setup(false)))),
                    ),
                )
            })
    }
}

/// The marks a setup's steps show: the step under way spins until the setup ends, a failure lands on the step it
/// stopped at, even one that never started, and a ready setup ticks every step.
fn marks(states: &[State], phase: &Phase) -> Vec<Mark> {
    let mut marks: Vec<Mark> = states
        .iter()
        .map(|s| match s {
            State::Done => Mark::Done,
            State::Now => Mark::Active,
            State::Failed => Mark::Failed,
            State::Waiting | State::Unknown => Mark::Pending,
        })
        .collect();
    let next = marks.iter().position(|m| *m != Mark::Done);
    match phase {
        Phase::Ready(_) => marks.fill(Mark::Done),
        Phase::Failed(_) if !marks.contains(&Mark::Failed) => {
            if let Some(at) = marks.iter().position(|m| *m == Mark::Active).or(next) {
                marks[at] = Mark::Failed;
            }
            marks.iter_mut().filter(|m| **m == Mark::Active).for_each(|m| *m = Mark::Pending);
        }
        Phase::Running if !marks.contains(&Mark::Active) => {
            if let Some(at) = next {
                marks[at] = Mark::Active;
            }
        }
        _ => {}
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::{Mark, Phase, State, marks};

    #[test]
    fn a_setup_that_fails_before_any_step_starts_fails_its_first_step() {
        let states = [State::Waiting, State::Waiting, State::Waiting];
        assert_eq!(marks(&states, &Phase::Failed("old".into())), [Mark::Failed, Mark::Pending, Mark::Pending]);
    }

    #[test]
    fn a_failure_lands_on_the_step_under_way() {
        let states = [State::Done, State::Now, State::Waiting];
        assert_eq!(marks(&states, &Phase::Failed("gone".into())), [Mark::Done, Mark::Failed, Mark::Pending]);
    }

    #[test]
    fn a_running_setup_spins_the_next_step_until_pocketd_says_which() {
        let states = [State::Done, State::Waiting, State::Waiting];
        assert_eq!(marks(&states, &Phase::Running), [Mark::Done, Mark::Active, Mark::Pending]);
    }

    #[test]
    fn a_ready_setup_ticks_every_step() {
        let states = [State::Done, State::Now, State::Waiting];
        assert_eq!(marks(&states, &Phase::Ready("/code/app".into())), [Mark::Done; 3]);
    }
}
