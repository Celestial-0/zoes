//! The few calls the native view makes to zoes-device's HTTP API. pocketd serves it on loopback over plain HTTP.

use crate::hold::Agent;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub booted: bool,
    /// `simulator`, `emulator` or `physical`.
    #[serde(default)]
    pub kind: String,
    /// The linked machine it is on, by id; empty for this one.
    #[serde(default)]
    pub machine: String,
    /// The chat whose agent uses it.
    #[serde(default, rename = "usedBy")]
    pub used_by: Option<Agent>,
    /// The name notes on it go by, the same from one boot to the next.
    #[serde(default)]
    pub steady: String,
    /// That machine's name.
    #[serde(skip)]
    pub on: String,
}

impl Info {
    /// Its id on its own machine.
    pub fn local_id(&self) -> &str {
        if self.machine.is_empty() { &self.id } else { self.id.split_once('~').map_or(&self.id, |(_, id)| id) }
    }

    /// Its name, with its machine's when that isn't this one.
    pub fn label(&self) -> String {
        if self.on.is_empty() { self.name.clone() } else { format!("{} · {}", self.name, self.on) }
    }
}

/// A linked machine, and why its devices can't show.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub error: String,
}

/// What this machine and those linked to it can show: their devices, running ones first, and what keeps others from
/// showing.
#[derive(Debug, Default, PartialEq, Deserialize)]
pub struct Devices {
    #[serde(default)]
    pub devices: Vec<Info>,
    #[serde(default, deserialize_with = "messages")]
    pub problems: Vec<String>,
    #[serde(default)]
    pub machines: Vec<Machine>,
}

fn messages<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    struct Problem {
        message: String,
    }
    Ok(Option::<Vec<Problem>>::deserialize(d)?.unwrap_or_default().into_iter().map(|p| p.message).collect())
}

pub fn devices(page: &str) -> Result<Devices, String> {
    found(&call(page, "GET", "api/devices", b"")?)
}

fn found(body: &[u8]) -> Result<Devices, String> {
    let mut found = serde_json::from_slice::<Devices>(body).map_err(|e| e.to_string())?;
    found.devices.sort_by_key(|d| !d.booted);
    for d in found.devices.iter_mut().filter(|d| !d.machine.is_empty()) {
        d.on = found.machines.iter().find(|m| m.id == d.machine).map_or_else(|| d.machine.clone(), |m| m.name.clone());
    }
    Ok(found)
}

/// Saves the device's screen as a PNG where pocketd keeps screenshots, and says where.
pub fn screenshot(page: &str, device: &str) -> Result<PathBuf, String> {
    #[derive(Deserialize)]
    struct Reply {
        path: PathBuf,
    }
    let body = call(page, "POST", &format!("api/devices/{device}/screenshot"), b"")?;
    Ok(serde_json::from_slice::<Reply>(&body).map_err(|e| e.to_string())?.path)
}

/// A setting the device can change, as zoes-device lists it: `kind` is "choice", "toggle" (values "on" and "off")
/// or "steps" (its options in order).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub kind: String,
    #[serde(default)]
    pub options: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub values: HashMap<String, String>,
}

pub fn settings(page: &str, device: &str) -> Result<Settings, String> {
    serde_json::from_slice(&call(page, "GET", &format!("api/devices/{device}/settings"), b"")?).map_err(|e| e.to_string())
}

pub fn set_setting(page: &str, device: &str, key: &str, value: &str) -> Result<(), String> {
    let body = serde_json::json!({"key": key, "value": value}).to_string();
    call(page, "POST", &format!("api/devices/{device}/settings"), body.as_bytes()).map(drop)
}

/// One element of the screen's accessibility tree; `frame` is in fractions of the screen.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Element {
    pub r#type: String,
    pub label: String,
    pub id: String,
    pub value: String,
    pub enabled: bool,
    pub frame: Rect,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn ui(page: &str, device: &str) -> Result<Vec<Element>, String> {
    elements(&call(page, "GET", &format!("api/devices/{device}/ui"), b"")?)
}

