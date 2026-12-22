//! The restricted web surface Zoes Design shows a document in: its own page, no network or files, no way out of its
//! frame, and a bridge that lets it report a picked element, how the user moves the canvas over it, and nothing more.
//!
//! One document is loaded from bytes into a page instance that shares nothing with the browser feature: it has its own
//! non-persistent store, no cookies, and an address only it can answer. `Select` loads it without scripts and lets the
//! user pick an element; `Preview` lets its own scripts run, still without the network. Both are refused navigation,
//! windows, downloads, external apps and the file picker. Only WKWebView is built ([`SUPPORTED`]); elsewhere every
//! entry point says [`Unsupported`], and the caller shows source and export instead.

mod bridge;
mod geometry;
mod measure;
mod pointer;
mod policy;
#[cfg(any(wkwebview, test))]
mod script;

#[cfg(wkwebview)]
mod macos;
#[cfg(not(wkwebview))]
mod unsupported;

pub use bridge::{Binding, Gesture, Laid, MAX_LABEL, MAX_SELECTOR, Pick, Reject, Shortcut, valid_selector};
pub use geometry::{Bounds, Device, Layout, MAX_ZOOM, MIN_ZOOM, Placement, Stage, Stretch, Tool, Viewport, ZOOM_STEP, Zoom, device_pixels, fit_percent};
pub use measure::{Extent, MAX_SELECTORS, Measure, Origin as MeasureOrigin, aim};
pub use pointer::{MOVE_EASING, MOVE_MS, OUTLINE_MS};
pub use policy::Mode;

#[cfg(wkwebview)]
pub use macos::{DesignSurface, capture};
#[cfg(not(wkwebview))]
pub use unsupported::{DesignSurface, capture};

/// How round the frame's corners are, in pane pixels.
pub const FRAME_RADIUS: f32 = 4.;

pub const SUPPORTED: bool = cfg!(wkwebview);

/// This build has no restricted surface; show the source and offer export.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Unsupported;

impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("designs can't be rendered with this web engine")
    }
}

impl std::error::Error for Unsupported {}

/// What the page told the app, or what the app refused for it.
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    /// The page is laid out, fonts and images in; `viewport` is what it measured.
    Ready(Laid),
    Picked(Pick),
    /// Esc in the page turned the picker off.
    PickEnded,
    /// The user moved the canvas, or asked for a tool, from over the page.
    Canvas(Gesture),
    /// A message from the page the bridge refused.
    Rejected(Reject),
    Blocked(Blocked),
    Failed,
}

/// Something the page tried that the surface does not allow. The address is the page's own text, cut short.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Blocked {
    Navigation(String),
    Window(String),
    Download,
}

pub struct Capture {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// What each selector of the request matched in the page, from its top left, in the order asked.
    pub measures: Vec<Measure>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    Unsupported,
    /// The page was not laid out, or the engine gave no picture, in time.
    Timeout,
    Failed(String),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => Unsupported.fmt(f),
            Self::Timeout => f.write_str("the design did not render in time"),
            Self::Failed(why) => write!(f, "the design could not be captured: {why}"),
        }
    }
}

impl std::error::Error for CaptureError {}

impl From<Unsupported> for CaptureError {
    fn from(_: Unsupported) -> Self {
        Self::Unsupported
    }
}

#[derive(Clone, Debug)]
pub struct CaptureRequest {
    pub viewport: Viewport,
    pub mode: Mode,
    pub timeout: std::time::Duration,
    /// Selectors to measure in the same page instance the picture is taken of.
    pub targets: Vec<String>,
    /// Draw the agent's pointer on an element first, for a picture of the app to show it. A review never sets it.
    #[doc(hidden)]
    pub pointer: Option<Pointing>,
    /// Draw the selection box on this element, and size what is drawn over the page for a picture shown at `scale`.
    #[doc(hidden)]
    pub selected: Option<String>,
    #[doc(hidden)]
    pub scale: f32,
}

/// An agent's pointer to draw in a picture: whose, and the element it is on.
#[derive(Clone, Debug)]
pub struct Pointing {
    pub name: String,
    pub selector: String,
}

impl CaptureRequest {
    /// A page as the user previews it, within five seconds.
    pub fn new(viewport: Viewport) -> Self {
        Self { viewport, mode: Mode::Preview, timeout: std::time::Duration::from_secs(5), targets: Vec::new(), pointer: None, selected: None, scale: 1. }
    }
}
