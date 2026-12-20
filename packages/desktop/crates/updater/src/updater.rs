//! New releases off macOS, where Sparkle does this: the signed manifest `scripts/release-desktop.sh` publishes for each
//! target, the file it names, and putting that file in place.
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ring::digest;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The folder whose `Zoes-<target>.json` names the newest stable release. A proof build sets its own at build time.
const FEED: &str = match option_env!("ZOES_UPDATE_FEED") {
    Some(feed) => feed,
    None => "https://dl.zoes.dev/latest",
};

/// The Ed25519 key releases are signed with: `release-mac.sh`'s `SPARKLE_PUBLIC_KEY`.
const RELEASE_KEY: &str = "/NXXAgxXzG2c2Z1qs9ZuJ4g+xu/qRV7JzAJeFWIp+GA=";

/// A proof build sets its own key at build time.
const PUBLIC_KEY: &str = match option_env!("ZOES_UPDATE_KEY") {
    Some(key) => key,
    None => RELEASE_KEY,
};

/// The release Zoes Dev's main builds go to (`.github/workflows/dev-mac.yml`). A proof build sets its own at build time.
const DEV_FEED: &str = match option_env!("ZOES_DEV_FEED") {
    Some(feed) => feed,
    None => "https://github.com/mingo023/zoes/releases/download/dev-main",
};

/// Whether this build was pointed at a feed of its own, to prove updates against.
pub fn proof_feed() -> bool {
    option_env!("ZOES_UPDATE_FEED").is_some()
}

/// This build's release name, as in `Zoes-<target>.tar.gz`; `None` where releases carry no updatable build.
pub const TARGET: Option<&str> = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some("linux-amd64")
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    Some("linux-arm64")
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some("windows-amd64")
} else {
    None
};

/// A release's manifest: its version, the file to install it from, that file's SHA-256 in hex, and the signature over `signed`.
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub signature: String,
}

/// What a release signs: target, version and digest together, so a signed file can't pass as another version or target.
pub fn signed(target: &str, version: &str, sha256: &str) -> String {
    format!("zoes-update {target} {version} {sha256}")
}

impl Manifest {
    pub fn verify(&self, target: &str, public_key: &[u8]) -> Result<(), String> {
        let signature = BASE64.decode(self.signature.trim()).map_err(|_| "the release's signature isn't base64".to_string())?;
        UnparsedPublicKey::new(&ED25519, public_key)
            .verify(signed(target, &self.version, &self.sha256).as_bytes(), &signature)
            .map_err(|_| "the release's signature doesn't match".to_string())
    }

    pub fn file_name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or_default()
    }
}

/// Main's newest Zoes Dev build: the commit it was built from and the SHA-256 of its `Zoes-Dev.zip`.
#[derive(Debug, Deserialize)]
pub struct DevBuild {
    pub commit: String,
    pub sha256: String,
}

/// Whether `candidate` is a later release than `running`. Only `x.y.z` counts: a prerelease or "dev" never is.
pub fn newer(candidate: &str, running: &str) -> bool {
    matches!((parse(candidate), parse(running)), (Some(c), Some(r)) if c > r)
}

fn parse(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|p| if p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None });
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(parsed)
}

/// `whole` bounds the request, body included, so a stalled server can't hold the worker past it.
fn agent(whole: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(30))).timeout_global(Some(whole)).build().into()
}

/// The newest release for `target`, once its signature checks out.
pub fn latest(target: &str) -> Result<Manifest, String> {
    let manifest: Manifest = fetch_json(&format!("{FEED}/Zoes-{target}.json"))?;
    let key = BASE64.decode(PUBLIC_KEY).map_err(|_| "this build's update key isn't base64".to_string())?;
    manifest.verify(target, &key)?;
    if !beside(&manifest.url, FEED) {
        return Err(format!("the release's file isn't where the feed is: {}", manifest.url));
    }
    Ok(manifest)
}

fn fetch_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    let body = agent(Duration::from_secs(60)).get(url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|e| format!("{url}: {e}"))
}

