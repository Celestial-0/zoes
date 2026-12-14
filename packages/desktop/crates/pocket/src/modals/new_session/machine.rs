pub(crate) use project::start::{Blocker, blocker};

use super::side::Side;
use super::{NewForm, NewFormEvent};
use agents::setup::Phase;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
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

fn ghost(id: &'static str, label: &str) -> Stateful<Div> {
    ui::button(id, ui::Variant::Ghost, None, label.to_string()).h(px(26.)).px(px(10.)).text_size(px(12.5))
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
            let name = side.project.as_ref().map_or("Project", |p| p.name.as_str());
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
                Phase::Running => {
                    let doing = if p.copy { "Copying" } else { "Cloning" };
                    return Some(
                        note(spinner("form-setup-wait", 13., TEXT_3).into_any_element(), format!("{doing} {name} to {}…", m.name), false)
                            .child(ghost("form-setup-cancel", "Cancel").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::CancelSetup)))),
                    );
                }
                Phase::NoAccess => {
                    let repo = project::origin::https_url(&p.origin).trim_start_matches("https://github.com/").trim_end_matches(".git").to_string();
                    let line = note(icon("info", 15., WAITING).into_any_element(), format!("{} can't read {repo} on GitHub.", m.name), false);
                    return Some(if m.direct {
                        line.child(
                            button("form-cloud-setup-retry", None, "Try again".into(), true)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Setup(false)))),
                        )
                    } else {
                        line.child(
                            button("form-setup-change", None, "Change…".into(), true)
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::AddTo))),
                        )
                    });
                }
                Phase::Failed(reason) => {
                    let text =
                        if reason.is_empty() { format!("Couldn't add {name} to {}.", m.name) } else { format!("Couldn't add {name} to {}. {reason}", m.name) };
                    return Some(
                        note(icon("circle-x", 15., FAILED).into_any_element(), text, true)
                            .child(ghost("form-setup-change", "Change…").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::AddTo))))
                            .child(
                                button("form-setup-retry", None, "Try again".into(), false)
                                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::Setup(false)))),
                            ),
                    );
                }
                Phase::Ready(_) if side.blocker.is_none() && p.copy => {
                    return Some(note(
                        ui::seal(15.).into_any_element(),
                        format!("{name} is ready on {}. It can't push until it signs in to GitHub.", m.name),
                        false,
                    ));
                }
                Phase::Ready(_) => {}
            }
        }
        match side.blocker {
            Some(Blocker::Elsewhere) => {
                let name = side.project.as_ref().map_or("Project", |p| p.name.as_str());
                Some(
                    note(m.lead(15.).into_any_element(), format!("{name} isn't on {} yet.", m.name), false).child(
                        button("form-setup", None, format!("Add to {}…", m.name), true)
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(NewFormEvent::AddTo))),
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
}
