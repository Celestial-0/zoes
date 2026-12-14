//! A project being set up on a pocketd's machine, from `project.setup` and `project.unbundle`: each step as it runs,
//! then how it ended. Every frame carries the `requestId` the request was sent with, never an `id`.

use crate::Event;
use serde::Deserialize;

pub const SETUP_CAP: &str = "project-setup.v1";
/// `project.setup.check`: whether a machine can read a repository, asked before setting it up.
pub const SETUP_CHECK_CAP: &str = "project-setup-check.v1";
/// `project.setup`'s `files`: ignored files staged on the machine, copied into the checkout.
pub const SETUP_FILES_CAP: &str = "project-setup-files.v1";
/// `project.ignored.list`: the ignored files a checkout could bring along.
pub const IGNORED_CAP: &str = "project-ignored.v1";

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Connect,
    Clone,
    Checkout,
    Unpack,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Waiting,
    Now,
    Done,
    Failed,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The machine can't read the repository: sign in there, or copy it from the Mac.
    #[serde(rename = "no-access")]
    NoAccess,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Setup {
    /// `bytes` is what the clone or unpack wrote, on its `Done`.
    Step {
        request: String,
        step: Step,
        state: State,
        bytes: Option<u64>,
    },
    /// The folder is a project on the machine, as `project_id` in its `registry.list`.
    Done {
        request: String,
        project_id: String,
        path: String,
    },
    /// `step` is the one that failed, `None` when none had started; `reason` is one line.
    Failed {
        request: String,
        step: Option<Step>,
        kind: Kind,
        reason: String,
    },
    Cancelled {
        request: String,
    },
    /// The answer to `project.setup.check`: `Err` says why the machine can't read the repository.
    Checked {
        request: String,
        access: Result<(), Kind>,
        reason: String,
    },
    /// The answer to `project.ignored.list`, `request` being its id.
    Ignored {
        request: String,
        files: Vec<IgnoredFile>,
    },
}

impl Setup {
    pub fn request_mut(&mut self) -> &mut String {
        let (Setup::Step { request, .. }
        | Setup::Done { request, .. }
        | Setup::Failed { request, .. }
        | Setup::Cancelled { request }
        | Setup::Checked { request, .. }
        | Setup::Ignored { request, .. }) = self;
        request
    }
}

/// A file git ignores, relative to the checkout. `default` marks the ones a move carries when none are chosen.
#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct IgnoredFile {
    pub path: String,
    pub size: u64,
    pub default: bool,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Frame {
    request_id: String,
    step: Option<Step>,
    state: Option<State>,
    bytes: Option<u64>,
    project_id: String,
    path: String,
    kind: Option<Kind>,
    reason: String,
    id: String,
    access: String,
    files: Vec<IgnoredFile>,
}