pub fn dev_latest() -> Result<DevBuild, String> {
    let build: DevBuild = fetch_json(&format!("{DEV_FEED}/dev.json"))?;
    if !full_commit(&build.commit) {
        return Err(format!("dev.json names no commit: {:?}", build.commit));
    }
    Ok(build)
}

/// A full git commit id; the updater names a folder after it.
fn full_commit(commit: &str) -> bool {
    commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Downloads `build`'s zip into `dir`, returning its path once its digest matches.
pub fn dev_download(build: &DevBuild, dir: &Path) -> Result<PathBuf, String> {
    let to = dir.join("Zoes-Dev.zip");
    let response = agent(Duration::from_secs(3600)).get(&format!("{DEV_FEED}/Zoes-Dev.zip")).call().map_err(|e| e.to_string())?;
    save_checked(response.into_body().into_reader(), &to, &build.sha256)?;
    Ok(to)
}

/// Whether `url` is on the server the feed folder `feed` is, under its parent. The signature doesn't cover the URL, so
/// without this a changed feed could send the download anywhere.
fn beside(url: &str, feed: &str) -> bool {
    let root = feed.rsplit_once('/').map_or(feed, |(root, _)| root);
    url.strip_prefix(root).is_some_and(|rest| rest.starts_with('/'))
}

/// Downloads the release's file into `dir`, returning its path once its digest matches the signed one.
pub fn download(manifest: &Manifest, dir: &Path) -> Result<PathBuf, String> {
    let to = dir.join(manifest.file_name());
    let response = agent(Duration::from_secs(3600)).get(&manifest.url).call().map_err(|e| e.to_string())?;
    save_checked(response.into_body().into_reader(), &to, &manifest.sha256)?;
    Ok(to)
}

/// Writes `from` to `to` through a `.part` file, which takes `to`'s place only once its SHA-256 is `sha256`.
pub fn save_checked(mut from: impl Read, to: &Path, sha256: &str) -> Result<(), String> {
    let part = to.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = from.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
    }
    let got: String = hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if !got.eq_ignore_ascii_case(sha256.trim()) {
        let _ = std::fs::remove_file(&part);
        return Err("the download doesn't match the release's digest".into());
    }
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}

/// Where downloads wait: on Linux beside the app's folder `install`, on its filesystem, so putting one in place is a rename.
pub fn work_dir(install: &Path) -> Option<PathBuf> {
    if cfg!(windows) { Some(std::env::temp_dir().join("zoes-update")) } else { Some(install.parent()?.join(".zoes-update")) }
}

/// Makes `work` and checks the app's folder `install` can be swapped out: on Linux the swap renames it into `work`.
pub fn prepare(install: &Path, work: &Path) -> Result<(), String> {
    if cfg!(windows) {
        return setup_installed(install, work);
    }
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let probe = install.join(".zoes-update-probe");
    std::fs::File::create(&probe).map_err(|e| e.to_string())?;
    std::fs::remove_file(probe).map_err(|e| e.to_string())
}

/// Windows installs from the setup, which puts the app in its own folder (`scripts/zoes-setup.iss`); a copy run from the
/// zip elsewhere would have the setup update that folder instead of this one.
fn setup_installed(install: &Path, work: &Path) -> Result<(), String> {
    let setup = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join("Programs").join("Zoes"));
    if !setup.is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(&install.to_string_lossy())) {
        return Err("only the copy the setup installed updates itself".into());
    }
    std::fs::create_dir_all(work).map_err(|e| e.to_string())
}

