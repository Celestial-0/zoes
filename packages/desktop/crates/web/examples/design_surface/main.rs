//! The M0 render spike for Zoes Design, run on macOS (WKWebView): proves a design page is isolated, picks one element
//! to exactly one selector, is sized as the device's viewport at each zoom, and captures to PNG without overlays.
//!
//! `cargo run -p web --example design_surface -- <out-dir>` writes `m0-isolation.txt` and the PNGs there. It opens a
//! borderless window of its own and touches nothing of the user's Zoes.

#[cfg(not(wkwebview))]
fn main() {
    eprintln!("The design surface example needs WKWebView (macOS without --features cef)");
}

#[cfg(wkwebview)]
mod run;

#[cfg(wkwebview)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    run::main()
}
