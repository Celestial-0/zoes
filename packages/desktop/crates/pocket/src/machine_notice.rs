use crate::desktop::Desktop;
use crate::settings::ssh_hosts::{Facts, HostAction, actions};
use agents::hosts::{Failure, Link};
use gpui_kit::*;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Action {
    Settings,
    Password,
    Install,
    Reconnect,
    TryAgain,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Settings => "Machine settings",
            Self::Password => "Use password",
            Self::Install => "Install",
            Self::Reconnect => "Reconnect",
            Self::TryAgain => "Try again",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Note {
    pub text: String,
    pub failed: bool,
    pub connecting: bool,
    pub actions: Vec<Action>,
}

pub(crate) fn line(text: String, failed: bool) -> StyledText {
    let end = text.find(". ").map_or(text.len(), |i| i + 1);
    let highlights = failed.then_some((0..end, HighlightStyle { color: Some(theme::FAILED_TEXT.into()), ..Default::default() }));
    StyledText::new(text).with_highlights(highlights)
}

impl Desktop {
    pub(crate) fn offline_note(&self, host: Option<&str>) -> Option<Note> {
        let host = host?;
        if let Some((_, direct)) = self.fleet.cloud.plan.direct(host) {
            return match direct {
                Some(agents::direct::Reach::Connected { .. }) => None,
                reach => Some(Note {
                    text: match reach {
                        Some(agents::direct::Reach::Unreachable(reason)) => reason.clone(),
                        _ => project::start::unreachable_notice(&self.host_name(host)),
                    },
                    failed: matches!(reach, Some(agents::direct::Reach::Unreachable(_))),
                    connecting: reach == Some(&agents::direct::Reach::Connecting),
                    actions: if reach == Some(&agents::direct::Reach::Connecting) { Vec::new() } else { vec![Action::Reconnect] },
                }),
            };
        }
        let link = self.fleet.hosts.links.get(host);
        if matches!(link, Some(Link::Online { .. })) {
            return None;
        }
        let name = self.host_name(host);
        let failure = match link {
            Some(Link::Failed(f) | Link::Retrying(f)) => Some(*f),
            _ => None,
        };
        let available = actions(&Facts {
            link,
            installing: self.fleet.installs.get(host).is_some_and(|i| i.outcome.is_none()),
            needs_update: false,
            typing_password: false,
            signing_in: false,
        });
        let choices = match failure {
            Some(Failure::UnknownKey | Failure::KeyChanged) => vec![Action::Settings],
            Some(Failure::Throttled) => Vec::new(),
            Some(Failure::Unpaired) => vec![Action::Reconnect],
            Some(Failure::Auth) => vec![Action::Password, Action::TryAgain],
            Some(Failure::NotRunning) => available
                .iter()
                .filter_map(|a| match a {
                    HostAction::Install => Some(Action::Install),
                    HostAction::Reconnect => Some(Action::TryAgain),
                    _ => None,
                })
                .collect(),
            Some(_) => vec![Action::Settings, Action::TryAgain],
            None if matches!(link, Some(Link::Connecting | Link::Waking)) => Vec::new(),
            None => vec![Action::Reconnect],
        };
        Some(Note {
            text: failure.map_or_else(|| project::start::unreachable_notice(&name), |f| hosts::failure_message(f, &name)),
            failed: failure.is_some(),
            connecting: matches!(link, Some(Link::Connecting | Link::Waking | Link::Retrying(Failure::Throttled))),
            actions: choices,
        })
    }

    pub(crate) fn machine_action(&mut self, host: &str, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(action, Action::Reconnect | Action::TryAgain) {
            if self.fleet.cloud.plan.direct(host).is_some() {
                self.reconnect_cloud(host, cx);
            } else {
                self.wake_if_asleep(host);
                self.retry_host(host);
            }
        } else {
            self.show_hosts(window, cx);
            self.settings.update(cx, |s, cx| {
                s.monitor.watch.select(host);
                cx.notify();
            });
            match action {
                Action::Password => self.open_password(host.into(), window, cx),
                Action::Install => self.install_host(host, false, cx),
                _ => {}
            }
        }
        cx.notify();
    }
}
