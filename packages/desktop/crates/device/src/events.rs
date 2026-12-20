//! One of pocketd's server-sent event streams about a device, read on a background thread until dropped.

use crate::api;
use serde::de::DeserializeOwned;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const RETRY_AFTER: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Line {
    tcp: Option<TcpStream>,
    closed: bool,
}

pub struct Events(Arc<Mutex<Line>>);

impl Events {
    /// Reads `route` under `page`, and again when it ends. `tell` runs on the background thread with each event, and with
    /// None where the stream starts over.
    pub fn open<T: DeserializeOwned>(page: String, route: String, tell: impl Fn(Option<T>) + Send + 'static) -> Events {
        let line = Arc::new(Mutex::new(Line::default()));
        let ours = line.clone();
        let _ = std::thread::Builder::new().name("device-events".into()).spawn(move || {
            while let Some(tcp) = connect(&page, &ours) {
                if let Some(tcp) = tcp {
                    tell(None);
                    let _ = follow(tcp, &page, &route, &tell);
                }
                std::thread::sleep(RETRY_AFTER);
            }
        });
        Events(line)
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        if let Ok(mut line) = self.0.lock() {
            line.closed = true;
            if let Some(tcp) = line.tcp.take() {
                let _ = tcp.shutdown(Shutdown::Both);
            }
        }
    }
}

/// A connection the drop can cut, or `Some(None)` when there is none to be had now. None once dropped.
fn connect(page: &str, line: &Mutex<Line>) -> Option<Option<TcpStream>> {
    let tcp = api::split(page).and_then(|(host, _)| TcpStream::connect(host).ok());
    let mut line = line.lock().ok()?;
    if line.closed {
        return None;
    }
    line.tcp = tcp.as_ref().and_then(|t| t.try_clone().ok());
    Some(tcp)
}

fn follow<T: DeserializeOwned>(mut tcp: TcpStream, page: &str, route: &str, tell: &impl Fn(Option<T>)) -> Option<()> {
    let (host, path) = api::split(page)?;
    tcp.write_all(format!("GET {path}{route} HTTP/1.0\r\nHost: {host}\r\n\r\n").as_bytes()).ok()?;
    for text in BufReader::new(tcp).lines() {
        if let Some(event) = event(&text.ok()?) {
            tell(Some(event));
        }
    }
    Some(())
}

fn event<T: DeserializeOwned>(line: &str) -> Option<T> {
    serde_json::from_str(line.strip_prefix("data: ")?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::mpsc;

    #[test]
    fn each_event_is_told_and_dropping_the_stream_ends_its_connection() {
        let pocketd = TcpListener::bind("127.0.0.1:0").unwrap();
        let page = format!("http://{}/sim/t/", pocketd.local_addr().unwrap());
        let (tell, told) = mpsc::channel();
        let events = Events::open::<u32>(page, "api/devices/mac~U1/logs?app=a".into(), move |n| tell.send(n).unwrap_or(()));
        let (mut tcp, _) = pocketd.accept().unwrap();
        let mut asked = [0; 256];
        let n = tcp.read(&mut asked).unwrap();
        assert!(asked[..n].starts_with(b"GET /sim/t/api/devices/mac~U1/logs?app=a "));
        assert_eq!(told.recv().unwrap(), None);
        tcp.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: 1\n\n:\n\n").unwrap();
        assert_eq!(told.recv().unwrap(), Some(1));
        tcp.write_all(b"data: 2\n\n").unwrap();
        assert_eq!(told.recv().unwrap(), Some(2));
        drop(events);
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        assert_eq!(tcp.read(&mut asked).unwrap(), 0);
    }
}
