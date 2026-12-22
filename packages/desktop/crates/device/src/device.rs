//! A device zoes-device streams, decoded natively so the desktop draws it without a web page.

pub mod api;
pub mod apps;
#[cfg(target_os = "macos")]
mod decoder;
mod events;
mod feed;
pub mod hold;
pub mod logs;
pub mod notes;
pub mod power;
pub mod recorded;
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
pub use events::Events;
pub use feed::{BITRATE, Feed, REMOTE_BITRATE};
#[cfg(target_os = "macos")]
pub use sim_display::SimDisplay;
#[cfg(not(target_os = "macos"))]
pub use software::SimDisplay;
