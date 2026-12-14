use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use crate::modals::form::footer;
use crate::modals::ignored_files::{self, Picks};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use theme::*;
use ui::Variant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Method {
    Clone,
    Copy,
}

/// Whether the machine can read the repository on GitHub, as far as anyone has asked it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Access {
    #[default]
    Unknown,
    Checking,
    Ok,
    No,
}

/// How the project gets onto the machine: picked by hand, or else following what the machine can read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Choice {
    pub method: Method,
    pub access: Access,
    picked: bool,
}

impl Choice {
    pub fn new(access: Access, copied_before: bool) -> Self {
        let method = if copied_before || access == Access::No { Method::Copy } else { Method::Clone };
        Self { method, access, picked: false }
    }

    pub fn pick(&mut self, method: Method) {
        self.method = method;
        self.picked = true;
    }

    /// A machine found unable to read the repository is copied to, unless a way was already picked by hand.
    pub fn checked(&mut self, access: Access) {
        self.access = access;
        if access == Access::No && !self.picked {
            self.method = Method::Copy;
        }
    }

    /// Cloning waits for the machine's access check, and can't go ahead once it says no.
    pub fn ready(&self) -> bool {
        !(self.method == Method::Clone && matches!(self.access, Access::Checking | Access::No))
    }
}

pub(crate) enum AddToEvent {
    Close,
    Submit,
    SignIn,
}

/// The dialog that puts a project onto a machine that doesn't have it, before a session starts there.
pub(crate) struct AddTo {
    pub(crate) project: String,
    pub(crate) machine: String,
    pub(crate) machine_name: String,
    pub(crate) origin: String,
    repo: String,
    /// A Zoes Cloud box reads GitHub itself; nothing is copied to it.
    pub(crate) direct: bool,
    pub(crate) choice: Choice,
    pub(crate) folder: Entity<InputState>,
    pub(crate) picks: Picks,
    /// What each (machine, origin) answered when asked whether it can read the repository.
    pub(crate) access: HashMap<(String, String), Access>,
    /// Checks under way, by the request id their answer carries: the (machine, origin) each asked about.
    pub(crate) checking: HashMap<String, (String, String)>,
    /// The request whose answer lists the ignored files on offer.
    pub(crate) files_request: Option<String>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<AddToEvent> for AddTo {}

pub(crate) struct Opening {
    pub project: String,
    pub machine: String,
    pub machine_name: String,
    pub origin: String,
    pub folder: String,
    pub direct: bool,
    pub copied_before: bool,
    pub failed_access: bool,
}

impl AddTo {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let folder = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe_in(&folder, window, |_, _, ev: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                cx.emit(AddToEvent::Submit)
            }
        })];
        Self {
            project: String::new(),
            machine: String::new(),
            machine_name: String::new(),
            origin: String::new(),
            repo: String::new(),
            direct: false,
            choice: Choice::new(Access::Unknown, false),
            folder,
            picks: Picks::default(),
            access: HashMap::new(),
            checking: HashMap::new(),
            files_request: None,
            _subs: subs,
        }
    }

    pub fn reset(&mut self, o: Opening, window: &mut Window, cx: &mut Context<Self>) {
        let key = (o.machine.clone(), o.origin.clone());
        if o.failed_access {
            self.access.insert(key.clone(), Access::No);
        }
        let access = self.access.get(&key).copied().unwrap_or_default();
        self.repo = project::origin::https_url(&o.origin).trim_start_matches("https://github.com/").trim_end_matches(".git").to_string();
        self.choice = Choice::new(access, o.copied_before && !o.direct);
        self.folder.update(cx, |s, cx| s.set_value(o.folder, window, cx));
        self.project = o.project;
        self.machine = o.machine;
        self.machine_name = o.machine_name;
        self.origin = o.origin;
        self.direct = o.direct;
        self.picks = Picks::default();
        self.files_request = None;
        cx.notify();
    }

    /// Marks the machine on show as being asked whether it can read the repository, under `request`.
    pub fn asking(&mut self, request: String) {
        self.checking.insert(request, (self.machine.clone(), self.origin.clone()));
        self.access.insert((self.machine.clone(), self.origin.clone()), Access::Checking);
        self.choice.checked(Access::Checking);
    }

    pub fn answered(&mut self, request: &str, access: Result<(), agents::setup::Kind>, cx: &mut Context<Self>) -> bool {
        let Some((machine, origin)) = self.checking.remove(request) else { return false };
        let access = match access {
            Ok(()) => Access::Ok,
            Err(agents::setup::Kind::NoAccess) => Access::No,
            Err(_) => Access::Unknown,
        };
        self.checked(&machine, &origin, access, cx);
        true
    }

    pub fn listed(&mut self, request: &str, files: &[(String, u64)], cx: &mut Context<Self>) -> bool {
        if self.files_request.as_deref() != Some(request) {
            return false;
        }
        self.picks = Picks::new(files.iter().map(|(path, size)| ignored_files::Ignored { path: path.clone(), size: *size }).collect());
        cx.notify();
        true
    }

    /// Records a machine's answer, and follows it if it is the machine and repository on show.
    pub fn checked(&mut self, machine: &str, origin: &str, access: Access, cx: &mut Context<Self>) {
        self.access.insert((machine.to_string(), origin.to_string()), access);
        if machine == self.machine && origin == self.origin {
            self.choice.checked(access);
            cx.notify();
        }
    }

    pub fn copy(&self) -> bool {
        !self.direct && self.choice.method == Method::Copy
    }

    fn method_field(&self, cx: &mut Context<Self>) -> Div {
        method_field(
            self.choice,
            &self.machine_name,
            &self.repo,
            "this Mac",
            |this: &mut Self, v, cx| {
                this.choice.pick(v);
                cx.notify();
            },
            Some(|_: &mut Self, cx: &mut Context<Self>| cx.emit(AddToEvent::SignIn)),
            cx,
        )
    }
}

