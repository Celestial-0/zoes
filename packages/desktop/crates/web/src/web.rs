//! The in-app browser's page, a WKWebView laid over the window's own view (WebView2 on Windows, Chromium drawn by the
//! app on Linux, and on macOS when built with `cef`), and what turns typed or printed text into a URL.

mod address;
mod ask;
pub mod design;
mod embed;
#[cfg(wkwebview)]
mod forward;
#[cfg(any(chromium, webview))]
pub mod media;
#[cfg(wkwebview)]
pub use forward::{Forward, Request};
mod link;
mod offscreen;
mod page;
mod pick;
mod reach;

pub use address::{file_url, host, resolve};
pub use ask::{Dialog, Download, Files, Menu, Reply, download_name, free_path};
pub use embed::{EMBEDS, Embed};
pub use link::link_at;
pub use offscreen::{Button, Cursor, Frame, Input, Mods};
pub use page::{Edit, Event, Page, Parent, Rect};
#[cfg(chromium)]
pub use page::{Gpu, Texture, pump, set_gpu, set_profile, set_reach, set_waker, subprocess};
pub use pick::Element;
pub use reach::{REACHES_HOSTS, Reach};

/// Whether pages open inside the app here. Linux has them only in Chromium (the `cef` feature); without it, its links
/// go to the system browser.
pub const IN_APP: bool = cfg!(any(not(target_os = "linux"), feature = "cef"));

/// Whether the app draws pages itself, from [`Page::take_frame`], and sends them their input ([`Page::send`]), rather
/// than the OS drawing a native view over the window. Such a page needs no parking under menus: GPUI draws over it.
pub const OFFSCREEN: bool = cfg!(chromium);
/// How round a page's corners are, as the app frames it and the agent's glow follows.
pub const PAGE_RADIUS: f32 = 8.;
/// Whether the app draws the agent's glow over the whole pane itself ([`Page::halo`]), the page keeping only its pill.
pub const NATIVE_GLOW: bool = cfg!(wkwebview);
/// The glow's colour as `0xRRGGBB` until the app gives its accent ([`Page::set_accent`]).
pub const GLOW: u32 = 0x3880f6;

/// Without Chromium there is no engine of the app's own: no subprocess to run, profile to keep, or loop to pump.
#[cfg(not(chromium))]
mod no_engine {
    pub fn subprocess() -> Option<i32> {
        None
    }

    pub fn set_profile(_: std::path::PathBuf) {}

    pub fn set_waker(_: impl Fn() + Send + Sync + 'static) {}

    pub fn set_reach(_: &str, _: Option<u16>) {}

    pub fn pump() -> std::time::Duration {
        std::time::Duration::from_secs(3600)
    }
}
#[cfg(not(chromium))]
pub use no_engine::{pump, set_profile, set_reach, set_waker, subprocess};
