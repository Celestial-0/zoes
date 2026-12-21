//! A device zoes-device streams, decoded natively so the desktop draws it without a web page.

pub mod api;
#[cfg(target_os = "macos")]
mod decoder;
mod feed;
pub mod hold;
#[cfg(target_os = "macos")]
mod sim_display;
#[cfg(not(target_os = "macos"))]
mod software;
#[cfg(not(target_os = "macos"))]
mod sps;
pub mod wire;

#[cfg(not(target_os = "macos"))]
use software as decoder;

pub use decoder::Picture;
pub use feed::{BITRATE, Feed, REMOTE_BITRATE};
#[cfg(target_os = "macos")]
pub use sim_display::SimDisplay;
#[cfg(not(target_os = "macos"))]
pub use software::SimDisplay;
