//! `cargo run -p web --example design_surface -- <out-dir>` writes the report and PNGs there. It opens a borderless
//! window of its own and touches nothing of the user's Zoes.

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
