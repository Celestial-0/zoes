//! Builds without WKWebView: Chromium (`cef`), WebView2 and Linux have no restricted design surface yet, so every way
//! in answers [`Unsupported`] and the caller falls back to source and export.

use super::{Binding, Bounds, Capture, CaptureError, CaptureRequest, Device, Event, Layout, Measure, Mode, Unsupported};
use crate::{Parent, Rect};

pub struct DesignSurface;

impl DesignSurface {
    pub fn new(_: &Parent, _: impl Fn(Event) + 'static) -> Result<Self, Unsupported> {
        Err(Unsupported)
    }

    #[doc(hidden)]
    pub fn with_state_probe(self) -> Self {
        self
    }

    pub fn load(&self, _: Binding, _: &[u8], _: Mode) {}

    pub fn mode(&self) -> Option<Mode> {
        None
    }

    pub fn place(&self, _: Rect, _: &Layout, _: bool) {}

    pub fn to_pane(&self, _: (f32, f32)) -> Option<(f32, f32)> {
        None
    }

    pub fn park(&self) {}

    pub fn set_device(&self, _: Device) {}

    pub fn grip(&self, _: bool) {}

    pub fn deselect(&self) {}

    pub fn give_keys(&self) {}

    pub fn holds_keys(&self) -> bool {
        false
    }

    pub fn pointer_to(&self, _: &str, _: Bounds, _: bool) {}

    pub fn clear_pointer(&self) {}

    pub async fn measure(&self, _: &[String], _: std::time::Duration) -> Result<Vec<Measure>, CaptureError> {
        Err(CaptureError::Unsupported)
    }

    pub async fn snapshot(&self, _: std::time::Duration) -> Result<Capture, CaptureError> {
        Err(CaptureError::Unsupported)
    }

    #[doc(hidden)]
    pub async fn snapshot_with_overlays(&self, _: std::time::Duration) -> Result<Capture, CaptureError> {
        Err(CaptureError::Unsupported)
    }

    #[doc(hidden)]
    pub fn probe(&self, _: &str) -> std::sync::mpsc::Receiver<String> {
        std::sync::mpsc::channel().1
    }
}

pub async fn capture(_: &Parent, _: Binding, _: &[u8], _: CaptureRequest) -> Result<Capture, CaptureError> {
    Err(CaptureError::Unsupported)
}
