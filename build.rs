// Embeds the web dashboard, and the icon + version info into the Windows .exe.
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
    // Icon + version info, written by our own Rust code (no rc.exe).
    bpos_winres::embed(
        std::path::Path::new("assets/icon/icon.ico"),
        &[("ProductName", "BermudaPOS"), ("FileDescription", "BermudaPOS"), ("LegalCopyright", "MIT License")],
    );
}