/// Unpacks a Linux release, a tar.gz holding `Zoes/`, into `work/<version>`, returning the new `Zoes` folder.
pub fn unpack(archive: &Path, work: &Path, version: &str) -> Result<PathBuf, String> {
    let dir = work.join(version);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = std::process::Command::new("tar").arg("-xzf").arg(archive).arg("-C").arg(&dir).output().map_err(|e| format!("tar: {e}"))?;
    let app = dir.join("Zoes");
    if !out.status.success() || !app.join("pocket-desktop").is_file() {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("the release archive didn't unpack to Zoes/pocket-desktop: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(app)
}

/// Puts the unpacked `staged` folder where `install` is, leaving the old one in `work` for the next launch to delete.
/// Two renames, so it fits in the time quitting allows; the old folder comes back if the second fails.
pub fn swap(staged: &Path, install: &Path, work: &Path) -> Result<(), String> {
    let old = work.join(format!("old-{}", std::process::id()));
    std::fs::rename(install, &old).map_err(|e| e.to_string())?;
    std::fs::rename(staged, install).map_err(|e| {
        let _ = std::fs::rename(&old, install);
        e.to_string()
    })
}

/// Starts the Windows setup that installs over this app without a window, and opens the app again when done
/// (`/relaunch=1`, `scripts/zoes-setup.iss`).
pub fn run_setup(setup: &Path) -> Result<(), String> {
    std::process::Command::new(setup)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/relaunch=1"])
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair as _};

    fn new_key() -> Ed25519KeyPair {
        Ed25519KeyPair::from_pkcs8(Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap().as_ref()).unwrap()
    }

    fn manifest(key: &Ed25519KeyPair, target: &str, version: &str, sha256: &str) -> Manifest {
        let signature = BASE64.encode(key.sign(signed(target, version, sha256).as_bytes()).as_ref());
        Manifest { version: version.into(), url: format!("https://dl.zoes.dev/v{version}/Zoes-{target}.tar.gz"), sha256: sha256.into(), signature }
    }

    #[test]
    fn only_a_later_plain_version_is_newer() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(!newer("0.2.0", "0.2.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        assert!(!newer("0.3.0-beta.1", "0.2.0"));
        assert!(!newer("0.3", "0.2.0"));
        assert!(!newer("0.3.0.1", "0.2.0"));
        assert!(!newer("+1.0.0", "0.2.0"));
        assert!(!newer("0.3.0", "dev"));
    }

    #[test]
    fn a_manifest_verifies_only_for_the_target_version_and_digest_it_was_signed_for() {
        let key = new_key();
        let public = key.public_key().as_ref().to_vec();
        let m = manifest(&key, "linux-amd64", "0.2.0", "ab12");
        assert_eq!(m.verify("linux-amd64", &public), Ok(()));
        assert!(m.verify("windows-amd64", &public).is_err());
        assert!(Manifest { version: "0.3.0".into(), ..manifest(&key, "linux-amd64", "0.2.0", "ab12") }.verify("linux-amd64", &public).is_err());
        assert!(Manifest { sha256: "ab13".into(), ..manifest(&key, "linux-amd64", "0.2.0", "ab12") }.verify("linux-amd64", &public).is_err());
        assert!(m.verify("linux-amd64", new_key().public_key().as_ref()).is_err());
        assert!(Manifest { signature: "not base64!".into(), ..manifest(&key, "linux-amd64", "0.2.0", "ab12") }.verify("linux-amd64", &public).is_err());
    }

    #[test]
    fn the_release_key_is_the_one_release_mac_sh_signs_with() {
        let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../scripts/release-mac.sh")).unwrap();
        assert!(script.lines().any(|l| l == format!("SPARKLE_PUBLIC_KEY={RELEASE_KEY}")));
        assert_eq!(BASE64.decode(RELEASE_KEY).unwrap().len(), 32);
    }

    /// The same manifest `scripts/sign-update`'s test signs, with the seed 1, 2, …, 32.
    #[test]
    fn a_manifest_the_go_signer_made_verifies() {
        let m: Manifest = serde_json::from_str(
            r#"{"version": "0.2.0", "url": "https://dl.zoes.dev/v0.2.0/Zoes-linux-amd64.tar.gz",
                "sha256": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
                "signature": "dOudK3QYFLdqoTWyKiYAUFNV+wjvyYWz1A0BU05RrmVTAdA21e05eWZoetBfKKZYXyJNMQyFkvMqHMkD5E0WDg=="}"#,
        )
        .unwrap();
        let public = BASE64.decode("ebVWLo/mVPlAeLES6KmLp5AfhTrmlb7X4OORC60ElmQ=").unwrap();
        assert_eq!(m.verify("linux-amd64", &public), Ok(()));
    }

    #[test]
    fn a_dev_build_names_a_full_commit_and_nothing_else() {
        assert!(full_commit("8ea4751348d309a7b3584a888f7e7d04ec14b9cf"));
        assert!(!full_commit("8ea4751"));
        assert!(!full_commit("../../../../Library/Application Support/x"));
        assert!(!full_commit("8ea4751348d309a7b3584a888f7e7d04ec14b9c/"));
    }

    #[test]
    fn a_release_file_must_sit_on_the_feed_s_server() {
        let feed = "https://dl.zoes.dev/latest";
        assert!(beside("https://dl.zoes.dev/v0.2.0/Zoes-linux-amd64.tar.gz", feed));
        assert!(!beside("https://dl.zoes.dev.example.com/v0.2.0/Zoes-linux-amd64.tar.gz", feed));
        assert!(!beside("http://dl.zoes.dev/v0.2.0/Zoes-linux-amd64.tar.gz", feed));
        assert!(!beside("https://example.com/https://dl.zoes.dev/v0.2.0/x", feed));
    }

    #[test]
    fn a_download_takes_its_name_only_when_its_digest_matches() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("Zoes-linux-amd64.tar.gz");
        let hello = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(save_checked(&b"hellO"[..], &to, hello).is_err());
        assert!(!to.exists() && !to.with_extension("part").exists());
        assert_eq!(save_checked(&b"hello"[..], &to, &hello.to_uppercase()), Ok(()));
        assert_eq!(std::fs::read(&to).unwrap(), b"hello");
    }

    #[cfg(unix)]
    fn tarball(dir: &Path, binary: &str) -> PathBuf {
        let src = dir.join("src");
        std::fs::create_dir_all(src.join("Zoes")).unwrap();
        std::fs::write(src.join("Zoes/pocket-desktop"), binary).unwrap();
        let archive = dir.join("Zoes-linux-amd64.tar.gz");
        assert!(std::process::Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&src).arg("Zoes").status().unwrap().success());
        archive
    }

    #[cfg(unix)]
    #[test]
    fn a_staged_release_swaps_in_for_the_installed_folder() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Zoes");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("pocket-desktop"), "old").unwrap();
        let work = work_dir(&install).unwrap();
        assert_eq!(prepare(&install, &work), Ok(()));
        let staged = unpack(&tarball(dir.path(), "new"), &work, "0.2.0").unwrap();
        swap(&staged, &install, &work).unwrap();
        assert_eq!(std::fs::read_to_string(install.join("pocket-desktop")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(work.join(format!("old-{}/pocket-desktop", std::process::id()))).unwrap(), "old");
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_swap_leaves_the_installed_folder_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Zoes");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("pocket-desktop"), "old").unwrap();
        let work = work_dir(&install).unwrap();
        prepare(&install, &work).unwrap();
        assert!(swap(&work.join("0.2.0/Zoes"), &install, &work).is_err());
        assert_eq!(std::fs::read_to_string(install.join("pocket-desktop")).unwrap(), "old");
    }

    #[cfg(unix)]
    #[test]
    fn an_archive_without_the_app_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("bad.tar.gz");
        std::fs::write(&archive, "not a tarball").unwrap();
        assert!(unpack(&archive, dir.path(), "0.2.0").is_err());
        assert!(!dir.path().join("0.2.0").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_cant_be_written_isnt_prepared() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("Zoes");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::set_permissions(&install, std::fs::Permissions::from_mode(0o555)).unwrap();
        let result = prepare(&install, &work_dir(&install).unwrap());
        std::fs::set_permissions(&install, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
    }
}