/// zoes-device answers `null` for a screen with nothing to read.
fn elements(body: &[u8]) -> Result<Vec<Element>, String> {
    serde_json::from_slice::<Option<Vec<Element>>>(body).map(Option::unwrap_or_default).map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct App {
    pub id: String,
    pub name: String,
    pub version: String,
    pub pid: u32,
    /// The home screen or launcher rather than an app.
    pub home: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Usage {
    /// Percent of one core.
    pub cpu: f32,
    #[serde(rename = "memMB")]
    pub mem_mb: u32,
}

/// The app in front now: the first event of zoes-device's stream of them.
pub fn front_app(page: &str, device: &str) -> Result<App, String> {
    let (host, path) = split(page).ok_or("Not a loopback page")?;
    let mut tcp = TcpStream::connect(host).map_err(|e| e.to_string())?;
    let _ = tcp.set_read_timeout(Some(PATIENCE));
    write!(tcp, "GET {path}api/devices/{device}/app HTTP/1.0\r\nHost: {host}\r\n\r\n").map_err(|e| e.to_string())?;
    let mut reply = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(app) = first_event(&reply) {
            return serde_json::from_str(&app).map_err(|e| e.to_string());
        }
        let n = tcp.read(&mut chunk).map_err(unanswered)?;
        if n == 0 {
            return body(&reply).and_then(|_| Err("No app in front".into()));
        }
        reply.extend_from_slice(&chunk[..n]);
    }
}

/// The data of the first complete event in an event stream's reply so far.
fn first_event(reply: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(reply);
    let (_, events) = text.split_once("\r\n\r\n")?;
    let at = events.find("data: ")?;
    let (data, _) = events[at + 6..].split_once("\n\n")?;
    Some(data.to_string())
}

pub fn usage(page: &str, device: &str, app: &App) -> Result<Usage, String> {
    let route = format!("api/devices/{device}/usage?app={}&pid={}", app.id, app.pid);
    serde_json::from_slice(&call(page, "GET", &route, b"")?).map_err(|e| e.to_string())
}

/// How long a device has to answer. The first reading of an iPhone's settings compiles a helper on its Mac.
const PATIENCE: Duration = Duration::from_secs(60);

/// Why nothing was read, with a time-out said in words: the system calls it "Resource temporarily unavailable".
fn unanswered(e: std::io::Error) -> String {
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => "It took too long to answer".into(),
        _ => e.to_string(),
    }
}

pub(crate) fn call(page: &str, method: &str, route: &str, payload: &[u8]) -> Result<Vec<u8>, String> {
    send(page, method, route, JSON, &mut &payload[..], payload.len() as u64, PATIENCE)
}

/// What a body of ours is, but for a file.
pub(crate) const JSON: &str = "application/json";

/// Sends `size` bytes of `payload`, said to be of `kind` unless that is empty, and waits up to `patience` for the answer
/// once they are all sent.
pub(crate) fn send(page: &str, method: &str, route: &str, kind: &str, payload: &mut impl Read, size: u64, patience: Duration) -> Result<Vec<u8>, String> {
    let (host, path) = split(page).ok_or("Not a loopback page")?;
    let mut tcp = TcpStream::connect(host).map_err(|e| e.to_string())?;
    let _ = tcp.set_read_timeout(Some(patience));
    let kind = if kind.is_empty() || size == 0 { String::new() } else { format!("Content-Type: {kind}\r\n") };
    write!(tcp, "{method} {path}{route} HTTP/1.0\r\nHost: {host}\r\n{kind}Content-Length: {size}\r\n\r\n").map_err(|e| e.to_string())?;
    let sent = std::io::copy(&mut payload.by_ref().take(size), &mut tcp);
    if matches!(sent, Ok(n) if n < size) {
        return Err("It changed while it was being sent".into());
    }
    let mut reply = Vec::new();
    let heard = tcp.read_to_end(&mut reply);
    // One that refuses early stops reading, so its answer counts for more than the failed send.
    if reply.is_empty() {
        sent.map_err(|e| e.to_string())?;
        heard.map_err(unanswered)?;
    }
    body(&reply)
}

