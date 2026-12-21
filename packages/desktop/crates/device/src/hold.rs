//! Which agent has a device, followed from pocketd on a background thread, and the user taking it over.

use crate::api;
use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A chat whose agent uses a device.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Agent {
    pub id: String,
    pub title: String,
}

impl Agent {
    pub fn chat(&self) -> &str {
        if self.title.is_empty() { "New chat" } else { &self.title }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Hold {
    pub agent: Option<Agent>,
    /// The user has it to themselves until they give it back.
    pub taken: bool,
    /// What the agent last did, as in "Tapping Save".
    pub doing: String,
}

const RETRY_AFTER: Duration = Duration::from_secs(3);
/// pocketd says something at least each minute.
const SILENCE: Duration = Duration::from_secs(150);

#[derive(Default)]
struct Line {
    tcp: Option<TcpStream>,
    closed: bool,
}

/// Follows one device's `Hold` until dropped.
pub struct HoldFeed(Arc<Mutex<Line>>);

impl HoldFeed {
    /// `tell` runs on a background thread with each change, the first one being how things stand.
    pub fn open(page: String, device: String, tell: impl Fn(Hold) + Send + 'static) -> HoldFeed {
        let line = Arc::new(Mutex::new(Line::default()));
        let ours = line.clone();
        let _ = std::thread::Builder::new().name("device-hold".into()).spawn(move || {
            while let Some(tcp) = connect(&page, &ours) {
                if let Some(tcp) = tcp {
                    let _ = follow(tcp, &page, &device, &tell);
                }
                std::thread::sleep(RETRY_AFTER);
            }
        });
        HoldFeed(line)
    }
}

impl Drop for HoldFeed {
    fn drop(&mut self) {
        if let Ok(mut line) = self.0.lock() {
            line.closed = true;
            if let Some(tcp) = line.tcp.take() {
                let _ = tcp.shutdown(Shutdown::Both);
            }
        }
    }
}

/// A connection the feed's drop can cut, or `Some(None)` when there is none to be had now. None once the feed is dropped.
fn connect(page: &str, line: &Mutex<Line>) -> Option<Option<TcpStream>> {
    let tcp = api::split(page).and_then(|(host, _)| TcpStream::connect(host).ok());
    let mut line = line.lock().ok()?;
    if line.closed {
        return None;
    }
    line.tcp = tcp.as_ref().and_then(|t| t.try_clone().ok());
    Some(tcp)
}

fn follow(mut tcp: TcpStream, page: &str, device: &str, tell: &impl Fn(Hold)) -> Option<()> {
    let (host, path) = api::split(page)?;
    tcp.set_read_timeout(Some(SILENCE)).ok()?;
    tcp.write_all(format!("GET {path}api/devices/{device}/use HTTP/1.0\r\nHost: {host}\r\n\r\n").as_bytes()).ok()?;
    for text in BufReader::new(tcp).lines() {
        if let Some(hold) = event(&text.ok()?) {
            tell(hold);
        }
    }
    Some(())
}

fn event(line: &str) -> Option<Hold> {
    serde_json::from_str(line.strip_prefix("data: ")?).ok()
}

/// Takes the device over from its agent, once what it is doing has stopped, or gives it back.
pub fn take(page: &str, device: &str, taken: bool) -> Result<(), String> {
    let body = serde_json::json!({ "taken": taken }).to_string();
    api::call(page, "POST", &format!("api/devices/{device}/use"), body.as_bytes()).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::mpsc;

    #[test]
    fn each_change_is_told_and_dropping_the_feed_ends_its_connection() {
        let pocketd = TcpListener::bind("127.0.0.1:0").unwrap();
        let page = format!("http://{}/sim/t/", pocketd.local_addr().unwrap());
        let (tell, told) = mpsc::channel();
        let feed = HoldFeed::open(page, "mac~U1".into(), move |h| drop(tell.send(h)));
        let (mut tcp, _) = pocketd.accept().unwrap();
        let mut asked = [0; 256];
        let n = tcp.read(&mut asked).unwrap();
        assert!(asked[..n].starts_with(b"GET /sim/t/api/devices/mac~U1/use "));
        tcp.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"agent\":null,\"taken\":false}\n\n:\n\n").unwrap();
        assert_eq!(told.recv().unwrap(), Hold::default());
        tcp.write_all(b"data: {\"agent\":{\"id\":\"a\",\"title\":\"Fix login\"},\"taken\":true,\"doing\":\"Swiping\"}\n\n").unwrap();
        let hold = told.recv().unwrap();
        assert_eq!((hold.agent.unwrap().chat(), hold.taken, hold.doing.as_str()), ("Fix login", true, "Swiping"));
        drop(feed);
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        assert_eq!(tcp.read(&mut asked).unwrap(), 0);
    }

    #[test]
    fn a_chat_with_no_title_yet_is_a_new_one() {
        assert_eq!(Agent::default().chat(), "New chat");
    }
}
