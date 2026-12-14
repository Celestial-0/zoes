mod pin;
mod route;

use crate::cloud::Machine;
use crate::ids::token_id;
use crate::link::{Carry, Peer, Socket, hello, serve};
use crate::linklog::LinkLog;
use crate::{Event, Outbox};
use base64::Engine as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use route::{Mismatch, Route};
use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use serde_json::{Value, json};
use std::fmt;
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeError;
use tungstenite::http::{HeaderValue, header::AUTHORIZATION};
use tungstenite::{Message, WebSocket};
#[cfg(windows)]
use uds_windows::UnixStream;

const CONNECT: Duration = Duration::from_secs(3);
const STALL: Duration = Duration::from_secs(5);
const ASK: Duration = Duration::from_secs(15);
const MINT_RETRY_MS: i64 = 30_000;
const SIGNED_OUT: u16 = 4401;
const EXPIRED: u16 = 4408;
const REFRESH_AT_PERCENT_OF_LIFE: i64 = 80;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    Connecting,
    Connected {
        address: String,
    },
    /// No address took the connection this round; the link tries again.
    Unreachable(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Via {
    Direct,
    ThisMac,
    /// The SSH host of this id is the same machine, and the user added it: it stays the one entry (decision 16).
    Ssh(String),
}

/// How to reach `machine`, given this Mac's hostId and each SSH host's id with the hostId its pocketd reported.
pub fn via(machine: &Machine, this_mac: &str, ssh: &[(String, String)]) -> Via {
    if machine.host_id == this_mac {
        return Via::ThisMac;
    }
    match ssh.iter().find(|(_, host_id)| *host_id == machine.host_id) {
        Some((id, _)) => Via::Ssh(id.clone()),
        None => Via::Direct,
    }
}

/// An access token for one machine. Its `Debug` never shows it.
#[derive(Clone)]
pub struct Token {
    value: String,
    minted_at_ms: i64,
    expires_at: i64,
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Token(expires_at: {})", self.expires_at)
    }
}

impl Token {
    pub fn new(value: String, minted_at_ms: i64, expires_at: i64) -> Self {
        Token { value, minted_at_ms, expires_at }
    }

    fn due(&self, now_ms: i64) -> bool {
        now_ms >= self.minted_at_ms + (self.expires_at - self.minted_at_ms) * REFRESH_AT_PERCENT_OF_LIFE / 100
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// This Mac's pocketd, which holds the account: it mints the tokens and lists the machines, so the desktop never
/// sees a refresh token.
pub trait Pocketd: Send + Sync + 'static {
    fn mint(&self, host_id: &str) -> Result<Token, String>;
    fn machine(&self, host_id: &str) -> Result<Option<Machine>, String>;
}

/// This Mac's pocketd on its socket, asked over a connection of its own for each request.
pub struct LocalPocketd {
    pub sock: PathBuf,
    pub owner_token: Option<String>,
}

impl LocalPocketd {
    fn ask(&self, msg: Value) -> Result<Value, String> {
        let stream = UnixStream::connect(&self.sock).map_err(|e| e.to_string())?;
        stream.set_read_timeout(Some(ASK)).map_err(|e| e.to_string())?;
        stream.set_write_timeout(Some(ASK)).map_err(|e| e.to_string())?;
        let (mut ws, _) = tungstenite::client("ws://localhost/", stream).map_err(|e| e.to_string())?;
        let id = msg["id"].clone();
        for m in [hello(self.owner_token.as_deref(), Peer::ThisMac), msg] {
            ws.send(Message::text(m.to_string())).map_err(|e| e.to_string())?;
        }
        let until = Instant::now() + ASK;
        while Instant::now() < until {
            let Message::Text(raw) = ws.read().map_err(|e| e.to_string())? else { continue };
            let reply: Value = serde_json::from_str(&raw).unwrap_or_default();
            if reply["type"] == "error" && (reply["id"] == id || reply["id"] == "h") {
                return Err(reply["message"].as_str().unwrap_or("refused").to_string());
            }
            if reply["id"] == id {
                return Ok(reply);
            }
        }
        Err("this Mac's pocketd didn't answer".into())
    }
}

impl Pocketd for LocalPocketd {
    fn mint(&self, host_id: &str) -> Result<Token, String> {
        let minted_at_ms = now_ms();
        let reply = self.ask(json!({"type": "cloud.token", "id": token_id(), "hostId": host_id}))?;
        match (reply["token"].as_str(), reply["expiresAt"].as_i64()) {
            (Some(value), Some(expires_at)) if !value.is_empty() => Ok(Token::new(value.into(), minted_at_ms, expires_at)),
            _ => Err("this Mac's pocketd minted no token".into()),
        }
    }

