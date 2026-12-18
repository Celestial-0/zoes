//! WebKit sends loopback directly even with a SOCKS proxy. Hold one forward per loopback port
//! for the page's lifetime and show the original address in the browser.
use async_io::Async;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::sync::Arc;
use std::time::Duration;
use url::{Host, Url};

// Translate links within the current preview in the document. A script never
// needs native permission to open another host port.
const LINKS: &str = r"if (location.origin === 'PREVIEW_ORIGIN') addEventListener('click', event => {
    const a = event.target.closest?.('a[href]');
    if (!a || event.defaultPrevented || event.button || event.metaKey || event.shiftKey || event.altKey || event.ctrlKey ||
        a.hasAttribute('download') || (a.target && a.target !== '_self') || a.origin === location.origin) return;
    if (a.protocol !== 'http:' || !['localhost', '127.0.0.1', '[::1]'].includes(a.hostname) || Number(a.port || 80) !== HOST_PORT) return;
    event.preventDefault();
    const dest = new URL(a.href);
    dest.host = location.host;
    location.assign(dest.href);
});";

#[derive(Debug)]
pub struct Request {
    url: Url,
    port: u16,
}

impl Request {
    pub(crate) fn parse(input: &str) -> Option<Self> {
        let url = Url::parse(input).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        let local = match url.host()? {
            Host::Domain(h) => {
                let h = h.trim_end_matches('.');
                h == "localhost" || h.ends_with(".localhost")
            }
            Host::Ipv4(ip) => ip.is_loopback() || ip.is_unspecified(),
            Host::Ipv6(ip) => ip.is_loopback() || ip.is_unspecified() || ip.to_ipv4_mapped().is_some_and(|a| a.is_loopback()),
        };
        local.then_some(Self { port: url.port_or_known_default()?, url })
    }

    fn at(&self, host: &str, port: u16) -> Url {
        let mut url = self.url.clone();
        url.set_host(Some(host)).expect("a parsed HTTP host");
        url.set_port(Some(port)).expect("HTTP URLs accept ports");
        url
    }

    pub fn open(self, preview: u16, key: [u8; 32]) -> io::Result<Forward> {
        if self.url.scheme() == "https" && self.url.host_str() != Some("127.0.0.1") {
            return Err(io::Error::other("WebKit can't verify this HTTPS hostname through a local forward"));
        }
        if let Some(Host::Domain(name)) = self.url.host()
            && name.trim_end_matches('.') != "localhost"
        {
            return Err(io::Error::other("WebKit host previews require localhost or a loopback IP address"));
        }
        let wait = Duration::from_secs(5);
        let mut lease = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, preview).into(), wait)?;
        lease.set_read_timeout(Some(wait))?;
        lease.set_write_timeout(Some(wait))?;
        // Only the proxy advertised over the daemon connection can sign
        // this challenge, even if another listener inherits the control port.
        use ring::{rand::SecureRandom, signature};
        let mut signed = [0; 24];
        signed[..4].copy_from_slice(b"ZPF2");
        signed[4..6].copy_from_slice(&self.port.to_be_bytes());
        ring::rand::SystemRandom::new().fill(&mut signed[6..22]).map_err(|_| io::Error::other("No preview challenge available"))?;
        lease.write_all(&signed[..22])?;
        let mut proof = [0; 64];
        lease.read_exact(&mut signed[22..]).and_then(|()| lease.read_exact(&mut proof)).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => io::Error::other("The host refused the preview"),
            _ => e,
        })?;
        signature::UnparsedPublicKey::new(&signature::ED25519, key).verify(&signed, &proof).map_err(|_| io::Error::other("Unverified host preview"))?;
        let local = u16::from_be_bytes([signed[22], signed[23]]);
        if local == 0 {
            let mut reason = String::new();
            let _ = (&mut lease).take(512).read_to_string(&mut reason);
            let reason = reason.trim();
            return Err(io::Error::other(if reason.is_empty() { "The host refused the preview" } else { reason }));
        }
        let lease = Arc::new(Async::new(lease)?);
        Ok(Forward { request: self, local, lease })
    }
}

pub struct Forward {
    request: Request,
    local: u16,
    lease: Arc<Async<TcpStream>>,
}

