//! A Boat account on this Mac's pocketd: signing in to it in the browser, and the cloud machines made on it, which
//! pocketd then links as hosts. A Boat machine is somewhere to run a session, never a Space.

use crate::desktop::Desktop;
use crate::desktop::chrome::Overlay;
use agents::Summary;
use agents::boat::{Account, Reply};
use agents::hosts::Link;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

/// A `boat.*` verb waiting on its answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ask {
    Status,
    /// Under way until the account connects or pocketd says it failed.
    SignIn,
    Disconnect,
    Create,
}

/// The account as pocketd last said, and the one verb under way; plain data, so it can be tested.
#[derive(Default, Debug, PartialEq)]
pub(crate) struct State {
    /// None until pocketd answers.
    pub account: Option<Account>,
    pub asked: Option<(String, Ask)>,
    pub error: Option<String>,
    /// Where the browser went for the sign-in under way.
    pub url: Option<String>,
}

/// What an answer means for the fields beyond the state.
#[derive(Debug, PartialEq)]
pub(crate) enum Applied {
    Answered(Ask),
    /// The authorize page, to open in the browser.
    Open(String),
    /// A failed wake or sleep, which no form shows.
    Failed(String),
    Nothing,
}

impl State {
    pub fn ask(&mut self, request: String, ask: Ask) {
        self.asked = Some((request, ask));
        self.error = None;
        self.url = None;
    }

    pub fn busy(&self) -> Option<Ask> {
        self.asked.as_ref().map(|(_, a)| *a)
    }

    pub fn cancel_sign_in(&mut self) {
        if self.busy() == Some(Ask::SignIn) {
            self.asked = None;
            self.url = None;
        }
    }

    pub fn apply(&mut self, reply: Reply) -> Applied {
        if let Reply::SignIn { request, url } = &reply {
            if !self.asked.as_ref().is_some_and(|(r, a)| r == request && *a == Ask::SignIn) {
                return Applied::Nothing;
            }
            self.url = Some(url.clone());
            return Applied::Open(url.clone());
        }
        let (Reply::Account { request, .. } | Reply::Done(request) | Reply::Failed { request, .. }) = &reply else { return Applied::Nothing };
        let signing_in = self.busy() == Some(Ask::SignIn);
        let ask = self.asked.as_ref().filter(|(r, _)| r == request).map(|(_, a)| *a);
        if ask.is_some() {
            self.asked = None;
        }
        match (reply, ask) {
            // pocketd broadcasts the account under an id of its own when the browser's sign-in ends.
            (Reply::Account { account, .. }, _) if signing_in && account.connected => {
                self.asked = None;
                self.url = None;
                self.account = Some(account);
                Applied::Answered(Ask::SignIn)
            }
            (Reply::Account { account, .. }, ask) => {
                self.account = Some(account);
                ask.map_or(Applied::Nothing, Applied::Answered)
            }
            (Reply::Failed { message, .. }, Some(_)) => {
                self.error = Some(message);
                self.url = None;
                Applied::Nothing
            }
            (Reply::Failed { message, .. }, None) => Applied::Failed(message),
            (Reply::Done(_) | Reply::SignIn { .. }, _) => Applied::Nothing,
        }
    }

    /// Takes the `host.update` that answers a create; true when it does.
    pub fn created(&mut self, request: &str) -> bool {
        let answers = self.asked.as_ref().is_some_and(|(r, a)| r == request && *a == Ask::Create);
        if answers {
            self.asked = None;
        }
        answers
    }
}

/// The first of cloud-1, cloud-2… that no machine in `taken` has.
pub(crate) fn next_name<'a>(taken: impl IntoIterator<Item = &'a str>) -> String {
    let taken: Vec<&str> = taken.into_iter().collect();
    (1..).map(|n| format!("cloud-{n}")).find(|name| !taken.contains(&name.as_str())).expect("an unbounded range has a free name")
}

pub(crate) fn size_label(size: &str) -> &'static str {
    match size {
        "small" => "Small",
        "large" => "Large",
        "xlarge" => "X-Large",
        _ => "Default",
    }
}

/// A size's make-up, and its price an hour when Boat's list has one.
pub(crate) fn size_spec(size: &str) -> (&'static str, Option<&'static str>) {
    match size {
        "small" => ("2 vCPU \u{b7} 4 GB", Some("$0.018/h")),
        "large" => ("8 vCPU \u{b7} 16 GB", None),
        "xlarge" => ("16 vCPU \u{b7} 32 GB", None),
        _ => ("4 vCPU \u{b7} 8 GB", Some("$0.036/h")),
    }
}