    fn machine(&self, host_id: &str) -> Result<Option<Machine>, String> {
        let mut reply = self.ask(json!({"type": "cloud.machines", "id": token_id()}))?;
        let list: Vec<Machine> = serde_json::from_value(reply["machines"].take()).map_err(|e| e.to_string())?;
        Ok(list.into_iter().find(|m| m.host_id == host_id))
    }
}

type Tls = StreamOwned<ClientConnection, TcpStream>;

impl Socket for Tls {
    fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        self.sock.set_read_timeout(timeout)
    }
}

#[derive(Debug, PartialEq)]
enum Dial {
    KeyMismatch,
    Refused,
    Locked,
    Unreachable(String),
}

fn unreachable(e: impl fmt::Display) -> Dial {
    Dial::Unreachable(e.to_string())
}

fn dial(address: SocketAddr, spki: &[u8], token: &str) -> Result<WebSocket<Tls>, Dial> {
    let (config, pinned) = pin::config(spki).map_err(unreachable)?;
    let mut tcp = TcpStream::connect_timeout(&address, CONNECT).map_err(unreachable)?;
    tcp.set_read_timeout(Some(STALL)).map_err(unreachable)?;
    tcp.set_write_timeout(Some(STALL)).map_err(unreachable)?;
    let mut tls = ClientConnection::new(config, ServerName::IpAddress(address.ip().into())).map_err(unreachable)?;
    while tls.is_handshaking() {
        if let Err(e) = tls.complete_io(&mut tcp) {
            return Err(if pinned.mismatched() { Dial::KeyMismatch } else { unreachable(e) });
        }
    }
    let mut request = format!("wss://{address}/").into_client_request().map_err(unreachable)?;
    request.headers_mut().insert(AUTHORIZATION, HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| unreachable("a token that isn't text"))?);
    match tungstenite::client(request, StreamOwned::new(tls, tcp)) {
        Ok((ws, _)) => Ok(ws),
        Err(HandshakeError::Failure(tungstenite::Error::Http(r))) if r.status() == 401 => Err(Dial::Refused),
        Err(HandshakeError::Failure(tungstenite::Error::Http(r))) if r.status() == 429 => Err(Dial::Locked),
        Err(e) => Err(unreachable(e)),
    }
}

fn spki(machine: &Machine) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(&machine.public_key).unwrap_or_default()
}

/// Links to `machine` for as long as the receiver is held: its agents, as `connect` gives this Mac's, and how the
/// link is doing as `Event::Reach`.
pub fn connect(machine: Machine, pocketd: impl Pocketd, log: Option<LinkLog>) -> (Outbox, UnboundedReceiver<Event>) {
    let (tx, rx) = unbounded();
    let (out, queue) = channel();
    std::thread::spawn(move || {
        let carry = Carry::new(machine.name.clone(), log);
        Link { route: Route::new(machine.addresses.clone()), spki: spki(&machine), machine, pocketd: Arc::new(pocketd), token: None }.run(&tx, &queue, carry);
    });
    (Outbox(out), rx)
}

struct Link<P> {
    machine: Machine,
    pocketd: Arc<P>,
    spki: Vec<u8>,
    route: Route,
    token: Option<Token>,
}

