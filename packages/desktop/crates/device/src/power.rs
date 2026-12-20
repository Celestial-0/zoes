//! Turning a virtual device off, erasing it, and making another.

use crate::api::{self, Info, Machine};
use serde::Deserialize;
use std::time::Duration;

/// An emulator saves its state as it goes off, which a slow disk makes long.
const PATIENCE: Duration = Duration::from_secs(150);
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
    api::send(page, method, route, &mut body.as_bytes(), body.len() as u64, PATIENCE)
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
    let here = (String::new(), String::new());
    let all = std::iter::once(here).chain(machines.iter().filter(|m| m.error.is_empty()).map(|m| (m.id.clone(), m.name.clone())));
    all.flat_map(|(machine, on)| {
        let found = call(page, "GET", &route(&machine), "").map(|b| offered(&b)).unwrap_or_default();
        found
            .into_iter()
            .filter(|o| machine.is_empty() || o.missing.is_empty())
            .map(|o| Offer { machine: machine.clone(), on: on.clone(), ..o })
            .collect::<Vec<_>>()
    })
    .collect()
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
    use super::{offered, route, there};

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
