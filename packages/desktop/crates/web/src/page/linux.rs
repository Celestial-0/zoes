//! wry's Linux webview is WebKitGTK, which needs GTK's loop run beside GPUI's and works on X11 only, so without the
//! `cef` feature (`cef.rs`) pages don't open here.

use super::{Edit, Event, Rect};
use std::convert::Infallible;

pub struct Page(Infallible);

#[derive(Clone, Copy)]
pub struct Parent;

impl Parent {
    pub fn of<W: ?Sized>(_: &W) -> Option<Self> {
        Some(Self)
    }
}

#[derive(Debug)]
pub struct Unsupported;

impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the in-app browser isn't available on Linux yet")
    }
}

impl Page {
    pub fn new<P: ?Sized>(
        _url: &str,
        _parent: &P,
        _reach: Option<&crate::Reach>,
        _private: bool,
        _sink: impl Fn(Event) + 'static,
    ) -> Result<Self, Unsupported> {
        Err(Unsupported)
    }

    pub fn place(&self, _: Rect) -> bool {
        match self.0 {}
    }

    pub fn parked(&self) -> bool {
        match self.0 {}
    }

    pub fn park(&self) {
        match self.0 {}
    }

    pub fn snapshot(&self, _: impl FnOnce(Option<Vec<u8>>) + 'static) {
        match self.0 {}
    }

    pub fn load(&self, _: &str) {
        match self.0 {}
    }

    pub fn reload(&self) {
        match self.0 {}
    }

    pub fn back(&self) {
        match self.0 {}
    }

    pub fn forward(&self) {
        match self.0 {}
    }

    pub fn can_go_back(&self) -> bool {
        match self.0 {}
    }

    pub fn can_go_forward(&self) -> bool {
        match self.0 {}
    }

    pub fn url(&self) -> Option<String> {
        match self.0 {}
    }

    pub fn take_keys(&self) {
        match self.0 {}
    }

    pub fn give_keys(&self) {
        match self.0 {}
    }

    pub fn edit(&self, _: Edit) {
        match self.0 {}
    }

    pub fn set_picking(&self, _: bool) {
        match self.0 {}
    }

    pub fn set_downloads(&self, _: bool) {
        match self.0 {}
    }

    pub fn halo(&self, _: Option<Rect>) {
        match self.0 {}
    }

    pub fn set_accent(&self, _: u32) {
        match self.0 {}
    }

    pub fn set_marks(&self, _: &[(usize, String)]) {
        match self.0 {}
    }

    pub fn reapply(&self) {
        match self.0 {}
    }

    pub fn take_frame(&self) -> Option<crate::Frame> {
        match self.0 {}
    }

    pub fn send(&self, _: crate::Input) {
        match self.0 {}
    }

    pub fn cursor(&self) -> crate::Cursor {
        match self.0 {}
    }

    pub fn set_scale(&self, _: f32) {
        match self.0 {}
    }
}
