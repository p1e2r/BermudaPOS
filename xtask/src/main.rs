//! Build helpers, in Rust so the repo needs no shell scripts.
//!
//! cargo xtask dist-windows   app + installer → dist/BermudaPOS-Setup.exe, dist/BermudaPOS-Portable.exe
//! cargo xtask bundle-macos   app → dist/BermudaPOS.app and dist/BermudaPOS-macOS.zip

use std::path::{Path, PathBuf};
use std::process::{Command, exit};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn cargo() -> Command {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.current_dir(root());
    c
}

fn run(mut c: Command) {
    eprintln!("> {c:?}");
    let ok = c.status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        eprintln!("command failed");
        exit(1);
    }
}

fn version() -> String {
    let toml = std::fs::read_to_string(root().join("Cargo.toml")).unwrap();
    toml.lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .and_then(|v| v.split('"').next())
        .unwrap_or("0.0.0")
        .to_string()
}

fn dist() -> PathBuf {
    let d = root().join("dist");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn dist_windows() {
    let mut c = cargo();
    c.args(["build", "--release", "-p", "kasir"]);
    run(c);
    let exe = root().join("target/release/kasir.exe");
    let mut c = cargo();
    c.args(["build", "--release", "-p", "pos-setup"]).env("POS_PAYLOAD", &exe);
    run(c);
    let d = dist();
    std::fs::copy(root().join("target/release/pos-setup.exe"), d.join("BermudaPOS-Setup.exe")).unwrap();
    std::fs::copy(&exe, d.join("BermudaPOS-Portable.exe")).unwrap();
    println!("Built dist/BermudaPOS-Setup.exe and dist/BermudaPOS-Portable.exe");
}

fn bundle_macos() {
    let bin = root().join("target/release/kasir");
    if !bin.exists() {
        let mut c = cargo();
        c.args(["build", "--release", "-p", "kasir"]);
        run(c);
    }
    let v = version();
    let app = dist().join("BermudaPOS.app");
    let _ = std::fs::remove_dir_all(&app);
    let macos = app.join("Contents/MacOS");
    let res = app.join("Contents/Resources");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::create_dir_all(&res).unwrap();
    std::fs::copy(&bin, macos.join("BermudaPOS")).unwrap();
    std::fs::copy(root().join("assets/icon/icon.icns"), res.join("AppIcon.icns")).unwrap();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>BermudaPOS</string>
  <key>CFBundleDisplayName</key><string>BermudaPOS</string>
  <key>CFBundleIdentifier</key><string>io.github.p1e2r.bermudapos</string>
  <key>CFBundleExecutable</key><string>BermudaPOS</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{v}</string>
  <key>CFBundleVersion</key><string>{v}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
"#
    );
    std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    // Ad-hoc signature so Apple Silicon will run it (best effort).
    let _ = Command::new("codesign").args(["--force", "--deep", "-s", "-"]).arg(&app).status();
    let zip = dist().join("BermudaPOS-macOS.zip");
    let _ = std::fs::remove_file(&zip);
    let mut c = Command::new("ditto");
    c.args(["-c", "-k", "--keepParent"]).arg(&app).arg(&zip);
    run(c);
    println!("Built dist/BermudaPOS-macOS.zip");
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("dist-windows") => dist_windows(),
        Some("bundle-macos") => bundle_macos(),
        _ => {
            eprintln!("usage: cargo xtask <dist-windows | bundle-macos>");
            exit(2);
        }
    }
}
