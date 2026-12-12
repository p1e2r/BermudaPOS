// Puts the app icon and version info into the Windows .exe.
fn main() {
    // The web dashboard (Rust → WASM, built by `cargo xtask web`) is embedded if present.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("web");
    std::fs::create_dir_all(&out).unwrap();
    let dist = std::path::Path::new("target/web-dist");
    println!("cargo:rerun-if-changed=target/web-dist/bermuda_web_bg.wasm");
    for f in ["bermuda_web.js", "bermuda_web_bg.wasm"] {
        let src = dist.join(f);
        if src.exists() {
            std::fs::copy(&src, out.join(f)).unwrap();
        } else {
            std::fs::write(out.join(f), b"").unwrap();
        }
    }
    println!("cargo:rerun-if-changed=assets/icon/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/icon.ico")
            .set("ProductName", "BermudaPOS")
            .set("FileDescription", "BermudaPOS")
            .set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            println!("cargo:warning=couldn't embed the icon: {e}");
        }
    }
}
