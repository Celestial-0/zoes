//! What a design document may do, in plain data the platform code applies.

#![cfg_attr(all(not(wkwebview), not(test)), expect(dead_code, reason = "only the WKWebView surface runs it; other builds compile it for its tests"))]

/// How the page is shown. Scripts never run in `Select`, so a pick can't be faked or dodged by the page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Select,
    Preview,
}

/// The scheme the document is served on. Nothing else uses it, so the page can't reach the app's own content.
pub const SCHEME: &str = "zoes-design";

/// The document's address for one page instance. Only this path answers; any other request to the scheme is a 404.
pub fn document_url(token: &str) -> String {
    format!("{SCHEME}://doc/{token}/index.html")
}

/// The policy header. `allow-scripts` is for the app's own script in the page (WebKit runs it as the page's); in
/// `Select` the page's are refused by `script-src`. The sandbox gives the page an opaque origin, so it has no cookies or storage, and no windows,
/// forms, downloads, dialogs or top navigation. No network, frames, objects or base URL; embedded (`data:`, `blob:`)
/// images, fonts and media stay. `Preview` lets inline scripts run, never `eval`.
pub fn csp(mode: Mode) -> &'static str {
    match mode {
        Mode::Select => {
            "sandbox allow-scripts; default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; \
             connect-src 'none'; frame-src 'none'; child-src 'none'; object-src 'none'; worker-src 'none'; form-action 'none'; base-uri 'none'"
        }
        Mode::Preview => {
            "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; \
             connect-src 'none'; frame-src 'none'; child-src 'none'; object-src 'none'; worker-src 'none'; form-action 'none'; base-uri 'none'"
        }
    }
}

/// A WebKit content rule list refusing every network and file load, whatever the policy header says.
pub const BLOCK_NETWORK_RULES: &str = r#"[
{"trigger":{"url-filter":"^https?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^wss?://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^ftp://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^file://"},"action":{"type":"block"}}
]"#;

/// Whether the page may go to `target` while it shows `document`: only its own address, or a fragment of it.
pub fn allows_navigation(document: &str, target: &str) -> bool {
    target == document || target.strip_prefix(document).is_some_and(|rest| rest.starts_with('#'))
}

/// An address a page chose, as far as it is shown: control characters dropped, cut to 200 characters.
pub fn shown(url: &str) -> String {
    const MAX_URL: usize = 200;
    url.chars().filter(|c| !c.is_control()).take(MAX_URL).collect()
}