pub(super) fn decode(kind: &str, raw: &str) -> Option<Event> {
    if !kind.starts_with("project.setup.") && kind != "project.ignored" {
        return None;
    }
    let f: Frame = serde_json::from_str(raw).ok()?;
    let request = f.request_id;
    Some(Event::Setup(match kind {
        "project.setup.progress" => Setup::Step { request, step: f.step?, state: f.state?, bytes: f.bytes },
        "project.setup.done" => Setup::Done { request, project_id: f.project_id, path: f.path },
        "project.setup.failed" => Setup::Failed { request, step: f.step, kind: f.kind.unwrap_or(Kind::Other), reason: f.reason },
        "project.setup.cancelled" => Setup::Cancelled { request },
        "project.setup.checked" => Setup::Checked {
            request,
            access: match f.access.as_str() {
                "ok" => Ok(()),
                "no-access" => Err(Kind::NoAccess),
                _ => Err(Kind::Other),
            },
            reason: f.reason,
        },
        "project.ignored" => Setup::Ignored { request: f.id, files: f.files },
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(kind: &str, raw: &str) -> Setup {
        let Some(Event::Setup(s)) = decode(kind, raw) else { panic!("{kind} isn't a setup frame") };
        s
    }

    #[test]
    fn a_step_decodes_with_its_state_and_the_size_the_clone_ends_with() {
        let waiting = setup("project.setup.progress", r#"{"type":"project.setup.progress","requestId":"r1","step":"connect","state":"waiting"}"#);
        assert_eq!(waiting, Setup::Step { request: "r1".into(), step: Step::Connect, state: State::Waiting, bytes: None });
        let cloned = setup("project.setup.progress", r#"{"type":"project.setup.progress","requestId":"r1","step":"clone","state":"done","bytes":14680064}"#);
        assert_eq!(cloned, Setup::Step { request: "r1".into(), step: Step::Clone, state: State::Done, bytes: Some(14680064) });
    }

    #[test]
    fn a_step_or_state_a_newer_pocketd_reports_still_decodes() {
        let s = setup("project.setup.progress", r#"{"type":"project.setup.progress","requestId":"r1","step":"verify","state":"paused"}"#);
        assert_eq!(s, Setup::Step { request: "r1".into(), step: Step::Unknown, state: State::Unknown, bytes: None });
    }

    #[test]
    fn a_setup_ends_in_a_project_a_classified_failure_or_a_cancel() {
        let done = setup("project.setup.done", r#"{"type":"project.setup.done","requestId":"r1","projectId":"a1b2c3d4e5f60718","path":"/home/me/code/zoes"}"#);
        assert_eq!(done, Setup::Done { request: "r1".into(), project_id: "a1b2c3d4e5f60718".into(), path: "/home/me/code/zoes".into() });
        let denied = setup(
            "project.setup.failed",
            r#"{"type":"project.setup.failed","requestId":"r1","step":"connect","kind":"no-access","reason":"Repository not found."}"#,
        );
        assert_eq!(denied, Setup::Failed { request: "r1".into(), step: Some(Step::Connect), kind: Kind::NoAccess, reason: "Repository not found.".into() });
        let other = setup(
            "project.setup.failed",
            r#"{"type":"project.setup.failed","requestId":"r1","kind":"other","reason":"/home/me/code/zoes already exists and isn't empty"}"#,
        );
        assert_eq!(
            other,
            Setup::Failed { request: "r1".into(), step: None, kind: Kind::Other, reason: "/home/me/code/zoes already exists and isn't empty".into() }
        );
        let cancelled = setup("project.setup.cancelled", r#"{"type":"project.setup.cancelled","requestId":"r1"}"#);
        assert_eq!(cancelled, Setup::Cancelled { request: "r1".into() });
    }

    #[test]
    fn frames_that_are_not_setup_frames_are_left_to_the_other_decoders() {
        assert!(decode("project.list", r#"{"type":"project.list","projects":[]}"#).is_none());
        assert!(decode("error", r#"{"type":"error","id":"x","message":"y"}"#).is_none());
        assert!(decode("project.setup.progress", r#"{"type":"project.setup.progress","requestId":"r1"}"#).is_none());
    }

    #[test]
    fn a_check_answers_whether_the_machine_reads_the_repository_and_a_list_its_ignored_files() {
        let ok = setup("project.setup.checked", r#"{"type":"project.setup.checked","requestId":"c1","access":"ok","reason":""}"#);
        assert_eq!(ok, Setup::Checked { request: "c1".into(), access: Ok(()), reason: String::new() });
        let denied =
            setup("project.setup.checked", r#"{"type":"project.setup.checked","requestId":"c1","access":"no-access","reason":"Repository not found."}"#);
        assert_eq!(denied, Setup::Checked { request: "c1".into(), access: Err(Kind::NoAccess), reason: "Repository not found.".into() });
        let files =
            setup("project.ignored", r#"{"type":"project.ignored","id":"i1","files":[{"path":".env","size":12,"default":true},{"path":"a.log","size":3}]}"#);
        let file = |path: &str, size, default| IgnoredFile { path: path.into(), size, default };
        assert_eq!(files, Setup::Ignored { request: "i1".into(), files: vec![file(".env", 12, true), file("a.log", 3, false)] });
    }

    #[test]
    fn the_hello_asks_for_the_cap_pocketd_answers_only_with() {
        for cap in [SETUP_CAP, SETUP_CHECK_CAP, SETUP_FILES_CAP, IGNORED_CAP, crate::moves::MOVE_OPTIONS_CAP] {
            assert!(crate::caps::CAPS.contains(&cap), "{cap}");
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Running,
    NoAccess,
    Failed(String),
    Github(Option<String>),
    Ready(String),
}

#[derive(Clone, Debug)]
pub struct Preparation {
    pub project: String,
    pub machine: String,
    pub origin: String,
    pub path: String,
    pub branch: String,
    pub request: String,
    pub copy: bool,
    /// Ignored files to bring along, relative to the project on this Mac.
    pub files: Vec<String>,
    /// The checkout on this Mac `files` are read from, when the desktop copies them itself once the setup is done.
    pub files_from: Option<String>,
    pub upload: usize,
    pub phase: Phase,
    pub steps: Vec<(Step, State, Option<u64>)>,
}

impl Preparation {
    pub fn apply(&mut self, event: &Setup) -> bool {
        let request = match event {
            Setup::Step { request, .. } | Setup::Done { request, .. } | Setup::Failed { request, .. } | Setup::Cancelled { request } => request,
            Setup::Checked { .. } | Setup::Ignored { .. } => return false,
        };
        if *request != self.request || self.phase != Phase::Running {
            return false;
        }
        match event {
            Setup::Step { step, state, bytes, .. } => {
                if let Some(row) = self.steps.iter_mut().find(|(s, _, _)| s == step) {
                    *row = (*step, *state, *bytes);
                }
            }
            Setup::Done { path, .. } => self.phase = Phase::Ready(path.clone()),
            Setup::Failed { step, kind, reason, .. } => {
                if let Some(row) = self.steps.iter_mut().find(|(s, _, _)| Some(*s) == *step) {
                    row.1 = State::Failed;
                }
                self.phase = match kind {
                    Kind::NoAccess => Phase::NoAccess,
                    Kind::Other => Phase::Failed(reason.clone()),
                };
            }
            Setup::Cancelled { .. } => self.phase = Phase::Failed("Setup cancelled".into()),
            Setup::Checked { .. } | Setup::Ignored { .. } => return false,
        }
        true
    }
}

#[cfg(test)]
mod preparation_tests {
    use super::*;

    fn cloning() -> Preparation {
        Preparation {
            project: "/app".into(),
            machine: "vps".into(),
            origin: "git@github.com:me/app.git".into(),
            path: "~/code/app".into(),
            branch: "main".into(),
            request: "vps/r1".into(),
            copy: false,
            files: Vec::new(),
            files_from: None,
            upload: 0,
            phase: Phase::Running,
            steps: vec![(Step::Connect, State::Now, None), (Step::Clone, State::Waiting, None), (Step::Checkout, State::Waiting, None)],
        }
    }

    #[test]
    fn progress_replaces_the_step_in_place_and_keeps_its_byte_count() {
        let mut p = cloning();
        assert!(p.apply(&Setup::Step { request: p.request.clone(), step: Step::Clone, state: State::Done, bytes: Some(14_680_064) }));
        assert_eq!(p.steps[1], (Step::Clone, State::Done, Some(14_680_064)));
        assert_eq!(p.steps.len(), 3);
    }

    #[test]
    fn a_refused_repository_offers_access_choices_and_other_failures_keep_the_reason() {
        let mut p = cloning();
        assert!(p.apply(&Setup::Failed { request: p.request.clone(), step: Some(Step::Connect), kind: Kind::NoAccess, reason: "denied".into() }));
        assert_eq!(p.phase, Phase::NoAccess);
        p.phase = Phase::Running;
        assert!(p.apply(&Setup::Failed { request: p.request.clone(), step: Some(Step::Clone), kind: Kind::Other, reason: "Disk full".into() }));
        assert_eq!(p.phase, Phase::Failed("Disk full".into()));
    }

    #[test]
    fn completion_names_the_checkout_and_never_starts_a_session() {
        let mut p = cloning();
        assert!(p.apply(&Setup::Done { request: p.request.clone(), project_id: "p1".into(), path: "//vps/code/app".into() }));
        assert_eq!(p.phase, Phase::Ready("//vps/code/app".into()));
    }

    #[test]
    fn a_reply_to_another_setup_and_a_late_reply_after_sign_in_leave_the_card_alone() {
        let mut p = cloning();
        assert!(p.apply(&Setup::Cancelled { request: p.request.clone() }));
        assert_eq!(p.phase, Phase::Failed("Setup cancelled".into()));
        assert!(!p.apply(&Setup::Done { request: "vps/old".into(), project_id: "p1".into(), path: "/wrong".into() }));
        p.phase = Phase::Github(None);
        assert!(!p.apply(&Setup::Done { request: p.request.clone(), project_id: "p1".into(), path: "/wrong".into() }));
        assert_eq!(p.phase, Phase::Github(None));
    }
}
