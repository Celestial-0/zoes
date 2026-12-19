pub(crate) mod dither;
pub(crate) mod view;

use agents::cloud::{Account, Stage, Verb};
use gpui_kit::Task;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Gate {
    #[default]
    Hold,
    Open,
    SignIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Facts {
    pub(crate) account: Known,
    pub(crate) offered: bool,
    pub(crate) said_hello: bool,
    pub(crate) waited: bool,
    pub(crate) skipped: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Unknown,
    SignedOut,
    SignedIn,
}

const HOLD_FOR: std::time::Duration = std::time::Duration::from_secs(5);

impl Gate {
    /// A reconnect resets the account to unknown, and a working app must not blank for it, so an unknown account keeps
    /// the last answer. No sign-in is possible when pocketd is outdated or unreachable: the app opens, as it did before.
    pub(crate) fn next(self, f: Facts) -> Gate {
        match f.account {
            _ if f.skipped => Gate::Open,
            Known::SignedIn => Gate::Open,
            Known::SignedOut if f.offered => Gate::SignIn,
            Known::SignedOut => Gate::Open,
            Known::Unknown if self != Gate::Hold => self,
            Known::Unknown if f.waited || (f.said_hello && !f.offered) => Gate::Open,
            Known::Unknown => Gate::Hold,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Provider {
    Apple,
    Google,
    GitHub,
}

impl Provider {
    pub(crate) const ALL: [Provider; 3] = [Provider::Apple, Provider::Google, Provider::GitHub];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Provider::Apple => "Apple",
            Provider::Google => "Google",
            Provider::GitHub => "GitHub",
        }
    }

    fn param(self) -> &'static str {
        match self {
            Provider::Apple => "apple",
            Provider::Google => "google",
            Provider::GitHub => "github",
        }
    }

    pub(crate) fn link(self, link: &str) -> String {
        format!("{link}{}provider={}", if link.contains('?') { '&' } else { '?' }, self.param())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Attempt {
    #[default]
    Idle,
    Starting(Provider),
    Waiting(Option<Provider>),
    Cancelling,
    Failed {
        provider: Option<Provider>,
        reason: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Seen<'a> {
    pub(crate) account: Known,
    pub(crate) pending: bool,
    pub(crate) asking: bool,
    pub(crate) error: Option<&'a str>,
}

impl Attempt {
    pub(crate) fn provider(&self) -> Option<Provider> {
        match self {
            Attempt::Starting(p) => Some(*p),
            Attempt::Waiting(p) => *p,
            Attempt::Failed { provider, .. } => *provider,
            Attempt::Idle | Attempt::Cancelling => None,
        }
    }

    /// Whether the buttons take a press.
    pub(crate) fn picking(&self) -> bool {
        matches!(self, Attempt::Idle | Attempt::Failed { .. })
    }

    /// An expired code leaves pocketd signed out with no error, so a code that was waiting and is gone, with no Cancel
    /// pressed, is a failure however quiet pocketd was about it.
    pub(crate) fn next(self, seen: Seen) -> Attempt {
        let failed = |provider, reason: Option<&str>| Attempt::Failed { provider, reason: reason.map(str::to_owned) };
        match (seen.account, self) {
            (Known::SignedIn, _) => Attempt::Idle,
            (Known::Unknown, Attempt::Cancelling) => Attempt::Waiting(None),
            (Known::Unknown, now) => now,
            (Known::SignedOut, now) if seen.pending => match now {
                Attempt::Starting(p) => Attempt::Waiting(Some(p)),
                Attempt::Waiting(p) => Attempt::Waiting(p),
                Attempt::Cancelling => Attempt::Cancelling,
                Attempt::Idle | Attempt::Failed { .. } => Attempt::Waiting(None),
            },
            (Known::SignedOut, Attempt::Starting(p)) if seen.asking => Attempt::Starting(p),
            (Known::SignedOut, Attempt::Starting(p)) => failed(Some(p), seen.error),
            (Known::SignedOut, Attempt::Waiting(p)) => failed(p, seen.error),
            (Known::SignedOut, Attempt::Cancelling) => Attempt::Idle,
            (Known::SignedOut, now) => now,
        }
    }
}

/// Signing in ends the choice to go without an account, so a Mac signed out later is asked again.
pub(crate) fn still_skipped(skipped: bool, account: &Account) -> bool {
    skipped && !account.signed_in()
}

pub(crate) struct SignIn {
    pub(crate) gate: Gate,
    pub(crate) attempt: Attempt,
    pub(crate) texture: Option<Arc<dither::Frame>>,
    pub(crate) drive: Option<Task<()>>,
    pub(crate) cut_for: (u32, u32, u32),
    pub(crate) since: std::time::Instant,
}

impl SignIn {
    pub(crate) fn new() -> Self {
        Self { gate: Gate::default(), attempt: Attempt::default(), texture: None, drive: None, cut_for: (0, 0, 0), since: std::time::Instant::now() }
    }

    pub(crate) fn sync(&mut self, account: &Account, offered: bool, said_hello: bool, skipped: bool) -> Gate {
        let known = match account.stage() {
            Stage::Unknown => Known::Unknown,
            Stage::SignedIn { .. } => Known::SignedIn,
            Stage::SignedOut | Stage::Pending(_) => Known::SignedOut,
        };
        let waited = self.since.elapsed() > HOLD_FOR;
        self.gate = self.gate.next(Facts { account: known, offered, said_hello, waited, skipped });
        let seen = Seen {
            account: known,
            pending: matches!(account.stage(), Stage::Pending(_)),
            asking: account.waiting() == Some(Verb::Login),
            error: account.error(),
        };
        self.attempt = std::mem::take(&mut self.attempt).next(seen);
        self.gate
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agents::cloud::{Reply, Status};

    fn facts(account: Known) -> Facts {
        Facts { account, offered: true, said_hello: true, waited: false, skipped: false }
    }

    #[test]
    fn the_app_waits_for_pocketd_to_say_whether_this_mac_is_signed_in() {
        assert_eq!(Gate::Hold.next(facts(Known::Unknown)), Gate::Hold);
        assert_eq!(Gate::Hold.next(Facts { said_hello: false, offered: false, ..facts(Known::Unknown) }), Gate::Hold);
    }

    #[test]
    fn a_signed_in_mac_opens_and_a_signed_out_one_asks_for_sign_in() {
        assert_eq!(Gate::Hold.next(facts(Known::SignedIn)), Gate::Open);
        assert_eq!(Gate::Hold.next(facts(Known::SignedOut)), Gate::SignIn);
        assert_eq!(Gate::SignIn.next(facts(Known::SignedIn)), Gate::Open);
        assert_eq!(Gate::Open.next(facts(Known::SignedOut)), Gate::SignIn);
    }

    #[test]
    fn a_signed_out_mac_that_chose_to_go_without_an_account_opens() {
        let skipped = Facts { skipped: true, ..facts(Known::SignedOut) };
        assert_eq!(Gate::Hold.next(skipped), Gate::Open);
        assert_eq!(Gate::SignIn.next(skipped), Gate::Open);
        assert_eq!(Gate::Open.next(skipped), Gate::Open);
    }

    #[test]
    fn going_without_an_account_opens_the_app_while_pocketd_reconnects() {
        let reconnecting = Facts { skipped: true, ..facts(Known::Unknown) };
        assert_eq!(Gate::SignIn.next(reconnecting), Gate::Open);
        assert_eq!(Gate::Hold.next(reconnecting), Gate::Open);
    }

    fn said(status: Status) -> Account {
        let mut account = Account::default();
        account.apply(Reply::Status { status, answers: None });
        account
    }

    #[test]
    fn going_without_an_account_lasts_until_this_mac_signs_in() {
        let signed_out = said(Status::default());
        let signed_in = said(Status { signed_in: true, ..Status::default() });
        assert!(still_skipped(true, &signed_out));
        assert!(still_skipped(true, &Account::default()), "a reconnect says nothing yet");
        assert!(!still_skipped(true, &signed_in));
        assert!(!still_skipped(false, &signed_out));
    }

    #[test]
    fn a_reconnect_does_not_blank_an_open_app_or_flash_the_app_over_the_sign_in() {
        assert_eq!(Gate::Open.next(facts(Known::Unknown)), Gate::Open);
        assert_eq!(Gate::SignIn.next(facts(Known::Unknown)), Gate::SignIn);
    }

    #[test]
    fn nobody_is_locked_out_when_pocketd_cannot_sign_in() {
        let outdated = Facts { offered: false, ..facts(Known::Unknown) };
        assert_eq!(Gate::Hold.next(outdated), Gate::Open);
        assert_eq!(Gate::Hold.next(Facts { offered: false, ..facts(Known::SignedOut) }), Gate::Open);
    }

    #[test]
    fn a_silent_or_unreachable_pocketd_cannot_hold_the_app_back_for_ever_but_is_waited_for_first() {
        let silent = Facts { said_hello: false, ..facts(Known::Unknown) };
        assert_eq!(Gate::Hold.next(silent), Gate::Hold);
        assert_eq!(Gate::Hold.next(Facts { waited: true, ..silent }), Gate::Open);
        assert_eq!(Gate::SignIn.next(Facts { waited: true, ..facts(Known::Unknown) }), Gate::SignIn);
    }

    fn seen(account: Known) -> Seen<'static> {
        Seen { account, pending: false, asking: false, error: None }
    }

    #[test]
    fn a_picked_provider_is_remembered_until_the_code_arrives_and_through_the_wait() {
        let pending = Seen { pending: true, ..seen(Known::SignedOut) };
        let asking = Seen { asking: true, ..seen(Known::SignedOut) };
        let a = Attempt::Starting(Provider::GitHub);
        assert_eq!(a.clone().next(asking), Attempt::Starting(Provider::GitHub));
        assert_eq!(a.next(pending), Attempt::Waiting(Some(Provider::GitHub)));
        assert_eq!(Attempt::Starting(Provider::GitHub).next(seen(Known::Unknown)).provider(), Some(Provider::GitHub));
        assert_eq!(Attempt::Waiting(Some(Provider::Google)).next(pending), Attempt::Waiting(Some(Provider::Google)));
    }

    #[test]
    fn a_cancel_cut_off_by_a_reconnect_offers_cancel_again() {
        assert_eq!(Attempt::Cancelling.next(seen(Known::Unknown)), Attempt::Waiting(None));
    }

    #[test]
    fn a_code_that_expired_quietly_reads_as_a_failure_but_cancel_does_not() {
        let out = seen(Known::SignedOut);
        assert_eq!(Attempt::Waiting(Some(Provider::GitHub)).next(out), Attempt::Failed { provider: Some(Provider::GitHub), reason: None });
        assert_eq!(Attempt::Cancelling.next(Seen { pending: true, ..out }), Attempt::Cancelling);
        assert_eq!(Attempt::Cancelling.next(out), Attempt::Idle);
    }

    #[test]
    fn a_refused_login_fails_with_its_reason_and_signing_in_clears_it() {
        let refused = Seen { error: Some("no route to host"), ..seen(Known::SignedOut) };
        assert_eq!(
            Attempt::Starting(Provider::Apple).next(refused),
            Attempt::Failed { provider: Some(Provider::Apple), reason: Some("no route to host".into()) }
        );
        assert_eq!(Attempt::Failed { provider: None, reason: None }.next(seen(Known::SignedIn)), Attempt::Idle);
    }

    #[test]
    fn a_code_pending_at_launch_waits_with_no_provider_and_a_failure_stays_until_the_next_pick() {
        let pending = Seen { pending: true, ..seen(Known::SignedOut) };
        assert_eq!(Attempt::Idle.next(pending), Attempt::Waiting(None));
        let failed = Attempt::Failed { provider: Some(Provider::Google), reason: None };
        assert_eq!(failed.clone().next(seen(Known::SignedOut)), failed);
        assert_eq!(Attempt::Waiting(None).next(seen(Known::SignedOut)), Attempt::Failed { provider: None, reason: None });
    }

    #[test]
    fn the_browser_is_sent_to_the_picked_provider_with_the_code_kept() {
        assert_eq!(Provider::GitHub.link("https://api.zoes.app/device?code=WDJ-MJH"), "https://api.zoes.app/device?code=WDJ-MJH&provider=github");
        assert_eq!(Provider::Apple.link("https://api.zoes.app/device"), "https://api.zoes.app/device?provider=apple");
    }
}