/// `value` as a query's value.
pub(crate) fn escaped(value: &str) -> String {
    value.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `http://host:port/path/` into `host:port` and `/path/`, with the path ending in a slash.
pub(crate) fn split(page: &str) -> Option<(&str, String)> {
    let rest = page.strip_prefix("http://")?;
    let rest = rest.split(['?', '#']).next()?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let path = format!("/{}", path.trim_end_matches('/'));
    Some((host, if path == "/" { path } else { path + "/" }))
}

fn body(reply: &[u8]) -> Result<Vec<u8>, String> {
    let at = reply.windows(4).position(|w| w == b"\r\n\r\n").ok_or("No reply")?;
    let head = String::from_utf8_lossy(&reply[..at]);
    let body = reply[at + 4..].to_vec();
    let ok = head.split(' ').nth(1).is_some_and(|code| code.starts_with('2'));
    if ok {
        return Ok(body);
    }
    #[derive(Deserialize)]
    struct Failure {
        error: String,
    }
    Err(serde_json::from_slice::<Failure>(&body).map(|f| f.error).unwrap_or_else(|_| head.lines().next().unwrap_or_default().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_address_splits_into_host_and_path() {
        assert_eq!(split("http://127.0.0.1:7/sim/t/?theme=dark"), Some(("127.0.0.1:7", "/sim/t/".into())));
        assert_eq!(split("http://127.0.0.1:7"), Some(("127.0.0.1:7", "/".into())));
        assert_eq!(split("https://example.com/"), None);
    }

    #[test]
    fn a_device_that_never_answers_is_said_to_be_slow() {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut tcp = TcpStream::connect(silent.local_addr().unwrap()).unwrap();
        tcp.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
        assert_eq!(unanswered(tcp.read(&mut [0]).unwrap_err()), "It took too long to answer");
    }

    #[test]
    fn a_body_is_said_to_be_json_and_a_call_without_one_says_nothing_of_it() {
        for (payload, says) in [(&b"{\"taken\":true}"[..], true), (&b""[..], false)] {
            let pocketd = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let page = format!("http://{}/sim/t/", pocketd.local_addr().unwrap());
            let asked = std::thread::spawn(move || {
                let (mut tcp, _) = pocketd.accept().unwrap();
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    tcp.read_exact(&mut b).unwrap();
                    head.push(b[0]);
                }
                tcp.write_all(b"HTTP/1.0 200 OK\r\n\r\n{}").unwrap();
                String::from_utf8(head).unwrap()
            });
            assert_eq!(call(&page, "POST", "api/devices/e/use", payload), Ok(b"{}".to_vec()));
            assert_eq!(asked.join().unwrap().contains("Content-Type: application/json\r\n"), says);
        }
    }

    #[test]
    fn a_failed_call_says_why() {
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nX: y\r\n\r\n{}"), Ok(b"{}".to_vec()));
        assert_eq!(body(b"HTTP/1.1 404 Not Found\r\n\r\n{\"error\":\"no such device\"}"), Err("no such device".into()));
    }

    #[test]
    fn a_screen_with_nothing_to_read_is_an_empty_tree() {
        assert_eq!(elements(b"null"), Ok(vec![]));
        assert_eq!(elements(b"[]"), Ok(vec![]));
        assert_eq!(elements(br#"[{"label":"OK"}]"#).map(|e| e.len()), Ok(1));
    }

    #[test]
    fn problems_come_as_their_messages() {
        let found: Devices = serde_json::from_str(r#"{"devices":[],"problems":[{"platform":"android","message":"adb isn't installed"}]}"#).unwrap();
        assert_eq!(found.problems, vec!["adb isn't installed".to_string()]);
        let none: Devices = serde_json::from_str(r#"{"devices":[],"problems":null}"#).unwrap();
        assert!(none.problems.is_empty());
    }

    #[test]
    fn a_device_elsewhere_is_labelled_with_its_machine() {
        let got = found(
            br#"{"devices":[{"id":"a","name":"Pixel 9","platform":"android"},{"id":"mac~b","name":"iPhone 17","platform":"ios","booted":true,"machine":"mac"}],"problems":null,"machines":[{"id":"mac","name":"Mac mini"}]}"#,
        )
        .unwrap();
        let labels: Vec<String> = got.devices.iter().map(Info::label).collect();
        assert_eq!(labels, ["iPhone 17 · Mac mini", "Pixel 9"]);
    }

    #[test]
    fn the_first_event_of_a_stream_is_read_once_it_is_whole() {
        let head = b"HTTP/1.0 200 OK\r\nContent-Type: text/event-stream\r\n\r\n:\n\n";
        assert_eq!(first_event(head), None);
        let mut reply = head.to_vec();
        reply.extend_from_slice(b"data: {\"id\":\"com.apple.Preferences\",\"name\":\"Settings\",\"pid\":42}\n");
        assert_eq!(first_event(&reply), None, "not ended yet");
        reply.extend_from_slice(b"\ndata: {}\n\n");
        let app: App = serde_json::from_str(&first_event(&reply).unwrap()).unwrap();
        assert_eq!((app.name.as_str(), app.pid, app.home), ("Settings", 42, false));
    }

    #[test]
    fn settings_come_with_their_options_and_values() {
        let s: Settings = serde_json::from_str(
            r#"{"settings":[{"key":"appearance","label":"Appearance","kind":"choice","options":[{"value":"light","label":"Light"}]},{"key":"reduce_motion","label":"Reduce motion","kind":"toggle"}],"values":{"appearance":"light","reduce_motion":"off"}}"#,
        )
        .unwrap();
        assert_eq!(s.settings[0].options[0].label, "Light");
        assert!(s.settings[1].options.is_empty());
        assert_eq!(s.values["reduce_motion"], "off");
        let u: Usage = serde_json::from_str(r#"{"cpu":6.4,"memMB":82}"#).unwrap();
        assert_eq!((u.cpu, u.mem_mb), (6.4, 82));
    }
}