/// The sizes the sheet offers; the bigger ones need a bigger plan than the trial's.
pub(crate) const SHEET_SIZES: [&str; 3] = ["small", "default", "large"];

pub(crate) fn on_trial(size: &str) -> bool {
    matches!(size, "small" | "default")
}

/// `size` unless the trial can't make it, then the smallest.
pub(crate) fn usable_size(size: &'static str, trial: bool) -> &'static str {
    if trial && !on_trial(size) { agents::boat::SIZES[0] } else { size }
}

/// How many sessions run on Boat machine `host`, and whether any is working.
pub(crate) fn activity(agents: &[Summary], host: &str) -> (usize, bool) {
    let on: Vec<&Summary> = agents.iter().filter(|a| hosts::session::untag(&a.id).0 == Some(host)).collect();
    (on.len(), on.iter().any(|a| a.status == "working"))
}

/// What the composer says while its session's machine sleeps.
pub(crate) fn asleep_line(name: &str) -> String {
    format!("{name} is asleep \u{b7} sending wakes it, about 10 s")
}

/// A session waiting for a Boat machine to come up, to move there.
struct Moving {
    agent: String,
    /// None until the machine being made has its host.
    host: Option<String>,
}

pub(crate) struct Boat {
    pub name: Entity<InputState>,
    /// One of `agents::boat::SIZES`, for the next machine.
    pub size: &'static str,
    pub state: State,
    /// The session the sheet was opened from, which moves to the machine it makes.
    from: Option<String>,
    moving: Option<Moving>,
}

impl Boat {
    pub fn new(window: &mut Window, cx: &mut Context<Desktop>) -> (Self, Vec<Subscription>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("cloud-1"));
        let subs = vec![cx.subscribe_in(&name, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => this.boat_create(cx),
            InputEvent::Change => {
                this.fleet.boat.state.error = None;
                cx.notify();
            }
            _ => {}
        })];
        (Self { name, size: "small", state: State::default(), from: None, moving: None }, subs)
    }

    pub fn trial(&self) -> bool {
        self.state.account.as_ref().is_some_and(|a| a.trial)
    }

    /// Whether the sheet opened from a session, so it creates and moves.
    pub fn moves(&self) -> bool {
        self.from.is_some()
    }
}

impl Desktop {
    pub(crate) fn boat_status(&mut self) {
        if self.agents.boat_offered() {
            let request = self.outbox.local.boat_status();
            self.fleet.boat.state.ask(request, Ask::Status);
        }
    }

    /// Opens the Run on Boat sheet, from session `from` when it is to move to the machine it makes.
    pub(crate) fn open_boat(&mut self, from: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.agents.boat_offered() {
            let name = next_name(self.fleet.hosts.list.iter().flat_map(|h| [h.id.as_str(), h.name.as_str()]));
            self.fleet.boat.name.update(cx, |f, cx| f.set_value(name, window, cx));
            self.fleet.boat.from = from;
        }
        self.open(Overlay::Boat, window, cx);
    }

