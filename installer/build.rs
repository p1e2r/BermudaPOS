// Embeds the app (set POS_PAYLOAD=/path/to/kasir.exe when building) and the icon.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=POS_PAYLOAD");
    println!("cargo:rerun-if-changed=../assets/icon/icon.ico");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.bin");
    match std::env::var("POS_PAYLOAD") {
        Ok(p) if !p.is_empty() => {
            println!("cargo:rerun-if-changed={p}");
            std::fs::copy(&p, &out).expect("POS_PAYLOAD file not found");
        }
        _ => {
            // Preview build: no app inside (installs nothing real).
            std::fs::write(&out, b"").unwrap();
            println!("cargo:warning=POS_PAYLOAD not set: building a preview installer with no app inside");
        }
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/icon/icon.ico")
            .set("ProductName", "BermudaPOS Setup")
            .set("FileDescription", "BermudaPOS Setup");
        if let Err(e) = res.compile() {
            println!("cargo:warning=couldn't embed the icon: {e}");
        }
    }
}