/// Clone or Copy, for a machine `m` that lacks the project, with what its GitHub access means for each. `from` names
/// where a copy comes from.
pub(crate) fn method_field<V: 'static>(
    choice: Choice,
    m: &str,
    repo: &str,
    from: &str,
    pick: impl Fn(&mut V, Method, &mut Context<V>) + 'static,
    sign_in: Option<impl Fn(&mut V, &mut Context<V>) + 'static>,
    cx: &mut Context<V>,
) -> Div {
    let access = choice.access;
    let badge = match access {
        Access::Checking => Some("Checking…".to_string()),
        Access::No => Some("No access".to_string()),
        _ => None,
    };
    let segments = vec![
        ui::Segment { icon: Some("github"), value: Method::Clone, label: "Cloning from GitHub".into(), badge },
        ui::Segment { icon: Some("laptop"), value: Method::Copy, label: format!("Copying from {from}").into(), badge: None },
    ];
    let help = match (choice.method, access) {
        (Method::Clone, Access::Checking) => div().text_color(TEXT_3).child(format!("Checking that {m} can read {repo} on GitHub…")),
        (Method::Clone, Access::No) => div()
            .flex()
            .flex_wrap()
            .gap_x(px(4.))
            .text_color(WAITING_TEXT)
            .child(format!("{m} can't read {repo} on GitHub."))
            .when_some(sign_in, |d, f| {
                d.child(ui::link("method-sign-in", format!("Sign in on {m}")).on_click(cx.listener(move |v, _: &ClickEvent, _, cx| f(v, cx)))).child("or")
            })
            .child(format!("copy it from {from}.")),
        (Method::Clone, _) => div().text_color(TEXT_3).child(format!("{m} clones it with its own GitHub access.")),
        (Method::Copy, Access::No) => div().text_color(TEXT_3).child(format!("Sent over SSH, no GitHub needed. {m} can't push until it signs in to GitHub.")),
        (Method::Copy, _) => div().text_color(TEXT_3).child("Sent over SSH, no GitHub needed."),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .child(ui::field_label("Get it by"))
        .child(ui::segmented(segments, choice.method, false, true, pick, cx))
        .child(help.text_size(px(12.)))
}

impl Render for AddTo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.machine_name.clone();
        let close = ui::icon_button("add-to-close", "x").on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(AddToEvent::Close)));
        let ready = self.direct || self.choice.ready();
        let label = if self.copy() { format!("Copy to {m}") } else { format!("Clone to {m}") };
        let cancel = ui::large(ui::button("add-to-cancel", Variant::Secondary, None, "Cancel"))
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(AddToEvent::Close)));
        let submit = ui::large(ui::button("add-to-submit", Variant::Primary, None, label))
            .when(ready, |d| d.on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(AddToEvent::Submit))))
            .when(!ready, |d| d.opacity(0.5).cursor_default());
        let folder = div().flex().flex_col().gap(px(7.)).child(ui::field_label(format!("Folder on {m}"))).child(
            ui::field_box()
                .child(icon("folder", 13., TEXT_3))
                .child(div().flex_1().font_family(MONO).child(Input::new(&self.folder).appearance(false).p_0().text_size(px(13.)))),
        );
        let mut body = vec![
            div()
                .mt(px(-8.))
                .text_size(px(13.))
                .text_color(TEXT_3)
                .child(format!("Put a copy of {} on {m} so the session can start there.", if self.repo.is_empty() { &self.project } else { &self.repo }))
                .into_any_element(),
        ];
        if !self.direct {
            body.push(self.method_field(cx).into_any_element());
        }
        body.push(folder.into_any_element());
        if !self.picks.files.is_empty() {
            body.push(
                ignored_files::field(
                    &self.picks,
                    |this: &mut Self, path, cx| {
                        match path {
                            Some(p) => this.picks.toggle(&p),
                            None => this.picks.toggle_all(),
                        }
                        cx.notify();
                    },
                    cx,
                )
                .into_any_element(),
            );
        }
        body.push(footer(div(), cancel, submit).into_any_element());
        ui::modal(&format!("Add {} to {m}", self.project), 520., 96., close, body)
    }
}

