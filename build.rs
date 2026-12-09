// Embeds the app icon and version info into the Windows .exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // `cfg(mobile)` marks the Android and iOS builds
    println!("cargo::rustc-check-cfg=cfg(mobile)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "android" || os == "ios" {
        println!("cargo:rustc-cfg=mobile");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Fluxst");
        res.set("FileDescription", "Fluxst - lightweight Fluxer client");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the Windows icon: {e}");
        }
    }
}