impl Drop for Forward {
    fn drop(&mut self) {
        // Wake the waiter even when the tab closes before pocketd does.
        let _ = self.lease.get_ref().shutdown(Shutdown::Both);
    }
}

impl Forward {
    pub fn closed(&self) -> impl Future<Output = io::Result<()>> + use<> {
        self.lease.clone().readable_owned()
    }

    fn live(&self) -> bool {
        matches!(self.lease.get_ref().peek(&mut [0]), Err(e) if e.kind() == io::ErrorKind::WouldBlock)
    }

    fn matches(&self, request: &Request) -> bool {
        request.url.host_str() == Some("127.0.0.1") && request.port == self.local
    }
}

#[derive(Default)]
pub(crate) struct Routes {
    forwards: Vec<Forward>,
    // The cookie store outlives individual leases. Keep its original origin even after revocation.
    store_origin: Option<url::Origin>,
    pub(crate) navigation: u64,
    pending: Option<String>,
    provisional: Option<u16>,
    committed: Option<String>,
}

// A replacement page in the same tab must not reuse the token of an
// outstanding request from its predecessor.
fn next_navigation() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Routes {
    pub(crate) fn begin(&mut self, url: &str) -> Option<Request> {
        self.navigation = next_navigation();
        self.provisional = None;
        let request = Request::parse(url);
        self.pending = request.as_ref().map(|_| url.to_owned());
        request
    }

    pub(crate) fn commit(&mut self, url: String) -> String {
        // Page::load stops the previous provisional load before beginning a
        // request. Any subsequent main-frame commit supersedes that request.
        self.pending = None;
        self.navigation = next_navigation();
        self.provisional = None;
        self.moved(url)
    }

    pub(crate) fn moved(&mut self, url: String) -> String {
        self.committed = Some(url.clone());
        self.display(url)
    }

    // A replacement gets a fresh private cookie store and cannot be
    // invalidated by lease notifications from the previous document.
    pub(crate) fn replace_for(&self, url: &str) -> bool {
        if self.expired() {
            return true;
        }
        let Some(next) = Request::parse(url) else { return false };
        self.store_origin.as_ref().is_some_and(|origin| *origin != next.url.origin())
    }

    pub(crate) fn retry(&self) -> Option<String> {
        self.pending.clone().or_else(|| self.committed.as_ref().filter(|u| !self.allows(u)).map(|u| self.display(u.clone())))
    }

    pub(crate) fn has_document(&self) -> bool {
        self.committed.is_some()
    }

    pub(crate) fn install(&mut self, forward: Forward) -> Url {
        let url = forward.request.at("127.0.0.1", forward.local);
        self.store_origin.get_or_insert_with(|| forward.request.url.origin());
        self.provisional = Some(forward.local);
        self.forwards.retain(|old| old.local != forward.local);
        self.forwards.push(forward);
        url
    }

    pub(crate) fn expired(&self) -> bool {
        self.committed.as_deref().is_some_and(|url| !self.allows(url))
            || self.provisional.is_some_and(|port| !self.forwards.iter().any(|f| f.local == port && f.live()))
    }

    pub(crate) fn link_script(&self) -> Option<String> {
        let request = Request::parse(self.committed.as_deref()?)?;
        let f = self.forwards.iter().find(|f| f.matches(&request) && f.live())?;
        Some(LINKS.replace("PREVIEW_ORIGIN", &request.url.origin().ascii_serialization()).replace("HOST_PORT", &f.request.port.to_string()))
    }

    pub(crate) fn rules(&self) -> (String, Vec<u16>) {
        let mut revoked = Vec::new();
        use serde_json::json;
        let authority = r"^[a-z]+://([^/]*@)?";
        let mut rules: Vec<_> = [r"([^/]*\.)?localhost\.*", r"127\.[0-9.]+", r"0\.0\.0\.0", r"\[::1?\]", r"\[::ffff:7f[0-9a-f]+:[0-9a-f]+\]"]
            .into_iter()
            .map(|host| json!({"trigger":{"url-filter":format!("{authority}{host}[:/]")},"action":{"type":"block"}}))
            .collect();
        for f in &self.forwards {
            if !f.live() {
                revoked.push(f.local);
                continue;
            }
            let filter = format!(r"{authority}127\.0\.0\.1:{}/", f.local);
            // A previous preview's exception must never apply to a different top-level document.
            rules.push(json!({"trigger":{"url-filter":filter,"if-top-url":[filter]},"action":{"type":"ignore-previous-rules"}}));
        }
        (serde_json::Value::Array(rules).to_string(), revoked)
    }

    // Keep each revoked port reserved until the installed rules no longer allow it.
    pub(crate) fn release(&mut self, revoked: &[u16]) {
        self.forwards.retain(|f| !revoked.contains(&f.local));
    }

    pub(crate) fn allows(&self, url: &str) -> bool {
        Request::parse(url).is_none_or(|r| self.forwards.iter().any(|f| f.matches(&r) && f.live()))
    }

    // A popup may reuse the current preview, never select a new host port.
    pub(crate) fn popup(&self, url: String) -> Option<String> {
        let Some(target) = Request::parse(&url) else { return Some(url) };
        let current = Request::parse(self.committed.as_deref()?)?;
        let f = self.forwards.iter().find(|f| f.matches(&current) && f.live())?;
        (f.matches(&target) || target.url.origin() == f.request.url.origin()).then(|| self.display(url))
    }

    pub(crate) fn display(&self, url: String) -> String {
        let Some(r) = Request::parse(&url) else { return url };
        let Some(f) = self.forwards.iter().find(|f| f.matches(&r)) else { return url };
        r.at(f.request.url.host_str().expect("a loopback host"), f.request.port).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn an_offline_address_can_retry_before_webkit_has_a_document() {
        let mut routes = Routes::default();
        let url = "http://localhost:4321/";
        assert!(routes.begin(url).is_some());
        assert!(!routes.has_document());
        assert_eq!(routes.retry().as_deref(), Some(url));
        let first = routes.navigation;
        assert!(routes.begin("https://example.com").is_none());
        assert_ne!(routes.navigation, first);
        assert!(routes.retry().is_none());
    }

    #[test]
    fn following_a_link_supersedes_an_outstanding_preview() {
        let mut routes = Routes::default();
        routes.commit("https://example.org/x".into());
        routes.begin("http://localhost:4321/a");
        let pending = routes.navigation;
        routes.commit("https://example.org/y".into());
        assert_ne!(routes.navigation, pending);
        assert!(routes.retry().is_none());
    }

    #[test]
    fn replacement_pages_cannot_accept_the_previous_pages_forward() {
        let mut previous = Routes::default();
        let mut next = Routes::default();
        previous.begin("http://localhost:4321/a");
        next.begin("http://localhost:4321/b");
        assert_ne!(previous.navigation, next.navigation);
    }

    #[test]
    fn only_loopback_web_addresses_need_a_forward() {
        for (input, port) in [("http://localhost:4321", 4321), ("https://[::1]/", 443), ("http://127.1", 80), ("http://app.localhost.:65535", 65535)] {
            assert_eq!(Request::parse(input).unwrap().port, port);
        }
        for input in ["https://localhost.example:4321", "https://localhost@elsewhere.test", "file:///tmp/index.html", "about:blank"] {
            assert!(Request::parse(input).is_none());
        }
    }

    #[test]
    fn a_replacement_proxy_cannot_supply_a_forward() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut request = [0; 22];
            c.read_exact(&mut request).unwrap();
            c.write_all(&[1; 66]).unwrap();
        });
        let result = Request::parse("http://localhost:4321/").unwrap().open(port, [1; 32]);
        server.join().unwrap();
        assert_eq!(result.err().unwrap().to_string(), "Unverified host preview");
    }

    #[test]
    fn a_refused_preview_says_why() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let key = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap().public_key().as_ref().try_into().unwrap();
        for (reason, shown) in [("Nothing of yours listens on that port", "Nothing of yours listens on that port"), ("", "The host refused the preview")] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let preview = listener.local_addr().unwrap().port();
            let server = std::thread::spawn(move || {
                let signer = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
                let (mut c, _) = listener.accept().unwrap();
                let mut bytes = [0; 24];
                c.read_exact(&mut bytes[..22]).unwrap();
                c.write_all(&bytes[22..]).unwrap();
                c.write_all(signer.sign(&bytes).as_ref()).unwrap();
                c.write_all(reason.as_bytes()).unwrap();
            });
            let result = Request::parse("http://localhost:8746/").unwrap().open(preview, key);
            server.join().unwrap();
            assert_eq!(result.err().unwrap().to_string(), shown);
        }
    }

    #[test]
    fn a_host_that_hangs_up_is_a_refusal_not_a_short_read() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            c.read_exact(&mut [0; 22]).unwrap();
        });
        let result = Request::parse("http://localhost:8746/").unwrap().open(port, [1; 32]);
        server.join().unwrap();
        assert_eq!(result.err().unwrap().to_string(), "The host refused the preview");
    }

    #[test]
    fn a_page_only_navigates_to_its_live_forward_and_shows_the_original_address() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let preview = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let signer = Ed25519KeyPair::from_seed_unchecked(&[1; 32]).unwrap();
        let key = signer.public_key().as_ref().try_into().unwrap();
        let server = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut bytes = [0; 24];
            c.read_exact(&mut bytes[..22]).unwrap();
            assert_eq!(&bytes[..6], b"ZPF2\x10\xe1");
            bytes[22..].copy_from_slice(&51234u16.to_be_bytes());
            c.write_all(&bytes[22..]).unwrap();
            c.write_all(signer.sign(&bytes).as_ref()).unwrap();
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        let mut routes = Routes::default();
        let original = "http://localhost:4321/page?q=a%20b#item";
        let local = "http://127.0.0.1:51234/page?q=a%20b#item";
        assert!(!routes.allows(local));
        let forward = routes.begin(original).unwrap().open(preview, key).unwrap();
        let closed = forward.closed();
        assert_eq!(routes.install(forward).as_str(), local);
        assert!(!routes.expired());
        assert!(routes.allows(local));
        let rules: Vec<serde_json::Value> = serde_json::from_str(&routes.rules().0).unwrap();
        let trigger = &rules.last().unwrap()["trigger"];
        for pattern in [&trigger["url-filter"], &trigger["if-top-url"][0]] {
            let re = regex::Regex::new(pattern.as_str().unwrap()).unwrap();
            assert!(re.is_match(local));
            assert!(re.is_match("http://user:pass@127.0.0.1:51234/page"));
            assert!(!re.is_match("http://user:pass@127.0.0.1:51235/page"));
            assert!(!re.is_match("http://example.org/@127.0.0.1:51234/page"));
        }
        assert_eq!(routes.retry().as_deref(), Some(original));
        let mut pending = Routes::default();
        pending.begin(original);
        let f = &routes.forwards[0];
        pending.install(Forward { request: Request::parse(original).unwrap(), local: f.local, lease: f.lease.clone() });
        assert!(routes.popup(original.into()).is_none());
        routes.commit(local.to_owned());
        assert_eq!(routes.popup(local.into()).as_deref(), Some(original));
        assert!(routes.popup("http://localhost:8888/".into()).is_none());
        assert!(!routes.replace_for("http://localhost:4321/next"));
        assert!(routes.replace_for("http://127.0.0.1:4321/next"));
        assert!(routes.replace_for("http://localhost:4322/"));
        assert!(routes.link_script().unwrap().contains("!== 4321"));
        routes.moved(local.replace("page", "next"));
        assert!(routes.retry().is_none());
        assert!(!routes.allows(original));
        assert!(routes.allows("https://example.org"));
        assert_eq!(routes.display(local.replace("page", "next")), original.replace("page", "next"));
        tx.send(()).unwrap();
        server.join().unwrap();
        async_io::block_on(closed).unwrap();
        assert!(pending.expired(), "a buffered response could still commit after revocation");
        let (_, revoked) = pending.rules();
        pending.release(&revoked);
        assert!(pending.expired(), "rule installation must not erase a provisional disconnect");
        assert!(routes.expired());
        assert!(!routes.allows(local));
        assert_eq!(routes.retry(), Some(original.replace("page", "next")));
        let retry = routes.retry().unwrap();
        assert!(routes.replace_for(&retry));
        let mut replacement = Routes::default();
        replacement.begin(&retry);
        assert!(!replacement.expired());
        assert_eq!(replacement.retry(), Some(retry));
        routes.commit("https://example.org/".into());
        assert!(routes.link_script().is_none());
        assert!(!routes.expired());
        routes.release(&revoked);
        assert!(routes.replace_for("http://localhost:4322/"));
    }
}
