//! A device zoes-device streams, decoded natively so the desktop draws it without a web page.

pub mod api;
#[cfg(target_os = "macos")]
mod decoder;
#[cfg(target_os = "macos")]
mod feed;
#[cfg(target_os = "macos")]
mod sim_display;
pub mod wire;

#[cfg(target_os = "macos")]
pub use decoder::Picture;
#[cfg(target_os = "macos")]
pub use feed::{BITRATE, Feed};
#[cfg(target_os = "macos")]
pub use sim_display::SimDisplay;
