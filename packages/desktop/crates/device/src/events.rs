//! One of pocketd's server-sent event streams about a device, read on a background thread until dropped.

use crate::api;
use serde::de::DeserializeOwned;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const RETRY_AFTER: Duration = Duration::from_secs(3);

/// How long a stream pocketd keeps alive may say nothing before it is taken for dead: pocketd says something on it at
/// least each minute.
pub const KEPT_ALIVE: Duration = Duration::from_secs(150);

#[derive(Default)]
struct Line {
    tcp: Option<TcpStream>,
    closed: bool,
}

pub struct Events(Arc<Mutex<Line>>);

impl Events {
    /// Reads `route` under `page`, and again when it ends or has said nothing for `silence`: a connection can die
    /// without closing. None is for a stream that is quiet for as long as there is nothing to say, as an app's log.
    /// `tell` runs on the background thread with each event, and with None where the stream starts over.
    pub fn open<T: DeserializeOwned>(page: String, route: String, silence: Option<Duration>, tell: impl Fn(Option<T>) + Send + 'static) -> Events {
        let line = Arc::new(Mutex::new(Line::default()));
        let ours = line.clone();
        let _ = std::thread::Builder::new().name("device-events".into()).spawn(move || {
            while let Some(tcp) = connect(&page, &ours) {
                if let Some(tcp) = tcp {
                    tell(None);
                    let _ = follow(tcp, &page, &route, silence, &tell);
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

fn follow<T: DeserializeOwned>(mut tcp: TcpStream, page: &str, route: &str, silence: Option<Duration>, tell: &impl Fn(Option<T>)) -> Option<()> {
    let (host, path) = api::split(page)?;
    tcp.set_read_timeout(silence).ok()?;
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
        let events = Events::open::<u32>(page, "api/devices/mac~U1/logs?app=a".into(), None, move |n| tell.send(n).unwrap_or(()));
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

    /// Accepts a connection, reads what it asks and answers the head of an event stream with one event.
    fn answered(pocketd: &TcpListener, event: &str) -> TcpStream {
        let (mut tcp, _) = pocketd.accept().unwrap();
        let mut asked = [0; 256];
        let _ = tcp.read(&mut asked).unwrap();
        tcp.write_all(format!("HTTP/1.0 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {event}\n\n").as_bytes()).unwrap();
        tcp
    }

    #[test]
    fn a_stream_kept_alive_that_goes_silent_is_read_again() {
        let pocketd = TcpListener::bind("127.0.0.1:0").unwrap();
        let page = format!("http://{}/sim/t/", pocketd.local_addr().unwrap());
        let (tell, told) = mpsc::channel();
        let _events = Events::open::<u32>(page, "api/devices/U1/use".into(), Some(Duration::from_millis(50)), move |n| tell.send(n).unwrap_or(()));
        let _dead = answered(&pocketd, "1");
        assert_eq!((told.recv().unwrap(), told.recv().unwrap()), (None, Some(1)));
        let _alive = answered(&pocketd, "2");
        assert_eq!((told.recv().unwrap(), told.recv().unwrap()), (None, Some(2)));
    }

    #[test]
    fn a_stream_that_may_be_quiet_is_left_open_while_it_says_nothing() {
        let pocketd = TcpListener::bind("127.0.0.1:0").unwrap();
        let page = format!("http://{}/sim/t/", pocketd.local_addr().unwrap());
        let (tell, told) = mpsc::channel();
        let _events = Events::open::<u32>(page, "api/devices/U1/logs?app=a".into(), None, move |n| tell.send(n).unwrap_or(()));
        let mut quiet = answered(&pocketd, "1");
        assert_eq!((told.recv().unwrap(), told.recv().unwrap()), (None, Some(1)));
        assert!(told.recv_timeout(Duration::from_millis(300)).is_err(), "it was read again");
        quiet.write_all(b"data: 2\n\n").unwrap();
        assert_eq!(told.recv().unwrap(), Some(2));
    }
}