impl<P: Pocketd> Link<P> {
    fn run(mut self, tx: &UnboundedSender<Event>, queue: &Receiver<Value>, mut carry: Carry) {
        let hello = hello(None, Peer::Cloud);
        loop {
            if tx.unbounded_send(Event::Reach(Reach::Connecting)).is_err() {
                return;
            }
            let lasted = match self.round() {
                Ok((address, ws)) => {
                    if tx.unbounded_send(Event::Reach(Reach::Connected { address })).is_err() {
                        return;
                    }
                    let up = Instant::now();
                    carry.closed = None;
                    let mut refresh = Refresh::default();
                    serve(ws, &hello, tx, queue, &mut carry, &mut |ws| if tx.is_closed() { None } else { self.refresh(ws, &mut refresh) });
                    carry.dropped(tx);
                    if tx.unbounded_send(Event::Reach(Reach::Connecting)).is_err() {
                        return;
                    }
                    if matches!(carry.closed, Some(SIGNED_OUT | EXPIRED)) {
                        self.token = None;
                    }
                    Some(up.elapsed())
                }
                Err(why) => {
                    if tx.unbounded_send(Event::Reach(Reach::Unreachable(why))).is_err() {
                        return;
                    }
                    None
                }
            };
            if tx.is_closed() {
                return;
            }
            carry.wait_out(queue, tx, self.route.wait(lasted));
        }
    }

    fn round(&mut self) -> Result<(String, WebSocket<Tls>), String> {
        let host = self.machine.host_id.clone();
        let token = match self.token.take().filter(|t| !t.due(now_ms())) {
            Some(t) => t,
            None => self.pocketd.mint(&host)?,
        };
        let token = self.token.insert(token).value.clone();
        'again: loop {
            let mut why = "It reports no address to reach it on".to_string();
            for address in self.route.order() {
                match dial(address, &self.spki, &token) {
                    Ok(ws) => return Ok((address.to_string(), ws)),
                    Err(Dial::KeyMismatch) => match self.route.mismatch(address) {
                        Mismatch::Refetch => {
                            if let Ok(Some(m)) = self.pocketd.machine(&host) {
                                self.spki = spki(&m);
                                self.route.refetched(m.addresses);
                            }
                            continue 'again;
                        }
                        Mismatch::Skip => why = format!("{address} answered with another machine's key"),
                    },
                    Err(Dial::Refused) => {
                        self.token = None;
                        return Err("It refused this Mac's token".into());
                    }
                    Err(Dial::Locked) => return Err("It is refusing connections after failed attempts".into()),
                    Err(Dial::Unreachable(e)) => why = format!("Can't reach {address}: {e}"),
                }
            }
            if self.route.may_look_up(Instant::now())
                && let Ok(Some(m)) = self.pocketd.machine(&host)
            {
                self.spki = spki(&m);
                if self.route.refetched(m.addresses) {
                    continue 'again;
                }
            }
            return Err(why);
        }
    }

    fn refresh<S: Socket>(&mut self, ws: &mut WebSocket<S>, refresh: &mut Refresh) -> Option<()> {
        let now = now_ms();
        if let Some(minting) = &refresh.minting {
            match minting.try_recv() {
                Err(TryRecvError::Empty) => return Some(()),
                Ok(Ok(fresh)) => {
                    refresh.minting = None;
                    ws.send(Message::text(json!({"type": "cloud.token", "id": token_id(), "token": fresh.value}).to_string())).ok()?;
                    self.token = Some(fresh);
                }
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
                    refresh.minting = None;
                    refresh.retry_at = now + MINT_RETRY_MS;
                }
            }
            return Some(());
        }
        if now < refresh.retry_at || !self.token.as_ref().is_some_and(|t| t.due(now)) {
            return Some(());
        }
        let (done, minting) = channel();
        let (pocketd, host) = (self.pocketd.clone(), self.machine.host_id.clone());
        std::thread::spawn(move || {
            let _ = done.send(pocketd.mint(&host));
        });
        refresh.minting = Some(minting);
        Some(())
    }
}

