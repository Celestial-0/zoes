//! A page whose `localhost` is a host's: its loopback traffic goes through pocketd's SOCKS listener for that host, and
//! its cookies and storage stay apart from this machine's and every other host's.

/// Whose loopback a page reaches. The SOCKS port that leads there is the one last given to `set_reach`, so a page
/// opened before the host reconnected can't point the host's profile back at its old port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    pub host: String,
}

/// Whether pages here can reach a host's loopback. Only Chromium takes a proxy per page's profile.
pub const REACHES_HOSTS: bool = cfg!(chromium);

/// Everything goes direct except loopback, which Chromium otherwise never proxies.
#[cfg(chromium)]
pub(crate) const BYPASS: &str = "*,<-loopback>";

/// Nothing listens on port 1, so a host's page fails rather than reaching this machine's loopback.
#[cfg(any(test, chromium))]
const UNREACHABLE: u16 = 1;

/// The SOCKS server a host's pages go through.
#[cfg(any(test, chromium))]
pub(crate) fn proxy_server(socks: Option<u16>) -> String {
    format!("socks5://127.0.0.1:{}", socks.unwrap_or(UNREACHABLE))
}

/// The folder, right inside the browser's profile as Chromium requires, of a host's cookies and storage. A host id is
/// pocketd's, but it names a path here, so anything but a plain name is spelled out.
#[cfg(any(test, chromium))]
pub(crate) fn profile_dir(host: &str) -> String {
    let name: String =
        host.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' { (b as char).to_string() } else { format!("%{b:02x}") }).collect();
    format!("host-{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_without_a_port_goes_nowhere_rather_than_to_this_machine() {
        assert_eq!(proxy_server(Some(40123)), "socks5://127.0.0.1:40123");
        assert_eq!(proxy_server(None), "socks5://127.0.0.1:1");
    }

    #[test]
    fn a_host_id_names_one_folder_inside_the_profile() {
        assert_eq!(profile_dir("bx_k7m2-p9"), "host-bx_k7m2-p9");
        assert_eq!(profile_dir("../a/b"), "host-%2e%2e%2fa%2fb");
        assert_eq!(profile_dir(""), "host-");
    }
}
