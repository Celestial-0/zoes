//! The apps someone put on a device: which there are, and putting on, opening, closing and removing them.

use crate::api::{self, App};
use std::fs::File;
use std::io::{self, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

/// How long a device has to take an app once it has all of it. A big one can take minutes on an emulator.
const INSTALLS_IN: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Open,
    Close,
    /// Takes its data too.
    Remove,
}

/// The apps on the device, by name, each with a pid when it runs.
pub fn installed(page: &str, device: &str) -> Result<Vec<App>, String> {
    serde_json::from_slice(&api::call(page, "GET", &format!("api/devices/{device}/apps"), b"")?).map_err(|e| e.to_string())
}

pub fn act(page: &str, device: &str, app: &str, act: Act) -> Result<(), String> {
    let (method, verb) = match act {
        Act::Open => ("POST", "/launch"),
        Act::Close => ("POST", "/terminate"),
        Act::Remove => ("DELETE", ""),
    };
    api::call(page, method, &format!("api/devices/{device}/apps/{app}{verb}"), b"").map(drop)
}

/// Whether a device could take this file as an app.
pub fn is_app(path: &Path) -> bool {
    let named = |kind: &str| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind));
    // An .apk is one file and an .app a folder: the name alone would send a folder to Android and a file to an iPhone.
    named("apk") && path.is_file() || named("app") && path.is_dir()
}

/// Puts the .apk or .app at `path` on the device, wherever the device is, and returns the app's id.
pub fn install(page: &str, device: &str, path: &Path) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Reply {
        id: String,
    }
    let name = path.file_name().ok_or("That isn't an app")?.to_string_lossy();
    let (mut body, size) = packed(path, &name).map_err(|e| format!("Couldn't read {name}: {e}"))?;
    let route = format!("api/devices/{device}/apps?name={}", api::escaped(&name));
    let reply = api::send(page, "POST", &route, "", &mut body, size, INSTALLS_IN)?;
    serde_json::from_slice::<Reply>(&reply).map(|r| r.id).map_err(|e| e.to_string())
}

/// What is sent for the app at `path`, and how long it is: a file as it is, and a folder in a tar.
fn packed(path: &Path, name: &str) -> io::Result<(File, u64)> {
    if !path.is_dir() {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        return Ok((file, size));
    }
    let mut tar = tar::Builder::new(tempfile::tempfile()?);
    tar.follow_symlinks(false);
    tar.append_dir_all(name, path)?;
    let mut file = tar.into_inner()?;
    let size = file.stream_position()?;
    file.seek(SeekFrom::Start(0))?;
    Ok((file, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A page that takes one request, answers `reply`, and gives back what it was sent.
    fn page(reply: &'static str) -> (String, std::thread::JoinHandle<(String, Vec<u8>)>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/sim/t/", server.local_addr().unwrap());
        let got = std::thread::spawn(move || {
            let (mut tcp, _) = server.accept().unwrap();
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                tcp.read_exact(&mut b).unwrap();
                head.push(b[0]);
            }
            let head = String::from_utf8(head).unwrap();
            let size = head.lines().find_map(|l| l.strip_prefix("Content-Length: ")).unwrap().parse().unwrap();
            let mut body = vec![0; size];
            tcp.read_exact(&mut body).unwrap();
            tcp.write_all(reply.as_bytes()).unwrap();
            (head, body)
        });
        (at, got)
    }

    #[test]
    fn an_apk_is_sent_as_it_is_under_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let apk = dir.path().join("my shop.apk");
        std::fs::write(&apk, "zip").unwrap();
        let (at, got) = page("HTTP/1.0 200 OK\r\n\r\n{\"id\":\"dev.shop\"}");
        assert_eq!(install(&at, "e", &apk), Ok("dev.shop".into()));
        let (head, body) = got.join().unwrap();
        assert!(head.starts_with("POST /sim/t/api/devices/e/apps?name=my%20shop.apk HTTP/1.0"), "{head}");
        assert_eq!(body, b"zip");
    }

    #[test]
    fn a_folder_is_sent_whole_in_a_tar() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Shop.app");
        std::fs::create_dir_all(app.join("Assets")).unwrap();
        std::fs::write(app.join("Info.plist"), "plist").unwrap();
        std::fs::write(app.join("Assets/a.png"), "png").unwrap();
        let (at, got) = page("HTTP/1.0 200 OK\r\n\r\n{\"id\":\"dev.shop\"}");
        assert_eq!(install(&at, "i", &app), Ok("dev.shop".into()));
        let mut held: Vec<(String, String)> = tar::Archive::new(&got.join().unwrap().1[..])
            .entries()
            .unwrap()
            .map(|e| {
                let mut e = e.unwrap();
                let mut text = String::new();
                e.read_to_string(&mut text).unwrap();
                (e.path().unwrap().to_string_lossy().replace('\\', "/"), text)
            })
            .filter(|(_, text)| !text.is_empty())
            .collect();
        held.sort();
        assert_eq!(held, [("Shop.app/Assets/a.png".into(), "png".into()), ("Shop.app/Info.plist".into(), "plist".into())]);
    }

    #[test]
    fn a_refusal_is_told_in_the_devices_words() {
        let dir = tempfile::tempdir().unwrap();
        let apk = dir.path().join("a.apk");
        std::fs::write(&apk, "zip").unwrap();
        let (at, _got) = page("HTTP/1.0 502 Bad Gateway\r\n\r\n{\"error\":\"the device is out of space\"}");
        assert_eq!(install(&at, "e", &apk), Err("the device is out of space".into()));
    }

    #[test]
    fn only_an_apk_file_or_an_app_folder_is_taken_for_one() {
        let dir = tempfile::tempdir().unwrap();
        for (name, folder, yes) in [
            ("a.apk", false, true),
            ("Shop.APP", true, true),
            ("a.txt", false, false),
            ("apk", false, false),
            ("b.apk", true, false),
            ("Mail.app", false, false),
        ] {
            let path = dir.path().join(name);
            if folder {
                std::fs::create_dir(&path).unwrap()
            } else {
                std::fs::write(&path, "x").unwrap()
            }
            assert_eq!(is_app(&path), yes, "{name}");
        }
        assert!(!is_app(&dir.path().join("gone.apk")));
    }
}