#[derive(Default)]
struct Refresh {
    retry_at: i64,
    minting: Option<Receiver<Result<Token, String>>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{CertificateParams, KeyPair, PublicKeyData};
    use rustls::pki_types::PrivateKeyDer;
    use rustls::{ServerConfig, ServerConnection};
    use std::net::TcpListener;
    use std::sync::Mutex;

    type Served = WebSocket<StreamOwned<ServerConnection, TcpStream>>;

    fn b64(der: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(der)
    }

    #[expect(clippy::result_large_err, reason = "tungstenite fixes the upgrade callback's error type")]
    fn machine_port(key: &KeyPair, then: impl Fn(&mut Served) + Send + 'static) -> (SocketAddr, Receiver<Option<String>>) {
        let cert = CertificateParams::new(Vec::<String>::new()).unwrap().self_signed(key).unwrap();
        let config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.der().clone()], PrivateKeyDer::Pkcs8(key.serialize_der().into()))
            .unwrap();
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (seen_tx, seen) = channel();
        std::thread::spawn(move || {
            for tcp in listener.incoming() {
                let tcp = tcp.unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let tls = StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), tcp);
                let mut auth = None;
                let upgraded = tungstenite::accept_hdr(tls, |req: &tungstenite::handshake::server::Request, resp| {
                    auth = req.headers().get(AUTHORIZATION).map(|v| v.to_str().unwrap().to_string());
                    Ok(resp)
                });
                match upgraded {
                    Ok(mut ws) => {
                        let _ = seen_tx.send(Some(auth.unwrap_or_default()));
                        then(&mut ws);
                    }
                    Err(_) => {
                        let _ = seen_tx.send(None);
                    }
                }
            }
        });
        (address, seen)
    }

    fn welcome(ws: &mut Served) {
        let hello: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(hello["type"], "hello");
        ws.send(Message::text(json!({"type": "hello.ok", "caps": ["cloud.v1"]}).to_string())).unwrap();
    }

    fn closed_port() -> SocketAddr {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
    }

    #[derive(Clone, Default)]
    struct FakePocketd {
        mints: Arc<Mutex<u32>>,
        fetches: Arc<Mutex<u32>>,
        fetched: Option<Machine>,
        lifetime_ms: i64,
        mint_delay: Duration,
    }

    impl Pocketd for FakePocketd {
        fn mint(&self, _: &str) -> Result<Token, String> {
            let mut n = self.mints.lock().unwrap();
            *n += 1;
            if *n > 1 {
                std::thread::sleep(self.mint_delay);
            }
            let now = now_ms();
            Ok(Token::new(format!("t{n}"), now, now + self.lifetime_ms))
        }

        fn machine(&self, _: &str) -> Result<Option<Machine>, String> {
            *self.fetches.lock().unwrap() += 1;
            Ok(self.fetched.clone())
        }
    }

    fn machine(key: &str, addresses: &[SocketAddr]) -> Machine {
        Machine {
            host_id: "b".into(),
            name: "Studio".into(),
            public_key: key.into(),
            addresses: addresses.iter().map(ToString::to_string).collect(),
            updated_at: 0,
            os: None,
            last_seen_at: None,
            route: None,
        }
    }

    fn reaches(events: &mut UnboundedReceiver<Event>, n: usize) -> Vec<Reach> {
        reaches_within(events, n, Duration::from_secs(10))
    }

    fn reaches_within(events: &mut UnboundedReceiver<Event>, n: usize, within: Duration) -> Vec<Reach> {
        let mut out = Vec::new();
        let until = Instant::now() + within;
        while out.len() < n && Instant::now() < until {
            match events.try_recv() {
                Ok(Event::Reach(r)) => out.push(r),
                Ok(_) => {}
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        out
    }

    #[test]
    fn cloud_start_and_setup_use_the_authenticated_direct_link() {
        let key = KeyPair::generate().unwrap();
        let (sent, received) = channel();
        let (address, seen) = machine_port(&key, move |ws| {
            welcome(ws);
            while let Ok(Message::Text(raw)) = ws.read() {
                let frame: Value = serde_json::from_str(&raw).unwrap();
                if matches!(frame["type"].as_str(), Some("agent.create" | "project.setup")) {
                    sent.send(frame).unwrap();
                }
            }
        });
        let pocketd = FakePocketd { lifetime_ms: 60_000, ..Default::default() };
        let (out, mut events) = connect(machine(&b64(&key.subject_public_key_info()), &[address]), pocketd, None);
        assert_eq!(reaches(&mut events, 2)[1], Reach::Connected { address: address.to_string() });
        assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("Bearer t1"));
        out.create_as("start-cloud", json!({"project":"/home/dev/app","provider":"claude","checkout":{"new":{"name":"session","base":"main"}}}));
        out.project_setup("setup-cloud", "git@github.com:me/app.git", "~/code/app", "main", None, None);
        let start = received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(start["type"], "agent.create");
        assert_eq!(start["requestId"], "start-cloud");
        assert_eq!(start["spec"]["project"], "/home/dev/app");
        let setup = received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            setup,
            json!({"type":"project.setup","id":"setup-cloud","requestId":"setup-cloud","origin":"git@github.com:me/app.git","path":"~/code/app","branch":"main"})
        );
    }

    #[test]
    fn tls_takes_the_machines_key_and_refuses_another_before_sending_the_token() {
        let (key, other) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        let (address, seen) = machine_port(&key, |_| {});
        assert!(dial(address, &key.subject_public_key_info(), "t1").is_ok());
        assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("Bearer t1"));
        assert_eq!(dial(address, &other.subject_public_key_info(), "t1").err(), Some(Dial::KeyMismatch));
        assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap(), None, "no upgrade, and so no token, reached it");
    }

    #[test]
    fn a_link_takes_the_first_address_that_answers_and_sends_a_fresh_token_before_this_one_expires() {
        let key = KeyPair::generate().unwrap();
        let (refreshed_tx, refreshed) = channel();
        let (address, seen) = machine_port(&key, move |ws| {
            welcome(ws);
            loop {
                let Ok(Message::Text(raw)) = ws.read() else { return };
                let m: Value = serde_json::from_str(&raw).unwrap();
                if m["type"] == "cloud.token" {
                    let _ = refreshed_tx.send(m["token"].as_str().unwrap().to_string());
                }
            }
        });
        let pocketd = FakePocketd { lifetime_ms: 1000, ..Default::default() };
        let (_out, mut events) = connect(machine(&b64(&key.subject_public_key_info()), &[closed_port(), address]), pocketd.clone(), None);
        assert_eq!(reaches(&mut events, 2), [Reach::Connecting, Reach::Connected { address: address.to_string() }]);
        assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("Bearer t1"));
        assert_eq!(refreshed.recv_timeout(Duration::from_secs(2)).unwrap(), "t2", "sent at 800ms of its 1s");
    }

    #[test]
    fn a_wrong_key_fetches_the_machine_once_and_connects_with_its_new_key() {
        let (key, stale) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        let (address, _seen) = machine_port(&key, |ws| {
            welcome(ws);
            while ws.read().is_ok() {}
        });
        let pocketd = FakePocketd { lifetime_ms: 60_000, fetched: Some(machine(&b64(&key.subject_public_key_info()), &[address])), ..Default::default() };
        let (_out, mut events) = connect(machine(&b64(&stale.subject_public_key_info()), &[address]), pocketd.clone(), None);
        assert_eq!(reaches(&mut events, 2), [Reach::Connecting, Reach::Connected { address: address.to_string() }]);
        assert_eq!(*pocketd.fetches.lock().unwrap(), 1);
    }

    #[test]
    fn an_address_still_holding_another_key_after_the_fetch_is_skipped() {
        let (key, stale) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        let (address, seen) = machine_port(&key, |_| {});
        let stale = machine(&b64(&stale.subject_public_key_info()), &[address]);
        let pocketd = FakePocketd { lifetime_ms: 60_000, fetched: Some(stale.clone()), ..Default::default() };
        let (_out, mut events) = connect(stale, pocketd.clone(), None);
        let got = reaches(&mut events, 2);
        assert!(matches!(&got[1], Reach::Unreachable(why) if why.contains("another machine's key")), "{got:?}");
        assert_eq!(*pocketd.fetches.lock().unwrap(), 1);
        for _ in ["before the fetch", "after it"] {
            assert_eq!(seen.recv_timeout(Duration::from_secs(1)).unwrap(), None);
        }
        assert!(seen.recv_timeout(Duration::from_millis(500)).is_err(), "nor again in that round");
    }

    #[test]
    fn an_address_skipped_while_the_fetch_failed_is_dialed_again_after_the_backoff() {
        let (key, stale) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        let (address, seen) = machine_port(&key, |_| {});
        let pocketd = FakePocketd { lifetime_ms: 60_000, fetched: None, ..Default::default() };
        let (_out, mut events) = connect(machine(&b64(&stale.subject_public_key_info()), &[address]), pocketd.clone(), None);
        for _ in ["before the failed fetch", "after it", "the next round"] {
            assert_eq!(seen.recv_timeout(Duration::from_secs(3)).unwrap(), None, "pinned, so never upgraded");
        }
        assert!(matches!(reaches(&mut events, 4).last(), Some(Reach::Unreachable(_))));
        assert_eq!(*pocketd.fetches.lock().unwrap(), 2, "the next round may fetch the machine again");
    }

    #[test]
    fn an_address_skipped_for_a_wrong_key_beside_an_unreachable_one_is_dialed_and_fetched_again_next_round() {
        let (key, stale) = (KeyPair::generate().unwrap(), KeyPair::generate().unwrap());
        let (address, seen) = machine_port(&key, |_| {});
        let stale = machine(&b64(&stale.subject_public_key_info()), &[address, closed_port()]);
        let pocketd = FakePocketd { lifetime_ms: 60_000, fetched: Some(stale.clone()), ..Default::default() };
        let (_out, _events) = connect(stale, pocketd.clone(), None);
        for _ in ["before the fetch", "after it", "the next round"] {
            assert_eq!(seen.recv_timeout(Duration::from_secs(3)).unwrap(), None, "pinned, so never upgraded");
        }
        assert_eq!(*pocketd.fetches.lock().unwrap(), 2, "the next round may fetch the machine again");
    }

    #[test]
    fn a_machine_that_moved_is_looked_up_after_its_addresses_failed_and_reached_where_it_is_now() {
        let key = KeyPair::generate().unwrap();
        let (address, _seen) = machine_port(&key, |ws| {
            welcome(ws);
            while ws.read().is_ok() {}
        });
        let spki = b64(&key.subject_public_key_info());
        let pocketd = FakePocketd { lifetime_ms: 60_000, fetched: Some(machine(&spki, &[address])), ..Default::default() };
        let (_out, mut events) = connect(machine(&spki, &[closed_port()]), pocketd.clone(), None);
        assert_eq!(reaches(&mut events, 2), [Reach::Connecting, Reach::Connected { address: address.to_string() }]);
        assert_eq!(*pocketd.fetches.lock().unwrap(), 1);
    }

    #[test]
    fn a_slow_mint_for_a_refresh_leaves_the_link_answering_pings() {
        let key = KeyPair::generate().unwrap();
        let (gap_tx, gap) = channel();
        let (address, _seen) = machine_port(&key, move |ws| {
            welcome(ws);
            ws.get_ref().sock.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
            let (mut pong, mut longest, mut refreshed) = (Instant::now(), Duration::ZERO, false);
            let until = Instant::now() + Duration::from_secs(4);
            while Instant::now() < until {
                if ws.send(Message::Ping(Vec::new().into())).is_err() {
                    break;
                }
                match ws.read() {
                    Ok(Message::Pong(_)) => {
                        longest = longest.max(pong.elapsed());
                        pong = Instant::now();
                    }
                    Ok(Message::Text(raw)) => refreshed |= raw.contains("cloud.token"),
                    Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(_) => break,
                    Ok(_) => {}
                }
            }
            let _ = gap_tx.send((longest.max(pong.elapsed()), refreshed));
        });
        let pocketd = FakePocketd { lifetime_ms: 1000, mint_delay: Duration::from_secs(2), ..Default::default() };
        let (_out, mut events) = connect(machine(&b64(&key.subject_public_key_info()), &[address]), pocketd, None);
        assert_eq!(reaches(&mut events, 2)[1], Reach::Connected { address: address.to_string() });
        let (longest, refreshed) = gap.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(longest < Duration::from_millis(500), "went {longest:?} without a pong while the mint ran");
        assert!(refreshed, "the fresh token was sent once minted");
    }

    #[test]
    fn a_link_whose_receiver_is_gone_closes_its_socket_on_an_idle_machine() {
        let key = KeyPair::generate().unwrap();
        let (closed_tx, closed) = channel();
        let (address, _seen) = machine_port(&key, move |ws| {
            welcome(ws);
            ws.get_ref().sock.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            while Instant::now() < until {
                if ws.send(Message::Ping(Vec::new().into())).is_err() {
                    break;
                }
                match ws.read() {
                    Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(_) => break,
                    Ok(_) => {}
                }
            }
            let _ = closed_tx.send(Instant::now() < until);
        });
        let pocketd = FakePocketd { lifetime_ms: 60_000, ..Default::default() };
        let (out, mut events) = connect(machine(&b64(&key.subject_public_key_info()), &[address]), pocketd.clone(), None);
        assert_eq!(reaches(&mut events, 2)[1], Reach::Connected { address: address.to_string() });
        drop((out, events));
        assert!(closed.recv_timeout(Duration::from_secs(12)).unwrap(), "closed while the machine kept pinging");
        assert_eq!(*pocketd.mints.lock().unwrap(), 1);
    }

    #[test]
    fn a_dropped_connection_stops_showing_connected_before_the_backoff() {
        let key = KeyPair::generate().unwrap();
        let (address, _seen) = machine_port(&key, |ws| {
            welcome(ws);
            let _ = ws.close(None);
            while ws.read().is_ok() {}
        });
        let pocketd = FakePocketd { lifetime_ms: 60_000, ..Default::default() };
        let (_out, mut events) = connect(machine(&b64(&key.subject_public_key_info()), &[address]), pocketd, None);
        assert_eq!(reaches(&mut events, 2)[1], Reach::Connected { address: address.to_string() });
        assert_eq!(reaches_within(&mut events, 1, Duration::from_millis(700)), [Reach::Connecting], "before the 1s wait ends");
    }

    #[test]
    fn a_close_for_signing_out_or_expiry_mints_a_fresh_token_for_the_next_connection() {
        let key = KeyPair::generate().unwrap();
        let (address, seen) = machine_port(&key, |ws| {
            welcome(ws);
            let _ = ws.close(Some(tungstenite::protocol::CloseFrame { code: 4408.into(), reason: "token expired".into() }));
            while ws.read().is_ok() {}
        });
        let pocketd = FakePocketd { lifetime_ms: 60_000, ..Default::default() };
        let (_out, _events) = connect(machine(&b64(&key.subject_public_key_info()), &[address]), pocketd.clone(), None);
        assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("Bearer t1"));
        assert_eq!(seen.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), Some("Bearer t2"));
    }

    #[test]
    #[ignore = "needs two scratch pocketds signed in to one account"]
    fn a_real_machine_takes_this_macs_token_over_tls_pinned_to_its_key() {
        let env = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} unset"));
        let local = LocalPocketd { sock: env("ZOES_PROVE_SOCK").into(), owner_token: None };
        let host = env("ZOES_PROVE_HOST");
        let m = local.machine(&host).unwrap().expect("the other machine is listed");
        let first: SocketAddr = m.addresses.iter().find_map(|a| a.parse().ok()).expect("an ip:port");

        let token = local.mint(&host).unwrap();
        let other = base64::engine::general_purpose::STANDARD.decode(env("ZOES_PROVE_OTHER_KEY")).unwrap();
        assert_eq!(dial(first, &other, &token.value).err(), Some(Dial::KeyMismatch), "another machine's key is refused");
        let mut ws = dial(first, &spki(&m), &token.value).unwrap();
        ws.send(Message::text(hello(None, Peer::Cloud).to_string())).unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        let fresh = local.mint(&host).unwrap();
        ws.send(Message::text(json!({"type": "cloud.token", "id": "r1", "token": fresh.value}).to_string())).unwrap();
        let reply = loop {
            let raw = ws.read().unwrap();
            let v: Value = serde_json::from_str(raw.to_text().unwrap_or("{}")).unwrap_or_default();
            if v["id"] == "r1" {
                break v;
            }
        };
        assert_eq!((reply["type"].as_str(), reply["expiresAt"].as_i64()), (Some("cloud.token"), Some(fresh.expires_at)), "the fresh token is taken");
        assert!(reply.get("token").is_none(), "a refresh answers with no token");
        eprintln!("ok   a fresh token on the live connection is taken");

        let (out, mut events) = connect(m, LocalPocketd { sock: env("ZOES_PROVE_SOCK").into(), owner_token: None }, None);
        let (mut reached, mut owner, mut listed) = (None, false, false);
        let until = Instant::now() + Duration::from_secs(20);
        while !(reached.is_some() && owner && listed) && Instant::now() < until {
            match events.try_recv() {
                Ok(Event::Reach(Reach::Connected { address })) => reached = Some(address),
                Ok(Event::Connected { scopes, .. }) => {
                    owner = scopes.iter().any(|s| s == "owner");
                    out.cloud(crate::cloud::Verb::Machines);
                }
                Ok(Event::Cloud(crate::cloud::Reply::Machines { list: Ok(list), .. })) => listed = list.machines.iter().any(|x| x.host_id == host),
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        eprintln!("ok   the link reached {} over TLS", reached.as_deref().unwrap_or("nothing"));
        assert!(reached.is_some() && owner && listed, "reached {reached:?}, owner {owner}, an owner verb answered {listed}");
        eprintln!("ok   it is the owner there, and an owner verb (cloud.machines) answers");
    }

    #[test]
    fn a_token_is_due_for_refresh_at_four_fifths_of_its_life() {
        let t = Token::new("t".into(), 1_000, 11_000);
        assert!(!t.due(8_999));
        assert!(t.due(9_000));
        assert_eq!(format!("{t:?}"), "Token(expires_at: 11000)", "its Debug never shows the token");
    }

    #[test]
    fn this_mac_and_a_machine_added_over_ssh_are_not_dialed() {
        let m = |id: &str| Machine {
            host_id: id.into(),
            name: String::new(),
            public_key: String::new(),
            addresses: Vec::new(),
            updated_at: 0,
            os: None,
            last_seen_at: None,
            route: None,
        };
        let ssh = [("devbox".to_string(), "h2".to_string()), ("new".to_string(), String::new())];
        assert_eq!(via(&m("h1"), "h1", &ssh), Via::ThisMac);
        assert_eq!(via(&m("h2"), "h1", &ssh), Via::Ssh("devbox".into()));
        assert_eq!(via(&m("h3"), "h1", &ssh), Via::Direct, "an SSH host whose hostId isn't known yet hides nothing");
    }
}
