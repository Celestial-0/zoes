//! Turning a virtual device off, erasing it, and making another.

use crate::api::{self, Info, Machine};
use serde::Deserialize;
use std::time::Duration;

/// An emulator saves its state as it goes off, which a slow disk makes long.
const PATIENCE: Duration = Duration::from_secs(150);
/// How long a machine has to say what it can make. One that takes longer offers nothing until it is asked again.
const OFFERS_IN: Duration = Duration::from_secs(30);
/// How long a list that comes from a linked machine may take to have a device made there.
const LISTED_IN: usize = 10;

/// A device a machine can make, or what it misses for that.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Offer {
    pub platform: String,
    pub name: String,
    pub os: String,
    pub missing: String,
    /// What to ask an agent to do about it.
    pub fix: String,
    /// The linked machine that makes it, by id and by name; empty for this one.
    #[serde(skip)]
    pub machine: String,
    #[serde(skip)]
    pub on: String,
}

fn call(page: &str, method: &str, route: &str, body: &str) -> Result<Vec<u8>, String> {
    api::send(page, method, route, api::JSON, &mut body.as_bytes(), body.len() as u64, PATIENCE)
}

pub fn shut_down(page: &str, device: &Info) -> Result<(), String> {
    call(page, "POST", &format!("api/devices/{}/shutdown", device.id), "").map(drop)
}

/// Deletes everything on the device, and returns the id it has now that it is off.
pub fn erase(page: &str, device: &Info) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Reply {
        id: String,
    }
    let reply = call(page, "POST", &format!("api/devices/{}/erase", device.id), "")?;
    serde_json::from_slice::<Reply>(&reply).map(|r| there(&device.machine, &r.id)).map_err(|e| e.to_string())
}

/// What this machine and the linked ones can make. Another machine's that it can't make isn't an offer.
pub fn offers(page: &str, machines: &[Machine]) -> Vec<Offer> {
    offers_within(page, machines, OFFERS_IN)
}

/// Each machine is asked on a thread of its own and has `wait` to answer, so one that hangs holds no other back.
fn offers_within(page: &str, machines: &[Machine], wait: Duration) -> Vec<Offer> {
    let here = (String::new(), String::new());
    let all: Vec<_> = std::iter::once(here).chain(machines.iter().filter(|m| m.error.is_empty()).map(|m| (m.id.clone(), m.name.clone()))).collect();
    std::thread::scope(|threads| {
        let asked: Vec<_> = all.iter().map(|(machine, on)| threads.spawn(move || offers_of(page, machine, on, wait))).collect();
        asked.into_iter().flat_map(|found| found.join().unwrap_or_default()).collect()
    })
}

fn offers_of(page: &str, machine: &str, on: &str, wait: Duration) -> Vec<Offer> {
    let found = match api::send(page, "GET", &route(machine), "", &mut std::io::empty(), 0, wait) {
        Ok(body) => offered(&body),
        Err(why) => {
            eprintln!("simulator: {} didn't say what it can make: {why}", if on.is_empty() { "this machine" } else { on });
            Vec::new()
        }
    };
    found.into_iter().filter(|o| machine.is_empty() || o.missing.is_empty()).map(|o| Offer { machine: machine.into(), on: on.into(), ..o }).collect()
}

fn offered(body: &[u8]) -> Vec<Offer> {
    #[derive(Deserialize)]
    struct Reply {
        offers: Vec<Offer>,
    }
    serde_json::from_slice::<Reply>(body).map(|r| r.offers).unwrap_or_default()
}

/// Makes the device, and returns its id.
pub fn make(page: &str, offer: &Offer) -> Result<String, String> {
    let body = serde_json::json!({ "platform": offer.platform }).to_string();
    let made: Info = serde_json::from_slice(&call(page, "POST", &route(&offer.machine), &body)?).map_err(|e| e.to_string())?;
    Ok(there(&offer.machine, &made.id))
}

/// The devices once `id` is among them, or as they are when it doesn't come.
pub fn listed_with(page: &str, id: &str) -> Result<api::Devices, String> {
    let mut found = api::devices(page);
    for _ in 1..LISTED_IN {
        if found.as_ref().map_or(true, |f| f.devices.iter().any(|d| d.id == id)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
        found = api::devices(page);
    }
    found
}

fn route(machine: &str) -> String {
    if machine.is_empty() { "api/new".into() } else { format!("api/new?machine={machine}") }
}

/// A machine names its own devices without itself.
fn there(machine: &str, id: &str) -> String {
    if machine.is_empty() { id.to_string() } else { format!("{machine}~{id}") }
}

#[cfg(test)]
mod tests {
    use super::{Machine, offered, offers_within, route, there};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    #[test]
    fn a_machine_that_never_answers_holds_no_other_back() {
        let pocketd = TcpListener::bind("127.0.0.1:0").unwrap();
        let page = format!("http://{}/sim/t/", pocketd.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut silent = Vec::new();
            for tcp in pocketd.incoming() {
                let mut tcp = tcp.unwrap();
                // The request comes in pieces, so it is read to the end of its head.
                let mut asked = Vec::new();
                while !asked.ends_with(b"\r\n\r\n") {
                    let mut b = [0];
                    tcp.read_exact(&mut b).unwrap();
                    asked.push(b[0]);
                }
                let asked = String::from_utf8_lossy(&asked).to_string();
                if asked.contains("machine=slow") {
                    silent.push(tcp);
                } else {
                    let name = if asked.contains("machine=mac") { "iPhone 17" } else { "Pixel 9" };
                    tcp.write_all(format!("HTTP/1.0 200 OK\r\n\r\n{{\"offers\":[{{\"platform\":\"x\",\"name\":\"{name}\"}}]}}").as_bytes()).unwrap();
                }
            }
        });
        let machine = |id: &str| Machine { id: id.into(), name: id.to_uppercase(), error: String::new() };
        let began = Instant::now();
        // Asked one after the other, the three that hang would take three seconds between them.
        let got = offers_within(&page, &[machine("slow1"), machine("slow2"), machine("mac"), machine("slow3")], Duration::from_secs(1));
        assert!(began.elapsed() < Duration::from_millis(2500), "waited {:?}", began.elapsed());
        let named: Vec<_> = got.iter().map(|o| (o.name.as_str(), o.on.as_str())).collect();
        assert_eq!(named, [("Pixel 9", ""), ("iPhone 17", "MAC")]);
    }

    #[test]
    fn a_linked_machines_device_is_named_with_it() {
        assert_eq!((there("mac", "avd:Pixel_9"), there("", "avd:Pixel_9")), ("mac~avd:Pixel_9".into(), "avd:Pixel_9".into()));
        assert_eq!((route("mac"), route("")), ("api/new?machine=mac".into(), "api/new".into()));
    }

    #[test]
    fn an_offer_says_what_is_missing_and_an_older_zoes_makes_none() {
        let got = offered(br#"{"offers":[{"platform":"android","name":"Pixel 9","missing":"No Android system image is installed","fix":"Install one"}]}"#);
        assert_eq!((got[0].name.as_str(), got[0].missing.is_empty(), got[0].fix.as_str()), ("Pixel 9", false, "Install one"));
        assert!(offered(b"404 page not found").is_empty());
    }
}