impl Desktop {
    pub(crate) fn open_add_to(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let f = self.new_form.read(cx);
        let Some(source) = f.project().map(str::to_string) else { return };
        let machine = f.machine.clone();
        let project = self.aside.merges.id_of(&source).to_string();
        let Some(origin) =
            self.store.origins.get(&source).or_else(|| self.aside.merges.checkouts(&source).iter().find_map(|c| self.store.origins.get(c))).cloned()
        else {
            return;
        };
        let name = origin.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("repository").to_string();
        let last = self.draft_preparation(cx);
        let opening = Opening {
            project: self.repo_name(&source),
            machine_name: self.machine_name(&Some(machine.clone()).filter(|m| !m.is_empty())),
            folder: last.map_or_else(|| format!("~/code/{name}"), |p| p.path.clone()),
            failed_access: last.is_some_and(|p| p.phase == agents::setup::Phase::NoAccess),
            direct: self.fleet.cloud.reads.contains_key(&machine),
            copied_before: self.store.project_copies.get(&project).is_some_and(|m| m.contains(&machine)),
            origin,
            machine,
        };
        let (machine, origin) = (opening.machine.clone(), opening.origin.clone());
        self.handoff.read(cx).add_to.clone().update(cx, |a, cx| a.reset(opening, window, cx));
        if !machine.is_empty() {
            let unknown = self.handoff.read(cx).add_to.clone().read(cx).choice.access == Access::Unknown;
            if unknown && self.agents.machine_can(&machine, agents::setup::SETUP_CHECK_CAP) {
                let id = format!("check-{}", agents::request_id());
                if self.outbox.project_setup_check(&machine, &id, &origin) {
                    self.handoff.read(cx).add_to.clone().update(cx, |a, _| a.asking(hosts::session::tag(&machine, &id)));
                }
            }
            let local = project::start::checkout(self.aside.merges.checkouts(&source), None).map(str::to_string);
            if let Some(local) = local.filter(|_| self.agents.machine_can("", agents::setup::IGNORED_CAP)) {
                let id = format!("ignored-add-{}", agents::request_id());
                if self.outbox.project_ignored(&local, &id) {
                    self.handoff.read(cx).add_to.clone().update(cx, |a, _| a.files_request = Some(id));
                }
            }
        }
        self.open(Overlay::AddTo, window, cx);
    }

    pub(crate) fn add_to_view(&mut self, cx: &App) -> Div {
        div().absolute().inset_0().child(self.handoff.read(cx).add_to.clone())
    }

    pub(crate) fn on_add_to_event(&mut self, _: &Entity<AddTo>, ev: &AddToEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            AddToEvent::Close => self.close_overlay(window, cx),
            AddToEvent::SignIn => {
                self.close_overlay(window, cx);
                self.setup_github(window, cx);
            }
            AddToEvent::Submit => {
                let a = self.handoff.read(cx).add_to.clone().read(cx);
                if !(a.direct || a.choice.ready()) {
                    return;
                }
                let (copy, path, files) = (a.copy(), a.folder.read(cx).value().trim().to_string(), a.picks.chosen());
                self.close_overlay(window, cx);
                self.setup_with(Some(copy), Some(path), files, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Access, Choice, Method};

    #[test]
    fn a_machine_that_cant_read_the_repository_is_copied_to_unless_clone_was_picked() {
        let mut c = Choice::new(Access::Checking, false);
        assert_eq!(c.method, Method::Clone);
        c.checked(Access::No);
        assert_eq!(c.method, Method::Copy);

        let mut picked = Choice::new(Access::Checking, false);
        picked.pick(Method::Clone);
        picked.checked(Access::No);
        assert_eq!(picked.method, Method::Clone);
        assert!(!picked.ready());
    }

    #[test]
    fn cloning_waits_for_the_access_check_while_copying_does_not() {
        let mut c = Choice::new(Access::Checking, false);
        assert!(!c.ready());
        c.pick(Method::Copy);
        assert!(c.ready());
        c.pick(Method::Clone);
        c.checked(Access::Ok);
        assert!(c.ready());
    }

    #[test]
    fn a_project_copied_before_or_known_unreadable_starts_on_copy() {
        assert_eq!(Choice::new(Access::Unknown, true).method, Method::Copy);
        assert_eq!(Choice::new(Access::No, false).method, Method::Copy);
        assert_eq!(Choice::new(Access::Ok, false).method, Method::Clone);
    }
}