    /// Focuses the name of the machine to make, once there is an account to make it on.
    pub(crate) fn focus_boat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = &self.fleet.boat;
        if b.state.account.as_ref().is_some_and(|a| a.connected) {
            b.name.update(cx, |f, cx| f.focus(window, cx));
        }
    }

    pub(crate) fn boat_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.fleet.boat.state.busy().is_some() {
            return;
        }
        let request = self.outbox.local.boat_signin();
        self.fleet.boat.state.ask(request, Ask::SignIn);
        cx.notify();
    }

    pub(crate) fn boat_cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.fleet.boat.state.busy() == Some(Ask::SignIn) {
            self.outbox.local.boat_signin_cancel();
            self.fleet.boat.state.cancel_sign_in();
            cx.notify();
        }
    }

    pub(crate) fn boat_open_again(&mut self, cx: &mut Context<Self>) {
        if let Some(url) = self.fleet.boat.state.url.clone() {
            self.open_link(&url, cx);
        }
    }

    pub(crate) fn boat_disconnect(&mut self, cx: &mut Context<Self>) {
        let request = self.outbox.local.boat_disconnect();
        self.fleet.boat.state.ask(request, Ask::Disconnect);
        cx.notify();
    }

    pub(crate) fn boat_create(&mut self, cx: &mut Context<Self>) {
        let b = &self.fleet.boat;
        let name = b.name.read(cx).value().trim().to_string();
        if name.is_empty() || b.state.busy().is_some() {
            return;
        }
        let archives = hosts::dist_dir().map(|d| d.display().to_string());
        let request = self.outbox.local.boat_create(&name, usable_size(b.size, b.trial()), archives.as_deref());
        self.fleet.boat.state.ask(request, Ask::Create);
        cx.notify();
    }

    pub(crate) fn set_boat_size(&mut self, size: &str, cx: &mut Context<Self>) {
        let trial = self.fleet.boat.trial();
        if let Some(size) = agents::boat::SIZES.into_iter().find(|s| *s == size).filter(|s| !trial || on_trial(s)) {
            self.fleet.boat.size = size;
            cx.notify();
        }
    }

    pub(crate) fn wake_host(&mut self, id: &str) {
        self.outbox.local.host_wake(id);
    }

    /// Wakes Boat machine `host` if it sleeps, as opening it or sending to it is using it.
    pub(crate) fn wake_if_asleep(&mut self, host: &str) {
        if self.fleet.hosts.links.get(host) == Some(&Link::Asleep) {
            self.wake_host(host);
        }
    }

    /// Wakes the asleep Boat machine that `agent` runs on.
    pub(crate) fn wake_for(&mut self, agent: &str) {
        if let Some(host) = hosts::session::untag(agent).0 {
            self.wake_if_asleep(host);
        }
    }

    pub(crate) fn sleep_host(&mut self, id: &str) {
        self.outbox.local.host_sleep(id);
    }

    /// What the composer says of `agent`'s machine while it sleeps.
    pub(crate) fn asleep_said(&self, agent: &str) -> Option<(&'static str, String)> {
        let host = hosts::session::untag(agent).0.filter(|h| self.is_boat(h))?;
        (self.fleet.hosts.links.get(host) == Some(&Link::Asleep)).then(|| ("moon", asleep_line(&self.host_name(host))))
    }

    /// The line a session's card says of the Boat machine it runs on: its boat and name, or its moon while it sleeps.
    pub(crate) fn boat_notice(&self, agent: &str) -> Option<ui::Notice> {
        let host = hosts::session::untag(agent).0.filter(|h| self.is_boat(h))?;
        let asleep = self.fleet.hosts.links.get(host) == Some(&Link::Asleep);
        Some(ui::Notice { icon: Some(if asleep { "moon" } else { "boat" }), text: self.host_name(host).into(), warn: false })
    }

    /// Moves session `agent` to Boat machine `host`: now when it is up, else once it is, waking it if it sleeps.
    pub(crate) fn move_to_boat(&mut self, agent: &str, host: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.fleet.hosts.links.online(host) {
            return self.open_handoff(agent, Some(host.to_string()), window, cx);
        }
        self.wake_if_asleep(host);
        self.fleet.boat.moving = Some(Moving { agent: agent.to_string(), host: Some(host.to_string()) });
        cx.notify();
    }

    /// Opens the handoff of the session waiting for Boat machine `host`, which just came up.
    pub(crate) fn boat_online(&mut self, host: &str, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.fleet.boat.moving.as_ref().is_some_and(|m| m.host.as_deref() == Some(host));
        if let Some(m) = self.fleet.boat.moving.take().filter(|_| waiting) {
            self.open_handoff(&m.agent, Some(host.to_string()), window, cx);
        }
    }

    pub(crate) fn on_boat(&mut self, reply: Reply, _: &mut Window, cx: &mut Context<Self>) {
        match self.fleet.boat.state.apply(reply) {
            Applied::Open(url) => self.open_link(&url, cx),
            Applied::Failed(message) => self.fail(message, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The `host.update` for request `request`, when it answers a create: the sheet shuts, and the session it was
    /// opened from moves to `host` once that is up.
    pub(crate) fn boat_created(&mut self, request: &str, host: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.fleet.boat.state.created(request) {
            return;
        }
        if let Some(agent) = self.fleet.boat.from.take() {
            self.fleet.boat.moving = Some(Moving { agent, host: Some(host.to_string()) });
        }
        if self.overlay == Some(Overlay::Boat) {
            self.close_overlay(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Applied, Ask, State, activity, asleep_line, next_name, usable_size};
    use agents::Summary;
    use agents::boat::{Account, Reply};

    fn connected() -> Account {
        Account { connected: true, account: Some("mingo".into()), plan: Some("plan_20".into()), balance: Some(14.8), trial: false }
    }

    #[test]
    fn an_answer_to_the_verb_under_way_ends_it_and_shows_the_account() {
        let mut s = State::default();
        s.ask("boat-1".into(), Ask::Disconnect);
        assert_eq!(s.busy(), Some(Ask::Disconnect));
        assert_eq!(s.apply(Reply::Account { request: "boat-1".into(), account: connected() }), Applied::Answered(Ask::Disconnect));
        assert_eq!((s.busy(), s.account), (None, Some(connected())));
    }

    #[test]
    fn a_sign_in_opens_the_browser_and_ends_when_the_account_connects_under_any_id() {
        let mut s = State::default();
        s.ask("boat-1".into(), Ask::SignIn);
        assert_eq!(s.apply(Reply::SignIn { request: "boat-1".into(), url: "https://boat.dev/a".into() }), Applied::Open("https://boat.dev/a".into()));
        assert_eq!((s.busy(), s.url.as_deref()), (Some(Ask::SignIn), Some("https://boat.dev/a")));
        assert_eq!(s.apply(Reply::Account { request: "".into(), account: Account::default() }), Applied::Nothing, "not signed in yet");
        assert_eq!(s.busy(), Some(Ask::SignIn));
        assert_eq!(s.apply(Reply::Account { request: "".into(), account: connected() }), Applied::Answered(Ask::SignIn));
        assert_eq!((s.busy(), s.url, s.account), (None, None, Some(connected())));
    }

    #[test]
    fn a_refused_sign_in_shows_in_the_sheet_and_a_failed_wake_does_not() {
        let mut s = State::default();
        s.ask("boat-1".into(), Ask::SignIn);
        let refused = Reply::Failed { request: "boat-1".into(), message: "Boat turned the sign-in down".into() };
        assert_eq!(s.apply(refused), Applied::Nothing);
        assert_eq!((s.busy(), s.error.as_deref()), (None, Some("Boat turned the sign-in down")));
        let wake = Reply::Failed { request: "boat-2".into(), message: "Boat is down".into() };
        assert_eq!(s.apply(wake), Applied::Failed("Boat is down".into()));
    }

    #[test]
    fn cancelling_a_sign_in_forgets_its_page_and_leaves_other_verbs_alone() {
        let mut s = State::default();
        s.ask("boat-1".into(), Ask::SignIn);
        s.apply(Reply::SignIn { request: "boat-1".into(), url: "https://boat.dev/a".into() });
        s.cancel_sign_in();
        assert_eq!((s.busy(), s.url.as_deref()), (None, None));
        s.ask("boat-2".into(), Ask::Create);
        s.cancel_sign_in();
        assert_eq!(s.busy(), Some(Ask::Create));
    }

    #[test]
    fn an_older_answer_leaves_the_verb_under_way() {
        let mut s = State::default();
        s.ask("boat-2".into(), Ask::Create);
        assert_eq!(s.apply(Reply::Account { request: "boat-1".into(), account: Account::default() }), Applied::Nothing);
        assert_eq!(s.busy(), Some(Ask::Create));
        assert!(!s.created("boat-1"));
        assert!(s.created("boat-2"));
        assert_eq!(s.busy(), None);
    }

    #[test]
    fn asking_again_clears_the_last_error() {
        let mut s = State { error: Some("nope".into()), ..State::default() };
        s.ask("boat-3".into(), Ask::Create);
        assert_eq!(s.error, None);
    }

    #[test]
    fn a_new_machine_takes_the_first_cloud_name_nobody_has() {
        assert_eq!(next_name([]), "cloud-1");
        assert_eq!(next_name(["cloud-1", "devbox", "cloud-3"]), "cloud-2");
        assert_eq!(next_name(["cloud-1", "cloud-2"]), "cloud-3");
    }

    #[test]
    fn the_trial_keeps_the_big_sizes_out() {
        assert_eq!([usable_size("large", true), usable_size("default", true), usable_size("large", false)], ["small", "default", "large"]);
    }

    #[test]
    fn a_machines_sessions_are_those_tagged_with_its_id() {
        let session = |id: &str, status: &str| Summary { id: id.into(), status: status.into(), ..Summary::default() };
        let list = [session("cloud-1/a", "idle"), session("cloud-1/b", "working"), session("devbox/c", "working"), session("d", "working")];
        assert_eq!(activity(&list, "cloud-1"), (2, true));
        assert_eq!(activity(&list[..1], "cloud-1"), (1, false));
        assert_eq!(activity(&list, "cloud-2"), (0, false));
    }

    #[test]
    fn the_composer_says_a_sleeping_machine_wakes_on_send() {
        assert_eq!(asleep_line("cloud-1"), "cloud-1 is asleep \u{b7} sending wakes it, about 10 s");
    }
}
