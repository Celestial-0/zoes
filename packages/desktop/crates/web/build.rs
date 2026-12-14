fn main() {
    println!("cargo::rustc-check-cfg=cfg(chromium, webview, wkwebview)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let chromium = std::env::var_os("CARGO_FEATURE_CEF").is_some() && (os == "linux" || os == "macos");
    if chromium {
        println!("cargo::rustc-cfg=chromium");
    } else if os != "linux" {
        println!("cargo::rustc-cfg=webview");
        if os == "macos" {
            println!("cargo::rustc-cfg=wkwebview");
        }
    }
}