/// What the scheme answers for one request.
#[derive(Debug, PartialEq)]
pub struct Served {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

/// The answer for a request to `uri`, given the page instance's `document` address and bytes.
pub fn serve(uri: &str, document: &str, html: &[u8], mode: Mode) -> Served {
    let found = uri == document;
    let mut headers = vec![
        ("Content-Security-Policy", csp(mode).to_string()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "no-referrer".into()),
        ("Cache-Control", "no-store".into()),
    ];
    if found {
        headers.push(("Content-Type", "text/html; charset=utf-8".into()));
        Served { status: 200, headers, body: html.to_vec() }
    } else {
        headers.push(("Content-Type", "text/plain; charset=utf-8".into()));
        Served { status: 404, headers, body: Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "zoes-design://doc/abc/index.html";

    #[test]
    fn the_document_lives_at_its_token_on_the_design_scheme() {
        assert_eq!(document_url("abc"), DOC);
        assert!(document_url("abc").starts_with(&format!("{SCHEME}://")));
    }

    #[test]
    fn both_modes_sandbox_the_page() {
        for mode in [Mode::Select, Mode::Preview] {
            assert!(csp(mode).starts_with("sandbox allow-scripts;"), "{mode:?}");
        }
        for mode in [Mode::Select, Mode::Preview] {
            for grant in ["allow-same-origin", "allow-top-navigation", "allow-popups", "allow-downloads", "allow-forms", "allow-modals"] {
                assert!(!csp(mode).contains(grant), "{mode:?} grants {grant}");
            }
        }
    }

    #[test]
    fn select_runs_no_script_and_preview_only_inline_ones() {
        assert!(csp(Mode::Select).contains("script-src 'none'"));
        assert!(csp(Mode::Preview).contains("script-src 'unsafe-inline'"));
        assert!(!csp(Mode::Preview).contains("unsafe-eval"));
    }

    #[test]
    fn both_modes_refuse_the_network_frames_forms_and_a_base_url() {
        for mode in [Mode::Select, Mode::Preview] {
            let csp = csp(mode);
            for directive in ["default-src 'none'", "connect-src 'none'", "frame-src 'none'", "form-action 'none'", "base-uri 'none'", "object-src 'none'"] {
                assert!(csp.contains(directive), "{mode:?} lacks {directive}");
            }
            assert!(!csp.contains("http"), "{mode:?} names a remote source");
        }
    }

    #[test]
    fn the_page_may_stay_on_itself_or_move_to_one_of_its_fragments() {
        assert!(allows_navigation(DOC, DOC));
        assert!(allows_navigation(DOC, "zoes-design://doc/abc/index.html#section-2"));
        assert!(allows_navigation(DOC, "zoes-design://doc/abc/index.html#"));
    }

    #[test]
    fn every_other_address_is_refused() {
        for target in [
            "https://example.com/",
            "http://127.0.0.1:3000/",
            "file:///etc/passwd",
            "about:blank",
            "mailto:a@example.com",
            "zoommtg://zoom.us/join",
            "javascript:alert(1)",
            "zoes-design://doc/abc/index.html?x=1",
            "zoes-design://doc/abc/index.htmlx",
            "zoes-design://doc/other/index.html",
            "zoes-design://doc/abc/other.html#a",
        ] {
            assert!(!allows_navigation(DOC, target), "{target}");
        }
    }

    #[test]
    fn only_the_documents_own_address_answers_with_its_bytes() {
        let served = serve(DOC, DOC, b"<h1>Kyoto</h1>", Mode::Select);
        assert_eq!(served.status, 200);
        assert_eq!(served.body, b"<h1>Kyoto</h1>");
        for uri in
            ["zoes-design://doc/abc/logo.png", "zoes-design://doc/abc/index.html?x", "zoes-design://doc/zzz/index.html", "zoes-design://other/abc/index.html"]
        {
            let served = serve(uri, DOC, b"<h1>Kyoto</h1>", Mode::Select);
            assert_eq!((served.status, served.body.is_empty()), (404, true), "{uri}");
        }
    }

    #[test]
    fn every_answer_carries_the_policy_and_forbids_sniffing_and_caching() {
        for uri in [DOC, "zoes-design://doc/abc/x"] {
            let served = serve(uri, DOC, b"", Mode::Preview);
            let header = |name: &str| served.headers.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str());
            assert_eq!(header("Content-Security-Policy"), Some(csp(Mode::Preview)));
            assert_eq!(header("X-Content-Type-Options"), Some("nosniff"));
            assert_eq!(header("Cache-Control"), Some("no-store"));
        }
    }

    #[test]
    fn a_page_chosen_address_is_cut_and_stripped_before_it_is_shown() {
        let long = format!("https://example.com/{}", "a".repeat(500));
        assert_eq!(shown(&long).chars().count(), 200);
        assert_eq!(shown("https://x.test/\u{1b}[2J\n"), "https://x.test/[2J");
    }

    #[test]
    fn the_rule_list_blocks_each_remote_and_file_scheme_without_alternation() {
        let rules: serde_json::Value = serde_json::from_str(BLOCK_NETWORK_RULES).unwrap();
        let filters: Vec<&str> = rules.as_array().unwrap().iter().map(|r| r["trigger"]["url-filter"].as_str().unwrap()).collect();
        assert_eq!(filters, ["^https?://", "^wss?://", "^ftp://", "^file://"]);
        assert!(rules.as_array().unwrap().iter().all(|r| r["action"]["type"] == "block"));
        // WebKit refuses a url-filter with `|`.
        assert!(filters.iter().all(|f| !f.contains('|')));
    }
}
