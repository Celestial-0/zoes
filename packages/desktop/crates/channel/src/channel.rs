//! Release or Dev, fixed at build time: `scripts/release-mac.sh` and `release-desktop.sh` set `ANYWHERE_CHANNEL=release`
//! and every other build is Dev, so a dev build never touches the installed app (ADR 0004).
//! Mirrors `config.Release` and its siblings in pocketd.

struct Identity {
    home_dir_name: &'static str,
    legacy_home_dir_names: &'static [&'static str],
    bundle_id: &'static str,
    daemon_label: &'static str,
}

const RELEASE: Identity = Identity {
    home_dir_name: ".zoes",
    legacy_home_dir_names: &[".coding-pocket", ".anywhere"],
    bundle_id: "dev.mingo.anywhere",
    daemon_label: "dev.mingo.anywhere.pocketd",
};

const DEV: Identity = Identity {
    home_dir_name: ".zoes/dev",
    legacy_home_dir_names: &[".coding-pocket-dev", ".anywhere/dev"],
    bundle_id: "dev.mingo.anywhere.dev",
    daemon_label: "dev.mingo.anywhere.dev.pocketd",
};

pub fn is_release() -> bool {
    option_env!("ANYWHERE_CHANNEL") == Some("release")
}

/// The release version, without its `v`, or "dev".
pub fn version() -> &'static str {
    option_env!("ANYWHERE_VERSION").unwrap_or("dev")
}

/// The main commit CI built this Dev app from (`.github/workflows/dev-mac.yml`); `None` in every other build.
pub fn commit() -> Option<&'static str> {
    option_env!("ZOES_DEV_COMMIT")
}

pub fn updates_itself() -> bool {
    is_release() || commit().is_some()
}

pub fn home_dir_name() -> &'static str {
    identity(is_release()).home_dir_name
}

/// The homes before `home_dir_name`, oldest first; pocketd moves the one in use on its first start.
pub fn legacy_home_dir_names() -> &'static [&'static str] {
    identity(is_release()).legacy_home_dir_names
}

/// Every home a build of that channel keeps, or once kept, its pocketd in: `home_dir_name` then its legacy names.
pub fn home_dir_names_for(release: bool) -> impl Iterator<Item = &'static str> {
    let id = identity(release);
    std::iter::once(id.home_dir_name).chain(id.legacy_home_dir_names.iter().copied())
}

pub fn bundle_id() -> &'static str {
    identity(is_release()).bundle_id
}

pub fn daemon_label() -> &'static str {
    identity(is_release()).daemon_label
}

/// The phone port pocketd takes until one is set; mirrors `config.DefaultPort`.
pub fn phone_port() -> u32 {
    if is_release() { 4517 } else { 4518 }
}

fn identity(release: bool) -> &'static Identity {
    if release { &RELEASE } else { &DEV }
}

/// What the build's OS calls the machine Zoes runs on, as a literal: "This Mac", "This PC" on Windows, "This computer"
/// elsewhere. `this_machine!(lower)` is the same inside a sentence ("this Mac"), and `this_machine!(bare)` the word alone
/// ("Mac"), for "the Mac" or "Keep Mac awake". A literal, so `concat!` takes it.
#[cfg(target_os = "macos")]
#[macro_export]
macro_rules! this_machine {
    () => {
        "This Mac"
    };
    (lower) => {
        "this Mac"
    };
    (bare) => {
        "Mac"
    };
}

#[cfg(windows)]
#[macro_export]
macro_rules! this_machine {
    () => {
        "This PC"
    };
    (lower) => {
        "this PC"
    };
    (bare) => {
        "PC"
    };
}

#[cfg(not(any(target_os = "macos", windows)))]
#[macro_export]
macro_rules! this_machine {
    () => {
        "This computer"
    };
    (lower) => {
        "this computer"
    };
    (bare) => {
        "computer"
    };
}

/// The build's OS by name, as a literal: "macOS", "Windows" or "Linux".
#[cfg(target_os = "macos")]
#[macro_export]
macro_rules! os_name {
    () => {
        "macOS"
    };
}

#[cfg(windows)]
#[macro_export]
macro_rules! os_name {
    () => {
        "Windows"
    };
}

#[cfg(not(any(target_os = "macos", windows)))]
#[macro_export]
macro_rules! os_name {
    () => {
        "Linux"
    };
}

/// The menu item that shows a file in the OS's file manager, as a literal: "Reveal in Finder", "Reveal in File Explorer" on
/// Windows, "Reveal in File Manager" elsewhere. Each starts with R, which the menu's type-ahead and ⌥⌘R count on.
#[cfg(target_os = "macos")]
#[macro_export]
macro_rules! reveal_in_file_manager {
    () => {
        "Reveal in Finder"
    };
}

#[cfg(windows)]
#[macro_export]
macro_rules! reveal_in_file_manager {
    () => {
        "Reveal in File Explorer"
    };
}

#[cfg(not(any(target_os = "macos", windows)))]
#[macro_export]
macro_rules! reveal_in_file_manager {
    () => {
        "Reveal in File Manager"
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_and_dev_share_no_home_bundle_or_daemon() {
        let (release, dev) = (identity(true), identity(false));
        assert_ne!(release.home_dir_name, dev.home_dir_name);
        assert_ne!(release.bundle_id, dev.bundle_id);
        assert_ne!(release.daemon_label, dev.daemon_label);
    }

    /// What lets a desktop tell the other channel's socket from its own, in `daemon::sock_path_in`.
    #[test]
    fn no_home_a_channel_keeps_its_pocketd_in_is_a_home_of_the_other() {
        let (release, dev) = (home_dir_names_for(true).collect::<Vec<_>>(), home_dir_names_for(false).collect::<Vec<_>>());
        assert_eq!(release, [".zoes", ".coding-pocket", ".anywhere"]);
        assert_eq!(dev, [".zoes/dev", ".coding-pocket-dev", ".anywhere/dev"]);
        assert!(!release.iter().any(|r| dev.contains(r)), "{release:?} and {dev:?} share a home");
    }

    #[test]
    fn release_keeps_the_names_installed_copies_depend_on() {
        let r = identity(true);
        assert_eq!((r.home_dir_name, r.bundle_id, r.daemon_label), (".zoes", "dev.mingo.anywhere", "dev.mingo.anywhere.pocketd"));
    }

    #[test]
    fn this_machine_is_named_for_the_os_the_app_was_built_for() {
        let want = if cfg!(target_os = "macos") {
            "This Mac"
        } else if cfg!(windows) {
            "This PC"
        } else {
            "This computer"
        };
        assert_eq!(this_machine!(), want);
        assert_eq!(concat!("on ", this_machine!(lower)), format!("on t{}", &want[1..]));
    }

    #[test]
    fn the_os_and_its_file_manager_are_named_for_the_os_the_app_was_built_for() {
        let want = if cfg!(target_os = "macos") {
            ("Mac", "macOS", "Reveal in Finder")
        } else if cfg!(windows) {
            ("PC", "Windows", "Reveal in File Explorer")
        } else {
            ("computer", "Linux", "Reveal in File Manager")
        };
        assert_eq!((this_machine!(bare), os_name!(), reveal_in_file_manager!()), want);
    }

    #[test]
    fn a_plain_build_is_dev() {
        assert!(!is_release());
        assert_eq!(home_dir_name(), ".zoes/dev");
        assert_eq!(version(), "dev");
    }
}
