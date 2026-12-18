//! Who steers an agent's tab. The agent and its user share it: either may follow a link to any site, and the agent
//! looks again after the user steps in.
use super::control::origin;
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    time::{Duration, Instant},
};
use url::{Host, Url};

/// How long the user leaves the page alone before the agent goes on.
pub(super) const IDLE: Duration = Duration::from_secs(2);
/// How long after the user's press or key a navigation still counts as theirs.
const FOLLOWS: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Steer {
    active: Cell<bool>,
    /// The local servers opened in this tab. A site may send the tab back to one, as a sign-in does.
    opened: RefCell<HashSet<String>>,
    /// Whether the page on screen is a local server's, and the one the tab is on its way to.
    here: Cell<bool>,
    bound: Cell<bool>,
    /// What the user has done to the page, and how much of it the agent has looked at.
    acts: Cell<u64>,
    seen: Cell<u64>,
    last_act: Cell<Option<Instant>>,
    /// The user's last input the app itself passed on, which no page can fake.
    hand: Cell<Option<Instant>>,
    /// The agent's last step on the page.
    step: Cell<Option<Instant>>,
    moves: Cell<u64>,
    blocked: RefCell<Option<String>>,
}

impl Steer {
    pub(super) fn start(&self) {
        self.stop();
        self.active.set(true);
    }

    pub(super) fn stop(&self) {
        self.active.set(false);
        self.opened.take();
        self.blocked.take();
        for flag in [&self.here, &self.bound] {
            flag.set(false);
        }
        for at in [&self.last_act, &self.hand, &self.step] {
            at.set(None);
        }
        self.seen.set(self.acts.get());
    }

    pub(super) fn active(&self) -> bool {
        self.active.get()
    }

    /// The user or the agent asked for `url` by its address, which needs no leave.
    pub(super) fn open(&self, url: &str) {
        if let Some(site) = origin(url).filter(|_| self.active() && is_local(url)) {
            self.opened.borrow_mut().insert(site);
        }
    }

    /// Whether the tab may go to `url`. A website can't take it to a local server the tab never opened, where the
    /// agent could be led to act on what only this machine reaches; the user's own click can.
    pub(super) fn allows(&self, url: &str) -> bool {
        if !self.active() {
            return true;
        }
        let Some(site) = origin(url) else { return false };
        let local = is_local(url);
        if local {
            let from_local = self.here.get() && self.bound.get();
            if !from_local && !self.opened.borrow().contains(&site) && !self.by_hand() {
                *self.blocked.borrow_mut() = Some(site);
                return false;
            }
            self.opened.borrow_mut().insert(site);
        }
        self.bound.set(local);
        self.moves.set(self.moves.get() + 1);
        true
    }

    /// A page committed.
    pub(super) fn arrive(&self, url: &str) {
        self.here.set(is_local(url));
        self.bound.set(self.here.get());
    }

    /// The page on its way never came.
    #[cfg_attr(not(any(chromium, test)), expect(dead_code, reason = "wry doesn't say which page a failure is of"))]
    pub(super) fn stay(&self) {
        self.bound.set(self.here.get());
    }

    /// The user pressed, typed or went somewhere, as the app saw it.
    pub(super) fn touch(&self) {
        if self.active() {
            self.hand.set(Some(Instant::now()));
            self.heard();
        }
    }

    /// The page says the user pressed or typed. It could be lying, so this only holds the agent back.
    pub(super) fn heard(&self) {
        // Agent input on WebView2 reads as the user's to the page.
        let own = cfg!(target_os = "windows") && self.step.get().is_some_and(|at| at.elapsed() < Duration::from_millis(300));
        if self.active() && !own {
            self.last_act.set(Some(Instant::now()));
            self.acts.set(self.acts.get() + 1);
        }
    }

    pub(super) fn stepped(&self) {
        self.step.set(Some(Instant::now()));
    }

    fn by_hand(&self) -> bool {
        self.hand.get().is_some_and(|at| at.elapsed() < FOLLOWS && self.step.get().is_none_or(|step| step < at))
    }

    pub(super) fn acts(&self) -> u64 {
        self.acts.get()
    }

    /// The agent has looked at the page as it was after `acts`.
    pub(super) fn see(&self, acts: u64) {
        self.seen.set(acts);
    }

    /// Whether the user did something to the page the agent hasn't looked at.
    pub(super) fn unseen(&self) -> bool {
        self.acts.get() != self.seen.get()
    }

    pub(super) fn user_busy(&self) -> bool {
        self.last_act.get().is_some_and(|at| at.elapsed() < IDLE)
    }

    pub(super) fn moves(&self) -> u64 {
        self.moves.get()
    }

    pub(super) fn was_blocked(&self) -> bool {
        self.blocked.borrow().is_some()
    }

