// Embeds the app (set POS_PAYLOAD=/path/to/kasir.exe when building) and the icon.
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=POS_PAYLOAD");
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
    bpos_winres::embed(
        std::path::Path::new("../assets/icon/icon.ico"),
        &[("ProductName", "BermudaPOS Setup"), ("FileDescription", "BermudaPOS Setup"), ("LegalCopyright", "MIT License")],
    );
}