    /// Why the tab stayed where it was, told once.
    pub(super) fn blocked(&self) -> Option<String> {
        let site: String = self.blocked.take()?.chars().take(120).collect();
        Some(format!("The page tried to open {site}, a local address this tab hasn't opened. Only if the user asked for it, use browser_open."))
    }
}

/// Whether `url` names a server only this machine or its network reaches. Goes by the name: one that resolves to such
/// an address isn't looked up.
pub(super) fn is_local(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else { return false };
    match url.host() {
        Some(Host::Ipv4(ip)) => local_v4(ip),
        Some(Host::Ipv6(ip)) => {
            let first = ip.segments()[0];
            ip.is_loopback() || ip.is_unspecified() || first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80 || ip.to_ipv4_mapped().is_some_and(local_v4)
        }
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            !name.contains('.') || [".localhost", ".local", ".internal", ".lan", ".home.arpa", ".ts.net"].iter().any(|end| name.ends_with(end))
        }
        None => false,
    }
}

fn local_v4(ip: std::net::Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    // 100.64/10 is the carrier range Tailscale gives its machines.
    ip.is_loopback() || ip.is_private() || ip.is_link_local() || a == 0 || (a == 100 && (64..128).contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(url: &str) -> Steer {
        let s = Steer::default();
        s.start();
        s.open(url);
        assert!(s.allows(url));
        s.arrive(url);
        s
    }

    #[test]
    fn a_link_leads_to_any_website() {
        let s = at("https://www.google.com/search?q=zoes.dev");
        for url in ["https://zoes.dev/", "http://example.org", "https://example.org:8443/"] {
            assert!(s.allows(url), "{url}");
            s.arrive(url);
        }
    }

    #[test]
    fn only_web_pages_without_credentials_open() {
        let s = at("https://example.org");
        for url in ["file:///tmp/a", "javascript:alert(1)", "https://foo@example.org", "about:blank"] {
            assert!(!s.allows(url), "{url}");
        }
    }

    #[test]
    fn a_tab_no_agent_drives_goes_anywhere() {
        assert!(Steer::default().allows("file:///tmp/a"));
    }

    #[test]
    fn a_website_cannot_lead_to_a_local_server() {
        let s = at("https://example.org");
        for url in ["http://localhost:3000", "http://127.0.0.1", "http://2130706433/", "http://192.168.0.1", "http://[::1]/", "http://router/"] {
            assert!(!s.allows(url), "{url}");
        }
        assert!(s.was_blocked());
        assert!(s.blocked().is_some_and(|why| why.contains("http://router")));
        assert!(s.blocked().is_none(), "told twice");
    }

    #[test]
    fn a_redirect_from_a_website_cannot_lead_there_either() {
        let s = at("http://localhost:3000");
        assert!(s.allows("https://example.org/away"));
        assert!(!s.allows("http://localhost:9999/admin"), "the local page it left doesn't vouch for the site's redirect");
        s.stay();
        assert!(s.allows("http://localhost:9999/admin"), "back on the local page, its own link works");
    }

    #[test]
    fn a_sign_in_returns_to_the_local_app_it_left() {
        let s = at("http://localhost:3000/login");
        assert!(s.allows("https://accounts.example.org"));
        s.arrive("https://accounts.example.org");
        assert!(s.allows("http://localhost:3000/callback?code=1"));
    }

    #[test]
    fn the_users_own_click_leads_anywhere_but_the_agents_after_it_does_not() {
        let s = at("https://example.org");
        s.touch();
        s.stepped();
        assert!(!s.allows("http://localhost:3000"));
        s.touch();
        assert!(s.allows("http://localhost:3000"));
    }

    #[test]
    fn a_page_claiming_the_user_pressed_only_holds_the_agent_back() {
        let s = at("https://example.org");
        s.heard();
        assert!(s.unseen() && s.user_busy());
        assert!(!s.allows("http://localhost:3000"));
    }

    #[test]
    fn the_agent_looks_again_after_the_user_acts() {
        let s = at("https://example.org");
        assert!(!s.unseen());
        s.touch();
        let looked = s.acts();
        s.touch();
        s.see(looked);
        assert!(s.unseen(), "what the user did during the look is still news");
        s.see(s.acts());
        assert!(!s.unseen());
    }

    #[test]
    fn local_servers_are_told_by_name_and_range() {
        for url in ["http://app.localhost", "http://localhost.", "http://nas.local", "http://100.101.1.2", "http://[fd00::1]", "http://[::ffff:10.0.0.1]"] {
            assert!(is_local(url), "{url}");
        }
        for url in ["https://zoes.dev", "http://100.200.1.1", "http://8.8.8.8", "https://localhost.example.org", "http://[2606:4700::1]", "about:blank"] {
            assert!(!is_local(url), "{url}");
        }
    }
}
